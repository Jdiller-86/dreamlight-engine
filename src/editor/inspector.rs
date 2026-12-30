use super::{theme::*, *};
use crate::audio;
use egui::{self as eg, DragValue, RichText as Rich, ScrollArea, Ui};
use egui_phosphor::regular as ic;

pub(super) const LAYER_PALETTE: [eg::Color32; 4] = [
    eg::Color32::from_rgb(250, 145, 57),
    eg::Color32::from_rgb(63, 202, 247),
    eg::Color32::from_rgb(56, 235, 164),
    eg::Color32::from_rgb(231, 108, 241),
];
pub(super) fn stem(key: &str) -> String {
    let raw = Path::new(key).file_stem().unwrap_or_default().to_string_lossy().replace('_', " ");
    let raw = raw
        .rsplit_once('-')
        .filter(|(_, s)| s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit()))
        .map_or(raw.as_str(), |(r, _)| r);
    let mut c = raw.chars();
    c.next().map_or_else(String::new, |x| x.to_uppercase().collect::<String>() + c.as_str())
}
pub(super) fn material_folders(assets: &[String]) -> Vec<String> {
    assets
        .iter()
        .filter(|s| project::is_image(s) && Path::new(s).file_stem().is_some_and(|n| n == "diff"))
        .filter_map(|p| p.rsplit_once('/').map(|(k, _)| k.to_owned()))
        .chain(assets.iter().filter(|k| project::ext(k) == "dlgraph").cloned())
        .collect()
}
pub(super) fn text(ui: &mut Ui, label: &str, v: &mut String) {
    row(ui, label, |ui| {
        ui.add_sized([ui.available_width(), 24.], eg::TextEdit::singleline(v));
    });
}
pub(super) fn uint(ui: &mut Ui, label: &str, v: &mut u32, max: u32) {
    row(ui, label, |ui| {
        ui.add_sized([ui.available_width(), 24.], DragValue::new(v).range(0..=max));
    });
}
pub(super) fn pair(ui: &mut Ui, label: &str, v: &mut Vec2, low: f32, high: f32) {
    row(ui, label, |ui| {
        let w = (ui.available_width() - 6.) * 0.5;
        for i in 0..2 {
            ui.add_sized([w, 24.], DragValue::new(&mut v[i]).range(low..=high).speed(0.025).max_decimals(3));
        }
    });
}
pub(super) fn file<'a>(
    ui: &mut Ui,
    label: &str,
    current: &mut String,
    paths: impl IntoIterator<Item = &'a str>,
    empty: &str,
) {
    row(ui, label, |ui| {
        let name = if current.is_empty() { empty.into() } else { stem(current) };
        eg::ComboBox::from_id_salt("paths")
            .selected_text(&name)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                ui.set_min_width(175.);
                if !empty.is_empty() {
                    ui.selectable_value(current, String::new(), empty);
                }
                for p in paths {
                    ui.push_id(p, |ui| {
                        ui.selectable_value(current, p.to_owned(), stem(p)).on_hover_text(p);
                    });
                }
            })
            .response
            .on_hover_text(if current.is_empty() { empty } else { current });
    });
}

// Keep edits local until the artist grows a new family. The previous recipe
// remains readable by undo, prefabs and any other open scene.
fn species(ui: &mut Ui, tree: &mut Species, assets: &[String]) -> (bool, bool) {
    let mut apply = false;
    let mut all = false;
    section(ui, ic::TREE_EVERGREEN, "Tree generator", true, |ui| {
        let form = tree.form;
        combo(ui, "Family", &mut tree.form, TreeForm::ALL);
        if form != tree.form {
            *tree = Species::preset(tree.form);
        }
        uint(ui, "Seed", &mut tree.seed, u32::MAX);
        uint(ui, "Variants", &mut tree.variants, 12);
        tree.variants = tree.variants.max(1);
        pair(ui, "Height (m)", &mut tree.height, 0.15, 250.);
        tree.height.y = tree.height.y.max(tree.height.x);
        pair(ui, "Radius (m)", &mut tree.radius, 0.01, 10.);
        tree.radius.y = tree.radius.y.max(tree.radius.x);
        slider(ui, "Crown base", &mut tree.crown, 0.0..=1.);
        value(ui, "Spread (m)", &mut tree.width, 0.05..=18., 0.05);
        uint(ui, "Branches", &mut tree.branches, 210);
        slider(ui, "Foliage", &mut tree.density, 0.0..=1.);
        slider(ui, "Moss", &mut tree.moss, 0.0..=1.);
        rgb(ui, "Needle tint", &mut tree.tint);
        eg::CollapsingHeader::new("Growth and bark").show_unindented(ui, |ui| {
            slider(ui, "Wind", &mut tree.wind, 0.0..=1.);
            slider(ui, "Droop", &mut tree.droop, 0.0..=1.);
            let max_stubs = if tree.form == TreeForm::Snag { 1. } else { 2. };
            slider(ui, "Deadwood", &mut tree.deadwood, 0.0..=max_stubs);
            slider(ui, "Bend", &mut tree.crookedness, 0.0..=2.5);
            slider(ui, "Side shoots", &mut tree.ramification, 0.0..=1.);
            slider(ui, "Spray size", &mut tree.spray_size, 0.1..=4.);
            slider(ui, "Root flare", &mut tree.flare, 0.0..=4.);
            slider(ui, "Furrows", &mut tree.furrows, 0.0..=3.);
            if tree.form == TreeForm::Redwood {
                slider(ui, "Bark cracks", &mut tree.rind, 0.0..=2.);
                slider(ui, "Branch collars", &mut tree.collars, 0.0..=2.);
            }
            slider(ui, "Taper", &mut tree.taper, 0.1..=2.5);
            slider(ui, "Lean", &mut tree.lean, 0.0..=5.);
            let maps = material_folders(assets);
            file(ui, "Bark", &mut tree.bark, maps.iter().map(String::as_str), "Automatic");
            file(ui, "Bark relief", &mut tree.rind_map, maps.iter().map(String::as_str), "None");
            file(ui, "Twig atlas", &mut tree.sprays, maps.iter().map(String::as_str), "Automatic");
        });
        ui.horizontal(|ui| {
            if primary(ui, "Grow", MINT)
                .on_hover_text("Save a new recipe and update the selected object")
                .clicked()
            {
                apply = true;
            }
            if ui.button("Grow all").on_hover_text("Replace every use of this family in this scene").clicked() {
                apply = true;
                all = true;
            }
            if icon(ui, ic::DICE_FIVE, "Change seed", false).clicked() {
                tree.seed = crate::terrain::hash(tree.seed.wrapping_add(173));
            }
        });
    });
    (apply, all)
}

