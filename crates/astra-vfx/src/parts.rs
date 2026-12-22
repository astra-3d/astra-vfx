//! Controls that several panels share.

use crate::look::{self, Icon, IconText};
use astra::layout::{Extent, SizeHint};
use astra::reactive::{Signal, effect, untrack};
use astra::render::{Border, DisplayList};
use astra::ui::{Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget};
use astra::widgets::Tooltip;
use astra::{Color, NamedKey, Point, PointerButton, Rect};

/// Calls `change` when a signal gets another value than it had at first.
pub fn on_change<T: Clone + PartialEq + 'static>(value: Signal<T>, change: impl Fn(T) + 'static) {
    let mut last = value.get_untracked();
    effect(move || {
        let now = value.get();
        if now != last {
            last = now.clone();
            untrack(|| change(now));
        }
    });
}

/// What a button shows, in its rectangle and with an ink that fits its state.
type Draw = Box<dyn FnMut(&mut PaintCx<'_>, Rect, Color)>;
/// A small button that draws itself.
struct Press<F> {
    name: &'static str,
    size: f32,
    draw: Draw,
    act: F,
}
impl<F: FnMut(&mut EventCx<'_>) + 'static> Widget for Press<F> {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::fixed(self.size), Extent::fixed(self.size))
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        let ink = if cx.is_hovered() {
            look::TITLE
        } else {
            look::LABEL
        };
        if cx.is_pressed() {
            cx.list().fill_rounded_rect(r, 5., look::CANVAS);
        }
        (self.draw)(cx, r, ink);
        if cx.shows_focus() {
            let ring = Border::new(1.5, look::SELECTED);
            cx.list().stroke_rounded_rect(r, 5., ring);
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        match event {
            Event::PointerDown {
                button: PointerButton::Primary,
                ..
            } => {}
            Event::PointerUp {
                button: PointerButton::Primary,
                position,
            } => {
                if cx.is_pressed() && cx.rect().contains(*position) {
                    (self.act)(cx);
                }
            }
            // Not Space, which plays and pauses everywhere.
            Event::Key(k) if k.pressed && !k.repeat && k.key.is(NamedKey::Enter) => {
                (self.act)(cx);
            }
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
    fn accepts_focus(&self) -> bool {
        true
    }
    fn role(&self) -> Role {
        Role::Button
    }
    fn label(&self) -> Option<String> {
        Some(self.name.into())
    }
}

/// A button with an icon of the library.
pub fn button(
    icon: Icon,
    name: &'static str,
    act: impl FnMut(&mut EventCx<'_>) + 'static,
) -> Element {
    changing(move || (icon, false), name, act)
}
/// A button with an icon that can change, and that shines while something is on.
pub fn changing(
    icon: impl Fn() -> (Icon, bool) + 'static,
    name: &'static str,
    act: impl FnMut(&mut EventCx<'_>) + 'static,
) -> Element {
    let mut text = IconText::default();
    drawn(name, 26., act, move |cx, r, ink| {
        let (icon, on) = icon();
        let ink = if on { look::SELECTED } else { ink };
        text.paint(cx, icon, r.center(), 18., ink);
    })
}
/// A button that draws itself.
pub fn drawn(
    name: &'static str,
    size: f32,
    act: impl FnMut(&mut EventCx<'_>) + 'static,
    draw: impl FnMut(&mut PaintCx<'_>, Rect, Color) + 'static,
) -> Element {
    Tooltip::new(name).with(Press {
        name,
        size,
        draw: Box::new(draw),
        act,
    })
}

/// A line through many points. Those on a straight way are left out, as the ends of short
/// pieces would show as dots.
pub fn trace(list: &mut DisplayList, points: &[Point], width: f32, color: Color) {
    let mut kept: Vec<Point> = Vec::with_capacity(points.len());
    for &p in points {
        if let [.., a, b] = kept[..] {
            let (v, w) = (b - a, p - a);
            let off = (v.x * w.y - v.y * w.x).abs() / w.x.hypot(w.y).max(f32::EPSILON);
            if off < 0.05 {
                kept.pop();
            }
        }
        kept.push(p);
    }
    list.polyline(&kept, width, color);
}

/// A line of dots or dashes, level or upright.
pub fn dashes(list: &mut DisplayList, from: Point, to: Point, [on, off]: [f32; 2], color: Color) {
    let level = (to.x - from.x).abs() > (to.y - from.y).abs();
    let long = if level { to.x - from.x } else { to.y - from.y };
    for i in 0..(long / (on + off)).max(0.) as u16 {
        let at = f32::from(i) * (on + off);
        let dash = if level {
            Rect::from_xywh((from.x + at).round(), from.y.round(), on, 1.)
        } else {
            Rect::from_xywh(from.x.round(), (from.y + at).round(), 1., on)
        };
        list.fill_rect(dash, color);
    }
}
