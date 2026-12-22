//! The graph: cards on a canvas, and the wires that people draw between them.
//!
//! Moving around, selecting and dragging cards is the canvas of Astra. Cards, pins and wires
//! are ours, for a look and for inputs with many wires that its own graph does not have.

use crate::board::{Board, Card, PinAt, Wire, targets};
use crate::document::{Document, Edit};
use crate::look::{self, IconText, card, text};
use crate::window::{DETAILS, LIBRARY};
use astra::canvas::{Camera, Canvas, Frame, Selection};
use astra::render::{Border, DisplayList};
use astra::style::CanvasStyle;
use astra::ui::{AccessState, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget};
use astra::widgets::{Dialog, Dropdown, MenuEntry, SearchPalette, TextCache};
use astra::{Color, CursorIcon, Key, NamedKey, Point, PointerButton, Rect, Vec2};
use std::cell::RefCell;
use std::rc::Rc;
use vfx_model::{Carries, Kind, Link, NodeId, Target};

/// How near the pointer has to be to a pin and to a wire, in pixels of the screen.
const NEAR_PIN: f32 = 10.;
const NEAR_WIRE: f32 = 5.;
/// Below this zoom texts and icons are left out.
const DETAIL: f32 = 0.4;

/// What the pointer does with wires.
#[derive(Clone, Copy, Default, PartialEq)]
struct Wiring {
    /// A wire that is being drawn: where it starts, and where the pointer is.
    drawn: Option<(PinAt, Point)>,
    pin: Option<PinAt>,
    over: Option<Link>,
    chosen: Option<Link>,
}
type Shared = Rc<RefCell<Wiring>>;

pub struct GraphView {
    document: Document,
    canvas: Canvas<Board>,
    wiring: Shared,
    /// Space is down, and nothing else has happened since.
    tapping: bool,
    /// A note that is moved with all that lies in it, or made larger.
    carried: Option<NodeId>,
    sized: Option<NodeId>,
}

/// The curve of a wire.
#[derive(Clone, Copy)]
struct Curve([Point; 4]);
impl Curve {
    fn new(a: Point, b: Point, z: f32) -> Self {
        let dx = b.x - a.x;
        // Half of the way, but wide enough for a wire that has to go back.
        let reach = if dx >= 0. {
            dx * 0.5
        } else {
            (-dx * 0.5).clamp(30. * z, 160. * z)
        };
        let reach = Vec2::new(reach.max((b.y - a.y).abs().min(24. * z) * 0.5), 0.);
        Self([a, a + reach, b - reach, b])
    }
    fn draw(self, list: &mut DisplayList, width: f32, color: Color) {
        let [a, b, c, d] = self.0;
        list.cubic(a, b, c, d, width, color);
    }
    /// A rectangle that the curve does not leave: curves stay between their points.
    fn area(self) -> Rect {
        let [a, b, c, d] = self.0;
        let (low, high) = (a.x.min(c.x).min(d.x), a.x.max(b.x).max(d.x));
        Rect::new(low, a.y.min(d.y), high, a.y.max(d.y))
    }
    fn distance(self, p: Point) -> f32 {
        let [a, b, c, d] = self.0;
        let pieces = DisplayList::cubic_segments(a, b, c, d);
        pieces
            .map(|(a, b)| {
                let (v, w) = (b - a, p - a);
                let along = (v.x * w.x + v.y * w.y) / (v.x * v.x + v.y * v.y).max(f32::EPSILON);
                let off = p - (a + v * along.clamp(0., 1.));
                off.x.hypot(off.y)
            })
            .fold(f32::INFINITY, f32::min)
    }
}

/// Wires start and end at the sides of cards, beside the pins.
fn wire_curve(board: &Board, wire: &Wire, z: f32, shown: impl Fn(usize) -> Rect) -> Curve {
    let end = |at: PinAt| {
        let r = shown(at.card);
        let y = board.cards[at.card].pin(r, z, at.row, at.input).y;
        Point::new(if at.input { r.x() } else { r.max.x }, y)
    };
    Curve::new(end(wire.from), end(wire.to), z)
}

/// Texts of a card, kept from frame to frame.
#[derive(Default)]
struct Texts {
    title: TextCache,
    pins: Vec<TextCache>,
    icon: IconText,
    switch: IconText,
}

