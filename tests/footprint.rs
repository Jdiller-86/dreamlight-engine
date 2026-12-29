//! A static beam crossing terrain exercises the projected edge, contact
//! slice, rotation, shared group transforms and the runtime replacement path.
use anyhow::Result;
use dreamlight::{
    ecology,
    render::{Gpu, Renderer},
    runtime::Game,
    scene::*,
    terrain::Field,
};
use glam::{Vec2, Vec3};
use std::path::Path;
fn beam(shape: AnchorShape) -> Scene {
    let mut scene = Scene {
        terrain: Some(Terrain {
            size: 16.,
            resolution: 128,
            biomes: vec![Biome {
                domain: Domain::Anchors,
                anchor: 1,
                footprint: Footprint { shape, tolerance: 0.03 },
                material: Some(2),
                height: 0.05,
                wetness: 0.62,
                clear: 0.87,
                band: Vec2::new(0., 0.07),
                feather: 0.11,
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    scene.entities.push(Entity::new(1, "Structure", Vec3::ZERO));
    let mut obj = Entity::new(2, "Plinth", Vec3::Y * 0.5).with_mesh("cube");
    obj.parent = 1;
    obj.transform.scale = Vec3::new(6., 1., 0.65);
    scene.entities.push(obj);
    scene
}
fn field(scene: &Scene) -> Result<Field> {
    scene.validate()?;
    let t = scene.terrain.as_ref().unwrap();
    Field::build(t, Path::new("."), ecology::anchors(t, scene, &scene.poses()))
}
#[test]
fn projection_distinguishes_the_axis_from_an_overhang() -> Result<()> {
    let mut s = beam(AnchorShape::Outline);
    s.get_mut(2).unwrap().transform.position.y = 2.4;
    let f = field(&s)?;
    let east = Vec2::new(3., 0.);
    assert_eq!(f.coverage(1, east), 1.);
    assert_eq!(f.coverage(1, Vec2::Y), 0.);
    let softness = f.coverage(1, Vec2::new(3.125, 0.));
    assert!((softness - 0.5).abs() < 0.001, "{softness}");
    s.terrain.as_mut().unwrap().biomes[0].footprint.shape = AnchorShape::Contact;
    assert!(field(&s)?.mask(1).unwrap().data.iter().all(|&v| v == 0.));
    s.get_mut(2).unwrap().transform.position.y = 0.52;
    let f = field(&s)?;
    assert_eq!(f.coverage(1, east), 1.);
    assert_eq!(f.sample(east).height, 0.05);
    assert_eq!(f.sample(east).wetness, 0.62);
    assert_eq!(f.sample(east).excluded, 0.87);
    assert_eq!(f.sample(east).weights.z, 1.);
    s.get_mut(1).unwrap().transform.rotation.y = 90.;
    let rotated = field(&s)?;
    assert_eq!(rotated.coverage(1, east), 0.);
    assert_eq!(rotated.coverage(1, Vec2::new(0., 3.)), 1.);
    s.get_mut(2).unwrap().active = false;
    assert_eq!(field(&s)?.coverage(1, Vec2::new(0., 3.)), 0.);
    Ok(())
}
#[test]
fn a_tilted_beam_affects_only_the_low_end() -> Result<()> {
    let mut s = beam(AnchorShape::Contact);
    let obj = s.get_mut(2).unwrap();
    obj.transform.rotation.z = 20.;
    obj.transform.position.y = 1.31;
    let f = field(&s)?;
    assert!(f.coverage(1, Vec2::new(-2.125, 0.)) > 0.9);
    assert_eq!(f.coverage(1, Vec2::new(2.125, 0.)), 0.);
    assert_eq!(f.coverage(1, Vec2::ZERO), 0.);
    Ok(())
}
#[test]
fn a_raise_earlier_in_the_stack_brings_the_mesh_into_contact() -> Result<()> {
    let mut s = beam(AnchorShape::Contact);
    s.get_mut(2).unwrap().transform.position.y = 0.95;
    assert_eq!(field(&s)?.coverage(1, Vec2::ZERO), 0.);
    s.terrain.as_mut().unwrap().biomes.insert(
        0,
        Biome {
            id: 2,
            domain: Domain::Corridor,
            points: vec![Vec2::splat(0.), Vec2::X * 2.],
            band: Vec2::new(0., 0.75),
            feather: 0.5,
            height: 0.45,
            ..Default::default()
        },
    );
    let f = field(&s)?;
    assert_eq!(f.coverage(1, Vec2::ZERO), 1.);
    assert_eq!(f.coverage(1, -2.5 * Vec2::X), 0.);
    s.terrain.as_mut().unwrap().biomes[1].footprint.tolerance = -1.;
    assert!(s.validate().is_err());
    Ok(())
}
#[test]
#[ignore = "requires a graphics device"]
fn renderer_tracks_edits_and_the_game_uses_the_same_cook() -> Result<()> {
    let mut s = beam(AnchorShape::Contact);
    let root = Path::new(".");
    let mut r = Renderer::new(Gpu::headless()?, root, [320, 200], Quality::Low, "")?;
    r.prepare(&s)?;
    let prior = r.resources.field.as_ref().unwrap().clone();
    assert_eq!(prior.coverage(1, Vec2::ZERO), 1.);
    s.get_mut(1).unwrap().transform.position.z = 2.;
    r.prepare(&s)?;
    let updated = r.resources.field.as_ref().unwrap().clone();
    assert_eq!(prior.coverage(1, Vec2::ZERO), 1.);
    assert_eq!(updated.coverage(1, Vec2::ZERO), 0.);
    assert_eq!(updated.coverage(1, 2. * Vec2::Y), 1.);
    assert_eq!(field(&s)?.mask(1).unwrap().data, updated.mask(1).unwrap().data);
    let game = Game::start(&s, root, Some(&r.resources))?;
    assert!(std::sync::Arc::ptr_eq(game.field.as_ref().unwrap(), &updated));
    s.get_mut(2).unwrap().mesh.as_mut().unwrap().source = "sphere".into();
    r.prepare(&s)?;
    let changed = r.resources.field.as_ref().unwrap();
    assert_eq!(changed.mask(1).unwrap().data, field(&s)?.mask(1).unwrap().data);
    assert!(changed.mask(1).unwrap().mean < updated.mask(1).unwrap().mean);
    Ok(())
}

#[test]
fn turn_with_a_mask_without_reseeding_the_population() -> Result<()> {
    use dreamlight::terrain::scatter;
    use glam::{Mat4, Vec3Swizzles, Vec4Swizzles};
    let mut s = beam(AnchorShape::Outline);
    s.get_mut(2).unwrap().transform.position.x = -1.;
    let t = s.terrain.as_mut().unwrap();
    t.biomes[0].height = 0.;
    t.biomes[0].clear = 0.;
    t.biomes[0].feather = 0.83;
    t.biomes.push(Biome { id: 2, input: 1, ..Default::default() });
    let f = field(&s)?;
    let mut r = Scatter {
        biome: 2,
        radius: 5.,
        density: 32.,
        variants: 4,
        bearing: Bearing { spread: 0., span: 0.27, ..Default::default() },
        ..Default::default()
    };
    let original = scatter(&r, Mat4::IDENTITY, Some(&f));
    assert!(original.len() > 200);
    for mode in [Heading::MaskEdge, Heading::Anchor] {
        r.bearing.direction = mode;
        let turned = scatter(&r, Mat4::IDENTITY, Some(&f));
        assert_eq!(original.len(), turned.len());
        let mut tested = 0;
        for (a, b) in original.iter().zip(&turned) {
            assert_eq!(a.site, b.site);
            assert_eq!(a.model.w_axis, b.model.w_axis);
            assert_eq!(a.tint, b.tint);
            assert_eq!(a.variant, b.variant);
            assert!((a.model.x_axis.length() - b.model.x_axis.length()).abs() < 0.00001);
            let p = b.model.w_axis.xz();
            let dir = b.model.x_axis.truncate().xz().normalize();
            if mode == Heading::Anchor {
                assert!(dir.dot((p + Vec2::X).normalize()) > 0.999);
                tested += 1;
            } else if p.x.abs() < 1.2 && p.y.abs() > 0.41 {
                assert!(dir.y * p.y.signum() > 0.99);
                tested += 1;
            }
        }
        assert!(tested > 20);
    }
    Ok(())
}

#[test]
#[ignore = "headless GPU"]
fn cached_distances_follow_the_geometry_and_incoming_ground() -> Result<()> {
    let mut s = beam(AnchorShape::Contact);
    let pad = Biome {
        id: 7,
        domain: Domain::Corridor,
        points: vec![Vec2::ZERO],
        band: Vec2::new(0., 1.),
        ..Default::default()
    };
    s.terrain.as_mut().unwrap().biomes.insert(0, pad);
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [320, 200], Quality::Low, "")?;
    let mut identical = |s: &Scene| -> Result<()> {
        r.prepare(s)?;
        let f = r.resources.field.as_ref().unwrap();
        let g = field(s)?;
        assert_eq!(f.cells, g.cells);
        assert_eq!(f.mask(1).unwrap().data, g.mask(1).unwrap().data);
        Ok(())
    };
    identical(&s)?;
    let change = |s: &mut Scene, x: f32| s.terrain.as_mut().unwrap().biomes[1].feather = x;
    for feather in [0.13, 0.092, 0.25, 0.82, 0.15] {
        change(&mut s, feather);
        identical(&s)?;
    }
    s.terrain.as_mut().unwrap().biomes[1].coverage = 0.24;
    identical(&s)?;
    s.get_mut(1).unwrap().transform.rotation.y = 61.;
    identical(&s)?;
    s.get_mut(2).unwrap().transform.position.y += 0.33;
    identical(&s)?;
    s.terrain.as_mut().unwrap().biomes[0].height = 0.31;
    identical(&s)?;
    change(&mut s, 0.16);
    identical(&s)?;
    s.terrain.as_mut().unwrap().biomes[1].footprint.tolerance = 0.45;
    identical(&s)?;
    s.terrain.as_mut().unwrap().biomes[1].footprint.shape = AnchorShape::Outline;
    identical(&s)?;
    s.terrain.as_mut().unwrap().strokes.push(Stroke { amount: 0.4, ..Default::default() });
    identical(&s)
}
