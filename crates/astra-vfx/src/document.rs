//! The open effect with its history. Every edit goes through it.

use crate::board::{Board, End, new_size};
use crate::player::Player;
use crate::view::whole;
use astra::canvas::{Camera, Selection};
use astra::reactive::{Signal, batch, signal};
use astra::{Point, Rect, Vec2};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use vfx_draw::Eye;
use vfx_model::{Effect, EffectError, Kind, Link, Node, NodeId, Value};

/// Solvers that do nothing yet.
const WAITING: [Kind; 3] = [Kind::Liquid, Kind::Gas, Kind::Lightning];
/// Steps that can be undone.
const STEPS: usize = 300;
/// The largest file that is read, in bytes. The model has the same limit for text.
const LARGEST_FILE: u64 = 16 << 20;

/// Changes of one setting that follow each other faster than this are one step to undo.
const TOGETHER: Duration = Duration::from_millis(800);

/// What the graph can ask for. Each is one step to undo.
pub enum Edit {
    /// Move cards.
    Move(Selection, Vec2),
    /// Connect an output with an input or a number.
    Connect(End, End),
    Disconnect(Link),
    /// Remove nodes with their links.
    Delete(Selection),
    /// Turn a node on or off.
    Switch(NodeId),
    /// Add a node with the middle of its card at a place.
    Add {
        kind: Kind,
        at: Point,
        /// Connect it with this end, which is an input if the flag says so, by this key.
        wire: Option<(End, bool, &'static str)>,
    },
    Undo,
    Redo,
}

#[derive(Default)]
struct History {
    past: Vec<Rc<Effect>>,
    future: Vec<Rc<Effect>>,
}

/// Everything about the open effect. Cheap to copy, as it holds only signals.
#[derive(Clone, Copy)]
pub struct Document {
    effect: Signal<Rc<Effect>>,
    pub board: Signal<Rc<Board>>,
    /// None shows the whole graph.
    pub camera: Signal<Option<Camera>>,
    /// The area of the graph in the window, and what it shows now.
    pub view: Signal<Option<(Rect, Camera)>>,
    pub selection: Signal<Selection>,
    /// Where the 3D view looks from. Only the person who looks moves it.
    pub eye: Signal<Eye>,
    /// What is played, and which moment of it.
    pub player: Player,
    history: Signal<History>,
    /// Goes up when settings changed in another way than by the panel that shows them.
    pub round: Signal<u32>,
    /// The setting that was changed last, and when.
    last: Signal<Option<(NodeId, &'static str, Instant)>>,
    saved: Signal<Rc<Effect>>,
    file: Signal<Option<PathBuf>>,
    /// The last thing worth telling, until something else happens.
    note: Signal<Option<String>>,
}

impl Document {
    pub fn new(effect: Effect, file: Option<PathBuf>) -> Self {
        let effect = Rc::new(effect);
        let player = Player::new(&effect);
        Self {
            board: signal(Rc::new(Board::new(&effect))),
            eye: signal(whole(&player.plan.get_untracked())),
            player,
            view: signal(None),
            saved: signal(Rc::clone(&effect)),
            effect: signal(effect),
            camera: signal(None),
            selection: signal(Selection::new()),
            history: signal(History::default()),
            round: signal(0),
            last: signal(None),
            file: signal(file),
            note: signal(None),
        }
    }
    /// What the line at the bottom says.
    pub fn status(self) -> String {
        if let Some(note) = self.note.get() {
            return note;
        }
        let effect = self.effect.get();
        let (nodes, links) = (effect.nodes().len(), effect.links().len());
        let changed = if *effect == *self.saved.get() {
            ""
        } else {
            "  ·  not saved"
        };
        let name = effect.name();
        let waiting = effect.nodes().iter();
        let waiting = waiting.filter(|n| !n.off && WAITING.contains(&n.kind()));
        let waiting: Vec<_> = waiting.map(|n| n.name.as_str()).collect();
        let waiting = if waiting.is_empty() {
            String::new()
        } else {
            format!("  ·  not simulated yet: {}", waiting.join(", "))
        };
        format!("{name}  ·  {nodes} nodes, {links} links{changed}{waiting}")
    }

