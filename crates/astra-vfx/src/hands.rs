//! What lies over the 3D view: turning and moving the eye, selecting shapes, handles for what
//! is selected, and the axes in the corner.

use crate::document::{Document, key};
use crate::look;
use crate::parts::changing;
use crate::view::Side;
use crate::window::Tool;
use astra::canvas::Selection;
use astra::layout::{Extent, SizeHint};
use astra::reactive::untrack;
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::TextCache;
use astra::{Color, CursorIcon, Key, NamedKey, Point, PointerButton, Rect, Vec2};
use vfx_draw::{Eye, Vec3, outline};
use vfx_model::{Holds, NodeId, Numbers};
use vfx_plan::{Quat, STEP, standing};

/// The colours of the three axes.
const AXES: [Color; 3] = [
    Color::from_hex(0xE8486A),
    Color::from_hex(0x6FCB4B),
    Color::from_hex(0x3F8CF0),
];
const ALONG: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const NAMES: [&str; 3] = ["X", "Y", "Z"];
/// Length of a handle, and how near the pointer has to be to it, in pixels.
const LONG: f32 = 90.;
const NEAR: f32 = 8.;
/// Pieces of a ring.
const ROUND: u8 = 48;

pub fn hands(document: Document) -> Element {
    let tool = document.layout.tool;
    let tools = [
        (Tool::Move, look::MOVE, "Move what is selected  ·  W"),
        (Tool::Turn, look::TURN, "Turn what is selected  ·  E"),
        (Tool::Size, look::SIZE, "Size what is selected  ·  R"),
    ];
    let buttons = tools.map(|(t, icon, name)| {
        changing(move || (icon, tool.get() == t), name, move |_| tool.set(t))
    });
    let hands = Hands {
        document,
        drag: None,
        over: None,
        texts: Default::default(),
    };
    Element::new(hands).children(buttons)
}

/// From places in the effect to places in the window.
#[derive(Clone, Copy)]
struct Lens {
    eye: Eye,
    area: Rect,
}
impl Lens {
    fn at(self, p: Vec3) -> Option<Point> {
        let shape = self.area.width() / self.area.height().max(1.);
        let [x, y] = self.eye.project(p, shape)?;
        let (half, c) = (
            Vec2::new(self.area.width() / 2., self.area.height() / 2.),
            self.area.center(),
        );
        Some(Point::new(c.x + x * half.x, c.y - y * half.y))
    }
    /// How long something at a place has to be to look as long as a handle.
    fn reach(self, p: Vec3) -> f32 {
        let far = (p - self.eye.position()).dot(self.eye.axes()[2]);
        far.max(0.) * Eye::SPREAD * 2. * LONG / self.area.height().max(1.)
    }
}

