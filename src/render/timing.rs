//! Optional hardware timestamps. The normal render path never waits for a query.
use super::gpu::Gpu;
use anyhow::Result;
use serde::Serialize;
use wgpu as w;

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct GpuTimes {
    pub shadows: f32,
    pub geometry: f32,
    pub volume: f32,
    pub lighting: f32,
    pub post: f32,
    pub total: f32,
    pub hidden: u32,
    pub hidden_triangles: u64,
}
pub(crate) struct Timer {
    set: w::QuerySet,
    resolve: w::Buffer,
    readback: w::Buffer,
}
const COUNT: u32 = 6;
impl Timer {
    pub fn new(gpu: &Gpu) -> Option<Self> {
        if !gpu.device.features().contains(w::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS) {
            return None;
        }
        let set = gpu.device.create_query_set(&w::QuerySetDescriptor {
            label: Some("GPU frame"),
            ty: w::QueryType::Timestamp,
            count: COUNT,
        });
        let resolve = gpu.alloc(
            "Timestamp resolve",
            w::BufferUsages::QUERY_RESOLVE | w::BufferUsages::COPY_SRC,
            COUNT as u64 * 8,
        );
        let readback = gpu.alloc(
            "Timestamp readback",
            w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            COUNT as u64 * 8,
        );
        Some(Self { set, resolve, readback })
    }
    pub fn mark(&self, encoder: &mut w::CommandEncoder, index: u32) {
        encoder.write_timestamp(&self.set, index);
    }
    pub fn end(&self, encoder: &mut w::CommandEncoder) {
        self.mark(encoder, 5);
        encoder.resolve_query_set(&self.set, 0..COUNT, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, COUNT as u64 * 8);
    }
    pub fn read(&self, gpu: &Gpu) -> Result<GpuTimes> {
        let raw = gpu.read_buffer(&self.readback)?;
        let t: Vec<_> = raw.as_chunks::<8>().0.iter().copied().map(u64::from_le_bytes).collect();
        let ms =
            |a: usize, b: usize| t[b].saturating_sub(t[a]) as f32 * gpu.queue.get_timestamp_period() * 1e-6;
        Ok(GpuTimes {
            shadows: ms(0, 1),
            geometry: ms(1, 2),
            volume: ms(2, 3),
            lighting: ms(3, 4),
            post: ms(4, 5),
            total: ms(0, 5),
            hidden: 0,
            hidden_triangles: 0,
        })
    }
}
