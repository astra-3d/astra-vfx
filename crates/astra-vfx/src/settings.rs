//! The settings: of what is selected, of the whole effect, and those that are kept at hand.

use crate::curves;
use crate::document::Document;
use crate::export;
use crate::look::{self, IconText};
use crate::parts::{button, changing, choice, dashes, on_change};
use astra::layout::{Align, Extent, SizeHint};
use astra::reactive::{Signal, signal, untrack};
use astra::render::Border;
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::{
    Button, Dialog, Dropdown, Dynamic, Flex, Label, MenuEntry, NumberField, ScrollArea, TextCache,
    TextField, Tooltip,
};
use astra::{Color, CursorIcon, Insets, Key, NamedKey, Point, PointerButton, Rect};
use vfx_model::{Blend, Gradient, Holds, Kind, Node, NodeId, Property, Value};

/// Height of a row.
const ROW: f32 = 32.;
/// Where names begin: after the ring that lets a link drive a number.
const NAME: f32 = 32.;
/// What is free at the right for the star and the way back.
const RIGHT: f32 = 62.;
const SIDE: f32 = 14.;
/// Fields need not be wider than this to be read.
const WIDEST: f32 = 420.;
/// Where fields begin in a row of this width.
pub fn field_at(width: f32) -> f32 {
    (width * 0.32).clamp(132., 210.)
}
pub fn right_of_field(r: Rect) -> f32 {
    let left = r.x() + field_at(r.width());
    (r.max.x - RIGHT).clamp(left, left + WIDEST)
}

/// The settings of what is selected.
pub fn settings(document: Document) -> Element {
    let key = move || {
        let many = document.selection.with(|s| s.len());
        (document.shown(), many, document.round.get())
    };
    let sheet = Dynamic::new(key, move |(id, many, _)| {
        let node = untrack(|| id.and_then(|id| document.node(id)));
        match (node, *many) {
            (Some(node), many) => sheet(document, &node, many),
            (None, 0) => whole(document),
            (None, many) => mixed(document, many),
        }
    });
    ScrollArea::new().auto_hide().with(sheet)
}
/// The settings with a star, of all nodes.
pub fn favorites(document: Document) -> Element {
    let sheet = Dynamic::new(
        move || document.round.get(),
        move |_| {
            let effect = untrack(|| document.effect());
            let mut rows = vec![];
            for node in effect.nodes().iter().filter(|n| !n.favorites().is_empty()) {
                rows.push(head(document, node, 1));
                let all = node.kind().properties().iter();
                for property in all.filter(|p| node.favorites().contains(p.key)) {
                    add(&mut rows, document, node, property);
                }
            }
            if rows.is_empty() {
                rows.push(text(
                    "Click the star beside a setting to keep it here, whatever is selected.",
                ));
            }
            column(rows)
        },
    );
    ScrollArea::new().auto_hide().with(sheet)
}
fn column(rows: Vec<Element>) -> Element {
    Flex::column()
        .padding(Insets::symmetric(0., 8.))
        .cross_align(Align::Fill)
        .with(rows)
}
fn text(text: &str) -> Element {
    Flex::row()
        .padding(Insets::symmetric(SIDE, 8.))
        .with([Label::new(text).into()])
}

