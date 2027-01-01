//! Pictures in the program, out of their files.

/// A PNG's size and its pixels: red, green, blue and how opaque, a byte each.
pub fn decode(file: &[u8]) -> Option<((u32, u32), Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    if info.color_type == png::ColorType::GrayscaleAlpha {
        pixels = pixels.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect();
    }
    Some(((info.width, info.height), pixels))
}

/// The picture made smaller, each pixel the average of those it stands for, its
/// colours as far as they show (premultiplied).
pub fn shrink(((width, height), pixels): &((u32, u32), Vec<u8>), to: (u32, u32)) -> Vec<u8> {
    // Across, then down.
    let mut across = vec![[0.0f32; 4]; (to.0 * height) as usize];
    let premultiplied = |i: usize| {
        let p = &pixels[i * 4..i * 4 + 4];
        let a = f32::from(p[3]) / 255.0;
        [f32::from(p[0]) * a, f32::from(p[1]) * a, f32::from(p[2]) * a, f32::from(p[3])]
    };
    for x in 0..to.0 {
        for (from, share) in shares(x, to.0, *width) {
            for y in 0..*height {
                let (into, p) = (&mut across[(y * to.0 + x) as usize], premultiplied((y * width + from) as usize));
                (0..4).for_each(|c| into[c] += p[c] * share);
            }
        }
    }
    let mut made = Vec::with_capacity((to.0 * to.1 * 4) as usize);
    for y in 0..to.1 {
        let mut row = vec![[0.0f32; 4]; to.0 as usize];
        for (from, share) in shares(y, to.1, *height) {
            for (into, p) in row.iter_mut().zip(&across[(from * to.0) as usize..]) {
                (0..4).for_each(|c| into[c] += p[c] * share);
            }
        }
        made.extend(row.iter().flatten().map(|v| v.round() as u8));
    }
    made
}

/// Which of `of` pixels the `i`th of `to` stands for, and how much each counts.
fn shares(i: u32, to: u32, of: u32) -> impl Iterator<Item = (u32, f32)> {
    let each = of as f32 / to as f32;
    let (from, end) = (i as f32 * each, (i + 1) as f32 * each);
    (from as u32..(end.ceil() as u32).min(of)).map(move |p| (p, ((end.min(p as f32 + 1.0) - from.max(p as f32)).max(0.0)) / each))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_smaller_it_is_as_bright() {
        let checks: Vec<u8> = (0..36).flat_map(|i| if (i + i / 6) % 2 == 0 { [255, 255, 255, 255] } else { [9, 9, 9, 0] }).collect();
        for to in [(3, 3), (2, 3), (4, 5)] {
            let small = shrink(&((6, 6), checks.clone()), to);
            assert_eq!(small.len() as u32, to.0 * to.1 * 4);
            let mean = small.iter().map(|&v| f64::from(v)).sum::<f64>() / small.len() as f64;
            assert!((mean - 127.5).abs() < 2.0, "{to:?}: {mean}");
        }
    }
}
