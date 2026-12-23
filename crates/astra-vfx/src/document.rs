//! The open effect with its history. Every edit goes through it.

use crate::board::{Board, End, holds, new_size};
use crate::export::Job;
use crate::files::Keeper;
use crate::player::Player;
use crate::profiler::Measuring;
use crate::view::{Side, whole};
use crate::window::Layout;
use astra::canvas::{Camera, Selection};
use astra::reactive::{Signal, batch, signal};
use astra::{Point, Rect, Vec2};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use vfx_draw::Eye;
use vfx_model::{Carries, Effect, EffectError, Holds, Kind, Link, Node, NodeId, Value};

/// Solvers that do nothing yet.
const WAITING: [Kind; 0] = [];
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
    /// Add copies of these with the middle at a place, or a little beside the old ones.
    Paste(Box<Effect>, Option<Point>),
    /// Put a note around these, or an empty one at a place.
    Note(Selection, Point),
    /// Lay these out in columns, or everything without any.
    Tidy(Selection),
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
    pub layout: Layout,
    pub measuring: Measuring,
    /// A file that is being written.
    pub job: Signal<Option<Job>>,
    /// Keeps a copy of what is not saved.
    keeper: Signal<Option<Rc<Keeper>>>,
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
            layout: Layout::new(),
            measuring: Measuring::new(),
            job: signal(None),
            keeper: signal(None),
        }
    }
    /// From now on, what is not saved is kept for the next time.
    pub fn keep(self, keeper: Rc<Keeper>) {
        self.keeper.set(Some(keeper));
        self.remember();
    }
    pub fn keeper(self) -> Option<Rc<Keeper>> {
        self.keeper.get_untracked()
    }
    /// Hands what is not saved to the keeper, or tells it that there is nothing.
    fn remember(self) {
        if let Some(keeper) = self.keeper.get_untracked() {
            let effect = self.effect.get_untracked();
            let changed = *effect != *self.saved.get_untracked();
            let file = self.file.get_untracked();
            keeper.keep(changed.then(|| (file, (*effect).clone())));
        }
    }
    /// Puts another effect into the window.
    pub fn replace(self, effect: Effect, file: Option<PathBuf>) {
        let effect = Rc::new(effect);
        batch(|| {
            self.selection.set(Selection::new());
            self.history.set(History::default());
            self.last.set(None);
            self.saved.set(Rc::clone(&effect));
            self.file.set(file);
            self.camera.set(None);
            self.show(effect);
            self.player.restart();
            self.player.playing.set(true);
            self.see_all();
            self.round.update(|r| *r = r.wrapping_add(1));
        });
    }
    /// Makes this count as never saved, as it is what was left over from the last time.
    pub fn unsaved(self) {
        self.saved.set(Rc::new(Effect::new("")));
        self.tell("This was not saved last time, so it was kept for you.");
        self.remember();
    }
    pub fn file(self) -> Option<PathBuf> {
        self.file.get()
    }
    pub fn effect(self) -> Rc<Effect> {
        self.effect.get()
    }
    pub fn is_changed(self) -> bool {
        *self.effect.get() != *self.saved.get()
    }
    /// The name of the file, or of the effect without one.
    pub fn title(self) -> String {
        let file = self.file.get();
        let name = file.as_ref().and_then(|f| f.file_stem());
        let name = name.map(|n| n.to_string_lossy().into_owned());
        let name = name.unwrap_or_else(|| self.effect.with(|e| e.name().to_owned()));
        if name.is_empty() {
            "Untitled".into()
        } else {
            name
        }
    }
    /// Says something until something else happens.
    pub fn tell(self, text: impl Into<String>) {
        self.note.set(Some(text.into()));
    }
    pub fn note(self) -> Option<String> {
        self.note.get()
    }
    /// Whether there is something to undo and to redo.
    pub fn can(self) -> [bool; 2] {
        self.history
            .with(|h| [!h.past.is_empty(), !h.future.is_empty()])
    }
    /// What the line at the bottom says.
    pub fn status(self) -> String {
        let effect = self.effect.get();
        let (nodes, links) = (effect.nodes().len(), effect.links().len());
        let changed = if *effect == *self.saved.get() {
            ""
        } else {
            "  ·  not saved"
        };
        let waiting = effect.nodes().iter();
        let waiting = waiting.filter(|n| !n.off && WAITING.contains(&n.kind()));
        let waiting: Vec<_> = waiting.map(|n| n.name.as_str()).collect();
        let waiting = if waiting.is_empty() {
            String::new()
        } else {
            format!("  ·  not simulated yet: {}", waiting.join(", "))
        };
        let most = (self.player.plan).with(|p| p.particles.iter().map(|r| r.capacity).sum::<u32>());
        let most = if most == 0 {
            String::new()
        } else {
            format!("  ·  room for {} particles", grouped(most))
        };
        let full = if self.player.is_full.get() {
            "  ·  smoke is cut off: it needs larger cells"
        } else {
            ""
        };
        format!("{nodes} nodes, {links} links{most}{changed}{waiting}{full}")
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
        self.remember();
    }
    /// Moves the eye to where it sees the whole effect. Edits leave it where it is.
    pub fn see_all(self) {
        self.eye.set(whole(&self.player.plan.get_untracked()));
    }
    /// Turns the eye to a side, without going nearer or away.
    pub fn look_from(self, side: Side) {
        self.eye.update(|eye| (eye.yaw, eye.pitch) = side.angles());
    }
    /// The middle of what the graph shows.
    pub fn center(self) -> Point {
        let view = self.view.get_untracked();
        view.map_or(Point::ZERO, |(_, camera)| camera.center)
    }
    /// A place for the middle of a new card where there is none yet, near the middle.
    pub fn free_place(self, kind: Kind) -> Point {
        let (size, board) = (new_size(kind), self.board.get_untracked());
        let mut at = self.center();
        // Every card can be in the way only once.
        for _ in 0..board.cards.len() {
            let corner = Point::new(at.x - size.width / 2., at.y - size.height / 2.);
            let place = Rect::from_xywh(corner.x, corner.y, size.width, size.height);
            let taken = board.cards.iter();
            let mut taken = taken.filter(|c| c.kind != Kind::Note && c.rect.overlaps(place));
            let Some(card) = taken.next() else {
                break;
            };
            at.y = card.rect.max.y + 16. + size.height / 2.;
        }
        at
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
    /// Sets something on a node, and on all of its kind that are selected with it.
    pub fn set(self, id: NodeId, key: &'static str, value: Value) {
        let peers = self.peers(id);
        self.adjust(id, key, |e| {
            let mut peers = peers.into_iter();
            peers.try_for_each(|id| e.set(id, key, value.clone()))
        });
    }
    /// Sets numbers of only this node, as one thing that a hand does.
    pub fn put(self, id: NodeId, numbers: &[(&'static str, f32)]) {
        let Some(&(first, _)) = numbers.first() else {
            return;
        };
        self.adjust(id, first, |e| {
            let mut all = numbers.iter();
            all.try_for_each(|(key, v)| {
                let range = e.node(id).and_then(|n| n.kind().property(key));
                let v = match range.map(|p| p.holds) {
                    Some(Holds::Number { range, .. }) => v.clamp(range.0, range.1),
                    _ => *v,
                };
                e.set(id, key, Value::Number(v))
            })
        });
    }
    /// A node and all of its kind that are selected with it.
    fn peers(self, id: NodeId) -> Vec<NodeId> {
        let selection = self.selection.get_untracked();
        let effect = self.effect.get_untracked();
        let kind = effect.node(id).map(Node::kind);
        let nodes = effect.nodes().iter().filter(|n| {
            let with = selection.contains(&key(id)) && selection.contains(&key(n.id()));
            n.id() == id || (with && Some(n.kind()) == kind)
        });
        nodes.map(Node::id).collect()
    }
    pub fn set_name(self, name: &str) {
        self.adjust(NodeId(0), "name", |e| {
            e.set_name(name);
            Ok(())
        });
    }
    pub fn set_seed(self, seed: u32) {
        self.adjust(NodeId(0), "seed", |e| {
            e.seed = seed;
            Ok(())
        });
    }
    /// Keeps a setting among the favorites, or not any more.
    pub fn favor(self, id: NodeId, key: &str) {
        let on = self.node(id).is_some_and(|n| n.favorites().contains(key));
        let peers = self.peers(id);
        self.step(|e| peers.into_iter().try_for_each(|id| e.favor(id, key, !on)));
    }
    /// Turns nodes on, or off if all of them are on.
    pub fn switch(self, ids: &Selection) {
        self.step(|e| {
            let on = |id: &u64| e.node(self::id(*id)).is_some_and(|n| !n.off);
            let off = ids.iter().all(on);
            for key in ids {
                if let Some(node) = e.node_mut(id(*key)) {
                    node.off = off;
                }
            }
            Ok(())
        });
    }
    /// Lets a new node drive a number, which goes up to what it is now.
    pub fn drive(self, id: NodeId, key: &'static str, kind: Kind) {
        let Some(node) = self.node(id) else {
            return;
        };
        let now = node.number(key).unwrap_or(1.);
        let added = self.step(|e| {
            let new = e.add(kind, kind.name())?;
            let size = new_size(kind);
            if let Some(n) = e.node_mut(new) {
                n.at = [node.at[0] - size.width - 60., node.at[1]];
            }
            for top in ["high", "peak"] {
                if kind.property(top).is_some() {
                    e.set(new, top, Value::Number(now.clamp(-1e6, 1e6)))?;
                }
            }
            let gives = kind.outputs().iter();
            let mut gives = gives.filter(|o| o.carries == Carries::Number);
            let gives = gives.next().ok_or(EffectError::NoNode(new))?.key;
            e.connect((new, gives), (id, key))
        });
        if added.is_some() {
            self.tell(format!(
                "A new {} drives it now",
                kind.name().to_lowercase()
            ));
        }
    }
    /// Lets a number be typed again.
    pub fn release(self, id: NodeId, key: &str) {
        self.step(|e| {
            let links: Vec<_> = e.links_to(id, key).copied().collect();
            links.into_iter().for_each(|l| e.disconnect(l));
            Ok(())
        });
    }
    /// What is selected as a text for the clipboard. None if nothing is.
    pub fn copied(self) -> Option<String> {
        let ids: BTreeSet<_> = self
            .selection
            .get_untracked()
            .iter()
            .map(|k| id(*k))
            .collect();
        (!ids.is_empty()).then(|| self.effect.with(|e| e.part(&ids).to_json()))
    }
    /// Adds what is in a text of the clipboard.
    pub fn paste(self, text: &str, at: Option<Point>) {
        match Effect::from_json(text) {
            Ok(part) => self.apply(Edit::Paste(Box::new(part), at)),
            Err(_) => self.tell("There are no nodes in the clipboard."),
        }
    }
    pub fn duplicate(self) {
        if let Some(text) = self.copied() {
            self.paste(&text, None);
        }
    }
    pub fn select_all(self) {
        let all = self
            .effect
            .with(|e| e.nodes().iter().map(|n| key(n.id())).collect());
        self.selection.set(all);
    }
    pub fn rename(self, id: NodeId, name: &str) {
        self.adjust(id, "", |e| e.rename(id, name));
    }
    /// Gives a setting its default again.
    pub fn reset(self, id: NodeId, key: &str) {
        let peers = self.peers(id);
        self.step(|e| {
            peers.into_iter().for_each(|id| {
                e.reset(id, key);
            });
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
    /// The node whose settings can be shown: the only one, or the first of many of one kind.
    pub fn shown(self) -> Option<NodeId> {
        let selection = self.selection.get();
        let effect = self.effect.get_untracked();
        let mut nodes = effect.nodes().iter();
        let first = nodes.find(|n| selection.contains(&key(n.id())))?;
        let same = |n: &Node| !selection.contains(&key(n.id())) || n.kind() == first.kind();
        nodes.all(same).then(|| first.id())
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
            Edit::Paste(part, at) => {
                let boxes = Board::new(&part);
                let area = boxes.cards.iter().map(|c| c.rect).reduce(Rect::union);
                let Some(area) = area else {
                    return;
                };
                let by = at.map_or(Vec2::new(30., 30.), |at| at - area.center());
                let added = self.step(|e| {
                    let new = e.paste(&part)?;
                    for id in &new {
                        if let Some(node) = e.node_mut(*id) {
                            node.at = [node.at[0] + by.x, node.at[1] + by.y];
                        }
                    }
                    Ok(new)
                });
                if let Some(added) = added {
                    self.selection.set(added.into_iter().map(key).collect());
                }
            }
            Edit::Note(ids, at) => {
                let board = self.board.get_untracked();
                let chosen = ids.iter().filter_map(|key| board.card(*key));
                let area = chosen.map(|c| c.rect).reduce(Rect::union);
                let area = area
                    .map_or(Rect::from_xywh(at.x - 160., at.y - 110., 320., 220.), |a| {
                        Rect::new(a.x() - 24., a.y() - 56., a.max.x + 24., a.max.y + 24.)
                    });
                let added = self.step(|e| {
                    let new = e.add(Kind::Note, "Note")?;
                    if let Some(node) = e.node_mut(new) {
                        node.at = [area.x(), area.y()];
                    }
                    e.set(new, "width", Value::Number(area.width()))?;
                    e.set(new, "height", Value::Number(area.height()))?;
                    Ok(new)
                });
                self.select(added);
            }
            Edit::Tidy(ids) => {
                let places = self.board.with(|b| b.tidy(&ids));
                self.step(|e| {
                    for (id, at) in places {
                        if let Some(node) = e.node_mut(id) {
                            node.at = at;
                        }
                    }
                    Ok(())
                });
            }
        }
    }
    /// A note with everything that lies in it, which is moved along.
    pub fn with_contents(self, note: NodeId) -> Selection {
        self.board.with(|b| holds(b, note))
    }
    pub fn select(self, node: Option<NodeId>) {
        if let Some(node) = node {
            let mut selection = Selection::new();
            selection.insert(u64::from(node.0));
            self.selection.set(selection);
        }
    }
    /// Writes the effect to a file, which is its own from now on.
    ///
    /// # Errors
    ///
    /// A sentence, if it cannot be written.
    pub fn save(self, file: &Path) -> Result<(), String> {
        let effect = self.effect.get_untracked();
        write(file, effect.to_json().as_bytes())?;
        batch(|| {
            self.saved.set(effect);
            self.file.set(Some(file.into()));
            self.tell(format!("Saved {}", file.display()));
        });
        self.remember();
        Ok(())
    }
}

/// A large number with a gap after every three digits.
pub fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{202f}');
        }
        text.push(c);
    }
    text
}
pub fn key(id: NodeId) -> u64 {
    u64::from(id.0)
}
pub fn id(key: u64) -> NodeId {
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
        assert!(d.note().unwrap().contains("circle"));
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
    fn nodes_are_copied_pasted_tidied_and_framed() {
        let d = Document::new((vfx_model::examples::EXAMPLES[0].effect)(), None);
        let (nodes, links) = count(d);
        d.select_all();
        d.duplicate();
        assert_eq!(count(d), (nodes * 2, links * 2));
        assert_eq!(d.selection.get().len(), nodes, "the copies are selected");
        d.paste("no nodes", None);
        assert!(d.note().is_some());
        d.apply(Edit::Tidy(Selection::new()));
        let overlap = d.board.with(|b| {
            let pairs = b.cards.iter().enumerate();
            let mut pairs = pairs.flat_map(|(i, a)| b.cards[..i].iter().map(move |b| (a, b)));
            pairs.any(|(a, b)| a.rect.overlaps(b.rect))
        });
        assert!(!overlap);
        // What leads to something stands at its left.
        d.board.with(|b| {
            for w in &b.wires {
                assert!(b.cards[w.from.card].rect.max.x < b.cards[w.to.card].rect.x());
            }
        });
        let before = d.selection.get();
        d.apply(Edit::Note(before.clone(), Point::ZERO));
        let note = d.selected().unwrap();
        assert!(before.is_subset(&d.with_contents(note)));
        d.select_all();
        d.apply(Edit::Delete(d.selection.get()));
        assert_eq!(count(d), (0, 0));
        for _ in 0..4 {
            d.apply(Edit::Undo);
        }
        assert_eq!(count(d), (nodes, links));
        assert_eq!(d.can(), [false, true]);
    }

    #[test]
    fn many_of_one_kind_are_set_together() {
        let mut e = Effect::new("Test");
        let drags = [0; 3].map(|_| e.add(Kind::Drag, "").unwrap());
        let push = e.add(Kind::Push, "").unwrap();
        let d = Document::new(e, None);
        let strength = |i: usize| d.node(drags[i]).unwrap().number("strength").unwrap();
        d.selection.set([key(drags[0]), key(drags[2])].into());
        assert_eq!(d.shown(), Some(drags[0]));
        d.set(drags[0], "strength", Value::Number(5.));
        assert_eq!([0, 1, 2].map(strength), [5., 1., 5.]);
        d.set(drags[1], "strength", Value::Number(3.));
        assert_eq!([0, 1, 2].map(strength), [5., 3., 5.]);
        d.selection.set([key(drags[0]), key(push)].into());
        assert_eq!(d.shown(), None);
        d.switch(&d.selection.get());
        assert!(d.node(push).unwrap().off && d.node(drags[0]).unwrap().off);
        // A curve goes up to what was typed, and can be taken away again.
        d.drive(drags[1], "strength", Kind::Curve);
        assert_eq!(d.driver(drags[1], "strength").as_deref(), Some("Curve"));
        let end = d.player.plan.get_untracked().steps;
        assert!(end.is_some(), "a curve that goes once has an end");
        d.release(drags[1], "strength");
        assert!(d.driver(drags[1], "strength").is_none());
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
        assert!(d.is_changed());
        d.save(&file).unwrap();
        assert!(!d.is_changed());
        assert_eq!(d.title(), "test");
        let read = read(&file).unwrap();
        assert!(d.effect.with(|e| **e == read));
        // Only the effect is left, no half files.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
}
