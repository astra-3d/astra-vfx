//! Every kind of node with what it does, to click or to drag into the graph.

use crate::document::{Document, Edit};
use crate::look::{self, IconText};
use astra::layout::{Align, Extent, SizeHint};
use astra::reactive::signal;
use astra::ui::{Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget};
use astra::widgets::{Dynamic, Flex, Label, ScrollArea, TextCache, TextField};
use astra::{CursorIcon, Insets, NamedKey, Point, PointerButton, Rect};
use vfx_model::Kind;

pub fn library(document: Document) -> Element {
    let search = signal(String::new());
    let field = TextField::new(search)
        .placeholder("Search nodes")
        .named("Search nodes");
    let field = Flex::column()
        .padding(Insets::symmetric(14., 8.))
        .cross_align(Align::Fill)
        .with([field.into()]);
    let list = Dynamic::new(
        move || found(&search.get()),
        move |kinds| {
            let mut rows: Vec<Element> = vec![];
            let mut group = "";
            for &kind in kinds {
                if kind.group() != group {
                    group = kind.group();
                    let name = Flex::row()
                        .padding(Insets::symmetric(14., 6.))
                        .with([Label::new(group).into()]);
                    rows.push(name);
                }
                rows.push(Element::new(Entry {
                    document,
                    kind,
                    icon: IconText::default(),
                    texts: Default::default(),
                    held: None,
                }));
            }
            if rows.is_empty() {
                let none = Label::new("No node is called like this or does this.");
                let none = Flex::row()
                    .padding(Insets::symmetric(14., 6.))
                    .with([none.into()]);
                rows.push(none);
            }
            Flex::column().cross_align(Align::Fill).with(rows)
        },
    );
    let list = Flex::column()
        .cross_align(Align::Fill)
        .with([field, list.into()]);
    ScrollArea::new().auto_hide().with(list)
}
/// Kinds whose name, group or description has every word.
fn found(search: &str) -> Vec<Kind> {
    let search = search.to_lowercase();
    let fits = |kind: &&Kind| {
        let text = format!("{} {} {}", kind.name(), kind.group(), kind.about()).to_lowercase();
        search.split_whitespace().all(|word| text.contains(word))
    };
    Kind::ALL.iter().filter(fits).copied().collect()
}

struct Entry {
    document: Document,
    kind: Kind,
    icon: IconText,
    texts: [TextCache; 2],
    /// Where it was pressed, and whether it has been dragged away since.
    held: Option<(Point, bool)>,
}
impl Entry {
    fn add(&self, at: Point) {
        self.document.apply(Edit::Add {
            kind: self.kind,
            at,
            wire: None,
        });
    }
    /// A little further each time, so that several clicks do not hide each other.
    fn click(&self) {
        let at = self.document.free_place(self.kind);
        self.add(at);
    }
}
impl Widget for Entry {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::fixed(30.))
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        if cx.is_hovered() || cx.shows_focus() {
            let back = Rect::new(r.x() + 6., r.y() + 1., r.max.x - 6., r.max.y - 1.);
            cx.list().fill_rounded_rect(back, 4., look::CANVAS);
        }
        let (icon, color) = look::icon(self.kind);
        let middle = Point::new(r.x() + 28., r.center().y);
        self.icon.paint(cx, icon, middle, 19., color);
        let [name, about] = &mut self.texts;
        let name = name.get(cx.fonts(), self.kind.name(), &look::text(1.));
        let y = (r.center().y - name.size().height / 2.).round();
        cx.list()
            .text(Point::new(r.x() + 46., y), &name, look::TITLE);
        let x = r.x() + 140.;
        let room = (r.max.x - 14. - x).max(0.);
        let about = about.get_elided(cx.fonts(), self.kind.about(), &look::text(1.), room);
        cx.list().text(Point::new(x, y), &about, look::LABEL);
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        match event {
            Event::PointerDown {
                button: PointerButton::Primary,
                position,
                ..
            } => self.held = Some((*position, false)),
            Event::PointerMove { position } => match &mut self.held {
                Some((from, away)) => {
                    let by = *position - *from;
                    *away |= by.x.hypot(by.y) > 6.;
                    if *away {
                        cx.set_cursor(CursorIcon::Grabbing);
                    }
                }
                None => cx.set_cursor(CursorIcon::Pointer),
            },
            Event::PointerUp { position, .. } => {
                let Some((_, away)) = self.held.take() else {
                    return Propagation::Continue;
                };
                let view = self.document.view.get_untracked();
                if !away {
                    self.click();
                } else if let Some((area, camera)) = view.filter(|(a, _)| a.contains(*position)) {
                    self.add(camera.world(area, *position));
                }
                cx.set_cursor(CursorIcon::Default);
            }
            Event::WindowFocusLost => self.held = None,
            Event::Key(k) if k.pressed && !k.repeat && k.key.is(NamedKey::Enter) => self.click(),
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
        Some(format!("Add {}", self.kind.name()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use crate::window::{LIBRARY, root};
    use astra::Size;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;

    #[test]
    fn words_find_kinds() {
        assert_eq!(found("").len(), Kind::ALL.len());
        assert_eq!(found("thunder"), [Kind::Lightning]);
        assert!(found("smoke fire").contains(&Kind::Gas));
        assert!(found("nothing like this").is_empty());
    }

    #[test]
    fn a_node_is_clicked_or_dragged_into_the_graph() {
        let document = Document::new(crate::bars::empty(), None);
        document.layout.tab.set(LIBRARY);
        let mut ui = Ui::with_theme(fonts(), theme(), root(document));
        ui.set_size(Size::new(1200., 900.));
        for i in 0..4 {
            ui.frame(Duration::from_millis(i * 16));
        }
        let tree = ui.access_tree();
        let shape = tree.nodes.iter();
        let mut shape = shape.filter(|n| n.label.as_deref() == Some("Add Shape"));
        let from = shape.next().unwrap().rect.center();
        let (graph, _) = document.view.get_untracked().unwrap();
        let to = Point::new(graph.x() + 100., graph.y() + 80.);
        let button = PointerButton::Primary;
        for to in [from, from, to] {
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
        }
        document.board.with(|b| {
            assert_eq!(b.cards.len(), 3);
            assert!(!b.cards[0].rect.overlaps(b.cards[1].rect));
            assert!(b.cards[2].rect.x() < b.cards[0].rect.x());
        });
    }
}
