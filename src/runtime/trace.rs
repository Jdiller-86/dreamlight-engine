//! Bounded record of event routing. Keep the authored connection with the
//! entry so a replay can still be read after an object is changed or deleted.
use super::{Action, Id, Rule, Trigger};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
pub const REMEMBER: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Fired,
    Condition,
    Used,
    QueueFull,
    CycleLimit,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub time: f32,
    pub source: Id,
    pub connection: usize,
    pub event: Trigger,
    pub action: Action,
    pub target: Id,
    pub name: String,
    pub outcome: Outcome,
    pub value: Option<f32>,
    fingerprint: String,
}
impl Entry {
    pub fn matches(&self, id: Id, i: usize, rule: &Rule) -> bool {
        self.source == id
            && self.connection == i
            && self.event == rule.when
            && self.action == rule.action
            && self.target == rule.target
            && self.name.chars().eq(label(rule).chars().take(144))
            && self.fingerprint == fingerprint(rule)
    }
}
// Moving a card doesn't change the behavior. Changed arguments, gate or delay do.
fn fingerprint(rule: &Rule) -> String {
    let mut behavioral = rule.clone();
    behavioral.diagram = Default::default();
    blake3::hash(&serde_json::to_vec(&behavioral).expect("Serializable rule")).to_hex()[..24].to_owned()
}
fn label(rule: &Rule) -> &str {
    if !rule.text.is_empty() {
        &rule.text
    } else if !rule.event.is_empty() {
        &rule.event
    } else {
        &rule.variable
    }
}
#[derive(Default)]
pub struct Trace {
    pub entries: VecDeque<Entry>,
    pub dropped: u64,
}
impl Trace {
    pub(super) fn add(
        &mut self,
        time: f32,
        source: Id,
        i: usize,
        rule: &Rule,
        outcome: Outcome,
        value: Option<f32>,
    ) {
        if self.entries.len() >= REMEMBER {
            self.entries.pop_front();
            self.dropped += 1;
        }
        self.entries.push_back(Entry {
            time,
            source,
            connection: i,
            event: rule.when,
            action: rule.action,
            target: rule.target,
            name: label(rule).chars().take(144).collect(),
            outcome,
            value,
            fingerprint: fingerprint(rule),
        });
    }
}
