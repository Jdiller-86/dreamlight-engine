//! Linked prefabs. The live hierarchy stays fully expanded so a game or
//! renderer never needs to resolve a template. Store one shared baseline
//! per source and map its stable local ids into each scene instance.
use crate::{project, scene::*};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
};

mod merge;
pub use merge::{Change, Conflict};
pub type IdMap = BTreeMap<Id, Id>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub asset: String,
    pub baseline: Vec<Entity>,
    pub instances: Vec<IdMap>,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub instances: usize,
    pub updated: usize,
    pub added: usize,
    pub removed: usize,
    pub detached: Vec<Id>,
    pub conflicts: Vec<Conflict>,
}

#[derive(Debug, Serialize)]
pub struct Inspection {
    pub asset: String,
    pub root: Id,
    pub members: usize,
    pub instances: usize,
    pub overrides: Vec<Change>,
}

impl Source {
    pub fn root(&self) -> Id {
        self.baseline.iter().find(|e| e.parent == 0).map_or(0, |e| e.id)
    }
    pub fn roots(&self) -> impl Iterator<Item = Id> + '_ {
        let local = self.root();
        self.instances.iter().filter_map(move |ids| ids.get(&local).copied())
    }
    fn index(&self, id: Id) -> Option<usize> {
        self.instances.iter().position(|map| map.values().any(|&i| i == id))
    }
}

fn valid_asset(key: &str) -> Result<()> {
    project::portable(key)?;
    ensure!(project::ext(key) == "prefab", "Expected a .prefab source");
    Ok(())
}

fn check(template: &[Entity]) -> Result<Id> {
    ensure!(!template.is_empty() && template.len() <= MAX_ENTITIES, "Invalid prefab size");
    let local: HashSet<_> = template.iter().map(|e| e.id).collect();
    ensure!(
        local.len() == template.len() && local.iter().all(|&id| id != 0 && id < 16_000_000),
        "Repeated or invalid prefab id"
    );
    let mut roots = template.iter().filter(|e| e.parent == 0);
    let root = roots.next().context("Prefab has no root")?;
    ensure!(roots.next().is_none(), "A prefab needs one root");
    ensure!(
        root.scatter.as_ref().is_none_or(|s| s.on_mesh.is_none()),
        "Include the supporting mesh in the prefab"
    );
    // Only a reasonably shallow, rooted hierarchy can be expanded.
    let parents: HashMap<_, _> = template.iter().map(|e| (e.id, e.parent)).collect();
    for e in template {
        let mut p = e.parent;
        for _ in 0..64 {
            if p == 0 {
                break;
            }
            p = *parents.get(&p).context("Missing prefab parent")?;
        }
        ensure!(p == 0, "Cyclic or too deeply nested prefab");
    }
    Ok(root.id)
}

pub(crate) fn validate(scene: &Scene, live: &HashSet<Id>) -> Result<()> {
    let mut files = HashSet::new();
    let mut linked = HashSet::new();
    for link in &scene.prefabs {
        valid_asset(&link.asset)?;
        ensure!(files.insert(&link.asset) && !link.instances.is_empty(), "Invalid prefab source group");
        let root = check(&link.baseline)?;
        for members in &link.instances {
            ensure!(
                members.len() == link.baseline.len()
                    && link.baseline.iter().all(|e| members.contains_key(&e.id)),
                "Incomplete prefab id map"
            );
            ensure!(live.contains(&members[&root]), "Missing prefab instance root");
            // A deleted member's id stays reserved until reset or unlink.
            for &id in members.values() {
                ensure!(
                    id > 0 && id < 16_000_000 && linked.insert(id),
                    "Invalid or overlapping instance id {id}"
                );
            }
        }
    }
    ensure!(linked.len() <= MAX_ENTITIES, "Too many linked objects");
    Ok(())
}

fn find(scene: &Scene, id: Id) -> Result<(usize, usize)> {
    scene
        .prefabs
        .iter()
        .enumerate()
        .find_map(|(i, s)| s.index(id).map(|k| (i, k)))
        .context("Select a linked object")
}

pub fn linked(scene: &Scene, id: Id) -> bool {
    find(scene, id).is_ok()
}

pub fn read(root: &Path, asset: &str) -> Result<Vec<Entity>> {
    valid_asset(asset)?;
    let batch: Vec<Entity> = serde_json::from_slice(&fs::read(resolve(root, asset)?)?)
        .with_context(|| format!("Reading {asset}"))?;
    check(&batch)?;
    Ok(batch)
}

