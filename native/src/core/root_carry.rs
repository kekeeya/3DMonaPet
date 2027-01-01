//! The skeleton's root, the bone above the hips, where part of the mesh hangs
//! (Mona's crotch): no motion moves it, so left behind as the hips sit down, it
//! tears the mesh there. Each frame it is carried along with the hips, as if one
//! with them: it takes their move from rest, and they stay at rest under it, so
//! everything below ends up where it was.

use super::math::Mat4;
use super::model::{Bone, Model};
use super::scene::NodeId;

pub struct RootCarry {
    root: NodeId,
    hips: NodeId,
    root_rest: Mat4,
    hips_rest: Mat4,
}

fn place(model: &mut Model, id: NodeId, at: &Mat4) {
    let node = &mut model.scene.nodes[id];
    (node.position, node.turn, node.scale) = at.decompose();
}

impl RootCarry {
    /// For a model at rest.
    pub fn of(model: &Model) -> Option<RootCarry> {
        let hips = model.raw(Bone::Hips);
        let root = model.scene.nodes[hips].parent?;
        Some(RootCarry { root, hips, root_rest: model.scene.local(root), hips_rest: model.scene.local(hips) })
    }

    /// Updates the model, its root carried with the hips.
    pub fn update(&self, model: &mut Model, delta: f64) {
        // Back at rest first: the model's own update places the hips against it.
        place(model, self.root, &self.root_rest);
        model.update(delta);
        let hips = model.scene.local(self.hips);
        place(model, self.root, &(&(&self.root_rest * &hips) * &self.hips_rest.invert()));
        place(model, self.hips, &self.hips_rest);
    }
}
