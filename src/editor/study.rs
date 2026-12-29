//! Compare two settings in a frozen copy of the live shot. Dropping a
//! receiver cancels the batch at the end of the tile currently rendering.
use super::{theme::*, *};
use crate::study::{Axis, Study, Tile};
use clap::ValueEnum;
use eg::{DragValue, Ui};
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Preview = Result<(Tile, image::RgbaImage)>;
#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    controls: Study,
    batch: Option<Study>,
    job: Option<Receiver<Preview>>,
    images: Vec<(Tile, eg::TextureHandle)>,
    chosen: usize,
}
impl Panel {
    pub fn prepare(&mut self, terrain: bool) {
        if self.open {
            return;
        }
        self.open = true;
        if self.images.is_empty() {
            let (x, y) = if terrain { (Axis::Grain, Axis::Relief) } else { (Axis::Azimuth, Axis::Elevation) };
            self.controls = Study { x, y, step_x: x.increment(), step_y: y.increment(), ..Default::default() };
        }
    }
    fn poll(&mut self, ctx: &eg::Context) -> Result<()> {
        if let Some(job) = self.job.as_ref() {
            loop {
                match job.try_recv() {
                    Ok(Ok((tile, image))) => {
                        let (w, h) = image.dimensions();
                        let image =
                            eg::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], image.as_raw());
                        self.images.push((
                            tile,
                            ctx.load_texture(
                                format!("Look {}-{}", tile.column, tile.row),
                                image,
                                eg::TextureOptions::LINEAR,
                            ),
                        ));
                    }
                    Ok(Err(err)) => {
                        self.job = None;
                        return Err(err);
                    }
                    Err(TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(45));
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.job = None;
                        ensure!(self.images.len() == 9, "The comparison renderer stopped early");
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

fn axis(ui: &mut Ui, label: &str, axis: &mut Axis, step: &mut f32) {
    ui.push_id(label, |ui| {
        let before = *axis;
        ui.horizontal(|ui| {
            ui.label(eg::RichText::new(label).strong());
            eg::ComboBox::from_id_salt("property").width(132.).selected_text(axis.name()).show_ui(ui, |ui| {
                for &a in Axis::value_variants() {
                    ui.selectable_value(axis, a, a.name());
                }
            });
            if *axis != before {
                *step = axis.increment();
            }
            quiet(ui, "Step");
            ui.add(DragValue::new(step).speed(axis.increment() / 20.).range(0.0001..=100.).max_decimals(4));
        });
    });
}
fn label(value: f32) -> String {
    let s = format!("{value:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
impl Editor {
    pub fn start_study(&mut self) -> Result<()> {
        ensure!(self.study.job.is_none(), "A comparison is already running");
        let mut world = self.scene.clone();
        world.camera = self.camera.clone();
        let mut options = self.study.controls.clone();
        options.quality = self.options.quality;
        options.time = self.clock;
        if let Some((scene, camera)) = &self.sequence_preview {
            world = scene.clone();
            world.camera = camera.clone();
            options.time = self.sequencer.time;
            options.passage =
                self.scene.sequences.get(self.sequencer.index).and_then(|s| s.passage(options.time));
        }
        world.validate()?;
        let original = options.original(&world)?;
        let path = self.root().to_owned();
        let task = options.clone();
        let (send, recv) = mpsc::channel();
        std::thread::Builder::new().name("Dreamlight comparison".into()).spawn(move || {
            let result = task.render(&world, &path, |tile, pixels| Ok(send.send(Ok((tile, pixels))).is_ok()));
            if let Err(e) = result {
                let _ = send.send(Err(e));
            }
        })?;
        let p = &mut self.study;
        p.open = true;
        p.job = Some(recv);
        p.batch = Some(options);
        p.images.clear();
        p.chosen = original;
        Ok(())
    }
    pub fn comparing(&self) -> bool {
        self.study.job.is_some()
    }
    pub(super) fn study_panel(&mut self, ui: &mut Ui) {
        if !self.study.open {
            return;
        }
        if let Err(e) = self.study.poll(ui.ctx()) {
            self.error(e);
        }
        let panel = &mut self.study;
        let mut refresh = false;
        let mut apply = None;
        let bounds = ui.ctx().content_rect().size();
        let width = (bounds.x - 65.).min((bounds.y - 245.) * 16. / 9.).clamp(540., 1100.);
        let mut open = panel.open;
        eg::Window::new("Compare settings").open(&mut open).collapsible(false).resizable(false)
            .anchor(eg::Align2::CENTER_CENTER,eg::Vec2::ZERO).show(ui.ctx(),|ui|{
                ui.set_width(width);
                ui.horizontal_wrapped(|ui| {
                    axis(ui,"Across",&mut panel.controls.x,&mut panel.controls.step_x);
                    axis(ui,"Up",&mut panel.controls.y,&mut panel.controls.step_y);
                    right(ui,|ui|{
                        if panel.job.is_some() {
                            if ui.button("Stop").clicked(){panel.job=None;}
                        } else {
                            refresh=primary(ui,if panel.images.is_empty() {"Render 9 views"} else {"Render again"},MINT).clicked();
                        }
                    });
                });
                ui.add_space(5.);
                let Some(batch)=panel.batch.as_ref() else {
                    quiet(ui,"Freeze the current view and compare two controls in a grid.");
                    quiet(ui,"Select a view to apply those two values. Other scene settings stay the same.");
                    return;
                };
                let gap=5.;
                let cell=(width-2.*gap)/3.;
                let size=eg::vec2(cell,cell*9./16.);
                ui.spacing_mut().item_spacing=eg::Vec2::splat(gap);
                for row in 0..3 {
                    ui.horizontal(|ui| {
                        for col in 0..3 {
                            let i=row*3+col;
                            let (rect,response)=ui.allocate_exact_size(size,eg::Sense::click());
                            let painter=ui.painter();
                            if let Some((tile,handle))=panel.images.get(i) {
                                if response.clicked(){panel.chosen=i;}
                                painter.image(handle.id(),rect,Rect::from_min_max(eg::Pos2::ZERO,eg::pos2(1.,1.)),eg::Color32::WHITE);
                                let values=format!("{}   /   {}",label(tile.x),label(tile.y));
                                let tag=Rect::from_min_size(rect.left_bottom()+eg::vec2(6.,-26.),eg::vec2(110.,20.));
                                painter.rect_filled(tag,3.,eg::Color32::from_black_alpha(191));
                                painter.text(tag.center(),eg::Align2::CENTER_CENTER,values,eg::FontId::monospace(11.),TEXT);
                                let color=if panel.chosen==i{MINT}else if response.hovered(){TEXT}else{EDGE};
                                let thickness=if panel.chosen==i{2.5}else{1.};
                                painter.rect_stroke(rect,2.,(thickness,color),eg::StrokeKind::Inside);
                                response.on_hover_text(format!("{}  {}\n{}  {}",batch.x.name(),label(tile.x),batch.y.name(),label(tile.y)));
                            } else {
                                painter.rect_filled(rect,2.,VOID);
                                if i==panel.images.len() && panel.job.is_some() {
                                    painter.text(rect.center(),eg::Align2::CENTER_CENTER,format!("Rendering {} / 9",i+1),eg::FontId::proportional(13.),MINT);
                                }
                            }
                        }
                    });
                }
                ui.add_space(4.);
                ui.horizontal(|ui|{
                    if let Some((tile,_))=panel.images.get(panel.chosen) {
                        ui.label(eg::RichText::new(format!("{}  {}     {}  {}",batch.x.name(),label(tile.x),batch.y.name(),label(tile.y))).strong());
                        right(ui,|ui| {if primary(ui,"Apply pair",MINT).clicked(){apply=Some((batch.clone(),*tile));}});
                    }else{
                        quiet(ui,format!("{} across     {} up",batch.x.name(),batch.y.name()));
                    }
                });
                quiet(ui,"The comparison uses the current baked light. Rebuild indirect light after changing the sun or ground.");
            });
        if let Some((batch, tile)) = apply {
            match batch.apply(&mut self.scene, tile) {
                Ok(()) => {
                    open = false;
                    self.log(format!("Updated {} and {}", batch.x.name(), batch.y.name()));
                }
                Err(e) => self.error(e),
            }
        }
        self.study.open = open;
        if !open {
            self.study.job = None;
            self.study.images.clear();
            self.study.batch = None;
        }
        if refresh && let Err(e) = self.start_study() {
            self.error(e);
        }
    }
}
