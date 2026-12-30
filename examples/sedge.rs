//! Author a second playable scene using the Canopy landscape.
use anyhow::{Result, ensure};
use dreamlight::{
    assets, ecology,
    scene::*,
    terrain::Field,
    walker::{Chain, Walker},
};
use glam::{Vec2, Vec3};
use std::path::Path;

const MACHINE: Id = 900;
const MODEL: &str = "assets/instruments/sedge.glb";
fn pickup(scene: &mut Scene, field: &Field, id: Id, point: Vec2, number: u32) {
    let mut e = Entity::new(
        id,
        format!("Ground loop {number:02}"),
        Vec3::new(point.x, field.height(point) + 0.018, point.y),
    )
    .with_mesh("assets/instruments/induction.glb");
    e.parent = 5;
    e.transform.set_quat(glam::Quat::from_rotation_arc(Vec3::Y, field.normal(point)));
    let surface = &mut e.mesh.as_mut().unwrap().surface;
    surface.ground_blend = 0.075;
    surface.weathering = 0.54;
    e.emitter = Some(Emitter {
        enabled: false,
        radius: 0.35,
        speed: 0.76,
        spread: 0.56,
        size: 0.016,
        life: 0.75,
        gravity: -0.53,
        color: Vec3::new(0.13, 0.95, 0.663),
        ..Default::default()
    });
    let touch = Rule {
        when: Trigger::Enter,
        radius: 1.327,
        variable: "loops".into(),
        minimum: number as f32,
        once: true,
        ..Default::default()
    };
    e.rules = vec![
        Rule {
            action: Action::Score,
            text: if number == 3 { "Transect complete".into() } else { format!("Sample {number:02} logged") },
            ..touch.clone()
        },
        Rule { action: Action::AddVariable, text: "loops".into(), ..touch.clone() },
        Rule { action: Action::Emit, value: 36., ..touch.clone() },
        Rule { action: Action::Disable, target: id + 1, ..touch.clone() },
        Rule { action: Action::Enable, target: id + 2, ..touch.clone() },
    ];
    if number < 3 {
        e.rules.push(Rule { action: Action::Enable, target: id + 11, ..touch.clone() });
        e.rules.push(Rule { action: Action::Guide, target: id + 10, value: 1.12, ..touch });
    } else {
        e.rules.push(Rule { action: Action::ClearGuide, ..touch });
    }
    scene.entities.push(e);
    for i in 1..=2 {
        let mut rail = Entity::new(id + i, if i == 1 { "Scanning" } else { "Logged" }, Vec3::ZERO)
            .with_mesh("assets/instruments/induction_lights.glb");
        rail.parent = id;
        rail.active = false;
        let hue = if i == 1 { Vec3::new(1., 0.436, 0.052) } else { Vec3::new(0.045, 1., 0.612) };
        let mesh = rail.mesh.as_mut().unwrap();
        mesh.cast_shadows = false;
        mesh.surface.tint = hue;
        mesh.surface.emission = hue * 5.;
        rail.light = Some(Light { color: hue, intensity: 0.69, range: 1.85, ..Default::default() });
        scene.entities.push(rail);
    }
}
fn stand(scene: &mut Scene, field: &Field, number: usize, x: f32, z: f32, yaw: f32) {
    let id = 960 + number as Id * 2;
    let pos = Vec3::new(x, field.height(Vec2::new(x, z)) - 0.016, z);
    let mut post = Entity::new(id, format!("Lamp post {:02}", number + 1), pos)
        .with_mesh("assets/instruments/trail_lamp.glb");
    post.parent = 5;
    post.transform.rotation.y = yaw;
    post.body = Some(Body {
        shape: Collider::Capsule,
        extents: Vec3::new(0.08, 0.917, 0.08),
        offset: Vec3::Y * 0.86,
        ..Default::default()
    });
    let finish = &mut post.mesh.as_mut().unwrap().surface;
    finish.coating = Some(Coating::default());
    finish.weathering = 0.62;
    finish.ground_blend = 0.064;
    scene.entities.push(post);
    let mut source = Entity::new(id + 1, format!("Trail lamp {:02}", number + 1), Vec3::new(0.356, 1.434, 0.))
        .with_mesh("sphere");
    source.parent = id;
    source.active = false;
    source.transform.rotation.x = -90.;
    source.transform.scale = Vec3::new(0.206, 0.206, 0.129);
    let glow = source.mesh.as_mut().unwrap();
    glow.cast_shadows = false;
    glow.surface.tint = Vec3::new(1., 0.73, 0.39);
    glow.surface.roughness = 0.39;
    glow.surface.emission = Vec3::new(4.1, 2.34, 0.86);
    source.light = Some(Light {
        kind: LightKind::Spot,
        color: Vec3::new(1., 0.51, 0.189),
        intensity: 12.3,
        range: 3.02,
        angle: 125.,
        profile: "assets/lighting/station_hood.ies".into(),
        cast_shadows: true,
        ..Default::default()
    });
    scene.entities.push(source);
}

