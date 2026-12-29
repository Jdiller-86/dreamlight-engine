//! Bounded user-authored Rhai scripts. A script only sees its local state and explicit inputs.
use crate::scene::*;
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use rhai::{AST, Engine, ImmutableString, Map, Scope};
use std::{collections::HashMap, path::Path};

pub const EXAMPLE: &str = r#"// Runs at 60 Hz in play mode. State survives between ticks.
ry += dt * 24.0;
if interact {
    state.count = (state.count ?? 0) + 1;
    message = "Activated " + state.count + " times";
    signal = "activated";
}
"#;
pub struct ScriptInput {
    pub dt: f32,
    pub time: f32,
    pub player: Vec3,
    pub interact: bool,
    pub hit: bool,
    pub score: u32,
}
#[derive(Default)]
pub struct Output {
    pub message: String,
    pub signal: String,
    pub impulse: Vec3,
}
struct Program {
    code: AST,
    state: Map,
    failed: bool,
}
pub struct Scripts {
    engine: Engine,
    programs: HashMap<Id, Program>,
}
impl Default for Scripts {
    fn default() -> Self {
        let mut engine = Engine::new();
        engine
            .set_max_operations(20_000)
            .set_max_call_levels(24)
            .set_max_expr_depths(48, 24)
            .set_max_string_size(4096)
            .set_max_array_size(1024)
            .set_max_map_size(128);
        engine.on_print(|_| {});
        engine.on_debug(|_, _, _| {});
        Self { engine, programs: HashMap::new() }
    }
}
impl Scripts {
    pub fn compile(&mut self, id: Id, source: &str) -> Result<()> {
        ensure!(source.len() <= 262144, "Script exceeds 256 KiB");
        let code = self.engine.compile(source).map_err(|e| anyhow::anyhow!("{e}"))?;
        let state = self.programs.remove(&id).map(|p| p.state).unwrap_or_default();
        self.programs.insert(id, Program { code, state, failed: false });
        Ok(())
    }
    pub fn load(root: &Path, scene: &Scene) -> Result<Self> {
        let mut scripts = Self::default();
        for e in &scene.entities {
            if !e.script.is_empty() {
                let source = std::fs::read_to_string(resolve(root, &e.script)?)?;
                scripts.compile(e.id, &source).with_context(|| format!("Script {} on {}", e.script, e.name))?;
            }
        }
        Ok(scripts)
    }
    pub fn run(&mut self, e: &mut Entity, i: &ScriptInput) -> Result<Output> {
        let Some(p) = self.programs.get_mut(&e.id) else { return Ok(Output::default()) };
        if p.failed {
            return Ok(Output::default());
        }
        let mut scope = Scope::new();
        scope
            .push_constant("dt", i.dt)
            .push_constant("time", i.time)
            .push_constant("score", i.score as i64)
            .push_constant("interact", i.interact)
            .push_constant("hit", i.hit)
            .push_constant("player_x", i.player.x)
            .push_constant("player_y", i.player.y)
            .push_constant("player_z", i.player.z)
            .push("state", std::mem::take(&mut p.state))
            .push("visible", e.visible)
            .push("x", e.transform.position.x)
            .push("y", e.transform.position.y)
            .push("z", e.transform.position.z)
            .push("rx", e.transform.rotation.x)
            .push("ry", e.transform.rotation.y)
            .push("rz", e.transform.rotation.z)
            .push("impulse_x", 0f32)
            .push("impulse_y", 0f32)
            .push("impulse_z", 0f32)
            .push("message", ImmutableString::new())
            .push("signal", ImmutableString::new());
        if let Err(err) = self.engine.run_ast_with_scope(&mut scope, &p.code) {
            p.failed = true;
            anyhow::bail!("{}: {err}", e.name);
        }
        p.state = scope.get_value("state").unwrap_or_default();
        let get = |key: &str, fallback: f32| {
            scope
                .get_value::<f32>(key)
                .or_else(|| scope.get_value::<i64>(key).map(|v| v as f32))
                .filter(|v| v.is_finite() && v.abs() < 1.0e6)
                .unwrap_or(fallback)
        };
        let position = e.transform.position;
        let rotation = e.transform.rotation;
        e.transform.position = Vec3::new(get("x", position.x), get("y", position.y), get("z", position.z));
        e.transform.rotation = Vec3::new(get("rx", rotation.x), get("ry", rotation.y), get("rz", rotation.z));
        e.visible = scope.get_value("visible").unwrap_or(e.visible);
        let string = |key| scope.get_value::<ImmutableString>(key).unwrap_or_default().to_string();
        Ok(Output {
            message: string("message"),
            signal: string("signal"),
            impulse: Vec3::new(get("impulse_x", 0.), get("impulse_y", 0.), get("impulse_z", 0.)),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn state_and_instruction_budget() {
        let mut scripts = Scripts::default();
        let mut e = Entity::new(1, "Rotor", Vec3::ZERO);
        scripts.compile(1, EXAMPLE).unwrap();
        let i = ScriptInput { dt: 0.5, time: 0., player: Vec3::ZERO, interact: true, hit: false, score: 0 };
        scripts.run(&mut e, &i).unwrap();
        let out = scripts.run(&mut e, &i).unwrap();
        assert_eq!(e.transform.rotation.y, 24.);
        assert_eq!(out.signal, "activated");
        assert!(out.message.contains('2'));
        scripts.compile(1, "loop { }").unwrap();
        assert!(scripts.run(&mut e, &i).is_err());
    }
}
