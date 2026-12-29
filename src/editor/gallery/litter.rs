//! A single volatile mesh shared by the three detail views. It goes
//! through the renderer's transient geometry pool and never enters an
//! authored object, the undo stack or a project file.
use super::*;
use crate::fracture::{Fragment, Piece};
use std::sync::Arc;

fn handle(recipe: &Litter, index: u32) -> Fragment {
    let model = crate::assets::cover_sample(recipe, index);
    Fragment(Arc::new(Piece { center: Vec3::ZERO, model, volume: 0. }))
}

struct Sample {
    recipe: Litter,
    index: u32,
    handle: Fragment,
}
pub(in crate::editor) struct Swatch {
    id: Id,
    source: String,
    original: Litter,
    draft: Litter,
    variant: u32,
    single: bool,
    saved: bool,
    sample: Option<Sample>,
    thumbs: Vec<Result<eg::TextureHandle, String>>,
}
impl Swatch {
    fn matches(&self, id: Id, source: &str) -> bool {
        id == self.id && source == self.source
    }
    fn effective(&self) -> &Litter {
        if self.saved { &self.original } else { &self.draft }
    }
    fn build(&mut self) -> (Fragment, bool) {
        let mut recipe = self.effective().clone();
        self.variant = self.variant.min(recipe.variants.saturating_sub(1));
        if self.single {
            recipe.pieces = 1;
            recipe.radius = 0.;
            recipe.length.x = recipe.length.y;
        }
        if let Some(sample) = &self.sample
            && sample.recipe == recipe
            && sample.index == self.variant
        {
            return (sample.handle.clone(), false);
        }
        if self.sample.as_ref().is_none_or(|s| s.recipe != recipe) {
            self.thumbs.clear();
        }
        let handle = handle(&recipe, self.variant);
        self.sample = Some(Sample { recipe, index: self.variant, handle: handle.clone() });
        (handle, true)
    }

    pub(super) fn show_variants(&mut self, ui: &mut Ui, r: &mut Renderer, available: f32) {
        let Some(sample) = self.sample.as_ref() else {
            return;
        };
        let count = sample.recipe.variants as usize;
        // Never stall a slider to draw every alternative. Generate a single
        // thumbnail on each idle frame and retain it until the recipe changes.
        if self.thumbs.len() < count && !ui.input(|i| i.pointer.any_down()) {
            let index = self.thumbs.len() as u32;
            let handle =
                if index == sample.index { sample.handle.clone() } else { handle(&sample.recipe, index) };
            let m = Mesh { source: self.source.clone(), part: 0, fragment: Some(handle), ..Default::default() };
            self.thumbs.push(
                r.thumbnail(m)
                    .map(|image| {
                        let image = eg::ColorImage::from_rgba_unmultiplied(
                            [image.width() as usize, image.height() as usize],
                            image.as_raw(),
                        );
                        ui.ctx().load_texture("Ground cover variant", image, eg::TextureOptions::LINEAR)
                    })
                    .map_err(|e| e.to_string()),
            );
            if self.thumbs.len() < count {
                ui.ctx().request_repaint();
            }
        }
        let gap = 7.;
        let width = ((available + gap) / count as f32 - gap).clamp(104., 192.);
        let height = (ui.available_height() - 8.).clamp(82., 135.).min(width * 0.79);
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for j in 0..count {
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), eg::Sense::click());
                if response.clicked() {
                    self.variant = j as u32;
                }
                let picked = self.variant == j as u32;
                let inside = response.hovered() || response.has_focus();
                let paint = ui.painter_at(rect);
                let stroke = if picked {
                    MINT
                } else if inside {
                    SKY
                } else {
                    EDGE
                };
                let tile = rect.shrink(2.);
                paint.rect_filled(tile, 4., eg::Color32::from_rgb(114, 119, 123));
                let mut label = format!("Show variant {}", j + 1);
                match self.thumbs.get(j) {
                    Some(Ok(image)) => {
                        let center = tile.center();
                        let shape = vec2(4., 3.) * ((height - 8.) / 3.).min((width - 8.) / 4.);
                        paint.image(
                            image.id(),
                            Rect::from_center_size(center, shape),
                            Rect::from_min_max(eg::Pos2::ZERO, eg::pos2(1., 1.)),
                            eg::Color32::WHITE,
                        );
                    }
                    Some(Err(error)) => {
                        label = error.clone();
                        paint.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "Unavailable",
                            FontId::proportional(11.),
                            TEXT,
                        );
                    }
                    None => {
                        paint.text(rect.center(), Align2::CENTER_CENTER, "…", FontId::proportional(16.), TEXT);
                    }
                }
                paint.rect_stroke(
                    rect,
                    5.,
                    eg::Stroke::new(if picked || inside { 1.65 } else { 1. }, stroke),
                    eg::StrokeKind::Inside,
                );
                let tag = Rect::from_min_size(rect.left_top() + vec2(7., 7.), vec2(25., 19.));
                paint.rect_filled(tag, 3., if picked { MINT } else { eg::Color32::from_black_alpha(163) });
                paint.text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    format!("{:02}", j + 1),
                    FontId::monospace(11.),
                    if picked { VOID } else { TEXT },
                );
                response.on_hover_text(label);
            }
        });
    }
    pub(super) fn controls(&mut self, ui: &mut Ui) -> Option<bool> {
        let was_single = self.single;
        let variants = self.effective().variants;
        let variant = &mut self.variant;
        eg::ComboBox::from_id_salt("cover-variant")
            .width(99.)
            .selected_text(format!("Variant {}", (*variant + 1).min(variants)))
            .show_ui(ui, |ui| {
                for i in 0..variants {
                    ui.selectable_value(variant, i, format!("Variant {}", i + 1));
                }
            });
        ui.selectable_value(&mut self.single, false, "Patch");
        ui.selectable_value(&mut self.single, true, "One piece")
            .on_hover_text("Show one piece at maximum length with the same seed");
        if self.draft != self.original {
            ui.separator();
            ui.selectable_value(&mut self.saved, true, "Saved");
            ui.selectable_value(&mut self.saved, false, "Draft");
        }
        (was_single != self.single).then_some(self.single)
    }
}

