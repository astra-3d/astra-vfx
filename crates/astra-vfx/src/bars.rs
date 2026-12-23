//! The menus on top and the line at the bottom.

use crate::document::{Document, Edit};
use crate::export;
use crate::files;
use crate::look::{self, IconText};
use crate::view::{Side, picture};
use crate::window::{LIBRARY, PROFILER, Pane, copy, cut, paste};
use astra::layout::{Extent, SizeHint};
use astra::reactive::untrack;
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::{Dialog, Dropdown, MenuEntry, TextCache, TitleBar};
use astra::{NamedKey, Point, PointerButton, Rect, WindowAction};
use vfx_model::Effect;
use vfx_model::examples::EXAMPLES;

/// Where the menus begin, after the name of the program.
const MENUS: f32 = 122.;

/// A new effect.
pub fn empty() -> Effect {
    Effect::new("Untitled")
}

/// `Ctrl` or `⌘` with a key, as the platform writes it.
fn keys(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl {}", key.replace('⇧', "Shift "))
    }
}
fn item(title: &str, act: impl FnMut(&mut EventCx<'_>) + 'static) -> MenuEntry {
    MenuEntry::item(title, None, act)
}

type Build = fn(Document) -> Vec<MenuEntry>;
const ALL: [(&str, Build); 6] = [
    ("File", file),
    ("Edit", edit),
    ("Playback", playback),
    ("Examples", examples),
    ("View", view),
    ("Help", help),
];

pub fn title_bar(document: Document) -> Element {
    let bar = Bar {
        document,
        icon: IconText::default(),
        texts: Default::default(),
    };
    let menus = ALL.map(|(name, build)| {
        Element::new(Head {
            document,
            name,
            build,
            text: TextCache::default(),
        })
    });
    TitleBar::new().with([Element::new(bar).children(menus)])
}
/// The name of the program, its menus, and the name of the effect in the middle.
struct Bar {
    document: Document,
    icon: IconText,
    texts: [TextCache; 2],
}
impl Widget for Bar {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(28.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        let mut x = r.x() + MENUS;
        for i in 0..cx.child_count() {
            let wide = cx.child_hints()[i].preferred().width;
            cx.place_child(i, Rect::from_xywh(x, r.center().y - 12., wide, 24.));
            x += wide;
        }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        let at = Point::new(r.x() + 16., r.center().y);
        self.icon.paint(cx, look::LOGO, at, 19., look::SELECTED);
        let [brand, title] = &mut self.texts;
        let brand = brand.get(cx.fonts(), "Astra VFX", &look::title(1.));
        let y = |height: f32| (r.center().y - height / 2.).round();
        let corner = Point::new(r.x() + 32., y(brand.size().height));
        cx.list().text(corner, &brand, look::TITLE);
        let dot = if self.document.is_changed() {
            "  •"
        } else {
            ""
        };
        let name = format!("{}{dot}", self.document.title());
        let menus: f32 = ALL.iter().map(|(name, _)| head_width(name)).sum();
        let left = r.x() + MENUS + menus + 16.;
        let room = (r.max.x - left).max(0.);
        let name = title.get_elided(cx.fonts(), &name, &look::text(1.), room);
        let size = name.size();
        let x = (r.center().x - size.width / 2.).max(left).round();
        if room > 40. {
            cx.list()
                .text(Point::new(x, y(size.height)), &name, look::LABEL);
        }
    }
}
fn head_width(name: &str) -> f32 {
    look::measure(name, false).width.ceil() + 18.
}
struct Head {
    document: Document,
    name: &'static str,
    build: Build,
    text: TextCache,
}
impl Head {
    fn open(&self, cx: &mut EventCx<'_>) {
        let entries = untrack(|| (self.build)(self.document));
        let r = cx.rect();
        Dropdown::new(entries).open_at(cx, r);
    }
}
impl Widget for Head {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        let wide = head_width(self.name);
        SizeHint::new(Extent::fixed(wide), Extent::fixed(24.))
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        let near = cx.is_hovered() || cx.shows_focus();
        if near {
            cx.list().fill_rounded_rect(r, 4., look::CANVAS);
        }
        let text = self.text.get(cx.fonts(), self.name, &look::text(1.));
        let y = (r.center().y - text.size().height / 2.).round();
        let ink = if near { look::TITLE } else { look::LABEL };
        cx.list().text(Point::new(r.x() + 9., y), &text, ink);
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        match event {
            Event::PointerDown {
                button: PointerButton::Primary,
                ..
            } => self.open(cx),
            Event::Key(k)
                if k.pressed && (k.key.is(NamedKey::Enter) || k.key.is(NamedKey::ArrowDown)) =>
            {
                self.open(cx);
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

fn file(d: Document) -> Vec<MenuEntry> {
    let recent = d.keeper().map(|k| k.recent()).unwrap_or_default();
    let none = recent.is_empty();
    let recent = recent.into_iter().map(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let folder = path.parent().map(|p| p.display().to_string());
        let entry = item(&name, {
            let path = path.clone();
            move |cx| files::open_recent(cx, d, path.clone())
        });
        entry.detail(folder.unwrap_or_default())
    });
    vec![
        item("New", move |cx| files::start(cx, d, empty)).shortcut(keys("N")),
        item("Open…", move |cx| files::open(cx, d)).shortcut(keys("O")),
        MenuEntry::submenu("Open recent", None, recent.collect()).disabled(none),
        MenuEntry::separator(),
        item("Save", move |cx| {
            files::save(cx, d);
        })
        .shortcut(keys("S")),
        item("Save as…", move |cx| {
            files::save_as(cx, d);
        })
        .shortcut(keys("⇧S")),
        item("Save a picture of the 3D view…", move |cx| picture(cx, d)),
        item("Export a picture sheet…", move |cx| {
            export::ask_for_sheet(cx, d, None);
        }),
        item("Export smoke as OpenVDB…", move |cx| {
            export::ask_for_volumes(cx, d, None);
        }),
        MenuEntry::separator(),
        item("Quit", move |cx| {
            files::before_leaving(cx, d, |cx| cx.window_action(WindowAction::Close));
        }),
    ]
}
fn edit(d: Document) -> Vec<MenuEntry> {
    let [undo, redo] = d.can();
    let none = d.selection.with(|s| s.is_empty());
    vec![
        item("Undo", move |_| d.apply(Edit::Undo))
            .shortcut(keys("Z"))
            .disabled(!undo),
        item("Redo", move |_| d.apply(Edit::Redo))
            .shortcut(keys("⇧Z"))
            .disabled(!redo),
        MenuEntry::separator(),
    ]
    .into_iter()
    .chain(nodes(d, none))
    .chain([
        MenuEntry::separator(),
        item("Select all", move |_| d.select_all()).shortcut(keys("A")),
        item("Tidy up", move |_| {
            d.apply(Edit::Tidy(d.selection.get_untracked()));
        })
        .shortcut(keys("L")),
        item("Add a note", move |_| {
            d.apply(Edit::Note(d.selection.get_untracked(), d.center()));
        })
        .shortcut("C"),
    ])
    .collect()
}
/// What can be done with the selected nodes, also in the graph.
pub fn nodes(d: Document, none: bool) -> Vec<MenuEntry> {
    vec![
        item("Cut", move |cx| cut(cx, d))
            .shortcut(keys("X"))
            .disabled(none),
        item("Copy", move |cx| copy(cx, d))
            .shortcut(keys("C"))
            .disabled(none),
        item("Paste", move |cx| paste(cx, d)).shortcut(keys("V")),
        item("Duplicate", move |_| d.duplicate())
            .shortcut(keys("D"))
            .disabled(none),
        item("Turn on or off", move |_| {
            d.switch(&d.selection.get_untracked());
        })
        .disabled(none),
        item("Delete", move |_| {
            d.apply(Edit::Delete(d.selection.get_untracked()));
        })
        .shortcut("Del")
        .disabled(none),
    ]
}
fn playback(d: Document) -> Vec<MenuEntry> {
    let p = d.player;
    let speeds = SPEEDS.map(|(name, speed)| {
        item(name, move |_| p.speed.set(speed)).selected(p.speed.get() == speed)
    });
    vec![
        item("Play or pause", move |_| p.toggle()).shortcut("Space"),
        item("From the beginning", move |_| p.restart()),
        item("One step back", move |_| p.nudge(-1)).shortcut(","),
        item("One step on", move |_| p.nudge(1)).shortcut("."),
        MenuEntry::separator(),
        item("Start over at the end", move |_| {
            p.looping.update(|l| *l = !*l);
        })
        .shortcut("L")
        .selected(p.looping.get()),
        MenuEntry::submenu("Speed", None, speeds.into()),
    ]
}
pub const SPEEDS: [(&str, f32); 5] = [
    ("0.1 ×", 0.1),
    ("0.25 ×", 0.25),
    ("0.5 ×", 0.5),
    ("1 ×", 1.),
    ("2 ×", 2.),
];
fn examples(d: Document) -> Vec<MenuEntry> {
    let all = EXAMPLES.iter();
    all.map(|e| item(e.name, move |cx| files::start(cx, d, e.effect)))
        .collect()
}
fn view(d: Document) -> Vec<MenuEntry> {
    let l = d.layout;
    let sides = Side::ALL.map(|side| item(side.name(), move |_| d.look_from(side)));
    vec![
        item("Show the whole effect", move |_| d.see_all()),
        MenuEntry::submenu("Look from", None, sides.into()),
        item("Floor", move |_| l.floor.update(|v| *v = !*v)).selected(l.floor.get()),
        item("Outlines of shapes", move |_| {
            l.outlines.update(|v| *v = !*v);
        })
        .selected(l.outlines.get()),
        MenuEntry::separator(),
        item("Show the whole graph", move |_| d.camera.set(None)),
        item("Show what is selected", move |_| d.focus()),
        MenuEntry::separator(),
        item("Timeline", move |_| l.timeline.update(|v| *v = !*v)).selected(l.timeline.get()),
        item("Profiler", move |_| {
            l.full.set(None);
            l.timeline.set(true);
            l.lower.set(PROFILER);
        }),
        item("Settings", move |_| l.details.update(|v| *v = !*v)).selected(l.details.get()),
        item("Library", move |_| {
            l.full.set(None);
            l.details.set(true);
            l.tab.set(LIBRARY);
        }),
        item("Only the 3D view", move |_| l.full.set(Some(Pane::View))),
        item("Arrange as at first", move |_| l.reset()),
    ]
}
fn help(_: Document) -> Vec<MenuEntry> {
    let k = keys("");
    let shortcuts = format!(
        "Space:  play or pause\n\
         Comma, full stop:  one step back or on\n\
         L:  start over at the end\n\
         {k}Z, {k}D, {k}L:  undo, duplicate, tidy up\n\n\
         In the 3D view\n\
         Drag, Shift-drag, wheel:  turn, move, zoom\n\
         Click:  select a shape\n\
         W, E, R:  move, turn or size what is selected\n\
         F:  show everything\n\n\
         In the graph\n\
         Right-click or Tab:  add a node\n\
         Drag from a pin:  draw a wire\n\
         Right-click a wire:  remove it\n\
         C:  put a note around the selection\n\
         Double-click or F2:  rename\n\n\
         On a curve\n\
         Click, double-click a point:  add, remove\n\
         Alt-drag a handle:  bend only one side"
    );
    vec![
        item("Shortcuts", move |cx| {
            Dialog::message(cx, "Shortcuts", &shortcuts);
        }),
        item("About Astra VFX", |cx| {
            let version = env!("CARGO_PKG_VERSION");
            let text = format!(
                "Version {version}\nLiquid, smoke, fire, lightning and particles for games and film."
            );
            Dialog::message(cx, "Astra VFX", &text);
        }),
    ]
}

/// What the keys do or what just happened at the left, and facts about the effect at the
/// right.
pub fn status(document: Document) -> Element {
    Element::new(Status {
        document,
        texts: Default::default(),
    })
}
struct Status {
    document: Document,
    texts: [TextCache; 14],
}
const HINTS: [(&str, &str); 6] = [
    ("Space", "Play"),
    ("Drag", "Turn, select"),
    ("Wheel", "Zoom"),
    ("Middle drag", "Move"),
    ("Right-click", "Add node"),
    ("C", "Note"),
];
impl Widget for Status {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(26.))
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        let style = look::text(0.92);
        let [facts, texts @ ..] = &mut self.texts;
        let half = r.width() * 0.6;
        let facts = facts.get_elided(cx.fonts(), &self.document.status(), &style, half);
        let y = |height: f32| (r.center().y - height / 2.).round();
        let start = r.max.x - 12. - facts.size().width;
        let corner = Point::new(start.round(), y(facts.size().height));
        cx.list().text(corner, &facts, look::LABEL);
        let mut x = r.x() + 12.;
        let job = self.document.job.get();
        if job.is_some() {
            cx.request_animation();
        }
        if let Some(note) = job.map(|j| j.says()).or_else(|| self.document.note()) {
            let room = (start - 20. - x).max(0.);
            let note = texts[0].get_elided(cx.fonts(), &note, &style, room);
            let corner = Point::new(x, y(note.size().height));
            cx.list().text(corner, &note, look::TITLE);
            return;
        }
        for (pair, (key, does)) in texts.chunks_mut(2).zip(HINTS) {
            let [first, second] = pair else { return };
            let key = first.get(cx.fonts(), key, &style);
            let does = second.get(cx.fonts(), does, &style);
            let end = x + key.size().width + does.size().width + 6.;
            if end > start - 20. {
                return;
            }
            let y = y(key.size().height);
            cx.list().text(Point::new(x.round(), y), &key, look::LABEL);
            let next = x + key.size().width + 6.;
            cx.list()
                .text(Point::new(next.round(), y), &does, look::WIRE);
            x = end + 18.;
        }
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        if !matches!(event, Event::AnimationFrame { .. }) {
            return Propagation::Continue;
        }
        if export::look(self.document) {
            cx.request_animation();
        }
        cx.request_paint();
        Propagation::Stop
    }
    fn label(&self) -> Option<String> {
        Some(untrack(|| {
            let note = self.document.note();
            note.unwrap_or_else(|| self.document.status())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_can_be_opened() {
        let d = Document::new((EXAMPLES[0].effect)(), None);
        for (name, build) in ALL {
            assert!(!build(d).is_empty(), "{name}");
        }
    }
}
