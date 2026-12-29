//! Full-screen authoring for tileable physically based materials.
mod canvas;
mod controls;
mod preview;
use super::{inspector, theme::*, *};
use crate::material::{Display, Document, Graph, Node, Op, Preset, Signal};
use egui::{Color32 as Color, Key, RichText as Rich, Ui};
use egui_phosphor::regular as ic;
use preview::Preview;

#[derive(Clone)]
enum Intent {
    Return,
    Quit,
    New(Preset),
    Open(String),
    Apply(Target),
}
#[derive(Clone, Copy)]
enum Target {
    Object,
    Ground(usize),
    Grain,
}

pub(super) struct Workspace {
    key: String,
    saved: Option<Graph>,
    graph: Graph,
    undo: VecDeque<Graph>,
    redo: Vec<Graph>,
    grouping: bool,
    selected: Id,
    canvas: canvas::Canvas,
    solo: Option<Id>,
    mode: Display,
    angle: f32,
    repeat: f32,
    resolution: u32,
    preview: Preview,
    // The graph is published before an optional scene edit is committed.
    publish: bool,
    after: Option<Intent>,
    confirm: Option<Intent>,
    save_as: Option<String>,
    find: Option<String>,
    wrote: bool,
    issue: Option<String>,
    notice: String,
}
impl Workspace {
    fn new(root: &Path, preset: Preset, key: Option<&str>) -> Result<Self> {
        let (key, saved, graph) = if let Some(key) = key {
            let doc = Document::read(root, key)?;
            (key.to_owned(), doc.bake.is_some().then(|| doc.graph.clone()), doc.graph)
        } else {
            let stem = preset.name().replace(' ', "");
            let mut k = format!("assets/surfaces/{stem}.dlgraph");
            for i in 2.. {
                if !root.join(&k).exists() {
                    break;
                }
                k = format!("assets/surfaces/{stem}{i}.dlgraph");
            }
            (k, None, preset.graph())
        };
        let mut preview = Preview::default();
        preview.changed = true;
        Ok(Self {
            key,
            saved,
            graph,
            undo: VecDeque::new(),
            redo: vec![],
            grouping: false,
            selected: 1,
            canvas: Default::default(),
            solo: None,
            mode: Display::Sphere,
            angle: 0.77,
            repeat: 1.,
            resolution: 512,
            preview,
            publish: false,
            after: None,
            confirm: None,
            save_as: None,
            find: None,
            wrote: false,
            issue: None,
            notice: String::new(),
        })
    }
    pub(super) fn dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.graph) || self.preview.saving() || self.publish
    }
    fn select(&mut self, id: Id) {
        self.selected = id;
        self.issue = None;
        if self.solo.is_some() {
            self.set_solo((id != 1).then_some(id));
        }
    }
    fn set_solo(&mut self, id: Option<Id>) {
        if self.solo != id {
            self.mode = if id.is_some() { Display::Color } else { Display::Sphere };
            self.solo = id;
            self.preview.changed = true;
        }
    }
    fn connect(&mut self, src: Id, dst: Id, pin: usize) {
        self.issue = self.graph.connect(src, dst, pin).err().map(|e| e.to_string());
    }
    fn duplicate(&mut self) {
        if self.selected == 1 {
            return;
        }
        let node = self.graph.node(self.selected).unwrap().clone();
        let pos = node.position + Vec2::new(15., node.extent().y + 19.);
        match self.graph.add(node.op, pos) {
            Ok(id) => {
                let n = self.graph.node_mut(id).unwrap();
                n.name = format!("{} copy", node.name);
                n.inputs = node.inputs;
                self.select(id);
            }
            Err(e) => self.issue = Some(e.to_string()),
        }
    }
    fn remove(&mut self) {
        self.graph.remove(self.selected);
        self.select(1);
        self.canvas.clear();
    }
    fn step(&mut self, redo: bool) {
        if redo {
            let Some(g) = self.redo.pop() else { return };
            self.undo.push_back(std::mem::replace(&mut self.graph, g));
        } else {
            let Some(g) = self.undo.pop_back() else { return };
            self.redo.push(std::mem::replace(&mut self.graph, g));
        }
        self.grouping = false;
        self.canvas.clear();
        self.preview.changed = true;
        self.issue = None;
        if self.graph.node(self.selected).is_none() {
            self.select(1);
        }
    }
    fn remember(&mut self, before: Graph, editing: bool) {
        if before != self.graph {
            // Layout and labels are saved and undoable without re-running a shader.
            let a = &self.graph;
            if a.side != before.side
                || a.metres != before.metres
                || a.depth_mm != before.depth_mm
                || a.seed != before.seed
                || a.occlusion != before.occlusion
                || a.parameters != before.parameters
                || a.nodes.len() != before.nodes.len()
                || a.nodes
                    .iter()
                    .zip(&before.nodes)
                    .any(|(x, y)| x.id != y.id || x.op != y.op || x.inputs != y.inputs)
            {
                self.preview.changed = true;
            }
            self.notice.clear();
            self.redo.clear();
            if !self.grouping {
                if self.undo.len() >= 128 {
                    self.undo.pop_front();
                }
                self.undo.push_back(before);
            }
            self.grouping = editing;
        }
        self.grouping &= editing;
    }
    fn bake(&mut self, after: Option<Intent>) {
        self.issue = None;
        self.after = after;
        self.publish = true;
    }
    fn request(&mut self, action: Intent) -> Option<Intent> {
        if self.dirty() {
            if matches!(action, Intent::Apply(_)) {
                self.bake(Some(action));
            } else {
                self.confirm = Some(action);
            }
            None
        } else {
            Some(action)
        }
    }
}

