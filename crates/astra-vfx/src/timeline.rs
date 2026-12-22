//! The timeline: buttons to play, a ruler to jump on, and a row for every number that
//! changes over time.

use crate::bars::SPEEDS;
use crate::document::{Document, key};
use crate::look::{self, IconText};
use crate::parts::{button, changing, on_change, trace};
use astra::layout::{Extent, SizeHint};
use astra::reactive::{signal, untrack};
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::{ComboBox, TextCache};
use astra::{CursorIcon, Key, NamedKey, Point, PointerButton, Rect};
use std::rc::Rc;
use vfx_model::{Carries, Effect, Kind, NodeId, Numbers};
use vfx_plan::STEP;

const TOP: f32 = 34.;
const RULER: f32 = 26.;
const ROW: f32 = 30.;
/// Width of the names.
const NAMES: f32 = 170.;
/// How many values are drawn of a number.
const SAMPLES: u16 = 160;

pub fn timeline(document: Document) -> Element {
    let player = document.player;
    let play = move || {
        let on = player.playing.get();
        (if on { look::PAUSE } else { look::PLAY }, on)
    };
    let speed = player.speed.get_untracked();
    let speed = SPEEDS.iter().position(|(_, s)| *s == speed);
    let index = signal(speed.unwrap_or(3));
    on_change(index, move |i| {
        if let Some((_, speed)) = SPEEDS.get(i) {
            player.speed.set_if_changed(*speed);
        }
    });
    // The menu can change it too.
    on_change(player.speed, move |speed| {
        if let Some(i) = SPEEDS.iter().position(|(_, s)| *s == speed) {
            index.set_if_changed(i);
        }
    });
    let names = SPEEDS.map(|(name, _)| name.to_owned()).to_vec();
    let children = [
        button(look::START, "From the beginning", move |_| player.restart()),
        button(look::BACK, "One step back  ·  ,", move |_| {
            player.nudge(-1)
        }),
        changing(play, "Play or pause  ·  Space", move |_| player.toggle()),
        button(look::NEXT, "One step on  ·  .", move |_| player.nudge(1)),
        button(look::END, "To the end", move |_| {
            player.playing.set(false);
            player.jump(untrack(|| player.range()));
        }),
        changing(
            move || (look::LOOP, player.looping.get()),
            "Start over at the end  ·  L",
            move |_| player.looping.update(|l| *l = !*l),
        ),
        ComboBox::new(names, index).named("Speed").into(),
    ];
    let line = Timeline {
        document,
        rows: Rows::default(),
        scroll: 0.,
        held: None,
        texts: vec![],
        names: vec![],
    };
    Element::new(line).children(children)
}

/// A number that changes, over the whole range.
struct Track {
    id: NodeId,
    kind: Kind,
    name: String,
    off: bool,
    /// When it begins and how long it takes, for those that say so.
    span: Option<(f32, f32)>,
    /// Its values from its lowest at 0 to its highest at 1.
    values: Vec<f32>,
}
/// All tracks, kept until the effect or the range changes.
#[derive(Default)]
struct Rows {
    made: Option<(Rc<Effect>, u32)>,
    tracks: Vec<Track>,
}
impl Rows {
    fn update(&mut self, effect: &Rc<Effect>, range: u32) {
        let same = |(e, r): &(Rc<Effect>, u32)| Rc::ptr_eq(e, effect) && *r == range;
        if self.made.as_ref().is_some_and(same) {
            return;
        }
        self.made = Some((Rc::clone(effect), range));
        let gives = |kind: Kind| kind.outputs().iter().any(|o| o.carries == Carries::Number);
        let nodes = effect.nodes().iter().filter(|n| gives(n.kind()));
        self.tracks = nodes
            .map(|n| {
                let of = |key| n.number(key).unwrap_or_default();
                let span = match n.kind() {
                    Kind::Envelope => Some((of("start"), of("rise") + of("hold") + of("fall"))),
                    Kind::Curve => Some((of("start"), of("duration"))),
                    _ => None,
                };
                Track {
                    id: n.id(),
                    kind: n.kind(),
                    name: n.name.clone(),
                    off: n.off,
                    span,
                    values: vec![],
                }
            })
            .collect();
        if self.tracks.is_empty() {
            return;
        }
        for i in 0..=SAMPLES {
            let time = f32::from(i) / f32::from(SAMPLES) * range as f32 * STEP;
            let numbers = Numbers::at(effect, time);
            for t in &mut self.tracks {
                t.values.push(numbers.given(t.id).unwrap_or_default());
            }
        }
        for t in &mut self.tracks {
            let low = t.values.iter().copied().fold(f32::INFINITY, f32::min);
            let high = t.values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let wide = high - low;
            for v in &mut t.values {
                *v = if wide > 0. { (*v - low) / wide } else { 0. };
            }
        }
    }
}

