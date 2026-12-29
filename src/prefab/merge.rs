//! Compare the expanded data model. Object members and numeric vector
//! channels merge independently. Ordered lists such as rules remain atomic
//! so insertion and reordering cannot combine two different actions.
use super::*;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub id: Id,
    pub property: String,
    pub original: Option<Value>,
    pub local: Option<Value>,
}
#[derive(Debug, Serialize)]
pub struct Conflict {
    pub id: Id,
    pub property: String,
}

type Data<'a> = Option<&'a Value>;
type Visit<'a> = dyn FnMut(&str, Data<'_>, Data<'_>, Data<'_>) -> Option<Value> + 'a;
fn pointer(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn walk(path: &str, base: Data<'_>, live: Data<'_>, file: Data<'_>, visit: &mut Visit<'_>) -> Option<Value> {
    if live == base {
        return file.cloned();
    }
    if let (Some(Value::Object(b)), Some(Value::Object(l)), Some(Value::Object(f))) = (base, live, file) {
        let keys: BTreeSet<_> = b.keys().chain(l.keys()).chain(f.keys()).collect();
        let mut out = serde_json::Map::new();
        for key in keys {
            if let Some(x) = walk(&pointer(path, key), b.get(key), l.get(key), f.get(key), visit) {
                out.insert(key.clone(), x);
            }
        }
        return Some(Value::Object(out));
    }
    if let (Some(Value::Array(b)), Some(Value::Array(l)), Some(Value::Array(f))) = (base, live, file)
        && (2..=4).contains(&b.len())
        && l.len() == b.len()
        && f.len() == b.len()
        && b.iter().chain(l).chain(f).all(Value::is_number)
    {
        let mut out = Vec::with_capacity(b.len());
        for i in 0..b.len() {
            out.push(walk(&format!("{path}/{i}"), b.get(i), l.get(i), f.get(i), visit)?);
        }
        return Some(Value::Array(out));
    }
    visit(path, base, live, file)
}

pub(super) fn changes(base: &Entity, current: Option<&Entity>, out: &mut Vec<Change>) -> Result<()> {
    if current == Some(base) {
        return Ok(());
    }
    let b = serde_json::to_value(base)?;
    let local = current.map(serde_json::to_value).transpose()?;
    walk("", Some(&b), local.as_ref(), Some(&b), &mut |path, old, now, _| {
        out.push(Change {
            id: base.id,
            property: path.to_string(),
            original: old.cloned(),
            local: now.cloned(),
        });
        now.cloned()
    });
    Ok(())
}

pub(super) fn rebase(
    base: &Entity,
    current: &Entity,
    next: &Entity,
    conflicts: &mut Vec<Conflict>,
) -> Result<Entity> {
    if current == base {
        return Ok(next.clone());
    }
    if next == base || current == next {
        return Ok(current.clone());
    }
    let b = serde_json::to_value(base)?;
    let c = serde_json::to_value(current)?;
    let n = serde_json::to_value(next)?;
    let value = walk("", Some(&b), Some(&c), Some(&n), &mut |path, old, now, file| {
        if file != old && file != now {
            conflicts.push(Conflict { id: current.id, property: path.to_string() });
        }
        now.cloned()
    })
    .context("An instance cannot remove its own root")?;
    Ok(serde_json::from_value(value)?)
}

pub(super) fn restore(base: &Entity, live: &Entity, path: &str) -> Result<Entity> {
    let b = serde_json::to_value(base)?;
    let c = serde_json::to_value(live)?;
    let mut found = false;
    let value = walk("", Some(&b), Some(&c), Some(&b), &mut |key, old, now, _| {
        if key == path {
            found = true;
            old.cloned()
        } else {
            now.cloned()
        }
    });
    ensure!(found, "Override no longer exists");
    Ok(serde_json::from_value(value.context("Missing object")?)?)
}