fn ground_cover(ui: &mut Ui, recipe: &mut Litter, original: &Litter, live: bool) -> (bool, bool, bool) {
    let mut preview = false;
    let mut apply = false;
    let mut all = false;
    section(ui, ic::LEAF, "Ground cover", true, |ui| {
        ui.horizontal(|ui| {
            preview = flat(ui, "Live preview", live)
                .on_hover_text("Inspect a draft in the Model view before generating an asset")
                .clicked();
            if recipe != original
                && ui.button("Reset").on_hover_text("Return all controls to the saved recipe").clicked()
            {
                *recipe = original.clone();
            }
        });
        let kind = recipe.kind;
        combo(ui, "Family", &mut recipe.kind, Debris::ALL);
        if kind != recipe.kind {
            *recipe = Litter::preset(recipe.kind);
        }
        uint(ui, "Seed", &mut recipe.seed, u32::MAX);
        uint(ui, "Variants", &mut recipe.variants, 12);
        recipe.variants = recipe.variants.max(1);
        let limit = recipe.limit();
        uint(ui, "Pieces", &mut recipe.pieces, limit);
        recipe.pieces = recipe.pieces.max(1);
        value(ui, "Radius (m)", &mut recipe.radius, 0.0..=20., 0.002);
        pair(ui, "Length (m)", &mut recipe.length, 0.001, 12.);
        recipe.length.y = recipe.length.y.max(recipe.length.x);
        slider(ui, "Width", &mut recipe.width, 0.05..=6.);
        if recipe.kind == Debris::Gravel {
            slider(ui, "Thickness", &mut recipe.pebble.thickness, 0.07..=1.45);
            slider(ui, "Rounding", &mut recipe.pebble.rounding, 0.0..=1.);
            slider(ui, "Iron stain", &mut recipe.pebble.iron, 0.0..=1.);
        } else {
            slider(ui, "Curl", &mut recipe.curl, 0.0..=3.);
        }
        slider(ui, "Alignment", &mut recipe.alignment, 0.0..=1.);
        if recipe.kind == Debris::Needles {
            slider(ui, "Pairs", &mut recipe.needle.pairs, 0.0..=1.);
            slider(ui, "Twist", &mut recipe.needle.twist, 0.0..=1.);
            slider(ui, "Dryness", &mut recipe.needle.dryness, 0.0..=1.);
        }
        if recipe.kind == Debris::Leaves {
            combo(ui, "Blade", &mut recipe.blade.shape, LeafShape::ALL);
            slider(ui, "Serration", &mut recipe.blade.teeth, 0.0..=1.);
            slider(ui, "Weathering", &mut recipe.blade.weathering, 0.0..=1.);
        }
        rgb(ui, "Tint", &mut recipe.tint);
        ui.horizontal(|ui| {
            apply = primary(ui, "Generate", MINT).clicked();
            all = ui
                .button("Update all")
                .on_hover_text("Update every use of this recipe in the current scene")
                .clicked();
            if icon(ui, ic::DICE_FIVE, "Change seed", false).clicked() {
                recipe.seed = crate::terrain::hash(recipe.seed.wrapping_add(715));
            }
        });
    });
    (apply || all, all, preview)
}
fn camera(ui: &mut Ui, c: &mut Camera) {
    vector(ui, "Position", &mut c.position, 0.04);
    value(ui, "Heading", &mut c.yaw, -3600.0..=3600., 0.3);
    value(ui, "Pitch", &mut c.pitch, -89.8..=89.8, 0.2);
    value(ui, "Roll", &mut c.roll, -180.0..=180., 0.1);
    slider(ui, "Vertical FOV", &mut c.fov, 10.0..=130.);
    value(ui, "Near clip", &mut c.near, 0.005..=5., 0.005);
    value(ui, "Far clip", &mut c.far, 10.0..=65000., 1.);
}
fn transmission_control(ui: &mut Ui, s: &mut Surface, imported: Option<&ThinLayer>, view: &mut ViewMode) {
    let mut filter = s.thin.is_some();
    if ui
        .checkbox(&mut filter, "Thin material override")
        .on_hover_text(
            "Edit the diffuse transmission of leaves, paper or cloth. Clear to use the source settings.",
        )
        .changed()
    {
        s.thin = filter.then(|| imported.cloned().unwrap_or_default());
    }
    if let Some(thin) = &mut s.thin {
        slider(ui, "Through light", &mut thin.amount, 0.0..=1.);
        rgb(ui, "Light filter", &mut thin.filter);
        quiet(ui, "A translucency map supplies color. Transmission map alpha scales the amount.");
    } else if let Some(t) = imported {
        quiet(ui, format!("Imported transmission   {:.0}%", t.amount * 100.));
    } else {
        slider(ui, "Leaf scattering", &mut s.transmission, 0.0..=1.);
    }
    let active = *view == ViewMode::Transmission;
    if flat(ui, "Check transmission", active).clicked() {
        *view = if active { ViewMode::Lit } else { ViewMode::Transmission };
    }
}
fn coating_control(ui: &mut Ui, s: &mut Surface, view: &mut ViewMode) {
    let mut enabled = s.coating.is_some();
    if ui
        .checkbox(&mut enabled, "Layered paint wear")
        .on_hover_text(
            "Add chipped edges, scratches, grime and dust to an opaque material. Works on moving models.",
        )
        .changed()
    {
        s.coating = enabled.then(Coating::default);
        if !enabled && *view == ViewMode::Coating {
            *view = ViewMode::Lit;
        }
    }
    let Some(c) = &mut s.coating else { return };
    combo(ui, "Under paint", &mut c.substrate, Substrate::ALL);
    slider(ui, "Edge loss", &mut c.chips, 0.0..=1.);
    slider(ui, "Scratches", &mut c.scratches, 0.0..=1.);
    slider(ui, "Grime", &mut c.grime, 0.0..=1.);
    slider(ui, "Dust", &mut c.dust, 0.0..=1.);
    let active = *view == ViewMode::Coating;
    if flat(ui, "Inspect wear", active).clicked() {
        *view = if active { ViewMode::Lit } else { ViewMode::Coating };
    }
    if *view == ViewMode::Coating {
        quiet(ui, "Amber shows exposed edges and scratches, cyan shows grime and violet shows dust.");
    }
    quiet(ui, "Applies to opaque, non-emissive surfaces. Smooth bevels catch edge wear.");
}
fn choose_material_slot(ui: &mut Ui, m: &mut Mesh, selected: &mut String, r: &Renderer) -> bool {
    if let Some(model) = r.resources.model(&m.source) {
        let slots: std::collections::BTreeSet<&str> =
            model.parts.iter().map(|p| p.material.slot.as_ref()).filter(|s| !s.is_empty()).collect();
        if !slots.contains(selected.as_str()) && !m.slots.contains_key(selected) {
            selected.clear();
        }
        if !slots.is_empty() || !m.slots.is_empty() {
            row(ui, "Slot", |ui| {
                eg::ComboBox::from_id_salt("material_slots")
                    .selected_text(if selected.is_empty() { "Whole mesh" } else { selected.as_str() })
                    .width(ui.available_width())
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(selected, String::new(), "Whole mesh");
                        for &name in &slots {
                            let label = if m.slots.contains_key(name) {
                                format!("{name}   •")
                            } else {
                                name.to_owned()
                            };
                            ui.selectable_value(selected, name.to_owned(), label);
                        }
                        for key in m.slots.keys().filter(|k| !slots.contains(k.as_str())) {
                            ui.selectable_value(selected, key.clone(), format!("{key}   (missing)"));
                        }
                    });
            });
        }
    }
    if !selected.is_empty() {
        let mut independent = m.slots.contains_key(selected);
        if ui
            .checkbox(&mut independent, "Override this slot")
            .on_hover_text("Copy current settings into this slot. Clear to inherit the whole mesh again.")
            .changed()
            && !independent
        {
            m.slots.remove(selected);
        }
        if !independent {
            quiet(ui, "Inherits the whole mesh. Enable an override to edit just this surface.");
            return false;
        }
    }
    true
}

