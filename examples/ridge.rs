//! Rebuild the old-growth forest and its playable survey route.
#[path = "ridge/forest.rs"]
mod forest;
use anyhow::Result;
use dreamlight::{geometry::BUILTINS, scene::*, terrain::Field};
use glam::{Vec2, Vec3};
use std::path::PathBuf;
fn source(name: &str) -> String {
    if BUILTINS.contains(&name) || name.contains('.') {
        name.into()
    } else {
        format!("assets/models/{name}/{name}.gltf")
    }
}
fn layer(name: &str) -> String {
    if name == "Alluvium" {
        return "assets/surfaces/Alluvium.dlgraph".into();
    }
    format!("assets/materials/{name}")
}
fn main() -> Result<()> {
    let path =
        PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "projects/Stillwater/Canopy.dream".into()));
    let terrain = Terrain {
        shape: Landform::Spur,
        seed: 195,
        size: 132.,
        resolution: 512,
        amplitude: 18.,
        relief: 0.05,
        layers: ["forest_leaves_04", "red_dirt_mud_01", "brown_mud_leaves_01", "Alluvium"].map(layer),
        tint: Vec3::new(0.913, 0.539, 0.327),
        tile_size: [1.19, 1.78, 1.22, 1.42],
        detail: GroundDetail {
            geometry: true,
            rounding: 0.976,
            transition: 0.777,
            banks: BankProjection { layer: 4, strength: 0.704, slope: 41., scale: 0.64 },
            micro: GrainScan {
                material: layer("brown_mud_dry"),
                size: 0.579,
                coverage: [0.34, 0.93, 0.9, 0.55],
            },
            grain: 0.84,
            shade: 0.72,
            clod_size: 0.127,
            clods: [0.029, 0.021, 0.031, 0.041],
            neutral: [0.49, 0.45, 0.276, 0.423],
            height: [1., 0.64, 0.58, 0.56],
            normal: [0.86, 0.86, 0.86, 0.77],
            exposure: [0.61, 0.79, 0.79, 0.498],
            ..Default::default()
        },
        ..Default::default()
    };
    let field = Field::load(&terrain, path.parent().unwrap())?;
    let soil = SoilResponse {
        footsteps: true,
        stride: 1.19,
        length: 0.292,
        volume: 0.363,
        splashes: (1..=5).map(|take| format!("assets/sounds/tracks/pool_{take}.wav")).collect(),
        layers: [("duff", 0.013), ("soil", 0.0085), ("loam", 0.019), ("shale", 0.0048)].map(|(kind, sink)| {
            SoilLayer {
                sink,
                clips: (1..=5).map(|take| format!("assets/sounds/tracks/{kind}_{take}.wav")).collect(),
            }
        }),
    };
    let at = |x, z| Vec3::new(x, field.height(Vec2::new(x, z)), z);
    let mut scene = Scene {
        name: "Canopy".into(),
        terrain: Some(terrain),
        soil,
        environment: Environment {
            sky: "assets/sky/rocky_ridge_puresky.hdr".into(),
            sun_azimuth: 56.74,
            sun_altitude: 40.68,
            sun_radius: 0.37,
            sun_color: Vec3::new(1., 0.859, 0.697),
            sun_strength: 36.6,
            sky_light: 0.526,
            sky_brightness: 1.2,
            air: Air {
                enabled: true,
                detail: 0.36,
                scale: 8.75,
                lights: 0.65,
                range: 104.,
                ..Default::default()
            },
            fog_density: 0.0078,
            fog_falloff: 0.047,
            fog_color: Vec3::new(0.17, 0.20, 0.238),
            shafts: 0.414,
            fog_start: 6.3,
            anisotropy: 0.56,
            ground_color: Vec3::new(0.39, 0.31, 0.225),
            wind: 0.45,
            shadow_distance: 102.,
            ..Default::default()
        },
        post: Post {
            grade: ColorGrade {
                curves: [
                    vec![
                        Vec2::new(0., 0.010),
                        Vec2::new(0.098, 0.114),
                        Vec2::new(0.245, 0.235),
                        Vec2::new(0.5, 0.482),
                        Vec2::new(0.71, 0.691),
                        Vec2::new(0.88, 0.892),
                        Vec2::ONE,
                    ],
                    vec![Vec2::new(0., 0.011), Vec2::new(0.26, 0.272), Vec2::new(0.70, 0.707), Vec2::ONE],
                    vec![Vec2::new(0., 0.004), Vec2::new(0.26, 0.264), Vec2::new(0.7, 0.698), Vec2::ONE],
                    vec![
                        Vec2::ZERO,
                        Vec2::new(0.26, 0.242),
                        Vec2::new(0.65, 0.642),
                        Vec2::new(0.86, 0.858),
                        Vec2::ONE,
                    ],
                ],
                ..Default::default()
            },
            exposure: 0.74,
            local_exposure: LocalExposure {
                enabled: true,
                shadows: 1.31,
                highlights: 0.39,
                edges: 0.71,
                detail: 0.142,
            },
            contrast: 1.106,
            bloom: 0.043,
            temperature: 0.265,
            saturation: 0.91,
            ao: 1.12,
            contact_light: ContactLight { enabled: true, radius: 1.04, thickness: 0.119, strength: 1.28 },
            sharpness: 0.332,
            tonemap: Tone::Filmic,
            focus: 7.29,
            aperture: 1.57,
            vignette: 0.232,
            ..Default::default()
        },
        ..Default::default()
    };
    let shot = |x, z, h, yaw, pitch, roll, fov| Camera {
        position: at(x, z) + Vec3::Y * h,
        yaw,
        pitch,
        roll,
        fov,
        ..Default::default()
    };
    scene.camera = Camera {
        position: Vec3::new(0.145, 1.103, -0.385),
        yaw: -1.5,
        pitch: 12.55,
        roll: 7.99,
        fov: 55.,
        ..Default::default()
    };
    scene.spawn = shot(0., 0., 1.62, 0., 6., 0., 65.);
    scene.spawn.lens = Some(Lens { focus: 5.42, aperture: 0.336 });
    for (id, name) in [
        (1, "The giants"),
        (2, "Understory"),
        (3, "New growth"),
        (4, "Forest floor"),
        (5, "Crown survey"),
        (6, "Weather"),
    ] {
        scene.entities.push(Entity::new(id, name, Vec3::ZERO));
    }
    // The canopy is composed by hand. The ground cover below is generated from distribution rules.
    // Tree parameters are stable id, X, Z, variety, uniform scale, heading and lean.
    let mut plant = |id: Id, key: &str, x: f32, z: f32, part: i32, scale: f32, yaw: f32, lean: f32| {
        let (label, group, offset, tint) = match key {
            "redwood" => ("Sequoia", 1, -0.18, [0.71, 0.61, 0.46]),
            "snag" => ("Snag", 1, -0.105, [0.67, 0.49, 0.31]),
            "noble_fir" => ("Silver fir", 2, -0.1, [0.95, 0.89, 0.67]),
            "hazel_tree" => ("Hazel", 2, -0.087, [0.96, 1.03, 0.66]),
            "fern_02" => ("Sword fern", 3, -0.041, [0.96, 1., 0.52]),
            "nettle_plant" => ("Nettle", 3, -0.018, [1.20, 1.09, 0.56]),
            _ => ("Trail edge", 3, -0.035, [1., 1.01, 0.56]),
        };
        let mut e =
            Entity::new(id, format!("{label} {id:03}"), at(x, z) + Vec3::Y * offset).with_mesh(source(key));
        e.parent = group;
        e.transform.scale = Vec3::splat(scale);
        e.transform.rotation = Vec3::new(0., yaw, lean);
        let m = e.mesh.as_mut().unwrap();
        m.part = part;
        m.surface.tint = match id {
            109 => Vec3::new(1.24, 1.01, 0.85),
            132 => Vec3::new(1.24, 0.88, 0.62),
            133 => Vec3::new(1.21, 0.94, 0.68),
            200 => Vec3::new(0.475, 0.50, 0.205),
            201 => Vec3::new(0.465, 0.437, 0.195),
            204 => Vec3::new(0.43, 0.46, 0.255),
            _ => tint.into(),
        };
        if key == "redwood" {
            m.surface.normal = 1.15;
        }
        if group == 3 {
            m.surface.transmission = 0.68;
            m.surface.wind = 0.23;
        }
        m.cast_shadows = !matches!(id, 299 | 303);
        scene.entities.push(e);
    };
    plant(100, "redwood", -5.38, -8.47, 0, 0.9, 18., -5.);
    plant(101, "redwood", -9.6, -10., 2, 1.15, 143., -6.);
    plant(102, "redwood", -8.1, -16.8, 1, 1.66, 212., -3.);
    plant(103, "redwood", -15.6, -14., 2, 1.8, 63., 1.);
    plant(104, "redwood", -6.5, -24., 0, 0.73, 172., -4.);
    plant(105, "redwood", -0.55, -25., 1, 1.25, 166., -4.);
    plant(106, "redwood", -1.44, -16.81, 3, 0.425, 137., -2.7);
    plant(107, "redwood", 2.26, -23.71, 0, 0.36, 195., -2.);
    plant(108, "redwood", 13.89, -10.67, 2, 0.83, 59., 2.2);
    plant(109, "redwood", 6.33, -14.83, 1, 0.501, 101., 3.7);
    plant(110, "redwood", 9.69, -12.79, 0, 0.8, 168., 1.);
    plant(111, "redwood", 8.76, -7.24, 3, 0.49, 216., 3.);
    plant(112, "redwood", -5.2, 4.5, 2, 0.71, 113., 2.);
    plant(113, "redwood", 8.5, 6., 1, 1.26, 34., -2.);
    plant(130, "snag", -3.4, -15.3, 0, 1.45, 94., -7.);
    plant(132, "snag", 5.82, -9.35, 3, 0.91, 246., 1.7);
    plant(133, "snag", 6.87, -10.57, 1, 0.83, 147., -1.5);
    plant(134, "snag", 5.96, -6.7, 0, 0.71, 238., 2.3);
    plant(135, "snag", -3.04, -2.435, 1, 0.91, 254., -10.2);
    plant(136, "snag", -8., -4., 3, 1.2, 352., 13.);
    plant(137, "snag", 10.5, -27.6, 2, 1.07, 203., 1.);
    plant(138, "snag", -9.6, -22.91, 2, 1.41, 129., -11.);
    plant(150, "noble_fir", -5.21, -13.49, 0, 1.02, 236., -6.4);
    plant(151, "noble_fir", -7.41, -6.39, 2, 1.12, 12., -11.);
    plant(152, "noble_fir", -3.57, -17.15, 2, 0.9, 176., -7.1);
    plant(153, "noble_fir", -10.02, -19.82, 2, 1.23, 21., 0.);
    plant(154, "noble_fir", 1.28, -17.57, 0, 1.18, 76., -3.9);
    plant(155, "noble_fir", 3.62, -22.3, 1, 1.14, 61., 2.1);
    plant(156, "noble_fir", 15.9, -8.83, 2, 0.92, 77., 4.);
    plant(157, "noble_fir", 15.34, -29.23, 0, 0.87, 8., 3.);
    plant(158, "noble_fir", 17.66, -44.83, 0, 1.39, 58., 1.);
    plant(159, "noble_fir", 13.3, -3.8, 0, 1.62, 246., -5.);
    plant(160, "noble_fir", -2.66, 4., 1, 1.32, 105., -1.);
    plant(161, "noble_fir", 3.82, 1.23, 2, 1.12, 44., -9.);
    plant(170, "hazel_tree", -4.19, -6.7, -1, 1.1, 348., -9.);
    plant(171, "hazel_tree", -3.12, -12.8, -1, 0.96, 187., -2.);
    plant(172, "hazel_tree", -8.05, -13.84, -1, 1.79, 196., 2.);
    plant(173, "hazel_tree", 5.59, -8.29, -1, 0.69, 187., -5.);
    plant(174, "hazel_tree", 7.38, -13.57, -1, 0.96, 144., 1.);
    plant(175, "hazel_tree", -4., -3.8, -1, 1.21, 166., -13.8);
    plant(176, "hazel_tree", 0.08, -19.9, -1, 1.3, 83., -3.);
    plant(177, "hazel_tree", 11.2, -7.6, -1, 1.68, 62., -1.);
    plant(200, "fern_02", -0.593, -0.36, 1, 1.49, 56., -8.);
    plant(201, "fern_02", -1.04, -1.25, 0, 1.66, 53., -7.);
    plant(202, "fern_02", 0.94, -2.8, 2, 1.74, 51., -4.);
    plant(203, "fern_02", 1.75, -3.2, 1, 1.98, 263., -4.);
    plant(204, "shrub_02", -1.142, -1.31, 0, 1., 10., -8.);
    plant(205, "shrub_03", 0.364, -0.25, 1, 2.26, 64., -3.);
    plant(206, "shrub_02", -2.82, -8.85, 1, 1.36, 153., -4.);
    plant(207, "shrub_02", 4.94, -8.36, 3, 1.17, 186., -4.);
    plant(260, "shrub_02", -2.73, -5.82, 1, 1.57, 180., -3.);
    plant(261, "shrub_02", 4.27, -8.27, 2, 1.23, 225., 3.);
    plant(262, "shrub_02", -0.87, -11.53, 0, 1.02, 55., -3.);
    plant(263, "noble_fir", -8.5, -21.86, 1, 1.16, 155., -4.);
    plant(264, "noble_fir", 16.33, -26.36, 1, 1.3, 76., -4.);
    plant(265, "hazel_tree", 8.14, -11.23, 0, 1.71, 133., 4.);
    plant(266, "shrub_03", 0.73, -0.75, 3, 1.78, 141., 0.);
    plant(270, "nettle_plant", -0.313, -0.34, 1, 4.11, 7., 0.);
    plant(271, "nettle_plant", -0.4, -0.38, 2, 3.37, 143., 0.);
    plant(272, "nettle_plant", 0.72, -0.83, 3, 2.97, 186., 0.);
    plant(280, "fern_02", -2.1, -6.94, 1, 1.92, 162., 0.);
    plant(281, "fern_02", -2.45, -5.45, 0, 1.81, 233., 0.);
    plant(282, "fern_02", -2.15, -6.41, 3, 1.57, 243., 0.);
    plant(283, "fern_02", 1.01, -5.22, 3, 1.97, 222., 0.);
    plant(284, "fern_02", 1.51, -5.64, 1, 2.13, 26., 0.);
    plant(285, "fern_02", 0.59, -5.83, 2, 1.55, 74., 0.);
    plant(286, "fern_02", 0.86, -4., 0, 1.67, 102., 0.);
    plant(287, "shrub_02", -2.87, -6.12, 0, 1.41, 158., 0.);
    plant(289, "hazel_tree", 6.32, -8.48, 0, 1.61, 36., 3.2);
    plant(290, "hazel_tree", -0.56, -20.8, 0, 1.1, 174., -5.);
    plant(294, "noble_fir", 23.26, -39.1, 0, 1.68, 11., 1.);
    plant(295, "hazel_tree", 9.67, -15.08, 0, 1.26, 153., -4.);
    plant(296, "shrub_02", -2.67, -7.88, 3, 1.51, 42., 0.);
    plant(297, "shrub_03", 0.53, -0.46, 2, 1.42, 67., 1.8);
    plant(298, "hazel_tree", -4.3, -5.6, 0, 1.46, 73., -7.);
    plant(299, "noble_fir", 14.9, -31.7, 1, 2.56, 11., 1.);
    plant(303, "noble_fir", 15.71, -12.36, 2, 1.61, 46., 1.);
    let populate = |id,
                    parent,
                    name: &str,
                    key: &str,
                    count,
                    radius,
                    inner,
                    min,
                    max,
                    variants,
                    distance,
                    spacing,
                    avoid_path,
                    align,
                    offset,
                    clumping| {
        let mut e = Entity::new(id, name, Vec3::new(0., 0., -6.4)).with_mesh(source(key));
        e.parent = parent;
        e.scatter = Some(Scatter {
            seed: id * 61 + 555,
            count,
            radius,
            inner,
            scale: Vec2::new(min, max),
            variants,
            distance,
            spacing,
            avoid_path,
            align,
            offset,
            clumping,
            tint_variance: 0.19,
            slope: 62.,
            ..Default::default()
        });
        e
    };
    for mut e in [
        populate(10, 1, "Treetops", "redwood", 104, 68., 27., 0.38, 1.2, 4, 116., 4.5, 2.2, 0.115, -0.17, 0.18),
        populate(
            11,
            1,
            "High firs",
            "noble_fir",
            82,
            63.,
            22.,
            0.88,
            1.86,
            3,
            95.,
            2.95,
            2.,
            0.12,
            -0.07,
            0.56,
        ),
        populate(
            12,
            1,
            "Standing deadwood",
            "snag",
            158,
            63.,
            18.9,
            0.6,
            1.72,
            4,
            89.,
            1.86,
            1.84,
            0.2,
            -0.1,
            0.26,
        ),
        populate(
            13,
            2,
            "Younger firs",
            "noble_fir",
            42,
            36.,
            14.,
            0.31,
            0.78,
            3,
            60.,
            1.85,
            1.41,
            0.26,
            -0.06,
            0.54,
        ),
        populate(
            14,
            2,
            "Corylus",
            "hazel_tree",
            22,
            30.,
            12.,
            0.74,
            1.52,
            1,
            48.,
            2.61,
            1.62,
            0.18,
            -0.106,
            0.56,
        ),
        populate(
            15,
            2,
            "Windfalls",
            "dead_tree_trunk_02",
            15,
            35.,
            7.,
            0.54,
            1.09,
            1,
            62.,
            2.69,
            2.52,
            0.77,
            0.094,
            0.4,
        ),
        populate(
            16,
            2,
            "Stumps",
            "tree_stump_01",
            23,
            33.,
            3.53,
            0.66,
            1.25,
            1,
            57.,
            2.,
            1.42,
            0.27,
            -0.13,
            0.4,
        ),
        populate(
            17,
            2,
            "Mossy boulders",
            "rock_moss_set_01",
            86,
            32.,
            4.,
            0.22,
            0.86,
            6,
            54.,
            1.29,
            1.82,
            0.55,
            -0.12,
            0.56,
        ),
    ] {
        let m = e.mesh.as_mut().unwrap();
        m.surface.tint = Vec3::new(0.72, 0.70, 0.55);
        if e.id < 13 {
            m.cast_shadows = false;
        }
        m.full_detail = match e.id {
            10 => 22.5,
            11 => 23.5,
            12 => 19.,
            13 => 18.5,
            14 => 16.,
            _ => 0.,
        };
        if e.id == 10 {
            m.surface.tint = Vec3::new(0.46, 0.4, 0.32);
        }
        scene.entities.push(e);
    }
    for mut e in [
        populate(
            21,
            3,
            "Vine maple",
            "shrub_02",
            125,
            26.,
            3.02,
            0.5,
            1.42,
            4,
            42.,
            1.22,
            1.88,
            0.28,
            -0.056,
            0.56,
        ),
        populate(
            22,
            3,
            "Seedlings",
            "shrub_03",
            365,
            21.,
            0.33,
            0.55,
            1.64,
            4,
            30.,
            0.37,
            1.1,
            0.45,
            -0.026,
            0.66,
        ),
        populate(
            23,
            3,
            "Sword ferns",
            "fern_02",
            1722,
            29.,
            0.,
            0.8,
            2.03,
            4,
            46.,
            0.41,
            1.04,
            0.38,
            -0.048,
            0.64,
        ),
        populate(
            24,
            3,
            "Dwarf ferns",
            "fern_02",
            620,
            16.,
            0.,
            0.41,
            1.2,
            4,
            23.,
            0.25,
            0.86,
            0.66,
            -0.031,
            0.74,
        ),
        populate(
            25,
            3,
            "Nettle beds",
            "nettle_plant",
            338,
            16.,
            0.,
            0.8,
            2.28,
            6,
            24.,
            0.16,
            0.71,
            0.74,
            -0.008,
            0.72,
        ),
        populate(
            26,
            3,
            "Sedge",
            "grass_medium_01",
            1380,
            15.,
            0.,
            0.69,
            2.3,
            17,
            21.,
            0.12,
            0.75,
            0.67,
            -0.012,
            0.77,
        ),
        populate(
            27,
            3,
            "Wood sorrel",
            "shrub_sorrel_01",
            2900,
            12.,
            0.,
            0.8,
            2.82,
            11,
            15.,
            0.063,
            0.63,
            0.92,
            -0.006,
            0.72,
        ),
    ] {
        let m = &mut e.mesh.as_mut().unwrap().surface;
        m.tint = match e.id {
            23 | 24 => Vec3::new(0.98, 1.04, 0.48),
            26 => Vec3::new(0.73, 0.71, 0.48),
            _ => Vec3::new(0.95, 0.99, 0.54),
        };
        m.wind = if e.id == 21 { 0.33 } else { 0.16 };
        m.transmission = 0.67;
        if e.id == 23 || e.id == 24 {
            m.cutoff = 0.41;
        }
        scene.entities.push(e);
    }
    for mut e in [
        populate(
            30,
            4,
            "Litter",
            "dry_branches_medium_01",
            177,
            17.,
            0.,
            0.36,
            1.58,
            3,
            26.,
            0.33,
            0.22,
            1.,
            0.014,
            0.41,
        ),
        populate(
            31,
            4,
            "Tangles",
            "root_cluster_02",
            23,
            12.,
            0.,
            0.66,
            1.62,
            8,
            16.,
            0.91,
            0.23,
            0.99,
            -0.022,
            0.4,
        ),
        populate(32, 4, "Roots", "pine_roots", 9, 13., 0., 0.65, 1.33, 2, 24., 1.69, 0.69, 0.94, -0.023, 0.32),
        populate(33, 4, "Stones", "rock_09", 273, 12., 0., 0.21, 1.88, 1, 16., 0.18, 0.17, 0.94, -0.008, 0.64),
    ] {
        e.mesh.as_mut().unwrap().surface.tint = Vec3::new(0.64, 0.53, 0.41);
        scene.entities.push(e);
    }
    for (id, key, name) in [
        (300, "cable_car", "Car 07"),
        (301, "tram_station", "West anchorage"),
        (302, "tram_span", "Ridge cables"),
        (305, "tram_receiver", "North ridge receiver"),
    ] {
        let mut e = Entity::new(id, name, Vec3::new(5.58, 3.17, -18.92))
            .with_mesh(format!("assets/instruments/{key}.glb"));
        e.parent = 5;
        e.transform.rotation.y = 9.;
        e.transform.scale = Vec3::splat(1.02);
        let mesh = e.mesh.as_mut().unwrap();
        mesh.surface.weathering = 0.91;
        if id == 300 {
            let (_, glass) = mesh.edit_binding("Insulated glass");
            glass.coverage = Coverage::Glass;
            glass.opacity = 0.38;
            glass.weathering = 0.38;
        }
        if id == 301 {
            let (_, boards) = mesh.edit_binding("Timber");
            boards.maps = layer("weathered_brown_planks");
            boards.tint = Vec3::new(1.45, 1.51, 1.51);
            boards.normal = 1.25;
            boards.weathering = 0.12;
            mesh.full_detail = 23.;
        }
        if id == 305 {
            e.transform.position = e.transform.matrix().transform_point3(Vec3::new(45.54, 8.808, 0.));
            mesh.surface.weathering = 0.82;
            mesh.full_detail = 33.;
        }
        scene.entities.push(e);
    }
    let mut fill = Entity::new(400, "Station bounce", Vec3::new(4.45, 6.1, -14.6));
    fill.parent = 5;
    fill.light =
        Some(Light { range: 7., intensity: 17., color: Vec3::new(1., 0.82, 0.53), ..Default::default() });
    scene.entities.push(fill);
    // Tighter beds along the trail use the same scans as the larger hillsides.
    for (id, template, name, count, x, z, radius, low, high, spacing, path, lod, offset, clump) in [
        (450, 27, "Sorrel along the cut", 5200, 0., -5.6, 6.7, 1.53, 4.53, 0.033, 0.65, 0.85, -0.005, 0.65),
        (451, 25, "Young nettles", 185, -0.6, -4.3, 4.68, 0.7, 1.86, 0.086, 0.72, 0.65, -0.016, 0.54),
        (452, 24, "Low fronds", 183, 0.8, -6.21, 6.66, 0.71, 1.52, 0.29, 0.84, 1., -0.015, 0.54),
        (453, 31, "Exposed fine roots", 16, -0.04, -6.61, 5.4, 0.72, 1.57, 0.45, 0.42, 0.84, -0.034, 0.54),
        (454, 30, "Fallen twigs", 64, -0.26, -5.25, 4.91, 0.22, 0.82, 0.12, 0.1, 0.6, 0.009, 0.54),
        (455, 22, "New shoots", 46, 0.3, -6.61, 5.1, 0.63, 1.37, 0.12, 0.982, 0.8, -0.025, 0.54),
        (456, 33, "Gravel", 141, -0.08, -4.62, 4.4, 0.31, 1.43, 0.1, 0.03, 0.52, 0.002, 0.54),
        (457, 26, "Trail grass", 146, 0.33, -4.53, 4.64, 0.66, 1.53, 0.12, 0.64, 0.87, -0.015, 0.54),
        (458, 24, "Station ferns", 291, 2.4, -15., 7.65, 0.88, 2.26, 0.28, 1.02, 0.82, -0.047, 0.55),
        (459, 27, "Station sorrel", 1615, 2.7, -15.3, 7.65, 1.44, 4.3, 0.055, 0.73, 0.58, -0.008, 0.67),
        (460, 26, "Station grass", 370, 3.11, -15.1, 8.2, 0.66, 2.18, 0.12, 0.86, 0.62, -0.012, 0.64),
    ] {
        let mut e = scene.get(template).unwrap().clone();
        e.id = id;
        e.name = name.into();
        e.transform.position = Vec3::new(x, 0., z);
        let m = e.mesh.as_mut().unwrap();
        m.lod_bias = lod;
        m.surface.tint = match template {
            31 => Vec3::new(0.87, 0.64, 0.37),
            30 => Vec3::new(0.77, 0.61, 0.46),
            33 => Vec3::new(0.67, 0.63, 0.51),
            _ => Vec3::new(0.92, 1., 0.48),
        };
        let s = e.scatter.as_mut().unwrap();
        *s = Scatter {
            count,
            seed: id * 263,
            radius,
            inner: 0.,
            spacing,
            scale: Vec2::new(low, high),
            offset,
            align: 0.81,
            avoid_path: path,
            tint_variance: 0.21,
            clumping: clump,
            slope: 77.,
            ..s.clone()
        };
        scene.entities.push(e);
    }
    // Cool understory occupies the low ground. Tall trees give the
    // overhead route space. Smaller conifers can grow below the cabin.
    for (id, template, name, x, z, radius, spacing, density, scale, ceiling, mask, bias, tint, clumping) in [
        (
            710,
            11,
            "Ravine canopy",
            42.,
            -27.,
            25.5,
            2.25,
            0.106,
            [0.37, 0.935],
            500.,
            16,
            0.225,
            [0.6, 0.66, 0.376],
            0.32,
        ),
        (
            711,
            11,
            "Fir regrowth",
            30.,
            -23.,
            22.,
            1.36,
            0.24,
            [0.1, 0.248],
            -3.11,
            15,
            0.22,
            [0.707, 0.82, 0.427],
            0.28,
        ),
        (
            712,
            21,
            "Hillside scrub",
            29.5,
            -22.,
            21.,
            0.99,
            0.31,
            [0.78, 1.83],
            0.12,
            15,
            0.072,
            [0.66, 0.92, 0.43],
            0.46,
        ),
        (
            713,
            11,
            "East grove",
            53.,
            -24.,
            19.,
            2.91,
            0.057,
            [0.444, 1.02],
            500.,
            0,
            0.074,
            [0.646, 0.791, 0.438],
            0.28,
        ),
        (
            714,
            21,
            "Young alder",
            22.,
            -21.,
            16.2,
            0.92,
            0.44,
            [0.7, 1.46],
            0.63,
            15,
            0.093,
            [0.541, 0.79, 0.428],
            0.54,
        ),
    ] {
        let mut e = scene.get(template).unwrap().clone();
        e.id = id;
        e.name = name.into();
        e.transform.position = Vec3::new(x, 0., z);
        let mesh = e.mesh.as_mut().unwrap();
        if matches!(id, 710 | 711) {
            mesh.source = source("conifer");
        }
        mesh.surface.tint = Vec3::from(tint);
        mesh.lod_bias = bias;
        mesh.full_detail = 0.;
        mesh.cast_shadows = id != 713;
        let s = e.scatter.as_mut().unwrap();
        *s = Scatter {
            seed: id * 137 + 513,
            density,
            count: 270,
            inner: 0.,
            radius,
            spacing,
            scale: Vec2::from(scale),
            elevation: Vec2::new(-500., ceiling),
            distance: 93.,
            clumping,
            biome: mask,
            offset: -0.085,
            slope: 73.,
            align: 0.07,
            avoid_path: 0.,
            ..s.clone()
        };
        scene.entities.push(e);
    }
    // Collision proxies follow the trunks, not the broad foliage bounds.
    for e in &mut scene.entities {
        let Some(mesh) = &e.mesh else { continue };
        let radius = match mesh.source.as_str() {
            "redwood" => {
                if e.scatter.is_some() {
                    1.32
                } else {
                    let mut r = dreamlight::terrain::Rng(8577 + mesh.part as u32 * 625);
                    r.range(34., 52.);
                    r.range(1.06, 1.91) * 1.017
                }
            }
            "snag" => 0.213,
            "conifer" => 0.48,
            k if k.contains("noble_fir") => 0.18,
            k if k.contains("hazel_tree") => 0.091,
            _ => continue,
        };
        let height = if mesh.source == "redwood" { 16. } else { 5.1 };
        e.body = Some(Body {
            shape: Collider::Capsule,
            extents: Vec3::new(radius, height, radius),
            offset: Vec3::Y * (height - radius),
            ..Default::default()
        });
    }
    let cabin = scene.get_mut(300).unwrap();
    cabin.body = Some(Body {
        motion: MotionType::Kinematic,
        offset: Vec3::Y * 2.18,
        extents: Vec3::new(1.435, 1.195, 1.042),
        ..Default::default()
    });
    cabin.sound = Some(Sound {
        clip: "assets/sounds/traction.ogg".into(),
        radius: 38.,
        gain: 1.29,
        ..Default::default()
    });
    let carriage = cabin.transform.clone();
    let dock = scene.get_mut(301).unwrap();
    dock.body =
        Some(Body { offset: Vec3::Y * 0.496, extents: Vec3::new(1.31, 0.31, 0.894), ..Default::default() });
    let mut mast = Entity::new(304, "Anchor collider", Vec3::new(-1.946, 2.1, 0.));
    mast.parent = 301;
    mast.body = Some(Body { extents: Vec3::new(0.238, 2.66, 0.693), ..Default::default() });
    scene.entities.push(mast);
    let mut ambience = Entity::new(401, "Crown wind", Vec3::ZERO);
    ambience.parent = 6;
    ambience.sound = Some(Sound {
        clip: "assets/sounds/canopy_wind.ogg".into(),
        gain: 1.18,
        bus: Bus::Ambience,
        looping: true,
        autoplay: true,
        spatial: false,
        ..Default::default()
    });
    scene.entities.push(ambience);
    for (id, x, z, radius) in [(402, -1.5, -7., 4.8), (403, 3.6, -15.8, 6.2), (404, 4.9, -3., 6.)] {
        let mut pollen = Entity::new(id, "Airborne pollen", at(x, z) + Vec3::Y * 2.27);
        pollen.parent = 6;
        pollen.emitter = Some(Emitter {
            effect: Effect::Motes,
            impacts: None,
            rate: 18.,
            color: Vec3::new(1., 0.85, 0.56),
            radius,
            speed: 0.08,
            spread: 0.46,
            life: 6.5,
            size: 0.008,
            strength: 1.32,
            gravity: -0.016,
            enabled: true,
        });
        scene.entities.push(pollen);
    }
    scene.player = Controller {
        allow_flight: false,
        area: Some(PlayArea {
            radius: 2.80,
            path: [
                [0.45, 0.32],
                [-0.56, -4.45],
                [-0.88, -8.1],
                [-0.57, -11.8],
                [0.1, -14.45],
                [1.28, -16.19],
                [1.86, -16.98],
            ]
            .map(Vec2::from)
            .to_vec(),
        }),
        completion: "Link restored".into(),
        guide_goals: true,
        menu: Some(MainMenu {
            heading: "Canopy".into(),
            location: "Stillwater  /  Station 07".into(),
            entries: vec![
                MenuEntry {
                    title: "Walk the ridge".into(),
                    yaw: -5.,
                    description: "Connect three relays to dispatch the cable car.".into(),
                    ..Default::default()
                },
                MenuEntry {
                    title: "Pilot Sedge".into(),
                    description: "Take the survey rig through three ground loops.".into(),
                    file: "Sedge.dream".into(),
                    pose: 5.22,
                    yaw: -16.,
                    ..Default::default()
                },
                MenuEntry {
                    title: "Night shift".into(),
                    description: "Follow the lamps on Sedge’s dusk survey.".into(),
                    file: "Sedge.dream".into(),
                    lighting: "assets/lighting/BlueHour.dlenv".into(),
                    pose: 4.89,
                    yaw: -17.,
                },
            ],
        }),
        speed: 3.7,
        autofocus: 12.5,
        reach: 4.8,
        goal: 3,
        objective: "Bring the relays online".into(),
        ..Default::default()
    };
    let receiver = dreamlight::assets::load(path.parent().unwrap(), "assets/instruments/field_receiver.glb")?;
    let mount = dreamlight::supports::Mount {
        tilt: 42.,
        retract: 0.246,
        extend: 0.204,
        ..dreamlight::supports::Mount::detect(&receiver)?
    };
    for (i, (x, z, angle, name)) in [
        (-2.32, -4.48, 27., "Connect lower relay"),
        (0.74, -10.12, -17., "Connect ridge relay"),
        (2.65, -17.71, -42., "Connect station relay"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 500 + i as u32;
        let mut relay = Entity::new(id, name, at(x, z) - Vec3::Y * 0.036)
            .with_mesh("assets/instruments/field_receiver.glb");
        relay.parent = 5;
        relay.mount = Some(mount.clone());
        relay.transform.rotation.y = angle;
        relay.transform.scale = Vec3::splat(0.76);
        relay.mesh.as_mut().unwrap().surface.weathering = 0.79;
        relay.body =
            Some(Body { extents: Vec3::new(0.29, 0.93, 0.29), offset: Vec3::Y * 0.96, ..Default::default() });
        let mut lit = Entity::new(id + 10, "Relay light", Vec3::Y * 1.61);
        lit.parent = id;
        lit.light =
            Some(Light { intensity: 1.3, range: 2.95, color: Vec3::new(0.07, 0.84, 1.), ..Default::default() });
        let mut status = Entity::new(id + 20, "Healthy", Vec3::Y * 1.59);
        status.parent = id;
        status.active = false;
        status.light = Some(Light {
            intensity: 0.93,
            range: 2.72,
            color: Vec3::new(0.32, 1., 0.33),
            ..Default::default()
        });
        relay.rules = vec![
            Rule { action: Action::Score, once: true, text: "Signal acquired".into(), ..Default::default() },
            Rule { action: Action::Disable, target: lit.id, once: true, ..Default::default() },
            Rule { action: Action::Enable, target: status.id, once: true, ..Default::default() },
        ];
        scene.entities.extend([relay, lit, status]);
    }
    let mut goal = Entity::new(530, "Release car", Vec3::ZERO);
    goal.parent = 5;
    for (target, action, text, delay, value) in
        [(300, Action::Sequence, "Departure", 0.1, 1.), (0, Action::Win, "Cable link restored", 8.15, 1.)]
    {
        goal.rules.push(Rule {
            when: Trigger::Goal,
            once: true,
            action,
            target,
            text: text.into(),
            delay,
            value,
            ..Default::default()
        });
    }
    scene.entities.push(goal);
    let walk = Sequence {
        name: "Ridge walk".into(),
        duration: 17.5,
        tracks: vec![Track {
            target: 0,
            keys: vec![
                Keyframe::camera(0., &scene.camera),
                Keyframe::camera(3., &shot(-0.17, -1.03, 1.27, 0.3, 10.8, 4.1, 54.)),
                Keyframe::camera(6.8, &shot(-0.35, -4.4, 1.66, 8.8, 6.4, 1.7, 59.)),
                Keyframe::camera(10.3, &shot(-0.85, -8.24, 1.65, 15.3, 5., 0., 57.)),
                Keyframe::camera(13.8, &shot(-0.24, -11.9, 1.81, 32., 5.3, -2., 55.)),
                Keyframe::camera(17.5, &shot(1.92, -15.4, 1.75, 44., 9., -1., 58.)),
            ],
        }],
        ..Default::default()
    };
    let mut car_path = Track { target: 300, ..Default::default() };
    for (time, x, h, roll) in [
        (0., 0., 0., 0.),
        (1., 0., 0., 0.),
        (1.58, 0.09, 0., -0.37),
        (2.7, 1.3, 0., 0.15),
        (4.1, 4.94, 0.09, -0.6),
        (6.2, 11.58, 0.43, 0.43),
        (8., 17.88, 1., 0.),
    ] {
        let mut t = carriage.clone();
        t.position = carriage.matrix().transform_point3(Vec3::new(x, h, 0.));
        t.rotation.z = roll;
        car_path.keys.push(Keyframe { time, transform: t, ..Default::default() });
    }
    let departure = Sequence {
        name: "Departure".into(),
        subject: Some(CameraTarget {
            object: 300,
            point: Vec3::new(-0.83, 2.46, 0.235),
            aperture: 0.58,
            ..Default::default()
        }),
        duration: 8.,
        sounds: vec![SoundMarker { time: 0., source: 300 }],
        tracks: vec![
            car_path,
            Track {
                target: 0,
                keys: vec![
                    Keyframe::camera(0., &shot(2.53, -15.4, 1.78, 41., 8.9, 0., 58.)),
                    Keyframe::camera(2.15, &shot(2.81, -15.99, 1.71, 49., 8.6, -2.4, 51.)),
                    Keyframe::camera(4.1, &shot(3.76, -16.34, 2.32, 62., 4.1, -1.4, 58.)),
                    Keyframe::camera(6.1, &shot(4.19, -16.64, 2.15, 68., 4., 0., 68.)),
                    Keyframe::camera(8., &shot(4.27, -16.94, 1.67, 72., 5., 0., 65.)),
                ],
            },
        ],
        ..Default::default()
    };
    // A camera move at boot height, with focus in metres and independent
    // aperture keys to follow the parallax of the litter and trail banks.
    let mut study = Track::default();
    for (time, x, y, z, yaw, pitch, roll, fov, focus, aperture) in [
        (0., -0.06, 2.44, -3.95, -13., -29., -3., 53., 2.36, 0.42),
        (2.2, -0.33, 2.135, -4.47, -12., -24., 0., 54., 1.61, 0.34),
        (4., -0.49, 1.824, -5.26, -15., -21., 0., 50., 1.21, 0.24),
        (5.9, -0.62, 1.685, -5.84, -12., -16., 0., 50., 0.92, 0.19),
        (7.6, -0.77, 1.917, -6.38, -4., -23., 0., 49., 1.2, 0.24),
        (10., -0.941, 2.846, -7.14, 4., -43., -3., 55., 1.62, 0.35),
    ] {
        let cam = Camera {
            position: Vec3::new(x, y, z),
            yaw,
            pitch,
            roll,
            fov,
            lens: Some(Lens { focus, aperture }),
            ..Default::default()
        };
        study.insert(Keyframe::camera(time, &cam));
    }
    let floor =
        Sequence { name: "Forest floor".into(), duration: 10., tracks: vec![study], ..Default::default() };
    scene.sequences.extend([walk, departure, floor]);
    // Authored habitats. The same values that transition the soil, darken
    // hollows and modulate relief also place clumps and individual plants.
    scene.terrain.as_mut().unwrap().biomes = vec![
        Biome {
            id: 1,
            name: "Trail tread".into(),
            domain: Domain::Trail,
            band: Vec2::new(0., 0.316),
            feather: 0.49,
            warp: 0.33,
            wavelength: 0.89,
            material: Some(1),
            coverage: 0.92,
            tint: Vec3::new(0.93, 0.86, 0.81),
            height: -0.021,
            wetness: 0.05,
            ..Default::default()
        },
        Biome {
            id: 2,
            name: "Needle banks".into(),
            domain: Domain::Trail,
            band: Vec2::new(0.38, 1.32),
            feather: 0.53,
            warp: 0.26,
            wavelength: 0.623,
            material: Some(0),
            coverage: 0.94,
            noise: 0.35,
            threshold: 0.435,
            seed: 287,
            tint: Vec3::new(0.79, 0.72, 0.58),
            height: 0.018,
            ..Default::default()
        },
        Biome {
            id: 3,
            name: "Fern colonies".into(),
            domain: Domain::Trail,
            band: Vec2::new(0., 0.67),
            feather: 0.39,
            outside: true,
            warp: 0.19,
            wavelength: 1.1,
            noise: 0.65,
            threshold: 0.47,
            contrast: 0.187,
            slope: Vec2::new(0., 49.),
            transition: 11.,
            material: Some(2),
            coverage: 0.78,
            seed: 3842,
            tint: Vec3::new(0.65, 0.8, 0.54),
            ..Default::default()
        },
        Biome {
            id: 4,
            name: "Root skirts".into(),
            anchor: 1,
            domain: Domain::Anchors,
            band: Vec2::new(0.23, 2.64),
            noise: 0.46,
            threshold: 0.395,
            feather: 1.24,
            warp: 0.71,
            seed: 5422,
            wavelength: 1.19,
            input: 3,
            material: Some(2),
            coverage: 0.79,
            wetness: 0.14,
            tint: Vec3::new(0.68, 0.72, 0.51),
            ..Default::default()
        },
        Biome {
            id: 5,
            name: "Damp hollows".into(),
            noise: 0.77,
            seed: 505,
            threshold: 0.43,
            wavelength: 0.86,
            curvature: 0.82,
            span: 0.78,
            material: Some(1),
            wetness: 0.315,
            coverage: 0.4,
            tint: Vec3::new(0.74, 0.78, 0.71),
            input: 3,
            ..Default::default()
        },
        Biome {
            id: 6,
            name: "Shale outcrops".into(),
            slope: Vec2::new(37., 90.),
            transition: 11.,
            noise: 0.62,
            material: Some(3),
            coverage: 0.804,
            tint: Vec3::new(0.97, 0.91, 0.81),
            seed: 91,
            ..Default::default()
        },
        Biome {
            id: 7,
            name: "Trestle access".into(),
            domain: Domain::Corridor,
            band: Vec2::new(0., 0.43),
            feather: 0.49,
            points: vec![
                Vec2::new(-0.08, -14.12),
                Vec2::new(1.33, -15.6),
                Vec2::new(2.86, -16.68),
                Vec2::new(4.28, -18.51),
            ],
            tint: Vec3::new(0.93, 0.84, 0.74),
            material: Some(1),
            clear: 0.96,
            warp: 0.14,
            wavelength: 0.75,
            ..Default::default()
        },
        Biome {
            id: 8,
            name: "Embedded shale".into(),
            domain: Domain::Trail,
            band: Vec2::new(0., 0.83),
            feather: 0.5,
            material: Some(3),
            coverage: 0.558,
            noise: 0.998,
            warp: 0.33,
            wavelength: 0.83,
            contrast: 0.162,
            threshold: 0.487,
            seed: 1276,
            tint: Vec3::new(0.84, 0.86, 0.91),
            ..Default::default()
        },
        Biome {
            id: 9,
            name: "Windfall".into(),
            domain: Domain::Trail,
            band: Vec2::new(0., 1.4),
            feather: 0.5,
            material: Some(0),
            coverage: 0.59,
            noise: 1.,
            warp: 0.33,
            wavelength: 0.71,
            contrast: 0.135,
            threshold: 0.474,
            seed: 4251,
            tint: Vec3::new(0.96, 0.94, 0.88),
            ..Default::default()
        },
        // Keep the cable run open only for tall plants. Ground cover and
        // low shrubs remain continuous across the valley below the wire.
        Biome {
            id: 10,
            name: "Cable clearance".into(),
            domain: Domain::Corridor,
            points: vec![Vec2::new(4.5, -18.74), Vec2::new(23.6, -21.78), Vec2::new(60., -27.54)],
            band: Vec2::new(0., 5.72),
            feather: 0.61,
            ..Default::default()
        },
        Biome {
            id: 11,
            name: "Worn terraces".into(),
            domain: Domain::Trail,
            band: Vec2::new(0., 1.28),
            feather: 0.51,
            relief: Relief::Terrace,
            height: 0.07,
            terrace: Terrace { interval: 0.258, riser: 0.278, warp: 0.175 },
            wavelength: 1.43,
            seed: 350,
            opacity: 0.682,
            slope: Vec2::new(1., 32.),
            transition: 9.,
            ..Default::default()
        },
        Biome {
            id: 12,
            name: "Seepage".into(),
            domain: Domain::Runoff,
            height: -0.028,
            drainage: Drainage { flow: Vec2::new(0.61, 1.87), travel: 3.8 },
            wetness: 0.182,
            tint: Vec3::new(0.705, 0.661, 0.632),
            material: Some(2),
            coverage: 0.42,
            input: 11,
            ..Default::default()
        },
        Biome {
            id: 13,
            name: "Exposed shoulders".into(),
            domain: Domain::Trail,
            band: Vec2::new(0.08, 0.98),
            feather: 0.49,
            warp: 0.33,
            wavelength: 1.06,
            curvature: -0.83,
            span: 0.55,
            slope: Vec2::new(16., 61.),
            transition: 12.,
            seed: 74,
            tint: Vec3::new(0.85, 0.81, 0.77),
            ..Default::default()
        },
        // Break up the windfall and shale only where traffic wears the
        // center of the original tread. The verges retain the full buildup.
        Biome {
            id: 14,
            name: "Stripped tread".into(),
            domain: Domain::Trail,
            input: 1,
            band: Vec2::new(0., 0.34),
            feather: 0.36,
            warp: 0.254,
            wavelength: 1.06,
            material: Some(1),
            coverage: 0.86,
            noise: 0.47,
            seed: 330,
            threshold: 0.46,
            ..Default::default()
        },
        Biome {
            id: 15,
            name: "Ravine floor".into(),
            domain: Domain::Trail,
            outside: true,
            band: Vec2::new(0., 3.9),
            feather: 1.4,
            elevation: Vec2::new(-500., 1.9),
            falloff: 3.1,
            material: Some(2),
            coverage: 0.69,
            tint: Vec3::new(0.401, 0.618, 0.323),
            wavelength: 3.8,
            seed: 192,
            ..Default::default()
        },
        Biome {
            id: 16,
            name: "Sheltered grove".into(),
            domain: Domain::Terrain,
            elevation: Vec2::new(-500., 0.5),
            falloff: 2.,
            wavelength: 5.,
            input: 10,
            combine: Combine::Subtract,
            noise: 0.38,
            threshold: 0.41,
            seed: 192,
            ..Default::default()
        },
        Biome {
            id: 17,
            name: "Trail wash".into(),
            domain: Domain::Trail,
            band: Vec2::new(0., 1.32),
            feather: 0.71,
            warp: 0.27,
            wavelength: 1.35,
            relief: Relief::Erode,
            erosion: Erosion {
                cycles: 13,
                rain_mm: 7.6,
                carry: 0.71,
                depth: 0.046,
                fill: 0.072,
                infiltration: 0.34,
                hardness: [0.26, 0.21, 0.24, 0.89],
            },
            ..Default::default()
        },
        Biome {
            id: 18,
            name: "Uncovered gravel".into(),
            domain: Domain::Scour,
            sediment: Vec2::new(0.0021, 0.023),
            material: Some(3),
            coverage: 0.3,
            tint: Vec3::new(1.11, 1.12, 1.04),
            wetness: -0.175,
            ..Default::default()
        },
        Biome {
            id: 19,
            name: "Silt fans".into(),
            domain: Domain::Deposits,
            sediment: Vec2::new(0.00125, 0.022),
            material: Some(1),
            coverage: 0.52,
            tint: Vec3::new(1.155, 1.102, 1.06),
            wetness: -0.16,
            ..Default::default()
        },
    ];
    // The outer distribution describes woodland structure. The ground layers
    // use jittered cells so that a single dab has only a local effect.
    for e in &mut scene.entities {
        if let Some(s) = &mut e.scatter {
            let (id, gain, growth) = match e.id {
                10..=14 => {
                    s.biome = 10;
                    s.invert = true;
                    continue;
                }
                23 | 24 | 452 | 458 => (3, 1.64, 0.24),
                25 | 27 | 451 | 459 => (3, 1.94, 0.34),
                26 | 457 | 460 => (3, 1.89, 0.46),
                31 | 32 => (4, 2.5, 0.),
                30 | 454 | 456 => (2, 2.21, 0.23),
                _ => continue,
            };
            s.biome = id;
            s.influence = gain;
            s.growth = growth;
            s.ground_tint = 0.19;
        }
    }
    for (id, habitat, name, key, radius, density, variants, scale, offset, align, distance, tint, cast) in [
        (
            610,
            1,
            "Loose gravel",
            "rock_09",
            17.,
            3.11,
            1,
            [0.08, 0.43],
            -0.0021,
            0.91,
            15.,
            [0.68, 0.57, 0.44],
            true,
        ),
        (
            611,
            1,
            "Bark fragments",
            "bark_chips",
            19.,
            3.11,
            4,
            [0.05, 0.58],
            -0.001,
            1.,
            16.,
            [0.53, 0.37, 0.27],
            true,
        ),
        (
            612,
            2,
            "Cedar litter",
            "bark_chips",
            22.,
            6.73,
            4,
            [0.08, 0.72],
            0.001,
            0.98,
            18.,
            [0.84, 0.59, 0.41],
            true,
        ),
        (
            613,
            2,
            "Germinating sorrel",
            "shrub_sorrel_01",
            19.,
            35.,
            11,
            [0.91, 2.85],
            -0.013,
            0.94,
            15.,
            [0.93, 0.84, 0.57],
            false,
        ),
        (
            614,
            2,
            "Verge moss",
            "moss_01",
            17.,
            237.,
            12,
            [0.71, 2.1],
            -0.002,
            0.97,
            12.,
            [0.84, 0.83, 0.52],
            false,
        ),
        (615, 3, "Bracken", "fern_02", 23., 0.82, 4, [0.99, 2.43], -0.041, 0.64, 33., [0.89, 0.86, 0.42], true),
        (
            616,
            3,
            "Woodruff",
            "celandine_01",
            19.,
            1.09,
            5,
            [0.69, 1.87],
            -0.016,
            0.7,
            21.,
            [0.83, 0.96, 0.52],
            true,
        ),
        (
            617,
            4,
            "Root buttress",
            "exposed_root",
            22.,
            0.17,
            1,
            [0.71, 1.21],
            -0.024,
            0.92,
            31.,
            [0.71, 0.54, 0.38],
            true,
        ),
        (
            618,
            4,
            "Cushion moss",
            "moss_01",
            18.,
            103.,
            12,
            [0.96, 3.42],
            -0.002,
            0.91,
            12.,
            [0.64, 0.74, 0.38],
            false,
        ),
        (
            619,
            4,
            "Fallen branches",
            "dry_branches_medium_01",
            23.,
            0.49,
            3,
            [0.66, 1.34],
            0.002,
            0.98,
            26.,
            [0.75, 0.52, 0.32],
            true,
        ),
        (
            620,
            5,
            "Periwinkle",
            "periwinkle_plant",
            19.,
            2.69,
            6,
            [0.69, 1.46],
            -0.007,
            0.75,
            25.,
            [0.72, 0.89, 0.49],
            true,
        ),
        (
            621,
            5,
            "Water sedge",
            "grass_medium_01",
            20.,
            4.21,
            17,
            [0.69, 2.17],
            -0.024,
            0.66,
            25.,
            [0.88, 0.81, 0.51],
            true,
        ),
        (
            622,
            5,
            "Forest sorrel",
            "shrub_sorrel_01",
            21.,
            24.,
            11,
            [1.91, 4.54],
            -0.009,
            0.81,
            20.,
            [0.83, 0.92, 0.56],
            true,
        ),
        (
            623,
            6,
            "Scree",
            "rock_moss_set_02",
            27.,
            0.46,
            7,
            [0.11, 0.78],
            -0.071,
            0.9,
            42.,
            [0.86, 0.82, 0.63],
            true,
        ),
        (
            624,
            7,
            "Dust and shingle",
            "bark_chips",
            20.,
            2.5,
            4,
            [0.28, 0.74],
            0.002,
            0.87,
            24.,
            [0.53, 0.37, 0.27],
            true,
        ),
    ] {
        let mut e = Entity::new(id, name, Vec3::new(0., 0., -8.9)).with_mesh(source(key));
        e.parent = 4;
        let m = e.mesh.as_mut().unwrap();
        m.lod_bias = if density > 8. { 0.91 } else { 0.74 };
        m.cast_shadows = cast;
        let leaf = matches!(id,613..=616|618|620..=622);
        m.surface = Surface {
            tint: tint.into(),
            transmission: if leaf { 0.63 } else { 0. },
            wind: if leaf { 0.11 } else { 0. },
            ..Default::default()
        };
        e.scatter = Some(Scatter {
            seed: id * 17193,
            biome: habitat,
            radius,
            density,
            variants,
            scale: scale.into(),
            offset,
            align,
            contact: match id {
                610 | 613 | 614 => Contact::Settle,
                611 | 612 | 619 | 624 => Contact::Drape,
                _ => Contact::Rigid,
            },
            distance,
            slope: 72.,
            growth: 0.36,
            ground_tint: 0.24,
            tint_variance: 0.26,
            ..Default::default()
        });
        scene.entities.push(e);
    }
    // Fine debris is grouped into local deposits, with the longest parts
    // retained in lower LODs. Drape follows the displaced height per vertex.
    for (id, habitat, name, key, density, scale, offset, distance, tint, cast) in [
        (630, 1, "Trail gravel", "gravel", 13.21, [0.48, 1.50], -0.0014, 12., [0.99, 0.95, 0.91], true),
        (631, 8, "Shale flakes", "gravel", 23.02, [0.4, 1.14], -0.0006, 9., [0.878, 0.838, 0.793], true),
        (632, 2, "Fallen needles", "pine_needles", 22.6, [0.52, 1.34], 0.00045, 11., [0.87, 0.88, 0.79], false),
        (633, 20, "Needle drifts", "pine_needles", 68.2, [0.51, 1.28], 0.0008, 10., [0.81, 0.79, 0.59], false),
        (634, 18, "Broken tips", "twigs", 1.93, [0.47, 1.1], 0.001, 15., [1.; 3], true),
        (635, 2, "Dry twigs", "twigs", 1.64, [0.5, 1.45], 0.001, 15., [1.; 3], true),
        (636, 9, "Dry leaves", "fallen_leaves", 2.02, [0.4, 1.19], 0.0014, 12., [0.76, 0.82, 0.69], true),
        (637, 21, "Hazel fall", "fallen_leaves", 15.6, [0.53, 1.29], 0.003, 13., [1.09, 0.92, 0.81], true),
        (638, 2, "Verge cones", "pine_cones", 1.91, [0.61, 1.1], -0.002, 12., [0.93, 0.89, 0.85], true),
        (639, 1, "Loose cones", "pine_cones", 0.37, [0.63, 1.22], -0.001, 12., [1.; 3], true),
        (640, 2, "Lateral roots", "surface_roots", 0.66, [0.76, 1.28], -0.011, 23., [0.77, 0.85, 0.72], true),
        (641, 1, "Worn roots", "surface_roots", 0.39, [0.62, 1.04], -0.013, 19., [0.92, 0.85, 0.79], true),
    ] {
        let recipe = Litter::from_key(key).unwrap();
        let mut e = Entity::new(id, name, Vec3::new(0., 0., -8.9)).with_mesh(key);
        e.parent = 4;
        let m = e.mesh.as_mut().unwrap();
        m.lod_bias = 1.62;
        if recipe.kind == Debris::Needles {
            m.full_detail = 1.65;
        }
        if id == 631 {
            let shale = Litter {
                pebble: Pebble { thickness: 0.401, rounding: 0.181, iron: 0.196 },
                width: 0.931,
                ..recipe.clone()
            };
            m.source = dreamlight::project::save_litter(path.parent().unwrap(), &shale)?;
        }
        m.cast_shadows = cast;
        m.surface.tint = tint.into();
        e.scatter = Some(Scatter {
            seed: id * 19731,
            biome: habitat,
            radius: 17.,
            density,
            variants: recipe.variants,
            contact: Contact::Drape,
            scale: scale.into(),
            offset,
            align: 1.,
            distance,
            slope: 72.,
            growth: 0.19,
            ground_tint: 0.18,
            tint_variance: 0.34,
            ..Default::default()
        });
        scene.entities.push(e);
    }
    for (id, prototype, mask, name, density, scale, offset, spread) in [
        (642, 640, 13, "Trail buttresses", 1.086, [0.80, 1.28], -0.012, 9.6),
        (643, 632, 19, "Washed litter", 21., [0.76, 1.41], 0.00038, 18.),
        (644, 631, 18, "Runoff stones", 11.47, [0.58, 1.64], -0.0017, 16.),
    ] {
        let mut e = scene.get(prototype).unwrap().clone();
        e.id = id;
        if id == 644 {
            let river = Litter {
                pebble: Pebble { thickness: 0.692, rounding: 0.974, iron: 0.38 },
                ..Litter::preset(Debris::Gravel)
            };
            e.mesh.as_mut().unwrap().source = dreamlight::project::save_litter(path.parent().unwrap(), &river)?;
        }
        e.name = name.into();
        let s = e.scatter.as_mut().unwrap();
        s.biome = mask;
        s.density = density;
        s.offset = offset;
        s.scale = scale.into();
        s.seed = id * 17921;
        s.bearing = Bearing { direction: Heading::Downhill, spread, ..Default::default() };
        if id == 642 {
            let m = e.mesh.as_mut().unwrap();
            m.source = "root_fan".into();
            m.surface.maps = layer("pine_bark");
            m.surface.uv_scale = Vec2::new(1.43, 1.46);
            m.surface.tint = Vec3::new(0.52, 0.361, 0.239);
            m.surface.normal = 1.19;
            s.contact = Contact::Embed;
            s.bearing.direction = Heading::Contour;
            s.variants = 6;
            s.align = 0.673;
            s.spacing = 0.92;
            s.ground_tint = 0.26;
            s.tint_variance = 0.23;
            s.influence = 1.92;
            s.growth = 0.07;
        }
        scene.entities.push(e);
    }
    for id in [30, 454] {
        let s = scene.get_mut(id).unwrap().scatter.as_mut().unwrap();
        s.contact = Contact::Drape;
        s.offset = 0.002;
    }
    for id in [31, 32, 453] {
        scene.get_mut(id).unwrap().scatter.as_mut().unwrap().contact = Contact::Embed;
    }
    let upper = Species {
        rind_map: "assets/materials/tree_bark_03".into(),
        crown: 0.675,
        density: 0.78,
        branches: 51,
        ..Default::default()
    };
    let upper_key = dreamlight::project::save_species(path.parent().unwrap(), &upper)?;
    for id in [108, 109, 110, 111] {
        scene.get_mut(id).unwrap().mesh.as_mut().unwrap().source = upper_key.clone();
    }
    // Each band is measured perpendicular to the soil, in metres. The
    // drawings of buried seams share the terrain's actual scan arrays.
    for e in &mut scene.entities {
        let Some(mesh) = &mut e.mesh else {
            continue;
        };
        mesh.surface.ground_blend = match e.id {
            10 | 12 | 100..=115 | 130..=139 => 0.184,
            15 | 16 => 0.113,
            17 => 0.162,
            30 | 454 | 619 => 0.018,
            31 | 32 | 453 | 617 => 0.073,
            33 | 610 => 0.019,
            623 => 0.083,
            611 | 612 | 624 => 0.009,
            630 | 631 | 644 => 0.004,
            634 | 635 | 638 | 639 => 0.0045,
            640 | 641 => 0.017,
            642 => 0.047,
            _ => 0.,
        };
    }
    let land = scene.terrain.as_ref().unwrap();
    let finished =
        Field::build(land, path.parent().unwrap(), dreamlight::ecology::anchors(land, &scene, &scene.poses()))?;
    for e in &mut scene.entities {
        if matches!(e.id,200..=298|500..=502) {
            let p = Vec2::new(e.transform.position.x, e.transform.position.z);
            e.transform.position.y += finished.height(p) - field.height(p);
        }
    }
    dress_supports(&mut scene);
    valley_air(&mut scene);
    if let Some(q) = finished.mask(17).and_then(|m| m.transport) {
        println!(
            "Rainfall  {:.5} m³ removed  {:.5} m³ settled  {:.1} mm cut  {:.1} mm fill",
            q.removed_m3,
            q.deposited_m3,
            q.cut_m * 1000.,
            q.fill_m * 1000.
        );
    }
    scene.illumination.sky_occlusion = 0.5;
    scene.illumination.bounce = 1.76;
    scene.illumination.grid = ProbeGrid {
        origin: Vec3::new(-11.5, 0.61, -29.),
        step: Vec3::new(2.5, 2.72, 2.5),
        counts: glam::UVec3::new(11, 4, 15),
        clamp: 5.8,
        range: 37.,
        ..Default::default()
    };
    // Reflection volumes overlap along the route. The car is kinematic,
    // so the captures see the static forest through the moving vehicle.
    for (name, pos, half_size, fade) in [
        ("Trail", [-0.81, 2.81, -5.5], [6.4, 4.6, 8.7], 2.7),
        ("Platform", [5.55, 5.76, -18.91], [6.9, 5.15, 7.4], 3.2),
        ("Crossing", [14.29, 6.08, -20.34], [5.54, 7.8, 6.2], 3.4),
        ("Ravine", [23.5, 6.93, -21.79], [7.24, 8.2, 6.8], 3.1),
    ] {
        scene.illumination.reflections.push(ReflectionProbe {
            name: name.into(),
            position: Vec3::from(pos),
            half_size: Vec3::from(half_size),
            fade,
            gain: 1.,
        });
    }
    forest::plant(&mut scene, path.parent().unwrap())?;
    // Reserve the footing under the trailhead sign without re-rolling
    // the scree scattered over the rest of the slope.
    let rocks = scene.get_mut(623).unwrap();
    let rule = rocks.scatter.as_mut().unwrap();
    for p in dreamlight::terrain::scatter(rule, rocks.transform.matrix(), Some(&finished)) {
        let v = p.model.w_axis;
        if Vec2::new(v.x, v.z).distance(Vec2::new(-0.39, 3.27)) < 0.86 {
            rule.excluded.push(p.site);
        }
    }
    // Wind carries fine needles further from the high redwood crowns.
    // The lower, broader hazel leaves cluster against the banks.
    let root = path.parent().unwrap();
    for (id, name, source, slot, drift, spread, response, noise, input, coverage, tint) in [
        (20, "Needle fall", 1, "Needles", [0.052, -0.042], 0.048, 0.28, 0., 9, 0.26, [0.90, 0.81, 0.68]),
        (
            21,
            "Under hazel",
            2,
            "tree_small_02_leaves",
            [0.126, -0.043],
            0.094,
            1.52,
            0.29,
            2,
            0.51,
            [1., 0.92, 0.76],
        ),
    ] {
        let projection = Projection {
            source,
            parts: Intercept::Material,
            material: slot.into(),
            drift: drift.into(),
            spread,
            ..Default::default()
        };
        scene.terrain.as_mut().unwrap().biomes.push(Biome {
            id,
            name: name.into(),
            domain: Domain::Canopy,
            input,
            noise,
            cover: Cover { projection, response, ..Default::default() },
            material: Some(0),
            coverage,
            tint: tint.into(),
            ..Default::default()
        });
        let fall = dreamlight::canopy::capture(&scene, id, root)?;
        fall.apply(&mut scene, root)?;
        println!("{name}  {} crowns  {:.1} m²", fall.instances, fall.deposited_m2);
    }
    // After the shower the soil remains damp and hollows keep a shallow
    // reflecting surface. The storm can be changed without moving trees.
    scene.environment.water_color = Vec3::new(0.094, 0.072, 0.038);
    scene.environment.wave_strength = 0.56;
    scene.terrain.as_mut().unwrap().biomes.extend([
        forest::shower(),
        Biome {
            id: 23,
            name: "Saturated soil".into(),
            domain: Domain::WaterDepth,
            rainfall: Rainfall { depth: Vec2::new(0., 0.022), ..Default::default() },
            wetness: 0.75,
            ..Default::default()
        },
        Biome {
            id: 24,
            name: "Damp tread".into(),
            input: 1,
            wetness: 0.175,
            noise: 0.65,
            wavelength: 1.52,
            threshold: 0.317,
            curvature: 0.277,
            ..Default::default()
        },
    ]);
    surface_deposits(&mut scene);
    root_collars(&mut scene);
    supplies(&mut scene);
    // Low vegetation responds to a passing person, independent of wind.
    for e in &mut scene.entities {
        let Some(mesh) = &mut e.mesh else { continue };
        let key = std::path::Path::new(&mesh.source).file_stem().and_then(|s| s.to_str());
        mesh.surface.flexibility = match key {
            Some("fern_02") => 0.81,
            Some("shrub_02") => 0.45,
            Some("shrub_03") => 0.36,
            Some("nettle_plant") => 0.69,
            Some("grass_medium_01") => 0.95,
            Some("shrub_sorrel_01" | "celandine_01") => 0.79,
            Some("periwinkle_plant") => 0.58,
            _ => 0.,
        };
    }
    let walk_take = footpath(&scene, path.parent().unwrap())?;
    scene.sequences.push(walk_take);
    after_rain(&mut scene);
    under_the_giants(&mut scene);
    link_relays(&mut scene, path.parent().unwrap())?;
    // Rebuilding the authored scene can reuse a matching static lighting cache.
    if let Ok(old) = Scene::load(&path)
        && let Ok(bake) =
            dreamlight::render::volume::Volume::load(path.parent().unwrap(), &old.illumination.file)
        && bake.signature == dreamlight::render::volume::signature(&scene)
    {
        scene.illumination.file = old.illumination.file;
    }
    scene.save(&path)?;
    println!("Wrote {} with {} layers and objects", path.display(), scene.entities.len());
    Ok(())
}