impl Editor {
    pub fn show_surface(&mut self, key: Option<&str>) -> Result<()> {
        ensure!(self.surfaces.is_none(), "Close the current graph before opening another");
        let key = key.or_else(|| self.assets.iter().find(|s| project::ext(s) == "dlgraph").map(String::as_str));
        self.surfaces = Some(Workspace::new(self.root(), Preset::Silt, key)?);
        self.grab = false;
        Ok(())
    }
    pub fn surface_ready(&self) -> Result<bool> {
        let workspace = self.surfaces.as_ref().context("No graph open")?;
        if !workspace.preview.idle() {
            return Ok(false);
        }
        if let Some(error) = &workspace.preview.error {
            anyhow::bail!("{error}");
        }
        Ok(workspace.preview.image.is_some())
    }
    fn assign_surface(&mut self, key: &str, target: Target) -> Result<()> {
        let before = self.scene.clone();
        match target {
            Target::Object => {
                let object = self.scene.get_mut(self.selection.id()).context("No object selected")?;
                if let Some(decal) = &mut object.decal {
                    decal.maps = key.into();
                } else {
                    let mesh = object.mesh.as_mut().context("Select a mesh")?;
                    let (link, surface) = mesh.edit_binding(&self.material_slot);
                    link.clear();
                    surface.maps = key.into();
                }
            }
            Target::Ground(layer) => {
                self.scene.terrain.as_mut().context("Missing terrain")?.layers[layer] = key.into()
            }
            Target::Grain => {
                self.scene.terrain.as_mut().context("Missing terrain")?.detail.micro.material = key.into()
            }
        }
        if before != self.scene {
            self.history.record(before);
            self.sequencer.check = None;
        }
        Ok(())
    }
    pub(super) fn surface_workspace(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let mut board = self.surfaces.take().unwrap();
        let quit = matches!(self.requested, Some(Command::Quit));
        if quit {
            self.requested = None;
        }
        let command = board.draw(ui, r, self).or_else(|| {
            if !quit {
                return None;
            }
            if board.preview.saving() || board.publish {
                board.after = Some(Intent::Quit);
                None
            } else {
                board.request(Intent::Quit)
            }
        });
        let Some(action) = command else {
            self.surfaces = Some(board);
            return;
        };
        let result = (|| -> Result<()> {
            match action {
                Intent::New(_) | Intent::Open(_) => {
                    let mut next = match action {
                        Intent::New(preset) => Workspace::new(self.root(), preset, None)?,
                        Intent::Open(key) => Workspace::new(self.root(), Preset::Blank, Some(&key))?,
                        _ => unreachable!(),
                    };
                    next.wrote = board.wrote;
                    self.surfaces = Some(next);
                }
                Intent::Return | Intent::Apply(_) | Intent::Quit => {
                    if let Intent::Apply(target) = action {
                        self.assign_surface(&board.key, target)?;
                    }
                    if board.wrote || matches!(action, Intent::Apply(_)) {
                        self.reload(r)?;
                    }
                    if matches!(action, Intent::Quit) {
                        self.request(Command::Quit);
                        self.process(r);
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            board.issue = Some(format!("{e:#}"));
            self.surfaces = Some(board);
        }
    }
}
