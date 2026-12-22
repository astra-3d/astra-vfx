//! The window: the 3D view above the graph, and a line that says what is going on.

use crate::document::{Document, Edit};
use crate::graph::{self, GraphView};
use crate::look::{self, Icon, IconText};
use crate::settings::settings;
use crate::view::view;
use astra::canvas::Camera;
use astra::layout::{Align, Axis, Extent, SizeHint};
use astra::reactive::{memo, signal};
use astra::render::Border;
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::{Flex, Label, Splitter, TextCache, Tooltip};
use astra::{Insets, Key, NamedKey, Point, PointerButton, Rect};

/// Heights of the bar above a panel and of the line at the bottom.
const BAR: f32 = 34.;
const STATUS: f32 = 26.;
/// Width of the tab with the name of the panel.
const TAB: f32 = 142.;
/// Width of the settings.
const SETTINGS: f32 = 300.;
/// Height of the 3D view at first.
const VIEW: f32 = 400.;

/// The panels above the line at the bottom.
struct Window {
    document: Document,
}
/// A panel with its name in a tab and buttons at the right.
struct Panel {
    name: &'static str,
    title: TextCache,
}
fn panel(name: &'static str, body: impl Into<Element>, buttons: Element) -> Element {
    let title = TextCache::default();
    Element::new(Panel { name, title }).children([body.into().clip(true), buttons])
}
impl Widget for Panel {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let buttons = cx.child_hints()[1].preferred().width;
        let top = (r.y() + BAR).min(r.max.y);
        cx.place_child(0, Rect::new(r.x(), top, r.max.x, r.max.y));
        let left = (r.max.x - buttons - 8.).max(r.x() + TAB);
        cx.place_child(1, Rect::new(left, r.y(), r.max.x, top));
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        cx.list().fill_rect(r, look::BAR);
        let tab = Rect::from_xywh(r.x(), r.y(), TAB, BAR);
        cx.list().fill_rect(tab, look::CANVAS);
        for i in 0..8_u8 {
            let (x, y) = (f32::from(i % 2) * 7., f32::from(i / 2) * 5.);
            let dot = Rect::from_xywh(r.x() + 8. + x, r.y() + 8. + y, 2.5, 2.5);
            cx.list().fill_rect(dot, look::WIRE);
        }
        let title = self.title.get(cx.fonts(), self.name, &look::title(1.));
        let y = (tab.center().y - title.size().height / 2.).round();
        cx.list()
            .text(Point::new(r.x() + 38., y), &title, look::TITLE);
    }
    fn role(&self) -> Role {
        Role::Group
    }
    fn label(&self) -> Option<String> {
        Some(self.name.into())
    }
}
impl Widget for Window {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let split = (r.max.y - STATUS).max(r.y());
        let side = r.max.x - SETTINGS.min(r.width() * 0.4);
        cx.place_child(0, Rect::new(r.x(), r.y(), side - 2., split));
        cx.place_child(2, Rect::new(side, r.y(), r.max.x, split));
        cx.place_child(1, Rect::new(r.x(), split, r.max.x, r.max.y));
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        cx.list().fill_rect(r, look::BAR);
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let held = cx.modifiers();
        let Event::Key(k) = event else {
            return Propagation::Continue;
        };
        // From everywhere, as nothing below takes it but texts and the graph.
        if k.key.is(NamedKey::Space) && !held.command() {
            if k.pressed && !k.repeat {
                self.document.player.toggle();
            }
            return Propagation::Stop;
        }
        let Key::Character(key) = &k.key else {
            return Propagation::Continue;
        };
        if !k.pressed || !held.command() {
            return Propagation::Continue;
        }
        match (key.to_lowercase().as_str(), held.shift) {
            ("s", false) => self.document.save(),
            ("z", false) => self.document.apply(Edit::Undo),
            ("z", true) => self.document.apply(Edit::Redo),
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
}

/// A button with an icon of the library, which can change.
struct IconButton<F> {
    icon: Box<dyn Fn() -> Icon>,
    name: &'static str,
    text: IconText,
    act: F,
}
impl<F: FnMut(&mut EventCx<'_>) + 'static> Widget for IconButton<F> {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::fixed(26.), Extent::fixed(26.))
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
        let icon = (self.icon)();
        self.text.paint(cx, icon, r.center(), 18., ink);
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

pub fn button(
    icon: Icon,
    name: &'static str,
    act: impl FnMut(&mut EventCx<'_>) + 'static,
) -> Element {
    changing(move || icon, name, act)
}
fn changing(
    icon: impl Fn() -> Icon + 'static,
    name: &'static str,
    act: impl FnMut(&mut EventCx<'_>) + 'static,
) -> Element {
    Tooltip::new(name).with(IconButton {
        icon: Box::new(icon),
        name,
        text: IconText::default(),
        act,
    })
}

fn buttons(document: Document) -> Element {
    let center = move || {
        let view = document.view.get_untracked();
        view.map_or(Point::ZERO, |(_, camera)| camera.center)
    };
    let row = [
        button(look::SEARCH, "Find a node to add  ·  Tab", move |cx| {
            graph::add(cx, document, center(), None);
        }),
        button(look::FOCUS, "Show what is selected", move |_| {
            document.focus()
        }),
        button(look::FULL, "Full size", move |_| {
            document.camera.set(Some(Camera::new(center(), 1.)));
        }),
        button(look::FIT, "Show the whole graph  ·  F", move |_| {
            document.camera.set(None);
        }),
    ];
    Flex::row().spacing(4.).cross_align(Align::Center).with(row)
}

pub fn root(document: Document) -> Element {
    let status = Flex::row()
        .padding(Insets::symmetric(10., 0.))
        .cross_align(Align::Center)
        .with([Label::new(memo(move || document.status())).into()]);
    let player = document.player;
    let play = move || {
        if player.playing.get() {
            look::PAUSE
        } else {
            look::PLAY
        }
    };
    let controls = [
        button(look::RESTART, "From the beginning", move |_| {
            player.restart()
        }),
        changing(play, "Play or pause  ·  Space", move |_| player.toggle()),
        button(look::FIT, "Show the whole effect  ·  F", move |_| {
            document.eye.set(None);
        }),
    ];
    let controls = Flex::row()
        .spacing(4.)
        .cross_align(Align::Center)
        .with(controls);
    let stage = panel("3D View", view(document), controls);
    let graph = Element::new(GraphView::new(document));
    let graph = panel("Node Graph", graph, buttons(document));
    let settings = panel("Settings", settings(document), Flex::row().with([]));
    let panels = Splitter::new(Axis::Vertical, signal(VIEW))
        .minimum(BAR + 60., BAR + 120.)
        .with(stage, graph);
    Element::new(Window { document }).children([panels, status, settings])
}
