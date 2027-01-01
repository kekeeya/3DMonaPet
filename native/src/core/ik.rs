//! An arm reaching for a point: its two bones bent so the hand gets there.

use super::math::{DEG, Mat4, Quat, V3, v3};
use super::scene::{NodeId, Scene};

/// Shoulder to hand: the two bones that move, and the end that reaches.
#[derive(Clone, Copy, Debug)]
pub struct Chain {
    pub upper: NodeId,
    pub lower: NodeId,
    pub hand: NodeId,
}

/// Near full stretch, a tiny move of the target swings the elbow a long way,
/// so a cursor resting about there would make the arm twitch. Over the last
/// stretch, this share of the arm's length, the hand eases towards straight
/// instead, trailing the target slightly.
const SOFTNESS: f64 = 0.15;

/// The furthest an elbow bends, in degrees from straight: it never folds flat,
/// so the hand stops short of a target too close to the shoulder.
pub const MAX_ELBOW_BEND: f64 = 145.0;

/// The distance the hand actually goes, eased over the last stretch.
fn soften(distance: f64, length: f64) -> f64 {
    let softness = length * SOFTNESS;
    let start = length - softness;
    if distance <= start { distance } else { start + softness * (1.0 - (-(distance - start) / softness).exp()) }
}

const DOWN: V3 = v3(0.0, -1.0, 0.0);

/// A square frame with `forward` as its first axis and `normal`, made square to
/// it, as its second.
fn frame(forward: V3, normal: V3) -> Mat4 {
    let x = forward.normalize();
    let y = normal.project_on_plane(x).normalize();
    Mat4::basis(x, y, x.cross(y))
}

/// The turn carrying one frame (a direction and a normal) onto another.
fn turn_between(from: (V3, V3), to: (V3, V3)) -> Quat {
    Quat::of(&(&frame(to.0, to.1) * &frame(from.0, from.1).transpose()))
}

