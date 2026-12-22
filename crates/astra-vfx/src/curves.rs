//! The graph on which people draw how something changes, with shapes to begin with.

use crate::document::Document;
use crate::look;
use crate::parts::{button, dashes, drawn, trace};
use crate::settings::{field_at, right_of_field};
use astra::layout::{Extent, SizeHint};
use astra::reactive::{Signal, untrack};
use astra::render::Border;
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::TextCache;
use astra::{Color, CursorIcon, Key, NamedKey, Point, PointerButton, Rect};
use vfx_model::{Curve, MAX_KNOTS, NodeId, Preset, Value};

/// What is free around the graph for its numbers, and the height of the buttons below.
const LEFT: f32 = 44.;
const TOP: f32 = 8.;
const BOTTOM: f32 = 24.;
const BUTTONS: f32 = 34.;
/// How near the pointer has to be to a point.
const NEAR: f32 = 9.;
/// The least distance between two points.
const APART: f32 = 0.002;
/// The colour of the line.
const LINE: Color = Color::from_hex(0x35D0C0);

/// The graph of one setting, with its buttons.
pub fn graph(document: Document, id: NodeId, key: &'static str, large: Signal<bool>) -> Element {
    let change = move |change: fn(&Curve) -> Curve| {
        let old = untrack(|| document.node(id)).and_then(|n| n.curve(key));
        if let Some(old) = old {
            put(document, id, key, change(&old));
        }
    };
    let mut buttons = vec![
        button(look::FLIP, "Turn it round from left to right", move |_| {
            change(Curve::turned);
        }),
        button(look::FLOP, "Turn it upside down", move |_| {
            change(Curve::upside_down);
        }),
    ];
    buttons.extend(Preset::ALL.map(|preset| {
        let curve = preset.curve();
        let act = move |_: &mut EventCx<'_>| put(document, id, key, preset.curve());
        drawn(preset.name(), 26., act, move |cx, r, ink| {
            let r = r.inflate(-6., -8.);
            let points: Vec<_> = (0..=12_u8)
                .map(|i| at(r, f32::from(i) / 12., curve.at(f32::from(i) / 12.)))
                .collect();
            trace(cx.list(), &points, 1.4, ink);
        })
    }));
    Element::new(Sheet { large })
        .child(Graph {
            document,
            id,
            key,
            chosen: None,
            held: None,
            texts: Default::default(),
        })
        .children(buttons)
}
/// Sets a whole curve as a step of its own.
fn put(document: Document, id: NodeId, key: &'static str, curve: Curve) {
    document.settle();
    document.set(id, key, Value::Curve(curve));
    document.settle();
}

/// The graph above its buttons.
struct Sheet {
    large: Signal<bool>,
}
impl Widget for Sheet {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        let height = if self.large.get() { 380. } else { 200. };
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(height + BUTTONS))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let mut r = cx.rect();
        // Below the fields, where that leaves enough for drawing.
        if r.width() > 480. {
            let left = r.x() + field_at(r.width()) - LEFT;
            r = Rect::new(left, r.y(), right_of_field(r) + 20., r.max.y);
        }
        let split = r.max.y - BUTTONS;
        cx.place_child(0, Rect::new(r.x(), r.y(), r.max.x, split));
        let count = cx.child_count() - 1;
        let left = r.x() + LEFT;
        let wide = ((r.max.x - 14. - left) / (count as f32 + 0.5)).clamp(1., 30.);
        for i in 0..count {
            // The two that turn it stand apart.
            let gap = if i < 2 { 0. } else { wide * 0.5 };
            let x = left + i as f32 * wide + gap;
            let size = (wide - 2.).max(1.);
            cx.place_child(i + 1, Rect::from_xywh(x, split + 2., size, 26.));
        }
    }
    fn paint(&mut self, _: &mut PaintCx<'_>) {}
}

