use anyhow::Result;
use dreamlight::{
    prefab::{self, IdMap},
    project,
    scene::*,
};
use glam::Vec3;
use std::fs;

const ASSET: &str = "Lamp.prefab";
fn setup() -> Result<(tempfile::TempDir, Scene)> {
    let dir = tempfile::tempdir()?;
    let mut a = Entity::new(10, "Lamp", Vec3::X).with_mesh("cube");
    let mut b = Entity::new(20, "Bulb", Vec3::Y);
    b.parent = 10;
    b.light = Some(Light::default());
    a.rules.push(Rule { target: 20, ..Default::default() });
    a.agent = Some(Agent { target: 20, ..Default::default() });
    // Child first deliberately. Source id and array index are independent.
    let mut s = Scene { entities: vec![b, a], terrain: None, ..Default::default() };
    prefab::save_linked(&mut s, dir.path(), ASSET, 10)?;
    let id = prefab::place(&mut s, dir.path(), ASSET, Vec3::Z * 7.)?;
    assert_eq!(id, 22);
    assert_eq!(s.get(22).unwrap().rules[0].target, 21);
    assert_eq!(s.get(22).unwrap().agent.as_ref().unwrap().target, 21);
    assert_eq!(s.get(21).unwrap().parent, 22);
    Ok((dir, s))
}

#[test]
fn rebase_changes_only_unmodified_fields_and_reports_real_conflicts() -> Result<()> {
    let (dir, mut s) = setup()?;
    let light = s.get_mut(21).unwrap().light.as_mut().unwrap();
    light.intensity = 333.;
    light.color.x = 0.45;
    let t = &mut s.get_mut(22).unwrap().transform;
    t.rotation.y = 35.;
    let placement = t.clone();
    let mut f = prefab::read(dir.path(), ASSET)?;
    let new = f[0].light.as_mut().unwrap();
    new.color.y = 0.08;
    new.intensity = 1.75;
    new.range = 6.5;
    f[1].name = "Lamp and bracket".into();
    f.reverse();
    fs::write(dir.path().join(ASSET), serde_json::to_vec_pretty(&f)?)?;
    let report = prefab::refresh(&mut s, dir.path(), 21)?;
    assert_eq!(report.instances, 2);
    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(report.conflicts[0].property, "/light/intensity");
    assert_eq!(report.conflicts[0].id, 21);
    let world = s.get(22).unwrap();
    assert_eq!(world.name, "Lamp and bracket");
    assert_eq!(world.transform, placement);
    assert_eq!(world.rules[0].target, 21);
    let changed = s.get(21).unwrap().light.as_ref().unwrap();
    assert_eq!(changed.color.x, 0.45);
    assert_eq!(changed.color.y, 0.08);
    assert_eq!(changed.range, 6.5);
    assert_eq!(changed.intensity, 333.);
    assert_eq!(s.get(20).unwrap().light.as_ref().unwrap().intensity, 1.75);
    assert_eq!(prefab::inspect(&s, 22)?.overrides.len(), 2);
    prefab::revert_property(&mut s, 21, "/light/color/0")?;
    assert_eq!(prefab::inspect(&s, 21)?.overrides.len(), 1);
    let mut copy = Scene::decode(&s.encode()?)?;
    assert_eq!(s, copy);
    prefab::revert(&mut copy, 21)?;
    assert_eq!(copy.get(22).unwrap().transform, placement);
    assert!(prefab::inspect(&copy, 22)?.overrides.is_empty());
    Ok(())
}

