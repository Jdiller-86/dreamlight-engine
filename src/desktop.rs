//! Native window, presentation, focus and captured input. All engine code also works offscreen.
use crate::{
    editor::{Command, Editor, studio::Studio},
    render::Gpu,
};
use anyhow::{Context, Result, bail};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use wgpu::{self as w, CurrentSurfaceTexture as Acquired};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{DeviceEvent, DeviceId, ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId},
};

struct WindowState {
    studio: Studio,
    config: w::SurfaceConfiguration,
    surface: w::Surface<'static>,
    window: Arc<Window>,
    integration: egui_winit::State,
    last: Instant,
    captured: bool,
    occluded: bool,
    hidden: bool,
    title: String,
    presented: u64,
}
fn icon() -> Option<Icon> {
    let mut pixels = Vec::new();
    for y in 0..64 {
        for x in 0..64 {
            let u = (x as f32 - 31.5) / 32.;
            let v = (y as f32 - 34.5) / 32.;
            let r = u.hypot(v);
            let lit = (v < 0. && ((r - 0.59).abs() < 0.075 || r < 0.21))
                || (v.abs() < 0.065 && u.abs() < 0.77)
                || ((v - 0.25).abs() < 0.06 && u.abs() < 0.41);
            pixels.extend(if lit { [255, 188, 93, 255] } else { [27, 31, 38, 255] });
        }
    }
    Icon::from_rgba(pixels, 64, 64).ok()
}
impl WindowState {
    fn new(event_loop: &ActiveEventLoop, editor: Editor, hidden: bool) -> Result<Self> {
        let title = if editor.player_only {
            editor.scene.name.clone()
        } else {
            format!("{}  ·  Dreamlight Studio", editor.scene.name)
        };
        let attrs = Window::default_attributes()
            .with_title(&title)
            .with_inner_size(LogicalSize::new(1440., 900.))
            .with_min_inner_size(LogicalSize::new(800., 510.))
            .with_maximized(!hidden)
            .with_visible(!hidden)
            .with_active(!hidden)
            .with_window_icon(icon());
        let window = Arc::new(event_loop.create_window(attrs)?);
        let instance = Gpu::instance();
        let surface = instance.create_surface(window.clone())?;
        let gpu = pollster::block_on(Gpu::new(&instance, Some(&surface)))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .context("No surface format")?;
        let caps = surface.get_capabilities(&gpu.adapter);
        if let Some(format) = caps
            .formats
            .into_iter()
            .find(|f| matches!(f, w::TextureFormat::Bgra8Unorm | w::TextureFormat::Rgba8Unorm))
        {
            config.format = format;
        }
        config.present_mode = w::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        println!("{}  {:?}  {:?}", gpu.info.name, gpu.info.backend, config.format);
        let studio = Studio::new(gpu, editor, config.format)?;
        let integration = egui_winit::State::new(
            studio.ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(studio.renderer.gpu.device.limits().max_texture_dimension_2d as usize),
        );
        Ok(Self {
            window,
            surface,
            config,
            studio,
            integration,
            last: Instant::now(),
            captured: false,
            occluded: false,
            hidden,
            title,
            presented: 0,
        })
    }
    fn cursor(&mut self, grab: bool) {
        if grab != self.captured && !self.hidden {
            let w = &self.window;
            if grab {
                let _ = w
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined));
            } else {
                let _ = w.set_cursor_grab(CursorGrabMode::None);
            }
            self.captured = grab;
        }
        if !self.hidden {
            self.window.set_cursor_visible(!self.captured);
        }
    }
    fn draw(&mut self) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().clamp(0.00001, 0.1);
        self.last = now;
        if size.width != self.config.width || size.height != self.config.height {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.studio.renderer.gpu.device, &self.config);
        }
        let frame = match self.surface.get_current_texture() {
            Acquired::Success(frame) | Acquired::Suboptimal(frame) => frame,
            Acquired::Timeout => return Ok(()),
            Acquired::Occluded => {
                if self.hidden {
                    bail!("The window manager refused hidden presentation");
                }
                self.occluded = true;
                return Ok(());
            }
            Acquired::Lost | Acquired::Outdated => {
                self.surface.configure(&self.studio.renderer.gpu.device, &self.config);
                return Ok(());
            }
            Acquired::Validation => bail!("Surface validation failed"),
        };
        let raw = self.integration.take_egui_input(&self.window);
        let view = frame.texture.create_view(&Default::default());
        let output = self.studio.frame(raw, &view, [size.width, size.height], dt)?;
        self.integration.handle_platform_output(&self.window, output);
        self.cursor(self.studio.editor.grab && self.window.has_focus());
        self.window.pre_present_notify();
        self.studio.renderer.gpu.queue.present(frame);
        self.presented += 1;
        let e = &self.studio.editor;
        let title = if e.player_only {
            e.scene.name.clone()
        } else {
            format!(
                "{}{}  ·  Dreamlight Studio{}",
                e.scene.name,
                if e.dirty() { " *" } else { "" },
                if e.game.is_some() { "   [Play]" } else { "" }
            )
        };
        if self.title != title {
            self.window.set_title(&title);
            self.title = title;
        }
        Ok(())
    }
}
struct App {
    pending: Option<Editor>,
    state: Option<WindowState>,
    error: Option<anyhow::Error>,
    smoke: u64,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(editor) = self.pending.take() {
            match WindowState::new(el, editor, self.smoke != 0) {
                Ok(s) => {
                    self.state = Some(s);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(s) = self.state.as_mut() else { return };
        let _ = s.integration.on_window_event(&s.window, &event);
        match event {
            WindowEvent::CloseRequested => {
                let e = &mut s.studio.editor;
                if e.player_only || !e.dirty() {
                    el.exit();
                } else {
                    if e.game.is_some() {
                        e.pause(true);
                    }
                    e.requested = Some(Command::Quit);
                    s.window.request_redraw();
                }
            }
            WindowEvent::Focused(false) if !s.hidden => {
                s.cursor(false);
                if s.studio.editor.game.is_some() {
                    s.studio.editor.pause(true);
                }
            }
            WindowEvent::Focused(true) | WindowEvent::Resized(_) => {
                s.occluded = false;
                s.window.request_redraw();
            }
            WindowEvent::Occluded(val) => s.occluded = val && !s.hidden,
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && event.logical_key == Key::Named(NamedKey::F11)
                    && (s.studio.editor.game.is_some() || s.studio.editor.in_menu()) =>
            {
                let mode = s.window.fullscreen().is_none().then_some(Fullscreen::Borderless(None));
                s.window.set_fullscreen(mode);
            }
            WindowEvent::DroppedFile(p)
                if !s.studio.editor.player_only
                    && !s.studio.editor.in_menu()
                    && s.studio.editor.game.is_none() =>
            {
                s.studio.editor.dropped.push(p)
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = s.draw() {
                    self.error = Some(err);
                    el.exit();
                }
                if s.studio.editor.close {
                    el.exit();
                }
            }
            _ => {}
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let Some(s) = self.state.as_mut()
            && s.captured
            && let DeviceEvent::MouseMotion { delta: (x, y) } = event
        {
            s.studio.editor.raw_look += glam::Vec2::new(x as f32, y as f32);
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(s) = self.state.as_mut() else { return };
        if s.hidden {
            if el.exiting() {
                return;
            }
            if let Err(err) = s.draw() {
                self.error = Some(err);
                el.exit();
                return;
            }
            if s.presented >= self.smoke {
                let e = &s.studio.editor;
                let stats = &s.studio.renderer.stats;
                println!(
                    "Presented {} native frames at {}x{} with {} visible instances, simulation tick {}",
                    s.presented,
                    stats.size[0],
                    stats.size[1],
                    stats.visible,
                    e.game.as_ref().map_or(0, |g| g.ticks)
                );
                if stats.visible == 0
                    && e.scene.entities.iter().any(|entity| entity.mesh.is_some() && entity.visible)
                {
                    self.error = Some(anyhow::anyhow!("No visible geometry in smoke test"));
                }
                el.exit();
            }
        } else if !s.occluded && !s.window.is_minimized().unwrap_or(false) {
            s.window.request_redraw();
            el.set_control_flow(ControlFlow::Wait);
        } else {
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(200)));
        }
    }
}
pub fn run(mut editor: Editor, smoke_frames: u64) -> Result<()> {
    let event_loop = EventLoop::new()?;
    if smoke_frames > 0 {
        event_loop.set_control_flow(ControlFlow::Poll);
        editor.quiet = true;
        editor.audio_enabled = false;
    }
    let mut app = App { pending: Some(editor), state: None, error: None, smoke: smoke_frames };
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error);
    }
    Ok(())
}

