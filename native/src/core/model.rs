//! Mona's model: its bones, the springs down its tail, and its meshes.
//!
//! It is posed by a second skeleton of its human bones, whose rest is no turn
//! at all and whose axes are the world's (as three-vrm's "normalized" one), so
//! a motion made for any model fits.

use super::glb::{Glb, numbers};
use super::math::{Box3, Mat4, Quat, V3, v3};
use super::scene::{NodeId, Scene};
use serde_json::Value;

macro_rules! bones {
    ($($bone:ident $name:literal $parent:expr),* $(,)?) => {
        /// A human bone of the model's (it has no fingers).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Bone { $($bone),* }

        impl Bone {
            /// Each after the one it hangs from.
            pub const ALL: [Bone; Bone::COUNT] = [$(Bone::$bone),*];
            pub const COUNT: usize = [$($name),*].len();

            pub fn name(self) -> &'static str {
                match self { $(Bone::$bone => $name),* }
            }

            pub fn parent(self) -> Option<Bone> {
                match self { $(Bone::$bone => $parent),* }
            }
        }
    };
}

bones! {
    Hips "hips" None,
    Spine "spine" Some(Bone::Hips),
    Chest "chest" Some(Bone::Spine),
    UpperChest "upperChest" Some(Bone::Chest),
    Neck "neck" Some(Bone::UpperChest),
    Head "head" Some(Bone::Neck),
    LeftUpperLeg "leftUpperLeg" Some(Bone::Hips),
    LeftLowerLeg "leftLowerLeg" Some(Bone::LeftUpperLeg),
    LeftFoot "leftFoot" Some(Bone::LeftLowerLeg),
    LeftToes "leftToes" Some(Bone::LeftFoot),
    RightUpperLeg "rightUpperLeg" Some(Bone::Hips),
    RightLowerLeg "rightLowerLeg" Some(Bone::RightUpperLeg),
    RightFoot "rightFoot" Some(Bone::RightLowerLeg),
    RightToes "rightToes" Some(Bone::RightFoot),
    LeftShoulder "leftShoulder" Some(Bone::UpperChest),
    LeftUpperArm "leftUpperArm" Some(Bone::LeftShoulder),
    LeftLowerArm "leftLowerArm" Some(Bone::LeftUpperArm),
    LeftHand "leftHand" Some(Bone::LeftLowerArm),
    RightShoulder "rightShoulder" Some(Bone::UpperChest),
    RightUpperArm "rightUpperArm" Some(Bone::RightShoulder),
    RightLowerArm "rightLowerArm" Some(Bone::RightUpperArm),
    RightHand "rightHand" Some(Bone::RightLowerArm),
}

impl Bone {
    pub fn named(name: &str) -> Option<Bone> {
        Bone::ALL.into_iter().find(|bone| bone.name() == name)
    }

    /// The same bone on the other side.
    pub fn mirrored(self) -> Bone {
        let name = self.name();
        let other = match (name.strip_prefix("left"), name.strip_prefix("right")) {
            (Some(part), _) => Bone::named(&format!("right{part}")),
            (_, Some(part)) => Bone::named(&format!("left{part}")),
            _ => None,
        };
        other.unwrap_or(self)
    }
}

/// What part a mesh plays in showing the irises inside the eye whites only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eye {
    /// An eye white: marks where it is seen.
    Mask,
    /// An iris: drawn only there.
    Clipped,
}

pub struct Mesh {
    pub node: NodeId,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub material: usize,
    pub eye: Option<Eye>,
}

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub texture: usize,
    /// How opaque it is; see-through ones are drawn after the rest.
    pub opacity: f32,
    pub see_through: bool,
    pub double_sided: bool,
}

/// A picture on the model, still as in its file (PNG), and whether its pixels
/// show as squares close up.
pub struct Texture {
    pub png: Vec<u8>,
    pub image: usize,
    pub sharp: bool,
}