/// What the pointer moves.
#[derive(Clone, Copy)]
enum Held {
    /// The moment that is shown, and whether it was playing before.
    Head(bool),
    /// A bar, by this much beside the pointer.
    Start(NodeId, f32),
    /// The end of a bar: the setting for its length, and when that begins.
    End(NodeId, &'static str, f32),
}
struct Timeline {
    document: Document,
    rows: Rows,
    scroll: f32,
    held: Option<Held>,
    texts: Vec<TextCache>,
    names: Vec<(IconText, TextCache)>,
}
/// Where the ruler and the tracks are, without the names.
fn line(r: Rect) -> Rect {
    let left = r.x() + NAMES.min(r.width() * 0.4);
    Rect::new(left, r.y() + TOP, (r.max.x - 14.).max(left + 1.), r.max.y)
}
/// Seconds between two numbers on the ruler.
fn every(seconds: f32, width: f32) -> f32 {
    let least = seconds / (width / 64.).max(1.);
    let digit = 10_f32.powf(least.max(1e-3).log10().floor());
    let all = [1., 2., 5., 10.].map(|m| m * digit);
    all.into_iter()
        .find(|s| *s >= least * 0.999)
        .unwrap_or(all[3])
}
impl Timeline {
    fn seconds(&self) -> f32 {
        self.document.player.range() as f32 * STEP
    }
    fn time_at(&self, line: Rect, x: f32) -> f32 {
        (x - line.x()) / line.width() * untrack(|| self.seconds())
    }
    fn go(&self, line: Rect, x: f32) {
        let step = (self.time_at(line, x).max(0.) / STEP).round() as u32;
        let last = untrack(|| self.document.player.range());
        self.document.player.jump(step.min(last));
    }
    /// The row at a height, and its rectangle.
    fn row(&self, r: Rect, i: usize) -> Rect {
        let top = r.y() + TOP + RULER + i as f32 * ROW - self.scroll;
        Rect::new(r.x(), top, r.max.x, top + ROW)
    }
    fn bar(&self, r: Rect, i: usize) -> Option<Rect> {
        let (start, long) = self.rows.tracks.get(i)?.span?;
        let (line, row) = (line(r), self.row(r, i));
        let x = |t: f32| line.x() + t / untrack(|| self.seconds()) * line.width();
        let (left, right) = (x(start), x(start + long).min(line.max.x));
        Some(Rect::new(
            left,
            row.y() + 4.,
            right.max(left + 4.),
            row.max.y - 4.,
        ))
    }
    fn hit(&self, r: Rect, p: Point) -> Option<Held> {
        if p.y < r.y() + TOP + RULER || p.x < line(r).x() - 4. {
            return None;
        }
        let bars = (0..self.rows.tracks.len()).filter_map(|i| Some((i, self.bar(r, i)?)));
        let mut bars = bars.filter(|(_, b)| b.inflate(4., 2.).contains(p));
        let (i, bar) = bars.next()?;
        let track = &self.rows.tracks[i];
        let node = untrack(|| self.document.node(track.id))?;
        let of = |key| node.number(key).unwrap_or_default();
        let start = of("start");
        if p.x > bar.max.x - 5. {
            Some(match track.kind {
                Kind::Curve => Held::End(track.id, "duration", start),
                _ => Held::End(track.id, "hold", start + of("rise") + of("fall")),
            })
        } else {
            Some(Held::Start(track.id, start - self.time_at(line(r), p.x)))
        }
    }
}
impl Widget for Timeline {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let last = cx.child_count() - 1;
        for i in 0..last {
            let x = r.x() + 8. + i as f32 * 28.;
            cx.place_child(i, Rect::from_xywh(x, r.y() + 4., 26., 26.));
        }
        // Only where it leaves the time in sight.
        let x = r.x() + 8. + last as f32 * 28. + 150.;
        let speed = if x + 84. < r.max.x {
            Rect::from_xywh(x, r.y() + 4., 80., 26.)
        } else {
            Rect::ZERO
        };
        cx.place_child(last, speed);
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        if r.is_empty() {
            return;
        }
        let (document, player) = (self.document, self.document.player);
        let (effect, range) = (document.effect(), player.range());
        self.rows.update(&effect, range);
        let most = self.rows.tracks.len() as f32 * ROW - (r.height() - TOP - RULER);
        self.scroll = self.scroll.clamp(0., most.max(0.));
        let (line, seconds) = (line(r), self.seconds());
        let step = player.moment.get().step;
        let x = |t: f32| line.x() + t / seconds * line.width();
        let style = look::text(0.92);
        let gap = every(seconds, line.width());
        let count = (seconds / gap + 0.001) as u16;
        self.texts
            .resize_with(usize::from(count) + 4, TextCache::default);