    fn show(self, effect: Rc<Effect>) {
        let board = Rc::new(Board::new(&effect));
        batch(|| {
            self.selection.update(|s| {
                s.retain(|n| effect.node(id(*n)).is_some());
            });
            self.board.set(board);
            self.player.load(&effect);
            self.effect.set(effect);
            self.note.set(None);
        });
    }
    /// Moves the eye to where it sees the whole effect. Edits leave it where it is.
    pub fn see_all(self) {
        self.eye.set(whole(&self.player.plan.get_untracked()));
    }
    /// Changes the effect as one step to undo, or not at all if something is wrong.
    fn step<T>(self, change: impl FnOnce(&mut Effect) -> Result<T, EffectError>) -> Option<T> {
        self.last.set(None);
        let result = self.change(false, change);
        self.round.update(|r| *r = r.wrapping_add(1));
        result
    }
    /// Changes something that a person drags or types, where many small changes are one step.
    fn adjust(
        self,
        id: NodeId,
        key: &'static str,
        change: impl FnOnce(&mut Effect) -> Result<(), EffectError>,
    ) {
        let now = Instant::now();
        let last = self.last.get_untracked();
        let goes_on = last.is_some_and(|(last_id, last_key, at)| {
            (last_id, last_key) == (id, key) && now.duration_since(at) < TOGETHER
        });
        self.change(goes_on, change);
        self.last.set(Some((id, key, now)));
    }
    /// The next change is a step of its own.
    pub fn settle(self) {
        self.last.set(None);
    }
    pub fn set(self, id: NodeId, key: &'static str, value: Value) {
        self.adjust(id, key, |e| e.set(id, key, value));
    }
    pub fn rename(self, id: NodeId, name: &str) {
        self.adjust(id, "", |e| e.rename(id, name));
    }
    /// Gives a setting its default again.
    pub fn reset(self, id: NodeId, key: &str) {
        self.step(|e| {
            e.reset(id, key);
            Ok(())
        });
    }
    /// The only node that is selected.
    pub fn selected(self) -> Option<NodeId> {
        self.selection.with(|s| match s.len() {
            1 => s.first().map(|key| id(*key)),
            _ => None,
        })
    }
    pub fn node(self, id: NodeId) -> Option<Node> {
        self.effect.with(|e| e.node(id).cloned())
    }
    /// The name of the node that drives a number.
    pub fn driver(self, id: NodeId, key: &str) -> Option<String> {
        self.effect.with(|e| {
            let from = e.links_to(id, key).next()?.from.0;
            Some(e.node(from)?.name.clone())
        })
    }
    /// Selects the first node with a name.
    pub fn select_named(self, name: &str) -> bool {
        let found = self.effect.with(|e| {
            let mut nodes = e.nodes().iter();
            nodes.find(|n| n.name == name).map(Node::id)
        });
        self.select(found);
        found.is_some()
    }
    /// `goes_on` adds to the step before instead of making a new one.
    fn change<T>(
        self,
        goes_on: bool,
        change: impl FnOnce(&mut Effect) -> Result<T, EffectError>,
    ) -> Option<T> {
        let before = self.effect.get_untracked();
        let mut effect = (*before).clone();
        let result = match change(&mut effect) {
            Ok(result) => result,
            Err(e) => {
                self.note.set(Some(e.to_string()));
                return None;
            }
        };
        if effect != *before {
            self.history.update(|h| {
                if !goes_on {
                    if h.past.len() == STEPS {
                        h.past.remove(0);
                    }
                    h.past.push(before);
                }
                h.future.clear();
            });
            self.show(Rc::new(effect));
        }
        Some(result)
    }
    fn travel(self, back: bool) {
        let now = self.effect.get_untracked();
        let mut there = None;
        self.history.update(|h| {
            let (from, to) = if back {
                (&mut h.past, &mut h.future)
            } else {
                (&mut h.future, &mut h.past)
            };
            there = from.pop();
            if there.is_some() {
                to.push(now);
            }
        });
        if let Some(effect) = there {
            self.last.set(None);
            self.show(effect);
            self.round.update(|r| *r = r.wrapping_add(1));
        }
    }

    /// Shows the selected cards, or all without any.
    pub fn focus(self) {
        let (board, selected) = (self.board.get_untracked(), self.selection.get_untracked());
        let chosen = selected.iter().filter_map(|&key| board.card(key));
        let area = chosen.map(|c| c.rect).reduce(Rect::union);
        let view = self.view.get_untracked();
        let camera = area
            .zip(view)
            .map(|(area, (window, _))| Camera::fit(area, window.inflate(-40., -40.)));
        self.camera.set(camera);
    }

