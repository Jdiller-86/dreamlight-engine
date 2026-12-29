//! Build the editable sample from its recipe. Writes to the path passed on the command line.
use anyhow::Result;
use dreamlight::{
    scene::*,
    terrain::{Field, river},
};
use glam::{Vec2, Vec3};
use std::path::PathBuf;

fn source(name: &str) -> String {
    format!("assets/models/{name}/{name}.gltf")
}
fn layer(name: &str) -> String {
    format!("assets/materials/{name}")
}
fn group(id: Id, name: &str) -> Entity {
    Entity::new(id, name, Vec3::ZERO)
}
fn main() -> Result<()> {
    let path =
        PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "projects/Stillwater/Stillwater.dream".into()));
    let terrain = Terrain {
        shape: Landform::Ravine,
        seed: 120,
        size: 168.,
        resolution: 512,
        amplitude: 12.,
        layers: ["forest_leaves_02", "mud_forest", "river_small_rocks", "mossy_rock"].map(layer),
        tile_size: [3., 2.35, 2.9, 3.5],
        ..Default::default()
    };
    let field = Field::load(&terrain, path.parent().unwrap())?;
    let at = |x, z| Vec3::new(x, field.height(Vec2::new(x, z)), z);
    let mut scene = Scene {
        name: "Stillwater".into(),
        terrain: Some(terrain),
        environment: Environment {
            sky: "assets/sky/rocky_ridge_puresky.hdr".into(),
            sun_azimuth: 19.,
            sun_altitude: 39.,
            sun_color: Vec3::new(1., 0.813, 0.548),
            sun_strength: 13.5,
            sky_light: 0.49,
            sky_brightness: 1.05,
            fog_density: 0.012,
            fog_falloff: 0.085,
            fog_color: Vec3::new(0.42, 0.57, 0.65),
            shafts: 1.28,
            ground_color: Vec3::new(0.17, 0.20, 0.105),
            water: true,
            wave_strength: 0.22,
            water_color: Vec3::new(0.027, 0.096, 0.086),
            shadow_distance: 135.,
            ..Default::default()
        },
        post: Post {
            exposure: 0.47,
            contrast: 1.093,
            bloom: 0.085,
            saturation: 1.11,
            ao: 1.22,
            sharpness: 0.17,
            ..Default::default()
        },
        ..Default::default()
    };
    let camera = |p: Vec3, target: Vec3, fov: f32| {
        let mut c = Camera { position: p, fov, ..Default::default() };
        c.aim(target);
        c
    };
    scene.camera = camera(Vec3::new(-1.30, 2.04, 12.85), Vec3::new(0., 1.34, -5.5), 57.);
    scene.spawn = scene.camera.clone();
    scene.sequences.push(Sequence {
        name: "Creek passage".into(),
        duration: 18.,
        tracks: vec![Track {
            target: 0,
            keys: vec![
                Keyframe::camera(0., &scene.camera),
                Keyframe::camera(5., &camera(Vec3::new(river(8.), 1.03, 8.), Vec3::new(0., 1.6, -8.), 53.)),
                Keyframe::camera(10., &camera(Vec3::new(river(1.), 0.68, 1.), Vec3::new(-1., 2., -12.), 62.)),
                Keyframe::camera(14., &camera(Vec3::new(river(-6.), 2.7, -6.), Vec3::new(-2., 2., -14.), 48.)),
                Keyframe::camera(18., &camera(Vec3::new(0., 8., -11.), Vec3::new(-1., 1., -21.), 57.)),
            ],
        }],
        ..Default::default()
    });
    scene.entities.extend([
        group(1, "Forest"),
        group(2, "Banks & outcrops"),
        group(3, "Ground cover"),
        group(4, "Survey camp"),
        group(5, "Atmosphere"),
    ]);
    let popul = |id: Id,
                 parent: Id,
                 name: &str,
                 mesh: &str,
                 count: u32,
                 radius: f32,
                 min: f32,
                 max: f32,
                 variants: u32,
                 dist: f32| {
        let mut e = Entity::new(id, name, Vec3::ZERO).with_mesh(
            if mesh.contains('.') || ["conifer", "bush", "grass"].contains(&mesh) {
                mesh.into()
            } else {
                source(mesh)
            },
        );
        e.parent = parent;
        e.scatter = Some(Scatter {
            seed: id * 27 + 1391,
            count,
            radius,
            scale: Vec2::new(min, max),
            variants,
            distance: dist,
            ..Default::default()
        });
        e
    };
    macro_rules! population {
        ($id:expr,$parent:expr,$name:expr,$mesh:expr,$count:expr,$r:expr,$from:expr,$to:expr,$var:expr,$dist:expr,$s:ident,$m:ident,$body:block)=>{
            {
                let mut e=popul($id,$parent,$name,$mesh,$count,$r,$from,$to,$var,$dist);
                let $s=e.scatter.as_mut().unwrap();
                let $m=&mut e.mesh.as_mut().unwrap().surface;
                $body
                scene.entities.push(e);
            }
        }
    }
    population!(10, 1, "Old growth", "conifer", 241, 79., 0.42, 1.12, 3, 136., s, m, {
        s.elevation.x = 0.54;
        s.spacing = 5.3;
        s.avoid_path = 2.3;
        s.slope = 41.;
        s.offset = -0.09;
        m.tint = Vec3::new(0.86, 0.92, 0.83);
    });
    population!(11, 1, "Young firs", "bush", 185, 57., 0.41, 1.74, 3, 84., s, m, {
        s.elevation.x = 0.33;
        s.avoid_path = 1.65;
        s.clumping = 0.52;
        s.spacing = 1.4;
        s.offset = -0.05;
        m.tint = Vec3::new(0.93, 1.18, 0.78);
    });
    population!(12, 1, "Fallen logs", "dead_tree_trunk_02", 18, 46., 0.52, 1.2, 1, 65., s, m, {
        s.elevation.x = 0.48;
        s.avoid_path = 2.;
        s.spacing = 4.;
        s.align = 0.8;
        s.offset = 0.09;
        m.tint = Vec3::splat(0.71);
        m.roughness = 1.;
    });
    population!(13, 1, "Stumps", "tree_stump_01", 30, 41., 0.45, 1.25, 1, 55., s, m, {
        s.elevation.x = 0.25;
        s.avoid_path = 1.45;
        s.align = 0.35;
        s.offset = -0.08;
        m.tint = Vec3::new(0.81, 0.82, 0.65);
    });
    population!(14, 1, "Exposed roots", "pine_roots", 42, 28., 0.54, 1.4, 2, 34., s, m, {
        s.elevation.x = 0.29;
        s.align = 0.93;
        s.offset = -0.005;
        m.tint = Vec3::splat(0.72);
    });
    population!(20, 2, "Lichen boulders", "rock_moss_set_01", 69, 48., 0.34, 1.10, 6, 83., s, m, {
        s.elevation.x = 0.22;
        s.avoid_path = 2.2;
        s.align = 0.57;
        s.offset = -0.07;
        s.spacing = 1.68;
        m.tint = Vec3::new(0.62, 0.78, 0.52);
    });
    population!(21, 2, "River stones", "rock_moss_set_01", 189, 44., 0.09, 0.68, 6, 59., s, m, {
        s.elevation = Vec2::new(-0.51, 0.35);
        s.align = 0.35;
        s.offset = -0.035;
        m.tint = Vec3::new(0.71, 0.76, 0.63);
    });
    population!(22, 2, "Basalt walls", "rock_face_02", 42, 74., 1.4, 3.1, 1, 140., s, m, {
        s.elevation.x = 3.6;
        s.align = 0.28;
        s.offset = -2.89;
        s.spacing = 5.1;
        m.tint = Vec3::new(0.46, 0.48, 0.39);
    });
    population!(23, 2, "Gravel", "rock_09", 512, 27., 0.53, 2.95, 1, 26., s, m, {
        s.elevation = Vec2::new(-0.2, 1.75);
        s.align = 1.;
        s.offset = -0.01;
        m.tint = Vec3::splat(0.48);
    });
    population!(30, 3, "Sword ferns", "fern_02", 4000, 39., 0.84, 2.5, 4, 57., s, m, {
        s.elevation.x = 0.12;
        s.avoid_path = 0.98;
        s.clumping = 0.81;
        s.spacing = 0.42;
        s.align = 0.43;
        s.offset = -0.03;
        m.tint = Vec3::new(0.72, 1.09, 0.51);
        m.transmission = 0.65;
        m.wind = 0.29;
        m.cutoff = 0.42;
    });
    population!(31, 3, "Periwinkle", "periwinkle_plant", 320, 29., 0.6, 2.0, 6, 34., s, m, {
        s.elevation.x = 0.19;
        s.avoid_path = 0.77;
        s.clumping = 0.74;
        s.align = 0.66;
        s.offset = -0.025;
        m.tint = Vec3::new(0.62, 1.12, 0.41);
        m.transmission = 0.5;
        m.wind = 0.3;
    });
    population!(32, 3, "Woodland sedge", "grass", 9200, 29., 0.5, 1.16, 3, 36., s, m, {
        s.elevation.x = 0.09;
        s.avoid_path = 0.72;
        s.align = 0.55;
        s.clumping = 0.66;
        m.tint = Vec3::new(0.57, 0.79, 0.52);
    });
    for (i, (x, z, scale, angle)) in [
        (-5.25, 9., 1.3, 14.),
        (6.8, 6., 1.52, 235.),
        (-4.8, 2.5, 1.35, 15.),
        (-7.2, -6., 1.14, 123.),
        (3.4, -9.2, 0.95, 110.),
    ]
    .into_iter()
    .enumerate()
    {
        let mut e = Entity::new(40 + i as u32, format!("Redwood {:02}", i + 1), at(x, z)).with_mesh("conifer");
        e.transform.scale = Vec3::splat(scale);
        e.transform.rotation.y = angle;
        e.parent = 1;
        e.mesh.as_mut().unwrap().part = (i % 3) as i32;
        scene.entities.push(e);
    }
    scene.save(&path)?;
    println!("Wrote {} with {} layers and objects", path.display(), scene.entities.len());
    Ok(())
}
