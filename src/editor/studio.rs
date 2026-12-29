//! One native UI renderer for the window, automated interaction tests and offline previews.
use super::*;
use crate::render::Gpu;
use egui_wgpu::{Renderer as UiRenderer, ScreenDescriptor};
use wgpu as w;

pub struct Studio {
    pub editor: Editor,
    pub renderer: Renderer,
    pub ctx: eg::Context,
    ui: UiRenderer,
    id: eg::TextureId,
    registered: u64,
    samples: crate::render::LiveTimers,
}
impl Studio {
    pub fn new(gpu: Gpu, editor: Editor, format: w::TextureFormat) -> Result<Self> {
        let ctx = eg::Context::default();
        install(&ctx);
        // One application tick per frame. Repeated UI passes must never reapply edits or gameplay.
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
        let mut ui = UiRenderer::new(&gpu.device, format, Default::default());
        let mut renderer = Renderer::new(
            gpu,
            editor.root(),
            [320, 180],
            editor.options.quality,
            &editor.scene.environment.sky,
        )?;
        renderer.prepare(&editor.scene)?;
        let id = ui.register_native_texture(&renderer.gpu.device, renderer.view(), w::FilterMode::Linear);
        let registered = renderer.generation;
        Ok(Self { editor, renderer, ctx, ui, id, registered, samples: Default::default() })
    }
    pub fn frame(
        &mut self,
        raw: eg::RawInput,
        target: &w::TextureView,
        size: [u32; 2],
        dt: f32,
    ) -> Result<eg::PlatformOutput> {
        let start = std::time::Instant::now();
        let e = &mut self.editor;
        let r = &mut self.renderer;
        e.trace.advance(start);
        self.samples.poll(&r.gpu, |token, t| e.trace.receive(token, t))?;
        e.trace.pending = self.samples.pending();
        let output = self.ctx.run_ui(raw, |ui| e.draw(ui, r, self.id, dt));
        let live = e.trace.recording && e.surfaces.is_none();
        let sample = !live
            && e.surfaces.is_none()
            && (e.drawer == Drawer::Profiler && e.drawer_open && e.profile_page != ProfilePage::Trace
                || e.show_stats)
            && e.profile_next <= e.clock;
        if live {
            self.samples.begin(r);
        } else if sample {
            r.profile(true);
            e.profile_next = e.clock + 0.45;
        }
        let mut encoder = r.gpu.encoder();
        if e.surfaces.is_none()
            && let Err(err) = e.render_scene(r, &mut encoder, output.pixels_per_point)
        {
            if live {
                self.samples.finish(r, None);
            }
            if e.quiet {
                return Err(err);
            }
            e.error(err);
        }
        let device = &r.gpu.device;
        let queue = &r.gpu.queue;
        if r.generation != self.registered {
            self.ui.update_egui_texture_from_wgpu_texture(device, r.view(), w::FilterMode::Linear, self.id);
            self.registered = r.generation;
        }
        let screen = ScreenDescriptor { size_in_pixels: size, pixels_per_point: output.pixels_per_point };
        let shapes = self.ctx.tessellate(output.shapes, screen.pixels_per_point);
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                self.ui.update_texture(device, queue, *id, delta);
            }
        }
        let extra = self.ui.update_buffers(device, queue, &mut encoder, &shapes, &screen);
        {
            let fill = w::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: w::Operations { load: w::LoadOp::Clear(w::Color::BLACK), store: w::StoreOp::Store },
            };
            let pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Studio and HUD"),
                color_attachments: &[Some(fill)],
                ..Default::default()
            });
            self.ui.render(&mut pass.forget_lifetime(), &shapes, &screen);
        }
        queue.submit(extra.into_iter().chain([encoder.finish()]));
        if live {
            let token = e.trace.submit(start);
            self.samples.finish(r, token);
        }
        e.measure_sole(&self.ctx, r);
        if sample {
            match r.read_profile() {
                Ok(t) => e.gpu_times = t,
                Err(err) => e.log(format!("GPU timing failed  {err}")),
            }
            r.profile(false);
        }
        for id in &output.textures_delta.free {
            self.ui.free_texture(id);
        }
        Ok(output.platform_output)
    }
}
pub struct Offscreen {
    pub studio: Studio,
    pub size: [u32; 2],
    surface: w::Texture,
    time: f64,
}
impl Offscreen {
    pub fn new(mut editor: Editor, size: [u32; 2]) -> Result<Self> {
        ensure!(size.iter().all(|&v| (16..=8192).contains(&v)), "Invalid window dimensions");
        let gpu = Gpu::headless()?;
        let format = w::TextureFormat::Rgba8Unorm;
        let surface = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("Offline editor surface"),
            size: w::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            format,
            dimension: w::TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            view_formats: &[],
            usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
        });
        editor.quiet = true;
        editor.confirmations = false;
        editor.audio_enabled = false;
        let studio = Studio::new(gpu, editor, format)?;
        Ok(Self { studio, size, surface, time: 0. })
    }
    pub fn tick(&mut self, events: Vec<eg::Event>, dt: f32) -> Result<()> {
        self.time += dt as f64;
        let raw = eg::RawInput {
            screen_rect: Some(Rect::from_min_size(
                eg::Pos2::ZERO,
                eg::vec2(self.size[0] as f32, self.size[1] as f32),
            )),
            time: Some(self.time),
            predicted_dt: dt,
            focused: true,
            events,
            ..Default::default()
        };
        let target = self.surface.create_view(&Default::default());
        self.studio.frame(raw, &target, self.size, dt)?;
        if let Some(e) = &self.studio.editor.last_error {
            anyhow::bail!("{e}");
        }
        Ok(())
    }
    pub fn run(&mut self, n: usize) -> Result<()> {
        for _ in 0..n {
            self.tick(vec![], 1. / 60.)?;
        }
        Ok(())
    }
    pub fn read(&self) -> Result<image::RgbaImage> {
        let data = self.studio.renderer.gpu.read_rgba(&self.surface, [0, 0], self.size)?;
        Ok(image::RgbaImage::from_raw(self.size[0], self.size[1], data).unwrap())
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(root_of(path))?;
        self.read()?.save(path)?;
        Ok(())
    }
}