/// Only switch the trail lamps. The script still owns the link, scanner and
/// indicator states. Day and night use the same scene and input recording.
fn blue_hour(root: &Path, day: &Scene) -> Result<()> {
    let mut scene = day.clone();
    let sky = &mut scene.environment;
    sky.sun_azimuth = 46.;
    sky.sun_altitude = 28.75;
    sky.sun_strength = 4.8;
    sky.sun_color = Vec3::new(0.45, 0.75, 0.972);
    sky.ground_color = Vec3::new(0.165, 0.183, 0.224);
    sky.sky_brightness = 0.115;
    sky.sky_light = 0.281;
    sky.reflection = 0.72;
    sky.fog_density = 0.023;
    sky.fog_start = 2.14;
    sky.fog_color = Vec3::new(0.035, 0.103, 0.196);
    sky.shafts = 0.74;
    sky.wind = 0.09;
    sky.air.lights = 1.23;
    scene.post.temperature = -0.18;
    scene.post.bloom = 0.11;
    scene.post.saturation = 0.932;
    scene.post.exposure = 0.374;
    for id in [961, 963, 965, 967] {
        scene.get_mut(id).unwrap().active = true;
    }
    let bake = !std::env::args().any(|a| a == "--unbaked");
    if bake {
        use dreamlight::render::volume;
        println!("Baking the blue hour at Stillwater");
        let data = volume::bake(&scene, root, &volume::Progress::default())?;
        scene.illumination.file = data.save(root)?;
        scene.illumination.enabled = true;
    }
    let mut setup = dreamlight::lighting::Setup::capture(&scene, true, bake, true);
    setup.fixtures.retain(|f| [961, 963, 965, 967].contains(&f.id));
    setup.dependencies(root)?;
    atomic_write(&root.join("assets/lighting/BlueHour.dlenv"), &serde_json::to_vec_pretty(&setup)?)
}