/// A bone of the tail that swings.
#[derive(Clone, Debug)]
pub struct Spring {
    pub bone: NodeId,
    pub child: NodeId,
    pub stiffness: f64,
    pub gravity: f64,
    pub gravity_way: V3,
    pub drag: f64,
    /// The turn its spring pulls it back to.
    pub rest: Quat,
    axis: V3,
    tail: V3,
    tail_before: V3,
    /// Where its child was as last seen.
    child_was: V3,
}

struct HumanBone {
    raw: NodeId,
    rig: NodeId,
    rig_rest: V3,
    /// As loaded: how its parent is turned in the world, and itself.
    parent_turn: Quat,
    rest_turn: Quat,
}

pub struct Model {
    pub scene: Scene,
    pub root: NodeId,
    bones: Vec<HumanBone>,
    pub springs: Vec<Spring>,
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// The bones the meshes hang on, and each one's way back from rest.
    pub joints: Vec<NodeId>,
    pub joints_back: Vec<Mat4>,
}

impl Model {
    pub fn load(bytes: &[u8]) -> Result<Model, String> {
        let glb = Glb::parse(bytes)?;
        let mut scene = Scene::default();
        let root = scene.add("", None, V3::ZERO, Quat::IDENTITY, V3::ONE);
        let nodes = glb.list("nodes");
        let mut parents = vec![None; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            for child in node["children"].as_array().into_iter().flatten() {
                let child = child.as_u64().unwrap_or(0) as usize;
                if child <= i || child >= nodes.len() {
                    return Err("its parts are not in order".into());
                }
                parents[child] = Some(i);
            }
        }
        // The parts are numbered as in the file, one on.
        let id = |index: &Value| index.as_u64().map(|i| i as usize + 1).filter(|&i| i <= nodes.len());
        for (node, parent) in nodes.iter().zip(&parents) {
            let [x, y, z] = numbers(&node["translation"], [0.0; 3]);
            let [qx, qy, qz, qw] = numbers(&node["rotation"], [0.0, 0.0, 0.0, 1.0]);
            let [sx, sy, sz] = numbers(&node["scale"], [1.0; 3]);
            let name = node["name"].as_str().unwrap_or("");
            scene.add(name, Some(parent.map_or(root, |p: usize| p + 1)), v3(x, y, z), Quat::new(qx, qy, qz, qw), v3(sx, sy, sz));
        }

        let human = &glb.json["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"];
        let raw: Vec<NodeId> = Bone::ALL
            .iter()
            .map(|bone| id(&human[bone.name()]["node"]).ok_or(format!("no {}", bone.name())))
            .collect::<Result<_, _>>()?;
        let rig_root = scene.add("rig", Some(root), V3::ZERO, Quat::IDENTITY, V3::ONE);
        let mut bones: Vec<HumanBone> = Vec::new();
        for bone in Bone::ALL {
            let node = raw[bone as usize];
            let at = scene.world_position(node);
            let (parent, from) = match bone.parent() {
                Some(parent) => (bones[parent as usize].rig, scene.world_position(raw[parent as usize])),
                None => (rig_root, V3::ZERO),
            };
            let rig = scene.add(bone.name(), Some(parent), at - from, Quat::IDENTITY, V3::ONE);
            bones.push(HumanBone { raw: node, rig, rig_rest: at - from, parent_turn: scene.parent_turn(node), rest_turn: scene.turn(node) });
        }

        let mut springs = Vec::new();
        for spring in glb.json["extensions"]["VRMC_springBone"]["springs"].as_array().into_iter().flatten() {
            let joints = spring["joints"].as_array().map_or(&[][..], Vec::as_slice);
            for pair in joints.windows(2) {
                let (Some(bone), Some(child)) = (id(&pair[0]["node"]), id(&pair[1]["node"])) else { return Err("a spring with no bone".into()) };
                let number = |name: &str, or: f64| pair[0][name].as_f64().unwrap_or(or);
                let [x, y, z] = numbers(&pair[0]["gravityDir"], [0.0, -1.0, 0.0]);
                let tail = scene.nodes[child].position.applied(&scene.world(bone));
                springs.push(Spring {
                    bone,
                    child,
                    stiffness: number("stiffness", 1.0),
                    gravity: number("gravityPower", 0.0),
                    gravity_way: v3(x, y, z),
                    drag: number("dragForce", 0.5),
                    rest: scene.turn(bone),
                    axis: scene.nodes[child].position.normalize(),
                    tail,
                    tail_before: tail,
                    child_was: tail,
                });
            }
        }

        let skin = &glb.list("skins")[0];
        let joints = skin["joints"].as_array().into_iter().flatten().map(|j| id(j).ok_or("a skin with no bone")).collect::<Result<Vec<_>, _>>()?;
        let joints_back = glb
            .floats::<16>(skin["inverseBindMatrices"].as_u64().ok_or("no skin")? as usize)
            .ok_or("no skin")?
            .iter()
            .map(|m| Mat4(m.map(f64::from)))
            .collect();

        let mut meshes = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let Some(mesh) = node["mesh"].as_u64() else { continue };
            let eye = match node["extras"]["stencilRole"].as_str() {
                Some("mask") => Some(Eye::Mask),
                Some("clipped") => Some(Eye::Clipped),
                _ => None,
            };
            for part in glb.list("meshes")[mesh as usize]["primitives"].as_array().into_iter().flatten() {
                let of = |name: &str| part["attributes"][name].as_u64().map(|i| i as usize).ok_or(format!("a mesh with no {name}"));
                let bad = "a mesh of another kind";
                let mut weights = glb.floats::<4>(of("WEIGHTS_0")?).ok_or(bad)?;
                for weight in &mut weights {
                    let sum: f64 = weight.iter().map(|w| f64::from(w.abs())).sum();
                    *weight = if sum > 0.0 { weight.map(|w| (f64::from(w) * (1.0 / sum)) as f32) } else { [1.0, 0.0, 0.0, 0.0] };
                }
                meshes.push(Mesh {
                    node: i + 1,
                    positions: glb.floats(of("POSITION")?).ok_or(bad)?,
                    uvs: glb.floats(of("TEXCOORD_0")?).ok_or(bad)?,
                    joints: glb.shorts(of("JOINTS_0")?).ok_or(bad)?,
                    weights,
                    indices: glb.indices(part["indices"].as_u64().ok_or(bad)? as usize).ok_or(bad)?,
                    material: part["material"].as_u64().ok_or(bad)? as usize,
                    eye,
                });
            }
        }

