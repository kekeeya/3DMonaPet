//! Irises that look about inside their eye whites, and eyelids drawn over both,
//! the model having none.

use super::math::{Box3, Mat4, Quat, V2, V3, V3 as Color, eased, v2, v3};
use super::model::{Bone, Eye, Model};
use super::scene::NodeId;

/// How far an iris travels at most, as a share of the model's height.
const REACH: f64 = 0.025;
/// How far the target is from the head, as a share of the model's height, when
/// the eyes look their furthest.
const FULL_TURN: f64 = 0.35;
/// How far an iris comes forward for each metre it moves across: an eye white
/// curves back towards its edges, and a flat iris moved across it would dip
/// behind it.
const RISE: f64 = 0.3;
/// How fast the irises follow, as a time constant in seconds.
const LAG: f64 = 0.06;

/// Each iris is moved across its eye white by the bone that carries it, so the
/// edge of the white crops it as it goes. They can be hidden: blank eyes.
pub struct Irises {
    bones: Vec<(NodeId, V3)>,
    head: NodeId,
    body: NodeId,
    rest_head: Quat,
    rest_body: Quat,
    offset: V2,
    reach: f64,
    /// How far the target is when the eyes look their furthest.
    span: f64,
    pub hidden: bool,
}

impl Irises {
    /// The irises of a model, its bones those that carry most of each one's mesh.
    /// For the model at rest, facing +Z, `height` tall.
    pub fn find(model: &Model, height: f64) -> Option<Irises> {
        let mut bones: Vec<(NodeId, V3)> = Vec::new();
        for mesh in model.meshes.iter().filter(|mesh| mesh.eye == Some(Eye::Clipped)) {
            let mut share = vec![0.0; model.joints.len()];
            for (joints, weights) in mesh.joints.iter().zip(&mesh.weights) {
                for (&joint, &weight) in joints.iter().zip(weights) {
                    share[usize::from(joint)] += f64::from(weight);
                }
            }
            let (most, _) = share.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
            let bone = model.joints[most];
            if !bones.iter().any(|&(other, _)| other == bone) {
                bones.push((bone, model.scene.nodes[bone].position));
            }
        }
        let (head, body) = (model.raw(Bone::Head), model.raw(Bone::Hips));
        (!bones.is_empty()).then(|| Irises {
            bones,
            head,
            body,
            rest_head: model.scene.world_turn(head),
            rest_body: model.scene.world_turn(body),
            offset: V2::default(),
            reach: height * REACH,
            span: height * FULL_TURN,
            hidden: false,
        })
    }

    /// Looks towards `target` (in the world, at about the head's depth: where the
    /// cursor is beside the pet) as far as `strength` (0 to 1) lets, easing there.
    /// Called after the model's bones are posed for the frame.
    pub fn update(&mut self, model: &mut Model, delta: f64, target: V3, strength: f64, hidden: bool, eager: f64) {
        self.hidden = hidden;
        // Where the target is from the head, seen from the body: the eyes look the
        // way the body would have to turn, past where the head has turned.
        let head = model.scene.world(self.head);
        let turn = model.scene.world_turn(self.body) * self.rest_body.invert();
        let to = (target - head.position()).turned(turn.invert());
        // Eager, they go to the edge for a target that much nearer.
        let mut want = v2(to.x * eager / self.span, to.y * eager / self.span);
        // Round, not square: as far in a diagonal as straight across.
        if want.length() > 1.0 {
            want = want * (1.0 / want.length());
        }
        self.offset = self.offset.lerp(want * (strength * self.reach), eased(delta, LAG));

        // Across the face as the head now is.
        let turn = head.turn() * self.rest_head.invert();
        let across = V3::X.turned(turn) * self.offset.x + V3::Y.turned(turn) * self.offset.y + V3::Z.turned(turn) * (self.offset.length() * RISE);
        for &(bone, rest) in &self.bones {
            let Some(parent) = model.scene.nodes[bone].parent else { continue };
            let parent = model.scene.world(parent);
            model.scene.nodes[bone].position = (rest.applied(&parent) + across).applied(&parent.invert());
        }
    }
}

/// How long a blink takes to close, stay shut and open again, in seconds: quick,
/// as in the cat's game.
const BLINK_CLOSE: f64 = 0.08;
const BLINK_SHUT: f64 = 0.06;
const BLINK_OPEN: f64 = 0.12;
/// The lid line when open: far above anything.
const OPEN: f64 = 1e9;
/// Dozing, the eyes are shut as in the cat's game: the whites left blank but for
/// a thick line of the lid's colour across each, this far down from their top at
/// its middle and this thick; arched up in the middle by this much, and rising
/// this much more to the eye's outer edge than to its inner; all as shares of
/// the eyes' height.
const DOZE_LINE_AT: f64 = 0.4;
const DOZE_LINE: f64 = 0.14;
const DOZE_ARCH: f64 = 0.08;
const DOZE_TILT: f64 = 0.1;
/// The colour of the lids, as the screen shows it: a shade lighter than the head
/// round the eyes, so the shut eyes still show, as in the game.
pub const LID_COLOR: Color = v3(0x30 as f64 / 255.0, 0x34 as f64 / 255.0, 0x3d as f64 / 255.0);

