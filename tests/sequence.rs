use anyhow::Result;
use dreamlight::{
    capture::{self, Settings},
    editor::{Editor, studio::Offscreen},
    scene::*,
};
use glam::Vec3;
use std::{
    fs,
    time::{Duration, Instant},
};

fn sample() -> Scene {
    let mut scene = Scene { terrain: None, ..Default::default() };
    let mut cube = Entity::new(1, "Timed sound", Vec3::ZERO).with_mesh("cube");
    cube.sound = Some(Sound { clip: "switch".into(), spatial: false, ..Default::default() });
    scene.entities.push(cube);
    let a = Camera {
        lens: Some(Lens { focus: 2., aperture: 0.2 }),
        position: Vec3::new(-0.3, 0., 2.),
        pitch: 0.,
        ..Default::default()
    };
    let b =
        Camera { lens: Some(Lens { focus: 6., aperture: 0.6 }), position: Vec3::new(0.3, 0., 2.), ..a.clone() };
    let track = Track { target: 0, keys: vec![Keyframe::camera(0., &a), Keyframe::camera(0.25, &b)] };
    scene.sequences.push(Sequence {
        duration: 0.25,
        tracks: vec![track],
        sounds: vec![SoundMarker { time: 0.125, source: 1 }],
        ..Default::default()
    });
    scene
}
#[test]
fn lens_interpolation_and_event_boundaries() -> Result<()> {
    let scene = sample();
    let s = &scene.sequences[0];
    assert_eq!(s.cues(&scene, 0., 0.125).len(), 0);
    assert_eq!(s.cues(&scene, 0.125, 0.199).len(), 1);
    assert_eq!(s.cues(&scene, 0.199, 0.25).len(), 0);
    let lens = s.tracks[0].sample(0.125).unwrap().lens.unwrap();
    assert!((lens.focus - 3.).abs() < 0.0001);
    assert!((lens.aperture - 0.4).abs() < 0.0001);
    let cfg = Settings { fps: 24, ..Default::default() };
    assert_eq!(cfg.frames(&scene)?, 6);
    assert!(Settings { start: 0.3, ..cfg.clone() }.frames(&scene).is_err());
    assert!(Settings { size: [199, 120], ..cfg }.frames(&scene).is_err());
    Ok(())
}
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn capture_pcm_and_png_and_cancel_from_studio() -> Result<()> {
    let scene = sample();
    let root = tempfile::tempdir()?;
    let cfg = Settings {
        fps: 24,
        output: root.path().join("Frames"),
        size: [144, 96],
        quality: Quality::Balanced,
        ..Default::default()
    };
    capture::record(&scene, root.path(), &cfg, &Default::default())?;
    assert_eq!(fs::read_dir(&cfg.output)?.count(), 7);
    let sound = fs::read(cfg.output.join("Sound.wav"))?;
    assert_eq!(&sound[..4], b"RIFF");
    assert_eq!(sound.len(), 44 + 48000);
    assert!(sound[44..44 + 24000].iter().all(|&v| v == 0));
    assert!(sound[44 + 24000..].iter().any(|&v| v != 0));
    let a = image::open(cfg.output.join("000000.png"))?.to_rgb8();
    let b = image::open(cfg.output.join("000005.png"))?.to_rgb8();
    assert_ne!(a, b);
    assert!(cfg.frames(&scene).is_err(), "Do not overwrite existing frame directories");
    let mut editor = Editor::new(root.path().join("Test.dream"), scene, false);
    editor.seek(0, 0.125)?;
    editor.show_recording();
    let mut app = Offscreen::new(editor, [1060, 690])?;
    app.run(4)?;
    let output = root.path().join("Stop");
    app.studio.editor.record(Settings { output: output.clone(), ..cfg })?;
    app.studio.editor.cancel_recording();
    let start = Instant::now();
    while app.studio.editor.recording_progress().is_some() {
        assert!(start.elapsed() < Duration::from_secs(30));
        app.run(2)?;
    }
    assert!(!output.exists());
    Ok(())
}

#[test]
fn camera_tracks_a_local_point_after_parent_animation_and_scrubbing() -> Result<()> {
    let mut scene = sample();
    let mut to = Entity::new(2, "Sash", Vec3::new(0., 0., -3.));
    to.parent = 1;
    scene.entities.push(to);
    let seq = &mut scene.sequences[0];
    seq.subject = Some(CameraTarget { object: 2, point: Vec3::Y, aim: 1., bias: -0.25, ..Default::default() });
    let transform = |time: f32| Keyframe {
        time,
        transform: Transform {
            position: Vec3::new(time * 2., 0., -time * 4.),
            rotation: Vec3::Y * 80. * time,
            scale: Vec3::splat(1.45),
        },
        ..Default::default()
    };
    seq.tracks.push(Track { target: 1, keys: vec![transform(0.), transform(0.25)] });
    let mut cam = Camera::default();
    seq.apply(0.125, &mut cam, &mut scene.entities);
    let first = cam.clone();
    let p = scene.entities[0].transform.matrix().transform_point3(Vec3::new(0., 1., -3.));
    let delta = p - cam.position;
    assert!(cam.forward().abs_diff_eq(delta.normalize(), 0.0001));
    assert!((cam.lens.as_ref().unwrap().focus + 0.25 - delta.length()).abs() < 0.00001);
    assert!((cam.lens.as_ref().unwrap().aperture - 0.4).abs() < 0.0001);
    seq.apply(0.25, &mut cam, &mut scene.entities);
    seq.tracks.reverse();
    seq.apply(0.125, &mut cam, &mut scene.entities);
    assert_eq!(cam, first);
    seq.subject.as_mut().unwrap().aim = 0.;
    seq.apply(0.125, &mut cam, &mut scene.entities);
    assert_eq!(cam.forward(), -Vec3::Z);
    assert!((cam.lens.unwrap().focus + 0.25 + delta.z).abs() < 0.00001);
    scene.validate()?;
    scene.sequences[0].subject.as_mut().unwrap().object = 101;
    assert!(scene.validate().is_err());
    Ok(())
}
