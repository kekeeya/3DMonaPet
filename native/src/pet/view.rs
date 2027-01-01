//! How the model is seen: framed whole in its window, and window pixels turned
//! into places in the world and back.

use crate::core::math::{Box3, DEG, Mat4, V2, V3, v2, v3};
use crate::core::model::{Bone, Model};

/// How much the camera takes in from top to bottom, in degrees.
const FOV: f64 = 22.0;
/// Share of the window above the head, kept for effects.
const HEADROOM: f64 = 0.16;
/// Below the feet, room for the whirl a running pet runs on, so the window never
/// has to change for it.
const FOOTROOM: f64 = 0.125;

pub struct View {
    /// The window, in logical pixels.
    pub width: f64,
    pub height: f64,
    /// Where it is seen from, looking straight back (−Z).
    pub eye: V3,
    /// Depth of the model, where window pixels are turned into world positions.
    pub depth: f64,
}

/// Half of what is seen from top to bottom, a metre off.
fn half() -> f64 {
    (FOV * DEG / 2.0).tan()
}

impl View {
    pub fn new(width: f64, height: f64) -> View {
        View { width, height, eye: V3::ZERO, depth: 5.0 }
    }

    fn aspect(&self) -> f64 {
        self.width / self.height
    }

    /// Frames the whole model, feet on the bottom of the window and room above
    /// the head.
    pub fn frame(&mut self, bounds: &Box3) {
        let (size, center) = (bounds.size(), bounds.center());
        // Fit height with the headroom, and width for the given aspect.
        let visible = size.y / (1.0 - HEADROOM - FOOTROOM);
        let fit_height = visible / 2.0 / half();
        let fit_width = (size.x * 1.1) / 2.0 / half() / self.aspect();
        self.depth = fit_height.max(fit_width);
        let shown = 2.0 * self.depth * half();
        // Framed at its front: anything nearer than the framing plane looks
        // bigger and lower, and a long tail puts the middle well behind the feet.
        self.eye = v3(center.x, bounds.min.y - shown * FOOTROOM + shown / 2.0, bounds.max.z + self.depth);
    }

    /// World units per window pixel, at the model's depth.
    pub fn per_pixel(&self) -> f64 {
        (2.0 * self.depth * half()) / self.height
    }

    /// A world position in window pixels.
    pub fn to_window(&self, world: V3) -> V2 {
        let to = world - self.eye;
        let far = -to.z * half();
        v2((to.x / (far * self.aspect()) + 1.0) / 2.0 * self.width, (1.0 - to.y / far) / 2.0 * self.height)
    }

    /// Which way from the eye a window position is.
    fn ray(&self, at: V2) -> V3 {
        let (x, y) = ((at.x / self.width) * 2.0 - 1.0, -(at.y / self.height) * 2.0 + 1.0);
        v3(x * half() * self.aspect(), y * half(), -1.0).normalize()
    }

    /// The world point under a window position, at depth `z`.
    pub fn at_depth(&self, at: V2, z: f64) -> V3 {
        let ray = self.ray(at);
        self.eye + ray * ((self.eye.z - z) / (-ray.z).max(0.1))
    }

    /// The point under the cursor at the model's depth, brought forward to the
    /// screen, where the cursor really is.
    pub fn on_screen(&self, at: V2) -> V3 {
        let ray = self.ray(at);
        let on_model = self.eye + ray * (self.depth / (-ray.z).max(0.1));
        v3(on_model.x, on_model.y, self.eye.z)
    }

    /// From the world to what the graphics card draws (x and y from −1 to 1, depth
    /// from 0 to 1), as columns.
    pub fn clip(&self) -> Mat4 {
        &Mat4::perspective(FOV, self.aspect(), 0.1, 50.0) * &Mat4::translation(-self.eye)
    }
}

/// The model's bounds as it stands: every mesh that is with the body. A mesh
/// clear of the skeleton's own bounds, grown all round, is left out rather than
/// shrinking the pet to a speck.
pub fn measure(model: &Model) -> Box3 {
    let mut worlds = Vec::new();
    model.scene.all_worlds(&mut worlds);
    let mut skeleton = Box3::EMPTY;
    Bone::ALL.iter().for_each(|&bone| skeleton.add(worlds[model.raw(bone)].position()));
    // Grown evenly by its tallest side: a skeleton is flat front to back, and a
    // chibi head reaches far above the head bone.
    let size = skeleton.size();
    let around = skeleton.grown(size.x.max(size.y).max(size.z));
    let mut bounds = Box3::EMPTY;
    for mesh in &model.meshes {
        let own = model.bounds(mesh, &worlds).applied(&worlds[mesh.node]);
        if own.meets(&around) {
            bounds.union(&own);
        }
    }
    if bounds.is_empty() { skeleton } else { bounds }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_and_world_go_back_and_forth() {
        let mut view = View::new(476.0, 437.0);
        view.frame(&Box3 { min: v3(-0.4, 0.0, -0.6), max: v3(0.4, 1.2, 0.3) });
        for at in [v2(10.0, 20.0), v2(238.0, 218.5), v2(400.0, 430.0)] {
            assert!(view.to_window(view.at_depth(at, 0.3)).distance(at) < 1e-9);
            assert!(view.to_window(view.at_depth(at, -0.2)).distance(at) < 1e-9);
        }
        // The feet above the footroom, the head below the headroom.
        assert!((view.to_window(v3(0.0, 0.0, 0.3)).y - 437.0 * (1.0 - FOOTROOM)).abs() < 1e-9);
        assert!((view.to_window(v3(0.0, 1.2, 0.3)).y - 437.0 * HEADROOM).abs() < 1e-9);
    }

    #[test]
    fn the_card_puts_things_where_the_window_does() {
        let mut view = View::new(352.0, 436.0);
        view.frame(&Box3 { min: v3(-0.4, 0.0, -0.6), max: v3(0.4, 1.2, 0.3) });
        let p = v3(0.2, 0.7, 0.1);
        let clip = p.applied(&view.clip());
        let at = view.to_window(p);
        assert!((((clip.x + 1.0) / 2.0) * view.width - at.x).abs() < 1e-9);
        assert!((((1.0 - clip.y) / 2.0) * view.height - at.y).abs() < 1e-9);
        assert!(clip.z > 0.0 && clip.z < 1.0);
    }
}
