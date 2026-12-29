//! Explicit, session-local shader overrides. Scene and package loading never
//! evaluates shader source from a project. The built-in set is always usable.
use super::{Renderer, effects::Effects, frame::Pipelines};
use anyhow::{Context, Result, ensure};
use std::{borrow::Cow, collections::BTreeMap, fs, path::Path};

pub const FILES: [&str; 6] =
    ["common.wgsl", "geometry.wgsl", "lighting.wgsl", "post.wgsl", "air.wgsl", "effects.wgsl"];
const DEFAULTS: [&str; 6] = [
    include_str!("../../shaders/common.wgsl"),
    include_str!("../../shaders/geometry.wgsl"),
    include_str!("../../shaders/lighting.wgsl"),
    include_str!("../../shaders/post.wgsl"),
    include_str!("../../shaders/air.wgsl"),
    include_str!("../../shaders/effects.wgsl"),
];
pub(super) const GEOMETRY: &[usize] = &[0, 1];
pub(super) const LIGHTING: &[usize] = &[0, 2, 3];
pub(super) const AIR: &[usize] = &[0, 4];
pub(super) const EFFECTS: &[usize] = &[0, 5];
#[derive(Clone, PartialEq, Eq)]
pub struct ShaderSet(pub [Cow<'static, str>; 6]);
impl Default for ShaderSet {
    fn default() -> Self {
        Self(DEFAULTS.map(Cow::Borrowed))
    }
}
impl ShaderSet {
    pub fn read(folder: &Path) -> Result<Self> {
        let mut data = Self::default();
        for (slot, name) in data.0.iter_mut().zip(FILES) {
            let path = folder.join(name);
            let info = path.metadata().with_context(|| format!("Cannot open {}", path.display()))?;
            ensure!(
                info.is_file() && info.len() <= 4 * 1024 * 1024,
                "Expected a WGSL file up to 4 MiB for {name}"
            );
            let text = fs::read_to_string(&path).with_context(|| format!("Read {}", path.display()))?;
            *slot = Cow::Owned(text.trim_start_matches('\u{feff}').replace("\r\n", "\n"));
        }
        Ok(data)
    }
    /// Export into a new or empty directory. Never overwrite a working shader.
    pub fn export(&self, folder: &Path) -> Result<()> {
        use std::io::Write;
        fs::create_dir_all(folder)?;
        ensure!(fs::read_dir(folder)?.next().is_none(), "Choose an empty folder for the shader set");
        for (file, name) in self.0.iter().zip(FILES) {
            let mut out = fs::OpenOptions::new().write(true).create_new(true).open(folder.join(name))?;
            out.write_all(file.as_bytes())?;
        }
        Ok(())
    }
    pub(super) fn join(&self, parts: &[usize]) -> String {
        parts.iter().map(|&i| self.0[i].as_ref()).collect::<Vec<&str>>().join("\n")
    }
    fn origin(&self, parts: &[usize], mut line: u32) -> String {
        for &i in parts {
            let count = self.0[i].bytes().filter(|&b| b == b'\n').count() as u32 + 1;
            if line <= count {
                return format!("{}   line {line}", FILES[i]);
            }
            line -= count;
        }
        FILES[*parts.last().unwrap()].into()
    }
    pub fn validate(&self) -> Result<()> {
        for parts in [GEOMETRY, LIGHTING, AIR, EFFECTS] {
            if parts.iter().all(|&i| self.0[i] == DEFAULTS[i]) {
                continue;
            }
            let expected = ShaderSet::default().interface(parts)?;
            let actual = self.interface(parts)?;
            ensure!(
                actual == expected,
                "{}   Keep the original bindings, buffer sizes, vertex inputs, fragment outputs and compute group sizes",
                FILES[parts[1]]
            );
        }
        Ok(())
    }
    fn interface(&self, parts: &[usize]) -> Result<Interface> {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        let src = self.join(parts);
        let location = |pos: Option<naga::SourceLocation>| self.origin(parts, pos.map_or(1, |p| p.line_number));
        let module = naga::front::wgsl::parse_str(&src)
            .map_err(|e| anyhow::anyhow!("{}\n{}", location(e.location(&src)), e.emit_to_string(&src)))?;
        Validator::new(ValidationFlags::all(), Capabilities::CUBE_ARRAY_TEXTURES)
            .validate(&module)
            .map_err(|e| anyhow::anyhow!("{}\n{}", location(e.location(&src)), e.emit_to_string(&src)))?;
        // Handles in different modules cannot be compared. Descend through
        // arrays and structs to record the host layout and stage boundaries.
        fn signature(m: &naga::Module, id: naga::Handle<naga::Type>) -> String {
            match &m.types[id].inner {
                naga::TypeInner::Array { base, size, stride } => {
                    format!("array {size:?} {stride} {}", signature(m, *base))
                }
                naga::TypeInner::Struct { members, span } => {
                    let fields = members
                        .iter()
                        .map(|v| format!("{:?} {:?} {} {}", v.name, v.binding, v.offset, signature(m, v.ty)))
                        .collect::<Vec<_>>();
                    format!("struct {span} {}", fields.join(", "))
                }
                v => format!("{v:?}"),
            }
        }
        let mut result = Interface::default();
        for (_, var) in module.global_variables.iter() {
            if let Some(b) = var.binding {
                result.resources.insert((b.group, b.binding), (var.space, signature(&module, var.ty)));
            }
        }
        for entry in &module.entry_points {
            let mut io = Vec::new();
            // Varyings are private to each shader, the driver checks the link.
            if entry.stage == naga::ShaderStage::Vertex {
                for input in &entry.function.arguments {
                    io.push(format!("{:?} {}", input.binding, signature(&module, input.ty)));
                }
            } else if entry.stage == naga::ShaderStage::Fragment
                && let Some(output) = &entry.function.result
            {
                io.push(format!("{:?} {}", output.binding, signature(&module, output.ty)));
            }
            result.stages.insert(entry.name.clone(), (entry.stage, entry.workgroup_size, io));
        }
        Ok(result)
    }
}
#[derive(PartialEq, Default)]
struct Interface {
    resources: BTreeMap<(u32, u32), (naga::AddressSpace, String)>,
    stages: BTreeMap<String, (naga::ShaderStage, [u32; 3], Vec<String>)>,
}

impl Renderer {
    /// Compile the complete candidate, committing only after device validation.
    /// The scene, textures, particle simulation and editor selection survive.
    pub fn install_shaders(&mut self, sources: &ShaderSet) -> Result<()> {
        sources.validate()?;
        let guard = self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let next = Pipelines::from_sources(&self.gpu, sources);
        let fx = Effects::pipeline(&self.gpu, &next, sources);
        if let Some(err) = pollster::block_on(guard.pop()) {
            anyhow::bail!("{err}");
        }
        self.effects.pipeline = fx;
        self.pipes = next;
        self.visibility = Default::default();
        self.shadows.invalidate();
        self.history.reset();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_reload_and_refuse_overwrites() -> Result<()> {
        let d = tempfile::tempdir()?;
        let set = ShaderSet::default();
        set.export(d.path())?;
        let mut copy = ShaderSet::read(d.path())?;
        assert_eq!(set.0[2].replace("\r\n", "\n"), copy.0[2]);
        assert!(copy.export(d.path()).is_err());
        copy.0[3] = Cow::Owned(format!("// a change\n{}", copy.0[3]));
        copy.validate()?;
        copy.0[3] = Cow::Borrowed("// test\nfn invalid(");
        let err = copy.validate().unwrap_err().to_string();
        assert!(err.contains("post.wgsl") && err.contains("line 2"), "{err}");
        Ok(())
    }
    #[test]
    fn resizing_a_shared_uniform_is_rejected() {
        let mut source = ShaderSet::default();
        source.0[0] = Cow::Owned(source.0[0].replace("struct Frame {", "struct Frame { extra_field:mat4x4f,"));
        assert!(source.validate().unwrap_err().to_string().contains("buffer sizes"));
    }
}
