//! The window: the 3D view above the timeline, the graph above the settings, the menus on
//! top, and a line at the bottom.

use crate::bars;
use crate::document::{Document, Edit};
use crate::files;
use crate::graph::{self, GraphView};
use crate::library::library;
use crate::look;
use crate::parts::{button, changing};
use crate::profiler::profiler;
use crate::settings::{favorites, settings};
use crate::timeline::timeline;
use crate::view::view;
use astra::layout::{Align, Extent, SizeHint};
use astra::reactive::{Signal, signal, untrack};
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::{Dynamic, Flex, TextCache};
use astra::{CursorIcon, Key, NamedKey, Point, PointerButton, Rect};

/// Heights of the bar above a panel and of the line at the bottom.
const BAR: f32 = 34.;
const STATUS: f32 = 26.;
/// Width of the tab with the name of a panel, at least.
const TAB: f32 = 126.;
/// Between two panels, where they are made larger and smaller.
const GAP: f32 = 4.;
/// The least size of a panel.
const LEAST: [f32; 2] = [260., BAR + 60.];

/// How the window is shared at first.
const SHARES: [f32; 3] = [0.5, 0.7, 0.5];

/// The four panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    View,
    Timeline,
    Graph,
    Details,
}
const PANES: [Pane; 4] = [Pane::View, Pane::Timeline, Pane::Graph, Pane::Details];
/// The tabs of the last panel.
pub const TABS: [&str; 3] = ["Settings", "Favorites", "Library"];
pub const DETAILS: usize = 0;
/// The tabs below the 3D view.
pub const LOWER: [&str; 2] = ["Timeline", "Profiler"];
pub const PROFILER: usize = 1;
pub const LIBRARY: usize = 2;

/// What the handles in the 3D view do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    Turn,
    Size,
}

/// How the window is arranged. It belongs to the person, not to the effect.
#[derive(Clone, Copy)]
pub struct Layout {
    /// Shares of the left side, of the 3D view in it, and of the graph at the right.
    shares: [Signal<f32>; 3],
    /// The panel that fills the window.
    pub full: Signal<Option<Pane>>,
    pub timeline: Signal<bool>,
    pub details: Signal<bool>,
    /// Which tab of the last panel is shown.
    pub tab: Signal<usize>,
    /// Which tab below the 3D view is shown.
    pub lower: Signal<usize>,
    pub tool: Signal<Tool>,
    pub floor: Signal<bool>,
    pub outlines: Signal<bool>,
}
impl Layout {
    pub fn new() -> Self {
        Self {
            shares: SHARES.map(signal),
            full: signal(None),
            timeline: signal(true),
            details: signal(true),
            tab: signal(DETAILS),
            lower: signal(0),
            tool: signal(Tool::Move),
            floor: signal(true),
            outlines: signal(true),
        }
    }
    /// Everything where it was at first.
    pub fn reset(self) {
        for (share, at) in self.shares.into_iter().zip(SHARES) {
            share.set(at);
        }
        self.full.set(None);
        self.timeline.set(true);
        self.details.set(true);
        self.tab.set(DETAILS);
        self.lower.set(0);
    }
    fn places(self, r: Rect) -> [Rect; 4] {
        if let Some(full) = self.full.get() {
            return PANES.map(|p| if p == full { r } else { Rect::ZERO });
        }
        let cut = |from: f32, to: f32, share: f32, least: f32| {
            let least = least.min((to - from) / 2.);
            (from + (to - from) * share)
                .clamp(from + least, to - least)
                .round()
        };
        let [x, left, right] = self.shares.map(|s| s.get());
        let x = cut(r.x(), r.max.x, x, LEAST[0]);
        let column = |low: f32, high: f32, share: f32, both: bool| {
            if !both {
                return [Rect::new(low, r.y(), high, r.max.y), Rect::ZERO];
            }
            let y = cut(r.y(), r.max.y, share, LEAST[1]);
            [
                Rect::new(low, r.y(), high, y - GAP / 2.),
                Rect::new(low, y + GAP / 2., high, r.max.y),
            ]
        };
        let [view, timeline] = column(r.x(), x - GAP / 2., left, self.timeline.get());
        let [graph, details] = column(x + GAP / 2., r.max.x, right, self.details.get());
        [view, timeline, graph, details]
    }
}

