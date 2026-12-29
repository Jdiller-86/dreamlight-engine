//! Geometry, wind and data round trips for canopy-driven terrain.
use anyhow::Result;
use dreamlight::{canopy, project, scene::*, terrain::Field};
use glam::{Vec2, Vec3};
use image::{GrayImage, Luma};

fn grove() -> Scene {
    let projection = Projection {
        source: 2,
        parts: Intercept::Everything,
        drift: Vec2::ZERO,
        spread: 0.,
        ..Default::default()
    };
    let layer = Biome {
        id: 7,
        name: "Understory".into(),
        domain: Domain::Canopy,
        cover: Cover { projection, ..Default::default() },
        ..Default::default()
    };
    let terrain = Terrain { size: 32., resolution: 128, biomes: vec![layer], ..Default::default() };
    let mut crown = Entity::new(3, "Test plane", Vec3::new(0., 5., 0.)).with_mesh("plane");
    crown.transform.scale = Vec3::new(2., 1., 3.);
    crown.parent = 2;
    Scene {
        entities: vec![Entity::new(2, "Group", Vec3::ZERO), crown],
        terrain: Some(terrain),
        ..Default::default()
    }
}
fn layer(world: &mut Scene) -> &mut Biome {
    &mut world.terrain.as_mut().unwrap().biomes[0]
}

fn moments(f: &Field) -> (Vec2, f32) {
    let mut pos = Vec2::ZERO;
    let mut sum = 0.;
    let mut square = 0.;
    for (i, &v) in f.mask(7).unwrap().data.iter().enumerate() {
        let q = f.point(i % f.stride, i / f.stride);
        let xz = Vec2::new(q.x, q.z);
        let weight = -(1. - v.min(0.99999)).ln();
        pos += xz * weight;
        sum += weight;
        square += xz.length_squared() * weight;
    }
    (pos / sum, square / sum - (pos / sum).length_squared())
}

#[test]
fn measured_area_survives_wind_spread_and_resampling() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut s = grove();
    let mut previous = 0.;
    for spread in [0., 0.065, 0.13, 0.25] {
        let b = layer(&mut s);
        b.cover.response = 1.;
        b.cover.projection.drift = Vec2::new(0.4, -0.2);
        b.cover.projection.spread = spread;
        let capture = canopy::capture(&s, 7, root)?;
        assert_eq!(capture.instances, 1);
        assert_eq!(capture.triangles, 2);
        assert!((capture.area_m2 - 6.).abs() < 1e-5);
        assert!((capture.deposited_m2 - 6.).abs() < 1e-4);
        let key = capture.apply(&mut s, root)?;
        assert_eq!(key, canopy::capture(&s, 7, root)?.apply(&mut s, root)?);
        let f = Field::load(s.terrain.as_ref().unwrap(), root)?;
        let (center, variance) = moments(&f);
        assert!(center.distance(Vec2::new(2., -1.)) < 0.05, "centroid {center}");
        assert!(variance > previous, "{spread} variance {variance} <= {previous}");
        previous = variance;
    }
    Ok(())
}
#[test]
fn cutouts_and_material_filter_change_projected_mass() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut world = grove();
    layer(&mut world).cover.projection.parts = Intercept::Leaves;
    assert!(canopy::capture(&world, 7, root).is_err());
    std::fs::create_dir(root.join("leaves"))?;
    GrayImage::from_pixel(64, 64, Luma([218])).save(root.join("leaves/diff.png"))?;
    GrayImage::from_fn(64, 64, |x, _| Luma([if x < 32 { 0 } else { 255 }]))
        .save(root.join("leaves/alpha.png"))?;
    let surface = &mut world.entities[1].mesh.as_mut().unwrap().surface;
    surface.maps = "leaves".into();
    surface.coverage = Coverage::Cutout;
    let cut = canopy::capture(&world, 7, root)?;
    assert!((cut.area_m2 - 3.).abs() < 0.25, "half mask gave {}", cut.area_m2);
    let answer = cut.apply(&mut world, root)?;
    let f = Field::load(world.terrain.as_ref().unwrap(), root)?;
    let left = f.coverage(7, Vec2::new(-0.55, 0.));
    let right = f.coverage(7, Vec2::new(0.55, 0.));
    assert!((left - right).abs() > 0.42, "cutout leaked across card: {left}, {right}");
    layer(&mut world).cover.projection.parts = Intercept::Material;
    layer(&mut world).cover.projection.material = "Mismatched slot".into();
    assert!(canopy::capture(&world, 7, root).is_err());
    assert_eq!(layer(&mut world).cover.image, answer);
    Ok(())
}

