//! An effect as cards and wires: where they are, not how they look.

use crate::look::{card, measure};
use astra::canvas::{Scene, Selection, SpatialIndex};
use astra::{Point, Rect, Size};
use std::collections::{HashMap, HashSet};
use vfx_model::{Carries, Effect, Kind, Link, Node, NodeId, Target};

/// A pin on a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub key: &'static str,
    pub label: &'static str,
    pub carries: Carries,
}
/// One pin of one card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinAt {
    pub card: usize,
    pub row: usize,
    /// At the left, where wires end.
    pub input: bool,
}
/// A node with its place.
#[derive(Debug, PartialEq)]
pub struct Card {
    pub id: NodeId,
    pub kind: Kind,
    pub name: String,
    pub off: bool,
    pub rect: Rect,
    /// The inputs of the kind, then the numbers that something drives.
    pub inputs: Vec<Pin>,
    pub outputs: Vec<Pin>,
}
impl Card {
    fn new(node: &Node, effect: &Effect) -> Self {
        let kind = node.kind();
        let mut inputs = inputs(kind);
        let driven = kind.properties().iter();
        let driven = driven.filter(|p| effect.links_to(node.id(), p.key).next().is_some());
        inputs.extend(driven.map(|p| Pin {
            key: p.key,
            label: p.label,
            carries: Carries::Number,
        }));
        let outputs = outputs(kind);
        let size = if kind == Kind::Note {
            let number = |key| node.number(key).unwrap_or_default();
            Size::new(number("width"), number("height"))
        } else {
            size(&node.name, &inputs, &outputs)
        };
        Self {
            id: node.id(),
            kind,
            name: node.name.clone(),
            off: node.off,
            rect: Rect::from_xywh(node.at[0], node.at[1], size.width, size.height),
            inputs,
            outputs,
        }
    }
    /// Where it can be taken hold of. What lies in a note has to stay in reach.
    pub fn grip(&self) -> Rect {
        let r = self.rect;
        if self.kind == Kind::Note {
            Rect::from_xywh(r.x(), r.y(), r.width(), card::BAR)
        } else {
            r
        }
    }
    pub fn key(&self) -> u64 {
        u64::from(self.id.0)
    }
    /// The middle of a pin on the card shown at `r` and zoom `z`.
    pub fn pin(&self, r: Rect, z: f32, row: usize, input: bool) -> Point {
        let x = if input {
            r.x() + card::PIN * z
        } else {
            r.max.x - card::PIN * z
        };
        Point::new(x, r.y() + (card::FIRST + row as f32 * card::ROW) * z)
    }
    /// The middle of the switch, for kinds that have one. A scene is always there, and
    /// colours do nothing on their own.
    pub fn switch(&self, r: Rect, z: f32) -> Option<Point> {
        let has = !matches!(self.kind, Kind::Scene | Kind::Gradient | Kind::Note);
        has.then(|| Point::new(r.max.x - card::SIDE * z, r.y() + card::TITLE * z))
    }
}
/// A link between two cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    pub link: Link,
    pub from: PinAt,
    pub to: PinAt,
    pub carries: Carries,
}

/// All cards and wires.
pub struct Board {
    pub cards: Vec<Card>,
    pub wires: Vec<Wire>,
    index: SpatialIndex,
}
impl Scene for Board {
    fn index(&self) -> &SpatialIndex {
        &self.index
    }
}

fn inputs(kind: Kind) -> Vec<Pin> {
    let pins = kind.inputs().iter();
    pins.map(|i| Pin {
        key: i.key,
        label: i.label,
        carries: i.carries,
    })
    .collect()
}
fn outputs(kind: Kind) -> Vec<Pin> {
    let pins = kind.outputs().iter();
    pins.map(|o| Pin {
        key: o.key,
        label: o.label,
        carries: o.carries,
    })
    .collect()
}