/// The effect itself, while nothing is selected.
fn whole(document: Document) -> Element {
    let effect = untrack(|| document.effect());
    let name = signal(effect.name().to_owned());
    on_change(name, move |name| document.set_name(&name));
    let seed = signal(f64::from(effect.seed));
    on_change(seed, move |v| document.set_seed(v as u32));
    let number = NumberField::new("Seed", seed, 0. ..=f64::from(u32::MAX))
        .precision(0)
        .unlabelled();
    let dice = button(look::DICE, "Another seed", move |_| {
        // Spreads well, and the same click can be found again by its number.
        let next = (seed.get_untracked() as u32).wrapping_mul(0x9e37_79b1);
        seed.set(f64::from(next.wrapping_add(0x6d2b_79f5)));
        document.settle();
    });
    column(vec![
        plain(
            "Effect",
            TextField::new(name).named("Name of the effect"),
            None,
        ),
        plain("Seed", number, Some(dice)),
        text("Another seed gives the same effect with other chances."),
        text("Select a node in the graph to see its settings."),
    ])
}
/// Nodes of different kinds.
fn mixed(document: Document, many: usize) -> Element {
    let buttons = [
        Button::new("Turn on or off", move || {
            document.switch(&document.selection.get_untracked());
        })
        .into(),
        Button::new("Duplicate", move || document.duplicate()).into(),
        Button::new("Delete", move || {
            document.apply(crate::document::Edit::Delete(
                document.selection.get_untracked(),
            ));
        })
        .into(),
    ];
    let row = Flex::row()
        .spacing(8.)
        .padding(Insets::symmetric(SIDE, 8.))
        .with(buttons);
    column(vec![
        text(&format!("{many} nodes of different kinds")),
        row,
        text("Nodes of one kind can be set together."),
    ])
}

/// A name and a field that belong to no node.
fn plain(name: &'static str, field: impl Into<Element>, more: Option<Element>) -> Element {
    let row = Plain {
        name,
        text: TextCache::default(),
    };
    Element::new(row).child(field).children(more)
}
struct Plain {
    name: &'static str,
    text: TextCache,
}
impl Widget for Plain {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(ROW))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let (left, right) = (r.x() + field_at(r.width()), right_of_field(r));
        cx.place_child(0, Rect::new(left, r.y() + 3., right, r.max.y - 3.));
        if cx.child_count() > 1 {
            cx.place_child(1, Rect::from_xywh(right + 4., r.y() + 3., 26., 26.));
        }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        name(cx, &mut self.text, self.name, look::LABEL);
    }
}
/// The name of a row, and the dots that lead to its field.
fn name(cx: &mut PaintCx<'_>, cache: &mut TextCache, name: &str, ink: Color) {
    let r = cx.rect();
    let end = r.x() + field_at(r.width()) - 8.;
    let text = cache.get_elided(cx.fonts(), name, &look::text(1.), end - r.x() - NAME);
    let size = text.size();
    let y = (r.y() + (ROW - size.height) / 2.).round();
    cx.list().text(Point::new(r.x() + NAME, y), &text, ink);
    let y = r.y() + ROW / 2. + 5.;
    let from = Point::new(r.x() + NAME + size.width + 4., y);
    if from.x < end {
        dashes(cx.list(), from, Point::new(end, y), [1., 3.], look::WIRE);
    }
}

fn sheet(document: Document, node: &Node, many: usize) -> Element {
    let mut rows = vec![head(document, node, many)];
    for property in node.kind().properties() {
        add(&mut rows, document, node, property);
    }
    if node.kind() == Kind::Sheet && many == 1 {
        let id = node.id();
        let write = Button::with_context("Write the picture…", move |cx| {
            export::ask_for_sheet(cx, document, Some(id));
        });
        rows.push(
            Flex::row()
                .padding(Insets::symmetric(SIDE, 8.))
                .with([write.into()]),
        );
        rows.push(text(
            "All frames are seen from the side that the 3D view looks from, as near as everything fits.",
        ));
    }
    if node.kind() == Kind::Volumes && many == 1 {
        let id = node.id();
        let write = Button::with_context("Write the files…", move |cx| {
            export::ask_for_volumes(cx, document, Some(id));
        });
        rows.push(
            Flex::row()
                .padding(Insets::symmetric(SIDE, 8.))
                .with([write.into()]),
        );
        rows.push(text(
            "Each file has density, temperature, flame and velocity. Without a link, the first smoke of the effect is written.",
        ));
    }
    if rows.len() == 1 {
        rows.push(text("Nothing can be set here."));
    }
    column(rows)
}
/// Adds the row of a setting, and below it what does not fit into one.
fn add(rows: &mut Vec<Element>, document: Document, node: &Node, property: &'static Property) {
    let large = signal(false);
    rows.push(row(document, node, property, large));
    match property.holds {
        Holds::Gradient(..) => rows.push(ramp(document, node.id(), property.key)),
        Holds::Curve(_) => rows.push(curves::graph(document, node.id(), property.key, large)),
        _ => {}
    }
}