impl Gallery {
    pub(in crate::editor) fn draft(
        &mut self,
        id: Id,
        source: &str,
        root: &Path,
    ) -> anyhow::Result<&mut Swatch> {
        if self.cover.as_ref().is_none_or(|s| !s.matches(id, source)) {
            let original = Litter::load(root, source)?;
            self.cover = Some(Swatch {
                id,
                source: source.into(),
                draft: original.clone(),
                original,
                variant: 0,
                single: false,
                saved: false,
                sample: None,
                thumbs: Vec::new(),
            });
        }
        Ok(self.cover.as_mut().unwrap())
    }
    pub(super) fn swatch(&mut self, item: &Entity, root: &Path) -> Option<Entity> {
        let mesh = item.mesh.as_ref()?;
        let key = &mesh.source;
        if Litter::from_key(key).is_none() && project::ext(key) != "litter" {
            self.cover = None;
            return None;
        }
        let swatch = self.draft(item.id, key, root).ok()?;
        let (sample, changed) = swatch.build();
        if changed {
            self.fit_cache = None;
            self.state = None;
        }
        let mut subject = item.clone();
        let m = subject.mesh.as_mut()?;
        m.fragment = Some(sample);
        m.part = 0;
        Some(subject)
    }
    pub(super) fn displayed<'a>(&'a self, id: Id, mesh: &'a Mesh) -> &'a Mesh {
        if self.subject == id
            && self.cover.as_ref().is_some_and(|s| s.matches(id, &mesh.source))
            && let Some(current) = self
                .scene
                .as_ref()
                .and_then(|s| s.entities.iter().find(|e| IDENTIFIERS.contains(&e.id)))
                .and_then(|e| e.mesh.as_ref())
        {
            return current;
        }
        mesh
    }
}
impl Swatch {
    pub(in crate::editor) fn edit(&mut self, recipe: &Litter) {
        if *recipe != self.draft {
            self.draft = recipe.clone();
            self.saved = false;
        }
    }
    pub(in crate::editor) fn initial(&self) -> &Litter {
        &self.original
    }
}
