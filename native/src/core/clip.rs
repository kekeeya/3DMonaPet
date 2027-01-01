//! Motions (`.vrma` files): each bone's turns over time, fitted to the model.

use super::glb::Glb;
use super::math::{DEG, Mat4, Quat, V3, v3};
use super::model::{Bone, Model};
use super::scene::Scene;
use super::glb::numbers;
use std::rc::Rc;

/// How a bone turns: when, in seconds, and how.
#[derive(Clone, Debug)]
pub struct Turns {
    pub bone: Bone,
    pub times: Rc<[f32]>,
    pub turns: Vec<[f32; 4]>,
}

/// Where the hips go.
#[derive(Clone, Debug)]
pub struct Places {
    pub times: Rc<[f32]>,
    pub places: Vec<[f32; 3]>,
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f64,
    pub turns: Vec<Turns>,
    pub hips: Option<Places>,
    /// It poses the head itself: no looking at the cursor.
    pub owns_gaze: bool,
}

/// The frame before `t` (from 1 on: the one after it), and how far between
/// them it is; before the first or after the last, that one alone.
fn between(times: &[f32], t: f64) -> Result<(usize, f64), usize> {
    let after = times.partition_point(|&at| f64::from(at) <= t);
    if after == 0 {
        return Err(0);
    }
    if after == times.len() {
        return Err(after - 1);
    }
    let (from, to) = (f64::from(times[after - 1]), f64::from(times[after]));
    Ok((after, (t - from) / (to - from)))
}

pub fn quat(q: [f32; 4]) -> Quat {
    Quat::new(q[0].into(), q[1].into(), q[2].into(), q[3].into())
}

fn single(q: Quat) -> [f32; 4] {
    [q.x as f32, q.y as f32, q.z as f32, q.w as f32]
}

fn place(p: [f32; 3]) -> V3 {
    v3(p[0].into(), p[1].into(), p[2].into())
}

impl Turns {
    pub fn at(&self, t: f64) -> Quat {
        match between(&self.times, t) {
            Err(i) => quat(self.turns[i]),
            Ok((i, k)) => {
                let (a, b) = (self.turns[i - 1], self.turns[i]);
                if a == b { quat(a) } else { quat(single(quat(a).slerp(quat(b), k))) }
            }
        }
    }
}

impl Places {
    pub fn at(&self, t: f64) -> V3 {
        match between(&self.times, t) {
            Err(i) => place(self.places[i]),
            Ok((i, k)) => {
                let (a, b) = (place(self.places[i - 1]), place(self.places[i]));
                let p = a * (1.0 - k) + b * k;
                place([p.x as f32, p.y as f32, p.z as f32])
            }
        }
    }
}

