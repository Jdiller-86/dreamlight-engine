//! Optional hardware timestamps. The normal render path never waits for a query.
use super::gpu::Gpu;
use anyhow::Result;
use serde::Serialize;
use wgpu as w;

#[derive(Clone, Copy, Debug, Default, Serialize, serde::Deserialize)]
#[serde(default)]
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
        Ok(Self::decode(&raw, gpu.queue.get_timestamp_period()))
    }
    fn decode(raw: &[u8], period: f32) -> GpuTimes {
        let t = raw.as_chunks::<8>().0;
        let at = |i: usize| u64::from_le_bytes(t[i]);
        let ms = |a, b| at(b).saturating_sub(at(a)) as f32 * period * 1e-6;
        GpuTimes {
            shadows: ms(0, 1),
            geometry: ms(1, 2),
            volume: ms(2, 3),
            lighting: ms(3, 4),
            post: ms(4, 5),
            total: ms(0, 5),
            hidden: 0,
            hidden_triangles: 0,
        }
    }
}

// Live captures use a small readback ring. The normal renderer and the CLI
// own no mapped staging buffers. If a driver has not returned any of the
// outstanding queries the CPU sample survives without a GPU measurement.
use super::Renderer;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

struct Pending {
    token: u64,
    timer: Timer,
    ready: Receiver<bool>,
}
#[derive(Default)]
pub(crate) struct LiveTimers {
    free: Vec<Timer>,
    waiting: Vec<Pending>,
    measuring: bool,
}
impl LiveTimers {
    pub fn begin(&mut self, r: &mut Renderer) {
        if r.timer.is_some() || self.waiting.len() >= 6 {
            return;
        }
        r.timer = self.free.pop().or_else(|| Timer::new(&r.gpu));
        self.measuring = r.timer.is_some();
    }
    pub fn finish(&mut self, r: &mut Renderer, token: Option<u64>) {
        if !std::mem::take(&mut self.measuring) {
            return;
        }
        let Some(timer) = r.timer.take() else {
            return;
        };
        let Some(token) = token else {
            self.free.push(timer);
            return;
        };
        let (tx, ready) = sync_channel(1);
        timer.readback.slice(..).map_async(w::MapMode::Read, move |status| {
            let _ = tx.send(status.is_ok());
        });
        self.waiting.push(Pending { token, timer, ready });
    }
    pub fn pending(&self) -> bool {
        !self.waiting.is_empty()
    }
    pub fn poll(&mut self, gpu: &Gpu, mut receive: impl FnMut(u64, GpuTimes)) -> Result<()> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        gpu.device.poll(w::PollType::Poll)?;
        for i in (0..self.waiting.len()).rev() {
            match self.waiting[i].ready.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Ok(true) => {}
                _ => {
                    self.waiting.swap_remove(i);
                    continue;
                }
            }
            let Pending { token, timer, .. } = self.waiting.swap_remove(i);
            let data = timer.readback.slice(..).get_mapped_range()?;
            let result = Timer::decode(&data, gpu.queue.get_timestamp_period());
            drop(data);
            timer.readback.unmap();
            self.free.push(timer);
            receive(token, result);
        }
        Ok(())
    }
}