use crate::{
    project::{self, root_of},
    scene::{Quality, Scene},
};
use std::path::{Path, PathBuf};
pub const SAMPLE: &str = "projects/Stillwater/Canopy.dream";

pub fn bundled(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.into();
    }
    if let Ok(exe) = std::env::current_exe() {
        let bundle = root_of(&exe).join(path);
        if bundle.is_file() && (path == Path::new(SAMPLE) || !path.is_file()) {
            return bundle;
        }
    }
    path.into()
}
pub fn launch(
    input: Option<PathBuf>,
    play: bool,
    quality: Quality,
    smoke_frames: u64,
    mute: bool,
) -> Result<()> {
    let entry = match input {
        Some(p) => bundled(&p),
        None => {
            let exe = std::env::current_exe()?;
            let package = exe.with_extension("dlpak");
            if package.is_file() { package } else { bundled(Path::new(SAMPLE)) }
        }
    };
    let package = if entry.extension().is_some_and(|e| e.eq_ignore_ascii_case("dlpak")) {
        Some(project::unpack(&entry)?)
    } else {
        None
    };
    let path = package.as_ref().map_or(entry, |p| p.path.clone());
    let scene = Scene::load(&path)?;
    let mut editor = Editor::new(path, scene, play || package.is_some());
    if editor.player_only && editor.scene.player.menu.is_some() {
        editor.show_menu(0)?;
    }
    editor.audio_enabled = !mute;
    editor.options.quality = quality;
    run(editor, smoke_frames)
}