#[test]
fn a_stale_projection_cannot_overwrite_an_edit() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut scene = grove();
    let old = canopy::capture(&scene, 7, tmp.path())?;
    scene.entities[0].transform.position.x = 3.;
    assert!(old.apply(&mut scene, tmp.path()).is_err());
    assert!(layer(&mut scene).cover.image.is_empty());
    scene.entities[0].transform.position.x = 0.;
    layer(&mut scene).cover.response = 1.3;
    layer(&mut scene).paint.push(Dab { amount: 0.3, ..Default::default() });
    old.apply(&mut scene, tmp.path())?;
    let output = scene.encode()?;
    let reopened = Scene::decode(&output)?;
    assert_eq!(old.signature, canopy::signature(&reopened, 7)?);
    let input = tmp.path().join("Understory.dream");
    reopened.save(&input)?;
    let pack = tmp.path().join("Understory.dlpak");
    project::pack(&input, &pack)?;
    let mounted = project::unpack(&pack)?;
    let after = Scene::load(&mounted.path)?;
    let source = Field::load(scene.terrain.as_ref().unwrap(), tmp.path())?;
    let restored = Field::load(after.terrain.as_ref().unwrap(), project::root_of(&mounted.path))?;
    assert_eq!(source.mask(7).unwrap().data, restored.mask(7).unwrap().data);
    Ok(())
}

#[test]
fn earlier_layers_can_seed_populations_but_self_references_fail() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut s = grove();
    let scatter =
        Scatter { count: 4, biome: 7, radius: 5., offset: 3., scale: Vec2::ONE, ..Default::default() };
    s.entities[1].scatter = Some(scatter);
    assert!(canopy::capture(&s, 7, tmp.path()).is_err());
    s.terrain.as_mut().unwrap().biomes.insert(0, Biome { id: 6, ..Default::default() });
    s.entities[1].scatter.as_mut().unwrap().biome = 6;
    let capture = canopy::capture(&s, 7, tmp.path())?;
    assert_eq!(capture.instances, 4);
    assert_eq!(capture.triangles, 8);
    Ok(())
}
#[test]
fn image_masks_obey_levels_inversion_and_downstream_links() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut s = grove();
    let b = layer(&mut s);
    b.domain = Domain::Image;
    b.outside = true;
    b.cover.image = "banks.png".into();
    b.cover.levels = Vec2::new(0.2, 0.8);
    s.terrain.as_mut().unwrap().biomes.push(Biome { id: 8, input: 7, material: Some(2), ..Default::default() });
    GrayImage::from_fn(17, 17, |x, _| Luma([((x * 255) / 16) as u8])).save(tmp.path().join("banks.png"))?;
    let terrain = s.terrain.as_ref().unwrap();
    let data = Field::load(terrain, tmp.path())?;
    assert_eq!(data.coverage(7, -Vec2::X * 14.), 1.);
    assert_eq!(data.coverage(7, Vec2::X * 14.), 0.);
    assert!((data.coverage(8, Vec2::ZERO) - 0.5).abs() < 0.02);
    layer(&mut s).cover.image = "../outside.png".into();
    assert!(Field::load(s.terrain.as_ref().unwrap(), tmp.path()).is_err());
    Ok(())
}

#[test]
fn tilted_crown_casts_directional_shade_and_drops_full_mass() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut s = grove();
    s.entities[1].transform.rotation.z = 60.;
    let litter = canopy::capture(&s, 7, tmp.path())?;
    assert!((litter.area_m2 - 6.).abs() < 0.001);
    layer(&mut s).cover.projection.model = Fall::Shade;
    let at_noon = canopy::capture(&s, 7, tmp.path())?;
    assert!((at_noon.area_m2 - 3.).abs() < 0.001);
    layer(&mut s).cover.projection.drift = Vec2::new(0.5, 0.);
    let at_three = canopy::capture(&s, 7, tmp.path())?;
    assert!((at_three.area_m2 - (3. + 1.5 * 3_f64.sqrt())).abs() < 0.001);
    assert!((at_three.deposited_m2 - at_three.area_m2).abs() < 1e-4);
    Ok(())
}

#[test]
fn sequential_covers_survive_save_but_reject_outdated_captures() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("Canopy.dream");
    let mut s = grove();
    let second = Biome { id: 8, input: 7, ..layer(&mut s).clone() };
    s.terrain.as_mut().unwrap().biomes.push(second);
    for n in [7, 8] {
        canopy::capture(&s, n, tmp.path())?.apply(&mut s, tmp.path())?;
    }
    s.save(&file)?;
    let mut after = Scene::load(&file)?;
    for b in &after.terrain.as_ref().unwrap().biomes {
        assert_eq!(b.cover.signature, canopy::signature(&after, b.id)?);
    }
    let stale = canopy::capture(&after, 8, tmp.path())?;
    layer(&mut after).height = 1.172;
    assert!(stale.apply(&mut after, tmp.path()).is_err());
    let first = canopy::signature(&after, 7)?;
    assert_eq!(layer(&mut after).cover.signature, first);
    Ok(())
}
