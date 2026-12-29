//! A self-contained lighting stress scene made from Studio primitives.
//! cargo run --release --example viaduct -- artifacts/Viaduct.dream 512
use anyhow::{Context, Result, ensure};
use dreamlight::scene::*;
use glam::Vec3;
use std::path::PathBuf;

fn block(s: &mut Scene, name: &str, at: [f32; 3], size: [f32; 3], tint: Vec3, rough: f32) -> usize {
    let i = s.entities.len();
    let mut e = Entity::new(i as Id + 1, name, Vec3::from(at)).with_mesh("cube");
    e.transform.scale = Vec3::from(size);
    let mesh = e.mesh.as_mut().unwrap();
    mesh.cast_shadows = false;
    mesh.surface.tint = tint;
    mesh.surface.roughness = rough;
    s.entities.push(e);
    i
}
fn station(lights: usize) -> Scene {
    let mut s = Scene { name: "Viaduct".into(), terrain: None, ..Default::default() };
    s.environment.sun_strength = 0.;
    s.environment.sky_light = 0.035;
    s.environment.reflection = 0.02;
    s.environment.sky_brightness = 0.09;
    s.environment.air.enabled = true;
    s.environment.air.range = 86.;
    s.environment.air.detail = 0.12;
    s.environment.air.lights = 0.84;
    s.environment.fog_start = 0.23;
    s.environment.fog_density = 0.016;
    s.environment.fog_color = Vec3::new(0.053, 0.11, 0.17);
    s.post.bloom = 0.115;
    s.camera.position = Vec3::new(-1.03, 1.23, 4.);
    s.camera.yaw = 4.8;
    s.camera.pitch = 3.;
    let bays = lights.div_ceil(8);
    let length = 2.75 * bays as f32 + 16.;
    let center = 8. - length * 0.5;
    let bronze = Vec3::new(0.48, 0.265, 0.103);
    let stone = Vec3::new(0.39, 0.415, 0.42);
    let iron = Vec3::new(0.046, 0.063, 0.082);
    block(&mut s, "Ceiling", [0., 7.65, center], [12., 0.3, length], stone, 0.62);
    block(&mut s, "Rail bed", [0., -0.24, center], [12., 0.25, length], iron, 0.32);
    block(&mut s, "Island", [0., -0.08, center], [5.6, 0.16, length], stone, 0.224);
    for sign in [-1., 1.] {
        block(&mut s, "Lining", [sign * 5.9, 3.7, center], [0.36, 7.8, length], stone, 0.53);
        block(&mut s, "Sill", [sign * 2.69, 0., center], [0.145, 0.025, length], bronze, 0.28);
        for x in [3.55, 4.98] {
            block(&mut s, "Track", [sign * x, -0.054, center], [0.091, 0.128, length], stone, 0.164);
        }
        block(&mut s, "Conduit", [sign * 1.37, 7.11, center], [0.39, 0.61, length], iron, 0.3);
    }
    let amber = Vec3::new(1., 0.485, 0.137);
    let green = Vec3::new(0.08, 0.928, 0.761);
    let pale = Vec3::new(0.61, 0.782, 1.);
    for i in 0..bays {
        let z = -2.75 * i as f32;
        for (side, sign) in [-1., 1.].into_iter().enumerate() {
            block(&mut s, "Pier", [sign * 3.13, 2.92, z], [0.48, 6.1, 0.664], stone, 0.44);
            block(&mut s, "Foot", [sign * 3.13, 0.36, z], [0.625, 0.94, 0.78], iron, 0.31);
            block(&mut s, "Cap", [sign * 3.13, 5.35, z], [0.592, 0.87, 0.78], iron, 0.35);
            block(&mut s, "Recess", [sign * 2.873, 2.755, z], [0.081, 3.93, 0.276], iron, 0.3);
            let bracket = block(&mut s, "Strut", [sign * 2.27, 6.12, z], [0.45, 3.09, 0.61], stone, 0.32);
            s.entities[bracket].transform.rotation.z = sign * 39.;
            let accent = if (i / 5 + side) % 3 == 0 { green } else { amber };
            for (j, (x, y, width, height, depth, c, cd, r)) in [
                (2.81, 2.94, 0.066, 3.28, 0.095, accent, 2.25, 3.9),
                (2.763, 0.297, 0.132, 0.269, 0.15, amber, 0.45, 1.68),
                (1.372, 6.742, 0.165, 0.13, 2.28, pale, 6.2, 6.3),
                (5.678, 1.055, 0.165, 0.051, 2.46, green, 1.74, 3.92),
            ]
            .into_iter()
            .enumerate()
            {
                if i * 8 + side * 4 + j >= lights {
                    continue;
                }
                let k = block(&mut s, "Strip", [sign * x, y, z], [width, height, depth], c, 0.29);
                let e = &mut s.entities[k];
                e.mesh.as_mut().unwrap().surface.emission = c * 5.7;
                let mut bulb =
                    Entity::new(s.entities.len() as Id + 1, "Lamp", Vec3::new(sign * (x - 0.16), y - 0.11, z));
                bulb.light = Some(Light { intensity: cd, range: r, color: c, ..Default::default() });
                s.entities.push(bulb);
            }
        }
    }
    let mut track = Track::default();
    for (t, x, h, angle, bank) in
        [(0., -1.03, 1.23, 4.8, 0.), (0.47, 1.09, 2.3, -5., -4.), (1., -0.47, 1.36, 1.8, 0.)]
    {
        track.keys.push(Keyframe {
            time: t * 8.,
            transform: Transform {
                position: Vec3::new(x, h, 4. - t * (length * 0.44).min(32.)),
                rotation: Vec3::new(3., angle, bank),
                ..Default::default()
            },
            ..Default::default()
        });
    }
    s.sequences.push(Sequence {
        name: "Through the arches".into(),
        duration: 8.,
        tracks: vec![track],
        ..Default::default()
    });
    s
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let output = PathBuf::from(args.next().context("Pass a new .dream filename and optionally a lamp count")?);
    let lamps = args.next().map(|value| value.parse::<usize>()).transpose()?.unwrap_or(512);
    ensure!((1..=1024).contains(&lamps), "Use 1 through 1024 lights");
    ensure!(!output.exists() && output.extension().is_some_and(|s| s == "dream"), "Choose a new .dream file");
    let scene = station(lamps);
    scene.validate()?;
    scene.save(&output)?;
    println!("{}  {lamps} lights in {} objects", output.display(), scene.entities.len());
    Ok(())
}