fn draw_card(
    cx: &mut PaintCx<'_>,
    board: &Board,
    at: usize,
    f: &Frame<'_>,
    w: &Wiring,
    texts: &mut Texts,
) {
    let c = &board.cards[at];
    if c.kind == Kind::Note {
        return;
    }
    let (r, z) = (f.rect(c.key(), c.rect), f.camera.zoom());
    let selected = f.selected.contains(&c.key());
    let radius = card::RADIUS * z;
    let list = cx.list();
    list.fill_rounded_rect(r, radius, look::CARD);
    if selected {
        let width = (1.6 * z).max(1.);
        list.stroke_rounded_rect(
            r.inflate(width, width),
            radius + width,
            Border::new(width, look::SELECTED),
        );
    } else if f.hovered == Some(c.key()) {
        list.stroke_rounded_rect(r, radius, Border::new(1., look::CARD.mix(look::WIRE, 0.6)));
    }
    let detail = z >= DETAIL;
    let style = text(z);
    texts
        .pins
        .resize_with(c.inputs.len() + c.outputs.len(), TextCache::default);
    if detail {
        let middle = r.y() + card::TITLE * z;
        let (icon, color) = look::icon(c.kind);
        let color = if c.off {
            color.mix(look::CARD, 0.65)
        } else {
            color
        };
        let place = Point::new(r.x() + card::SIDE * z, middle);
        texts.icon.paint(cx, icon, place, card::ICON * z, color);
        let title = texts.title.get(cx.fonts(), &c.name, &look::title(z));
        let y = (middle - title.size().height / 2.).round();
        let ink = if c.off { look::LABEL } else { look::TITLE };
        cx.list()
            .text(Point::new(r.x() + card::NAME * z, y), &title, ink);
        if let Some(at) = c.switch(r, z) {
            let ink = if c.off { look::SELECTED } else { look::WIRE };
            texts.switch.paint(cx, look::POWER, at, 17. * z, ink);
        }
    }
    let sides = [(true, &c.inputs), (false, &c.outputs)];
    let pins = sides.iter().flat_map(|(input, pins)| {
        let rows = pins.iter().enumerate();
        rows.map(move |(row, pin)| (*input, row, pin))
    });
    for (i, (input, row, pin)) in pins.enumerate() {
        let here = PinAt {
            card: at,
            row,
            input,
        };
        let middle = c.pin(r, z, row, input);
        let mut color = look::color(pin.carries);
        let mut size = card::DOT * z;
        if let Some((start, _)) = w.drawn {
            // While a wire is drawn, pins that it does not fit step back.
            if start != here && board.pair(start, here).is_none() {
                color = color.mix(look::CARD, 0.75);
            }
        }
        if w.pin == Some(here) {
            size *= 1.45;
        }
        // On whole pixels, or small circles come out oval.
        let dot = Rect::from_xywh(
            (middle.x - size).round(),
            (middle.y - size).round(),
            2. * size,
            2. * size,
        );
        cx.list().fill_rounded_rect(dot, size, color);
        if detail {
            let label = texts.pins[i].get(cx.fonts(), pin.label, &style);
            let size = label.size();
            let side = card::LABEL * z;
            let x = if input {
                r.x() + side
            } else {
                r.max.x - side - size.width
            };
            let y = (middle.y - size.height / 2.).round();
            cx.list().text(Point::new(x, y), &label, look::LABEL);
        }
    }
}