/// Rewrite all runtime object links together, including references to siblings.
pub(crate) fn remap(e: &mut Entity, map: &IdMap) {
    let at = |id| map.get(&id).copied().unwrap_or(0);
    e.id = at(e.id);
    e.parent = at(e.parent);
    for r in &mut e.rules {
        r.target = at(r.target);
    }
    if let Some(a) = &mut e.agent {
        a.target = at(a.target);
    }
}

fn projected(item: &Entity, map: &IdMap, current: Option<&Entity>) -> Entity {
    let mut e = item.clone();
    remap(&mut e, map);
    // A root's placement is defined by the scene. Transforms below it
    // are normal overridable fields.
    if item.parent == 0
        && let Some(world) = current
    {
        e.parent = world.parent;
        e.transform = world.transform.clone();
    }
    e
}

pub fn inspect(scene: &Scene, id: Id) -> Result<Inspection> {
    let (i, k) = find(scene, id)?;
    let source = &scene.prefabs[i];
    let map = &source.instances[k];
    let mut overrides = vec![];
    for e in &source.baseline {
        let object = map[&e.id];
        let live = scene.get(object);
        merge::changes(&projected(e, map, live), live, &mut overrides)?;
    }
    Ok(Inspection {
        asset: source.asset.clone(),
        root: map[&source.root()],
        members: map.len(),
        instances: source.instances.len(),
        overrides,
    })
}

fn bind(scene: &mut Scene, asset: &str, template: Vec<Entity>, ids: IdMap) -> Result<Id> {
    valid_asset(asset)?;
    let root = *ids.get(&check(&template)?).context("Missing instance root")?;
    if let Some(group) = scene.prefabs.iter_mut().find(|s| s.asset == asset) {
        ensure!(group.baseline == template, "The source changed. Update its existing instances first.");
        group.instances.push(ids);
    } else {
        scene.prefabs.push(Source { asset: asset.into(), baseline: template, instances: vec![ids] });
    }
    Ok(root)
}

/// Link objects that have already been placed, for example by a level generator.
pub fn associate(scene: &mut Scene, asset: &str, template: &[Entity], ids: IdMap) -> Result<Id> {
    let mut draft = scene.clone();
    ensure!(ids.values().all(|id| draft.get(*id).is_some()), "Missing object to link");
    let root = bind(&mut draft, asset, template.to_vec(), ids)?;
    draft.validate()?;
    *scene = draft;
    Ok(root)
}

pub fn place(scene: &mut Scene, root: &Path, asset: &str, position: Vec3) -> Result<Id> {
    let batch = read(root, asset)?;
    let mut draft = scene.clone();
    let start = draft.next_id();
    let id = project::instantiate(&mut draft, &batch, position)?;
    let ids = batch.iter().enumerate().map(|(k, e)| (e.id, start + k as Id)).collect();
    ensure!(bind(&mut draft, asset, batch, ids)? == id, "Unexpected prefab root");
    draft.validate()?;
    *scene = draft;
    Ok(id)
}

pub fn save_linked(scene: &mut Scene, root: &Path, asset: &str, id: Id) -> Result<()> {
    valid_asset(asset)?;
    let path = root.join(asset);
    let folder = path.parent().context("Expected a project folder")?.canonicalize()?;
    ensure!(folder.starts_with(root.canonicalize()?), "Prefab must be saved in the project");
    ensure!(!path.exists(), "Choose a new prefab name, or update the existing link");
    let batch = project::template(scene, id)?;
    let ids = batch.iter().map(|e| (e.id, e.id)).collect();
    let mut draft = scene.clone();
    bind(&mut draft, asset, batch.clone(), ids)?;
    draft.validate()?;
    atomic_write(&path, &serde_json::to_vec_pretty(&batch)?)?;
    *scene = draft;
    Ok(())
}

pub fn unlink(scene: &mut Scene, member: Id) -> Result<()> {
    let (i, k) = find(scene, member)?;
    scene.prefabs[i].instances.remove(k);
    if scene.prefabs[i].instances.is_empty() {
        scene.prefabs.remove(i);
    }
    Ok(())
}

pub(crate) fn deleted(scene: &mut Scene, group: &HashSet<Id>) {
    for s in &mut scene.prefabs {
        let root = s.root();
        s.instances.retain(|m| !group.contains(&m[&root]));
    }
    scene.prefabs.retain(|s| !s.instances.is_empty());
}