        let [time, frame, hint, ..] = &mut self.texts[..] else {
            return;
        };
        let at = r.x() + 8. + 6. * 28. + 10.;
        let middle = |height: f32| (r.y() + 17. - height / 2.).round();
        let text = format!("{:.3} s", step as f32 * STEP);
        let text = time.get(cx.fonts(), &text, &look::text(1.));
        let y = middle(text.size().height);
        cx.list().text(Point::new(at, y), &text, look::TITLE);
        let text = frame.get(cx.fonts(), &format!("{step} f"), &look::text(1.));
        cx.list().text(Point::new(at + 74., y), &text, look::LABEL);

        // The rows, below the ruler.
        let body = Rect::new(r.x(), r.y() + TOP + RULER, r.max.x, r.max.y);
        cx.list().fill_rect(body, look::CARD);
        if self.rows.tracks.is_empty() {
            let text =
                "Curves, envelopes and waves appear here. The ring beside a number adds one.";
            let text = hint.get_elided(cx.fonts(), text, &style, r.width() - 28.);
            let corner = Point::new(r.x() + 14., body.y() + 10.);
            cx.list().text(corner, &text, look::LABEL);
        }
        cx.list().push_clip(body);
        self.names
            .resize_with(self.rows.tracks.len(), Default::default);
        let selection = document.selection.get();
        for i in 0..self.rows.tracks.len() {
            let row = self.row(r, i);
            if !row.overlaps(body) {
                continue;
            }
            if i % 2 == 0 {
                cx.list().fill_rect(row, look::BAR);
            }
            let bar = self.bar(r, i);
            let track = &self.rows.tracks[i];
            let (icon, color) = look::icon(track.kind);
            let color = if track.off { look::WIRE } else { color };
            let ink = if selection.contains(&key(track.id)) {
                look::TITLE
            } else {
                look::LABEL
            };
            let (picture, name) = &mut self.names[i];
            let left = Point::new(r.x() + 20., row.center().y);
            picture.paint(cx, icon, left, 17., color);
            let room = (line.x() - r.x() - 44.).max(0.);
            let name = name.get_elided(cx.fonts(), &track.name, &look::text(1.), room);
            let y = (row.center().y - name.size().height / 2.).round();
            cx.list().text(Point::new(r.x() + 36., y), &name, ink);
            if let Some(bar) = bar {
                cx.list()
                    .fill_rounded_rect(bar, 3., color.mix(look::CARD, 0.75));
            }
            let points = track.values.iter().enumerate().map(|(i, v)| {
                let x = line.x() + line.width() * i as f32 / f32::from(SAMPLES);
                Point::new(x, row.max.y - 7. - v * (ROW - 14.))
            });
            let points: Vec<_> = points.collect();
            trace(cx.list(), &points, 1.4, color);
        }
        cx.list().pop_clip();

