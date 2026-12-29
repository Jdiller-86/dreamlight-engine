//! Convert a graph to straight-line WGSL. Values live in a separate buffer
//! so tweaking a slider reuses the pipeline. No asset text becomes WGSL.
use super::*;
use crate::{project, scene::resolve};
use std::{collections::BTreeSet, path::Path};

pub struct Program {
    pub source: String,
    pub parameters: Vec<[f32; 4]>,
    pub textures: Vec<String>,
    pub dependencies: BTreeSet<String>,
    pub alpha: bool,
    pub(super) swatches: Vec<Id>,
    pub(super) weight: u32,
}
struct Builder<'a> {
    root: &'a Path,
    program: Program,
    sequence: usize,
    gallery: bool,
    stack: Vec<String>,
    instances: HashMap<(String, [String; 3]), [String; 6]>,
}
fn scalar(v: &str) -> String {
    format!("gray({v})")
}
fn vec(v: &str) -> String {
    format!("vec3f({v})")
}

impl Program {
    pub fn validate(&self) -> Result<()> {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        let module = naga::front::wgsl::parse_str(&self.source)
            .map_err(|e| anyhow::anyhow!("{}", e.emit_to_string(&self.source)))?;
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .map_err(|e| anyhow::anyhow!("{}", e.emit_to_string(&self.source)))?;
        Ok(())
    }
    /// A solo request compiles just the selected branch, even for an
    /// unconnected work in progress.
    pub fn compile(root: &Path, key: &str, graph: &Graph, solo: Option<Id>) -> Result<Self> {
        Self::build(root, key, graph, solo, false)
    }
    pub(super) fn build(
        root: &Path,
        key: &str,
        graph: &Graph,
        solo: Option<Id>,
        gallery: bool,
    ) -> Result<Self> {
        let mut b = Builder {
            root,
            gallery,
            sequence: 0,
            stack: vec![key.to_owned()],
            instances: HashMap::new(),
            program: Program {
                source: String::new(),
                parameters: vec![],
                textures: vec![],
                dependencies: BTreeSet::new(),
                alpha: false,
                swatches: vec![],
                weight: 1,
            },
        };
        let target = solo.unwrap_or(1);
        let knobs = b.knobs(graph);
        let out = b.emit(graph, target, "uv".into(), knobs)?;
        let mut source = include_str!("../../shaders/surface.wgsl").to_owned();
        if !b.program.swatches.is_empty() {
            source += r#"
@group(0) @binding(20) var<storage,read_write> atlas:array<u32>;
fn swatch(uv:vec2f,slot:u32,rgb:vec3f) {
    let size=textureDimensions(base);
    let step_size=size/64u;
    let p=vec2u(uv*vec2f(size));
    if all(p%step_size==step_size/2u) {
        let loc=p/step_size;
        let code=pow(saturate(rgb),vec3f(1./2.2));
        atlas[(64u*slot+loc.y)*64u+loc.x]=pack4x8unorm(vec4f(code,1.));
    }
}
"#;
        }
        if !b.program.textures.is_empty() {
            source.push_str("\n@group(0) @binding(3) var repeat_map:sampler;\n");
        }
        for i in 0..b.program.textures.len() {
            source += &format!("@group(0) @binding({}) var img{i}:texture_2d<f32>;\n", 4 + i);
        }
        source += "\nfn evaluate(uv:vec2f)->Fields {\n";
        source += &b.program.source;
        source += &format!(
            "    return Fields(vec4f({},{}),vec4f({},{},{},{}));\n}}\n",
            out[0], out[5], out[4], out[2], out[3], out[1]
        );
        b.program.source = source;
        b.program.alpha = target == 1 && graph.node(1).unwrap().inputs[5] != 0;
        Ok(b.program)
    }
}
impl Builder<'_> {
    fn put(&mut self, value: [f32; 4]) -> String {
        let index = self.program.parameters.len();
        self.program.parameters.push(value);
        format!("settings[{index}u]")
    }
    fn color(&mut self, c: Vec3) -> String {
        self.put(c.extend(0.).into()) + ".xyz"
    }
    fn knobs(&mut self, g: &Graph) -> [String; 2] {
        let k = self.put([g.parameters.x, g.parameters.y, 0., 0.]);
        [format!("{k}.x"), format!("{k}.y")]
    }
    fn texture(&mut self, path: &str) -> Result<usize> {
        if let Some(i) = self.program.textures.iter().position(|p| p == path) {
            return Ok(i);
        }
        ensure!(project::is_image(path), "Choose an image for the texture input");
        ensure!(resolve(self.root, path)?.is_file(), "Missing image {path}");
        let index = self.program.textures.len();
        ensure!(index < 16, "A surface can sample up to 16 different images");
        self.program.textures.push(path.to_owned());
        self.program.dependencies.insert(path.to_owned());
        Ok(index)
    }
    fn instance(&mut self, path: &str, args: [String; 3]) -> Result<[String; 6]> {
        let key = (path.to_owned(), args);
        if let Some(instance) = self.instances.get(&key) {
            return Ok(instance.clone());
        }
        ensure!(project::ext(path) == "dlgraph", "Choose a saved surface for the subgraph");
        ensure!(!self.stack.iter().any(|k| k.eq_ignore_ascii_case(path)), "Recursive subgraph {path}");
        ensure!(self.stack.len() < 12, "A subgraph chain may have at most 12 levels");
        let graph = Document::read(self.root, path)?.graph;
        self.stack.push(path.to_owned());
        self.program.dependencies.insert(path.to_owned());
        let mut params = self.knobs(&graph);
        for (i, arg) in key.1[1..].iter().enumerate() {
            if !arg.is_empty() {
                params[i] = scalar(arg);
            }
        }
        let result =
            self.emit(&graph, 1, key.1[0].clone(), params).with_context(|| format!("In subgraph {path}"))?;
        self.stack.pop();
        self.instances.insert(key, result.clone());
        Ok(result)
    }
    fn emit(&mut self, g: &Graph, target: Id, uv: String, params: [String; 2]) -> Result<[String; 6]> {
        g.validate()?;
        let order = g.order()?;
        ensure!(g.node(target).is_some(), "Unknown solo node {target}");
        let mut active = HashSet::from([target]);
        for &id in order.iter().rev() {
            if active.contains(&id) {
                active.extend(&g.node(id).unwrap().inputs);
            }
        }
        let mut values = HashMap::<Id, String>::new();
        for id in order.into_iter().filter(|id| active.contains(id)) {
            let n = g.node(id).unwrap();
            let input = |i: usize, default: &str| {
                values.get(&n.inputs[i]).cloned().unwrap_or_else(|| default.to_owned())
            };
            let coord = || if n.inputs[0] == 0 { uv.clone() } else { format!("{}.xy", values[&n.inputs[0]]) };
            let slot = |i, default: &str| scalar(&input(i, &vec(default)));
            if id == 1 {
                return Ok([
                    input(0, "vec3f(0.18)"),
                    slot(1, "0.5"),
                    slot(2, "0.65"),
                    slot(3, "0."),
                    slot(4, "1."),
                    slot(5, "1."),
                ]);
            }
            self.sequence += 1;
            // Estimate work as scalar operations or lattice sites per pixel.
            self.program.weight += match &n.op {
                Op::Noise { octaves, .. } => 4 * octaves,
                Op::Cells { .. } => 25,
                Op::Texture { .. } => 4,
                _ => 1,
            };
            ensure!(self.sequence <= 512, "More than 512 operations after expanding subgraphs");
            let name = format!("v{}", self.sequence);
            let expr = match &n.op {
                Op::Surface => unreachable!(),
                Op::Color { rgb } => self.color(*rgb),
                Op::Value { value } => vec(&(self.put([*value, 0., 0., 0.]) + ".x")),
                Op::Parameter { slot } => vec(&params[*slot as usize]),
                Op::Transform { tile, offset, turn } => {
                    let a = self.put([tile.x as f32, tile.y as f32, offset.x, offset.y]);
                    let b = self.put([*turn as f32, 0., 0., 0.]);
                    format!("vec3f(rotate_uv({},u32({b}.x))*{a}.xy+{a}.zw,0.)", coord())
                }
                Op::Warp { amount } => {
                    let a = self.put([amount.x, amount.y, 0., 0.]);
                    format!("vec3f({}+(vec2f({},{})-0.5)*{a}.xy,0.)", coord(), slot(1, "0.5"), slot(2, "0.5"))
                }
                Op::Noise { tile, octaves, seed, persistence, ridge } => {
                    let key = g.seed ^ seed;
                    let a = self.put([tile.x as f32, tile.y as f32, *octaves as f32, *persistence]);
                    let b = self.put([(key & 65535) as f32, (key >> 16) as f32, *ridge, 0.]);
                    vec(&format!("fbm({}, {a}, {b})", coord()))
                }
                Op::Cells { tile, seed, jitter, pattern } => {
                    let key = g.seed ^ seed;
                    let a = self.put([tile.x as f32, tile.y as f32, *jitter, *pattern as u32 as f32]);
                    let b = self.put([(key & 65535) as f32, (key >> 16) as f32, 0., 0.]);
                    vec(&format!("cellular({}, {a}, {b})", coord()))
                }
                Op::Texture { path, channel } => {
                    let index = self.texture(path).with_context(|| format!("On {}", n.name))?;
                    let sample = format!("textureSampleLevel(img{index},repeat_map,{},0.)", coord());
                    match channel {
                        Component::Color => format!("linearize({sample}.rgb)"),
                        Component::Luma => vec(&format!("gray(linearize({sample}.rgb))")),
                        _ => vec(&format!("{sample}.{}", ["", "r", "g", "b", "a"][*channel as usize])),
                    }
                }
                Op::Math { mode, factor } => {
                    let a = input(0, "vec3f(0.5)");
                    let b = input(1, "vec3f(0.5)");
                    let f = self.put([*factor, 0., 0., 0.]);
                    let v = match mode {
                        Math::Multiply => format!("{a}*{b}"),
                        Math::Add => format!("{a}+{b}"),
                        Math::Subtract => format!("{a}-{b}"),
                        Math::Difference => format!("abs({a}-{b})"),
                        Math::Minimum => format!("min({a},{b})"),
                        Math::Maximum => format!("max({a},{b})"),
                        Math::Screen => format!("1.-(1.-{a})*(1.-{b})"),
                        Math::Overlay => format!("select(2.*{a}*{b},1.-2.*(1.-{a})*(1.-{b}),{a}>vec3f(0.5))"),
                        Math::Power => {
                            format!("pow(clamp({a},vec3f(0.),vec3f(1.)),clamp({b},vec3f(0.01),vec3f(32.)))")
                        }
                    };
                    format!("mix({a},{v},{f}.x)")
                }
                Op::Mix { strength } => {
                    let t = self.put([*strength, 0., 0., 0.]);
                    format!(
                        "mix({},{},saturate({})*{t}.x)",
                        input(0, "vec3f(0.)"),
                        input(1, "vec3f(1.)"),
                        slot(2, "0.5")
                    )
                }
                Op::Levels { black, white, exponent } => {
                    let t = self.put([*black, *white, *exponent, 0.]);
                    vec(&format!("levels({},{t}.xyz)", slot(0, "0.5")))
                }
                Op::Ramp { low, high } => {
                    let lo = self.color(*low);
                    let hi = self.color(*high);
                    format!("mix({lo},{hi},saturate({}))", slot(0, "0.5"))
                }
                Op::Instance { graph, channel } => {
                    let out = self.instance(graph, [coord(), input(1, ""), input(2, "")])?;
                    let value = &out[*channel as usize];
                    if *channel == Output::Color { value.clone() } else { vec(value) }
                }
            };
            self.program.source += &format!("    let {name}=clamp({expr},vec3f(-32768.),vec3f(32768.));\n");
            if self.gallery && self.stack.len() == 1 {
                let slot = self.program.swatches.len();
                self.program.swatches.push(id);
                self.program.source += &format!("    swatch(uv,{slot}u,{name});\n");
            }
            values.insert(id, name);
        }
        Ok([values[&target].clone(), "0.5".into(), "0.7".into(), "0.".into(), "1.".into(), "1.".into()])
    }
}