pub(crate) fn duplicate_links(scene: &mut Scene, remap: &IdMap) -> Result<()> {
    let mut next = scene.next_id();
    for source in &mut scene.prefabs {
        let root = source.root();
        let mut extra = vec![];
        for ids in &source.instances {
            if !remap.contains_key(&ids[&root]) {
                continue;
            }
            let mut new = IdMap::new();
            for (&local, world) in ids {
                let value = if let Some(mapped) = remap.get(world) { *mapped } else { allocate(&mut next)? };
                new.insert(local, value);
            }
            extra.push(new);
        }
        source.instances.extend(extra);
    }
    Ok(())
}

pub fn revert_property(scene: &mut Scene, id: Id, path: &str) -> Result<()> {
    let (i, k) = find(scene, id)?;
    let link = &scene.prefabs[i];
    let map = &link.instances[k];
    let e = link.baseline.iter().find(|e| map[&e.id] == id).context("Missing linked object")?;
    let mut draft = scene.clone();
    let current = draft.get_mut(id).context("Restore the instance to bring back a deleted member")?;
    *current = merge::restore(&projected(e, map, Some(current)), current, path)?;
    draft.validate()?;
    *scene = draft;
    Ok(())
}

pub fn revert(scene: &mut Scene, member: Id) -> Result<()> {
    let (i, k) = find(scene, member)?;
    let link = &scene.prefabs[i];
    let map = &link.instances[k];
    let mut draft = scene.clone();
    for e in &link.baseline {
        let object = map[&e.id];
        let base = projected(e, map, scene.get(object));
        if let Some(current) = draft.get_mut(object) {
            *current = base;
        } else {
            draft.entities.push(base);
        }
    }
    draft.validate()?;
    *scene = draft;
    Ok(())
}

fn allocate(next: &mut Id) -> Result<Id> {
    let id = *next;
    ensure!(id > 0 && id < 16_000_000, "No object ids available");
    *next += 1;
    Ok(id)
}

/// Keep edited members, local children and external references intact when
/// the source drops part of its hierarchy. Unchanged and unused members can
/// be removed. Retention follows parent, rule and target links transitively.
fn retire(scene: &mut Scene, candidates: HashSet<Id>, mut keep: Vec<Id>, report: &mut Report) {
    if candidates.is_empty() {
        return;
    }
    for t in &scene.sequences {
        if let Some(c) = &t.subject {
            keep.push(c.object);
        }
        keep.extend(t.tracks.iter().map(|t| t.target));
        keep.extend(t.sounds.iter().map(|m| m.source));
    }
    if let Some(t) = &scene.terrain {
        for b in &t.biomes {
            keep.extend([b.anchor, b.cover.projection.source]);
        }
    }
    let mut removed = candidates.clone();
    let mut outgoing = HashMap::new();
    for e in &scene.entities {
        let push = |ids: &mut Vec<Id>| {
            ids.push(e.parent);
            ids.extend(e.rules.iter().map(|r| r.target));
            if let Some(a) = &e.agent {
                ids.push(a.target);
            }
        };
        if candidates.contains(&e.id) {
            push(outgoing.entry(e.id).or_default());
        } else {
            push(&mut keep);
        }
    }
    while let Some(id) = keep.pop() {
        if removed.remove(&id)
            && let Some(next) = outgoing.remove(&id)
        {
            keep.extend(next);
        }
    }
    report.detached.extend(candidates.difference(&removed).copied());
    report.detached.sort_unstable();
    report.removed += removed.len();
    scene.entities.retain(|e| !removed.contains(&e.id));
}