/// A frame with a title, below everything else.
fn draw_note(cx: &mut PaintCx<'_>, c: &Card, f: &Frame<'_>, texts: &mut Texts) {
    let z = f.camera.zoom();
    // The canvas moves its title, and the rest goes along.
    let bar = f.rect(c.key(), c.grip());
    let r = Rect::from_xywh(bar.x(), bar.y(), c.rect.width() * z, c.rect.height() * z);
    if !r.overlaps(f.viewport) {
        return;
    }
    let radius = card::RADIUS * z;
    let (icon, color) = look::icon(Kind::Note);
    cx.list()
        .fill_rounded_rect(r, radius, color.with_alpha(0.07));
    let edge = if f.selected.contains(&c.key()) {
        look::SELECTED
    } else {
        color.with_alpha(0.22)
    };
    let edge = Border::new((1.2 * z).max(1.), edge);
    cx.list().stroke_rounded_rect(r, radius, edge);
    if z < DETAIL {
        return;
    }
    let middle = Point::new(r.x() + card::SIDE * z, bar.center().y);
    texts.icon.paint(cx, icon, middle, 17. * z, color);
    let room = (r.width() - (card::NAME + 8.) * z).max(0.);
    let title = texts
        .title
        .get_elided(cx.fonts(), &c.name, &look::title(z), room);
    let y = (bar.center().y - title.size().height / 2.).round();
    cx.list()
        .text(Point::new(r.x() + card::NAME * z, y), &title, look::TITLE);
    // The corner that makes it larger.
    for i in 1..=2_u8 {
        let by = f32::from(i) * 5. * z;
        let (x, y) = (r.max.x - 3. * z, r.max.y - 3. * z);
        cx.list().line(
            Point::new(x - by, y),
            Point::new(x, y - by),
            1.,
            look::LABEL,
        );
    }
}

fn draw(
    cx: &mut PaintCx<'_>,
    board: &Board,
    f: &Frame<'_>,
    w: &Wiring,
    (texts, notes): &mut (Vec<Texts>, Vec<Texts>),
) {
    let z = f.camera.zoom();
    let all = board.cards.iter().take_while(|c| c.kind == Kind::Note);
    for (i, c) in all.enumerate() {
        if notes.len() <= i {
            notes.push(Texts::default());
        }
        draw_note(cx, c, f, &mut notes[i]);
    }
    let shown = |i: usize| f.rect(board.cards[i].key(), board.cards[i].rect);
    let width = (1.5 * z).max(1.);
    for wire in &board.wires {
        let curve = wire_curve(board, wire, z, shown);
        if !curve.area().inflate(2., 2.).overlaps(f.viewport) {
            continue;
        }
        let near = w.over == Some(wire.link) || w.chosen == Some(wire.link);
        let touched = w.pin.is_some_and(|p| p == wire.from || p == wire.to);
        let (width, color) = if near || touched {
            (width * 1.5, look::color(wire.carries))
        } else {
            (width, look::WIRE)
        };
        curve.draw(cx.list(), width, color);
    }
    if texts.len() < f.visible.len() {
        texts.resize_with(f.visible.len(), Texts::default);
    }
    for (texts, &i) in texts.iter_mut().zip(f.visible) {
        draw_card(cx, board, i, f, w, texts);
    }
    if let Some((start, pointer)) = w.drawn {
        let middle = |p: PinAt| board.cards[p.card].pin(shown(p.card), z, p.row, p.input);
        let fits = w.pin.filter(|p| board.pair(start, *p).is_some());
        let end = fits.map_or(pointer, middle);
        let (a, b) = if start.input {
            (end, middle(start))
        } else {
            (middle(start), end)
        };
        Curve::new(a, b, z).draw(
            cx.list(),
            width * 1.5,
            look::color(board.info(start).carries),
        );
    }
}

