//! Outer stands use the same terrain masks as the soil underneath.
//! Scatter grows in world cells so widening a stand does not reshuffle it.
use anyhow::Result;
use dreamlight::{project, scene::*};
use glam::{Vec2, Vec3};
use std::path::Path;

fn fringe(id: Id, name: &str, width: f32, feather: f32) -> Biome {
    Biome {
        id,
        name: name.into(),
        domain: Domain::Corridor,
        points: vec![Vec2::new(0.6, 0.9), Vec2::new(-1.1, -7.8), Vec2::new(0., -14.), Vec2::new(4.6, -18.9)],
        band: Vec2::new(0., width),
        outside: true,
        feather,
        warp: 1.76,
        wavelength: 4.9,
        seed: 1177 * id,
        ..Default::default()
    }
}

pub(super) fn shower() -> Biome {
    // Rain remains on the compacted trail and its banks. The surrounding
    // deep litter drains instead of reflecting the sun at every depression.
    Biome {
        outside: false,
        relief: Relief::Pool,
        rainfall: Rainfall { rain_mm: 9., ..Default::default() },
        wetness: 0.067,
        ..fringe(22, "Rainwater", 5.7, 6.8)
    }
}

pub(super) fn plant(scene: &mut Scene, root: &Path) -> Result<()> {
    let terrain = scene.terrain.as_mut().unwrap();
    terrain.biomes.extend([
        Biome {
            tint: Vec3::new(0.61, 0.68, 0.49),
            material: Some(0),
            coverage: 0.61,
            wetness: -0.06,
            noise: 0.27,
            ..fringe(26, "Forest duff", 4.1, 9.7)
        },
        Biome {
            id: 27,
            name: "Shaded understory".into(),
            input: 26,
            seed: 51077,
            wavelength: 5.83,
            noise: 0.76,
            contrast: 0.134,
            threshold: 0.441,
            slope: Vec2::new(0., 48.),
            transition: 18.,
            material: Some(2),
            coverage: 0.72,
            tint: Vec3::new(0.62, 0.91, 0.55),
            ..Default::default()
        },
        Biome {
            id: 28,
            name: "Broken ledges".into(),
            input: 26,
            seed: 3587,
            slope: Vec2::new(20., 90.),
            transition: 18.,
            wavelength: 6.85,
            noise: 0.77,
            threshold: 0.51,
            curvature: -0.41,
            span: 1.7,
            material: Some(3),
            coverage: 0.83,
            tint: Vec3::new(0.83, 0.87, 0.78),
            ..Default::default()
        },
        // Leave a channel for the car. The clearing only applies to
        // the taller strata, and low growth continues below the cables.
        Biome { input: 10, combine: Combine::Subtract, ..fringe(29, "Second growth", 9.7, 10.1) },
    ]);

    let family = project::save_species(
        root,
        &Species { variants: 7, rind_map: "assets/materials/tree_bark_03".into(), ..Default::default() },
    )?;
    // Three younger trees within arm's reach of the trail use scanned
    // bark relief and their own curved, low-reaching crown.
    let fir = project::save_species(
        root,
        &Species {
            variants: 3,
            height: Vec2::new(11.7, 17.6),
            radius: Vec2::new(0.138, 0.197),
            lean: 0.94,
            flare: 0.57,
            crown: 0.27,
            width: 2.56,
            branches: 81,
            density: 0.945,
            taper: 0.79,
            wind: 0.2,
            deadwood: 0.62,
            spray_size: 0.954,
            moss: 0.74,
            droop: 0.22,
            tint: Vec3::new(0.82, 0.936, 0.72),
            rind_map: "assets/materials/tree_bark_03".into(),
            ..Species::preset(TreeForm::Fir)
        },
    )?;
    for e in &mut scene.entities {
        let Some(m) = &mut e.mesh else { continue };
        if matches!(e.id, 154 | 160 | 161) {
            m.source = fir.clone();
            m.surface.tint = Vec3::new(0.75, 0.78, 0.58);
            m.surface.ground_blend = 0.115;
            m.contact = Contact::Rooted;
            m.full_detail = 9.;
        }
        if matches!(e.id, 108..=111) {
            m.contact = Contact::Rooted;
        }
        if m.source == "redwood" {
            m.source = family.clone();
            if let Some(rule) = &mut e.scatter {
                rule.variants = 7;
                rule.contact = Contact::Rooted;
                rule.slope = 46.;
                rule.align = 0.045;
                rule.scale = Vec2::new(0.36, 1.055);
                rule.offset = -0.23;
                m.full_detail = 10.5;
            } else {
                m.contact = Contact::Rooted;
            }
            m.surface.ground_blend = 0.12;
        }
        // A distant crown can fill the bounds of a whole tree. Limit
        // full geometry by distance to the trunk, leaving the silhouette.
        if e.scatter.is_none() {
            if m.source.contains("hazel_tree") {
                m.full_detail = 5.25;
            } else if m.source.contains("noble_fir") {
                m.full_detail = 8.9;
            }
        }
        let Some(s) = &mut e.scatter else { continue };
        if matches!(e.id, 10..=12) {
            m.cast_shadows = true;
            m.full_detail = m.full_detail.min(if e.id == 10 { 9. } else { 8. });
        }
        match e.id {
            13 => {
                m.full_detail = 9.;
                m.lod_bias = 0.4;
            }
            14 => {
                m.full_detail = 5.8;
                m.lod_bias = 0.54;
            }
            23 => {
                s.distance = 30.;
                m.lod_bias = 0.78;
            }
            24 => s.distance = 23.,
            32 => {
                m.full_detail = 4.8;
                m.lod_bias = 0.64;
            }
            450 => {
                s.distance = 17.;
                m.lod_bias = 0.64;
            }
            612 => s.distance = 13.,
            620 => {
                s.distance = 16.;
                m.lod_bias = 0.55;
            }
            642 => {
                s.distance = 15.;
                m.lod_bias = 0.82;
                m.full_detail = 3.9;
            }
            _ => {}
        }
        // Contact lighting resolves this flat litter more precisely
        // than the local shadow atlas can under moving driving lights.
        if matches!(e.id, 612 | 620 | 630..=633 | 636..=637 | 643..=644) {
            m.cast_shadows = false;
        }
        if e.id == 12 {
            s.count = 95;
            s.align = 0.09;
        }
        if e.id == 15 {
            s.offset = -0.08;
            s.align = 0.89;
            s.slope = 38.;
        }
        if matches!(e.id, 17 | 623) {
            e.body = Some(Body { shape: Collider::Hull, ..Default::default() });
            s.align = 0.83;
            s.offset = if e.id == 17 { -0.18 } else { -0.115 };
            m.surface.ground_blend = 0.123;
        }
        if matches!(e.id, 33 | 456 | 610..=612 | 617 | 619 | 624) {
            s.contact = Contact::Embed;
        }
        if matches!(e.id, 13..=17 | 21..=33 | 450..=460 | 610..=644) {
            s.taper = 0.23;
        }
        if matches!(e.id, 610..=612 | 624 | 630..=639 | 643..=644) {
            s.keep_in = vec![7];
        }
    }

    // The upper trunk uses a capsule. A second, short volume follows
    // the much wider buttresses around each tree near the camera path.
    for (id, parent) in [(310, 100), (311, 106), (312, 109), (313, 112)] {
        let r = scene.get(parent).unwrap().body.as_ref().unwrap().extents.x;
        let mut base = Entity::new(id, "Buttress collider", Vec3::ZERO);
        base.parent = parent;
        base.body =
            Some(Body { shape: Collider::Sphere, extents: Vec3::splat(r * 1.48), ..Default::default() });
        scene.entities.push(base);
    }

    for (id, key, name, origin) in [
        (306, "trailhead", "Stillwater trailhead", [0., 0., 3.]),
        (307, "ravine_guard", "Ravine cables", [2., 1., -8.]),
        (308, "platform_guard", "Landing cables", [4., 3., -16.]),
    ] {
        let mut e =
            Entity::new(id, name, Vec3::from(origin)).with_mesh(format!("assets/instruments/{key}.glb"));
        e.parent = 5;
        let m = e.mesh.as_mut().unwrap();
        m.full_detail = 13.;
        m.surface.weathering = 0.64;
        let (_, post) = m.edit_binding("Timber");
        post.maps = super::layer("weathered_brown_planks");
        post.tint = Vec3::new(1.28, 1.33, 1.21);
        post.normal = 1.28;
        post.ground_blend = 0.125;
        e.body = Some(Body { shape: Collider::Triangles, ..Default::default() });
        scene.entities.push(e);
    }
    // Keep needles and chips on the worn approach to the platform.
    // The clearing still excludes tall plants and large stones.
    for (id, template, name, density) in [
        (736, 631, "Landing shale", 14.6),
        (737, 632, "Landing litter", 12.7),
        (738, 634, "Landing twigs", 1.76),
        (739, 636, "Landing leaves", 2.1),
    ] {
        let mut e = scene.get(template).unwrap().clone();
        e.id = id;
        e.name = name.into();
        e.transform = Transform::at(Vec3::new(2., 0., -17.));
        let rule = e.scatter.as_mut().unwrap();
        rule.radius = 5.;
        rule.seed = 197 * id;
        rule.biome = 7;
        rule.density = density;
        scene.entities.push(e);
    }
    // Footprint, crown density, scale, rooting and draw range are
    // independent. Fine litter only needs to exist near an observer.
    for (id, template, label, mask, density, size, spacing, reach, bias, cast) in [
        (720, 710, "Ravine firs", 29, 0.014, [0.44, 1.14], 2.96, 133., 0.106, true),
        (721, 713, "Ridgeline firs", 29, 0.013, [0.47, 1.24], 3.97, 140., 0.087, false),
        (722, 710, "Young firs", 29, 0.025, [0.083, 0.36], 1.72, 59., 0.18, true),
        (723, 712, "Hazel thickets", 27, 0.103, [0.81, 2.1], 0.81, 61., 0.186, true),
        (724, 17, "Broken rock faces", 28, 0.089, [0.63, 2.28], 1.23, 65., 0.345, true),
        (725, 623, "Talus fans", 28, 0.61, [0.16, 1.04], 0.53, 32., 0.34, true),
        (726, 16, "Nurse stumps", 26, 0.016, [0.73, 1.88], 1.48, 38., 0.27, true),
        (727, 15, "Fallen cedars", 26, 0.006, [0.57, 1.33], 3.2, 37., 0.27, true),
        (728, 23, "Broad fronds", 27, 1.52, [0.88, 2.61], 0.41, 26., 0.49, true),
        (729, 26, "Bank grass", 26, 3.35, [1.43, 3.97], 0.17, 22., 0.42, true),
        (730, 22, "New growth", 27, 1.54, [0.73, 2.64], 0.15, 15., 0.42, false),
        (731, 27, "Upland sorrel", 27, 4.79, [1.46, 4.41], 0., 12., 0.74, false),
        (732, 632, "Needle litter", 26, 1.83, [0.53, 1.62], 0., 10., 1.13, false),
        (733, 636, "Maple litter", 27, 1.73, [0.67, 1.36], 0., 14., 0.78, false),
        (734, 631, "Stone chips", 26, 0.96, [0.71, 2.42], 0., 13., 0.83, true),
        (735, 634, "Broken stems", 26, 0.31, [0.47, 1.25], 0., 13., 1.09, true),
    ] {
        let mut e = scene.get(template).unwrap().clone();
        e.id = id;
        e.name = label.into();
        e.body = None;
        e.transform = Transform::default();
        let m = e.mesh.as_mut().unwrap();
        m.lod_bias = bias;
        m.full_detail = 0.;
        m.cast_shadows = cast;
        let rule = e.scatter.as_mut().unwrap();
        rule.seed = 372539 + 907 * id;
        rule.elevation = Vec2::new(-500., 500.);
        rule.biome = mask;
        rule.influence = 1.;
        rule.invert = false;
        rule.inner = 0.;
        rule.radius = 94.;
        rule.distance = reach;
        rule.taper = if reach > 100. { 0.12 } else { 0.245 };
        rule.density = density;
        rule.scale = size.into();
        rule.spacing = spacing;
        rule.clumping = 0.24;
        rule.growth = 0.26;
        rule.avoid_path = 0.;
        rule.tint_variance = 0.28;
        rule.ground_tint = 0.17;
        rule.keep_in.clear();
        if matches!(id, 720..=722) {
            rule.slope = 48.;
            rule.offset = -0.176;
            rule.align = 0.11;
        }
        if id == 723 {
            m.surface.tint = Vec3::new(0.73, 0.83, 0.52);
        }
        if id == 724 {
            m.surface.tint = Vec3::new(0.57, 0.63, 0.54);
            rule.offset = -0.34;
            rule.align = 0.54;
        }
        if id == 725 {
            m.surface.tint = Vec3::new(0.61, 0.64, 0.53);
            rule.offset = -0.091;
        }
        if id == 728 {
            rule.influence = 1.33;
            m.surface.tint = Vec3::new(0.83, 0.94, 0.46);
        }
        if id == 729 {
            rule.clumping = 0.58;
            m.surface.tint = Vec3::new(0.76, 0.86, 0.42);
        }
        scene.entities.push(e);
    }
    Ok(())
}