/// The icon and the name, which can be changed.
fn head(document: Document, node: &Node, many: usize) -> Element {
    let top = Head {
        kind: node.kind(),
        icon: IconText::default(),
    };
    if many > 1 {
        let text = format!("{many} × {}, set together", node.kind().name());
        return Element::new(top).child(Label::new(text));
    }
    let (id, name) = (node.id(), signal(node.name.clone()));
    on_change(name, move |name| document.rename(id, &name));
    let field = TextField::new(name).named("Name of the node");
    Element::new(top).child(field)
}
struct Head {
    kind: Kind,
    icon: IconText,
}
impl Widget for Head {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(ROW + 10.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let right = (r.max.x - SIDE).min(right_of_field(r) + RIGHT - SIDE);
        let field = Rect::new(r.x() + 46., r.y() + 3., right, r.y() + 31.);
        cx.place_child(0, field);
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        let (icon, color) = look::icon(self.kind);
        let at = Point::new(r.x() + SIDE + 11., r.y() + 17.);
        self.icon.paint(cx, icon, at, 22., color);
    }
}

fn row(
    document: Document,
    node: &Node,
    property: &'static Property,
    large: Signal<bool>,
) -> Element {
    let (id, key) = (node.id(), property.key);
    let mut drag = None;
    let field: Element = match property.holds {
        Holds::Number {
            default,
            range,
            unit,
        } => {
            if let Some(driver) = untrack(|| document.driver(id, key)) {
                Label::new(format!("from {driver}")).into()
            } else {
                let start = node.number(key).unwrap_or(default);
                let value = signal(f64::from(start));
                on_change(value, move |v| {
                    // Within the range again, as rounding could have left it.
                    let v = (v as f32).clamp(range.0, range.1);
                    document.set(id, key, Value::Number(v));
                });
                drag = Some(Scrub {
                    value,
                    range,
                    scale: default.abs(),
                });
                NumberField::new(
                    property.label,
                    value,
                    f64::from(range.0)..=f64::from(range.1),
                )
                .precision(decimals(default))
                .unit(spaced(unit))
                .unlabelled()
                .into()
            }
        }
        Holds::Choice(names) => {
            let now = node.choice(key);
            let now = names.iter().position(|n| Some(*n) == now);
            let value = signal(now.unwrap_or_default());
            on_change(value, move |i| {
                if let Some(name) = names.get(i) {
                    document.set(id, key, Value::Choice((*name).into()));
                    document.settle();
                }
            });
            choice(property.label, names, value)
        }
        Holds::Gradient(..) => blend(document, node, property),
        Holds::Curve(_) => {
            let icon = move || {
                let icon = if large.get() { look::SMALL } else { look::FULL };
                (icon, false)
            };
            let act = move |_: &mut EventCx<'_>| large.update(|l| *l = !*l);
            let button = changing(icon, "Larger or smaller", act);
            Flex::row().with([button])
        }
    };
    let reset = button(look::RESET, "Back to the default", move |_| {
        document.reset(id, key)
    });
    let star = move || {
        let node = document.node(id);
        let on = node.is_some_and(|n| n.favorites().contains(key));
        (if on { look::STAR_ON } else { look::STAR }, on)
    };
    let star = changing(star, "Keep among the favorites", move |_| {
        document.favor(id, key)
    });
    let mut children = vec![field, reset, star];
    // Notes are not part of what plays.
    if matches!(property.holds, Holds::Number { .. }) && node.kind() != Kind::Note {
        children.push(ring(document, id, key));
    }
    let row = Row {
        document,
        id,
        property,
        drag,
        held: None,
        name: TextCache::default(),
    };
    Tooltip::new(property.about).with(Element::new(row).children(children))
}

