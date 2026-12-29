use super::super::inspector::file;
use super::*;
use crate::walker::Chain;

impl Editor {
    pub(in crate::editor) fn motion_inspector(&mut self, ui: &mut Ui, r: &Renderer, id: Id) {
        let home = self.scene.poses()[&id].model;
        let Some(e) = self.scene.get_mut(id) else { return };
        let Some(w) = &mut e.walker else {
            return;
        };
        let Some(model) = e.mesh.as_ref().and_then(|a| r.resources.model(&a.source)) else { return };
        let m = &mut self.motion;
        ui.horizontal(|ui| {
            ui.label(Rich::new(format!("{}  Walking rig", ic::FOOTPRINTS)).strong().color(WARM));
            right(ui, |ui| {
                if icon(ui, ic::X, "Return to object inspector", false).clicked() {
                    self.drawer = Drawer::Assets;
                }
            });
        });
        ui.label(Rich::new(&e.name).size(15.).strong());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for (page, label) in [
                (Page::Gait, "Gait"),
                (Page::Rig, "Feet"),
                (Page::Route, "Route"),
                (Page::Surface, "Contact"),
                (Page::Drive, "Drive"),
            ] {
                if flat(ui, label, m.page == page).clicked() {
                    m.page = page;
                    m.insert = false;
                    m.path = page == Page::Route;
                }
            }
        });
        line(ui);
        let path = Course::build(home, w);
        let pose = w.sample(&path, r.resources.field.as_deref(), m.time);
        if m.page == Page::Surface {
            m.sole(ui, w);
            line(ui);
        }
        if e.locked {
            quiet(ui, "Unlock this object to edit its rig.");
        }
        ui.add_enabled_ui(!e.locked, |ui| match m.page {
            Page::Gait => {
                ui.checkbox(&mut w.playing, "Walk on start");
                value(ui, "Start time", &mut w.offset, -3600.0..=3600., 0.025);
                section(ui, ic::SNEAKER_MOVE, "Stride", true, |ui| {
                    value(ui, "Speed (m/s)", &mut w.speed, 0.01..=100., 0.02);
                    value(ui, "Length (m)", &mut w.stride, 0.02..=100., 0.012);
                    value(ui, "Lift (m)", &mut w.lift, 0.0..=20., 0.003);
                    slider(ui, "Stance", &mut w.stance, 0.05..=0.95);
                    if !path.closed {
                        value(ui, "Ease (s)", &mut w.ramp, 0.0..=20., 0.01);
                    }
                });
                section(ui, ic::SCALES, "Balance", true, |ui| {
                    slider(ui, "Slope tilt", &mut w.pitch, 0.0..=1.);
                    value(ui, "Radius (m)", &mut w.balance, 0.01..=100., 0.01);
                    value(ui, "Height (m)", &mut w.height, -100.0..=100., 0.002);
                    value(ui, "Bounce (m)", &mut w.bounce, 0.0..=10., 0.001);
                    value(ui, "Sway (m)", &mut w.sway, -10.0..=10., 0.001);
                });
                if let Ok(s) = w.solve(model, e.animation.as_ref(), m.time, &pose) {
                    section(ui, ic::BONE, "Joint reach", true, |ui| {
                        for (idx, (leg, foot)) in s.legs.iter().zip(&pose.feet).enumerate() {
                            ui.push_id(idx, |ui| {
                                ui.horizontal(|ui| {
                                    let color = if leg.error > 0.001 {
                                        ALERT
                                    } else if foot.planted {
                                        MINT
                                    } else {
                                        WARM
                                    };
                                    ui.colored_label(color, ic::CIRCLE);
                                    if flat(ui, &w.legs[idx].tip, false).clicked() {
                                        m.leg = idx;
                                        m.page = Page::Rig;
                                    }
                                    right(ui, |ui| {
                                        quiet(ui, format!("{:.2} mm", leg.error * 1000.));
                                    });
                                });
                            });
                        }
                    });
                }
            }
            Page::Rig => m.binding(ui, model, w),
            Page::Route => m.route(ui, &path, w),
            Page::Drive=>{
                let d=&mut w.drive;
                quiet(ui,"The Pilot action gives the player control of this rig. Disconnect returns to the operator.");
                section(ui,ic::SNEAKER_MOVE,"Steering",true,|ui|{
                    value(ui,"Cruise (m/s)",&mut w.speed,0.01..=100.,0.02);
                    slider(ui,"Sprint ×",&mut d.fast,1.0..=5.);
                    value(ui,"Accel. (m/s²)",&mut d.acceleration,0.05..=100.,0.05);
                    value(ui,"Turn (°/s)",&mut d.turn,1.0..=540.,1.);
                    value(ui,"Max slope (°)",&mut d.slope,0.0..=85.,0.25);
                    value(ui,"Body radius",&mut d.radius,0.01..=20.,0.01);
                    value(ui,"Center height",&mut d.center,0.0..=50.,0.01);
                });
                section(ui,ic::CAMERA,"Chase camera",true,|ui|{
                    value(ui,"Arm length",&mut d.boom,0.2..=100.,0.025);
                    value(ui,"Aim height",&mut d.aim,0.0..=50.,0.01);
                    value(ui,"Pitch (°)",&mut d.pitch,-85.0..=45.,0.25);
                    value(ui,"Field of view",&mut d.fov,20.0..=129.,0.5);
                    value(ui,"Wall clearance",&mut d.probe,0.01..=3.,0.005);
                    value(ui,"Ground clearance",&mut d.clearance,0.0..=30.,0.02);
                });
                quiet(ui,"WASD to steer, mouse to orbit, Shift to accelerate and R to return to the link point.");
                if flat(ui, format!("{}  Edit events",ic::FLOW_ARROW),false).clicked(){self.drawer=Drawer::Logic;}
            }
            Page::Surface => {
                combo(ui, "Tread", &mut w.print, Print::ALL);
                slider(ui, "Pressure", &mut w.pressure, 0.0..=4.);
                if w.print==Print::Pad {
                    let mut millimetres=w.settlement*1000.;
                    value(ui,"Settlement (mm)",&mut millimetres,0.0..=40.,0.1);
                    if millimetres!=w.settlement*1000. { w.settlement=millimetres*0.001; }
                }
                slider(ui, "Volume", &mut w.volume, 0.0..=2.);
                quiet(ui, "The ground material supplies the step. Add another sound for the moving joint.");
                let mut remove = None;
                for (i, clip) in w.clips.iter_mut().enumerate() {
                    file(
                        ui,
                        &format!("Layer {}", i + 1),
                        clip,
                        self.assets
                            .iter()
                            .filter(|f| project::is_audio(f))
                            .map(String::as_str)
                            .chain(crate::audio::SYNTH.iter().copied()),
                        "Remove",
                    );
                    if clip.is_empty() {
                        remove = Some(i);
                    }
                }
                if let Some(i) = remove {
                    w.clips.remove(i);
                }
                if w.clips.len() < 64 && flat(ui, format!("{}  Add sound", ic::PLUS), false).clicked() {
                    w.clips.push("switch".into());
                }
                line(ui);
                quiet(
                    ui,
                    "Footfall events use the tip joint name. Arrive fires once at the end of an open route.",
                );
                if flat(ui, format!("{}  Edit events", ic::FLOW_ARROW), false).clicked() {
                    self.drawer = Drawer::Logic;
                }
            }
        });
    }
}
impl Desk {
    fn binding(&mut self, ui: &mut Ui, model: &Model, w: &mut Walker) {
        let candidates = Walker::candidates(model);
        ui.horizontal_wrapped(|ui| {
            if w.legs.len() < 64 {
                ui.menu_button(format!("{}  Bind foot", ic::PLUS), |ui| {
                    if candidates.is_empty() {
                        quiet(ui, "This model has no pair of linked bones.");
                    }
                    for chain in &candidates {
                        let tip = &model.rig.names[chain.tip];
                        let available = w.legs.iter().all(|l| l.tip != *tip);
                        if ui
                            .add_enabled(available, eg::Button::new(tip))
                            .on_hover_text(format!(
                                "{}  →  {}  →  {}",
                                model.rig.names[chain.root], model.rig.names[chain.middle], tip
                            ))
                            .clicked()
                        {
                            self.leg = w.legs.len();
                            w.legs.push(chain.fit(model, (self.leg % 2) as f32 * 0.5));
                            ui.close();
                        }
                    }
                });
            }
            if w.legs.is_empty() && !candidates.is_empty() && flat(ui, "Find feet", false).clicked() {
                for chain in candidates {
                    let name = model.rig.names[chain.tip].to_lowercase();
                    if ["pad", "foot", "hoof", "paw", "ankle"].iter().any(|key| name.contains(key)) {
                        w.legs.push(chain.fit(model, (w.legs.len() % 2) as f32 * 0.5));
                        if w.legs.len() > 64 || w.bind(model).is_err() {
                            w.legs.pop();
                        }
                    }
                }
            }
        });
        if w.legs.is_empty() {
            quiet(
                ui,
                "Choose the end joint of a three-joint chain. The joint's two parents provide the upper and lower links.",
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, l) in w.legs.iter().enumerate() {
                if flat(ui, &l.tip, i == self.leg).clicked() {
                    self.leg = i;
                }
            }
        });
        line(ui);
        self.leg = self.leg.min(w.legs.len() - 1);
        let leg = &mut w.legs[self.leg];
        if let Ok(c) = Chain::bind(model, &leg.tip) {
            let [a, b, d] = c.points(&model.rest);
            quiet(ui, format!("{}  →  {}  →  {}", model.rig.names[c.root], model.rig.names[c.middle], leg.tip));
            quiet(ui, format!("{:.3} m  +  {:.3} m", a.distance(b), b.distance(d)));
            if flat(ui, "Fit to rest pose", false).clicked() {
                *leg = c.fit(model, leg.phase);
            }
        }
        slider(ui, "Phase", &mut leg.phase, 0.0..=1.);
        value(ui, "Pad radius", &mut leg.radius, 0.001..=20., 0.002);
        vector(ui, "Stance", &mut leg.plant, 0.004);
        quiet(ui, "X and Z place the foot. Y sets the height of the pivot above the sole.");
        vector(ui, "Bend pole", &mut leg.pole, 0.01);
        quiet(ui, "Point the pole towards the outside of the bend.");
        if flat(ui, format!("{}  Unbind foot", ic::MINUS), false).clicked() {
            w.legs.remove(self.leg);
            self.leg = 0;
        }
    }
    fn route(&mut self, ui: &mut Ui, course: &Course, w: &mut Walker) {
        quiet(
            ui,
            format!(
                "{:.2} m   ·   {:.2} s   ·   {} knots",
                course.length,
                course.duration(w),
                w.route.len() + 1
            ),
        );
        ui.checkbox(&mut w.closed, "Close path");
        if w.closed && !course.closed {
            quiet(ui, "Place at least two distinct points to close the loop.");
        }
        ui.checkbox(&mut self.path, "Draw path");
        if flat(ui, format!("{}  Place on terrain", ic::PLUS), self.insert).clicked() {
            self.insert = !self.insert;
            self.path = true;
        }
        quiet(ui, "Drag a point in the viewport. The object sets the start and orientation.");
        if w.route.len() < 256 && flat(ui, "Extend by 2 m", false).clicked() {
            let last = w.route.last().copied().unwrap_or_default();
            let before = w.route.iter().rev().nth(1).copied().unwrap_or_default();
            w.route.push(last + (last - before).try_normalize().unwrap_or(Vec2::NEG_Y) * 2.);
            self.point = Some(w.route.len() - 1);
            self.path = true;
        }
        let mut remove = None;
        for (i, k) in w.route.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    if flat(ui, format!("{:02}", i + 1), self.point == Some(i)).clicked() {
                        self.point = Some(i);
                    }
                    let width = ((ui.available_width() - 48.) * 0.5).max(53.);
                    for (name, n) in [("X ", &mut k.x), ("Z ", &mut k.y)] {
                        ui.add_sized(
                            [width, 23.],
                            eg::DragValue::new(n).speed(0.025).range(-1e5..=1e5).prefix(name).max_decimals(2),
                        );
                    }
                    if icon(ui, ic::X, "Delete waypoint", false).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            w.route.remove(i);
            self.point = None;
        }
    }
}