impl GraphView {
    pub fn new(document: Document) -> Self {
        let wiring = Shared::default();
        let (shared, mut texts) = (Rc::clone(&wiring), Default::default());
        let canvas = Canvas::new(
            document.board,
            document.camera,
            document.selection,
            move |cx, board, frame| draw(cx, board, frame, &shared.borrow(), &mut texts),
        )
        .on_move(move |ids, by| document.apply(Edit::Move(ids.clone(), by)))
        .named("Node graph");
        Self {
            document,
            canvas,
            wiring,
            tapping: false,
            carried: None,
            sized: None,
        }
    }
    /// After a note was moved, only it stays selected, so that deleting it leaves the rest.
    fn put_down(&mut self, event: &Event) {
        let over = matches!(event, Event::PointerUp { .. } | Event::WindowFocusLost);
        if over && let Some(note) = self.carried.take() {
            self.document.select(Some(note));
        }
    }
    fn camera(&self, cx: &EventCx<'_>) -> Camera {
        self.canvas
            .view(cx.rect(), CanvasStyle::resolve(&cx.styles()))
    }
    fn set(&self, cx: &mut EventCx<'_>, change: impl FnOnce(&mut Wiring)) {
        let mut wiring = self.wiring.borrow_mut();
        let before = *wiring;
        change(&mut wiring);
        if *wiring != before {
            cx.request_paint();
        }
    }
    /// The nearest pin in reach. Cards that lie on top hide what is below them.
    fn pin_at(&self, cx: &EventCx<'_>, p: Point) -> Option<PinAt> {
        let (camera, board) = (self.camera(cx), self.document.board.get_untracked());
        let (world, reach) = (camera.world(cx.rect(), p), NEAR_PIN / camera.zoom());
        for (at, c) in board.cards.iter().enumerate().rev() {
            if !c.rect.inflate(reach, reach).contains(world) {
                continue;
            }
            let rows = [(true, c.inputs.len()), (false, c.outputs.len())];
            let pins = rows.into_iter().flat_map(|(input, count)| {
                (0..count).map(move |row| PinAt {
                    card: at,
                    row,
                    input,
                })
            });
            let far = |pin: &PinAt| {
                let v = c.pin(c.rect, 1., pin.row, pin.input) - world;
                v.x.hypot(v.y)
            };
            let best = pins.min_by(|a, b| far(a).total_cmp(&far(b)));
            if let Some(pin) = best.filter(|p| far(p) <= reach) {
                return Some(pin);
            }
            if c.grip().contains(world) {
                return None;
            }
        }
        None
    }
    fn wire_at(&self, cx: &EventCx<'_>, p: Point) -> Option<Link> {
        let (camera, board) = (self.camera(cx), self.document.board.get_untracked());
        let (world, z) = (camera.world(cx.rect(), p), camera.zoom());
        if board.cards.iter().any(|c| c.grip().contains(world)) {
            return None;
        }
        let far = board.wires.iter().map(|w| {
            let curve = wire_curve(&board, w, 1., |i| board.cards[i].rect);
            let away = !curve
                .area()
                .inflate(NEAR_WIRE / z, NEAR_WIRE / z)
                .contains(world);
            // Most wires are far away, which is cheap to see.
            (
                w.link,
                if away {
                    f32::INFINITY
                } else {
                    curve.distance(world) * z
                },
            )
        });
        let near = far.filter(|(_, d)| *d <= NEAR_WIRE);
        near.min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(link, _)| link)
    }
    /// The card under the pointer.
    fn card_at(&self, cx: &EventCx<'_>, p: Point) -> Option<usize> {
        let world = self.camera(cx).world(cx.rect(), p);
        let board = self.document.board.get_untracked();
        board.cards.iter().rposition(|c| c.grip().contains(world))
    }
    /// The note whose corner is under the pointer.
    fn corner_at(&self, cx: &EventCx<'_>, p: Point) -> Option<NodeId> {
        let camera = self.camera(cx);
        let (world, near) = (camera.world(cx.rect(), p), 14. / camera.zoom().max(0.5));
        let board = self.document.board.get_untracked();
        let mut notes = board.cards.iter().rev().filter(|c| c.kind == Kind::Note);
        let v = |c: &&Card| c.rect.max - world;
        let found = notes.find(|c| (0. ..near).contains(&v(c).x) && (0. ..near).contains(&v(c).y));
        found.map(|c| c.id)
    }
    /// The menu of the selected nodes, after a right-click on one of them.
    fn menu(&self, cx: &mut EventCx<'_>, at: usize, p: Point) {
        let document = self.document;
        let card = &document.board.get_untracked().cards[at];
        if !document.selection.with(|s| s.contains(&card.key())) {
            document.select(Some(card.id));
        }
        let (id, name) = (card.id, card.name.clone());
        let mut entries = vec![MenuEntry::item("Rename…", None, move |cx| {
            rename(cx, document, id, &name);
        })];
        entries.extend(crate::bars::nodes(document, false));
        Dropdown::new(entries).open_at(cx, Rect::from_xywh(p.x, p.y, 0., 0.));
    }
    fn switch_at(&self, cx: &EventCx<'_>, p: Point) -> Option<usize> {
        let at = self.card_at(cx, p)?;
        let world = self.camera(cx).world(cx.rect(), p);
        let board = self.document.board.get_untracked();
        let c = &board.cards[at];
        let v = c.switch(c.rect, 1.)? - world;
        (v.x.hypot(v.y) <= 10.).then_some(at)
    }

    /// Lets go of a wire: on a pin, on a card with a number to drive, or on free space for a
    /// new node.
    fn drop_wire(&self, cx: &mut EventCx<'_>, start: PinAt, p: Point) {
        self.set(cx, |w| *w = Wiring::default());
        cx.set_cursor(CursorIcon::Default);
        if !cx.rect().contains(p) {
            return;
        }
        let (document, board) = (self.document, self.document.board.get_untracked());
        if let Some(pin) = self.pin_at(cx, p) {
            if let Some((from, to)) = board.pair(start, pin) {
                document.apply(Edit::Connect(from, to));
            }
            return;
        }
        let Some(at) = self.card_at(cx, p) else {
            let at = self.camera(cx).world(cx.rect(), p);
            return add(cx, document, at, Some((&board, start)));
        };
        let (card, carries) = (&board.cards[at], board.info(start).carries);
        if start.input || at == start.card || carries != Carries::Number {
            return;
        }
        let from = board.end(start);
        let id = card.id;
        let found = targets(card.kind, carries);
        let items = found.iter().map(|t| {
            let label = match t {
                Target::Input(i) => i.label,
                Target::Driven(p) => p.label,
            };
            (String::new(), label.to_owned())
        });
        let items: Vec<_> = items.collect();
        if !items.is_empty() {
            SearchPalette::open_titled(cx, "Which number should it drive?", items, move |i| {
                document.apply(Edit::Connect(from, (id, found[i].key())));
            });
        }
    }
    fn press(
        &mut self,
        cx: &mut EventCx<'_>,
        p: Point,
        button: PointerButton,
        clicks: u32,
    ) -> bool {
        let document = self.document;
        let board = document.board.get_untracked();
        self.set(cx, |w| w.chosen = None);
        let primary = button == PointerButton::Primary;
        if !primary && button != PointerButton::Secondary {
            return false;
        }
        if primary && let Some(at) = self.switch_at(cx, p) {
            document.apply(Edit::Switch(board.cards[at].id));
            return true;
        }
        if let Some(pin) = self.pin_at(cx, p) {
            if primary {
                self.set(cx, |w| w.drawn = Some((pin, p)));
            } else if let Some(wire) = board.wires.iter().rev().find(|w| w.to == pin) {
                document.apply(Edit::Disconnect(wire.link));
            }
            return true;
        }
        if let Some(link) = self.wire_at(cx, p) {
            if primary {
                document.selection.set_if_changed(Selection::new());
                self.set(cx, |w| w.chosen = Some(link));
            } else {
                document.apply(Edit::Disconnect(link));
            }
            return true;
        }
        if primary && let Some(note) = self.corner_at(cx, p) {
            document.select(Some(note));
            document.settle();
            self.sized = Some(note);
            return true;
        }
        if let Some(at) = self.card_at(cx, p) {
            let (id, name) = (board.cards[at].id, board.cards[at].name.clone());
            if !primary {
                self.menu(cx, at, p);
                return true;
            }
            if clicks == 2 {
                rename(cx, document, id, &name);
                return true;
            }
            let held = cx.modifiers();
            if board.cards[at].kind == Kind::Note && !held.shift && !held.command() {
                document.selection.set(document.with_contents(id));
                self.carried = Some(id);
            }
            if document.layout.tab.get_untracked() == LIBRARY {
                document.layout.tab.set(DETAILS);
            }
        }
        let free = self.card_at(cx, p).is_none();
        if free && (!primary || clicks == 2) {
            let at = self.camera(cx).world(cx.rect(), p);
            add(cx, document, at, None);
            return true;
        }
        false
    }
}

