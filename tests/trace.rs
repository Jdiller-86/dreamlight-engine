use anyhow::Result;
use dreamlight::{
    render::{GeometryCost, GpuTimes, RenderStats},
    scene::{Camera, Quality},
    trace::{self, Clock, Frame},
};

#[test]
fn frame_trace_preserves_views_and_ranks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("frames.jsonl");
    let stats = RenderStats {
        draws: 72,
        triangles: 18029,
        shadow_triangles: 65423,
        cpu_ms: 2.381,
        size: [1920, 1080],
        ..Default::default()
    };
    let pose = Camera { yaw: 67., pitch: -77., ..Default::default() };
    let mut f = Frame::capture(&stats, "Grove", Quality::High, &pose);
    f.gpu = Some(GpuTimes { total: 4.38, ..Default::default() });
    f.ms = 13.42;
    f.submit = 3.90;
    f.tick = 101;
    f.checkpoint = "A crossing".into();
    let rows = (1..=300)
        .map(|id| GeometryCost {
            id,
            name: format!("Grove {id}"),
            source: format!("grove{}/tree.glb", id % 2),
            shadows: [u64::from(id) * 7, 2, 1],
            lod: [350 - u64::from(id), 0, 0],
            ..Default::default()
        })
        .collect::<Vec<_>>();
    f.attach_objects(Some(&rows));
    let mut other = f.clone();
    other.tick += 1;
    other.gpu = None;
    other.objects.clear();
    trace::save(&path, &[f, other])?;
    let frames = trace::load(&path)?;
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].camera, Some(pose));
    assert_eq!(frames[0].clock, Clock::Replay);
    assert_eq!(frames[0].objects.len(), 300);
    let family = frames[0].by_asset();
    assert_eq!(family.len(), 2);
    assert_eq!(family[0].id, 300);
    assert_eq!(family[0].casters(), (150 * 151) * 7 + 150 * 3);
    assert_eq!(family[1].source, "grove1/tree.glb");
    assert_eq!(frames[0].objects[0].id, 300);
    assert_eq!(frames[0].objects[0].casters(), 2103);
    assert!(frames[1].objects.is_empty() && frames[1].gpu.is_none());
    Ok(())
}

#[test]
fn previous_reports_are_readable_and_corrupt_data_is_rejected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("old.jsonl");
    let mut row = serde_json::json!({"tick":4, "position":[1,2,3], "ms":13, "submit":2,"encode":1,
        "gpu":{"geometry":5.7},"tris":546,"shadows":0,"draws":14});
    std::fs::write(&path, row.to_string())?;
    let imported = trace::load(&path)?;
    assert!(imported[0].camera.is_none());
    assert_eq!(imported[0].gpu.unwrap().geometry, 5.7);
    for (k, v) in [
        ("camera", serde_json::json!({"near":-1.0})),
        ("submit", serde_json::json!(-0.1)),
        ("gpu", serde_json::json!({"total":-12.})),
        ("camera", serde_json::json!({"position":[0,0,1e22]})),
    ] {
        let before = row.clone();
        row[k] = v;
        std::fs::write(&path, row.to_string())?;
        assert!(trace::load(&path).is_err());
        row = before;
    }
    std::fs::write(&path, format!("{row}\n{{"))?;
    assert!(trace::load(&path).is_err());
    std::fs::write(&path, vec![b' '; 1_048_577])?;
    assert!(trace::load(&path).is_err());
    Ok(())
}
