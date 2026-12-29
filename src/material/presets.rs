use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Preset {
    Silt,
    Lichen,
    Steel,
    Blank,
}
impl Preset {
    pub const ALL: [Self; 4] = [Self::Silt, Self::Lichen, Self::Steel, Self::Blank];
    pub fn name(self) -> &'static str {
        match self {
            Self::Silt => "Silt",
            Self::Lichen => "Lichen",
            Self::Steel => "Weathered steel",
            Self::Blank => "Blank",
        }
    }
    pub fn graph(self) -> Graph {
        use Op::*;
        let mut g = Graph { name: self.name().to_owned(), ..Graph::default() };
        let mut node = |name: &str, op: Op, inputs: &[Id]| {
            let id = g.nodes.len() as Id + 1;
            let mut n = Node::new(id, op);
            n.inputs[..inputs.len()].copy_from_slice(inputs);
            n.name = name.into();
            g.nodes.push(n);
            id
        };
        let noise = |tile, octaves, seed, persistence| Noise {
            tile: UVec2::splat(tile),
            octaves,
            seed,
            persistence,
            ridge: 0.,
        };
        let levels = |black, white, exponent| Levels { black, white, exponent };
        let ramp = |lo: [f32; 3], hi: [f32; 3]| Ramp { low: lo.into(), high: hi.into() };
        let blend = |mode, factor| Op::Math { mode, factor };
        let outputs = match self {
            Self::Silt => {
                g.seed = 1851;
                g.metres = 0.66;
                g.depth_mm = 9.4;
                g.occlusion = 0.88;
                g.parameters = Vec2::new(0.23, 0.72);
                let flow = node(
                    "Runoff",
                    Noise { tile: UVec2::new(5, 7), seed: 437, octaves: 7, persistence: 0.56, ridge: 0.09 },
                    &[],
                );
                let tide = node(
                    "Undercut",
                    Noise { tile: UVec2::new(9, 7), seed: 197, octaves: 6, persistence: 0.59, ridge: 0.21 },
                    &[],
                );
                let uv = node("Meander", Warp { amount: Vec2::new(0.134, 0.077) }, &[0, flow, tide]);
                let crust = node(
                    "Dry plates",
                    Cells { tile: UVec2::new(9, 16), seed: 195, jitter: 0.99, pattern: Pattern::Cracks },
                    &[uv],
                );
                let crack = node("Fissures", levels(1., 0.838, 0.62), &[crust]);
                let pool = node("Low spots", levels(0.61, 0.32, 0.87), &[flow]);
                let exposed = node("Broken crust", blend(super::Math::Maximum, 1.), &[crack, pool]);
                let micro = node("Pores", noise(208, 3, 678, 0.73), &[]);
                let small = node(
                    "Silt",
                    Noise { tile: UVec2::new(71, 112), seed: 1, octaves: 4, persistence: 0.64, ridge: 0.39 },
                    &[],
                );
                let wave = node("Crumbled edges", Warp { amount: Vec2::new(0.009, 0.007) }, &[0, small, micro]);
                let gravel = node(
                    "Scree",
                    Cells { tile: UVec2::new(31, 26), seed: 704, jitter: 0.99, pattern: Pattern::Pebbles },
                    &[wave],
                );
                let rare = node("Stone tops", levels(0.31, 0.86, 0.89), &[gravel]);
                let grain = node("Loose fines", blend(super::Math::Overlay, 0.82), &[small, micro]);
                let broad = node(
                    "Mineral strata",
                    Noise { tile: UVec2::new(11, 18), seed: 235, octaves: 6, persistence: 0.64, ridge: 0.35 },
                    &[uv],
                );
                let frac = node("Grain", Parameter { slot: Knob::A }, &[]);
                let fabric = node("Compaction", Mix { strength: 1. }, &[broad, grain, frac]);
                let fracture = node("Dry channels", blend(super::Math::Multiply, 0.86), &[fabric, exposed]);
                let h = node("Cobbles", blend(super::Math::Add, 0.29), &[fracture, rare]);
                let ochre = node("Ochre", ramp([0.057, 0.02, 0.008], [0.41, 0.21, 0.084]), &[broad]);
                let under = node("Loam", ramp([0.017, 0.006, 0.003], [0.142, 0.066, 0.026]), &[grain]);
                let diffuse = node("Shallows", Mix { strength: 0.93 }, &[ochre, under, pool]);
                let mud = node("Crevices", blend(super::Math::Multiply, 0.74), &[diffuse, exposed]);
                let shale = node("Shale", ramp([0.099, 0.108, 0.086], [0.38, 0.31, 0.228]), &[tide]);
                let color = node("Embedded grit", Mix { strength: 0.85 }, &[mud, shale, rare]);
                let kb = node("Wetness", Parameter { slot: Knob::B }, &[]);
                let amount = node("Film", blend(super::Math::Multiply, 1.), &[kb, pool]);
                let wet = node("Film gloss", Value { value: 0.18 }, &[]);
                let dry = node("Dry granules", levels(-0.96, 1.07, 0.79), &[h]);
                let rough = node("Water", Mix { strength: 0.85 }, &[dry, wet, amount]);
                [color, h, rough, 0, 0, 0]
            }
            Self::Lichen => {
                g.metres = 0.3;
                g.depth_mm = 3.6;
                g.parameters = Vec2::new(0.58, 0.36);
                let body = node("Colony", noise(5, 7, 37, 0.63), &[]);
                let breakup = node("Edges", noise(15, 5, 887, 0.6), &[]);
                let warp = node("Outgrowth", Warp { amount: Vec2::new(0.11, 0.085) }, &[0, body, breakup]);
                let lobes = node(
                    "Frills",
                    Noise { tile: UVec2::new(24, 29), seed: 706, octaves: 5, persistence: 0.67, ridge: 0.83 },
                    &[warp],
                );
                let mix = node("Broken islands", blend(super::Math::Overlay, 0.69), &[body, breakup]);
                let raised = node("New growth", blend(super::Math::Overlay, 0.49), &[mix, lobes]);
                let alpha = node("Coverage", levels(0.418, 0.54, 0.83), &[raised]);
                let cups = node(
                    "Cups",
                    Cells { tile: UVec2::new(69, 59), seed: 224, jitter: 1., pattern: Pattern::Distance },
                    &[warp],
                );
                let dots = node("Spore tips", levels(0.22, 0.06, 1.1), &[cups]);
                let dew = node("Speckle", noise(185, 3, 195, 0.58), &[]);
                let grain = node("Ridges", blend(super::Math::Overlay, 0.41), &[lobes, dew]);
                let stems = node("Cover", blend(super::Math::Multiply, 0.88), &[grain, alpha]);
                let height = node("Raised tips", blend(super::Math::Add, 0.15), &[stems, dots]);
                let tone = node("Lobes", ramp([0.018, 0.033, 0.009], [0.33, 0.37, 0.098]), &[height]);
                let white = node("Silver tips", ramp([0.057, 0.078, 0.047], [0.57, 0.63, 0.394]), &[breakup]);
                let age = node("Age", Parameter { slot: Knob::A }, &[]);
                let tint = node("Silvering", Mix { strength: 0.78 }, &[tone, white, age]);
                let gold = node("Spores", Color { rgb: Vec3::new(0.51, 0.282, 0.034) }, &[]);
                let color = node("Bloom", Mix { strength: 0.9 }, &[tint, gold, dots]);
                let rough = node("Matte surface", levels(-1.08, 0.93, 0.77), &[grain]);
                [color, height, rough, 0, 0, alpha]
            }
            Self::Steel => {
                g.metres = 1.21;
                g.depth_mm = 2.9;
                let grain = node(
                    "Rolling marks",
                    Noise { tile: UVec2::new(7, 472), octaves: 2, seed: 9, persistence: 0.47, ridge: 0.27 },
                    &[],
                );
                let base = node("Ground metal", ramp([0.19, 0.184, 0.17], [0.52, 0.525, 0.504]), &[grain]);
                let worn = node("Patina", noise(5, 8, 512, 0.72), &[]);
                let rust = node("Rust", ramp([0.059, 0.013, 0.004], [0.38, 0.095, 0.028]), &[worn]);
                let mask = node("Exposed metal", levels(0.46, 0.39, 1.1), &[worn]);
                let color = node("Dulling", Mix { strength: 1. }, &[rust, base, mask]);
                let rough = node("Oxidation", levels(0.17, 0.64, 0.62), &[worn]);
                let height = node("Scratches", Mix { strength: 0.57 }, &[worn, grain, mask]);
                [color, height, rough, mask, 0, 0]
            }
            Self::Blank => [0; 6],
        };
        g.nodes[0].inputs = outputs.to_vec();
        g.arrange().expect("invalid built-in graph");
        g
    }
}