fn rename(cx: &mut EventCx<'_>, document: Document, id: NodeId, name: &str) {
    Dialog::prompt(cx, "Name", name.to_owned(), move |name| {
        document.rename(id, &name);
        document.settle();
    });
}
/// Lets people choose a new node. With a wire, only kinds that it fits are offered.
pub fn add(cx: &mut EventCx<'_>, document: Document, at: Point, wire: Option<(&Board, PinAt)>) {
    let mut kinds = vec![];
    for &kind in Kind::ALL {
        let link = match wire {
            None => Some(None),
            Some((board, start)) => {
                let (end, carries) = (board.end(start), board.info(start).carries);
                let key = if start.input {
                    let mut outputs = kind.outputs().iter();
                    outputs.find(|o| o.carries == carries).map(|o| o.key)
                } else {
                    targets(kind, carries).first().map(Target::key)
                };
                key.map(|key| Some((end, start.input, key)))
            }
        };
        if let Some(link) = link {
            kinds.push((kind, link));
        }
    }
    let items = kinds.iter();
    let items = items.map(|(k, _)| (k.group().to_owned(), k.name().to_owned()));
    let items = items.collect();
    SearchPalette::open_tree(cx, "Add a node", items, move |i| {
        let (kind, wire) = kinds[i];
        document.apply(Edit::Add { kind, at, wire });
    });
}

