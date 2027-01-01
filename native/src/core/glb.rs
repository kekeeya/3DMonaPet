//! Reads the parts of a `.glb` file (a `.vrm` and a `.vrma` are ones) that the
//! model and its motions use.

use serde_json::Value;

pub struct Glb<'a> {
    pub json: Value,
    data: &'a [u8],
}

/// Little-endian number at `at`.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

impl<'a> Glb<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Glb<'a>, String> {
        let chunk = |at: usize, kind: &[u8; 4]| {
            let long = u32_at(bytes, at)? as usize;
            (bytes.get(at + 4..at + 8)? == kind).then_some(())?;
            bytes.get(at + 8..at + 8 + long)
        };
        if bytes.get(..4) != Some(b"glTF") {
            return Err("not a glb file".into());
        }
        let json = chunk(12, b"JSON").ok_or("no JSON in it")?;
        let data = chunk(20 + json.len(), b"BIN\0").ok_or("no data in it")?;
        Ok(Glb { json: serde_json::from_slice(json).map_err(|e| e.to_string())?, data })
    }

    pub fn list(&self, name: &str) -> &[Value] {
        self.json[name].as_array().map_or(&[], Vec::as_slice)
    }

    /// The bytes of a buffer view.
    pub fn view(&self, index: usize) -> Option<&'a [u8]> {
        let view = self.list("bufferViews").get(index)?;
        let from = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        self.data.get(from..from + view["byteLength"].as_u64()? as usize)
    }

    /// An accessor's elements, each of `N` of what `read` makes of the bytes.
    fn elements<T: Copy + Default, const N: usize>(&self, index: usize, component: u64, size: usize, read: impl Fn(&[u8]) -> T) -> Option<Vec<[T; N]>> {
        let accessor = self.list("accessors").get(index)?;
        let wide = match accessor["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => return None,
        };
        if accessor["componentType"].as_u64()? != component || wide != N {
            return None;
        }
        let view = accessor["bufferView"].as_u64()? as usize;
        let stride = self.list("bufferViews")[view]["byteStride"].as_u64().map_or(size * N, |s| s as usize);
        let from = accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
        let bytes = self.view(view)?;
        (0..accessor["count"].as_u64()? as usize)
            .map(|i| {
                let mut element = [T::default(); N];
                for (c, value) in element.iter_mut().enumerate() {
                    let at = from + i * stride + c * size;
                    *value = read(bytes.get(at..at + size)?);
                }
                Some(element)
            })
            .collect()
    }

    pub fn floats<const N: usize>(&self, index: usize) -> Option<Vec<[f32; N]>> {
        self.elements(index, 5126, 4, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn shorts<const N: usize>(&self, index: usize) -> Option<Vec<[u16; N]>> {
        self.elements(index, 5123, 2, |b| u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn indices(&self, index: usize) -> Option<Vec<u32>> {
        let long = self.elements::<u32, 1>(index, 5125, 4, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let all = long.or_else(|| self.elements::<u32, 1>(index, 5123, 2, |b| u32::from(u16::from_le_bytes([b[0], b[1]]))))?;
        Some(all.into_iter().map(|[i]| i).collect())
    }
}

/// `N` numbers of a list, or `or`, where there is none.
pub fn numbers<const N: usize>(value: &Value, or: [f64; N]) -> [f64; N] {
    let Some(list) = value.as_array() else { return or };
    std::array::from_fn(|i| list.get(i).and_then(Value::as_f64).unwrap_or(or[i]))
}