/// What is selected, as far as it can be taken hold of.
struct Thing {
    id: NodeId,
    place: Vec3,
    turn: Quat,
    /// Its size, for shapes.
    size: Option<Vec3>,
    turns: bool,
}
const PLACE: [&str; 3] = ["x", "y", "z"];
const TURN: [&str; 3] = ["turn_x", "turn_y", "turn_z"];
const SIZE: [&str; 3] = ["width", "height", "depth"];
impl Thing {
    fn selected(document: Document) -> Option<Self> {
        let node = document.node(document.selected()?)?;
        // The x of a push is a strength and not a place.
        let place = node.kind().property("x")?.holds;
        if !matches!(place, Holds::Number { unit: "m", .. }) {
            return None;
        }
        let step = document.player.moment.get().step;
        let numbers = Numbers::at(&document.effect(), step as f32 * STEP);
        let (place, turn) = standing(&node, &numbers);
        let size = SIZE.map(|key| numbers.get(node.id(), key));
        let size = match size {
            [Some(x), Some(y), Some(z)] => Some(Vec3::new(x, y, z)),
            _ => None,
        };
        Some(Self {
            id: node.id(),
            place,
            turn,
            size,
            turns: node.kind().property(TURN[0]).is_some(),
        })
    }
    /// The axis that a setting turns it around, as X comes first and Z last.
    fn axis(&self, i: usize) -> Vec3 {
        let (_, y, z) = angles(self.turn);
        match i {
            0 => Quat::from_rotation_z(z) * Quat::from_rotation_y(y) * Vec3::X,
            1 => Quat::from_rotation_z(z) * Vec3::Y,
            _ => Vec3::Z,
        }
    }
    /// The lines of a handle.
    fn handle(&self, tool: Tool, i: usize, lens: Lens) -> Option<Vec<Point>> {
        let reach = lens.reach(self.place);
        let points: Vec<_> = match tool {
            Tool::Move => vec![self.place, self.place + ALONG[i] * reach],
            Tool::Size => {
                let along = self.turn * ALONG[i];
                let half = self.size?.to_array()[i] / 2.;
                vec![self.place, self.place + along * (half + reach * 0.3)]
            }
            Tool::Turn if self.turns => {
                let axis = self.axis(i);
                let side = axis.any_orthonormal_vector();
                let other = axis.cross(side);
                (0..=ROUND)
                    .map(|j| {
                        let (s, c) =
                            (f32::from(j) / f32::from(ROUND) * std::f32::consts::TAU).sin_cos();
                        self.place + (side * c + other * s) * reach * 0.8
                    })
                    .collect()
            }
            Tool::Turn => return None,
        };
        points.into_iter().map(|p| lens.at(p)).collect()
    }
}
/// Around X, Y and Z, in that order.
fn angles(turn: Quat) -> (f32, f32, f32) {
    let (z, y, x) = turn.to_euler(vfx_plan::EulerRot::ZYX);
    (x, y, z)
}
fn far(line: &[Point], p: Point) -> f32 {
    let pieces = line.windows(2).map(|w| {
        let (v, to) = (w[1] - w[0], p - w[0]);
        let along = (v.x * to.x + v.y * to.y) / (v.x * v.x + v.y * v.y).max(f32::EPSILON);
        let off = p - (w[0] + v * along.clamp(0., 1.));
        off.x.hypot(off.y)
    });
    pieces.fold(f32::INFINITY, f32::min)
}

