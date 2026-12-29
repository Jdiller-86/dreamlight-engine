use anyhow::Result;
use dreamlight::{
    ecology,
    runtime::Game,
    scene::*,
    terrain::{Field, scatter},
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles, Vec4};
use std::path::Path;

fn world() -> Terrain {
    Terrain { size: 32., resolution: 128, ..Default::default() }
}
#[test]
fn corridor_links_relief_material_clearance_and_contacts() -> Result<()> {
    let mut scene = Scene::default();
    let b = Biome {
        id: 5,
        domain: Domain::Corridor,
        points: vec![Vec2::new(-1., -15.), Vec2::ZERO, Vec2::new(4., 12.)],
        band: Vec2::new(0., 1.),
        feather: 0.75,
        height: 1.,
        material: Some(2),
        wetness: 0.24,
        tint: Vec3::new(0.42, 0.82, 1.),
        clear: 1.,
        ..Default::default()
    };
    let c = Biome {
        id: 3,
        material_filter: Some(2),
        input: 5,
        relief: Relief::Level,
        height: 1.25,
        ..Default::default()
    };
    scene.terrain = Some(Terrain { biomes: vec![b, c], ..world() });
    let g = Game::start(&Scene::decode(&scene.encode()?)?, Path::new("."), None)?;
    let field = g.field.as_ref().unwrap();
    let sample = field.sample(Vec2::ZERO);
    assert_eq!(sample.height, 1.25);
    assert_eq!(sample.weights, Vec4::Z);
    assert_eq!(sample.excluded, 1.);
    assert_eq!(sample.wetness, 0.24);
    assert_eq!(field.coverage(3, Vec2::ZERO), 1.);
    let hit = g.physics.cast(Vec3::Y * 10., -Vec3::Y, 15.).unwrap();
    assert!((hit.point.y - sample.height).abs() < 0.001);
    assert_eq!(field.coverage(5, Vec2::X * 9.), 0.);
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("field.png");
    field.mask(5).unwrap().save(&file, field.stride)?;
    let values = image::open(file)?.to_luma16();
    assert_eq!(values.get_pixel(64, 64).0[0], 65535);
    assert_eq!(values.get_pixel(128, 64).0[0], 0);
    scene.terrain.as_mut().unwrap().biomes.swap(0, 1);
    assert!(scene.validate().is_err());
    Ok(())
}

#[test]
fn layer_paint_does_not_reshuffle_surviving_instances() -> Result<()> {
    let mut t = world();
    t.biomes.push(Biome::default());
    let scatter_spec = Scatter {
        biome: 1,
        radius: 14.,
        density: 5.,
        spacing: 0.11,
        scale: Vec2::new(1., 1.5),
        ..Default::default()
    };
    let placements = |t: &Terrain| -> Result<Vec<_>> {
        let f = Field::load(t, Path::new("."))?;
        Ok(scatter(&scatter_spec, Mat4::IDENTITY, Some(&f)))
    };
    let a = placements(&t)?;
    t.biomes[0].paint.push(Dab { radius: 4., amount: -1., hardness: 0.9, ..Default::default() });
    let b = placements(&t)?;
    assert!(a.len() > 2000 && a.len() > b.len() + 100);
    let far = |p: &&dreamlight::terrain::Placement| p.model.w_axis.truncate().xz().length() > 4.5;
    assert!(a.iter().filter(far).eq(b.iter().filter(far)));
    assert!(b.iter().all(|p| p.model.w_axis.truncate().xz().length() > 3.3));
    t.biomes[0].paint.clear();
    assert_eq!(placements(&t)?, a);
    t.biomes[0].enabled = false;
    assert!(placements(&t)?.is_empty());
    Ok(())
}

#[test]
fn moved_parent_moves_its_footprint_and_releases_previous_location() -> Result<()> {
    let mut s = Scene {
        terrain: Some(Terrain {
            biomes: vec![Biome {
                domain: Domain::Anchors,
                anchor: 17,
                band: Vec2::new(0., 0.5),
                feather: 0.01,
                ..Default::default()
            }],
            ..world()
        }),
        ..Default::default()
    };
    s.entities.push(Entity::new(17, "Pylons", Vec3::ZERO));
    let mut tr = Entity::new(24, "Pylon", Vec3::X * 4.).with_mesh("cube");
    tr.parent = 17;
    tr.transform.scale = Vec3::splat(2.);
    s.entities.push(tr);
    let f = |s: &Scene| {
        let t = s.terrain.as_ref().unwrap();
        Field::build(t, Path::new("."), ecology::anchors(t, s, &s.poses()))
    };
    assert_eq!(f(&s)?.coverage(1, Vec2::X * 4.75), 1.);
    s.get_mut(17).unwrap().transform.position.z = 6.;
    assert_eq!(f(&s)?.coverage(1, Vec2::X * 4.75), 0.);
    assert_eq!(f(&s)?.coverage(1, Vec2::new(4., 6.)), 1.);
    Ok(())
}

#[test]
fn omitting_one_plant_reserves_its_site_without_two_neighbors_moving() -> Result<()> {
    let field = Field::load(&world(), Path::new("."))?;
    for density in [0., 5.8] {
        let mut s = Scatter { count: 98, spacing: 0.33, radius: 11., density, ..Default::default() };
        let samples = |s: &Scatter| scatter(s, Mat4::IDENTITY, Some(&field));
        let mut old = samples(&s);
        let gone = old.remove(65);
        s.excluded.push(gone.site);
        assert_eq!(samples(&s), old);
        let content = serde_json::to_vec(&s)?;
        assert_eq!(samples(&serde_json::from_slice(&content)?), old);
        s.seed += 1;
        let new = samples(&s);
        s.excluded.clear();
        assert_eq!(samples(&s), new);
        s.seed -= 1;
        assert_eq!(samples(&s)[65].site, gone.site);
    }
    Ok(())
}