        // The ruler.
        let foot = r.y() + TOP + RULER;
        for i in 0..=count {
            let at = f32::from(i) * gap;
            for part in 0..5_u8 {
                let x = x(at + gap * f32::from(part) / 5.);
                let long = if part == 0 { 8. } else { 4. };
                if x <= line.max.x + 0.5 {
                    let tick = Rect::from_xywh(x.round(), foot - long, 1., long);
                    cx.list().fill_rect(tick, look::WIRE);
                }
            }
            let digits = if gap < 0.099 {
                2
            } else if gap < 0.99 {
                1
            } else {
                0
            };
            let text = format!("{at:.digits$} s");
            let text = self.texts[usize::from(i) + 3].get(cx.fonts(), &text, &style);
            let left = (x(at) - text.size().width / 2.).max(line.x() - 4.);
            if left + text.size().width <= r.max.x {
                cx.list()
                    .text(Point::new(left.round(), foot - 25.), &text, look::LABEL);
            }
        }
        // The moment that is shown.
        let now = x(step as f32 * STEP).min(line.max.x).round();
        let knob = Rect::from_xywh(now - 5., foot - 10., 11., 10.);
        cx.list().fill_rounded_rect(knob, 3., look::SELECTED);
        let down = Rect::from_xywh(now, foot - 1., 1., r.max.y - foot + 1.);
        cx.list().fill_rect(down, look::SELECTED);
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let (r, document) = (cx.rect(), self.document);
        let (line, player) = (line(r), document.player);
        match event {
            Event::PointerDown {
                button: PointerButton::Primary,
                position: p,
                ..
            } if p.y > r.y() + TOP => {
                self.held = self.hit(r, *p);
                if let Some(Held::Start(id, _) | Held::End(id, ..)) = self.held {
                    document.select(Some(id));
                    document.settle();
                } else if p.x < line.x() - 6. {
                    let all = 0..self.rows.tracks.len();
                    let found = all.clone().find(|i| self.row(r, *i).contains(*p));
                    let below = p.y > r.y() + TOP + RULER;
                    if let Some(i) = found.filter(|_| below) {
                        document.select(Some(self.rows.tracks[i].id));
                    }
                } else {
                    self.held = Some(Held::Head(player.playing.get_untracked()));
                    player.playing.set(false);
                    self.go(line, p.x);
                }
            }
            Event::PointerMove { position: p } => match self.held {
                Some(Held::Head(_)) => self.go(line, p.x),
                Some(Held::Start(id, beside)) => {
                    let start = rounded(self.time_at(line, p.x) + beside);
                    document.put(id, &[("start", start)]);
                    cx.set_cursor(CursorIcon::Grabbing);
                }
                Some(Held::End(id, key, from)) => {
                    let long = rounded(self.time_at(line, p.x) - from);
                    document.put(id, &[(key, long)]);
                    cx.set_cursor(CursorIcon::ResizeHorizontal);
                }
                None => match self.hit(r, *p) {
                    Some(Held::End(..)) => cx.set_cursor(CursorIcon::ResizeHorizontal),
                    Some(_) => cx.set_cursor(CursorIcon::Grab),
                    None => return Propagation::Continue,
                },
            },
            Event::PointerUp { .. } | Event::WindowFocusLost => match self.held.take() {
                Some(Held::Head(playing)) => player.playing.set(playing),
                Some(_) => document.settle(),
                None => return Propagation::Continue,
            },
            Event::Scroll { delta, .. } => {
                self.scroll -= delta.zoom_steps() * ROW;
                cx.request_paint();
            }
            Event::Key(k) if k.pressed => match &k.key {
                Key::Named(NamedKey::ArrowLeft) => player.nudge(-1),
                Key::Named(NamedKey::ArrowRight) => player.nudge(1),
                Key::Named(NamedKey::Home) => player.jump(0),
                Key::Named(NamedKey::End) => player.jump(untrack(|| player.range())),
                _ => return Propagation::Continue,
            },
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
    fn accepts_focus(&self) -> bool {
        true
    }
    fn role(&self) -> Role {
        Role::Slider
    }
    fn label(&self) -> Option<String> {
        Some("Time".into())
    }
}
/// To hundredths, which a hand can still aim at.
fn rounded(time: f32) -> f32 {
    (time.max(0.) * 100.).round() / 100.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;
    use vfx_model::examples::EXAMPLES;

    #[test]
    fn numbers_on_the_ruler_are_round_and_have_room() {
        for (seconds, width, gap) in [(2., 640., 0.2), (10., 640., 1.), (100., 640., 10.)] {
            assert!((every(seconds, width) - gap).abs() < 1e-4, "{seconds}");
        }
        for seconds in 1..2000_u16 {
            let count = f32::from(seconds) / every(f32::from(seconds), 500.);
            assert!((1. ..=8.).contains(&count), "{seconds} {count}");
        }
    }

    #[test]
    fn one_drags_time_and_bursts() {
        let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let document = Document::new((fireball.effect)(), None);
        let mut ui = Ui::with_theme(fonts(), theme(), timeline(document));
        ui.set_size(Size::new(700., 300.));
        ui.frame(Duration::ZERO);
        let button = PointerButton::Primary;
        let line = line(Rect::from_xywh(0., 0., 700., 300.));
        let mut drag = |from: Point, to: Point| {
            ui.handle_input(InputEvent::PointerMove(from));
            for (at, pressed) in [(from, true), (to, false)] {
                ui.handle_input(InputEvent::PointerMove(at));
                ui.handle_input(InputEvent::PointerButton { button, pressed });
            }
            ui.frame(Duration::ZERO);
        };
        let range = document.player.range();
        let middle = Point::new(line.center().x, TOP + 10.);
        drag(Point::new(line.x() + 5., TOP + 10.), middle);
        let step = document.player.moment.get().step;
        assert!(step.abs_diff(range / 2) <= 1, "{step} of {range}");
        assert!(document.player.playing.get(), "it plays on");
        // The bar of the burst.
        let effect = document.effect();
        let burst = effect.nodes().iter().find(|n| n.kind() == Kind::Envelope);
        let burst = burst.unwrap().id();
        let start = || document.node(burst).unwrap().number("start").unwrap();
        let before = start();
        let x = line.x() + before / (range as f32 * STEP) * line.width() + 6.;
        let y = TOP + RULER + ROW / 2.;
        drag(Point::new(x, y), Point::new(x + 60., y));
        assert!(start() > before, "{before} {}", start());
        assert_eq!(document.selected(), Some(burst));
        document.apply(crate::document::Edit::Undo);
        assert_eq!(start(), before);
    }
}