fn reconcile(
    scene: &mut Scene,
    group: usize,
    template: Vec<Entity>,
    authored: Option<(usize, IdMap)>,
) -> Result<Report> {
    let mut next = scene.next_id();
    let source = &mut scene.prefabs[group];
    let root = check(&template)?;
    ensure!(source.root() == root, "Source root id changed. Unlink or restore the original root.");
    let mut report = Report { instances: source.instances.len(), ..Default::default() };
    let mut retiring = HashSet::new();
    let mut keep = vec![];
    let slots: HashMap<_, _> = scene.entities.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
    let previous: HashMap<_, _> = source.baseline.iter().map(|e| (e.id, e)).collect();
    for (index, map) in source.instances.iter_mut().enumerate() {
        let mut mapping = IdMap::new();
        if let Some((owner, ids)) = &authored
            && *owner == index
        {
            // The publishing instance is already in its final state.
            // Retain world placement and links to objects outside this asset.
            *map = ids.clone();
            continue;
        }
        let mut missing = HashSet::new();
        for e in &template {
            let id = match map.get(&e.id) {
                Some(&id) => {
                    if !slots.contains_key(&id) {
                        missing.insert(e.id);
                    }
                    id
                }
                None => allocate(&mut next)?,
            };
            mapping.insert(e.id, id);
        }
        if !missing.is_empty() {
            // Do not create new children beneath a locally deleted parent.
            loop {
                let n = missing.len();
                for e in &template {
                    if !map.contains_key(&e.id) && missing.contains(&e.parent) {
                        missing.insert(e.id);
                    }
                }
                if n == missing.len() {
                    break;
                }
            }
        }
        for old in &source.baseline {
            let id = map[&old.id];
            if !mapping.contains_key(&old.id)
                && let Some(&pos) = slots.get(&id)
            {
                retiring.insert(id);
                if projected(old, map, None) != scene.entities[pos] {
                    keep.push(id);
                }
            }
        }
        for e in &template {
            if missing.contains(&e.id) {
                continue;
            }
            let id = mapping[&e.id];
            if let Some(&i) = slots.get(&id) {
                let live = &mut scene.entities[i];
                let prior = projected(previous[&e.id], map, Some(live));
                let incoming = projected(e, &mapping, Some(live));
                let merged = merge::rebase(&prior, live, &incoming, &mut report.conflicts)?;
                if merged != *live {
                    report.updated += 1;
                    *live = merged;
                }
            } else {
                scene.entities.push(projected(e, &mapping, None));
                report.added += 1;
            }
        }
        *map = mapping;
    }
    source.baseline = template;
    retire(scene, retiring, keep, &mut report);
    scene.validate()?;
    Ok(report)
}

/// Refresh every instance of this source together. The scene only changes
/// if every merged hierarchy, component and reference passes validation.
pub fn refresh(scene: &mut Scene, root: &Path, member: Id) -> Result<Report> {
    let (i, _) = find(scene, member)?;
    let incoming = read(root, &scene.prefabs[i].asset)?;
    let mut draft = scene.clone();
    let report = reconcile(&mut draft, i, incoming, None)?;
    *scene = draft;
    Ok(report)
}

pub fn changed(scene: &Scene, root: &Path, member: Id) -> Result<bool> {
    let (i, _) = find(scene, member)?;
    let s = &scene.prefabs[i];
    Ok(s.baseline != read(root, &s.asset)?)
}

fn prepare_publish(scene: &Scene, root: &Path, member: Id) -> Result<(Scene, Report, usize)> {
    let (i, k) = find(scene, member)?;
    let source = &scene.prefabs[i];
    ensure!(
        !changed(scene, root, member)?,
        "Source changed on disk. Update the instances before applying edits."
    );
    let map = &source.instances[k];
    let id = map[&source.root()];
    let mut template = project::template(scene, id)?;
    let reverse: IdMap = map.iter().map(|(&local, &world)| (world, local)).collect();
    let mut new_ids = IdMap::new();
    let mut next = map.last_key_value().map_or(1, |(&k, _)| k + 1);
    for e in &template {
        let local = if let Some(&v) = reverse.get(&e.id) {
            v
        } else {
            ensure!(!linked(scene, e.id), "Unlink the nested instance before adding it to another prefab");
            allocate(&mut next)?
        };
        new_ids.insert(local, e.id);
    }
    let back: IdMap = new_ids.iter().map(|(&local, &world)| (world, local)).collect();
    for e in &mut template {
        remap(e, &back);
        if e.parent == 0 {
            let base = source.baseline.iter().find(|item| item.id == e.id).context("No original root")?;
            e.transform = base.transform.clone();
        }
    }
    // The order of entities in a scene is unrelated to source order.
    let order: HashMap<_, _> = source.baseline.iter().enumerate().map(|(k, e)| (e.id, k)).collect();
    template.sort_by_key(|e| order.get(&e.id).copied().unwrap_or(usize::MAX));
    let mut draft = scene.clone();
    let report = reconcile(&mut draft, i, template, Some((k, new_ids)))?;
    Ok((draft, report, i))
}

pub fn preview_publish(scene: &Scene, root: &Path, member: Id) -> Result<Report> {
    Ok(prepare_publish(scene, root, member)?.1)
}

pub fn publish(scene: &mut Scene, root: &Path, member: Id) -> Result<Report> {
    let (draft, report, i) = prepare_publish(scene, root, member)?;
    let link = &draft.prefabs[i];
    let path = resolve(root, &link.asset)?;
    atomic_write(&path, &serde_json::to_vec_pretty(&link.baseline)?)?;
    *scene = draft;
    Ok(report)
}