#[test]
fn slope_bearings_keep_the_same_instances_and_face_the_topography() -> Result<()> {
    let mut f = Field::load(&world(), Path::new("."))?;
    for i in 0..f.cells.len() {
        let p = f.point(i % f.stride, i / f.stride);
        f.cells[i].height = -0.3 * p.x + 0.4 * p.z;
    }
    let mut s = Scatter { align: 1., count: 40, radius: 9., variants: 6, ..Default::default() };
    let before = scatter(&s, Mat4::IDENTITY, Some(&f));
    assert_eq!(before.len(), 40);
    let down = Vec2::new(0.6, -0.8);
    for direction in [Heading::Contour, Heading::Downhill] {
        s.bearing = Bearing { direction, spread: 0., ..Default::default() };
        for (a, b) in before.iter().zip(scatter(&s, Mat4::IDENTITY, Some(&f))) {
            assert_eq!(a.site, b.site);
            assert_eq!(a.tint, b.tint);
            assert_eq!(a.variant, b.variant);
            assert_eq!(a.model.w_axis, b.model.w_axis);
            let tangent = b.model.transform_vector3(Vec3::X).normalize();
            let along = down.dot(tangent.xz().normalize());
            if direction == Heading::Contour {
                assert!(along.abs() < 0.0001 && tangent.y.abs() < 0.0001);
            } else {
                assert!(along > 0.999 && tangent.y < 0.);
            }
        }
    }
    Ok(())
}

#[test]
fn runoff_and_terraces_survive_serialization_and_feed_material_and_physics() -> Result<()> {
    let mut t = Terrain { shape: Landform::Hills, seed: 61, ..world() };
    let baseline = Field::load(&t, Path::new("."))?;
    t.biomes = vec![
        Biome {
            id: 1,
            relief: Relief::Terrace,
            height: -0.131,
            opacity: 0.76,
            terrace: Terrace { interval: 0.32, riser: 0.22, warp: 0.36 },
            ..Default::default()
        },
        Biome {
            id: 2,
            domain: Domain::Runoff,
            drainage: Drainage { flow: Vec2::new(0.9, 2.8), travel: 2.2 },
            wetness: 0.6,
            material: Some(2),
            height: -0.046,
            ..Default::default()
        },
    ];
    let scene = Scene { terrain: Some(t), ..Default::default() };
    let decoded = Scene::decode(&scene.encode()?)?;
    let game = Game::start(&decoded, Path::new("."), None)?;
    let f = game.field.as_ref().unwrap();
    let m = f.mask(2).unwrap();
    assert!(m.mean > 0.01 && m.mean < 0.99);
    let mut checked = false;
    for (i, &w) in m.data.iter().enumerate() {
        let v = f.cells[i];
        assert!((v.wetness - w * 0.6).abs() < 0.00001);
        assert!((baseline.cells[i].height - v.height - w * 0.046).abs() < 0.16);
        if w > 0.999 && !checked {
            assert!(v.weights.z > 0.999);
            let p = f.point(i % f.stride, i / f.stride);
            if p.x.abs().max(p.z.abs()) > 15. {
                continue;
            }
            let hit = game.physics.cast(p + Vec3::Y * 10., -Vec3::Y, 15.).unwrap();
            assert!((hit.distance - 10.).abs() < 0.005);
            checked = true;
        }
    }
    assert!(checked);
    Ok(())
}

#[test]
fn refill_one_clearing_preserves_other_clearances_paint_and_omissions() -> Result<()> {
    let mut t = world();
    t.strokes = vec![Stroke {
        tool: Brush::Exclude,
        center: Vec2::new(3., 0.),
        hardness: 0.75,
        amount: 1.,
        radius: 2.,
        ..Default::default()
    }];
    let road = Biome { id: 15, clear: 1., ..Default::default() };
    let shoulder = Biome {
        id: 9,
        clear: 0.83,
        domain: Domain::Corridor,
        points: vec![Vec2::new(-4., -13.), Vec2::new(-2., 7.)],
        band: Vec2::new(0., 1.5),
        feather: 0.57,
        ..Default::default()
    };
    let mut rule = Scatter { seed: 459, density: 6., spacing: 0.143, radius: 9., ..Default::default() };
    let place = |t: &Terrain, s: &Scatter| -> Result<Vec<_>> {
        let f = Field::load(t, Path::new("."))?;
        Ok(scatter(s, Mat4::IDENTITY, Some(&f)))
    };
    t.biomes = vec![shoulder.clone()];
    let mut expected = place(&t, &rule)?;
    assert!(expected.len() > 720);
    assert!(expected.iter().all(|p| p.model.w_axis.truncate().xz().distance(Vec2::new(3., 0.)) > 1.2));
    t.biomes.insert(0, road);
    assert!(place(&t, &rule)?.is_empty());
    rule.keep_in = vec![15];
    assert_eq!(expected, place(&t, &rule)?);
    rule.excluded.push(expected.remove(155).site);
    let reloaded: Scatter = serde_json::from_slice(&serde_json::to_vec(&rule)?)?;
    assert_eq!(expected, place(&t, &reloaded)?);
    rule.keep_in.insert(0, 9);
    let all = place(&t, &rule)?;
    assert!(all.len() > expected.len() + 100);
    t.biomes.clear();
    assert_eq!(all, place(&t, &rule)?);
    Ok(())
}