/// What the pointer holds: a point, or the handle at its left or right.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Knot,
    Handle(usize),
}
struct Graph {
    document: Document,
    id: NodeId,
    key: &'static str,
    chosen: Option<usize>,
    held: Option<Held>,
    texts: [TextCache; 14],
}
type Knots = Vec<(f32, f32, f32, f32)>;
fn knots(curve: &Curve) -> Knots {
    let all = curve.knots().iter();
    all.map(|k| (k.at, k.value, k.slopes[0], k.slopes[1]))
        .collect()
}
fn area(r: Rect) -> Rect {
    Rect::new(
        r.x() + LEFT,
        r.y() + TOP,
        (r.max.x - 20.).max(r.x() + LEFT + 1.),
        r.max.y - BOTTOM,
    )
}
fn at(area: Rect, at: f32, value: f32) -> Point {
    Point::new(
        area.x() + area.width() * at,
        area.max.y - area.height() * value,
    )
}
/// Where the handles of a point are. A third of the way to the next point, as curves are
/// drawn by hand in most programs.
fn handles(knots: &Knots, i: usize) -> [Option<(f32, f32)>; 2] {
    let (x, y, before, after) = knots[i];
    let left = i.checked_sub(1).map(|j| (x - knots[j].0) / 3.);
    let right = knots.get(i + 1).map(|n| (n.0 - x) / 3.);
    [
        left.map(|w| (x - w, y - before * w)),
        right.map(|w| (x + w, y + after * w)),
    ]
}
impl Graph {
    fn now(&self) -> Option<Curve> {
        self.document.node(self.id)?.curve(self.key)
    }
    fn set(&self, knots: &Knots) {
        if let Ok(curve) = Curve::new(knots) {
            self.document.set(self.id, self.key, Value::Curve(curve));
        }
    }
    /// What is at a place: a handle of the chosen point, or a point.
    fn hit(&self, knots: &Knots, area: Rect, p: Point) -> Option<(usize, Held)> {
        let near = |(x, y): (f32, f32)| {
            let v = at(area, x, y.clamp(-0.05, 1.05)) - p;
            v.x.hypot(v.y) < NEAR
        };
        // Points first, as handles can lie on them.
        let point = knots.iter().position(|k| near((k.0, k.1)));
        point.map(|i| (i, Held::Knot)).or_else(|| {
            let i = self.chosen.filter(|i| *i < knots.len())?;
            let side = handles(knots, i).iter().position(|h| h.is_some_and(near))?;
            Some((i, Held::Handle(side)))
        })
    }
    fn remove(&mut self, knots: &mut Knots, i: usize) {
        if knots.len() > 1 && i < knots.len() {
            knots.remove(i);
            self.chosen = None;
            self.document.settle();
            self.set(knots);
            self.document.settle();
        }
    }
    fn drag(&self, knots: &mut Knots, area: Rect, p: Point, both: bool) {
        let (Some(i), Some(held)) = (self.chosen.filter(|i| *i < knots.len()), self.held) else {
            return;
        };
        let x = (p.x - area.x()) / area.width();
        let y = (area.max.y - p.y) / area.height().max(1.);
        match held {
            Held::Knot => {
                // Between its neighbours, so that it stays the same one.
                let low = i.checked_sub(1).map_or(0., |j| knots[j].0 + APART);
                let high = knots.get(i + 1).map_or(1., |n| n.0 - APART);
                if low <= high {
                    knots[i].0 = x.clamp(low, high);
                }
                knots[i].1 = y.clamp(0., 1.);
            }
            Held::Handle(side) => {
                let (x0, y0, ..) = knots[i];
                let run = if side == 0 {
                    (x0 - x).max(APART)
                } else {
                    (x - x0).max(APART)
                };
                let rise = if side == 0 { y0 - y } else { y - y0 };
                let slope = (rise / run).clamp(-500., 500.);
                if both || side == 0 {
                    knots[i].2 = slope;
                }
                if both || side == 1 {
                    knots[i].3 = slope;
                }
            }
        }
        self.set(knots);
    }
}
impl Widget for Graph {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let a = area(cx.rect());
        let Some(curve) = self.now() else {
            return;
        };
        cx.list().fill_rounded_rect(a, 3., look::CARD);
        let faint = look::WIRE;
        let middle = at(a, 0.5, 0.5);
        for (from, to) in [
            (Point::new(a.x(), middle.y), Point::new(a.max.x, middle.y)),
            (Point::new(middle.x, a.y()), Point::new(middle.x, a.max.y)),
        ] {
            dashes(cx.list(), from, to, [5., 5.], faint);
        }
        for i in 0..=50_u8 {
            let share = f32::from(i) / 50.;
            let long = if i % 5 == 0 { 8. } else { 4. };
            let foot = at(a, share, 0.);
            let tick = Rect::from_xywh(foot.x.round(), foot.y - long, 1., long);
            cx.list().fill_rect(tick, faint);
            if i % 5 == 0 {
                let side = at(a, 0., share);
                let long = if i % 25 == 0 { 8. } else { 4. };
                let tick = Rect::from_xywh(side.x, side.y.round(), long, 1.);
                cx.list().fill_rect(tick, faint);
            }
        }
        let style = look::text(0.85);
        let mut texts = self.texts.iter_mut();
        let mut write = |cx: &mut PaintCx<'_>, text: String, p: Point, right: bool| {
            let Some(cache) = texts.next() else { return };
            let text = cache.get(cx.fonts(), &text, &style);
            let size = text.size();
            let x = if right {
                p.x - size.width
            } else {
                p.x - size.width / 2.
            };
            let corner = Point::new(x.round(), (p.y - size.height / 2.).round());
            cx.list().text(corner, &text, look::LABEL);
        };
        for percent in [0_u8, 50, 100] {
            let side = at(a, 0., f32::from(percent) / 100.);
            let p = Point::new(side.x - 7., side.y);
            write(cx, format!("{percent} %"), p, true);
        }
        // As many as there is room for.
        let every: u8 = if a.width() > 460. { 10 } else { 25 };
        for percent in (0..=100).step_by(usize::from(every)) {
            let foot = at(a, percent as f32 / 100., 0.);
            let p = Point::new(foot.x, foot.y + 13.);
            write(cx, format!("{percent} %"), p, false);
        }
        let count = (a.width() / 3.).clamp(2., 1000.) as u16;
        let points = (0..=count).map(|i| {
            let x = f32::from(i) / f32::from(count);
            at(a, x, curve.at(x))
        });
        let points: Vec<_> = points.collect();
        trace(cx.list(), &points, 1.8, LINE);
        let knots = knots(&curve);
        if let Some(i) = self.chosen.filter(|i| *i < knots.len()) {
            let from = at(a, knots[i].0, knots[i].1);
            for (x, y) in handles(&knots, i).into_iter().flatten() {
                let to = at(a, x, y.clamp(-0.05, 1.05));
                cx.list().line(from, to, 1.2, look::TITLE);
                let dot = Rect::from_xywh(to.x - 3.5, to.y - 3.5, 7., 7.);
                cx.list().fill_rounded_rect(dot, 3.5, look::TITLE);
            }
        }
        for (i, k) in knots.iter().enumerate() {
            let p = at(a, k.0, k.1);
            let dot = Rect::from_xywh(p.x - 5., p.y - 5., 10., 10.);
            cx.list().fill_rounded_rect(dot, 5., LINE);
            if self.chosen == Some(i) {
                let ring = Border::new(1.5, look::SELECTED);
                cx.list().stroke_rounded_rect(dot.inflate(4., 4.), 4., ring);
            }
        }
        if cx.shows_focus() {
            let ring = Border::new(1., look::SELECTED);
            cx.list().stroke_rounded_rect(a, 3., ring);
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let Some(curve) = untrack(|| self.now()) else {
            return Propagation::Continue;
        };
        let a = area(cx.rect());
        let mut knots = knots(&curve);
        match event {
            Event::PointerDown {
                position,
                button,
                clicks,
            } => {
                let hit = self.hit(&knots, a, *position);
                match (button, hit) {
                    (PointerButton::Primary, Some((i, Held::Knot))) if *clicks == 2 => {
                        self.remove(&mut knots, i);
                    }
                    (PointerButton::Primary, Some((i, held))) => {
                        (self.chosen, self.held) = (Some(i), Some(held));
                        self.document.settle();
                    }
                    (PointerButton::Primary, None)
                        if a.inflate(4., 4.).contains(*position) && knots.len() < MAX_KNOTS =>
                    {
                        let x = ((position.x - a.x()) / a.width()).clamp(0., 1.);
                        let i = knots.partition_point(|k| k.0 < x);
                        let steep = (curve.at(x + 0.005) - curve.at(x - 0.005)) / 0.01;
                        knots.insert(i, (x, curve.at(x), steep, steep));
                        (self.chosen, self.held) = (Some(i), Some(Held::Knot));
                        self.document.settle();
                        self.drag(&mut knots, a, *position, true);
                    }
                    (PointerButton::Secondary, Some((i, Held::Knot))) => {
                        self.remove(&mut knots, i);
                    }
                    _ => return Propagation::Continue,
                }
            }
            Event::PointerMove { position } => {
                if self.held.is_some() {
                    self.drag(&mut knots, a, *position, !cx.modifiers().alt);
                    cx.set_cursor(CursorIcon::Grabbing);
                } else if self.hit(&knots, a, *position).is_some() {
                    cx.set_cursor(CursorIcon::Pointer);
                } else if a.contains(*position) {
                    cx.set_cursor(CursorIcon::Crosshair);
                }
            }
            Event::PointerUp { .. } | Event::WindowFocusLost if self.held.is_some() => {
                self.held = None;
                self.document.settle();
            }
            Event::Key(k) if k.pressed && !cx.modifiers().command() => {
                let last = knots.len() - 1;
                let i = self.chosen.unwrap_or(0).min(last);
                let by = match &k.key {
                    Key::Named(NamedKey::Delete | NamedKey::Backspace) => {
                        if let Some(i) = self.chosen {
                            self.remove(&mut knots, i);
                        }
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                    // The next point.
                    Key::Character(c) if c == "," || c == "." => {
                        let next = if c == "," {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(last)
                        };
                        self.chosen = Some(next);
                        cx.request_paint();
                        return Propagation::Stop;
                    }
                    Key::Named(NamedKey::ArrowLeft) => (-0.01, 0.),
                    Key::Named(NamedKey::ArrowRight) => (0.01, 0.),
                    Key::Named(NamedKey::ArrowUp) => (0., 0.01),
                    Key::Named(NamedKey::ArrowDown) => (0., -0.01),
                    _ => return Propagation::Continue,
                };
                (self.chosen, self.held) = (Some(i), Some(Held::Knot));
                let to = at(a, knots[i].0 + by.0, knots[i].1 + by.1);
                self.drag(&mut knots, a, to, true);
                self.held = None;
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }
    fn accepts_focus(&self) -> bool {
        true
    }
    fn role(&self) -> Role {
        Role::Slider
    }
    fn label(&self) -> Option<String> {
        Some("Curve".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Edit;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::reactive::signal;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;
    use vfx_model::{Effect, Kind};

    #[test]
    fn a_curve_is_drawn_with_the_mouse() {
        let mut e = Effect::new("Test");
        let id = e.add(Kind::Curve, "Curve").unwrap();
        let document = Document::new(e, None);
        let sheet = graph(document, id, "curve", signal(false));
        let mut ui = Ui::with_theme(fonts(), theme(), sheet);
        ui.set_size(Size::new(480., 234.));
        let mut time = 0;
        ui.frame(Duration::ZERO);
        let a = area(Rect::from_xywh(0., 0., 480., 200.));
        let now = || document.node(id).unwrap().curve("curve").unwrap();
        let mut drag = |ui: &mut Ui, button, from: Point, to: Point| {
            time += 1000;
            ui.frame(Duration::from_millis(time));
            ui.handle_input(InputEvent::PointerMove(from));
            ui.handle_input(InputEvent::PointerButton {
                button,
                pressed: true,
            });
            ui.handle_input(InputEvent::PointerMove(to));
            ui.handle_input(InputEvent::PointerButton {
                button,
                pressed: false,
            });
        };
        let (left, right) = (PointerButton::Primary, PointerButton::Secondary);
        // A new point, pulled up.
        drag(&mut ui, left, at(a, 0.5, 0.5), at(a, 0.5, 0.9));
        assert_eq!(now().knots().len(), 3);
        assert!((now().at(0.5) - 0.9).abs() < 0.01);
        // It is one step to undo, and cannot pass its neighbours.
        drag(&mut ui, left, at(a, 0.5, 0.9), at(a, 3., 0.9));
        assert!(now().knots()[1].at < 1. && now().knots()[1].at > 0.99);
        document.apply(Edit::Undo);
        document.apply(Edit::Undo);
        assert_eq!(now(), Preset::Rise.curve());
        // The handle of the first point, which is a third of the way to the last one.
        drag(&mut ui, left, at(a, 0., 0.), at(a, 0., 0.));
        drag(&mut ui, left, at(a, 1. / 3., 0.), at(a, 0.25, 0.5));
        assert!((now().knots()[0].slopes[1] - 2.).abs() < 0.05);
        drag(&mut ui, right, at(a, 0., 0.), at(a, 0., 0.));
        assert_eq!(now().knots().len(), 1);
        // The last one stays.
        drag(&mut ui, right, at(a, 1., 1.), at(a, 1., 1.));
        assert_eq!(now().knots().len(), 1);
        // The button below that turns it upside down.
        let p = Point::new(LEFT + 40., 214.);
        drag(&mut ui, left, p, p);
        assert_eq!(now().at(0.3), 0.);
    }
}