#[test]
fn publishing_an_added_child_rebinds_each_light_and_keeps_local_placement() -> Result<()> {
    let (dir, mut s) = setup()?;
    let mut c = Entity::new(75, "Bracket", Vec3::X).with_mesh("cube");
    c.parent = 22;
    c.rules.push(Rule { target: 21, ..Default::default() });
    s.entities.push(c);
    s.get_mut(22).unwrap().rules[0].target = 75;
    s.get_mut(10).unwrap().name = "Personal".into();
    let prior = s.clone();
    let preview = prefab::preview_publish(&s, dir.path(), 75);
    assert!(preview.is_err()); // An unlinked child is not the root.
    let preview = prefab::preview_publish(&s, dir.path(), 22)?;
    assert_eq!(preview.added, 1);
    assert_eq!(s, prior);
    let report = prefab::publish(&mut s, dir.path(), 22)?;
    assert_eq!(report.added, 1);
    assert_eq!(s.get(10).unwrap().name, "Personal");
    let source = s.get(10).unwrap().rules[0].target;
    assert_ne!(source, 75);
    assert_eq!(s.get(source).unwrap().parent, 10);
    assert_eq!(s.get(source).unwrap().rules[0].target, 20);
    assert_eq!(s.get(75).unwrap().rules[0].target, 21);
    assert_eq!(s.get(22).unwrap().transform.position, Vec3::Z * 7.);
    assert!(prefab::inspect(&s, 75)?.overrides.is_empty());
    let third = prefab::place(&mut s, dir.path(), ASSET, Vec3::Z)?;
    let child = s.get(third).unwrap().rules[0].target;
    let bulb = s.get(third).unwrap().agent.as_ref().unwrap().target;
    assert_eq!(s.get(child).unwrap().rules[0].target, bulb);
    assert_eq!(s.get(bulb).unwrap().parent, third);
    Ok(())
}

#[test]
fn deleted_overrides_reserve_ids_and_follow_duplication() -> Result<()> {
    let (dir, mut s) = setup()?;
    s.entities.retain(|e| e.id != 21);
    s.get_mut(22).unwrap().rules.clear();
    s.get_mut(22).unwrap().agent = None;
    let dup = project::duplicate(&mut s, 22)?;
    let reserved = s.next_id();
    assert_eq!(prefab::inspect(&s, dup)?.instances, 3);
    assert!(prefab::inspect(&s, dup)?.overrides.iter().any(|x| x.local.is_none()));
    let mut copy = Scene::decode(&s.encode()?)?;
    prefab::revert(&mut copy, dup)?;
    assert!(copy.get(21).is_none());
    let child = copy.get(dup).unwrap().rules[0].target;
    assert!(child < reserved);
    assert_eq!(copy.get(child).unwrap().parent, dup);
    prefab::unlink(&mut copy, child)?;
    assert!(!prefab::linked(&copy, dup));
    assert_eq!(prefab::inspect(&copy, 22)?.instances, 2);
    let path = dir.path().join("level.dream");
    copy.save(&path)?;
    let pack = dir.path().join("level.dlpak");
    project::pack(&path, &pack)?;
    let mounted = project::unpack(&pack)?;
    assert!(mounted.path.parent().unwrap().join(ASSET).is_file());
    assert_eq!(copy, Scene::load(&mounted.path)?);
    Ok(())
}

#[test]
fn source_removals_keep_local_edits_and_external_targets() -> Result<()> {
    let (dir, mut scene) = setup()?;
    let mut external = Entity::new(51, "External", Vec3::Z);
    external.rules.push(Rule { target: 20, ..Default::default() });
    scene.entities.push(external);
    scene.get_mut(21).unwrap().name = "Changed bulb".into();
    let third = project::duplicate(&mut scene, 22)?;
    prefab::revert(&mut scene, third)?;
    let other = scene.get(third).unwrap().rules[0].target;
    let mut batch = prefab::read(dir.path(), ASSET)?;
    batch.retain(|e| e.id == 10);
    batch[0].rules.clear();
    batch[0].agent = None;
    fs::write(dir.path().join(ASSET), serde_json::to_vec(&batch)?)?;
    let r = prefab::refresh(&mut scene, dir.path(), 10)?;
    assert_eq!(r.detached, vec![20, 21]);
    assert_eq!(r.removed, 1);
    assert!(scene.get(other).is_none());
    assert!(!prefab::linked(&scene, 20));
    assert_eq!(scene.get(21).unwrap().name, "Changed bulb");
    assert_eq!(scene.get(51).unwrap().rules[0].target, 20);
    Ok(())
}