/// What the pointer does.
#[derive(Clone, Copy)]
enum Drag {
    /// Turns or moves the eye. It is a click until the pointer has gone a little.
    Eye(PointerButton, Point, f32),
    /// Pulls one of the three handles of a node.
    Handle {
        id: NodeId,
        axis: usize,
        from: Point,
        /// The setting at the beginning.
        start: f32,
        /// What the pointer changes by going one pixel to the right and one down.
        by: Vec2,
        /// For rings: their middle, and 1 or -1 for the way round.
        ring: Option<(Point, f32)>,
    },
}
struct Hands {
    document: Document,
    drag: Option<Drag>,
    /// The handle under the pointer.
    over: Option<usize>,
    texts: [TextCache; 3],
}
/// The middle of the axes in the corner.
fn corner(r: Rect) -> Point {
    Point::new(r.x() + 46., r.max.y - 46.)
}
/// The balls at the ends of the axes, the farthest first: where, which axis, and if it is
/// the positive end.
fn balls(eye: Eye, r: Rect) -> [(Point, usize, bool); 6] {
    let [right, up, forward] = eye.axes();
    let mut all = [0, 1, 2, 3, 4, 5].map(|i| {
        let along = if i < 3 { ALONG[i] } else { -ALONG[i - 3] };
        let by = Vec2::new(along.dot(right), -along.dot(up)) * 28.;
        (along.dot(forward), (corner(r) + by, i % 3, i < 3))
    });
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.map(|(_, ball)| ball)
}
impl Hands {
    fn lens(&self, area: Rect) -> Lens {
        Lens {
            eye: self.document.eye.get(),
            area,
        }
    }
    fn tool(&self) -> Tool {
        self.document.layout.tool.get()
    }
    fn is_driven(&self, id: NodeId, axis: usize) -> bool {
        let keys = keys(self.tool());
        self.document.driver(id, keys[axis]).is_some()
    }
    fn handle_at(&self, r: Rect, p: Point) -> Option<(Thing, usize)> {
        let thing = Thing::selected(self.document)?;
        let (lens, tool) = (self.lens(r), self.tool());
        let all = (0..3).filter(|i| !self.is_driven(thing.id, *i));
        let far = all.filter_map(|i| Some((far(&thing.handle(tool, i, lens)?, p), i)));
        let (near, i) = far.min_by(|a, b| a.0.total_cmp(&b.0))?;
        // The middle belongs to all handles, so it takes none of them.
        let middle = lens.at(thing.place).map(|m| m - p);
        let middle = middle.is_some_and(|v| v.x.hypot(v.y) < 6.);
        (near <= NEAR && (tool == Tool::Turn || !middle)).then_some((thing, i))
    }
    fn take(&self, thing: &Thing, axis: usize, r: Rect, from: Point) -> Option<Drag> {
        let (lens, tool) = (self.lens(r), self.tool());
        let middle = lens.at(thing.place)?;
        let reach = lens.reach(thing.place);
        let (start, along) = match tool {
            Tool::Move => (thing.place.to_array()[axis], ALONG[axis]),
            Tool::Size => (thing.size?.to_array()[axis], thing.turn * ALONG[axis]),
            Tool::Turn => {
                let start = self.document.node(thing.id)?.number(TURN[axis])?;
                let to = thing.axis(axis).dot(lens.eye.axes()[2]);
                let ring = Some((middle, if to < 0. { 1. } else { -1. }));
                return Some(Drag::Handle {
                    id: thing.id,
                    axis,
                    from,
                    start,
                    by: Vec2::ZERO,
                    ring,
                });
            }
        };
        let way = lens.at(thing.place + along * reach)? - middle;
        let long = way.x * way.x + way.y * way.y;
        // It points at the eye, so no movement would be along it.
        if long < 25. {
            return None;
        }
        // Both ends move, so the size changes by twice as much.
        let scale = if tool == Tool::Size { 2. } else { 1. };
        Some(Drag::Handle {
            id: thing.id,
            axis,
            from,
            start,
            by: way * (reach * scale / long),
            ring: None,
        })
    }
    fn pull(&mut self, p: Point) {
        let Some(Drag::Handle {
            id,
            axis,
            from,
            start,
            by,
            ring,
        }) = &mut self.drag
        else {
            return;
        };
        let value = if let Some((middle, way)) = *ring {
            let angle = |p: Point| (middle.y - p.y).atan2(p.x - middle.x).to_degrees();
            let mut turned = angle(p) - angle(*from);
            // The short way round, bit by bit, so that it can go round more than once.
            turned -= (turned / 360.).round() * 360.;
            *start += turned * way;
            *from = p;
            let round = *start - (*start / 360.).round() * 360.;
            (round * 10.).round() / 10.
        } else {
            let way = p - *from;
            // As fine as a pixel, and not finer.
            let fine = by.x.hypot(by.y).max(1e-6);
            let digit = 10_f32.powf(fine.log10().floor());
            let value = *start + way.x * by.x + way.y * by.y;
            (value / digit).round() * digit
        };
        let (id, axis) = (*id, *axis);
        let key = keys(untrack(|| self.tool()))[axis];
        self.document.put(id, &[(key, value)]);
    }
    /// The shape whose outline is nearest, or else the smallest one around the pointer.
    fn shape_at(&self, r: Rect, p: Point) -> Option<NodeId> {
        let lens = self.lens(r);
        let step = self.document.player.moment.get().step;
        let bodies = self.document.player.plan.with(|plan| plan.bodies(step));
        let mut near: Option<(f32, NodeId)> = None;
        let mut around: Option<(f32, NodeId)> = None;
        for (id, body) in bodies {
            let mut all: Option<Rect> = None;
            for [a, b] in outline(&body) {
                let (Some(a), Some(b)) = (lens.at(a), lens.at(b)) else {
                    continue;
                };
                let piece = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
                all = Some(all.map_or(piece, |all| all.union(piece)));
                let far = far(&[a, b], p);
                if far < NEAR && near.is_none_or(|(least, _)| far < least) {
                    near = Some((far, id));
                }
            }
            if let Some(all) = all.filter(|all| all.contains(p)) {
                let size = all.width() * all.height();
                if around.is_none_or(|(least, _)| size < least) {
                    around = Some((size, id));
                }
            }
        }
        near.or(around).map(|(_, id)| id)
    }
    fn click(&self, r: Rect, p: Point, add: bool) {
        let document = self.document;
        let mut selection = if add {
            document.selection.get_untracked()
        } else {
            Selection::new()
        };
        if let Some(id) = self.shape_at(r, p)
            && !selection.remove(&key(id))
        {
            selection.insert(key(id));
        }
        document.selection.set_if_changed(selection);
    }
}
fn keys(tool: Tool) -> [&'static str; 3] {
    match tool {
        Tool::Move => PLACE,
        Tool::Turn => TURN,
        Tool::Size => SIZE,
    }
}
fn dot(cx: &mut PaintCx<'_>, p: Point, radius: f32, color: Color) {
    let dot = Rect::from_xywh(p.x - radius, p.y - radius, 2. * radius, 2. * radius);
    cx.list().fill_rounded_rect(dot, radius, color);
}
impl Widget for Hands {
    fn mounted(&mut self, cx: &mut EventCx<'_>) {
        // Without this, keys reach nothing until somebody clicks.
        cx.request_focus();
    }
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        for i in 0..cx.child_count() {
            let y = r.y() + 14. + i as f32 * 28.;
            let place = Rect::from_xywh(r.x() + 14., y, 26., 26.);
            cx.place_child(i, if r.is_empty() { Rect::ZERO } else { place });
        }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        if r.is_empty() {
            return;
        }
        let back = Rect::from_xywh(r.x() + 11., r.y() + 11., 32., 88.);
        cx.list().fill_rounded_rect(back, 5., look::CARD);
        let lens = self.lens(r);
        if let Some(thing) = Thing::selected(self.document) {
            let tool = self.tool();
            let held = match self.drag {
                Some(Drag::Handle { axis, .. }) => Some(axis),
                _ => self.over,
            };
            for (i, color) in AXES.into_iter().enumerate() {
                let line = thing.handle(tool, i, lens);
                let Some(line) = line.filter(|_| !self.is_driven(thing.id, i)) else {
                    continue;
                };
                let color = if held == Some(i) { Color::WHITE } else { color };
                cx.list().polyline(&line, 2.5, color);
                let end = line[line.len() - 1];
                match tool {
                    Tool::Move => dot(cx, end, 5.5, color),
                    Tool::Size => {
                        let square = Rect::from_xywh(end.x - 5., end.y - 5., 10., 10.);
                        cx.list().fill_rect(square, color);
                    }
                    Tool::Turn => {}
                }
            }
        }
        let middle = corner(r);
        for (p, axis, positive) in balls(lens.eye, r) {
            let color = AXES[axis];
            if positive {
                cx.list().line(middle, p, 2., color);
                dot(cx, p, 8., color);
                let style = look::text(0.8);
                let text = self.texts[axis].get(cx.fonts(), NAMES[axis], &style);
                let size = text.size();
                let at = Point::new(p.x - size.width / 2., p.y - size.height / 2.);
                cx.list().text(at, &text, look::CARD);
            } else {
                dot(cx, p, 5., color.mix(look::CANVAS, 0.6));
            }
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let (r, document) = (cx.rect(), self.document);
        let change = |by: &dyn Fn(&mut Eye)| document.eye.update(|eye| by(eye));
        match event {
            Event::PointerDown {
                position,
                button,
                clicks,
            } => {
                let primary = *button == PointerButton::Primary;
                let near = |(p, ..): &(Point, usize, bool)| {
                    let v = *p - *position;
                    v.x.hypot(v.y) < 10.
                };
                let balls = untrack(|| balls(self.lens(r).eye, r));
                // The nearest ones are drawn last.
                if let Some((_, axis, positive)) = balls.iter().rev().find(|b| near(b))
                    && primary
                {
                    document.look_from(Side::along(*axis, *positive));
                    return Propagation::Stop;
                }
                let handle = untrack(|| {
                    let (thing, axis) = self.handle_at(r, *position)?;
                    self.take(&thing, axis, r, *position)
                });
                if let Some(handle) = handle.filter(|_| primary) {
                    self.drag = Some(handle);
                    document.settle();
                } else if primary && *clicks == 2 {
                    document.see_all();
                } else {
                    self.drag = Some(Drag::Eye(*button, *position, 0.));
                }
            }
            Event::PointerMove { position } => match self.drag {
                Some(Drag::Handle { .. }) => {
                    self.pull(*position);
                    cx.set_cursor(CursorIcon::Grabbing);
                }
                Some(Drag::Eye(button, from, way)) => {
                    let by = *position - from;
                    let way = way + by.x.hypot(by.y);
                    // Hands shake a little when they click.
                    if way < 3. {
                        self.drag = Some(Drag::Eye(button, from, 0.));
                        return Propagation::Stop;
                    }
                    self.drag = Some(Drag::Eye(button, *position, way));
                    let height = r.height().max(1.);
                    let pan = button != PointerButton::Primary || cx.modifiers().shift;
                    change(&|eye| {
                        if pan {
                            eye.pan(by.x / height, by.y / height);
                        } else {
                            eye.orbit(-by.x * 0.008, by.y * 0.008);
                        }
                    });
                    cx.set_cursor(CursorIcon::Grabbing);
                }
                None => {
                    let over = untrack(|| self.handle_at(r, *position)).map(|(_, i)| i);
                    if over != self.over {
                        self.over = over;
                        cx.request_paint();
                    }
                    if over.is_some() {
                        cx.set_cursor(CursorIcon::Grab);
                    }
                }
            },
            Event::PointerUp { position, .. } => match self.drag.take() {
                Some(Drag::Eye(PointerButton::Primary, _, 0.)) => {
                    let held = cx.modifiers();
                    let add = held.shift || held.command();
                    untrack(|| self.click(r, *position, add));
                }
                Some(Drag::Handle { .. }) => {
                    document.settle();
                    cx.request_paint();
                }
                _ => {}
            },
            Event::PointerLeave => {
                self.over = None;
                cx.request_paint();
            }
            Event::WindowFocusLost | Event::FocusOut => self.drag = None,
            Event::Scroll { delta, .. } => {
                let steps = delta.zoom_steps();
                change(&|eye| eye.zoom(steps));
            }
            Event::Key(k) if k.pressed && !cx.modifiers().command() => {
                let (yaw, pitch) = match &k.key {
                    Key::Named(NamedKey::ArrowLeft) => (0.1, 0.),
                    Key::Named(NamedKey::ArrowRight) => (-0.1, 0.),
                    Key::Named(NamedKey::ArrowUp) => (0., 0.08),
                    Key::Named(NamedKey::ArrowDown) => (0., -0.08),
                    Key::Named(NamedKey::Delete | NamedKey::Backspace) => {
                        let ids = document.selection.get_untracked();
                        document.apply(crate::document::Edit::Delete(ids));
                        return Propagation::Stop;
                    }
                    Key::Character(c) => {
                        let tool = document.layout.tool;
                        match c.to_lowercase().as_str() {
                            "f" => document.see_all(),
                            "w" => tool.set(Tool::Move),
                            "e" => tool.set(Tool::Turn),
                            "r" => tool.set(Tool::Size),
                            _ => return Propagation::Continue,
                        }
                        return Propagation::Stop;
                    }
                    _ => return Propagation::Continue,
                };
                change(&|eye| eye.orbit(yaw, pitch));
            }
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
    fn accepts_focus(&self) -> bool {
        true
    }
    fn role(&self) -> Role {
        Role::Group
    }
    fn label(&self) -> Option<String> {
        Some("3D view".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;
    use vfx_model::{Effect, Kind, Value};

    #[test]
    fn a_shape_is_clicked_moved_turned_and_sized() {
        let mut e = Effect::new("Test");
        let id = e.add(Kind::Shape, "Ball").unwrap();
        e.set(id, "turn_y", Value::Number(20.)).unwrap();
        let document = Document::new(e, None);
        let mut ui = Ui::with_theme(fonts(), theme(), hands(document));
        let area = Rect::from_xywh(0., 0., 900., 700.);
        ui.set_size(Size::new(900., 700.));
        ui.frame(Duration::ZERO);
        let number = |key: &str| document.node(id).unwrap().number(key).unwrap();
        let button = PointerButton::Primary;
        let mut time = 0;
        let mut drag = |ui: &mut Ui, from: Point, to: Point| {
            time += 1000;
            ui.frame(Duration::from_millis(time));
            for (at, pressed) in [(from, true), (to, false)] {
                ui.handle_input(InputEvent::PointerMove(at));
                ui.handle_input(InputEvent::PointerButton { button, pressed });
            }
        };
        let lens = || Lens {
            eye: document.eye.get(),
            area,
        };
        let middle = lens().at(Vec3::ZERO).unwrap();
        drag(&mut ui, middle, middle);
        assert_eq!(document.selected(), Some(id));
        let end = |tool, i| {
            let thing = Thing::selected(document).unwrap();
            *thing.handle(tool, i, lens()).unwrap().last().unwrap()
        };
        // Pulled to where one metre to the right is, it is there.
        let from = end(Tool::Move, 0);
        let to = from + (lens().at(Vec3::X * 0.5).unwrap() - middle);
        drag(&mut ui, from, to);
        assert!((number("x") - 0.5).abs() < 0.06, "{}", number("x"));
        assert_eq!((number("y"), number("z")), (0., 0.));
        document.apply(crate::document::Edit::Undo);
        assert_eq!(number("x"), 0.);

        document.layout.tool.set(Tool::Size);
        let from = end(Tool::Size, 1);
        drag(&mut ui, from, from - Vec2::new(0., 40.));
        assert!(number("height") > 1.05, "{}", number("height"));
        assert_eq!(number("width"), 1.);

        document.layout.tool.set(Tool::Turn);
        let thing = Thing::selected(document).unwrap();
        let ring = thing.handle(Tool::Turn, 1, lens()).unwrap();
        let before = number("turn_y");
        drag(&mut ui, ring[0], ring[4]);
        let after = number("turn_y");
        assert!((after - before).abs() > 5., "{before} {after}");
        // The way round is the way that the ring runs.
        let up = thing.axis(1);
        let side = up.any_orthonormal_vector();
        let turned = Quat::from_axis_angle(up, (after - before).to_radians()) * side;
        let wanted = Quat::from_axis_angle(up, 30_f32.to_radians()) * side;
        assert!(turned.dot(wanted) > side.dot(wanted), "{before} {after}");

        // Free space selects nothing, and dragging it turns the eye.
        let free = Point::new(880., 20.);
        drag(&mut ui, free, free);
        assert_eq!(document.selected(), None);
        let eye = document.eye.get();
        drag(&mut ui, free, free - Vec2::new(50., 0.));
        assert_ne!(document.eye.get(), eye);
        // A ball of the axes in the corner looks from there.
        let balls = balls(document.eye.get(), area);
        let (x, ..) = balls.iter().find(|b| b.1 == 0 && b.2).unwrap();
        drag(&mut ui, *x, *x);
        let forward = document.eye.get().axes()[2];
        assert!(forward.dot(-Vec3::X) > 0.999, "{forward:?}");
    }
    #[test]
    fn only_places_have_handles() {
        for &kind in Kind::ALL {
            let mut e = Effect::new("Test");
            e.add(kind, "One").unwrap();
            let document = Document::new(e, None);
            document.select_named("One");
            let has = Thing::selected(document).is_some();
            let expected = [Kind::Shape, Kind::Pull, Kind::Vortex, Kind::Light];
            if has {
                assert!(expected.contains(&kind), "{kind:?}");
            }
        }
    }
}