/// What the lids are drawn by, over the eye whites and irises.
#[derive(Clone, Copy, Debug)]
pub struct Lids {
    /// All above this plane (which way is up, and how high) is the lid.
    pub plane: [f64; 4],
    /// Dozing, the line across the shut eyes, drawn in a frame that turns with the
    /// head from where it is at rest, centred between the eyes (x across, y up).
    pub line_frame: Mat4,
    /// Where each eye's middle is across and how far it reaches either side, how
    /// high the line runs at the middle, and half its thickness (none: no line).
    pub line: [f64; 4],
    /// How much it tilts and arches.
    pub line_bend: [f64; 2],
}

/// Eyelids: a lid of the head's colour drawn down over the eyes from their top
/// edge, shading all above a line that follows the head.
pub struct Eyelids {
    pub lids: Lids,
    head: NodeId,
    /// The top and bottom of the eyes, in the head's frame.
    top: V3,
    bottom: V3,
    /// The middle between the eyes from the head, at rest, in the world.
    middle: V3,
    rest_head: Quat,
    /// Seconds into the blink under way; none: open.
    blink_at: Option<f64>,
    /// Dozing: the eyes shut, blank but for a line across. The irises are left
    /// for the caller to hide.
    pub dozing: bool,
    want_doze: bool,
    /// Half the dozing line's thickness.
    line_half: f64,
}

impl Eyelids {
    /// The lids of a model at rest.
    pub fn find(model: &Model) -> Option<Eyelids> {
        let mut worlds = Vec::new();
        model.scene.all_worlds(&mut worlds);
        let whites = || model.meshes.iter().filter(|mesh| mesh.eye == Some(Eye::Mask));
        let corner = |p: &[f32; 3]| v3(p[0].into(), p[1].into(), p[2].into());
        // How high the eye whites reach, measured in the head's frame.
        let mut bounds = Box3::EMPTY;
        for mesh in whites() {
            let mut own = Box3::EMPTY;
            mesh.positions.iter().for_each(|p| own.add(corner(p)));
            bounds.union(&own.applied(&worlds[mesh.node]));
        }
        if bounds.is_empty() {
            return None;
        }
        let middle = bounds.center();
        // Each eye's reach across, from the middle: from the corners of the whites
        // on one side.
        let (mut inner, mut outer) = (f64::INFINITY, 0.0f64);
        for mesh in whites() {
            for p in &mesh.positions {
                let x = corner(p).applied(&worlds[mesh.node]).x - middle.x;
                if x > 0.0 {
                    (inner, outer) = (inner.min(x), outer.max(x));
                }
            }
        }
        let head = model.raw(Bone::Head);
        let to_head = worlds[head].invert();
        let height = bounds.max.y - bounds.min.y;
        let seen = outer > inner;
        Some(Eyelids {
            lids: Lids {
                plane: [0.0, 1.0, 0.0, OPEN],
                line_frame: Mat4::IDENTITY,
                line: if seen { [(inner + outer) / 2.0, (outer - inner) / 2.0, bounds.max.y - middle.y - DOZE_LINE_AT * height, 0.0] } else { [0.0; 4] },
                line_bend: if seen { [DOZE_TILT * height / 2.0, DOZE_ARCH * height] } else { [0.0; 2] },
            },
            head,
            top: v3(middle.x, bounds.max.y, middle.z).applied(&to_head),
            bottom: v3(middle.x, bounds.min.y, middle.z).applied(&to_head),
            middle: middle - worlds[head].position(),
            rest_head: worlds[head].turn(),
            blink_at: None,
            dozing: false,
            want_doze: false,
            line_half: if seen { DOZE_LINE * height / 2.0 } else { 0.0 },
        })
    }

    /// Starts a blink, unless one is under way.
    pub fn blink(&mut self) {
        self.blink_at.get_or_insert(0.0);
    }

    /// Dozes off, or wakes: the eyes blink shut into it, and out.
    pub fn doze(&mut self, on: bool) {
        if on != self.want_doze {
            self.want_doze = on;
            self.blink_at = Some(0.0);
        }
    }

    /// Moves the lids along, the head posed for the frame.
    pub fn update(&mut self, model: &Model, delta: f64) {
        let mut closed = 0.0;
        if let Some(at) = &mut self.blink_at {
            *at += delta;
            let t = *at;
            // Shut: into a doze, or out of it, behind the lids.
            if t >= BLINK_CLOSE {
                self.dozing = self.want_doze;
            }
            if t < BLINK_CLOSE {
                closed = t / BLINK_CLOSE;
            } else if t < BLINK_CLOSE + BLINK_SHUT {
                closed = 1.0;
            } else if t < BLINK_CLOSE + BLINK_SHUT + BLINK_OPEN {
                closed = 1.0 - (t - BLINK_CLOSE - BLINK_SHUT) / BLINK_OPEN;
            } else {
                self.blink_at = None;
            }
        }
        self.lids.plane[3] = OPEN;
        self.lids.line[3] = 0.0;
        if closed <= 0.0 && !self.dozing {
            return;
        }
        let head = model.scene.world(self.head);
        let turn = head.turn() * self.rest_head.invert();
        if self.dozing {
            // The world as seen from between the eyes, turned with the head.
            self.lids.line_frame = (&Mat4::compose(head.position(), turn, V3::ONE) * &Mat4::translation(self.middle)).invert();
            self.lids.line[3] = self.line_half;
        }
        if closed <= 0.0 {
            return;
        }
        // Eased, so the lid starts and stops softly; a hair past the bottom when shut.
        let k = closed * closed * (3.0 - 2.0 * closed) * 1.05;
        let at = self.top.lerp(self.bottom, k).applied(&head);
        let up = V3::Y.turned(turn);
        self.lids.plane = [up.x, up.y, up.z, up.dot(at)];
    }
}