fn present(ui: &mut Ui, label: &str, value: &mut f32) {
    let mut enabled = *value >= 0.;
    row(ui, label, |ui| {
        if ui.checkbox(&mut enabled, "").on_hover_text("Override the source material").changed() {
            *value = if enabled { 0.5 } else { -1. };
        }
        if enabled {
            ui.spacing_mut().slider_width = (ui.available_width() - 56.).max(25.);
            ui.add(eg::Slider::new(value, 0.0..=1.).max_decimals(2));
        } else {
            quiet(ui, "From source");
        }
    });
}
fn transform(ui: &mut Ui, x: &mut Transform) {
    vector(ui, "Position", &mut x.position, 0.025);
    vector(ui, "Rotation", &mut x.rotation, 0.25);
    vector(ui, "Scale", &mut x.scale, 0.01);
    x.scale = x.scale.max(Vec3::splat(0.0001));
    ui.horizontal(|ui| {
        if flat(ui, "Zero rotation", false).clicked() {
            x.rotation = Vec3::ZERO;
        }
        if flat(ui, "Reset scale", false).clicked() {
            x.scale = Vec3::ONE;
        }
    });
}
fn placement(
    ui: &mut Ui,
    id: Id,
    r: &Renderer,
    s: &mut Scatter,
    mesh: bool,
    support: &Option<(String, String)>,
    masks: &[(Id, String)],
) {
    if let Some(points) = r.resources.placements(id) {
        quiet(ui, format!("{} accepted placements", points.len()));
    }
    if support.is_some() || s.on_mesh.is_some() {
        let mut on_mesh = s.on_mesh.is_some();
        if ui.checkbox(&mut on_mesh, "Grow on parent mesh").changed() {
            if on_mesh {
                s.on_mesh = Some(SurfaceScatter::default());
                s.contact = Contact::Rigid;
                s.align = 1.;
            } else {
                s.on_mesh = None;
                s.slope = s.slope.min(90.);
            }
            s.excluded.clear();
        }
    }
    if let Some(settings) = &mut s.on_mesh {
        if let Some((name, source)) = support {
            quiet(ui, format!("Surface  ·  {name}"));
            if let Some(model) = r.resources.model(source) {
                let slots: std::collections::BTreeSet<_> = model
                    .parts
                    .iter()
                    .filter(|p| p.skin.is_none() && p.material.cutoff <= 0. && !p.material.blend)
                    .map(|p| p.material.slot.as_ref())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !slots.is_empty() || !settings.slot.is_empty() {
                    file(ui, "Material", &mut settings.slot, slots, "All opaque");
                }
            }
        } else {
            ui.colored_label(ALERT, "Move this layer under a static mesh.");
        }
        if let Some(info) = r.resources.surface_stats(id) {
            quiet(ui, format!("{:.2} m²   ·   {} samples", info.area, info.tested));
            if info.capped {
                ui.colored_label(WARM, "Sample limit reached. Reduce density.");
            } else if info.area == 0. {
                ui.colored_label(WARM, "No opaque triangles match this filter.");
            }
        }
        ui.checkbox(&mut settings.limited, "Limit to sphere around pivot");
    }
    if mesh {
        let mut stain = s.stain.is_some();
        if ui
            .checkbox(&mut stain, "Tint surface at contact")
            .on_hover_text(
                "Add a soft mark to the surface under each instance, with its own color, relief and roughness.",
            )
            .changed()
        {
            s.stain = stain.then(Stain::default);
        }
        if let Some(mark) = &mut s.stain {
            ui.push_id("stain", |ui| {
                rgb(ui, "Stain color", &mut mark.tint);
                value(ui, "Radius (m)", &mut mark.radius, 0.001..=4., 0.001);
                slider(ui, "Strength", &mut mark.strength, 0.0..=1.);
                slider(ui, "Edge fade", &mut mark.feather, 0.0..=1.);
                slider(ui, "Relief", &mut mark.relief, 0.0..=1.);
                slider(ui, "Roughness", &mut mark.roughness, 0.0..=1.);
            });
        }
    }
    biomes::choose(ui, "Mask", &mut s.biome, masks, "None");
    if s.biome != 0 {
        ui.checkbox(&mut s.invert, "Invert coverage");
        slider(ui, "Density gain", &mut s.influence, 0.0..=4.);
        slider(ui, "Growth", &mut s.growth, 0.0..=1.);
        slider(ui, "Ground tint", &mut s.ground_tint, 0.0..=1.);
    }
    if let Some(f) = &r.resources.field
        && (!s.keep_in.is_empty() || f.spec.biomes.iter().any(|b| b.clear > 0.))
    {
        let caption = if s.keep_in.is_empty() {
            "Keep in clearings".to_owned()
        } else {
            format!("Keep in clearings ({})", s.keep_in.len())
        };
        ui.push_id("clearings",|ui|egui::CollapsingHeader::new(caption).id_salt("refill").show(ui,|ui|{
            quiet(ui,"Check a layer to keep this population where it clears others. Painted exclusions still apply.");
            for b in &f.spec.biomes{
                let mut keep=s.keep_in.contains(&b.id);
                if (b.clear>0. || keep) && ui.push_id(b.id,|ui|ui.checkbox(&mut keep,&b.name)).inner.changed(){
                    if keep {s.keep_in.push(b.id);s.keep_in.sort_unstable();}
                    else{s.keep_in.retain(|&id|id!=b.id);}
                }
            }
            if !s.keep_in.is_empty() && ui.button("Respect all clearings").clicked(){s.keep_in.clear();}
        }));
    }
    scatter(ui, s, mesh);
}
fn scatter(ui: &mut Ui, s: &mut Scatter, mesh: bool) {
    if !s.excluded.is_empty()
        && ui
            .button(format!("Restore {} omitted instances", s.excluded.len()))
            .on_hover_text("This also regrows instances detached by Make unique")
            .clicked()
    {
        s.excluded.clear();
    }
    let mut cells = s.density > 0.;
    if ui.checkbox(&mut cells, "Use density per m²").changed() {
        s.density = if cells { 0.3 } else { 0. };
    }
    if cells {
        value(ui, "Count / m²", &mut s.density, 0.0000001..=20000., 0.005);
    } else {
        uint(ui, "Target count", &mut s.count, 1_000_000);
    }
    uint(ui, "Seed", &mut s.seed, u32::MAX);
    if s.on_mesh.as_ref().is_none_or(|surface| surface.limited) {
        value(ui, "Radius", &mut s.radius, 0.1..=50000., 0.25);
        value(ui, "Inner gap", &mut s.inner, 0.0..=s.radius, 0.1);
    }
    if s.on_mesh.is_none() {
        s.density = s.density.min(349999. / (s.radius * s.radius));
    }
    pair(ui, "Scale", &mut s.scale, 0.001, 500.);
    pair(ui, "Elevation", &mut s.elevation, -10000., 10000.);
    if let Some(surface) = &mut s.on_mesh {
        let mut slopes = Vec2::new(surface.min_slope, s.slope);
        pair(ui, "Tilt (°)", &mut slopes, 0., 180.);
        surface.min_slope = slopes.x;
        s.slope = slopes.y.max(slopes.x);
        pair(ui, "Above land", &mut surface.height, -10000., 10000.);
        surface.height.y = surface.height.y.max(surface.height.x);
        slider(ui, "Facing bias", &mut surface.bias, 0.0..=1.);
        if surface.bias > 0. {
            slider(ui, "Facing (°)", &mut surface.aspect, -180.0..=180.);
            quiet(ui, "0° favors north (−Z), 90° east (+X).");
        }
        value(ui, "Patch (m)", &mut surface.patch, 0.001..=10000., 0.005);
    } else {
        slider(ui, "Max slope", &mut s.slope, 0.0..=90.);
    }
    slider(ui, "Clumping", &mut s.clumping, 0.0..=1.);
    value(ui, "Spacing", &mut s.spacing, 0.0..=100., 0.01);
    slider(ui, "Alignment", &mut s.align, 0.0..=1.);
    combo(ui, "Heading", &mut s.bearing.direction, Heading::ALL);
    if s.bearing.direction != Heading::Random {
        slider(ui, "Turn (°)", &mut s.bearing.yaw, -180.0..=180.);
        slider(ui, "Spread (°)", &mut s.bearing.spread, 0.0..=180.);
        match s.bearing.direction {
            Heading::Anchor => {
                quiet(ui, "Point +X away from the closest object in the footprint layer.");
            }
            Heading::MaskEdge => {
                quiet(ui, "Point +X towards lower mask coverage. Flat areas follow the closest footprint.");
            }
            _ => {}
        }
        if s.bearing.direction == Heading::MaskEdge
            || (s.on_mesh.is_none() && matches!(s.bearing.direction, Heading::Downhill | Heading::Contour))
        {
            value(ui, "Sample (m)", &mut s.bearing.span, 0.001..=1000., 0.01);
        }
    }
    if mesh && s.on_mesh.is_none() {
        combo(ui, "Contact", &mut s.contact, Contact::ALL);
    }
    if mesh && s.contact != Contact::Rigid {
        quiet(
            ui,
            match s.contact {
                Contact::Drape => "Bend the mesh to the displaced ground.",
                Contact::Embed => "Follow the slope beneath loose soil and gravel.",
                Contact::Rooted => "Fit the buttress of a generated tree to the slope. Keep the crown upright.",
                _ => "Rest the pivot on the displaced ground.",
            },
        );
    }
    slider(ui, "Tint spread", &mut s.tint_variance, 0.0..=1.);
    value(
        ui,
        if s.on_mesh.is_some() { "Normal lift" } else { "Y offset" },
        &mut s.offset,
        -100.0..=100.,
        0.001,
    );
    value(ui, "Path margin", &mut s.avoid_path, 0.0..=35., 0.01);
    if mesh {
        uint(ui, "Variants", &mut s.variants, 128);
    }
    s.variants = s.variants.max(1);
    value(ui, "Cull distance", &mut s.distance, 1.0..=65536., 0.5);
    slider(ui, "Distance taper", &mut s.taper, 0.0..=1.);
}
fn decal(ui: &mut Ui, d: &mut Decal, assets: &[String], parent: Id, view: &mut ViewMode) {
    vector(ui, "Stamp size", &mut d.size, 0.005);
    d.size = d.size.clamp(Vec3::splat(0.0001), Vec3::splat(65536.));
    combo(ui, "Receiver", &mut d.receiver, Receiver::ALL);
    if d.receiver == Receiver::Parent && parent == 0 {
        ui.colored_label(WARM, "Choose a parent mesh to receive the decal.");
    }
    combo(ui, "Blend", &mut d.pigment, Pigment::ALL);
    combo(ui, "Outline", &mut d.shape, StampShape::ALL);
    let dirs = material_folders(assets);
    file(
        ui,
        "Maps",
        &mut d.maps,
        dirs.iter()
            .map(String::as_str)
            .chain(assets.iter().filter(|k| project::is_image(k)).map(String::as_str)),
        "Solid",
    );
    if d.pigment != Pigment::Relief {
        rgb(ui, "Tint", &mut d.tint);
    }
    slider(ui, "Opacity", &mut d.opacity, 0.0..=1.);
    slider(ui, "Edge fade", &mut d.feather, 0.0..=1.);
    slider(ui, "Wear", &mut d.weathering, 0.0..=1.);
    slider(ui, "Settle", &mut d.settle, -1.0..=1.);
    if d.settle != 0. {
        quiet(ui, if d.settle > 0. { "Collect in crevices." } else { "Wear on exposed edges." });
    }
    slider(ui, "Angle limit", &mut d.angle, 1.0..=90.);
    slider(ui, "Normals", &mut d.normal, 0.0..=4.);
    present(ui, "Roughness", &mut d.roughness);
    present(ui, "Metallic", &mut d.metallic);
    pair(ui, "Tiles", &mut d.tiles, 0.01, 128.);
    uint(ui, "Seed", &mut d.seed, u32::MAX);
    row(ui, "Draw order", |ui| {
        ui.add_sized([ui.available_width(), 24.], DragValue::new(&mut d.order).range(-32768..=32767))
            .on_hover_text("Higher values land on top. Ties use the order in the scene.");
    });
    let active = *view == ViewMode::Decals;
    if flat(ui, "Show decal coverage", active).clicked() {
        *view = if active { ViewMode::Lit } else { ViewMode::Decals };
    }
    if active {
        quiet(ui, "Amber shows paint, blue shows stains and violet shows relief.");
    }
    quiet(ui, "X and Z size the mark. Y sets the depth. Shift-click a surface to stamp a copy.");
}
fn mist(ui: &mut Ui, v: &mut Mist) {
    combo(ui, "Shape", &mut v.shape, FogShape::ALL);
    ui.small("Scale gives the full size in metres. Rotate and move the volume with its transform.");
    let mut clear = v.clear > 0.;
    if ui.checkbox(&mut clear, "Clear existing fog").changed() {
        v.clear = if clear { 1. } else { 0. };
    }
    if clear {
        slider(ui, "Removal", &mut v.clear, 0.001..=1.);
    } else {
        rgb(ui, "Tint", &mut v.tint);
        value(ui, "Density / m", &mut v.density, 0.0..=4., 0.0005);
    }
    slider(ui, "Feather", &mut v.feather, 0.001..=1.);
    slider(ui, "Variation", &mut v.detail, 0.0..=1.);
    if v.detail > 0. {
        value(ui, "Scale (m)", &mut v.scale, 0.01..=500., 0.02);
        vector(ui, "Drift (m/s)", &mut v.velocity, 0.01);
    }
}