impl Clip {
    pub fn load(bytes: &[u8], model: &Model, name: &str) -> Result<Clip, String> {
        let glb = Glb::parse(bytes)?;
        let nodes = glb.list("nodes");
        let mut skeleton = Scene::default();
        let mut parents = vec![None; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            for child in node["children"].as_array().into_iter().flatten() {
                *parents.get_mut(child.as_u64().unwrap_or(0) as usize).ok_or("a bone is missing")? = Some(i);
            }
        }
        for (node, &parent) in nodes.iter().zip(&parents) {
            let [x, y, z] = numbers(&node["translation"], [0.0; 3]);
            let [qx, qy, qz, qw] = numbers(&node["rotation"], [0.0, 0.0, 0.0, 1.0]);
            let [sx, sy, sz] = numbers(&node["scale"], [1.0; 3]);
            if parent.is_some_and(|parent| parent >= skeleton.nodes.len()) {
                return Err("its bones are not in order".into());
            }
            skeleton.add("", parent, v3(x, y, z), Quat::new(qx, qy, qz, qw), v3(sx, sy, sz));
        }
        let human = &glb.json["extensions"]["VRMC_vrm_animation"]["humanoid"]["humanBones"];
        let node_of = |bone: Bone| human[bone.name()]["node"].as_u64().map(|i| i as usize).filter(|&i| i < nodes.len());
        let hips = node_of(Bone::Hips).ok_or("no hips")?;
        let scale = model.rest_position(Bone::Hips).y / skeleton.world_position(hips).y;

        let motion = glb.list("animations").first().ok_or("no motion in it")?;
        let mut clip = Clip { name: name.into(), duration: 0.0, turns: Vec::new(), hips: None, owns_gaze: false };
        // Channels share their times.
        let mut known: Vec<(u64, Rc<[f32]>)> = Vec::new();
        for channel in motion["channels"].as_array().into_iter().flatten() {
            let sampler = &motion["samplers"][channel["sampler"].as_u64().unwrap_or(0) as usize];
            let input = sampler["input"].as_u64().ok_or("a motion with no times")?;
            let output = sampler["output"].as_u64().ok_or("a motion with no turns")? as usize;
            let times = match known.iter().find(|(index, _)| *index == input) {
                Some((_, times)) => times.clone(),
                None => {
                    let times: Rc<[f32]> = glb.floats::<1>(input as usize).ok_or("a motion with no times")?.into_iter().map(|[t]| t).collect();
                    known.push((input, times.clone()));
                    times
                }
            };
            clip.duration = clip.duration.max(times.last().copied().unwrap_or(0.0).into());
            let target = channel["target"]["node"].as_u64().map(|i| i as usize);
            let Some(bone) = Bone::ALL.into_iter().find(|&bone| target.is_some() && node_of(bone) == target) else { continue };
            let parent = {
                let mut parent = bone.parent();
                while parent.is_some_and(|p| node_of(p).is_none()) {
                    parent = parent.and_then(Bone::parent);
                }
                match parent.and_then(node_of) {
                    Some(parent) => skeleton.world(parent),
                    None => skeleton.nodes[hips].parent.map_or(Mat4::IDENTITY, |p| skeleton.world(p)),
                }
            };
            match channel["target"]["path"].as_str() {
                Some("translation") if bone == Bone::Hips => {
                    let places = glb.floats::<3>(output).ok_or("a motion with no places")?;
                    let fitted = |p: V3| [p.x, p.y, p.z].map(|v| (f64::from(v as f32) * scale) as f32);
                    clip.hips = Some(Places { times, places: places.into_iter().map(|p| fitted(place(p).applied(&parent))).collect() });
                }
                Some("rotation") => {
                    let back = skeleton.world(target.unwrap_or(0)).turn().invert();
                    let parent = parent.turn();
                    let turns = glb.floats::<4>(output).ok_or("a motion with no turns")?;
                    clip.turns.push(Turns { bone, times, turns: turns.into_iter().map(|q| single(parent * quat(q) * back)).collect() });
                }
                _ => {}
            }
        }
        Ok(clip)
    }

    /// It mirrored left for right: each bone's turn taken by the bone on the
    /// other side, turned the other way about the up and front axes; the hips'
    /// steps sideways the other way.
    pub fn mirrored(&self) -> Clip {
        let turns = self
            .turns
            .iter()
            .map(|t| Turns { bone: t.bone.mirrored(), times: t.times.clone(), turns: t.turns.iter().map(|&[x, y, z, w]| [x, -y, -z, w]).collect() })
            .collect();
        let hips = self.hips.as_ref().map(|h| Places { times: h.times.clone(), places: h.places.iter().map(|&[x, y, z]| [-x, y, z]).collect() });
        Clip { name: self.name.clone(), duration: self.duration, turns, hips, owns_gaze: self.owns_gaze }
    }

    /// Whether it ends about as it begins: played round and round, it never jumps.
    pub fn goes_round(&self) -> bool {
        /// How far apart, in radians, no eye tells.
        const NEAR: f64 = 10.0 * DEG;
        self.turns.iter().all(|turns| turns.at(0.0).angle_to(turns.at(self.duration)) <= NEAR)
    }

    pub fn turns_of(&self, bone: Bone) -> Option<&Turns> {
        self.turns.iter().find(|t| t.bone == bone)
    }
}