    /// Does what the graph asks for.
    pub fn apply(self, edit: Edit) {
        match edit {
            Edit::Undo => self.travel(true),
            Edit::Redo => self.travel(false),
            Edit::Move(ids, by) => {
                self.step(|e| {
                    for key in ids {
                        if let Some(node) = e.node_mut(id(key)) {
                            node.at = [node.at[0] + by.x, node.at[1] + by.y];
                        }
                    }
                    Ok(())
                });
            }
            Edit::Connect(from, to) => {
                self.step(|e| e.connect(from, to));
            }
            Edit::Disconnect(link) => {
                self.step(|e| {
                    e.disconnect(link);
                    Ok(())
                });
            }
            Edit::Delete(ids) => {
                self.step(|e| {
                    ids.into_iter().for_each(|key| e.remove(id(key)));
                    Ok(())
                });
            }
            Edit::Switch(node) => {
                self.step(|e| {
                    let node = e.node_mut(node).ok_or(EffectError::NoNode(node))?;
                    node.off = !node.off;
                    Ok(())
                });
            }
            Edit::Add { kind, at, wire } => {
                let added = self.step(|e| {
                    let new = e.add(kind, kind.name())?;
                    let size = new_size(kind);
                    if let Some(node) = e.node_mut(new) {
                        node.at = [at.x - size.width / 2., at.y - size.height / 2.];
                    }
                    match wire {
                        Some((end, true, key)) => e.connect((new, key), end).map(|_| new),
                        Some((end, false, key)) => e.connect(end, (new, key)).map(|_| new),
                        None => Ok(new),
                    }
                });
                self.select(added);
            }
        }
    }
    fn select(self, node: Option<NodeId>) {
        if let Some(node) = node {
            let mut selection = Selection::new();
            selection.insert(u64::from(node.0));
            self.selection.set(selection);
        }
    }
    /// Writes the effect to the file that it came from.
    pub fn save(self) {
        let Some(file) = self.file.get_untracked() else {
            let text =
                "This effect has no file. Start with: astra-vfx --example NAME --write FILE.avfx";
            self.note.set(Some(text.into()));
            return;
        };
        let effect = self.effect.get_untracked();
        let note = match write(&file, effect.to_json().as_bytes()) {
            Ok(()) => {
                self.saved.set(effect);
                format!("Saved {}", file.display())
            }
            Err(e) => e,
        };
        self.note.set(Some(note));
    }
}

fn id(key: u64) -> NodeId {
    NodeId(u32::try_from(key).expect("cards have the numbers of nodes"))
}

/// Reads an effect. Files can come from anyone, so their size is limited before reading.
pub fn read(path: &Path) -> Result<Effect, String> {
    use std::io::Read;
    let trouble = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| trouble(&e))?;
    let mut text = String::new();
    let read = file.take(LARGEST_FILE + 1).read_to_string(&mut text);
    read.map_err(|e| trouble(&e))?;
    Effect::from_json(&text).map_err(|e| trouble(&e))
}

/// Writes a file beside the old one and then takes its place, so that a full disk or a crash
/// leaves the old one whole.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.part", std::process::id()));
    let part = path.with_file_name(name);
    let written = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(d: Document) -> (usize, usize) {
        d.effect.with(|e| (e.nodes().len(), e.links().len()))
    }

    #[test]
    fn many_forces_fit_into_one_input() {
        let mut e = Effect::new("Test");
        let gas = e.add(Kind::Gas, "Gas").unwrap();
        let forces = [Kind::Push, Kind::Drag].map(|k| e.add(k, "").unwrap());
        let d = Document::new(e, None);
        for f in forces {
            d.apply(Edit::Connect((f, "force"), (gas, "forces")));
        }
        let wires = d.board.with(|b| b.wires.clone());
        assert_eq!(wires.len(), 2);
        assert_eq!(wires[0].to, wires[1].to, "both end at the same pin");
        d.apply(Edit::Disconnect(wires[0].link));
        assert_eq!(count(d), (3, 1));
        d.apply(Edit::Undo);
        assert_eq!(count(d), (3, 2));
        d.apply(Edit::Redo);
        assert_eq!(count(d), (3, 1));
    }

