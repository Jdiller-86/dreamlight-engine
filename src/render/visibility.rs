//! Conservative same-frame visibility. The first geometry pass has already
//! written the final terrain and solid surfaces, including their depth. The
//! second can omit hidden instances without trusting last frame's camera.
use super::{
    GpuTimes,
    frame::FrameBuffers,
    gpu::{self, Gpu, Target},
    world::{Batch, Resources},
};
use bytemuck::{Pod, Zeroable};
use wgpu::{
    self as w,
    BindingResource::{self, TextureView as T},
    BufferUsages as Usage,
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Command {
    indices: u32,
    survivors: u32,
    first: u32,
    base: i32,
    start: u32,
    candidates: u32,
    spare: [u32; 2],
    center: [f32; 4],
    radius: [f32; 4],
}
const STRIDE: u64 = size_of::<Command>() as u64;

pub(super) struct Kernels {
    reduce: w::ComputePipeline,
    compact: w::ComputePipeline,
}
impl Kernels {
    pub fn new(g: &Gpu) -> Option<Self> {
        if !g.device.features().contains(w::Features::INDIRECT_FIRST_INSTANCE)
            || !g.adapter.get_downlevel_capabilities().flags.contains(w::DownlevelFlags::INDIRECT_EXECUTION)
        {
            return None;
        }
        let shader = gpu::module(
            g,
            "Hierarchical depth",
            concat!(
                include_str!("../../shaders/common.wgsl"),
                "\n",
                include_str!("../../shaders/visibility.wgsl")
            )
            .into(),
        );
        let make = |name: &str| {
            g.device.create_compute_pipeline(&w::ComputePipelineDescriptor {
                label: Some(name),
                entry_point: Some(name),
                layout: None,
                module: &shader,
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Some(Self { reduce: make("depth_bounds"), compact: make("compact") })
    }
}
fn bind(g: &Gpu, kernel: &w::ComputePipeline, slots: &[(u32, BindingResource<'_>)]) -> w::BindGroup {
    let entries = slots
        .iter()
        .map(|(binding, resource)| w::BindGroupEntry { binding: *binding, resource: resource.clone() })
        .collect::<Vec<_>>();
    g.device.create_bind_group(&w::BindGroupDescriptor {
        label: Some("Visibility"),
        layout: &kernel.get_bind_group_layout(0),
        entries: &entries,
    })
}
struct State {
    depth: w::TextureView,
    instances: w::Buffer,
    ground: w::Buffer,
    reduce: w::BindGroup,
    compact: w::BindGroup,
    groups: [u32; 2],
    commands: w::Buffer,
    readback: Option<w::Buffer>,
}
impl State {
    fn new(g: &Gpu, k: &Kernels, frame: &FrameBuffers, depth: &Target, len: usize) -> Self {
        let blocks = |factor: u32| [depth.tex.width().div_ceil(factor), depth.tex.height().div_ceil(factor)];
        let tex = |[width, height]: [u32; 2]| {
            g.device
                .create_texture(&w::TextureDescriptor {
                    label: Some("Farthest Z"),
                    size: w::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: w::TextureDimension::D2,
                    format: w::TextureFormat::R32Uint,
                    usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::STORAGE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let cells = tex(blocks(4));
        let groups = blocks(32);
        let tiles = tex(groups);
        let reduce = bind(g, &k.reduce, &[(9, T(&depth.view)), (10, T(&cells)), (11, T(&tiles))]);
        let bytes = len.next_power_of_two().max(256) as u64 * STRIDE;
        let commands = g.alloc(
            "Indexed draws",
            Usage::COPY_DST | Usage::COPY_SRC | Usage::STORAGE | Usage::INDIRECT,
            bytes,
        );
        let compact = bind(
            g,
            &k.compact,
            &[
                (0, frame.uniform.as_entire_binding()),
                (1, frame.instances.as_entire_binding()),
                (6, frame.ground.as_entire_binding()),
                (12, T(&cells)),
                (13, T(&tiles)),
                (14, frame.visible.as_entire_binding()),
                (15, commands.as_entire_binding()),
            ],
        );
        Self {
            depth: depth.view.clone(),
            instances: frame.instances.clone(),
            ground: frame.ground.clone(),
            reduce,
            compact,
            groups,
            commands,
            readback: None,
        }
    }
}

#[derive(Default)]
pub(super) struct Visibility {
    state: Option<State>,
    staging: Vec<Command>,
    pub split: usize,
}
impl Visibility {
    pub fn reset(&mut self) {
        self.staging.clear();
    }
    pub fn active(&self) -> bool {
        !self.staging.is_empty()
    }
    pub fn indirect(&self, index: usize) -> (&w::Buffer, u64) {
        (&self.state.as_ref().unwrap().commands, index as u64 * STRIDE)
    }
    pub fn prepare(
        &mut self,
        g: &Gpu,
        k: &Kernels,
        frame: &FrameBuffers,
        depth: &Target,
        res: &Resources,
        items: &[Batch],
    ) {
        self.split = items.partition_point(|item| item.path < 3);
        let late = &items[self.split..];
        // Keep the direct path for small scenes. A single workgroup owns
        // one range. No instance order or draw offsets change across groups.
        if self.split == 0
            || late.is_empty()
            || late.len() > 65535
            || late.last().unwrap().instances.end - late[0].instances.start < 512
        {
            return;
        }
        for b in late {
            let mesh = &res.meshes[b.geo];
            let range = &mesh.ranges[b.lod];
            self.staging.push(Command {
                indices: range.len() as u32,
                survivors: 0,
                first: range.start,
                base: 0,
                start: b.instances.start,
                candidates: b.instances.len() as u32,
                spare: [0; 2],
                center: mesh.bounds.center().extend(0.).into(),
                radius: mesh.bounds.half().extend(0.).into(),
            });
        }
        let bytes = bytemuck::cast_slice(&self.staging);
        if self.state.as_ref().is_none_or(|s| {
            s.depth != depth.view
                || s.instances != frame.instances
                || s.ground != frame.ground
                || s.commands.size() < bytes.len() as u64
        }) {
            self.state = Some(State::new(g, k, frame, depth, late.len()));
        }
        let state = self.state.as_mut().unwrap();
        g.queue.write_buffer(&state.commands, 0, bytes);
    }
    pub fn profile(&mut self, g: &Gpu) {
        if self.active() {
            let s = self.state.as_mut().unwrap();
            s.readback.get_or_insert_with(|| {
                g.alloc("Visibility counters", Usage::MAP_READ | Usage::COPY_DST, s.commands.size())
            });
        }
    }
    pub fn dispatch(&self, encoder: &mut w::CommandEncoder, k: &Kernels, profiling: bool) {
        let s = self.state.as_ref().unwrap();
        for (name, pipeline, group, [x, y]) in [
            ("Depth bounds", &k.reduce, &s.reduce, s.groups),
            ("Compact instances", &k.compact, &s.compact, [self.staging.len() as u32, 1]),
        ] {
            let mut pass = encoder
                .begin_compute_pass(&w::ComputePassDescriptor { label: Some(name), ..Default::default() });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(x, y, 1);
        }
        if profiling && let Some(dst) = &s.readback {
            encoder.copy_buffer_to_buffer(&s.commands, 0, dst, 0, self.staging.len() as u64 * STRIDE);
        }
    }
    pub fn counters(&self, g: &Gpu, t: &mut GpuTimes) -> anyhow::Result<()> {
        if self.active()
            && let Some(buffer) = self.state.as_ref().and_then(|s| s.readback.as_ref())
        {
            let bytes = g.read_buffer(buffer)?;
            for chunk in bytes.as_chunks::<{ STRIDE as usize }>().0.iter().take(self.staging.len()) {
                let c: Command = bytemuck::pod_read_unaligned(chunk);
                let hidden = c.candidates.saturating_sub(c.survivors);
                t.hidden += hidden;
                t.hidden_triangles += u64::from(hidden) * u64::from(c.indices / 3);
            }
        }
        Ok(())
    }
}
