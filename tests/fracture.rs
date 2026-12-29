use anyhow::Result;
use dreamlight::{
    assets,
    fracture::{
        self,
        stage::{SUBJECT, Stage},
    },
    physics::STEP,
    render::*,
    runtime::{Game, Input},
    scene::*,
};
use glam::Vec3;
use std::path::Path;
fn fixture() -> Result<(Entity, fracture::Assembly)> {
    let model = "assets/instruments/supply_case.glb";
    let mut obj = Entity::new(9, "Case", Vec3::Y).with_mesh(model);
    obj.breakable =
        Some(Breakable { health: 24., impulse: 3.26, lifetime: 0.8, fragments: 17, ..Default::default() });
    let src = assets::load(Path::new("projects/Stillwater"), model)?;
    let assembly = fracture::cut(&src, -1, obj.breakable.as_ref().unwrap())?;
    Ok((obj, assembly))
}
#[test]
fn two_hits_on_the_test_stand_throw_hulls_and_release_every_body() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let (obj, a) = fixture()?;
    let mut stage = Stage::new(&obj, a.bounds, "");
    stage.world.spawn = stage.camera(22., 19., 3.5, 1.6);
    let mut g = Game::start(&stage.world, root, None)?;
    let fire = Input { fire: true, ..Default::default() };
    g.advance(STEP, fire.clone());
    assert_eq!(g.health[&SUBJECT], 12.);
    assert_eq!(g.scene.entities.len(), 3);
    for _ in 0..13 {
        g.advance(STEP, Input::default());
    }
    let start = std::time::Instant::now();
    g.advance(STEP, fire);
    println!("Impact tick {:?}", start.elapsed());
    assert!(!g.scene.get(SUBJECT).unwrap().active);
    assert_eq!(g.scene.entities.len(), 20);
    assert!(g.scene.encode().is_err());
    for part in g.scene.entities.iter().skip(3) {
        assert_eq!(part.body.as_ref().unwrap().shape, Collider::Hull);
        assert!(part.mesh.as_ref().unwrap().fragment.is_some());
        assert!(g.physics.velocity(part.id).unwrap().length() > 0.1);
    }
    let before = g.scene.get(4).unwrap().transform.position;
    for _ in 0..13 {
        g.advance(STEP, Input::default());
    }
    assert!(g.scene.get(4).unwrap().transform.position.distance(before) > 0.03);
    assert!(
        g.scene
            .entities
            .iter()
            .all(|e| e.transform.position.is_finite() && e.transform.position.length() < 30.)
    );
    for _ in 0..50 {
        g.advance(STEP, Input::default());
    }
    assert_eq!(g.scene.entities.len(), 3);
    assert!(g.physics.transform(4).is_none());
    assert!(stage.world.get(SUBJECT).unwrap().active);
    assert_eq!(stage.world, Scene::decode(&stage.world.encode()?)?);
    Ok(())
}
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn isolated_break_matches_intact_then_separates_and_releases_gpu_slots() -> Result<()> {
    let (obj, a) = fixture()?;
    let stage = Stage::new(&obj, a.bounds, "");
    let mut r =
        Renderer::new(Gpu::headless()?, Path::new("projects/Stillwater"), [530, 344], Quality::High, "")?;
    let camera = stage.camera(32., 18., 3.8, 1.55);
    let capture = |r: &mut Renderer, scene: &Scene| -> Result<Vec<u8>> {
        r.render(scene, &camera, &Options { view: ViewMode::BaseColor, ..Default::default() })?;
        Ok(r.capture()?.into_raw())
    };
    let delta = |a: &[u8], b: &[u8]| {
        a.iter().zip(b).map(|(u, v)| u.abs_diff(*v) as usize).sum::<usize>() as f32 / a.len() as f32
    };
    let reference = capture(&mut r, &stage.world)?;
    let assembled = capture(&mut r, &stage.separate(&a, 0.)?)?;
    let before = delta(&reference, &assembled);
    let after = delta(&reference, &capture(&mut r, &stage.separate(&a, 0.6)?)?);
    println!("aligned {before} separated {after}");
    assert!(before < 0.3 && after > 2.);
    assert_eq!(r.resources.fragment_count(), 17);
    let occupied = r.stats.meshes;
    assert_eq!(reference, capture(&mut r, &stage.world)?);
    assert_eq!(r.resources.fragment_count(), 0);
    assert!(r.stats.meshes < occupied);
    capture(&mut r, &stage.separate(&a, 0.25)?)?;
    assert_eq!(r.stats.meshes, occupied);
    Ok(())
}