/// The ring in front of a number: full while a link drives it, and a way to such a link.
fn ring(document: Document, id: NodeId, key: &'static str) -> Element {
    let driven = move || document.driver(id, key).is_some();
    let act = move |cx: &mut EventCx<'_>| {
        let mut entries = vec![];
        if untrack(driven) {
            let act = move |_: &mut EventCx<'_>| document.release(id, key);
            entries.push(MenuEntry::item("Type it again", None, act));
        }
        entries.extend([Kind::Curve, Kind::Envelope, Kind::Wave].map(|kind| {
            let title = format!("Change it over time with a new {}", kind.name());
            MenuEntry::item(title, None, move |_| document.drive(id, key, kind))
        }));
        Dropdown::new(entries).open(cx);
    };
    crate::parts::drawn("Let something drive it", 26., act, move |cx, r, ink| {
        let c = r.center();
        let ring = Rect::from_xywh(c.x - 5., c.y - 5., 10., 10.);
        if driven() {
            let color = look::color(vfx_model::Carries::Number);
            cx.list().fill_rounded_rect(ring, 5., color);
        } else {
            let ring_ink = Border::new(1.2, ink.with_alpha(0.7));
            cx.list().stroke_rounded_rect(ring, 5., ring_ink);
        }
    })
}

/// How the colours of a gradient become each other.
fn blend(document: Document, node: &Node, property: &'static Property) -> Element {
    const BLENDS: [Blend; 3] = [Blend::Even, Blend::Light, Blend::Steps];
    let (id, key) = (node.id(), property.key);
    let now = node.gradient(key).map(|g| g.blend());
    let now = BLENDS.iter().position(|b| Some(*b) == now);
    let value = signal(now.unwrap_or_default());
    on_change(value, move |i| {
        let old = document.node(id).and_then(|n| n.gradient(key));
        if let (Some(old), Some(blend)) = (old, BLENDS.get(i))
            && let Some(new) = made(*blend, &colors(&old))
        {
            document.set(id, key, Value::Gradient(new));
            document.settle();
        }
    });
    choice(
        "How colours blend",
        &["Even", "As light", "In steps"],
        value,
    )
}