fn main() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let mut scene = Scene::load(&root.join("Canopy.dream"))?;
    scene.name = "Sedge".into();
    scene.player.menu = None;
    scene.prefabs.clear();
    scene.entities.retain(|e| !(500..=530).contains(&e.id));
    scene.get_mut(5).unwrap().name = "Field service".into();
    let terrain = scene.terrain.as_ref().unwrap();
    let field = Field::build(terrain, root, ecology::anchors(terrain, &scene, &scene.poses()))?;
    let model = assets::load(root, MODEL)?;
    let mut gait = Walker {
        speed: 1.25,
        // The hill rises well above the road on the left. Keep the
        // orbit above bracken even as the arm retracts against a trunk.
        drive: dreamlight::walker::Drive { clearance: 1.97, probe: 0.27, ..Default::default() },
        stride: 1.,
        pressure: 1.46,
        settlement: 0.0075,
        volume: 0.235,
        clips: (1..=4).map(|i| format!("assets/sounds/tracks/lock_{i}.wav")).collect(),
        route: vec![
            Vec2::new(0.34, -3.2),
            Vec2::new(0.39, -6.4),
            Vec2::new(0.3, -8.8),
            Vec2::new(-0.32, -11.7),
        ],
        ..Default::default()
    };
    for (tip, phase) in
        [("L1", 0.07), ("L2", 0.445), ("L3", 0.013), ("R1", 0.525), ("R2", 0.006), ("R3", 0.487)]
    {
        let mut leg = Chain::bind(&model, &format!("Pad.{tip}"))?.fit(&model, phase);
        // The neutral glTF pose supplies the pivot heights and joint poles.
        leg.radius = 0.115;
        gait.legs.push(leg);
    }
    let mut animal =
        Entity::new(MACHINE, "Pilot Sedge", Vec3::new(0.04, field.height(Vec2::new(0.04, -14.4)), -14.4))
            .with_mesh(MODEL);
    animal.parent = 5;
    animal.transform.rotation.y = 180.;
    animal.tag = "Sedge 06".into();
    animal.animation = Some(Animation::default());
    let mesh = animal.mesh.as_mut().unwrap();
    mesh.surface.coating = Some(Coating::default());
    for (slot, coating) in [
        (
            "Basalt rubber",
            Some(Coating {
                chips: 0.22,
                scratches: 0.31,
                grime: 0.36,
                dust: 0.35,
                substrate: Substrate::Rubber,
            }),
        ),
        (
            "Track rubber",
            Some(Coating {
                chips: 0.54,
                scratches: 0.25,
                grime: 0.71,
                dust: 0.23,
                substrate: Substrate::Rubber,
            }),
        ),
        (
            "Blasted steel",
            Some(Coating {
                chips: 0.34,
                scratches: 0.41,
                grime: 0.24,
                dust: 0.14,
                substrate: Substrate::Alloy,
            }),
        ),
        ("Piston rod", None),
        ("Umber soil", None),
        ("Optical glass", None),
    ] {
        let (_, surface) = mesh.edit_binding(slot);
        surface.coating = coating;
    }
    animal.walker = Some(gait);
    animal.body = Some(Body {
        motion: MotionType::Kinematic,
        offset: Vec3::new(0., 0.783, 0.),
        extents: Vec3::new(0.473, 0.36, 0.649),
        ..Default::default()
    });
    animal.plant_volume =
        Some(PlantVolume { radius: 0.866, height: 0.99, strength: 0.94, ..Default::default() });
    animal.rules = vec![
        Rule { when: Trigger::Arrive, action: Action::SetVariable, text: "ready".into(), ..Default::default() },
        Rule { when: Trigger::Arrive, action: Action::PlaySound, text: "switch".into(), ..Default::default() },
        Rule { when: Trigger::Arrive, action: Action::Guide, value: 1.73, ..Default::default() },
        Rule {
            when: Trigger::Arrive,
            action: Action::Objective,
            text: "Link to Sedge".into(),
            ..Default::default()
        },
    ];
    let link = Rule {
        when: Trigger::Interact,
        variable: "ready".into(),
        minimum: 1.,
        once: true,
        ..Default::default()
    };
    animal.rules.extend([
        Rule { action: Action::Pilot, ..link.clone() },
        Rule { action: Action::SetVariable, text: "loops".into(), ..link.clone() },
        Rule { action: Action::Objective, text: "Drive across the survey loops".into(), ..link.clone() },
        Rule { action: Action::Enable, target: 911, ..link.clone() },
        Rule { action: Action::Guide, target: 910, value: 1.12, ..link.clone() },
        Rule { action: Action::PlaySound, text: "switch".into(), ..link },
    ]);
    scene.entities.push(animal);
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        let mut light =
            Entity::new(MACHINE + 1 + i as Id, "Driving lamp", Vec3::new(side * 0.246, 0.79, -0.731));
        light.parent = MACHINE;
        light.transform.rotation.x = -18.25;
        light.light = Some(Light {
            kind: LightKind::Spot,
            color: Vec3::new(1., 0.836, 0.57),
            range: 5.9,
            intensity: 28.,
            angle: 61.,
            profile: "assets/lighting/sedge_fan.ies".into(),
            cast_shadows: true,
            ..Default::default()
        });
        scene.entities.push(light);
    }
    for (i, (x, z, yaw)) in [(1.77, -4.64, 185.), (-2.29, -8.5, -17.), (2.1, -11.3, 149.), (-0.98, -15.4, 9.)]
        .into_iter()
        .enumerate()
    {
        stand(&mut scene, &field, i, x, z, yaw);
    }
    pickup(&mut scene, &field, 910, Vec2::new(-0.395, -5.91), 1);
    pickup(&mut scene, &field, 920, Vec2::new(-0.948, -10.04), 2);
    pickup(&mut scene, &field, 930, Vec2::new(1.66, -15.49), 3);
    let mut survey = Track::default();
    // Camera positions are measured on the trail in metres.
    #[allow(clippy::approx_constant)]
    for (time, x, y, z, yaw, pitch, roll, fov) in [
        (0., -0.09, 1.14, -2.51, 0.1, 11., 2., 43.),
        (2., -0.32, 1.27, -3.14, 0., 10., 1., 42.),
        (4., -0.86, 1.47, -4.1, 5., 7., 0., 41.),
        (5., -1.12, 1.71, -4.2, 10.5, 5.2, -1., 42.),
        (6.2, -1.43, 2.05, -3.47, 21., -1.5, -1.5, 46.),
        (7.6, -1.77, 2.19, -2.32, 36., -13.5, 0., 47.),
        (8.6, -1.945, 2.49, -1.73, 45., -23., 0., 47.),
        (10.23, -2.09, 2.63, -1.32, 61., -28., 0., 47.),
    ] {
        let mut transform = Transform::at(Vec3::new(x, y, z));
        transform.rotation = Vec3::new(pitch, yaw, roll);
        survey.keys.push(Keyframe { time, transform, fov, ..Default::default() });
    }
    scene.sequences =
        vec![Sequence { name: "Downhill".into(), duration: 10.23, tracks: vec![survey], ..Default::default() }];
    scene.camera.position = Vec3::new(-1.58, 2.42, -4.627);
    scene.camera.yaw = 26.;
    // Keep the car roof and suspended running gear above the rig in view
    // through the full title pan, including the first frames of the orbit.
    scene.camera.pitch = -6.;
    scene.camera.roll = 0.;
    scene.camera.fov = 52.;
    scene.post.aperture = 0.;
    scene.post.vignette = 0.14;
    scene.spawn =
        Camera { position: Vec3::new(-0.04, 1.9, 0.), yaw: 0., pitch: 4., fov: 59., ..Default::default() };
    scene.player.objective = "Wait here for Sedge".into();
    scene.player.goal = 3;
    scene.player.guide_goals = false;
    scene.player.completion = "Survey complete".into();
    scene.player.damage = 0.;
    scene.player.allow_flight = false;
    scene.player.reach = 3.7;
    scene.validate()?;
    let walk = scene.get(MACHINE).unwrap().walker.as_ref().unwrap();
    let course = dreamlight::walker::Course::build(scene.poses()[&MACHINE].model, walk);
    let check =
        walk.report(&model, scene.get(MACHINE).unwrap().animation.as_ref(), &course, Some(&field), 120)?;
    println!(
        "{:.3} m  {:.2} s  {} landings  {:.3} mm slip  {:.3} mm error",
        check.length,
        check.duration,
        check.legs.iter().map(|l| l.landings).sum::<usize>(),
        check.max_slip * 1000.,
        check.max_miss * 1000.
    );
    ensure!(
        check.min_support >= 3 && check.max_miss < 0.001 && check.max_slip < 0.001,
        "Recheck the survey route"
    );
    blue_hour(root, &scene)?;
    scene.save(&root.join("Sedge.dream"))?;
    Ok(())
}