        let materials = glb
            .list("materials")
            .iter()
            .map(|material| {
                let pbr = &material["pbrMetallicRoughness"];
                Material {
                    name: material["name"].as_str().unwrap_or("").into(),
                    texture: pbr["baseColorTexture"]["index"].as_u64().unwrap_or(0) as usize,
                    opacity: numbers(&pbr["baseColorFactor"], [1.0; 4])[3] as f32,
                    see_through: material["alphaMode"].as_str() == Some("BLEND"),
                    double_sided: material["doubleSided"].as_bool().unwrap_or(false),
                }
            })
            .collect();
        let textures = glb
            .list("textures")
            .iter()
            .map(|texture| {
                let image = texture["source"].as_u64()? as usize;
                let sampler = glb.list("samplers").get(texture["sampler"].as_u64()? as usize)?;
                let png = glb.view(glb.list("images").get(image)?["bufferView"].as_u64()? as usize)?;
                Some(Texture { png: png.to_vec(), image, sharp: sampler["magFilter"].as_u64() == Some(9728) })
            })
            .collect::<Option<_>>()
            .ok_or("a picture is missing")?;

        Ok(Model { scene, root, bones, springs, meshes, materials, textures, joints, joints_back })
    }

    /// The bone posed, as one of the skeleton that is no turn at rest.
    pub fn rig(&self, bone: Bone) -> NodeId {
        self.bones[bone as usize].rig
    }

    /// The model's own bone.
    pub fn raw(&self, bone: Bone) -> NodeId {
        self.bones[bone as usize].raw
    }

    /// Where a bone posed is in the world.
    pub fn at(&self, bone: Bone) -> V3 {
        self.scene.world_position(self.rig(bone))
    }

    pub fn rest_position(&self, bone: Bone) -> V3 {
        self.bones[bone as usize].rig_rest
    }

    /// Every bone posed back to rest.
    pub fn reset_pose(&mut self) {
        for bone in &self.bones {
            let node = &mut self.scene.nodes[bone.rig];
            (node.position, node.turn) = (bone.rig_rest, Quat::IDENTITY);
        }
    }

    /// Takes the pose over to the model's own bones, and swings its springs.
    pub fn update(&mut self, delta: f64) {
        for (i, bone) in self.bones.iter().enumerate() {
            let posed = self.scene.turn(bone.rig);
            *self.scene.turn_mut(bone.raw) = bone.parent_turn.invert() * (posed * bone.parent_turn) * bone.rest_turn;
            if i == Bone::Hips as usize {
                let at = self.scene.world_position(bone.rig);
                let parent = self.scene.nodes[bone.raw].parent.map_or(Mat4::IDENTITY, |p| self.scene.world(p));
                self.scene.nodes[bone.raw].position = at.applied(&parent.invert());
            }
        }
        self.swing(delta);
    }

    /// The pose is done, and seen: the springs swing on from here.
    pub fn seen(&mut self) {
        let mut last: Option<(NodeId, Mat4)> = None;
        for spring in &mut self.springs {
            let world = match (self.scene.nodes[spring.bone].parent, last) {
                (Some(parent), Some((bone, world))) if bone == parent => &world * &self.scene.local(spring.bone),
                _ => self.scene.world(spring.bone),
            };
            spring.child_was = self.scene.nodes[spring.child].position.applied(&world);
            last = Some((spring.bone, world));
        }
    }

    fn swing(&mut self, delta: f64) {
        if delta <= 0.0 {
            return;
        }
        // Each hangs from the one before, whose place in the world is known.
        let mut last: Option<(NodeId, Mat4)> = None;
        for spring in &mut self.springs {
            let node = &self.scene.nodes[spring.bone];
            let parent = match (node.parent, &last) {
                (Some(parent), Some((bone, world))) if *bone == parent => *world,
                (Some(parent), _) => self.scene.world(parent),
                (None, _) => Mat4::IDENTITY,
            };
            let world = &parent * &self.scene.local(spring.bone);
            let at = world.position();
            // From where the bone now is to where its end was last seen: moved about, the
            // tail gives a little.
            let long = (at - spring.child_was).length();
            let rest = Mat4::compose(node.position, spring.rest, node.scale);
            let axis = spring.axis.directed(&rest).directed(&parent);
            let next = spring.tail + (spring.tail - spring.tail_before) * (1.0 - spring.drag) + axis * (spring.stiffness * delta) + spring.gravity_way * (spring.gravity * delta);
            let next = (next - at).normalize() * long + at;
            spring.tail_before = spring.tail;
            spring.tail = next;
            let back = (&parent * &rest).invert();
            let turn = spring.rest * Quat::between(spring.axis, next.applied(&back).normalize());
            *self.scene.turn_mut(spring.bone) = turn;
            last = Some((spring.bone, &parent * &self.scene.local(spring.bone)));
        }
    }

    /// Where a mesh's corners are, skinned, in its own frame: a box round them.
    pub fn bounds(&self, mesh: &Mesh, worlds: &[Mat4]) -> Box3 {
        let back = worlds[mesh.node].invert();
        let moves: Vec<Mat4> = self.joints.iter().zip(&self.joints_back).map(|(&joint, inverse)| &back * &(&worlds[joint] * inverse)).collect();
        let mut bounds = Box3::EMPTY;
        for ((p, joints), weights) in mesh.positions.iter().zip(&mesh.joints).zip(&mesh.weights) {
            let p = v3(p[0].into(), p[1].into(), p[2].into());
            let mut at = V3::ZERO;
            for (&joint, &weight) in joints.iter().zip(weights) {
                if weight != 0.0 {
                    at += p.applied(&moves[usize::from(joint)]) * f64::from(weight);
                }
            }
            bounds.add(at);
        }
        bounds
    }
}