/// Places after the point that suit a setting.
fn decimals(default: f32) -> usize {
    match default.abs() {
        d if d >= 100. => 0,
        d if d > 0. && d < 0.1 => 4,
        _ => 2,
    }
}
fn spaced(unit: &'static str) -> &'static str {
    match unit {
        "m" => " m",
        "s" => " s",
        "m/s" => " m/s",
        "m/s²" => " m/s²",
        "1/s" => " /s",
        "px" => " px",
        other => other,
    }
}

/// Changing a number by dragging its name.
struct Scrub {
    value: Signal<f64>,
    range: (f32, f32),
    /// What to go by where the number is about zero.
    scale: f32,
}
impl Scrub {
    /// A hundredth of what it was for every pixel, so that small and large numbers go equally
    /// well, rounded to three digits.
    fn at(&self, start: f64, pixels: f32) -> f64 {
        let least = if self.scale > 0. {
            self.scale * 0.1
        } else {
            1.
        };
        let unit = start.abs().max(f64::from(least)) * 0.01;
        let digit = 10_f64.powf(unit.log10().floor());
        let value = ((start + f64::from(pixels) * unit) / digit).round() * digit;
        value.clamp(f64::from(self.range.0), f64::from(self.range.1))
    }
}

/// The name of a setting, its field, and a button that brings the default back.
struct Row {
    document: Document,
    id: NodeId,
    property: &'static Property,
    drag: Option<Scrub>,
    /// Where the pointer was last, how far it went, and the number at the beginning.
    held: Option<(f32, f32, f64)>,
    name: TextCache,
}
impl Row {
    fn is_changed(&self) -> bool {
        let node = self.document.node(self.id);
        node.is_some_and(|n| n.settings().contains_key(self.property.key))
    }
}
impl Widget for Row {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(ROW))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let (left, right) = (r.x() + field_at(r.width()), right_of_field(r));
        cx.place_child(0, Rect::new(left, r.y() + 3., right, r.max.y - 3.));
        let place = |i: f32| Rect::from_xywh(right + 4. + i * 28., r.y() + 3., 26., 26.);
        let reset = if self.is_changed() {
            place(0.)
        } else {
            Rect::ZERO
        };
        cx.place_child(1, reset);
        cx.place_child(2, place(1.));
        if cx.child_count() > 3 {
            cx.place_child(3, Rect::from_xywh(r.x() + 4., r.y() + 3., 26., 26.));
        }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let ink = if self.held.is_some() || self.is_changed() {
            look::TITLE
        } else {
            look::LABEL
        };
        name(cx, &mut self.name, self.property.label, ink);
        // How far it is from its lowest to its highest value, where that says something.
        if let (Some(scrub), Holds::Number { range, .. }) = (&self.drag, self.property.holds)
            && range.1 - range.0 <= 1.
        {
            let r = cx.rect();
            let (left, right) = (r.x() + field_at(r.width()), right_of_field(r));
            let share = (scrub.value.get() as f32 - range.0) / (range.1 - range.0);
            let y = r.max.y - 3.;
            let line = Rect::new(left, y, left + (right - left) * share, y + 2.);
            cx.list().fill_rect(line, look::SELECTED);
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let Some(scrub) = &self.drag else {
            return Propagation::Continue;
        };
        let row = cx.rect();
        let on_name = |p: Point| p.x < row.x() + field_at(row.width());
        match event {
            Event::PointerDown {
                button: PointerButton::Primary,
                position,
                ..
            } if on_name(*position) => {
                self.held = Some((position.x, 0., scrub.value.get_untracked()));
                self.document.settle();
                cx.request_paint();
            }
            Event::PointerMove { position } => {
                if let Some((last, way, start)) = self.held {
                    let held = cx.modifiers();
                    let speed = match (held.shift, held.alt) {
                        (true, _) => 10.,
                        (_, true) => 0.1,
                        _ => 1.,
                    };
                    let way = way + (position.x - last) * speed;
                    self.held = Some((position.x, way, start));
                    scrub.value.set_if_changed(scrub.at(start, way));
                } else if !on_name(*position) {
                    return Propagation::Continue;
                }
                cx.set_cursor(CursorIcon::ResizeHorizontal);
            }
            Event::PointerUp { .. } | Event::WindowFocusLost if self.held.is_some() => {
                self.held = None;
                self.document.settle();
                cx.request_paint();
            }
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
    fn role(&self) -> Role {
        Role::Group
    }
    fn label(&self) -> Option<String> {
        Some(self.property.label.into())
    }
}

/// The colours of a gradient with their places.
type Colors = Vec<(f32, [u8; 3])>;
fn colors(g: &Gradient) -> Colors {
    g.stops().iter().map(|s| (s.at, s.color)).collect()
}
fn made(blend: Blend, colors: &Colors) -> Option<Gradient> {
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    let stops: Vec<_> = colors.iter().map(|(at, c)| (*at, hex(*c))).collect();
    Gradient::new(blend, &stops).ok()
}
fn shown([r, g, b]: [u8; 3]) -> Color {
    Color::from_hex(u32::from_be_bytes([0, r, g, b]))
}

fn ramp(document: Document, id: NodeId, key: &'static str) -> Element {
    let ramp = Ramp {
        document,
        id,
        key,
        chosen: 0,
        held: false,
    };
    let about = "Click to add a colour, drag to move it, double-click to change it, \
                 right-click to remove it";
    Tooltip::new(about).with(ramp)
}
/// A bar with exactly the colours that the effect has, and a knob for each of them.
struct Ramp {
    document: Document,
    id: NodeId,
    key: &'static str,
    chosen: usize,
    held: bool,
}
impl Ramp {
    fn bar(r: Rect) -> Rect {
        let right = (r.max.x - SIDE - 6.).min(right_of_field(r) + RIGHT);
        Rect::new(r.x() + SIDE + 6., r.y() + 6., right, r.y() + 32.)
    }
    /// The gradient as it is now. The blend is changed elsewhere.
    fn now(&self) -> Option<Gradient> {
        self.document.node(self.id)?.gradient(self.key)
    }
    fn put(&self, colors: &Colors) {
        let blend = untrack(|| self.now()).map(|g| g.blend());
        if let Some(g) = blend.and_then(|blend| made(blend, colors)) {
            self.document.set(self.id, self.key, Value::Gradient(g));
        }
    }
    fn near(colors: &Colors, bar: Rect, x: f32) -> Option<usize> {
        let far = |at: f32| (bar.x() + bar.width() * at - x).abs();
        let all = colors.iter().enumerate();
        let near = all.map(|(i, (at, _))| (i, far(*at)));
        near.min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, far)| *far < 8.)
            .map(|(i, _)| i)
    }
    fn remove(&mut self, colors: &mut Colors, i: usize) {
        if colors.len() > 1 && i < colors.len() {
            colors.remove(i);
            self.document.settle();
            self.put(colors);
            self.document.settle();
            self.chosen = i.saturating_sub(1);
        }
    }
    fn ask(&self, cx: &mut EventCx<'_>, colors: &Colors, i: usize) {
        let (document, id, key) = (self.document, self.id, self.key);
        Dialog::color(cx, "Colour", shown(colors[i].1), move |c| {
            let Some(g) = untrack(|| document.node(id)).and_then(|n| n.gradient(key)) else {
                return;
            };
            let mut colors = self::colors(&g);
            if let Some(stop) = colors.get_mut(i) {
                stop.1 = [c.r, c.g, c.b].map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
            }
            if let Some(new) = made(g.blend(), &colors) {
                document.set(id, key, Value::Gradient(new));
            }
        });
    }
}
impl Widget for Ramp {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(52.))
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bar = Self::bar(cx.rect());
        let Some(g) = self.now() else {
            return;
        };
        // One strip for every two pixels, as they come out of the gradient.
        let count = (bar.width() / 2.).max(1.) as u16;
        let width = bar.width() / f32::from(count);
        for i in 0..count {
            let i = f32::from(i);
            let [r, g, b] = g.at((i + 0.5) / f32::from(count)).map(encoded);
            let left = bar.x() + i * width;
            let strip = Rect::new(left, bar.y(), left + width, bar.max.y);
            cx.list().fill_rect(strip, Color::rgba(r, g, b, 1.));
        }
        let focused = cx.has_focus();
        for (i, (at, color)) in colors(&g).into_iter().enumerate() {
            let middle = Point::new(bar.x() + bar.width() * at, bar.max.y + 6.);
            let knob = Rect::from_xywh(middle.x - 6., middle.y - 6., 12., 12.);
            let edge = if focused && i == self.chosen {
                look::SELECTED
            } else {
                look::TITLE
            };
            cx.list().fill_rounded_rect(knob, 6., shown(color));
            cx.list()
                .stroke_rounded_rect(knob, 6., Border::new(1.5, edge));
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let Some(g) = untrack(|| self.now()) else {
            return Propagation::Continue;
        };
        let bar = Self::bar(cx.rect());
        let mut colors = colors(&g);
        let share = |x: f32| ((x - bar.x()) / bar.width().max(1.)).clamp(0., 1.);
        match event {
            Event::PointerDown {
                position,
                button,
                clicks,
            } => {
                let near = Self::near(&colors, bar, position.x);
                match (button, near) {
                    (PointerButton::Primary, Some(i)) => {
                        self.chosen = i;
                        self.held = *clicks == 1;
                        if *clicks == 2 {
                            self.ask(cx, &colors, i);
                        }
                    }
                    (PointerButton::Primary, None) => {
                        let at = share(position.x);
                        let color = g.at(at).map(|v| (encoded(v) * 255.).round() as u8);
                        let i = colors.partition_point(|(a, _)| *a <= at);
                        colors.insert(i, (at, color));
                        self.document.settle();
                        self.put(&colors);
                        (self.chosen, self.held) = (i, true);
                    }
                    (PointerButton::Secondary, Some(i)) => self.remove(&mut colors, i),
                    _ => return Propagation::Continue,
                }
            }
            Event::PointerMove { position } if self.held => {
                // Not past its neighbours, so that it stays the same one.
                let i = self.chosen;
                let low = i.checked_sub(1).map_or(0., |i| colors[i].0);
                let high = colors.get(i + 1).map_or(1., |c| c.0);
                if let Some(stop) = colors.get_mut(i) {
                    stop.0 = share(position.x).clamp(low, high);
                    self.put(&colors);
                }
            }
            Event::PointerUp { .. } | Event::WindowFocusLost if self.held => {
                self.held = false;
                self.document.settle();
            }
            Event::Key(k) if k.pressed => match &k.key {
                Key::Named(NamedKey::Delete | NamedKey::Backspace) => {
                    self.remove(&mut colors, self.chosen);
                }
                Key::Named(NamedKey::ArrowLeft) => self.chosen = self.chosen.saturating_sub(1),
                Key::Named(NamedKey::ArrowRight) => {
                    self.chosen = (self.chosen + 1).min(colors.len() - 1);
                }
                Key::Named(NamedKey::Enter) => {
                    self.chosen = self.chosen.min(colors.len() - 1);
                    self.ask(cx, &colors, self.chosen);
                }
                _ => return Propagation::Continue,
            },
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
        Some("Colours of the gradient".into())
    }
}
/// Light as a screen wants it.
fn encoded(light: f32) -> f32 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1. / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Edit;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;
    use vfx_model::examples::EXAMPLES;

    struct Desk {
        ui: Ui,
        document: Document,
        time: u64,
    }
    impl Desk {
        fn new(name: &str) -> Self {
            let example = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
            let document = Document::new((example.effect)(), None);
            assert!(document.select_named(name));
            let mut ui = Ui::with_theme(fonts(), theme(), settings(document));
            ui.set_size(Size::new(300., 600.));
            let mut desk = Self {
                ui,
                document,
                time: 0,
            };
            desk.frames();
            desk
        }
        fn frames(&mut self) {
            for _ in 0..4 {
                self.time += 16;
                self.ui.frame(Duration::from_millis(self.time));
            }
        }
        fn drag(&mut self, button: PointerButton, from: (f32, f32), to: (f32, f32)) {
            // Or it would be a double click with the one before.
            self.time += 1000;
            self.frames();
            self.ui
                .handle_input(InputEvent::PointerMove(Point::new(from.0, from.1)));
            self.ui.handle_input(InputEvent::PointerButton {
                button,
                pressed: true,
            });
            for i in 1..=4_u8 {
                let share = f32::from(i) / 4.;
                let x = from.0 + (to.0 - from.0) * share;
                self.ui
                    .handle_input(InputEvent::PointerMove(Point::new(x, to.1)));
                self.frames();
            }
            self.ui.handle_input(InputEvent::PointerButton {
                button,
                pressed: false,
            });
            self.frames();
        }
        fn node(&self) -> Node {
            let id = self.document.selected().unwrap();
            self.document.node(id).unwrap()
        }
    }
    /// The middle of a row, counted from the first below the name.
    fn line(row: u8) -> f32 {
        8. + ROW + 10. + ROW * (f32::from(row) + 0.5)
    }

    #[test]
    fn dragging_a_name_changes_its_number_as_one_step() {
        let mut desk = Desk::new("Sparks");
        let before = desk.node().number("rate").unwrap();
        desk.drag(PointerButton::Primary, (50., line(0)), (100., line(0)));
        let after = desk.node().number("rate").unwrap();
        assert!(
            (after - before * 1.5).abs() < before * 0.02,
            "{before} {after}"
        );
        desk.document.apply(Edit::Undo);
        assert_eq!(desk.node().number("rate"), Some(before));
        // The panel follows, so the next drag begins at the old number.
        desk.frames();
        desk.drag(PointerButton::Primary, (50., line(0)), (60., line(0)));
        let after = desk.node().number("rate").unwrap();
        assert!((after - before * 1.1).abs() < before * 0.02, "{after}");
    }
    #[test]
    fn numbers_near_zero_and_at_the_end_can_be_dragged() {
        let scrub = |range, scale| Scrub {
            value: signal(0.),
            range,
            scale,
        };
        let place = scrub((-1e4, 1e4), 0.);
        assert_eq!(place.at(0., 50.), 0.5);
        assert_eq!(place.at(0., -50.), -0.5);
        let size = scrub((0.0001, 100.), 0.02);
        assert!((size.at(0.02, 100.) - 0.04).abs() < 1e-9);
        assert!((size.at(0.02, -500.) - 0.0001).abs() < 1e-9);
    }
    #[test]
    fn a_changed_setting_can_go_back_to_its_default() {
        let mut desk = Desk::new("Sparks");
        assert!(desk.node().settings().contains_key("rate"));
        let at = (300. - RIGHT + 15., line(0));
        desk.drag(PointerButton::Primary, at, at);
        assert!(!desk.node().settings().contains_key("rate"));
        // Its size never was changed, so there is no button.
        let settings = desk.node().settings().clone();
        let at = (300. - RIGHT + 15., line(2));
        desk.drag(PointerButton::Primary, at, at);
        assert_eq!(*desk.node().settings(), settings);
    }
    #[test]
    fn a_star_keeps_a_setting_at_hand() {
        let mut desk = Desk::new("Sparks");
        let at = (300. - RIGHT + 45., line(0));
        desk.drag(PointerButton::Primary, at, at);
        assert!(desk.node().favorites().contains("rate"));
        // There it can be changed while nothing is selected.
        let id = desk.document.selected().unwrap();
        desk.document.selection.set(Default::default());
        desk.ui = Ui::with_theme(fonts(), theme(), favorites(desk.document));
        desk.ui.set_size(Size::new(300., 600.));
        desk.frames();
        let rate = |desk: &Desk| desk.document.node(id).unwrap().number("rate").unwrap();
        let before = rate(&desk);
        desk.drag(PointerButton::Primary, (50., line(0)), (100., line(0)));
        assert!(rate(&desk) > before * 1.4);
    }
    #[test]
    fn a_driven_number_cannot_be_dragged() {
        let mut desk = Desk::new("Embers");
        desk.drag(PointerButton::Primary, (50., line(1)), (110., line(1)));
        assert_eq!(desk.node().number("amount"), Some(1.));
    }
    #[test]
    fn colours_are_added_moved_and_removed() {
        let mut desk = Desk::new("Flames");
        let stops = |desk: &Desk| colors(&desk.node().gradient("colors").unwrap());
        assert_eq!(stops(&desk).len(), 4);
        let y = 8. + ROW + 10. + ROW + 20.;
        let x = |at: f32| SIDE + 6. + (300. - 2. * SIDE - 12.) * at;
        let before = desk.node().gradient("colors").unwrap().at(0.2);
        desk.drag(PointerButton::Primary, (x(0.2), y), (x(0.2), y));
        assert_eq!(stops(&desk).len(), 5);
        let added = desk.node().gradient("colors").unwrap().at(0.2);
        assert!((0..3).all(|i| (added[i] - before[i]).abs() < 0.01));
        desk.drag(PointerButton::Primary, (x(0.2), y), (x(0.3), y));
        assert!((stops(&desk)[1].0 - 0.3).abs() < 0.02, "{:?}", stops(&desk));
        // It cannot pass the next one.
        desk.drag(PointerButton::Primary, (x(0.3), y), (x(0.9), y));
        assert_eq!(stops(&desk)[1].0, 0.4);
        desk.document.apply(Edit::Undo);
        desk.frames();
        desk.drag(PointerButton::Secondary, (x(0.3), y), (x(0.3), y));
        assert_eq!(stops(&desk).len(), 4);
    }
    /// Everything of the table fits into its field, for every kind of node.
    #[test]
    fn every_kind_has_a_panel() {
        for &kind in Kind::ALL {
            let mut e = vfx_model::Effect::new("Test");
            e.add(kind, "One").unwrap();
            let document = Document::new(e, None);
            document.select_named("One");
            let mut ui = Ui::with_theme(fonts(), theme(), settings(document));
            ui.set_size(Size::new(300., 600.));
            for i in 0..4 {
                ui.frame(Duration::from_millis(i * 16));
            }
            // Showing changes nothing.
            assert!(document.status().contains("1 nodes, 0 links"));
            assert!(!document.status().contains("not saved"), "{kind:?}");
        }
    }
}