/// The four panels, with gaps that can be dragged.
struct Panes {
    layout: Layout,
    /// Which share is dragged.
    held: Option<usize>,
}
impl Panes {
    fn grip(&self, r: Rect, p: Point) -> Option<usize> {
        let [view, timeline, graph, details] = untrack(|| self.layout.places(r));
        if untrack(|| self.layout.full.get()).is_some() {
            return None;
        }
        let x = view.max.x;
        if (x..=graph.x()).contains(&p.x) {
            Some(0)
        } else if p.x < x {
            (timeline != Rect::ZERO).then_some(1)
        } else {
            (details != Rect::ZERO).then_some(2)
        }
    }
}
impl Widget for Panes {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        for (i, place) in self.layout.places(cx.rect()).into_iter().enumerate() {
            cx.place_child(i, place);
        }
    }
    fn paint(&mut self, _: &mut PaintCx<'_>) {}
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let r = cx.rect();
        // What the panels do not take comes here too, so the place has to be a gap.
        let gap = |p: Point| {
            let places = untrack(|| self.layout.places(r));
            r.contains(p) && !places.iter().any(|place| place.contains(p))
        };
        let shape = |i: usize| {
            if i == 0 {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::ResizeVertical
            }
        };
        match event {
            Event::PointerDown {
                position,
                button: PointerButton::Primary,
                ..
            } if gap(*position) => self.held = self.grip(r, *position),
            Event::PointerMove { position } => {
                if let Some(i) = self.held {
                    let share = if i == 0 {
                        (position.x - r.x()) / r.width().max(1.)
                    } else {
                        (position.y - r.y()) / r.height().max(1.)
                    };
                    self.layout.shares[i].set_if_changed(share.clamp(0., 1.));
                    cx.set_cursor(shape(i));
                } else if gap(*position)
                    && let Some(i) = self.grip(r, *position)
                {
                    cx.set_cursor(shape(i));
                } else {
                    return Propagation::Continue;
                }
            }
            Event::PointerUp { .. } | Event::WindowFocusLost if self.held.is_some() => {
                self.held = None;
            }
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
}

/// A panel with its name in a tab, or several of them, and buttons at the right.
struct Panel {
    layout: Layout,
    pane: Pane,
    names: &'static [&'static str],
    tab: Signal<usize>,
    titles: Vec<TextCache>,
}
impl Panel {
    /// Where the tabs begin and end.
    fn tabs(&self, r: Rect) -> Vec<Rect> {
        let mut x = r.x();
        let tabs = self.names.iter().enumerate().map(|(i, name)| {
            let wide = look::panel_width(name);
            let wide = match (i, self.names.len()) {
                (_, 1) => TAB,
                (0, _) => 38. + wide + 16.,
                _ => wide + 32.,
            };
            let tab = Rect::from_xywh(x, r.y(), wide, BAR.min(r.height()));
            x += wide;
            tab
        });
        tabs.collect()
    }
    fn fill(&self) {
        self.layout.full.update(|full| {
            *full = if full.is_some() {
                None
            } else {
                Some(self.pane)
            }
        });
    }
}
fn panel(
    document: Document,
    pane: Pane,
    names: &'static [&'static str],
    tab: Signal<usize>,
    body: impl Into<Element>,
    buttons: Vec<Element>,
) -> Element {
    let layout = document.layout;
    let size = move || {
        let full = layout.full.get() == Some(pane);
        (if full { look::SMALL } else { look::FULL }, false)
    };
    let fill = changing(
        size,
        "Fill the window  ·  double-click the tab",
        move |_| {
            let full = layout.full.get_untracked().is_some();
            layout.full.set((!full).then_some(pane));
        },
    );
    let buttons = Flex::row()
        .spacing(4.)
        .cross_align(Align::Center)
        .with(buttons.into_iter().chain([fill]));
    let titles = names.iter().map(|_| TextCache::default()).collect();
    let panel = Panel {
        layout,
        pane,
        names,
        tab,
        titles,
    };
    Element::new(panel)
        .children([body.into().clip(true), buttons])
        .clip(true)
}
impl Widget for Panel {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        if r == Rect::ZERO {
            cx.place_child(0, r);
            cx.place_child(1, r);
            return;
        }
        let buttons = cx.child_hints()[1].preferred().width;
        let top = (r.y() + BAR).min(r.max.y);
        cx.place_child(0, Rect::new(r.x(), top, r.max.x, r.max.y));
        let end = self.tabs(r).last().map_or(r.x(), |t| t.max.x);
        let left = (r.max.x - buttons - 8.).max(end).min(r.max.x);
        cx.place_child(1, Rect::new(left, r.y(), r.max.x, top));
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        if r == Rect::ZERO {
            return;
        }
        cx.list().fill_rect(r, look::BAR);
        let (tabs, chosen) = (self.tabs(r), self.tab.get());
        for (i, tab) in tabs.iter().enumerate() {
            let on = i == chosen;
            if on {
                cx.list().fill_rect(*tab, look::CANVAS);
            }
            let ink = if on { look::TITLE } else { look::LABEL };
            let title = self.titles[i].get(cx.fonts(), self.names[i], &look::panel());
            let y = (tab.center().y - title.size().height / 2.).round();
            let x = tab.x() + if i == 0 { 38. } else { 16. };
            cx.list().text(Point::new(x, y), &title, ink);
        }
        for i in 0..8_u8 {
            let (x, y) = (f32::from(i % 2) * 7., f32::from(i / 2) * 5.);
            let dot = Rect::from_xywh(r.x() + 8. + x, r.y() + 8. + y, 2.5, 2.5);
            cx.list().fill_rect(dot, look::WIRE);
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let tabs = self.tabs(cx.rect());
        match event {
            Event::PointerDown {
                position,
                button: PointerButton::Primary,
                clicks,
            } => {
                let Some(i) = tabs.iter().position(|t| t.contains(*position)) else {
                    return Propagation::Continue;
                };
                self.tab.set_if_changed(i);
                if *clicks == 2 {
                    self.fill();
                }
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
    fn role(&self) -> Role {
        Role::Group
    }
    fn label(&self) -> Option<String> {
        Some(self.names[self.tab.get_untracked().min(self.names.len() - 1)].into())
    }
}

/// Menus, panels, and the line at the bottom, with the keys that work everywhere.
struct Window {
    document: Document,
}
impl Widget for Window {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let top = r.y() + cx.child_hints()[0].height.preferred;
        let split = (r.max.y - STATUS).max(top);
        cx.place_child(0, Rect::new(r.x(), r.y(), r.max.x, top));
        cx.place_child(1, Rect::new(r.x(), top, r.max.x, split));
        cx.place_child(2, Rect::new(r.x(), split, r.max.x, r.max.y));
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        cx.list().fill_rect(r, look::BAR);
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        let (held, document) = (cx.modifiers(), self.document);
        let Event::Key(k) = event else {
            return Propagation::Continue;
        };
        // From everywhere, as nothing below takes it but texts and the graph.
        if k.key.is(NamedKey::Space) && !held.command() {
            if k.pressed && !k.repeat {
                document.player.toggle();
            }
            return Propagation::Stop;
        }
        let Key::Character(key) = &k.key else {
            return Propagation::Continue;
        };
        if !k.pressed {
            return Propagation::Continue;
        }
        let key = key.to_lowercase();
        if !held.command() {
            match key.as_str() {
                "," => document.player.nudge(-1),
                "." => document.player.nudge(1),
                "l" => document.player.looping.update(|l| *l = !*l),
                _ => return Propagation::Continue,
            }
            return Propagation::Stop;
        }
        match (key.as_str(), held.shift) {
            ("n", false) => files::start(cx, document, bars::empty),
            ("o", false) => files::open(cx, document),
            ("s", false) => {
                files::save(cx, document);
            }
            ("s", true) => {
                files::save_as(cx, document);
            }
            ("z", false) => document.apply(Edit::Undo),
            ("z", true) | ("y", false) => document.apply(Edit::Redo),
            ("x", false) => cut(cx, document),
            ("c", false) => copy(cx, document),
            ("v", false) => paste(cx, document),
            ("d", false) => document.duplicate(),
            ("a", false) => document.select_all(),
            ("l", false) => document.apply(Edit::Tidy(document.selection.get_untracked())),
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
}

pub fn copy(cx: &mut EventCx<'_>, document: Document) {
    if let Some(text) = untrack(|| document.copied()) {
        cx.set_clipboard_text(&text);
    }
}
pub fn cut(cx: &mut EventCx<'_>, document: Document) {
    copy(cx, document);
    document.apply(Edit::Delete(document.selection.get_untracked()));
}
/// Pastes where the pointer is in the graph, or into the middle of it.
pub fn paste(cx: &mut EventCx<'_>, document: Document) {
    let Some(text) = cx.clipboard_text() else {
        return;
    };
    let pointer = cx.pointer();
    let view = document.view.get_untracked();
    let at = view.map(|(area, camera)| {
        let over = pointer.filter(|p| area.contains(*p));
        over.map_or(camera.center, |p| camera.world(area, p))
    });
    document.paste(&text, at);
}

fn graph_buttons(document: Document) -> Vec<Element> {
    vec![
        button(look::SEARCH, "Find a node to add  ·  Tab", move |cx| {
            graph::add(cx, document, document.center(), None);
        }),
        button(
            look::NOTE,
            "Put a note around the selection  ·  C",
            move |_| {
                let selection = document.selection.get_untracked();
                document.apply(Edit::Note(selection, document.center()));
            },
        ),
        button(look::TIDY, "Tidy up", move |_| {
            document.apply(Edit::Tidy(document.selection.get_untracked()));
        }),
        button(look::FOCUS, "Show what is selected", move |_| {
            document.focus();
        }),
        button(look::FIT, "Show the whole graph  ·  F", move |_| {
            document.camera.set(None);
        }),
    ]
}

pub fn root(document: Document) -> Element {
    let only = || signal(0);
    let layout = document.layout;
    let see = button(look::FIT, "Show the whole effect  ·  F", move |_| {
        document.see_all();
    });
    let view = panel(
        document,
        Pane::View,
        &["3D View"],
        only(),
        view(document),
        vec![see],
    );
    let lower = Dynamic::new(
        move || layout.lower.get(),
        move |tab| match *tab {
            PROFILER => profiler(document),
            _ => timeline(document),
        },
    );
    let timeline = panel(
        document,
        Pane::Timeline,
        &LOWER,
        layout.lower,
        lower,
        vec![],
    );
    let graph = Element::new(GraphView::new(document));
    let buttons = graph_buttons(document);
    let graph = panel(
        document,
        Pane::Graph,
        &["Node Graph"],
        only(),
        graph,
        buttons,
    );
    let body = Dynamic::new(
        move || layout.tab.get(),
        move |tab| match *tab {
            DETAILS => settings(document),
            LIBRARY => library(document),
            _ => favorites(document),
        },
    );
    let details = panel(document, Pane::Details, &TABS, layout.tab, body, vec![]);
    let panes = Panes { layout, held: None };
    let panes = Element::new(panes).children([view, timeline, graph, details]);
    Element::new(Window { document }).children([
        bars::title_bar(document),
        panes,
        bars::status(document),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;

    #[test]
    fn panels_are_resized_hidden_and_fill_the_window() {
        let document = Document::new(bars::empty(), None);
        let layout = document.layout;
        let r = Rect::from_xywh(0., 0., 1000., 800.);
        let [view, timeline, graph, details] = layout.places(r);
        assert!(view.max.x < graph.x() && timeline.y() > view.max.y && details.y() > graph.max.y);
        layout.timeline.set(false);
        assert_eq!(layout.places(r)[0].max.y, 800.);
        layout.full.set(Some(Pane::Graph));
        assert_eq!(layout.places(r)[2], r);
        layout.reset();
        assert_eq!(layout.places(r)[2], graph);

        let mut ui = Ui::with_theme(fonts(), theme(), root(document));
        ui.set_size(Size::new(1000., 800.));
        ui.frame(Duration::ZERO);
        let button = PointerButton::Primary;
        let x = 500.;
        for (x, pressed) in [(x, true), (x - 200., false)] {
            ui.handle_input(InputEvent::PointerMove(Point::new(x, 300.)));
            ui.handle_input(InputEvent::PointerButton { button, pressed });
        }
        assert!((layout.shares[0].get() - 0.3).abs() < 0.01);
        // It never gets too small to be used, not even in a tiny window.
        layout.shares[0].set(0.);
        assert!(layout.places(r)[0].width() > 250.);
        for size in [0., 10., 100.] {
            let tiny = Rect::from_xywh(0., 0., size, size);
            assert!(layout.places(tiny).iter().all(|p| p.width() >= -GAP));
        }
    }
}