    #[test]
    fn a_refused_wire_changes_nothing_and_says_why() {
        let mut e = Effect::new("Test");
        let source = e.add(Kind::Source, "").unwrap();
        let sparks = e.add(Kind::Particles, "").unwrap();
        e.connect((source, "source"), (sparks, "sources")).unwrap();
        let d = Document::new(e, None);
        d.apply(Edit::Connect((sparks, "points"), (source, "points")));
        assert_eq!(count(d), (2, 1));
        assert!(d.history.with(|h| h.past.is_empty()));
        assert!(d.status().contains("circle"), "{}", d.status());
    }

    #[test]
    fn nodes_are_added_with_a_wire_moved_switched_and_deleted() {
        let d = Document::new(Effect::new("Test"), None);
        let add = |kind, wire| {
            let at = Point::new(0., 0.);
            d.apply(Edit::Add { kind, at, wire });
            NodeId(*d.selection.get().first().unwrap() as u32)
        };
        let source = add(Kind::Source, None);
        add(Kind::Gas, Some(((source, "source"), false, "sources")));
        let shape = add(Kind::Shape, Some(((source, "shapes"), true, "shape")));
        assert_eq!(count(d), (3, 2));
        let node = || d.effect.with(|e| e.node(shape).cloned().unwrap());
        let (selected, before) = (d.selection.get(), node().at);
        d.apply(Edit::Move(selected.clone(), Vec2::new(10., 5.)));
        assert_eq!(node().at, [before[0] + 10., before[1] + 5.]);
        d.apply(Edit::Switch(shape));
        assert!(node().off);
        d.apply(Edit::Delete(selected));
        assert_eq!(count(d), (2, 1));
        assert!(d.selection.with(|s| s.is_empty()));
        for _ in 0..6 {
            d.apply(Edit::Undo);
        }
        assert_eq!(count(d), (0, 0));
    }

    #[test]
    fn dragging_a_number_is_one_step_to_undo() {
        let mut e = Effect::new("Test");
        let drag = e.add(Kind::Drag, "Drag").unwrap();
        let d = Document::new(e, None);
        let strength = || d.node(drag).unwrap().number("strength").unwrap();
        for i in 0_u8..50 {
            d.set(drag, "strength", Value::Number(f32::from(i)));
        }
        d.settle();
        d.set(drag, "strength", Value::Number(7.));
        // What is too long is cut, so that the file can still be read.
        d.rename(drag, &"ğ".repeat(10_000));
        let text = d.effect.with(|e| e.to_json());
        assert!(Effect::from_json(&text).is_ok());
        assert_eq!(d.history.with(|h| h.past.len()), 3);
        d.apply(Edit::Undo);
        assert_eq!(
            (d.node(drag).unwrap().name.as_str(), strength()),
            ("Drag", 7.)
        );
        d.apply(Edit::Undo);
        assert_eq!(strength(), 49.);
        d.apply(Edit::Undo);
        assert_eq!(strength(), 1.);
        // Out of range is refused, and said.
        d.set(drag, "strength", Value::Number(1e9));
        assert_eq!(strength(), 1.);
    }

    #[test]
    fn a_driven_number_gets_a_pin() {
        let mut e = Effect::new("Test");
        let wave = e.add(Kind::Wave, "").unwrap();
        let drag = e.add(Kind::Drag, "").unwrap();
        let d = Document::new(e, None);
        let pins = || d.board.with(|b| b.cards[1].inputs.len());
        assert_eq!(pins(), 1);
        d.apply(Edit::Connect((wave, "number"), (drag, "strength")));
        assert_eq!(pins(), 2);
        d.apply(Edit::Undo);
        assert_eq!(pins(), 1);
    }

    #[test]
    fn saving_writes_the_file_that_was_opened() {
        let folder = std::env::temp_dir().join(format!("astra-vfx-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("test.avfx");
        let d = Document::new(Effect::new("Test"), Some(file.clone()));
        let (kind, at) = (Kind::Gas, Point::new(0., 0.));
        d.apply(Edit::Add {
            kind,
            at,
            wire: None,
        });
        assert!(d.status().contains("not saved"));
        d.save();
        let read = read(&file).unwrap();
        assert!(d.effect.with(|e| **e == read));
        // Only the effect is left, no half files.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
}