#[test]
fn reject_bad_templates_and_stale_writes_without_modifying_the_scene() -> Result<()> {
    let (dir, mut s) = setup()?;
    let original = s.clone();
    let mut batch = prefab::read(dir.path(), ASSET)?;
    let ids = IdMap::from([(10, 10), (20, 21)]);
    assert!(prefab::associate(&mut s, ASSET, &batch, ids).is_err());
    assert!(prefab::place(&mut s, dir.path(), "../Lamp.prefab", Vec3::ZERO).is_err());
    batch[0].name = "New external edit".into();
    let path = dir.path().join(ASSET);
    fs::write(&path, serde_json::to_vec(&batch)?)?;
    assert!(prefab::publish(&mut s, dir.path(), 10).is_err());
    assert_eq!(prefab::read(dir.path(), ASSET)?, batch);
    batch[0].transform.scale = Vec3::ZERO;
    fs::write(&path, serde_json::to_vec(&batch)?)?;
    assert!(prefab::refresh(&mut s, dir.path(), 22).is_err());
    batch[0].id = 10;
    fs::write(&path, serde_json::to_vec(&batch)?)?;
    assert!(prefab::refresh(&mut s, dir.path(), 22).is_err());
    assert_eq!(s, original);
    Ok(())
}

#[test]
#[ignore = "headless GPU"]
fn studio_places_inspects_shares_and_undoes_with_one_command_per_transaction() -> Result<()> {
    use dreamlight::editor::{Command, Editor, Selection, studio::Offscreen};
    let (dir, s) = setup()?;
    let path = dir.path().join("Group.dream");
    s.save(&path)?;
    let mut editor = Editor::new(path.clone(), s, false);
    editor.selection = Selection::Object(22);
    editor.options.quality = Quality::Low;
    let mut app = Offscreen::new(editor, [1360, 900])?;
    app.run(4)?;
    let send = |app: &mut Offscreen, c: Command| -> Result<()> {
        app.studio.editor.requested = Some(c);
        app.run(3)
    };
    send(&mut app, Command::Asset(ASSET.into()))?;
    let new = app.studio.editor.selection.id();
    assert_eq!(prefab::inspect(&app.studio.editor.scene, new)?.instances, 3);
    app.studio.editor.scene.get_mut(new).unwrap().name = "Signal".into();
    send(&mut app, Command::ReviewPrefab(true))?;
    assert_eq!(app.studio.editor.scene.get(10).unwrap().name, "Lamp");
    send(&mut app, Command::ConfirmPrefab)?;
    assert_eq!(app.studio.editor.scene.get(10).unwrap().name, "Signal");
    send(&mut app, Command::Undo)?;
    assert_eq!(app.studio.editor.scene.get(10).unwrap().name, "Lamp");
    assert!(prefab::changed(&app.studio.editor.scene, dir.path(), 10)?);
    send(&mut app, Command::ReviewPrefab(false))?;
    send(&mut app, Command::ConfirmPrefab)?;
    assert_eq!(app.studio.editor.scene.get(10).unwrap().name, "Signal");
    send(&mut app, Command::Duplicate)?;
    let extra = app.studio.editor.selection.id();
    assert_eq!(prefab::inspect(&app.studio.editor.scene, extra)?.instances, 4);
    send(&mut app, Command::ResetOverride(extra, "/name".into()))?;
    assert_eq!(app.studio.editor.scene.get(extra).unwrap().name, "Signal");
    send(&mut app, Command::Delete)?;
    assert_eq!(prefab::inspect(&app.studio.editor.scene, new)?.instances, 3);
    send(&mut app, Command::Undo)?;
    assert_eq!(prefab::inspect(&app.studio.editor.scene, extra)?.instances, 4);
    app.studio.editor.save()?;
    assert_eq!(Scene::load(&path)?, app.studio.editor.scene);
    Ok(())
}