impl Widget for GraphView {
    fn measure(&mut self, cx: &mut MeasureCx<'_>) -> astra::layout::SizeHint {
        self.canvas.measure(cx)
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        // An undo can take away the pins that the pointer was at.
        let board = self.document.board.get();
        {
            let mut w = self.wiring.borrow_mut();
            let there = |p: PinAt| {
                let card = board.cards.get(p.card);
                card.is_some_and(|c| {
                    p.row
                        < if p.input {
                            c.inputs.len()
                        } else {
                            c.outputs.len()
                        }
                })
            };
            w.pin = w.pin.filter(|p| there(*p));
            w.drawn = w.drawn.filter(|(p, _)| there(*p));
        }
        let style = CanvasStyle::resolve(&cx.styles());
        let camera = self.canvas.view(cx.rect(), style);
        self.document.view.set_if_changed(Some((cx.rect(), camera)));
        self.canvas.paint(cx);
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        // Held, Space moves the graph; tapped, it plays and pauses as everywhere.
        match event {
            Event::Key(k) if k.key.is(NamedKey::Space) => {
                if k.pressed {
                    self.tapping |= !k.repeat;
                } else if std::mem::take(&mut self.tapping) {
                    self.document.player.toggle();
                }
            }
            Event::PointerDown { .. } | Event::Key(_) | Event::FocusOut => self.tapping = false,
            _ => {}
        }
        if let Some(note) = self.sized {
            match event {
                Event::PointerMove { position } => {
                    let world = self.camera(cx).world(cx.rect(), *position);
                    let board = self.document.board.get_untracked();
                    if let Some(c) = board.cards.iter().find(|c| c.id == note) {
                        let size = world - c.rect.min;
                        let size = [("width", size.x.round()), ("height", size.y.round())];
                        self.document.put(note, &size);
                    }
                    cx.set_cursor(CursorIcon::Grabbing);
                }
                Event::PointerUp { .. } | Event::WindowFocusLost | Event::FocusOut => {
                    self.sized = None;
                    self.document.settle();
                }
                _ => {}
            }
            return Propagation::Stop;
        }
        if self.canvas.dragging() {
            let result = self.canvas.event(cx, event);
            self.put_down(event);
            return result;
        }
        let wiring = *self.wiring.borrow();
        if let Some((start, _)) = wiring.drawn {
            match event {
                Event::PointerMove { position } => {
                    let pin = self.pin_at(cx, *position);
                    self.set(cx, |w| (w.drawn, w.pin) = (Some((start, *position)), pin));
                    cx.set_cursor(CursorIcon::Crosshair);
                }
                Event::PointerUp {
                    position,
                    button: PointerButton::Primary,
                } => {
                    self.drop_wire(cx, start, *position);
                }
                Event::WindowFocusLost | Event::FocusOut => self.set(cx, |w| w.drawn = None),
                Event::Key(k) if k.pressed && k.key.is(NamedKey::Escape) => {
                    self.set(cx, |w| w.drawn = None);
                }
                _ => {}
            }
            return Propagation::Stop;
        }
        match event {
            Event::PointerLeave => self.set(cx, |w| (w.pin, w.over) = (None, None)),
            Event::PointerMove { position } if !self.canvas.pan_mode() => {
                let pin = self.pin_at(cx, *position);
                let over = pin.is_none().then(|| self.wire_at(cx, *position)).flatten();
                self.set(cx, |w| (w.pin, w.over) = (pin, over));
                let result = self.canvas.event(cx, event);
                if pin.is_some() {
                    cx.set_cursor(CursorIcon::Crosshair);
                } else if self.corner_at(cx, *position).is_some() {
                    cx.set_cursor(CursorIcon::Grab);
                } else if over.is_some() || self.switch_at(cx, *position).is_some() {
                    cx.set_cursor(CursorIcon::Pointer);
                }
                return result;
            }
            Event::PointerDown {
                position,
                button,
                clicks,
            } if !self.canvas.pan_mode() => {
                if self.press(cx, *position, *button, u32::from(*clicks)) {
                    return Propagation::Stop;
                }
            }
            Event::Key(k) if k.pressed => {
                let gone = k.key.is(NamedKey::Delete) || k.key.is(NamedKey::Backspace);
                if gone && let Some(link) = wiring.chosen {
                    self.set(cx, |w| w.chosen = None);
                    self.document.apply(Edit::Disconnect(link));
                    return Propagation::Stop;
                }
                if gone {
                    let ids = self.document.selection.get_untracked();
                    self.document.apply(Edit::Delete(ids));
                    return Propagation::Stop;
                }
                let at = self.camera(cx).center;
                if k.key.is(NamedKey::F2) {
                    let node = self
                        .document
                        .selected()
                        .and_then(|id| self.document.node(id));
                    if let Some(node) = node {
                        rename(cx, self.document, node.id(), &node.name);
                    }
                    return Propagation::Stop;
                }
                if matches!(&k.key, Key::Character(c) if c.eq_ignore_ascii_case("c"))
                    && !k.modifiers.command()
                {
                    let ids = self.document.selection.get_untracked();
                    self.document.apply(Edit::Note(ids, at));
                    return Propagation::Stop;
                }
                let plus = matches!(&k.key, Key::Named(NamedKey::Insert | NamedKey::Tab));
                if plus && !k.modifiers.shift {
                    add(cx, self.document, at, None);
                    return Propagation::Stop;
                }
            }
            _ => {}
        }
        let result = self.canvas.event(cx, event);
        self.put_down(event);
        result
    }
    fn accepts_focus(&self) -> bool {
        self.canvas.accepts_focus()
    }
    fn role(&self) -> Role {
        self.canvas.role()
    }
    fn access_state(&self) -> AccessState {
        self.canvas.access_state()
    }
    fn label(&self) -> Option<String> {
        self.canvas.label()
    }
    fn value(&self) -> Option<String> {
        self.canvas.value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::{Element, InputEvent, Ui};
    use std::time::Duration;
    use vfx_model::Effect;

    /// A window with a graph, and a hand on the mouse.
    struct Desk {
        ui: Ui,
        document: Document,
    }
    impl Desk {
        fn new(effect: Effect) -> Self {
            let document = Document::new(effect, None);
            let view = Element::new(GraphView::new(document));
            let mut ui = Ui::with_theme(fonts(), theme(), view);
            ui.set_size(Size::new(1000., 600.));
            ui.frame(Duration::ZERO);
            Self { ui, document }
        }
        fn screen(&self, find: impl Fn(&Board) -> Point) -> Point {
            let (area, camera) = self.document.view.get_untracked().unwrap();
            self.document.board.with(|b| camera.project(area, find(b)))
        }
        fn pin(&self, node: NodeId, key: &str) -> Point {
            self.screen(|b| {
                let c = b.cards.iter().find(|c| c.id == node).unwrap();
                let row = |pins: &[crate::board::Pin]| pins.iter().position(|p| p.key == key);
                match row(&c.inputs) {
                    Some(row) => c.pin(c.rect, 1., row, true),
                    None => c.pin(c.rect, 1., row(&c.outputs).unwrap(), false),
                }
            })
        }
        fn button(&mut self, button: PointerButton, pressed: bool) {
            self.ui
                .handle_input(InputEvent::PointerButton { button, pressed });
            self.ui.frame(Duration::ZERO);
        }
        fn drag(&mut self, button: PointerButton, from: Point, to: Point) {
            self.ui.handle_input(InputEvent::PointerMove(from));
            self.button(button, true);
            self.ui.handle_input(InputEvent::PointerMove(to));
            self.ui.frame(Duration::ZERO);
            self.button(button, false);
        }
        fn links(&self) -> usize {
            self.document.board.with(|b| b.wires.len())
        }
    }

    fn three() -> (Desk, [NodeId; 3]) {
        let mut e = Effect::new("Test");
        let kinds = [Kind::Push, Kind::Drag, Kind::Gas];
        let ids = kinds.map(|k| e.add(k, k.name()).unwrap());
        for (id, at) in ids.into_iter().zip([[0., 0.], [0., 150.], [350., 0.]]) {
            e.node_mut(id).unwrap().at = at;
        }
        (Desk::new(e), ids)
    }

    #[test]
    fn wires_are_drawn_with_the_mouse() {
        let (mut desk, [push, drag, gas]) = three();
        for from in [push, drag] {
            let (from, to) = (desk.pin(from, "force"), desk.pin(gas, "forces"));
            desk.drag(PointerButton::Primary, from, to);
        }
        assert_eq!(desk.links(), 2, "both forces end at one pin");
        // The other way round, from an input to an output that does not fit.
        let (from, to) = (desk.pin(gas, "sources"), desk.pin(push, "force"));
        desk.drag(PointerButton::Primary, from, to);
        assert_eq!(desk.links(), 2);
        let pin = desk.pin(gas, "forces");
        desk.drag(PointerButton::Secondary, pin, pin);
        assert_eq!(desk.links(), 1);
    }

    #[test]
    fn a_wire_can_be_hit_and_removed() {
        let (mut desk, [_, drag, gas]) = three();
        let (from, to) = (desk.pin(drag, "force"), desk.pin(gas, "forces"));
        desk.drag(PointerButton::Primary, from, to);
        // Halfway between the two cards lies the middle of the curve.
        let middle = desk.screen(|b| {
            let w = b.wires[0];
            let [a, _, _, d] = wire_curve(b, &w, 1., |i| b.cards[i].rect).0;
            Point::new((a.x + d.x) / 2., (a.y + d.y) / 2.)
        });
        desk.drag(PointerButton::Secondary, middle, middle);
        assert_eq!(desk.links(), 0);
    }

    #[test]
    fn a_note_takes_its_nodes_along_and_can_be_sized() {
        let (mut desk, [push, drag, gas]) = three();
        let d = desk.document;
        d.selection.set([1, 2].into());
        d.apply(Edit::Note(d.selection.get(), Point::ZERO));
        desk.ui.frame(Duration::ZERO);
        let note = d.selected().unwrap();
        let at = |id: NodeId| d.node(id).unwrap().at;
        let before = [push, drag, gas, note].map(at);
        let title = desk.screen(|b| b.cards[0].rect.min + Vec2::new(60., 17.));
        desk.drag(PointerButton::Primary, title, title + Vec2::new(40., 30.));
        let after = [push, drag, gas, note].map(at);
        for i in [0, 1, 3] {
            assert!(after[i][0] > before[i][0] + 10., "{i}");
        }
        assert_eq!(after[2], before[2]);
        assert_eq!(
            d.selected(),
            Some(note),
            "only the note is selected afterwards"
        );
        let corner = desk.screen(|b| b.cards[0].rect.max - Vec2::new(5., 5.));
        let width = || d.node(note).unwrap().number("width").unwrap();
        let old = width();
        desk.drag(PointerButton::Primary, corner, corner + Vec2::new(50., 40.));
        assert!(width() > old + 10., "{old} {}", width());
        // Inside it, free space is free.
        let free = desk.screen(|b| b.cards[0].rect.max - Vec2::new(40., 10.));
        desk.drag(PointerButton::Primary, free, free);
        assert!(d.selection.with(|s| s.is_empty()));
    }

    #[test]
    fn the_switch_turns_a_node_off_and_a_card_can_be_moved() {
        let (mut desk, _) = three();
        let place = |b: &Board| (b.cards[0].off, b.cards[0].rect.min);
        let (_, before) = desk.document.board.with(|b| place(b));
        let switch = desk.screen(|b| b.cards[0].switch(b.cards[0].rect, 1.).unwrap());
        desk.drag(PointerButton::Primary, switch, switch);
        assert_eq!(desk.document.board.with(|b| place(b)), (true, before));
        let title = desk.screen(|b| b.cards[0].rect.min + Vec2::new(50., 17.));
        desk.drag(PointerButton::Primary, title, title + Vec2::new(30., 20.));
        let (_, after) = desk.document.board.with(|b| place(b));
        assert!(
            after.x > before.x && after.y > before.y,
            "{before:?} {after:?}"
        );
    }
}
