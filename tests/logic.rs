use anyhow::Result;
use dreamlight::{
    physics::STEP,
    runtime::{
        Game, Input,
        trace::{Outcome, REMEMBER},
    },
    scene::*,
};
use glam::Vec3;
use std::path::Path;
fn start(rules: Vec<Rule>) -> Result<Game> {
    let mut console = Entity::new(10, "Console", Vec3::ZERO);
    console.rules = rules;
    Game::start(&Scene { terrain: None, entities: vec![console], ..Default::default() }, Path::new("."), None)
}
fn listen(name: &str, action: Action) -> Rule {
    Rule { when: Trigger::Signal, event: name.into(), action, ..Default::default() }
}
#[test]
fn trace_explains_a_gate_and_holds_its_value_for_delayed_dispatch() -> Result<()> {
    let mut g = start(vec![
        Rule { text: "level".into(), value: 2., ..listen("charge", Action::SetVariable) },
        Rule { delay: 0.08, once: true, variable: "level".into(), minimum: 1., ..listen("run", Action::Hide) },
        Rule { text: "level".into(), value: 0., ..listen("drain", Action::SetVariable) },
    ])?;
    g.signal("run");
    let first = &g.logic_trace().entries[0];
    assert_eq!(first.outcome, Outcome::Condition);
    assert_eq!(first.value, Some(0.));
    g.signal("charge");
    g.advance(STEP, Input::default());
    assert_eq!(g.variables()["level"], 2.);
    g.signal("run");
    g.signal("run");
    g.signal("drain");
    g.advance(STEP, Input::default());
    assert_eq!(g.variables()["level"], 0.);
    assert!(g.scene.get(10).unwrap().visible);
    assert_eq!(g.logic_trace().entries[2].outcome, Outcome::Used);
    for _ in 0..6 {
        g.advance(STEP, Input::default());
    }
    assert!(!g.scene.get(10).unwrap().visible);
    let mut trace = g.take_logic_trace();
    let last = trace.entries.pop_back().unwrap();
    assert!(last.matches(10, 1, &g.scene.get(10).unwrap().rules[1]));
    assert_eq!(last.outcome, Outcome::Fired);
    assert_eq!(last.value, Some(2.));
    assert!(last.time >= 0.08 && g.logic_trace().entries.is_empty());
    Ok(())
}
#[test]
fn recursive_signal_diagnostics_are_bounded() -> Result<()> {
    let mut g = start(vec![Rule { text: "repeat".into(), ..listen("repeat", Action::Signal) }])?;
    for _ in 0..3 {
        g.signal("repeat");
        g.advance(STEP, Input::default());
    }
    assert_eq!(g.logic_trace().entries.len(), REMEMBER);
    assert_eq!(g.logic_trace().dropped, 3 * 257 - REMEMBER as u64);
    assert_eq!(g.logic_trace().entries.back().unwrap().outcome, Outcome::CycleLimit);
    assert_eq!(g.diagnostics.len(), 3);
    Ok(())
}

#[test]
fn report_ignores_layout_changes_but_detects_edited_conditions() -> Result<()> {
    use dreamlight::editor::Editor;
    let mut game = start(vec![listen("on", Action::Show)])?;
    game.signal("on");
    game.advance(STEP, Input::default());
    let record = game.logic_trace().entries.back().unwrap();
    let mut rule = game.scene.entities[0].rules[0].clone();
    rule.diagram.input = Some(glam::Vec2::new(-64., 104.));
    assert!(record.matches(10, 0, &rule));
    rule.minimum = 10.;
    rule.variable = "health".into();
    assert!(!record.matches(10, 0, &rule));
    let dir = tempfile::tempdir()?;
    let report = dir.path().join("events.json");
    let mut e = Editor::new(dir.path().join("Game.dream"), game.scene.clone(), false);
    let mut data = serde_json::json!({"logic":[record],"scene":game.scene.name,"variables":{"a":1.}});
    std::fs::write(&report, serde_json::to_vec(&data)?)?;
    e.import_logic_trace(&report)?;
    assert_eq!(e.scene, game.scene);
    data["scene"] = "Unrelated".into();
    std::fs::write(&report, serde_json::to_vec(&data)?)?;
    assert!(e.import_logic_trace(&report).is_err());
    assert_eq!(e.scene, game.scene);
    Ok(())
}