pub(super) fn variations(ui: &mut Ui, clips: &mut Vec<String>, assets: &[String], label: &str, default: &str) {
    let n = clips.len();
    ui.horizontal(|ui| {
        ui.label(Rich::new(format!("{n} {label}")).color(TEXT));
        if n < 64 && icon(ui, ic::PLUS, "Add a variation", false).clicked() {
            clips.push(default.to_owned());
        }
        if n > 0 && icon(ui, ic::MINUS, "Remove last variation", false).clicked() {
            clips.pop();
        }
    });
    for (j, track) in clips.iter_mut().enumerate() {
        ui.push_id(j, |ui| {
            file(
                ui,
                &format!("Take {}", j + 1),
                track,
                audio::SYNTH
                    .iter()
                    .copied()
                    .chain(assets.iter().filter(|s| project::is_audio(s)).map(String::as_str)),
                "",
            )
        });
    }
}
fn emitter(ui: &mut Ui, e: &mut Emitter, assets: &[String]) {
    ui.checkbox(&mut e.enabled, "Enabled");
    let was = e.effect;
    combo(ui, "Preset", &mut e.effect, Effect::ALL);
    if e.effect != was && e.effect == Effect::Drops {
        *e = Emitter { enabled: e.enabled, impacts: e.impacts.take(), ..Emitter::drops() };
    }
    if e.effect == Effect::Drops {
        quiet(ui, "Place this source over a pool. Drops fall vertically and send out rings at the waterline.");
        rgb(ui, "Color", &mut e.color);
        value(ui, "Drops / sec", &mut e.rate, 0.0..=60., 0.05);
        value(ui, "Release (m/s)", &mut e.speed, 0.0..=50., 0.02);
        value(ui, "Radius (m)", &mut e.radius, 0.0..=30., 0.005);
        let mut mm = e.size * 1000.;
        value(ui, "Drop (mm)", &mut mm, 0.5..=20., 0.1);
        if (e.size * 1000. - mm).abs() > 0.0001 {
            e.size = mm * 0.001;
        }
        slider(ui, "Splash", &mut e.spread, 0.0..=3.);
        value(ui, "Max flight (s)", &mut e.life, 0.01..=8., 0.01);
        value(ui, "Gravity", &mut e.gravity, -100.0..=0., 0.02);
        value(ui, "Intensity", &mut e.strength, 0.0..=80., 0.05);
        let mut enabled = e.impacts.is_some();
        if ui.checkbox(&mut enabled, "Sound on water contact").changed() {
            e.impacts = enabled.then(DropAudio::default);
        }
        if let Some(impact) = &mut e.impacts {
            slider(ui, "Impact gain", &mut impact.gain, 0.0..=4.);
            variations(ui, &mut impact.clips, assets, "water sounds", "");
        }
        return;
    }
    rgb(ui, "Color", &mut e.color);
    value(ui, "Rate / sec", &mut e.rate, 0.0..=25000., 0.4);
    value(ui, "Speed", &mut e.speed, 0.0..=500., 0.05);
    slider(ui, "Spread", &mut e.spread, 0.0..=3.);
    value(ui, "Lifetime", &mut e.life, 0.01..=90., 0.01);
    value(ui, "Radius", &mut e.radius, 0.0..=200., 0.015);
    value(ui, "Size", &mut e.size, 0.001..=30., 0.002);
    value(ui, "Gravity", &mut e.gravity, -100.0..=100., 0.02);
    value(ui, "Intensity", &mut e.strength, 0.0..=80., 0.05);
}
fn emitter_sound(ui: &mut Ui, s: &mut Sound, assets: &[String]) {
    file(
        ui,
        "Clip",
        &mut s.clip,
        audio::SYNTH.iter().copied().chain(assets.iter().filter(|s| project::is_audio(s)).map(String::as_str)),
        "Silence",
    );
    combo(ui, "Channel", &mut s.bus, Bus::ALL);
    slider(ui, "Gain", &mut s.gain, 0.0..=2.);
    slider(ui, "Pitch", &mut s.pitch, 0.25..=2.);
    value(ui, "Radius", &mut s.radius, 0.1..=1500., 0.1);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut s.autoplay, "Play on start");
        ui.checkbox(&mut s.looping, "Loop");
        ui.checkbox(&mut s.spatial, "Spatial");
    });
}
fn body(ui: &mut Ui, b: &mut Body, parent: Id, scatter: bool) {
    if scatter {
        b.motion = MotionType::Static;
        quiet(ui, "Static collision for each generated instance.");
    } else if parent == 0 {
        combo(ui, "Motion", &mut b.motion, MotionType::ALL);
    } else {
        combo(ui, "Motion", &mut b.motion, &[MotionType::Static, MotionType::Kinematic]);
    }
    combo(ui, "Shape", &mut b.shape, Collider::ALL);
    if !matches!(b.shape, Collider::Hull | Collider::Triangles) {
        vector(ui, "Half size", &mut b.extents, 0.01);
        b.extents = b.extents.max(Vec3::splat(0.001));
        vector(ui, "Offset", &mut b.offset, 0.01);
    }
    value(ui, "Density", &mut b.density, 0.001..=150000., 0.05);
    slider(ui, "Friction", &mut b.friction, 0.0..=3.);
    slider(ui, "Bounce", &mut b.bounce, 0.0..=1.);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut b.sensor, "Sensor");
        ui.checkbox(&mut b.ccd, "Continuous collision");
    });
    vector(ui, "Velocity", &mut b.velocity, 0.05);
}
fn component<T>(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    open: bool,
    v: &mut Option<T>,
    f: impl FnOnce(&mut Ui, &mut T),
) {
    let Some(value) = v.as_mut() else { return };
    let mut remove = false;
    ui.push_id(title, |ui| {
        section(ui, icon, title, open, |ui| {
            f(ui, value);
            remove = ui
                .add(
                    eg::Button::new(
                        Rich::new(format!("{}   Remove {title}", ic::MINUS_CIRCLE)).size(11.5).color(SUB),
                    )
                    .frame_when_inactive(false),
                )
                .clicked();
        })
    });
    if remove {
        *v = None;
    }
}
impl Editor {
    pub(super) fn inspector(&mut self, ui: &mut Ui, r: &mut Renderer) {
        ui.horizontal(|ui| {
            heading(ui, "Inspector");
            right(ui, |ui| {
                if let Selection::Object(id) = self.selection {
                    let lock = self.scene.get(id).is_some_and(|e| e.locked);
                    if icon(ui, if lock { ic::LOCK_SIMPLE } else { ic::LOCK_SIMPLE_OPEN }, "Lock object", lock)
                        .clicked()
                        && let Some(e) = self.scene.get_mut(id)
                    {
                        e.locked = !lock;
                    }
                    quiet(ui, format!("#{id}"));
                } else {
                    quiet(ui, "Scene");
                }
            });
        });
        line(ui);
        let sel = self.selection;
        ScrollArea::vertical()
            .id_salt(("Inspector scroll", format!("{sel:?}"), self.in_motion()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 5.).max(210.));
                ui.add_space(3.);
                match sel {
                    Selection::World => self.world_panel(ui),
                    Selection::Lighting => self.lighting_panel(ui, r),
                    Selection::Terrain => self.terrain_panel(ui, r),
                    Selection::Biomes => self.biome_panel(ui, r),
                    Selection::Player => self.player_panel(ui),
                    Selection::Object(id) if self.in_motion() => self.motion_inspector(ui, r, id),
                    Selection::Object(id) => self.object_panel(ui, id, r),
                }
                ui.add_space(8.);
            });
    }
    fn world_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(Rich::new(ic::CLOUD_SUN).color(WARM).size(23.));
            ui.label(Rich::new("Environment").size(16.).strong());
        });
        self.setups(ui);
        let w = &mut self.scene.environment;
        section(ui, ic::SUN, "Sun & sky", true, |ui| {
            if ui.button("Compare settings…").clicked() {
                self.study.prepare(false);
            }
            slider(ui, "Azimuth", &mut w.sun_azimuth, -360.0..=360.);
            slider(ui, "Elevation", &mut w.sun_altitude, -90.0..=90.);
            rgb(ui, "Sun color", &mut w.sun_color);
            value(ui, "Sun radius (°)", &mut w.sun_radius, 0.0..=2., 0.005);
            value(ui, "Intensity", &mut w.sun_strength, 0.0..=500., 0.1);
            slider(ui, "Sky light", &mut w.sky_light, 0.0..=4.);
            file(
                ui,
                "Sky dome",
                &mut w.sky,
                self.assets.iter().filter(|k| project::ext(k) == "hdr").map(String::as_str),
                "Procedural",
            );
            if !w.sky.is_empty() {
                slider(ui, "Rotation", &mut w.sky_rotation, 0.0..=360.);
                value(ui, "Brightness", &mut w.sky_brightness, 0.0..=15., 0.02);
            }
            rgb(ui, "Ground", &mut w.ground_color);
            value(ui, "Day length", &mut w.day_minutes, 0.0..=1440., 0.05);
        });
        section(ui, ic::CLOUD, "Atmosphere", true, |ui| {
            rgb(ui, "Fog color", &mut w.fog_color);
            value(ui, "Fog density", &mut w.fog_density, 0.0..=0.5, 0.0001);
            value(ui, "Falloff", &mut w.fog_falloff, 0.0..=5., 0.002);
            value(ui, "Clear air (m)", &mut w.fog_start, 0.0..=500., 0.05);
            slider(ui, "Anisotropy", &mut w.anisotropy, 0.0..=0.92);
            slider(ui, "Light shafts", &mut w.shafts, 0.0..=4.);
            slider(ui, "Wind", &mut w.wind, 0.0..=3.);
        });
        section(ui, ic::CLOUD_SUN, "Volumetric light", false, |ui| {
            let a = &mut w.air;
            ui.checkbox(&mut a.enabled, "Light fog in 3D");
            ui.small("Mist volumes also enable this pass. View Scattering to isolate the light in the air.");
            value(ui, "Range (m)", &mut a.range, 1.0..=2000., 0.2);
            slider(ui, "Local lights", &mut a.lights, 0.0..=20.);
            slider(ui, "History", &mut a.history, 0.0..=0.98);
            slider(ui, "Variation", &mut a.detail, 0.0..=1.);
            if a.detail > 0. {
                value(ui, "Scale (m)", &mut a.scale, 0.01..=500., 0.05);
                value(ui, "Drift X (m/s)", &mut a.drift.x, -100.0..=100., 0.01);
                value(ui, "Drift Z (m/s)", &mut a.drift.y, -100.0..=100., 0.01);
            }
            if ui.selectable_label(self.options.view == ViewMode::Scattering, "Isolate scattering").clicked() {
                self.options.view = if self.options.view == ViewMode::Scattering {
                    ViewMode::Lit
                } else {
                    ViewMode::Scattering
                };
            }
        });
        section(ui, ic::CLOUD_RAIN, "Weather", false, |ui| {
            slider(ui, "Wetness", &mut w.wetness, 0.0..=1.);
            slider(ui, "Rain", &mut w.rain, 0.0..=1.);
            slider(ui, "Snow", &mut w.snow, 0.0..=1.);
        });
        section(ui, ic::WAVES, "Water", false, |ui| {
            ui.checkbox(&mut w.water, "Water surface");
            value(ui, "Level", &mut w.water_height, -4000.0..=4000., 0.01);
            rgb(ui, "Deep water", &mut w.water_color);
            slider(ui, "Waves", &mut w.wave_strength, 0.0..=3.);
            slider(ui, "Reflection", &mut w.reflection, 0.0..=2.);
        });
        let post = &mut self.scene.post;
        section(ui, ic::APERTURE, "Film & exposure", true, |ui| {
            if ui.button("Edit color curves…").clicked() {
                self.grading.open = true;
                self.grading.sample = true;
                self.options.view = ViewMode::Lit;
            }
            combo(ui, "Tone map", &mut post.tonemap, Tone::ALL);
            slider(ui, "Exposure", &mut post.exposure, -5.0..=5.);
            let meter = &mut post.local_exposure;
            ui.checkbox(&mut meter.enabled, "Local exposure")
                .on_hover_text("Recover shaded and sunlit details while retaining the overall exposure.");
            if meter.enabled {
                slider(ui, "Shadows (EV)", &mut meter.shadows, 0.0..=3.);
                slider(ui, "Highlights (EV)", &mut meter.highlights, 0.0..=3.);
                slider(ui, "Edge weight", &mut meter.edges, 0.0..=1.);
                slider(ui, "Fine contrast", &mut meter.detail, -0.2..=0.4);
                let active = self.options.view == ViewMode::Exposure;
                if flat(ui, "Show exposure map", active).clicked() {
                    self.options.view = if active { ViewMode::Lit } else { ViewMode::Exposure };
                }
                if active {
                    quiet(ui, "Amber lifts shadows. Blue restrains highlights. Gray holds exposure.");
                }
            } else if self.options.view == ViewMode::Exposure {
                self.options.view = ViewMode::Lit;
            }
            slider(ui, "Contrast", &mut post.contrast, 0.25..=2.);
            slider(ui, "Saturation", &mut post.saturation, 0.0..=2.);
            slider(ui, "Warmth", &mut post.temperature, -1.0..=1.);
            slider(ui, "Vignette", &mut post.vignette, 0.0..=1.);
            slider(ui, "Bloom", &mut post.bloom, 0.0..=1.5);
            value(ui, "Focus (m)", &mut post.focus, 0.1..=5000., 0.1);
            slider(ui, "Aperture", &mut post.aperture, 0.0..=2.);
        });
        section(ui, ic::CUBE_TRANSPARENT, "Rendering", false, |ui| {
            combo(ui, "Diffuse", &mut post.diffuse, Diffuse::ALL);
            quiet(ui, "Split compares Lambert and energy-normalized Burley.");
            slider(ui, "Occlusion", &mut post.ao, 0.0..=3.);
            let light = &mut post.contact_light;
            ui.checkbox(&mut light.enabled, "Screen-space bounce")
                .on_hover_text("Trace light from nearby surfaces lit by sunlight or emission.");
            if !light.enabled && self.options.view == ViewMode::ScreenBounce {
                self.options.view = ViewMode::Lit;
            }
            if light.enabled {
                if self.options.quality.rank() < 2 {
                    quiet(ui, "Select High or Ultra to see this effect.");
                }
                value(ui, "Radius (m)", &mut light.radius, 0.01..=5., 0.01);
                value(ui, "Thickness (m)", &mut light.thickness, 0.001..=3., 0.003);
                slider(ui, "Bounce gain", &mut light.strength, 0.0..=5.);
                if flat(ui, "Preview bounce", self.options.view == ViewMode::ScreenBounce).clicked() {
                    self.options.view = if self.options.view == ViewMode::ScreenBounce {
                        ViewMode::Lit
                    } else {
                        ViewMode::ScreenBounce
                    };
                }
            }
            slider(ui, "Sharpen", &mut post.sharpness, 0.0..=1.);
            ui.checkbox(&mut post.temporal, "Temporal AA");
            ui.checkbox(&mut post.fxaa, "FXAA fallback");
            value(ui, "Shadow range", &mut w.shadow_distance, 4.0..=2000., 1.);
        });
        section(ui, ic::CAMERA, "Editor camera", false, |ui| {
            camera(ui, &mut self.camera);
            if ui.button("Restore saved view").clicked() {
                self.camera = self.scene.camera.clone();
            }
        });
        text(ui, "Scene name", &mut self.scene.name);
    }
    fn terrain_panel(&mut self, ui: &mut Ui, r: &Renderer) {
        let Some(t) = self.scene.terrain.as_mut() else {
            if primary(ui, "Create terrain", MINT).clicked() {
                self.scene.terrain = Some(Terrain::default());
            }
            return;
        };
        heading(ui, "Terrain");
        ui.horizontal(|ui| {
            for (index, name) in [(0, "Sculpt"), (1, "Materials"), (2, "Tracks")] {
                if flat(ui, name, self.tracks.tab == index).clicked() {
                    self.tracks.tab = index;
                    self.tool = Tool::Sculpt;
                }
            }
        });
        if self.tracks.tab == 2 {
            self.track_tools(ui, r);
            return;
        }
        let b = &mut self.brush;
        let mut reset = false;
        let mut remove = false;
        let mut report = None;
        if self.tracks.tab == 0 {
            section(ui, ic::PAINT_BRUSH, "Brush", true, |ui| {
                if self.tool != Tool::Sculpt && primary(ui, "Activate brush", WARM).clicked() {
                    self.tool = Tool::Sculpt;
                }
                combo(ui, "Operation", &mut b.tool, Brush::ALL);
                value(ui, "Radius", &mut b.radius, 0.05..=2000., 0.05);
                slider(
                    ui,
                    "Strength",
                    &mut b.amount,
                    0.01..=if matches!(b.tool, Brush::Raise | Brush::Lower) { 5. } else { 1. },
                );
                slider(ui, "Hardness", &mut b.hardness, 0.0..=1.);
                if b.tool == Brush::Flatten {
                    value(ui, "Height", &mut b.height, -5000.0..=5000., 0.05);
                }
                if matches!(b.tool, Brush::Paint | Brush::Erase) {
                    let mut index = b.layer + 1;
                    combo(ui, "Layer", &mut index, &[1, 2, 3, 4]);
                    b.layer = index - 1;
                }
                quiet(ui, format!("{} brush samples", t.strokes.len()));
                ui.horizontal(|ui| {
                    if ui.button("Remove last").clicked() {
                        t.strokes.pop();
                    }
                    if ui.button("Clear strokes").clicked() {
                        reset = true;
                    }
                });
            });
            section(ui, ic::MOUNTAINS, "Height field", true, |ui| {
                combo(ui, "Generator", &mut t.shape, Landform::ALL);
                uint(ui, "Seed", &mut t.seed, u32::MAX);
                value(ui, "Size (m)", &mut t.size, 8.0..=65536., 0.5);
                combo(ui, "Grid", &mut t.resolution, &[16, 32, 64, 128, 256, 512, 1024, 2048]);
                value(ui, "Base", &mut t.base, -20000.0..=20000., 0.1);
                value(ui, "Amplitude", &mut t.amplitude, 0.0..=25000., 0.05);
                value(ui, "Frequency", &mut t.frequency, 0.001..=25., 0.01);
                file(
                    ui,
                    "Heightmap",
                    &mut t.heightmap,
                    self.assets.iter().filter(|k| project::is_image(k)).map(String::as_str),
                    "Generated",
                );
                if ui.button("Export 16-bit heightmap…").clicked()
                    && let Some(field) = &r.resources.field
                    && let Some(p) = rfd::FileDialog::new().set_file_name("Height.png").save_file()
                {
                    report = Some(match field.export_heightmap(&p.with_extension("png")) {
                        Ok((a, b)) => format!("Heightmap range {a:.2} to {b:.2} m"),
                        Err(e) => format!("{e:#}"),
                    });
                }
            });
        } else {
            section(ui, ic::PAINT_BRUSH, "Paint materials", true, |ui| {
                if self.tool != Tool::Sculpt && primary(ui, "Activate brush", WARM).clicked() {
                    self.tool = Tool::Sculpt;
                }
                row(ui, "Layer", |ui| {
                    let label = |idx: usize| format!("{}   {}", idx + 1, stem(&t.layers[idx]));
                    eg::ComboBox::from_id_salt("paint layer")
                        .selected_text(label(b.layer as usize))
                        .truncate()
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for index in 0..4 {
                                ui.selectable_value(&mut b.layer, index as u32, label(index));
                            }
                        });
                });
                value(ui, "Radius (m)", &mut b.radius, 0.05..=2000., 0.05);
                slider(ui, "Strength", &mut b.amount, 0.01..=1.);
                slider(ui, "Hardness", &mut b.hardness, 0.0..=1.);
                quiet(ui, "Drag to paint, hold Ctrl to erase.");
            });
            section(ui, ic::STACK, "Material layers", true, |ui| {
                rgb(ui, "Tint", &mut t.tint);
                slider(ui, "Relief (m)", &mut t.relief, 0.0..=0.2);
                ui.checkbox(&mut t.detail.geometry, "Adaptive displacement")
                    .on_hover_text("Refine silhouettes and shadows near the camera.");
                if t.detail.geometry {
                    slider(ui, "Mesh density", &mut t.detail.density, 0.2..=2.);
                    slider(ui, "Round slopes", &mut t.detail.rounding, 0.0..=1.);
                    value(ui, "Clod size (m)", &mut t.detail.clod_size, 0.04..=6., 0.001);
                }
                if ui.button("Compare settings…").clicked() {
                    self.study.prepare(true);
                }
                slider(ui, "Height blend", &mut t.detail.transition, 0.0..=1.);
                if flat(ui, "Preview layer mix", self.options.view == ViewMode::TerrainLayers).clicked() {
                    self.options.view = if self.options.view == ViewMode::TerrainLayers {
                        ViewMode::Lit
                    } else {
                        ViewMode::TerrainLayers
                    };
                }
                if self.options.view == ViewMode::TerrainLayers {
                    for (i, color) in LAYER_PALETTE.into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.colored_label(color, format!("{}  {}", i + 1, stem(&t.layers[i])));
                        });
                    }
                    quiet(ui, "Shift-click to read the final mix at a pixel.");
                }
                slider(ui, "Fine grain", &mut t.detail.grain, 0.0..=1.);
                let folders = material_folders(&self.assets);
                ui.collapsing("Grain source", |ui| {
                    let scan = &mut t.detail.micro;
                    file(
                        ui,
                        "Material",
                        &mut scan.material,
                        folders.iter().map(String::as_str),
                        "Reuse top layer",
                    );
                    if !scan.material.is_empty() {
                        value(ui, "Tile size (m)", &mut scan.size, 0.02..=8., 0.002);
                        quiet(ui, "Set how much grain each layer receives.");
                        for (i, amount) in scan.coverage.iter_mut().enumerate() {
                            ui.push_id(i, |ui| {
                                slider(ui, &format!("Layer {}", i + 1), amount, 0.0..=1.);
                            });
                        }
                    }
                });
                slider(ui, "Self-shadow", &mut t.detail.shade, 0.0..=1.);
                ui.collapsing("Exposed banks", |ui| {
                    let bank = &mut t.detail.banks;
                    slider(ui, "Side blend", &mut bank.strength, 0.0..=1.);
                    value(ui, "Slope (°)", &mut bank.slope, 12.0..=80., 0.5);
                    value(ui, "Tile multiplier", &mut bank.scale, 0.1..=8., 0.02);
                    let name = |i: u32| {
                        if i == 0 {
                            "Dominant layer".to_string()
                        } else {
                            format!("{}  {}", i, stem(&t.layers[i as usize - 1]))
                        }
                    };
                    eg::ComboBox::from_id_salt("bank layer")
                        .width(ui.available_width())
                        .selected_text(name(bank.layer))
                        .show_ui(ui, |ui| {
                            for i in 0..=4 {
                                ui.selectable_value(&mut bank.layer, i, name(i));
                            }
                        });
                    if flat(ui, "Preview side blend", self.options.view == ViewMode::Banks).clicked() {
                        self.options.view =
                            if self.options.view == ViewMode::Banks { ViewMode::Lit } else { ViewMode::Banks };
                    }
                });
                if ui
                    .button("Calibrate from scans")
                    .on_hover_text("Fit depth to paired height and OpenGL normal maps.")
                    .clicked()
                {
                    report = Some(match crate::terrain::calibration::calibrate(&r.resources.root, t) {
                        Ok(n) => format!("Calibrated {n} layers at {:.1} mm maximum relief", t.relief * 1000.),
                        Err(e) => format!("{e:#}"),
                    });
                }
                for (i, key) in t.layers.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        file(
                            ui,
                            &format!("Layer {}", i + 1),
                            key,
                            folders
                                .iter()
                                .map(String::as_str)
                                .chain(self.assets.iter().filter(|k| project::is_image(k)).map(String::as_str)),
                            "None",
                        );
                        value(ui, "Tiling (m)", &mut t.tile_size[i], 0.01..=1000., 0.02);
                        ui.collapsing("Scan calibration", |ui| {
                            if t.detail.geometry {
                                value(ui, "Clods (m)", &mut t.detail.clods[i], 0.0..=0.25, 0.001);
                            }
                            slider(ui, "Neutral height", &mut t.detail.neutral[i], 0.0..=1.);
                            slider(ui, "Height scale", &mut t.detail.height[i], 0.0..=4.);
                            slider(ui, "Normals", &mut t.detail.normal[i], 0.0..=4.);
                            slider(ui, "Reflectance", &mut t.detail.exposure[i], 0.0..=4.);
                        });
                    });
                }
            });
        }
        if self.tracks.tab == 0 && ui.button("Remove terrain").clicked() {
            remove = true;
        }
        if reset {
            t.strokes.clear();
        }
        if remove {
            self.scene.terrain = None;
        }
        if let Some(msg) = report {
            self.log(msg);
        }
    }
    fn player_panel(&mut self, ui: &mut Ui) {
        heading(ui, "Player & camera");
        self.menu_inspector(ui);
        section(ui, ic::MAP_PIN, "Spawn", true, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Use view").clicked() {
                    let lens = self.scene.spawn.lens.clone();
                    self.scene.spawn = self.camera.clone();
                    self.scene.spawn.lens = lens;
                }
                if ui.button("Go to spawn").clicked() {
                    self.camera = self.scene.spawn.clone();
                }
            });
            camera(ui, &mut self.scene.spawn);
        });
        let c = &mut self.scene.player;
        section(ui, ic::APERTURE, "Gameplay lens", true, |ui| {
            let value = &mut self.scene.spawn.lens;
            let mut custom = value.is_some();
            if ui.checkbox(&mut custom, "Separate from scene lens").changed() {
                *value = custom.then(|| Lens::from_post(&self.scene.post));
            }
            if let Some(lens) = value {
                slider(ui, "Aperture", &mut lens.aperture, 0.0..=2.);
                super::theme::value(
                    ui,
                    if c.autofocus > 0. { "Far focus (m)" } else { "Focus (m)" },
                    &mut lens.focus,
                    0.05..=5000.,
                    0.05,
                );
            }
            let mut auto = c.autofocus > 0.;
            if ui.checkbox(&mut auto, "Track focus at crosshair").changed() {
                c.autofocus = if auto { 11. } else { 0. };
            }
            if auto {
                slider(ui, "Response", &mut c.autofocus, 0.1..=30.);
                quiet(ui, "Uses the nearest broad collision surface, up to the selected focus distance.");
            }
        });
        section(ui, ic::PERSON_SIMPLE_WALK, "Character controller", true, |ui| {
            value(ui, "Speed", &mut c.speed, 0.1..=500., 0.1);
            value(ui, "Jump speed", &mut c.jump, 0.0..=100., 0.1);
            value(ui, "Gravity", &mut c.gravity, 0.0..=200., 0.1);
            value(ui, "Eye height", &mut c.eye_height, 0.2..=10., 0.01);
            value(ui, "Radius", &mut c.radius, 0.08..=4., 0.005);
            value(ui, "Reach", &mut c.reach, 0.1..=300., 0.05);
            value(ui, "Hit damage", &mut c.damage, 0.0..=100000., 1.);
            ui.checkbox(&mut c.fly, "Start in flight");
            ui.checkbox(&mut c.allow_flight, "Allow flight toggle");
        });
        section(ui, ic::MAP_PIN, "Play area", false, |ui| {
            let spawn = self.scene.spawn.position.xz();
            let mut enabled = c.area.is_some();
            if ui.checkbox(&mut enabled, "Keep players on a path").changed() {
                c.area = enabled.then(|| PlayArea { path: vec![spawn], radius: 3_f32.max(c.radius + 1.) });
            }
            let Some(area) = &mut c.area else { return };
            value(ui, "Radius (m)", &mut area.radius, (c.radius + 0.01)..=10000., 0.05);
            quiet(ui, "Each pair is a world X, Z position. The radius extends to both sides of the path.");
            for (i, p) in area.path.iter_mut().enumerate() {
                pair(ui, &format!("Point {}", i + 1), p, -1e5, 1e5);
            }
            ui.horizontal(|ui| {
                if ui.button("Add at view").clicked() {
                    area.path.push(self.camera.position.xz());
                }
                if area.path.len() > 1 && ui.button("Remove last").clicked() {
                    area.path.pop();
                }
            });
            if area.constrain(spawn, c.radius).distance(spawn) >= 0.001 {
                ui.colored_label(WARM, "The spawn is outside the play area.");
            }
        });
        section(ui, ic::TARGET, "Objective", true, |ui| {
            text(ui, "Prompt", &mut c.objective);
            uint(ui, "Goal", &mut c.goal, 100000);
            ui.checkbox(&mut c.guide_goals, "Point to off-screen objectives");
            text(ui, "Finish screen", &mut c.completion);
            quiet(ui, "Leave the title empty to keep playing after the goal.");
        });
    }
    fn object_panel(&mut self, ui: &mut Ui, id: Id, r: &mut Renderer) {
        self.prefab_panel(ui, id);
        let pose = self.scene.poses().get(&id).copied().unwrap_or_default();
        let position = pose.position();
        let lengths = Vec3::from([Vec3::X, Vec3::Y, Vec3::Z].map(|a| pose.model.transform_vector3(a).length()));
        let mut grow = None;
        let mut cover = None;
        let masks: Vec<_> =
            self.scene.terrain.iter().flat_map(|t| &t.biomes).map(|b| (b.id, b.name.clone())).collect();
        let support = self
            .scene
            .get(id)
            .and_then(|e| self.scene.get(e.parent))
            .filter(|e| e.can_host_scatter())
            .map(|e| (e.name.clone(), e.mesh.as_ref().unwrap().source.clone()));
        let Some(e) = self.scene.get_mut(id) else { return };
        let mut cmd = None;
        let mut drawer = None;
        let mut error = None;
        let assets = &self.assets;
        let root = root_of(&self.path);
        ui.add_enabled_ui(!e.locked, |ui| {
            ui.add_sized(
                [ui.available_width(), 27.],
                eg::TextEdit::singleline(&mut e.name).font(eg::FontId::proportional(15.)),
            );
            ui.horizontal(|ui| {
                ui.checkbox(&mut e.active, "Active");
                ui.checkbox(&mut e.visible, "Visible");
                right(ui, |ui| {
                    if icon(ui, ic::COPY, "Duplicate", false).clicked() {
                        cmd = Some(Command::Duplicate);
                    }
                });
            });
            text(ui, "Tag", &mut e.tag);
            if e.can_host_scatter() {
                ui.menu_button(format!("{}   Add surface layer",ic::LEAF),|ui| {
                    for (kind,name) in [(Debris::Moss,"Moss cushions"),(Debris::Brackets,"Shelf fungus"),(Debris::Leaves,"Leaf drift")] {
                        if ui.button(name).clicked() {
                            cmd=Some(Command::AddSurface(kind));
                            ui.close();
                        }
                    }
                });
            }
            section(ui, ic::ARROWS_OUT_CARDINAL, "Transform", e.scatter.as_ref().is_none_or(|s|s.on_mesh.is_none()), |ui| {
                transform(ui, &mut e.transform);
                if let Some(f) = &r.resources.field
                    && e.parent == 0
                    && flat(ui, "Place on ground", false).clicked()
                {
                    let bottom = e
                        .mesh
                        .as_ref()
                        .and_then(|m| r.resources.bounds(m))
                        .map_or(0., |b| b.transform(e.transform.matrix()).min.y - position.y);
                    e.transform.position.y = f.height(position.xz()) - bottom;
                }
            });
            let mesh_layer=e.scatter.as_ref().is_some_and(|s|s.on_mesh.is_some());
            if mesh_layer {
                component(ui, ic::TREE_EVERGREEN, "Surface scatter", true, &mut e.scatter, |ui,s| {
                    placement(ui,id,r,s,e.mesh.is_some(),&support,&masks);
                });
            }
            if let Some(mesh) = &e.mesh
                && (Litter::from_key(&mesh.source).is_some() || project::ext(&mesh.source) == "litter")
            {
                let slot = ui.scope_id().with((root.to_owned(), id, mesh.source.clone(), "cover"));
                match self.gallery.draft(id,&mesh.source,root) {
                    Ok(swatch) => {
                        let mut recipe=ui.data(|mem| mem.get_temp::<Litter>(slot)).unwrap_or_else(||swatch.initial().clone());
                        let live=self.drawer_open&&self.drawer==Drawer::Model;
                        let (apply, all, preview) = ground_cover(ui, &mut recipe,swatch.initial(),live);
                        if preview {
                            if live {self.drawer_open=false;}else{ drawer=Some(Drawer::Model); }
                        }
                        swatch.edit(&recipe);
                        ui.data_mut(|mem| mem.insert_temp(slot, recipe.clone()));
                        if apply {
                            cover = Some((mesh.source.clone(), recipe, all));
                        }
                    }
                    Err(err) => {
                        ui.colored_label(ALERT, err.to_string());
                    }
                }
            }
            if let Some(mesh) = &e.mesh
                && (matches!(mesh.source.as_str(), "snag" | "redwood")
                    || project::ext(&mesh.source) == "tree")
            {
                let slot = ui.scope_id().with((root.to_owned(), id, mesh.source.clone(), "species"));
                let tree = ui
                    .data(|mem| mem.get_temp::<Species>(slot))
                    .map(Ok)
                    .unwrap_or_else(|| Species::load(root, &mesh.source));
                match tree {
                    Ok(mut tree) => {
                        let (apply, all) = species(ui, &mut tree, assets);
                        ui.data_mut(|mem| mem.insert_temp(slot, tree.clone()));
                        if apply {
                            grow = Some((mesh.source.clone(), tree, all));
                        }
                    }
                    Err(err) => {
                        ui.colored_label(ALERT, err.to_string());
                    }
                }
            }
            component(ui, ic::CUBE, "Mesh", true, &mut e.mesh, |ui, m| {
                let original=m.source.clone();
                file(
                    ui,
                    "Source",
                    &mut m.source,
                    BUILTINS
                        .iter()
                        .copied()
                        .chain(assets.iter().filter(|k| project::is_model(k)).map(String::as_str)),
                    "",
                );
                if original != m.source {
                    m.part = -1;
                    m.slots.clear();
                    self.material_slot.clear();
                    if let Some(rule)=&mut e.scatter && rule.on_mesh.is_some() {
                        rule.variants=Litter::from_key(&m.source).map_or(1,|l|l.variants);
                    }
                }
                if let Some(model) = r.resources.model(&m.source) {
                    let max = model.parts.iter().map(|p| p.mesh as i32).max().unwrap_or(0);
                    if max > 0 {
                        row(ui, "Mesh index", |ui| {
                            ui.add(DragValue::new(&mut m.part).range(-1..=max))
                                .on_hover_text("Use −1 for the entire model");
                        });
                    } else if m.part > 0 {
                        m.part = -1;
                    }
                    let n = model.parts_for(m.part).map(|p| p.geometry.indices.len() / 3).sum::<usize>();
                    ui.horizontal(|ui|{
                        quiet(ui, format!("{n} triangles   ·   {} clips", model.rig.clips.len()));
                        if flat(ui,"Inspect",self.drawer==Drawer::Model).on_hover_text("Compare mesh detail levels and materials in isolation").clicked(){
                            drawer=Some(Drawer::Model);
                        }
                    });
                }
                slider(ui, "Detail bias", &mut m.lod_bias, 0.2..=4.);
                let mut limit = m.full_detail > 0.;
                if ui
                    .checkbox(&mut limit, "Limit full detail")
                    .on_hover_text(
                        "Limit detail by distance to the trunk. Zoom and quality adjust the range.",
                    )
                    .changed()
                {
                    m.full_detail = if limit { 30. } else { 0. };
                }
                if limit {
                    value(ui, "Range (m)", &mut m.full_detail, 0.1..=10000., 0.25);
                }
                if e.scatter.is_none() {
                    combo(ui, "Ground contact", &mut m.contact, Contact::ALL);
                }
                ui.checkbox(&mut m.cast_shadows, "Cast shadows");
            });
            if let Some(m) = e.mesh.as_mut() {
                section(ui, ic::SPHERE, "Material", true, |ui| {
                    let selected = &mut self.material_slot;
                    if !choose_material_slot(ui, m, selected, r) {
                        return;
                    }
                    let source_filter = r.resources.model(&m.source).and_then(|model| {
                        let mut materials = model.parts.iter()
                            .filter(|p| selected.is_empty() || p.material.slot.as_ref() == selected.as_str())
                            .map(|p| p.material.thin.as_ref());
                        let first = materials.next()??;
                        materials.all(|k| k == Some(first)).then_some(first)
                    });
                    let (link, s) = m.edit_binding(selected);
                    file(
                        ui,
                        "Linked file",
                        link,
                        assets.iter().filter(|k| project::ext(k) == "material").map(String::as_str),
                        "Local",
                    );
                    if !link.is_empty() {
                        if ui.button("Make local copy").clicked() {
                            match crate::assets::read_binding(root, link, s) {
                                Ok(loaded) => {
                                    link.clear();
                                    *s = loaded;
                                }
                                Err(e) => error = Some(e),
                            }
                        }
                    } else {
                        let folders = material_folders(assets);
                        file(
                            ui,
                            "Maps",
                            &mut s.maps,
                            folders
                                .iter()
                                .map(String::as_str)
                                .chain(assets.iter().filter(|k| project::is_image(k)).map(String::as_str)),
                            "From source",
                        );
                        rgb(ui, "Tint", &mut s.tint);
                        present(ui, "Roughness", &mut s.roughness);
                        present(ui, "Metallic", &mut s.metallic);
                        combo(ui, "Coverage", &mut s.coverage, Coverage::ALL);
                        if matches!(s.coverage, Coverage::Blend | Coverage::Glass | Coverage::Auto) {
                            present(ui, "Opacity", &mut s.opacity);
                        }
                        if matches!(s.coverage, Coverage::Cutout | Coverage::Auto) {
                            present(ui, "Alpha cut", &mut s.cutoff);
                        }
                        vector(ui, "Emission", &mut s.emission, 0.05);
                        pair(ui, "UV scale", &mut s.uv_scale, 0.001, 1000.);
                        slider(ui, "Normals", &mut s.normal, 0.0..=3.);
                        transmission_control(ui, s, source_filter, &mut self.options.view);
                        slider(ui, "Weathering", &mut s.weathering, 0.0..=1.);
                        coating_control(ui,s,&mut self.options.view);
                        value(ui, "Soil blend (m)", &mut s.ground_blend, 0.0..=1.5, 0.0005);
                        if s.ground_blend > 0. {
                            if flat(ui, "Preview soil blend", self.options.view == ViewMode::GroundBlend)
                                .clicked()
                            {
                                self.options.view = if self.options.view == ViewMode::GroundBlend {
                                    ViewMode::Lit
                                } else {
                                    ViewMode::GroundBlend
                                };
                            }
                            quiet(
                                ui,
                                "Mix the displaced ground into this material near contact. Requires adaptive terrain.",
                            );
                        }
                        slider(ui, "Wind", &mut s.wind, 0.0..=3.);
                        slider(ui, "Flexibility", &mut s.flexibility, 0.0..=1.);
                        if s.flexibility > 0. {
                            let active = self.options.view == ViewMode::PlantMotion;
                            if flat(ui, "Test plant motion", active).clicked() {
                                self.options.view = if active { ViewMode::Lit } else { ViewMode::PlantMotion };
                            }
                            quiet(ui, "Keep the pivot at the roots. Hover over terrain in Plant Motion to test pressure.");
                        }
                        ui.checkbox(&mut s.unlit, "Unlit");
                        if ui.button("Save as material…").clicked() {
                            cmd = Some(Command::SaveMaterial);
                        }
                    }
                });
            }
            if !mesh_layer {
                component(ui, ic::TREE_EVERGREEN, "Scatter", true, &mut e.scatter, |ui, s| {
                    placement(ui,id,r,s,e.mesh.is_some(),&support,&masks);
                });
            }
            component(ui, ic::LIGHTBULB, "Light", true, &mut e.light, |ui, l| {
                if lamps::inspector(ui,l,assets,r){ drawer=Some(Drawer::Lamps); }
            });
            component(ui, ic::BOUNDING_BOX, "Rigid body", true, &mut e.body, |ui, b| {
                body(ui, b, e.parent,e.scatter.is_some());
                if !matches!(b.shape,Collider::Triangles|Collider::Hull) && let Some(bounds) = e.mesh.as_ref().and_then(|m| r.resources.bounds(m))
                    && flat(ui, "Fit collider to mesh", false).clicked()
                {
                    b.extents = bounds.half().max(Vec3::splat(0.005));
                    b.offset = bounds.center();
                }
                ui.checkbox(&mut self.show_bounds, "Display collider bounds");
            });
            component(ui, ic::LIGHTNING, "Breakable", true, &mut e.breakable, |ui, b| {
                value(ui, "Health", &mut b.health, 0.1..=100000., 1.);
                uint(ui, "Fragments", &mut b.fragments, 96);
                if primary(ui,"Preview fracture",MINT).clicked(){drawer=Some(Drawer::Fracture);}
                value(ui, "Impulse", &mut b.impulse, 0.0..=500., 0.05);
                value(ui, "Lifetime", &mut b.lifetime, 0.05..=600., 0.05);
                value(ui, "Blast radius", &mut b.blast_radius, 0.0..=300., 0.05);
                value(ui, "Crater", &mut b.crater, 0.0..=50., 0.05);
                if e.body.is_none() {
                    ui.colored_label(WARM, "Add a rigid body for impact detection.");
                }
            });
            component(ui,ic::STAMP,"Decal",true,&mut e.decal,|ui,d|decal(ui,d,assets,e.parent,&mut self.options.view));
            component(ui,ic::CLOUD,"Mist volume",true,&mut e.mist,mist);
            component(ui, ic::SPARKLE, "Emitter", true, &mut e.emitter, |ui, b| {
                emitter(ui, b,&self.assets);
                if ui.button("Preview burst").clicked() {
                    r.effects.burst(b, position, 80);
                }
            });
            component(ui, ic::WAVEFORM, "Audio", true, &mut e.sound, |ui, b| {
                emitter_sound(ui, b, assets);
                if flat(ui, "Open mixer", false).clicked() {
                    drawer = Some(Drawer::Mixer);
                }
            });
            component(ui, ic::FILM_STRIP, "Animation", true, &mut e.animation, |ui, a| {
                if let Some(model) = e.mesh.as_ref().and_then(|m| r.resources.model(&m.source))
                    && !model.rig.clips.is_empty()
                {
                    let clips = &model.rig.clips;
                    for (label, x) in [("Clip", &mut a.clip), ("Blend clip", &mut a.blend_clip)] {
                        row(ui, label, |ui| {
                            eg::ComboBox::from_id_salt(label)
                                .selected_text(clips.get(*x).map_or("Choose clip", |c| c.name.as_str()))
                                .truncate()
                                .width(ui.available_width())
                                .show_ui(ui, |ui| {
                                    for (i, c) in clips.iter().enumerate() {
                                        ui.selectable_value(
                                            x,
                                            i,
                                            format!("{} · {:.2}s", c.name, c.duration),
                                        );
                                    }
                                });
                        });
                    }
                    slider(ui, "Blend", &mut a.blend, 0.0..=1.);
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut a.playing, "Play");
                    ui.checkbox(&mut a.looping, "Loop");
                });
                value(ui, "Rate", &mut a.speed, -100.0..=100., 0.01);
                value(ui, "Time offset", &mut a.offset, 0.0..=3600., 0.01);
                vector(ui, "Spin", &mut a.spin, 0.25);
                value(ui, "Bob", &mut a.bob, 0.0..=120., 0.01);
            });
            component(ui,ic::FOOTPRINTS,"Walking rig",true,&mut e.walker,|ui,w|{
                quiet(ui,format!("{} legs   ·   {} waypoints",w.legs.len(),w.route.len()));
                ui.checkbox(&mut w.playing,"Walk on start");
                if flat(ui,"Edit motion",false).clicked(){drawer=Some(Drawer::Motion);}
            });
            component(ui,ic::LEAF,"Plant volume",true,&mut e.plant_volume,|ui,v|{
                vector(ui,"Base offset",&mut v.offset,0.01);
                value(ui,"Radius (m)",&mut v.radius,0.02..=12.,0.01);
                value(ui,"Height (m)",&mut v.height,0.02..=32.,0.01);
                slider(ui,"Pressure",&mut v.strength,0.0..=2.);
                quiet(ui,"Bends flexible plants inside this upright cylinder. Attach to a moving character or vehicle.");
            });
            component(ui, ic::PATH, "Agent", true, &mut e.agent, |ui, a| {
                combo(ui, "Behavior", &mut a.behavior, Behavior::ALL);
                value(ui, "Speed", &mut a.speed, 0.0..=150., 0.025);
                value(ui, "Radius", &mut a.radius, 0.01..=20., 0.01);
                value(ui, "Height", &mut a.height, 0.0..=20., 0.01);
                value(ui, "Range", &mut a.range, 0.1..=10000., 0.1);
                uint(ui, "Target ID", &mut a.target, 16000000);
                ui.checkbox(&mut self.show_nav, "Display walkable surface");
                for (i, p) in a.path.iter_mut().enumerate() {
                    vector(ui, &format!("Point {}", i + 1), p, 0.025);
                }
                ui.horizontal(|ui| {
                    if ui.button("Add point").clicked() {
                        a.path.push(self.camera.position + self.camera.forward() * 6.);
                    }
                    if ui.button("Remove last").clicked() {
                        a.path.pop();
                    }
                });
            });
            section(ui, ic::FLOW_ARROW, "Behavior", true, |ui| {
                file(
                    ui,
                    "Script",
                    &mut e.script,
                    assets.iter().filter(|k| project::ext(k) == "rhai").map(String::as_str),
                    "None",
                );
                ui.horizontal(|ui| {
                    if ui.button(format!("{}  Rules ({})", ic::FLOW_ARROW, e.rules.len())).clicked() {
                        drawer = Some(Drawer::Logic);
                    }
                    if ui.button(format!("{}  Script", ic::CODE)).clicked() {
                        cmd = Some(Command::OpenScript);
                    }
                });
            });
            ui.add_space(7.);
            ui.menu_button(format!("{}  Add component", ic::PLUS), |ui| {
                macro_rules! add {
                    ($field:ident,$name:literal) => {
                        if e.$field.is_none() && ui.button($name).clicked() {
                            e.$field = Some(Default::default());
                            ui.close();
                        }
                    };
                }
                add!(mesh, "Mesh");
                add!(light, "Light");
                add!(body, "Rigid body");
                add!(breakable, "Breakable");
                if e.scatter.is_none() && e.mesh.is_none() && let Some(d)=&mut e.decal {
                    if e.parent==0 && ui.button("Scatter on terrain").clicked() {
                        d.receiver=Receiver::Terrain;
                        d.size=(d.size * e.transform.scale.abs()).clamp(Vec3::splat(0.0001),Vec3::splat(65536.));
                        e.transform.position.y=0.;
                        e.transform.scale=Vec3::ONE;
                        e.transform.rotation=Vec3::ZERO;
                        e.scatter=Some(Scatter{density:0.3,radius:6.,spacing:0.45,distance:28.,align:1.,seed:crate::terrain::hash(id),..Default::default()});
                        ui.close();
                    }
                    if support.is_some() && ui.button("Scatter on parent mesh").clicked() {
                        d.receiver=Receiver::Parent;
                        d.size=(d.size * lengths).clamp(Vec3::splat(0.0001),Vec3::splat(65536.));
                        e.transform.scale=Vec3::ONE;
                        e.scatter=Some(Scatter{density:0.5,slope:180.,spacing:0.45,distance:28.,align:1.,
                            on_mesh:Some(SurfaceScatter::default()),seed:crate::terrain::hash(id),..Default::default()});
                        ui.close();
                    }
                } else {add!(scatter, "Scatter");}
                add!(animation, "Animation");
                if e.walker.is_none()&&e.mesh.is_some()&&e.scatter.is_none()&&e.agent.is_none()&&ui.button("Walking rig").clicked(){
                    e.walker=Some(Default::default());
                    drawer=Some(Drawer::Motion);
                    ui.close();
                }
                add!(agent, "Agent");
                add!(plant_volume, "Plant volume");
                add!(decal,"Decal");
                add!(mist,"Mist volume");
                add!(emitter, "Emitter");
                add!(sound, "Audio");
                if ui.button("Event rule").clicked() {
                    e.rules.push(Rule::default());
                    self.logic_index = e.rules.len() - 1;
                    drawer = Some(Drawer::Logic);
                    ui.close();
                }
                if ui.button("Script").clicked() {
                    cmd = Some(Command::OpenScript);
                    ui.close();
                }
            });
            if flat(ui, "Save prefab…", false).clicked() {
                cmd = Some(Command::SavePrefab);
            }
        });
        if let Some((key, recipe, all)) = cover
            && let Err(e) = self.grow_litter(id, &key, recipe, all)
        {
            self.error(e);
        }
        if let Some((key, tree, all)) = grow
            && let Err(e) = self.grow_species(id, &key, tree, all)
        {
            self.error(e);
        }
        if let Some(d) = drawer {
            self.open_drawer(d);
        }
        if let Some(c) = cmd {
            self.request(c);
        }
        if let Some(e) = error {
            self.error(e);
        }
    }
}
