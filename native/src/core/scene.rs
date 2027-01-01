//! The model's bones and other parts, each hung from another.

use super::math::{Mat4, Quat, V3};

pub type NodeId = usize;

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub position: V3,
    pub turn: Quat,
    pub scale: V3,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub nodes: Vec<Node>,
}

impl Scene {
    pub fn add(&mut self, name: &str, parent: Option<NodeId>, position: V3, turn: Quat, scale: V3) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(Node { name: name.into(), parent, children: Vec::new(), position, turn, scale });
        if let Some(parent) = parent {
            self.nodes[parent].children.push(id);
        }
        id
    }

    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.nodes.iter().position(|node| node.name == name)
    }

    pub fn turn(&self, id: NodeId) -> Quat {
        self.nodes[id].turn
    }

    pub fn turn_mut(&mut self, id: NodeId) -> &mut Quat {
        &mut self.nodes[id].turn
    }

    pub fn local(&self, id: NodeId) -> Mat4 {
        let node = &self.nodes[id];
        Mat4::compose(node.position, node.turn, node.scale)
    }

    /// Where it is in the world, by all it hangs from, as they are now.
    pub fn world(&self, id: NodeId) -> Mat4 {
        let mut world = self.local(id);
        let mut at = id;
        // From the root down, as three.js multiplies them, but for rounding.
        while let Some(parent) = self.nodes[at].parent {
            world = &self.local(parent) * &world;
            at = parent;
        }
        world
    }

    pub fn world_position(&self, id: NodeId) -> V3 {
        self.world(id).position()
    }

    pub fn world_turn(&self, id: NodeId) -> Quat {
        self.world(id).turn()
    }

    /// The world's turn of what it hangs from.
    pub fn parent_turn(&self, id: NodeId) -> Quat {
        self.nodes[id].parent.map_or(Quat::IDENTITY, |parent| self.world_turn(parent))
    }

    /// Turns it by `turn`, given in the world, from its turn now.
    pub fn turn_in_world(&mut self, id: NodeId, turn: Quat) {
        let parent = self.parent_turn(id);
        let node = &mut self.nodes[id];
        node.turn = parent.invert() * turn * parent * node.turn;
    }

    /// Where every part is in the world; `out` is as long as there are parts.
    /// (Every part comes after the one it hangs from.)
    pub fn all_worlds(&self, out: &mut Vec<Mat4>) {
        out.clear();
        for id in 0..self.nodes.len() {
            let local = self.local(id);
            let world = match self.nodes[id].parent {
                Some(parent) => &out[parent] * &local,
                None => local,
            };
            out.push(world);
        }
    }
}