/// Bends a two-bone chain so the hand reaches `target` (in the world), with the
/// elbow on the side of `pole`. A target out of reach gets the arm stretched
/// straight towards it.
///
/// The elbow's place is worked out from the target and the pole alone, so the
/// answer moves smoothly with the target, straight arm included. Each bone is
/// then given a whole orientation (where it points, and the bend plane's
/// normal) rather than swung there by the shortest turn: swinging an arm hanging
/// down to point up is a half turn about any axis at all, and picking a
/// different one each frame makes the arm twitch.
///
/// `weight` blends from the chain's pose now (0) to the solution (1). Returns how
/// far the target is, as a share of the arm's length: above 1 it is out of reach.
pub fn reach(scene: &mut Scene, chain: Chain, target: V3, pole: V3, weight: f64) -> f64 {
    let Chain { upper, lower, hand } = chain;
    let (start_upper, start_lower) = (scene.turn(upper), scene.turn(lower));
    *scene.turn_mut(upper) = Quat::IDENTITY;
    *scene.turn_mut(lower) = Quat::IDENTITY;
    let (s, e, h) = (scene.world_position(upper), scene.world_position(lower), scene.world_position(hand));
    let (a, b) = (s.distance(e), e.distance(h));
    let distance = target.distance(s);

    // Where the hand will end: on the line to the target, within reach.
    let mut line = target - s;
    if line.length_sq() < 1e-12 {
        line = h - s;
    }
    let line = line.normalize();
    let closest = (a * a + b * b - 2.0 * a * b * ((180.0 - MAX_ELBOW_BEND) * DEG).cos()).sqrt();
    let d = soften(distance, a + b).min((a + b) * 0.999).max(closest);
    let t = line * d + s;

    // The elbow: out from the line towards the pole, where both bones fit.
    let mut towards = (pole - s).project_on_plane(line);
    if towards.length_sq() < 1e-10 {
        towards = DOWN.project_on_plane(line);
    }
    let towards = towards.normalize();
    let along = (a * a - b * b + d * d) / (2.0 * d);
    let out = (a * a - along * along).max(0.0).sqrt();
    let elbow = s + line * along + towards * out;

    // At rest: the bones along the arm, the bend plane facing back.
    let (rest_upper, rest_lower) = ((e - s).normalize(), (h - e).normalize());
    let mut rest_normal = rest_upper.cross(DOWN);
    if rest_normal.length_sq() < 1e-10 {
        rest_normal = v3(0.0, 0.0, -1.0);
    }
    let normal = line.cross(towards).normalize();
    let upper_turn = turn_between((rest_upper, rest_normal), ((elbow - s).normalize(), normal));
    let lower_turn = turn_between((rest_lower, rest_normal), ((t - elbow).normalize(), normal));
    scene.turn_in_world(upper, upper_turn);
    // The forearm already carries the upper arm's turn: what is left is added.
    scene.turn_in_world(lower, lower_turn * upper_turn.invert());

    if weight < 1.0 {
        *scene.turn_mut(upper) = start_upper.slerp(scene.turn(upper), weight);
        *scene.turn_mut(lower) = start_lower.slerp(scene.turn(lower), weight);
    }
    distance / (a + b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A left arm along +X, its bones 0.3 and 0.25 long.
    fn arm() -> (Scene, Chain) {
        let mut scene = Scene::default();
        let root = scene.add("root", None, v3(0.1, 1.2, 0.0), Quat::about(V3::Y, 0.3), V3::ONE);
        let upper = scene.add("upper", Some(root), v3(0.05, 0.0, 0.0), Quat::euler(0.2, -0.1, -1.1), V3::ONE);
        let lower = scene.add("lower", Some(upper), v3(0.3, 0.0, 0.0), Quat::euler(0.0, -0.4, 0.0), V3::ONE);
        let hand = scene.add("hand", Some(lower), v3(0.25, 0.0, 0.0), Quat::IDENTITY, V3::ONE);
        (scene, Chain { upper, lower, hand })
    }

    fn elbow_bend(scene: &Scene, c: Chain) -> f64 {
        let (s, e, h) = (scene.world_position(c.upper), scene.world_position(c.lower), scene.world_position(c.hand));
        (e - s).normalize().dot((h - e).normalize()).clamp(-1.0, 1.0).acos() / DEG
    }

    #[test]
    fn the_hand_gets_to_a_target_within_reach() {
        for offset in [v3(0.3, 0.1, 0.2), v3(0.1, -0.35, 0.1), v3(-0.2, 0.2, 0.25), v3(0.0, 0.4, 0.05)] {
            let (mut scene, chain) = arm();
            let target = scene.world_position(chain.upper) + offset;
            let pole = scene.world_position(chain.upper) + v3(0.2, -0.5, -0.3);
            let share = reach(&mut scene, chain, target, pole, 1.0);
            assert!(scene.world_position(chain.hand).distance(target) < 1e-6);
            assert!((share - offset.length() / 0.55).abs() < 1e-9);
        }
    }

    #[test]
    fn out_of_reach_it_stretches_straight_towards_the_target() {
        let (mut scene, chain) = arm();
        let shoulder = scene.world_position(chain.upper);
        let target = shoulder + v3(2.0, 1.0, 0.5);
        assert!(reach(&mut scene, chain, target, shoulder + DOWN, 1.0) > 1.0);
        let hand = scene.world_position(chain.hand) - shoulder;
        assert!(hand.normalize().distance((target - shoulder).normalize()) < 1e-6);
        assert!(hand.length() > 0.54);
    }

    #[test]
    fn the_elbow_goes_to_the_poles_side_and_never_folds_flat() {
        let (mut scene, chain) = arm();
        let shoulder = scene.world_position(chain.upper);
        reach(&mut scene, chain, shoulder + v3(0.3, 0.0, 0.0), shoulder + v3(0.1, -1.0, 0.0), 1.0);
        assert!(scene.world_position(chain.lower).y < shoulder.y - 0.05);
        reach(&mut scene, chain, shoulder + v3(0.01, 0.0, 0.0), shoulder + DOWN, 1.0);
        assert!(elbow_bend(&scene, chain) <= MAX_ELBOW_BEND + 1e-6);
    }

    #[test]
    fn a_target_moving_a_little_moves_the_arm_a_little() {
        let (mut scene, chain) = arm();
        let shoulder = scene.world_position(chain.upper);
        let mut last: Option<V3> = None;
        for i in 0..400 {
            let a = f64::from(i) * 0.01;
            let target = shoulder + v3(0.5 * a.cos(), 0.62 * a.sin(), 0.2);
            reach(&mut scene, chain, target, shoulder + v3(0.2, -0.5, -0.4), 1.0);
            let elbow = scene.world_position(chain.lower);
            if let Some(last) = last {
                assert!(elbow.distance(last) < 0.03, "at {a}");
            }
            last = Some(elbow);
        }
    }

    #[test]
    fn weight_blends_from_the_pose_it_had() {
        let (mut scene, chain) = arm();
        let (upper, hand) = (scene.turn(chain.upper), scene.world_position(chain.hand));
        let shoulder = scene.world_position(chain.upper);
        reach(&mut scene, chain, shoulder + v3(0.2, 0.3, 0.1), shoulder + DOWN, 0.0);
        assert!(scene.world_position(chain.hand).distance(hand) < 1e-9);
        assert!((scene.turn(chain.upper).dot(upper).abs() - 1.0).abs() < 1e-9);
    }
}
