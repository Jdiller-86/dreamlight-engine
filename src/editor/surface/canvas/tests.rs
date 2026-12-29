use super::*;
use crate::editor::studio::Offscreen;
use egui::{Event, Modifiers};
use std::time::Instant;

fn wait(app: &mut Offscreen) -> Result<()> {
    let start = Instant::now();
    app.run(1)?;
    while !app.studio.editor.surface_ready()? || app.studio.editor.surfaces.as_ref().unwrap().publish {
        ensure!(start.elapsed().as_secs() < 20, "Material worker stalled");
        app.run(1)?;
    }
    Ok(())
}
fn key(app: &mut Offscreen, k: Key, ctrl: bool) -> Result<()> {
    let modifiers = Modifiers { ctrl, command: ctrl, ..Default::default() };
    let event = |pressed| Event::Key { key: k, physical_key: Some(k), pressed, repeat: false, modifiers };
    app.tick(vec![Event::ModifiersChanged(modifiers), event(true)], 1. / 60.)?;
    app.tick(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)], 1. / 60.)
}
fn drag(app: &mut Offscreen, a: Pos2, b: Pos2) -> Result<()> {
    let mouse = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: Mouse::Primary,
        modifiers: Modifiers::NONE,
    };
    app.tick(vec![Event::PointerMoved(a)], 1. / 60.)?;
    app.tick(vec![mouse(a, true)], 1. / 60.)?;
    app.tick(vec![Event::PointerMoved(b)], 1. / 60.)?;
    app.tick(vec![mouse(b, false)], 1. / 60.)
}
#[test]
#[ignore = "requires a graphics device"]
fn wire_move_isolate_undo_bake_and_apply() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let path = root.join("Wiring.dream");
    let mut scene = Scene::default();
    scene.entities.push(Entity::new(7, "Inspect", Vec3::ZERO).with_mesh("cube"));
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Low;
    editor.selection = Selection::Object(7);
    let mut g = Graph { side: 128, ..Graph::default() };
    let src = g.add(Op::Color { rgb: Vec3::new(0.76, 0.12, 0.06) }, Vec2::new(-315., -10.))?;
    let key_name = "Example.dlgraph";
    fs::write(root.join(key_name), serde_json::to_vec(&Document::draft(g))?)?;
    editor.show_surface(Some(key_name))?;
    let mut app = Offscreen::new(editor, [1240, 780])?;
    wait(&mut app)?;
    fn board(a: &Offscreen) -> &Workspace {
        a.studio.editor.surfaces.as_ref().unwrap()
    }
    let pin = |s| board(&app).canvas.socket(&board(&app).graph, s).0;
    let a = pin(Socket::Output(src));
    let b = pin(Socket::Input(1, 0));
    drag(&mut app, a, b)?;
    wait(&mut app)?;
    assert_eq!(board(&app).graph.node(1).unwrap().inputs[0], src);
    assert_eq!(board(&app).preview.tiles.len(), 1);
    key(&mut app, Key::Z, true)?;
    assert_eq!(board(&app).graph.node(1).unwrap().inputs[0], 0);
    key(&mut app, Key::Y, true)?;
    assert_eq!(board(&app).graph.node(1).unwrap().inputs[0], src);
    let origin = board(&app).graph.node(src).unwrap().position;
    let p = board(&app).canvas.world(origin + Vec2::new(62., 16.));
    drag(&mut app, p, p + vec2(20., -39.))?;
    assert_eq!(board(&app).selected, src);
    assert!(board(&app).graph.node(src).unwrap().position.y < origin.y - 10.);
    key(&mut app, Key::Space, false)?;
    wait(&mut app)?;
    assert_eq!(board(&app).solo, Some(src));
    key(&mut app, Key::Escape, false)?;
    assert!(board(&app).solo.is_none());
    key(&mut app, Key::D, true)?;
    assert_eq!(board(&app).graph.nodes.len(), 3);
    key(&mut app, Key::Delete, false)?;
    assert_eq!(board(&app).graph.nodes.len(), 2);
    key(&mut app, Key::S, true)?;
    wait(&mut app)?;
    let published = Document::read(root, key_name)?;
    assert_eq!(board(&app).graph, published.graph);
    assert!(!app.studio.editor.dirty());
    assert!(published.bake.is_some());
    key(&mut app, Key::Enter, true)?;
    app.run(2)?;
    assert!(app.studio.editor.surfaces.is_none());
    assert_eq!(app.studio.editor.scene.get(7).unwrap().mesh.as_ref().unwrap().surface.maps, key_name);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene);
    app.studio.editor.show_surface(Some(key_name))?;
    wait(&mut app)?;
    assert_eq!(board(&app).graph, published.graph);
    assert_eq!(board(&app).preview.tiles.len(), 1);
    key(&mut app, Key::F, true)?;
    app.tick(vec![Event::Text("color".into())], 1. / 60.)?;
    key(&mut app, Key::Enter, false)?;
    app.run(2)?;
    assert_eq!(board(&app).selected, src);
    assert!(board(&app).canvas.zoom >= 1.);
    assert!(!app.studio.editor.dirty());
    Ok(())
}

#[test]
fn links_pass_between_intervening_nodes() {
    let cards = [
        Rect::from_min_size(pos2(100., -35.), vec2(120., 90.)),
        Rect::from_min_size(pos2(100., 112.), vec2(120., 90.)),
        Rect::from_min_size(pos2(300., 10.), vec2(120., 64.)),
    ];
    let path = wire_path(pos2(0., 0.), pos2(555., 68.), 1., &cards);
    assert_eq!(path.len(), 6);
    for rect in cards {
        for i in 0..64 {
            let x = rect.left() + rect.width() * i as f32 / 64.;
            let span = path.windows(2).find(|e| x >= e[0].x && x <= e[1].x).unwrap();
            assert_eq!(span[0].y, span[1].y);
            assert!(!rect.expand(5.).contains(pos2(x, span[0].y)));
        }
    }
}