// A reproducible controller take. All contacts, positions and sounds here
// come from actual gameplay. No stamp coordinates are set by the recipe.
fn footpath(scene: &Scene, root: &std::path::Path) -> Result<Sequence> {
    use dreamlight::{
        physics::STEP,
        runtime::{Game, Input},
    };
    let mut game = Game::start(scene, root, None)?;
    let p = Vec2::new(-0.46, -3.86);
    let land = game.field.as_ref().unwrap();
    game.camera.position = Vec3::new(p.x, land.height(p) + scene.player.eye_height + 0.015, p.y);
    game.camera.yaw = -10.;
    game.camera.pitch = -16.;
    game.camera.fov = 61.;
    for _ in 0..12 {
        game.advance(STEP, Input::default());
    }
    game.start_walk_take();
    for tick in 1..=540 {
        let time = tick as f32 * STEP;
        let ramp = |lo: f32, hi: f32| {
            let t = ((time - lo) / (hi - lo)).clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let angle = -10. + 5. * ramp(1.5, 3.75) + 180.2 * ramp(4.46, 6.46);
        let pitch = -16. - 30. * ramp(0., 2.67) + 15. * ramp(3.8, 5.15) - 37. * ramp(5.5, 7.49);
        let speed = 1.38 * ramp(0., 0.53) * (1. - ramp(3.62, 4.29));
        let look =
            Vec2::new((angle - game.camera.yaw + 180.).rem_euclid(360.) - 180., game.camera.pitch - pitch);
        game.advance(
            STEP,
            Input { movement: Vec3::Z * speed / scene.player.speed, look, ..Default::default() },
        );
    }
    let take = game.finish_walk_take("Boot tracks").unwrap();
    anyhow::ensure!(take.contacts.len() >= 5, "The trail is blocked");
    Ok(take)
}

fn after_rain(scene: &mut Scene) {
    // Residual drops from branches reach the same water as the player.
    for (id, x, y, z, rate, radius) in
        [(841, -0.72, 3.65, -5.359, 1.03, 0.119), (842, -0.78, 5.1, -5.243, 0.46, 0.071)]
    {
        let mut source = Entity::new(id, "Canopy drip", Vec3::new(x, y, z));
        source.emitter = Some(Emitter {
            rate,
            radius,
            impacts: Some(DropAudio {
                gain: 0.153,
                clips: (1..=4).map(|take| format!("assets/sounds/tracks/drop_{take}.wav")).collect(),
            }),
            ..Emitter::drops()
        });
        scene.entities.push(source);
    }
    let mut pass = Track::default();
    for (time, x, y, z, yaw, pitch, fov, focus, aperture) in [
        (0., -1.132, 1.245, -6.29, 155., -21., 62., 1.02, 0.12),
        (2., -0.929, 1.124, -6.04, 157., -16., 59., 0.845, 0.118),
        (4., -0.817, 1.049, -5.951, 164., -15., 49., 0.63, 0.127),
        (6., -0.731, 1.022, -5.885, 172., -12., 45., 0.545, 0.099),
        (8., -0.596, 1.116, -5.894, 189., -16., 49., 0.653, 0.085),
    ] {
        let cam = Camera {
            position: Vec3::new(x, y, z),
            yaw,
            pitch,
            fov,
            lens: Some(Lens { focus, aperture }),
            ..Default::default()
        };
        pass.insert(Keyframe::camera(time, &cam));
    }
    scene.sequences.push(Sequence {
        name: "After rain".into(),
        duration: 8.,
        tracks: vec![pass],
        ..Default::default()
    });
}

// Each switch points to its own pair of child lights. Placement and
// prompt text stay local when the shared survey equipment is edited.
fn link_relays(scene: &mut Scene, root: &std::path::Path) -> Result<()> {
    use dreamlight::{prefab, project};
    let asset = "assets/library/Survey relay.prefab";
    let path = root.join(asset);
    let mut batch = project::template(scene, 500)?;
    let base = batch.iter_mut().find(|e| e.id == 500).unwrap();
    base.name = "Connect relay".into();
    base.transform = Transform::default();
    atomic_write(&path, &serde_json::to_vec_pretty(&batch)?)?;
    for offset in 0..3 {
        let ids = batch.iter().map(|e| (e.id, e.id + offset)).collect();
        prefab::associate(scene, asset, &batch, ids)?;
    }
    Ok(())
}

fn supplies(scene: &mut Scene) {
    // Cut a small level patch for each rainproof case, including its
    // corner guards. Leave the surrounding litter and slope intact.
    for (i, (x, z, yaw, height)) in
        [(2.37, -18.89, -12_f32, 3.19), (2.62, -19.78, 9., 3.19), (-2.43, -3.31, 18., 1.01)]
            .into_iter()
            .enumerate()
    {
        let id = 540 + i as Id;
        let center = Vec2::new(x, z);
        let (sin, cos) = yaw.to_radians().sin_cos();
        let axis = Vec2::new(cos, -sin) * 0.25;
        scene.terrain.as_mut().unwrap().biomes.push(Biome {
            id: 30 + i as Id,
            name: format!("Supply staging {}", i + 1),
            domain: Domain::Corridor,
            points: vec![center - axis, center + axis],
            band: Vec2::new(0., 0.565),
            feather: 0.32,
            relief: Relief::Level,
            height,
            clear: 1.,
            material: Some(1),
            coverage: 0.53,
            ..Default::default()
        });
        let mut cargo = Entity::new(id, "Instrument case", Vec3::new(x, height - 0.022, z))
            .with_mesh("assets/instruments/supply_case.glb");
        cargo.parent = 5;
        cargo.transform.rotation.y = yaw;
        cargo.mesh.as_mut().unwrap().surface =
            Surface { weathering: 0.95, tint: Vec3::new(0.94, 0.83, 0.69), ..Default::default() };
        cargo.body =
            Some(Body { extents: Vec3::new(0.43, 0.245, 0.29), offset: Vec3::Y * 0.245, ..Default::default() });
        cargo.breakable = Some(Breakable {
            health: 24.,
            fragments: 17,
            impulse: 3.26,
            fracture: Fracture {
                core: Core::Alloy,
                tint: Vec3::new(0.235, 0.246, 0.253),
                roughness: 0.41,
                metal: 0.83,
                ..Default::default()
            },
            ..Default::default()
        });
        scene.entities.push(cargo);
    }
}

// Shape the soil around the actual intersection of the giants and the
// existing hillside. Project only hand-placed hosts to break feedback.
fn root_collars(scene: &mut Scene) {
    scene.terrain.as_mut().unwrap().biomes.push(Biome {
        id: 25,
        name: "Root collar".into(),
        domain: Domain::Anchors,
        anchor: 1,
        footprint: Footprint { shape: AnchorShape::Contact, tolerance: 0.134 },
        seed: 7821,
        band: Vec2::new(0., 0.027),
        feather: 0.169,
        tint: Vec3::new(0.46, 0.377, 0.328),
        material: Some(1),
        coverage: 0.62,
        wetness: 0.12,
        height: 0.068,
        clear: 0.31,
        noise: 0.27,
        threshold: 0.31,
        warp: 0.025,
        wavelength: 0.91,
        ..Default::default()
    });
    let mut e = scene.get(642).unwrap().clone();
    e.id = 860;
    e.name = "Radial roots".into();
    let m = e.mesh.as_mut().unwrap();
    m.source = "root_flare".into();
    m.surface.maps = layer("chinese_cedar_bark");
    m.surface.tint = Vec3::new(0.656, 0.638, 0.453);
    m.surface.ground_blend = 0.054;
    m.surface.uv_scale = Vec2::new(1.14, 1.376);
    m.lod_bias = 0.675;
    m.full_detail = 3.2;
    m.surface.normal = 1.64;
    let r = e.scatter.as_mut().unwrap();
    r.biome = 25;
    r.taper = 0.22;
    r.distance = 16.;
    r.seed = 4671;
    r.radius = 22.;
    r.scale = Vec2::new(0.682, 1.089);
    r.variants = 8;
    r.align = 0.25;
    r.contact = Contact::Drape;
    r.bearing = Bearing { direction: Heading::Anchor, spread: 11., span: 0.36, ..Default::default() };
    r.density = 12.;
    r.offset = -0.01;
    r.spacing = 0.33;
    r.ground_tint = 0.11;
    r.tint_variance = 0.17;
    r.influence = 1.17;
    scene.entities.push(e);
}
fn under_the_giants(scene: &mut Scene) {
    let mut pass = Track::default();
    for (time, x, y, z, yaw, pitch, fov, focus) in [
        (0., 0.12, 4.55, -14.1, -13., -26., 56., 2.86),
        (2., 0.58, 4.35, -14.22, -35., -22., 51., 2.45),
        (4., 1.31, 4.34, -14.95, -60., -19., 44., 2.18),
        (6., 1.87, 4.04, -15.64, -74., -14., 46., 2.29),
        (8., 2.35, 4.21, -16.39, -78., -9., 52., 2.88),
    ] {
        let camera = Camera {
            position: Vec3::new(x, y, z),
            yaw,
            pitch,
            fov,
            lens: Some(Lens { focus, aperture: 0.042 }),
            ..Default::default()
        };
        pass.insert(Keyframe::camera(time, &camera));
    }
    scene.sequences.push(Sequence {
        name: "At the roots".into(),
        duration: 8.,
        tracks: vec![pass],
        ..Default::default()
    });
}

fn valley_air(scene: &mut Scene) {
    // Scattering and clearings share a physical scale with the terrain. A
    // thin, moving layer near the trail sits in front of the denser valley.
    let mut bank = |id,
                    name: &str,
                    position: [f32; 3],
                    size: [f32; 3],
                    tint: [f32; 3],
                    density,
                    feather,
                    detail,
                    scale| {
        let mut e = Entity::new(id, name, position.into());
        e.parent = 6;
        e.transform.scale = size.into();
        e.mist = Some(Mist { density, tint: tint.into(), feather, detail, scale, ..Default::default() });
        scene.entities.push(e);
    };
    bank(830, "Silver veil", [8., 9., -34.5], [46., 29., 22.], [0.825, 0.945, 1.165], 0.037, 0.69, 0.56, 5.8);
    bank(
        831,
        "Through the branches",
        [-6.7, 6.9, -18.],
        [12.4, 12., 17.],
        [0.84, 0.93, 1.12],
        0.057,
        0.93,
        0.61,
        3.8,
    );
    bank(832, "Creek valley", [33., 1., -12.], [26., 23., 104.], [0.76, 0.896, 1.19], 0.043, 0.82, 0.6, 7.6);
    bank(
        833,
        "Low crossing",
        [-1.45, 3.15, -8.35],
        [7.7, 2.3, 7.1],
        [0.85, 0.945, 1.12],
        0.014,
        0.85,
        0.38,
        3.2,
    );
    bank(834, "Hollow", [4.7, 6.1, -21.46], [23., 6.4, 9.45], [0.83, 0.959, 1.23], 0.068, 0.9, 0.35, 3.7);
    bank(835, "Lee side", [5.1, 5.6, -11.4], [8.92, 11.3, 15.4], [1.; 3], 0., 0.68, 0.14, 3.4);
    bank(
        836,
        "Gap in the woods",
        [-2.85, 6.95, -12.08],
        [6.53, 10.45, 8.23],
        [0.82, 0.93, 1.2],
        0.042,
        0.73,
        0.59,
        2.35,
    );
    bank(
        837,
        "Gully mist",
        [11.24, 3.3, -12.28],
        [7.66, 13.91, 17.3],
        [0.81, 0.96, 1.2],
        0.042,
        0.78,
        0.62,
        2.45,
    );
    scene.get_mut(833).unwrap().transform.rotation = Vec3::new(0., 16., -3.5);
    scene.get_mut(834).unwrap().transform.rotation = Vec3::new(-12., -3.1, 2.75);
    scene.get_mut(835).unwrap().mist.as_mut().unwrap().clear = 0.79;
}

// The same field that moves fine soil and exposes shale distributes the
// marks. All five use slices of the existing four-layer terrain material.
fn surface_deposits(scene: &mut Scene) {
    for (id, name, biome, density, size, mat, tint, opacity, roughness, weathering, seed, settle) in [
        (
            850,
            "Shale pockets",
            18,
            4.05,
            [0.72, 0.25, 0.45],
            "Alluvium",
            [0.61, 0.45, 0.32],
            0.95,
            -1.,
            0.29,
            784,
            -0.44,
        ),
        (
            851,
            "Silt threads",
            19,
            4.49,
            [0.84, 0.24, 0.53],
            "red_dirt_mud_01",
            [0.87, 0.50, 0.28],
            0.87,
            -1.,
            0.29,
            782,
            0.58,
        ),
        (
            852,
            "Leaf wash",
            14,
            1.10,
            [1.04, 0.27, 0.48],
            "forest_leaves_04",
            [0.59, 0.43, 0.27],
            0.69,
            0.68,
            0.27,
            287,
            -0.57,
        ),
        (
            853,
            "Seep lines",
            24,
            5.09,
            [0.76, 0.25, 0.35],
            "brown_mud_leaves_01",
            [0.96, 0.79, 0.76],
            0.49,
            0.39,
            0.15,
            349,
            0.53,
        ),
        (
            854,
            "Fine grain",
            1,
            1.94,
            [0.81, 0.27, 0.58],
            "Alluvium",
            [0.73, 0.51, 0.34],
            0.87,
            0.59,
            0.38,
            155,
            0.28,
        ),
    ] {
        let mut e = Entity::new(id, name, Vec3::new(0., 0., -8.9));
        let size = Vec3::from(size);
        e.decal = Some(Decal {
            size,
            maps: layer(mat),
            tint: tint.into(),
            opacity,
            receiver: Receiver::Terrain,
            pigment: if biome == 24 { Pigment::Stain } else { Pigment::Paint },
            roughness,
            normal: if biome == 1 { 1.3 } else { 0.96 },
            weathering,
            feather: 0.28,
            settle,
            seed: seed * 11 + 9,
            ..Default::default()
        });
        e.scatter = Some(Scatter {
            biome,
            seed,
            density,
            radius: 19.,
            scale: Vec2::new(0.66, 1.42),
            slope: 65.,
            spacing: size.max_element() * 0.60,
            distance: 11.,
            bearing: Bearing {
                direction: if biome == 14 { Heading::Downhill } else { Heading::Contour },
                span: 0.37,
                spread: 26.,
                yaw: 0.,
            },
            align: 1.,
            tint_variance: 0.125,
            ground_tint: 0.08,
            growth: 0.37,
            ..Default::default()
        });
        scene.entities.push(e);
    }
}

fn dress_supports(scene: &mut Scene) {
    // Each patch and its contact material respond to the same authoring masks.
    for (ids, radius, tint, strength, roughness, relief) in [
        (&[618, 614][..], 0.020, [0.035, 0.045, 0.006], 0.69, 0.91, 0.78),
        (&[643, 644], 0.086, [0.041, 0.017, 0.008], 0.64, 0.53, 0.6),
        (&[610, 630, 631], 0.053, [0.095, 0.055, 0.026], 0.37, 0.73, 0.65),
        (&[632, 633, 637], 0.103, [0.036, 0.014, 0.006], 0.22, 0.85, 0.52),
        (&[636, 639, 638], 0.056, [0.025, 0.011, 0.005], 0.41, 0.68, 0.51),
        (&[17, 16, 15], 0.325, [0.016, 0.013, 0.003], 0.69, 0.81, 0.55),
    ] {
        for id in ids {
            let rule = scene.get_mut(*id).unwrap().scatter.as_mut().unwrap();
            if *id == 618 {
                rule.contact = Contact::Settle;
            }
            rule.stain = Some(Stain { radius, tint: tint.into(), strength, roughness, relief, feather: 0.91 });
        }
    }
    // One layer per group of generated rocks, windfalls and stumps.
    // Near individual trees also get lighter fronds between the rosettes.
    for (i, (parent, density, height, max_tilt)) in [
        (100, 194., 2.7, 91.),
        (15, 75., 1.4, 80.),
        (16, 92., 1.1, 92.),
        (17, 83., 1.9, 64.),
        (130, 107., 3.6, 94.),
        (134, 91., 2.7, 89.),
        (132, 55., 2.9, 86.),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 800 + i as Id * 3;
        let host = scene.get(parent).unwrap().clone();
        let tree = parent >= 100;
        let mut layer = Entity::surface_layer(id, &host, Debris::Moss);
        layer.name = if tree { "Trunk moss" } else { "Moss cushions" }.into();
        let s = layer.scatter.as_mut().unwrap();
        s.seed = parent * 2245;
        s.density = density;
        s.slope = max_tilt;
        s.spacing = if parent == 100 { 0.018 } else { 0.031 };
        s.scale = if tree { Vec2::new(0.46, 1.14) } else { Vec2::new(0.7, 1.56) };
        s.offset = if parent == 100 { -0.005 } else { -0.002 };
        s.clumping = if parent == 100 {
            0.79
        } else if tree {
            0.84
        } else {
            0.76
        };
        s.stain = Some(Stain {
            radius: 0.066,
            tint: Vec3::new(0.032, 0.041, 0.005),
            relief: 0.95,
            feather: 0.96,
            strength: 0.97,
            ..Default::default()
        });
        let surface = s.on_mesh.as_mut().unwrap();
        if tree {
            surface.slot = "Bark".into();
        }
        surface.height.y = height;
        surface.patch = if parent == 100 {
            0.315
        } else if tree {
            0.26
        } else {
            0.37
        };
        if parent != 100 {
            surface.bias = 0.44;
            surface.aspect = -131.;
        }
        if parent == 100 {
            let mut fronds = layer.clone();
            fronds.id = id + 1;
            fronds.name = "Moss fronds".into();
            fronds.mesh.as_mut().unwrap().source = source("moss_01");
            let s = fronds.scatter.as_mut().unwrap();
            s.variants = 12;
            s.stain = None;
            s.density = 139.;
            s.spacing = 0.017;
            s.scale = Vec2::new(0.67, 1.36);
            s.offset = -0.005;
            s.clumping = 0.79;
            s.on_mesh.as_mut().unwrap().patch = 0.26;
            scene.entities.push(fronds);
        }
        scene.entities.push(layer);
        if matches!(parent, 100 | 130 | 15 | 16 | 134) {
            let mut cap = Entity::surface_layer(id + 2, &host, Debris::Brackets);
            let s = cap.scatter.as_mut().unwrap();
            if tree {
                s.on_mesh.as_mut().unwrap().slot = "Bark".into();
            }
            s.seed = parent * 1854;
            s.density = if parent == 100 { 2.16 } else { 1.21 };
            s.clumping = 0.855;
            s.scale = Vec2::new(0.64, 1.18);
            s.on_mesh.as_mut().unwrap().patch = 0.499;
            s.offset = -0.005;
            s.stain = Some(Stain {
                radius: 0.064,
                tint: Vec3::new(0.037, 0.018, 0.009),
                strength: 0.6,
                ..Default::default()
            });
            scene.entities.push(cap);
        }
    }
}