fn size(name: &str, inputs: &[Pin], outputs: &[Pin]) -> Size {
    let longest = |pins: &[Pin]| {
        let widths = pins.iter().map(|p| measure(p.label, false).width);
        widths.fold(0., f32::max)
    };
    let title = card::NAME + measure(name, true).width + card::REST;
    let rows = longest(inputs) + longest(outputs) + 3. * card::LABEL;
    let count = inputs.len().max(outputs.len()).max(1);
    Size::new(
        title.max(rows).ceil(),
        card::FIRST + (count - 1) as f32 * card::ROW + card::END,
    )
}
/// The size of the card of a new node.
pub fn new_size(kind: Kind) -> Size {
    if kind == Kind::Note {
        return Size::new(320., 220.);
    }
    size(kind.name(), &inputs(kind), &outputs(kind))
}

impl Board {
    pub fn new(effect: &Effect) -> Self {
        let cards = effect.nodes().iter().map(|n| Card::new(n, effect));
        let mut cards: Vec<_> = cards.collect();
        // Notes lie below everything, so that they are hit last.
        cards.sort_by_key(|c| c.kind != Kind::Note);
        let place: HashMap<_, _> = cards.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
        let at = |(id, key): (NodeId, &str), input: bool| {
            let card = place[&id];
            let pins = if input {
                &cards[card].inputs
            } else {
                &cards[card].outputs
            };
            let row = pins.iter().position(|p| p.key == key);
            let row = row.expect("links end at pins that cards have");
            let carries = pins[row].carries;
            (PinAt { card, row, input }, carries)
        };
        let wires = effect.links().iter().map(|&link| {
            let (from, carries) = at(link.from, false);
            Wire {
                link,
                from,
                to: at(link.to, true).0,
                carries,
            }
        });
        Self {
            wires: wires.collect(),
            index: SpatialIndex::new(cards.iter().map(|c| (c.key(), c.grip()))),
            cards,
        }
    }
    pub fn info(&self, at: PinAt) -> Pin {
        let card = &self.cards[at.card];
        if at.input {
            card.inputs[at.row]
        } else {
            card.outputs[at.row]
        }
    }
    pub fn card(&self, key: u64) -> Option<&Card> {
        self.cards.iter().find(|c| c.key() == key)
    }
    /// The ends of a wire between two pins that fit, whichever was first.
    pub fn pair(&self, a: PinAt, b: PinAt) -> Option<(End, End)> {
        let fit =
            a.input != b.input && a.card != b.card && self.info(a).carries == self.info(b).carries;
        let (from, to) = if a.input { (b, a) } else { (a, b) };
        fit.then(|| (self.end(from), self.end(to)))
    }
    /// Places for these cards, or for all without any: everything at the right of what leads
    /// to it, and near it in height. Notes stay.
    pub fn tidy(&self, only: &Selection) -> Vec<(NodeId, [f32; 2])> {
        let cards = self.cards.iter().enumerate();
        let cards = cards
            .filter(|(_, c)| c.kind != Kind::Note && (only.len() < 2 || only.contains(&c.key())));
        let cards: Vec<_> = cards.map(|(i, _)| i).collect();
        let Some(area) = cards
            .iter()
            .map(|i| self.cards[*i].rect)
            .reduce(Rect::union)
        else {
            return vec![];
        };
        let inside: HashSet<_> = cards.iter().copied().collect();
        let mut wires: Vec<_> = self
            .wires
            .iter()
            .map(|w| (w.from.card, w.to.card))
            .collect();
        wires.retain(|(a, b)| inside.contains(a) && inside.contains(b));
        // How many wires are between a card and the last one, counted from the right.
        let mut far: HashMap<usize, usize> = cards.iter().map(|i| (*i, 0)).collect();
        for _ in 0..cards.len() {
            let mut moved = false;
            for (from, to) in &wires {
                let least = far[to] + 1;
                if far[from] < least {
                    far.insert(*from, least);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        let count = far.values().max().map_or(0, |m| m + 1);
        let mut columns = vec![vec![]; count];
        for i in &cards {
            columns[count - 1 - far[i]].push(*i);
        }
        // The columns at the right decide the order of those at the left.
        let mut middle: HashMap<usize, f32> = HashMap::new();
        for column in columns.iter_mut().rev() {
            let place = |i: usize| {
                let next = wires
                    .iter()
                    .filter(|w| w.0 == i)
                    .filter_map(|w| middle.get(&w.1));
                let (sum, count) = next.fold((0., 0_u8), |(s, n), y| (s + y, n.saturating_add(1)));
                if count == 0 {
                    self.cards[i].rect.center().y - area.center().y
                } else {
                    sum / f32::from(count)
                }
            };
            let mut order: Vec<_> = column.iter().map(|i| (place(*i), *i)).collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            let height = |i: usize| self.cards[i].rect.height();
            let whole = order
                .iter()
                .map(|(_, i)| height(*i) + GAP.height)
                .sum::<f32>();
            let wanted = order.iter().map(|(y, _)| y).sum::<f32>() / order.len().max(1) as f32;
            let mut y = wanted - whole / 2.;
            *column = order.iter().map(|(_, i)| *i).collect();
            for i in column.iter() {
                middle.insert(*i, y + height(*i) / 2.);
                y += height(*i) + GAP.height;
            }
        }
        let mut places = vec![];
        let mut x = area.x();
        for column in &columns {
            let wide = column.iter().map(|i| self.cards[*i].rect.width());
            for i in column {
                let c = &self.cards[*i];
                let y = area.center().y + middle[i] - c.rect.height() / 2.;
                places.push((c.id, [x.round(), y.round()]));
            }
            x += wide.fold(0., f32::max) + GAP.width;
        }
        places
    }
    pub fn end(&self, at: PinAt) -> End {
        (self.cards[at.card].id, self.info(at).key)
    }
}
/// Between two cards that are laid out.
const GAP: Size = Size::new(70., 26.);
/// A note and the cards that lie in it.
pub fn holds(board: &Board, note: NodeId) -> Selection {
    let Some(frame) = board.cards.iter().find(|c| c.id == note) else {
        return Selection::new();
    };
    let inside = |c: &&Card| c.id == note || frame.rect.contains(c.rect.center());
    board.cards.iter().filter(inside).map(Card::key).collect()
}
/// A node and the key of a pin.
pub type End = (NodeId, &'static str);

/// Where a wire that carries this can end on a node: its pins, then numbers it could drive.
pub fn targets(kind: Kind, carries: Carries) -> Vec<Target> {
    let inputs = kind.inputs().iter().map(|i| i.key);
    let keys = inputs.chain(kind.properties().iter().map(|p| p.key));
    keys.filter_map(|key| kind.target(key))
        .filter(|t| t.carries() == carries)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_model::examples::EXAMPLES;

    #[test]
    fn every_link_has_a_wire() {
        for example in EXAMPLES {
            let effect = (example.effect)();
            let board = Board::new(&effect);
            for (wire, link) in board.wires.iter().zip(effect.links()) {
                assert_eq!(
                    (board.end(wire.from), board.end(wire.to)),
                    (link.from, link.to)
                );
                assert_eq!(wire.carries, board.info(wire.to).carries);
            }
            assert_eq!(board.wires.len(), effect.links().len());
        }
    }

    #[test]
    fn cards_of_examples_do_not_overlap() {
        for example in EXAMPLES {
            let board = Board::new(&(example.effect)());
            for (i, a) in board.cards.iter().enumerate() {
                for b in &board.cards[i + 1..] {
                    let apart = !a.rect.overlaps(b.rect);
                    assert!(apart, "{}: {} and {}", example.name, a.name, b.name);
                }
            }
        }
    }

    #[test]
    fn numbers_can_be_driven_on_every_node_that_has_some() {
        let keys = |kind| {
            let all = targets(kind, Carries::Number);
            all.iter().map(Target::key).collect::<Vec<_>>()
        };
        assert_eq!(keys(Kind::Drag), ["strength"]);
        assert!(keys(Kind::Gradient).is_empty());
        assert!(!keys(Kind::Shape).contains(&"form"));
    }
}
