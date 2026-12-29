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
fn main() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let mut scene = Scene::load(&root.join("Canopy.dream"))?;
    scene.name = "Sedge".into();
    scene.prefabs.clear();
    scene.entities.retain(|e| !(500..=530).contains(&e.id));
    scene.get_mut(5).unwrap().name = "Field service".into();
    let terrain = scene.terrain.as_ref().unwrap();
    let field = Field::build(terrain, root, ecology::anchors(terrain, &scene, &scene.poses()))?;
    let model = assets::load(root, MODEL)?;
    let mut gait = Walker {
        speed: 1.25,
        stride: 1.,
        pressure: 1.46,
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
    let mut animal = Entity::new(
        MACHINE,
        "Read Sedge's survey",
        Vec3::new(0.04, field.height(Vec2::new(0.04, -14.4)), -14.4),
    )
    .with_mesh(MODEL);
    animal.parent = 5;
    animal.transform.rotation.y = 180.;
    animal.tag = "Sedge 06".into();
    animal.animation = Some(Animation::default());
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
        Rule {
            when: Trigger::Interact,
            variable: "ready".into(),
            minimum: 1.,
            action: Action::Score,
            text: "Field survey received".into(),
            once: true,
            ..Default::default()
        },
    ];
    scene.entities.push(animal);
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        let mut light =
            Entity::new(MACHINE + 1 + i as Id, "Driving lamp", Vec3::new(side * 0.246, 0.79, -0.731));
        light.parent = MACHINE;
        light.transform.rotation.x = -27.;
        light.light = Some(Light {
            kind: LightKind::Spot,
            color: Vec3::new(1., 0.836, 0.57),
            range: 4.1,
            intensity: 11.7,
            angle: 54.,
            ..Default::default()
        });
        scene.entities.push(light);
    }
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
    scene.camera.pitch = -10.;
    scene.camera.roll = 0.;
    scene.camera.fov = 48.;
    scene.post.aperture = 0.;
    scene.post.vignette = 0.14;
    scene.spawn =
        Camera { position: Vec3::new(-0.04, 1.9, 0.), yaw: 0., pitch: 4., fov: 59., ..Default::default() };
    scene.player.objective = "Meet Sedge at the foot of the trail".into();
    scene.player.goal = 1;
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
    scene.save(&root.join("Sedge.dream"))?;
    Ok(())
}
