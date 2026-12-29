//! Artist-authored material networks. Graphs are ordinary project assets.
//! Studio and the command-line cooker compile the same typed operation set.
mod compiler;
mod display;
pub use display::Display;
mod files;
mod presets;
mod raster;
pub use compiler::Program;
pub use files::{Document, Receipt, dependencies, maps};
pub use presets::Preset;
pub use raster::{Baker, Images};

use crate::scene::Id;
use anyhow::{Context, Result, bail, ensure};
use glam::{UVec2, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

macro_rules! choices {
    ($name:ident, $($value:ident),+) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
        pub enum $name { $($value),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$value),+];
            pub fn label(self) -> &'static str { match self { $(Self::$value=>stringify!($value)),+ } }
        }
    }
}
choices!(Output, Color, Height, Roughness, Metal, Occlusion, Opacity);
choices!(Component, Color, Red, Green, Blue, Alpha, Luma);
choices!(Pattern, Facets, Cracks, Distance, Pebbles);
choices!(Math, Multiply, Add, Subtract, Difference, Minimum, Maximum, Screen, Overlay, Power);
choices!(Knob, A, B);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Color,
    Value,
    Coordinate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Op {
    Surface,
    Color { rgb: Vec3 },
    Value { value: f32 },
    Parameter { slot: Knob },
    Texture { path: String, channel: Component },
    Transform { tile: UVec2, offset: Vec2, turn: u32 },
    Warp { amount: Vec2 },
    Noise { tile: UVec2, octaves: u32, seed: u32, persistence: f32, ridge: f32 },
    Cells { tile: UVec2, seed: u32, jitter: f32, pattern: Pattern },
    Ramp { low: Vec3, high: Vec3 },
    Levels { black: f32, white: f32, exponent: f32 },
    Math { mode: Math, factor: f32 },
    Mix { strength: f32 },
    Instance { graph: String, channel: Output },
}
impl Op {
    pub fn menu() -> Vec<Self> {
        vec![
            Self::Color { rgb: Vec3::new(0.39, 0.19, 0.07) },
            Self::Value { value: 0.5 },
            Self::Parameter { slot: Knob::A },
            Self::Texture { path: String::new(), channel: Component::Color },
            Self::Transform { tile: UVec2::splat(2), offset: Vec2::ZERO, turn: 0 },
            Self::Warp { amount: Vec2::splat(0.08) },
            Self::Noise { tile: UVec2::splat(6), octaves: 5, seed: 1, persistence: 0.54, ridge: 0. },
            Self::Cells { tile: UVec2::splat(12), seed: 17, jitter: 0.91, pattern: Pattern::Pebbles },
            Self::Levels { black: 0.23, white: 0.78, exponent: 1. },
            Self::Ramp { low: Vec3::new(0.029, 0.013, 0.006), high: Vec3::new(0.49, 0.27, 0.115) },
            Self::Math { mode: Math::Multiply, factor: 1. },
            Self::Mix { strength: 1. },
            Self::Instance { graph: String::new(), channel: Output::Color },
        ]
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::Surface => "Surface",
            Self::Color { .. } => "Color",
            Self::Value { .. } => "Value",
            Self::Parameter { .. } => "Parameter",
            Self::Texture { .. } => "Image",
            Self::Transform { .. } => "UV transform",
            Self::Warp { .. } => "Warp",
            Self::Noise { .. } => "Noise",
            Self::Cells { .. } => "Cells",
            Self::Levels { .. } => "Levels",
            Self::Ramp { .. } => "Color ramp",
            Self::Math { .. } => "Math",
            Self::Mix { .. } => "Mix",
            Self::Instance { .. } => "Subgraph",
        }
    }
    pub fn signal(&self) -> Signal {
        match self {
            Self::Transform { .. } | Self::Warp { .. } => Signal::Coordinate,
            Self::Color { .. }
            | Self::Texture { channel: Component::Color, .. }
            | Self::Ramp { .. }
            | Self::Math { .. }
            | Self::Mix { .. }
            | Self::Instance { channel: Output::Color, .. } => Signal::Color,
            _ => Signal::Value,
        }
    }
    pub fn pins(&self) -> &'static [(&'static str, Signal)] {
        use Signal::*;
        match self {
            Self::Surface => &[
                ("Color", Color),
                ("Height", Value),
                ("Roughness", Value),
                ("Metal", Value),
                ("Occlusion", Value),
                ("Opacity", Value),
            ],
            Self::Color { .. } | Self::Value { .. } | Self::Parameter { .. } => &[],
            Self::Texture { .. } | Self::Transform { .. } | Self::Noise { .. } | Self::Cells { .. } => {
                &[("UV", Coordinate)]
            }
            Self::Warp { .. } => &[("UV", Coordinate), ("X", Value), ("Y", Value)],
            Self::Ramp { .. } | Self::Levels { .. } => &[("Input", Value)],
            Self::Math { .. } => &[("A", Color), ("B", Color)],
            Self::Mix { .. } => &[("A", Color), ("B", Color), ("Mask", Value)],
            Self::Instance { .. } => &[("UV", Coordinate), ("A", Value), ("B", Value)],
        }
    }
    fn valid(&self) -> bool {
        let unit = |x: &f32| (0.0..=1.).contains(x);
        let tile_ok = |v: &UVec2| v.min_element() > 0 && v.max_element() <= 8192;
        let rgb_ok = |v: &Vec3| v.is_finite() && v.min_element() >= 0. && v.max_element() <= 1.;
        match self {
            Self::Color { rgb } => rgb_ok(rgb),
            Self::Value { value } => (-128.0..=128.).contains(value),
            Self::Transform { tile, offset, turn } => {
                tile_ok(tile) && offset.is_finite() && offset.abs().max_element() <= 32. && *turn < 4
            }
            Self::Warp { amount } => amount.is_finite() && amount.abs().max_element() <= 16.,
            Self::Noise { tile, octaves, persistence, ridge, .. } => {
                tile_ok(tile) && (1..=10).contains(octaves) && unit(persistence) && unit(ridge)
            }
            Self::Cells { tile, jitter, .. } => tile_ok(tile) && unit(jitter),
            Self::Ramp { low, high } => rgb_ok(low) && rgb_ok(high),
            Self::Levels { black, white, exponent } => {
                black.abs() <= 128. && white.abs() <= 128. && (0.01..=16.).contains(exponent)
            }
            Self::Math { factor, .. } => unit(factor),
            Self::Mix { strength } => unit(strength),
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: Id,
    pub name: String,
    pub position: Vec2,
    pub op: Op,
    /// One source ID per pin. Zero uses the pin's built-in default.
    pub inputs: Vec<Id>,
}
impl Node {
    pub fn new(id: Id, op: Op) -> Self {
        Self { id, name: op.label().to_owned(), position: Vec2::ZERO, inputs: vec![0; op.pins().len()], op }
    }
    pub fn extent(&self) -> Vec2 {
        Vec2::new(176., (65. + self.inputs.len() as f32 * 21.).max(104.))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub name: String,
    pub side: u32,
    pub metres: f32,
    pub depth_mm: f32,
    pub occlusion: f32,
    pub seed: u32,
    pub parameters: Vec2,
    pub nodes: Vec<Node>,
}
impl Default for Graph {
    fn default() -> Self {
        Self {
            name: "New surface".into(),
            side: 1024,
            metres: 1.,
            depth_mm: 8.,
            occlusion: 0.68,
            seed: 317,
            parameters: Vec2::splat(0.5),
            nodes: vec![Node::new(1, Op::Surface)],
        }
    }
}
pub const MAX_NODES: usize = 192;
impl Graph {
    pub fn node(&self, id: Id) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: Id) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn add(&mut self, op: Op, position: Vec2) -> Result<Id> {
        ensure!(self.nodes.len() < MAX_NODES, "A surface can contain up to {MAX_NODES} nodes");
        ensure!(op != Op::Surface, "The surface already has an output");
        let id =
            self.nodes.iter().map(|n| n.id).max().unwrap_or(1).checked_add(1).context("No more node IDs")?;
        let mut node = Node::new(id, op);
        node.position = position;
        self.nodes.push(node);
        Ok(id)
    }
    pub fn remove(&mut self, id: Id) {
        if id == 0 || id == 1 {
            return;
        }
        self.nodes.retain(|n| n.id != id);
        for node in &mut self.nodes {
            for input in &mut node.inputs {
                if *input == id {
                    *input = 0;
                }
            }
        }
    }
    pub fn connect(&mut self, src: Id, dest: Id, pin: usize) -> Result<()> {
        ensure!(src == 0 || (src != 1 && self.node(src).is_some()), "Choose a source with an output socket");
        let link = self.node_mut(dest).and_then(|n| n.inputs.get_mut(pin)).context("Missing socket")?;
        let old = std::mem::replace(link, src);
        if let Err(err) = self.order() {
            self.node_mut(dest).unwrap().inputs[pin] = old;
            return Err(err);
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.side.is_power_of_two() && (64..=4096).contains(&self.side),
            "Select a power of two from 64 to 4096"
        );
        ensure!(
            (0.001..=4096.).contains(&self.metres)
                && (0.0..=5000.).contains(&self.depth_mm)
                && (0.0..=4.).contains(&self.occlusion)
                && self.parameters.is_finite()
                && self.parameters.abs().max_element() <= 128.,
            "Check material size, depth, occlusion and parameters"
        );
        self.order()?;
        Ok(())
    }
    /// Leaves before consumers regardless of serialization order. Check
    /// disconnected nodes too, since an artist can rewire them at any time.
    fn order(&self) -> Result<Vec<Id>> {
        ensure!((1..=MAX_NODES).contains(&self.nodes.len()), "Invalid number of surface nodes");
        let mut table = HashMap::new();
        for n in &self.nodes {
            ensure!(n.id != 0 && table.insert(n.id, n).is_none(), "Duplicate or zero node ID");
            ensure!((n.id == 1) == (n.op == Op::Surface), "The only Surface output must have ID 1");
            ensure!(
                n.inputs.len() == n.op.pins().len() && n.position.is_finite() && n.op.valid(),
                "Invalid inputs or settings on {}",
                n.name
            );
        }
        ensure!(table.contains_key(&1), "Missing Surface output");
        fn visit(
            id: Id,
            table: &HashMap<Id, &Node>,
            path: &mut HashSet<Id>,
            done: &mut HashSet<Id>,
            out: &mut Vec<Id>,
        ) -> Result<()> {
            if id == 0 || done.contains(&id) {
                return Ok(());
            }
            let n = table.get(&id).with_context(|| format!("Missing node {id}"))?;
            if !path.insert(id) {
                bail!("Connection creates a cycle at {}", n.name);
            }
            for &src in &n.inputs {
                ensure!(src != 1, "Surface is an output only");
                visit(src, table, path, done, out)?;
            }
            path.remove(&id);
            done.insert(id);
            out.push(id);
            Ok(())
        }
        let (mut path, mut done, mut list) = (HashSet::new(), HashSet::new(), vec![]);
        visit(1, &table, &mut path, &mut done, &mut list)?;
        for n in &self.nodes {
            visit(n.id, &table, &mut path, &mut done, &mut list)?;
        }
        Ok(list)
    }
    pub fn arrange(&mut self) -> Result<()> {
        let order = self.order()?;
        let mut depth = HashMap::from([(1, 0usize)]);
        let mut columns: Vec<Vec<Id>> = Vec::new();
        for &id in order.iter().rev() {
            let d = *depth.get(&id).unwrap_or(&1);
            while columns.len() <= d {
                columns.push(vec![]);
            }
            columns[d].push(id);
            for &src in &self.node(id).unwrap().inputs {
                depth.entry(src).and_modify(|v| *v = (*v).max(d + 1)).or_insert(d + 1);
            }
        }
        for (x, ids) in columns.into_iter().enumerate() {
            let mut y = ids.iter().map(|&id| self.node(id).unwrap().extent().y + 61.).sum::<f32>() * -0.5;
            for id in ids.into_iter().rev() {
                let node = self.node_mut(id).unwrap();
                node.position = Vec2::new(-247. * x as f32, y);
                y += node.extent().y + 61.;
            }
        }
        Ok(())
    }
}
