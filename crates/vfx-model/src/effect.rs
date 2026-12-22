//! The document: nodes and the links between them.

use crate::{Carries, Curve, Gradient, Holds, Kind, Property};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

/// The most nodes that an effect can have.
pub const MAX_NODES: usize = 4096;
/// The most links that an effect can have.
pub const MAX_LINKS: usize = 16_384;
/// The longest name of a node or an effect, in bytes.
const MAX_NAME: usize = 256;
/// The largest file, in bytes.
const MAX_FILE: usize = 16 << 20;
/// The version of the file format.
const FORMAT: u32 = 1;

/// A node of one effect. It stays the same when others come and go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeId(pub u32);

/// What a setting was set to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    /// For numbers.
    Number(f32),
    /// The name of a choice.
    Choice(String),
    /// For gradients.
    Gradient(Gradient),
    /// For curves.
    Curve(Curve),
}

/// A node.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    id: NodeId,
    kind: Kind,
    /// Its name, chosen by people.
    pub name: String,
    /// Where its card lies in the editor.
    pub at: [f32; 2],
    /// Whether the effect does without it for now.
    pub off: bool,
    settings: BTreeMap<&'static str, Value>,
    favorites: BTreeSet<&'static str>,
}
impl Node {
    /// The settings that somebody wants at hand.
    pub fn favorites(&self) -> &BTreeSet<&'static str> {
        &self.favorites
    }
    /// A curve. None if there is no such curve.
    pub fn curve(&self, key: &str) -> Option<Curve> {
        match self.settings.get(key) {
            Some(Value::Curve(c)) => Some(c.clone()),
            _ => self.kind.property(key)?.default_curve(),
        }
    }
    /// Its number in the effect.
    pub fn id(&self) -> NodeId {
        self.id
    }
    /// What it does.
    pub fn kind(&self) -> Kind {
        self.kind
    }
    /// The settings that differ from their defaults.
    pub fn settings(&self) -> &BTreeMap<&'static str, Value> {
        &self.settings
    }
    /// A number as it is set, before links drive it. None if there is no such number.
    pub fn number(&self, key: &str) -> Option<f32> {
        match (self.settings.get(key), self.kind.property(key)?.holds) {
            (Some(Value::Number(n)), _) => Some(*n),
            (_, Holds::Number { default, .. }) => Some(default),
            _ => None,
        }
    }
    /// The name that is chosen. None if there is no such choice.
    pub fn choice(&self, key: &str) -> Option<&str> {
        match (self.settings.get(key), self.kind.property(key)?.holds) {
            (Some(Value::Choice(name)), _) => Some(name),
            (_, Holds::Choice(names)) => Some(names[0]),
            _ => None,
        }
    }
    /// A gradient. None if there is no such gradient.
    pub fn gradient(&self, key: &str) -> Option<Gradient> {
        match self.settings.get(key) {
            Some(Value::Gradient(g)) => Some(g.clone()),
            _ => self.kind.property(key)?.default_gradient(),
        }
    }
}

/// A connection from an output to an input, or to a number that it drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    /// The node and the key of its output.
    pub from: (NodeId, &'static str),
    /// The node and the key of its input or number.
    pub to: (NodeId, &'static str),
}

/// Why something cannot be done to an effect.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EffectError {
    /// There is no such node.
    NoNode(NodeId),
    /// The kind has no such pin or setting.
    NoKey(Kind, String),
    /// The two pins carry different things.
    Mismatch(Carries, Carries),
    /// The link would lead back to where it came from.
    Circle,
    /// The link is there already, or in a file, a second one at a pin that takes one.
    Occupied(Kind, &'static str),
    /// The value does not fit the setting.
    BadValue(Kind, &'static str),
    /// Too many nodes or links, or a name that is too long.
    TooMuch(&'static str),
    /// The file is not a sound effect.
    BadFile(String),
}
impl fmt::Display for EffectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoNode(id) => write!(f, "there is no node {}", id.0),
            Self::NoKey(kind, key) => write!(f, "{} has no {key:?}", kind.name()),
            Self::Mismatch(from, to) => {
                let (from, to) = (from.name(), to.name());
                write!(
                    f,
                    "a pin that gives {from} does not fit one that takes {to}"
                )
            }
            Self::Circle => write!(f, "the link would close a circle"),
            Self::Occupied(kind, key) => write!(f, "{key:?} of {} is linked already", kind.name()),
            Self::BadValue(kind, key) => {
                write!(f, "the value of {key:?} does not fit {}", kind.name())
            }
            Self::TooMuch(what) => write!(f, "{what}"),
            Self::BadFile(why) => write!(f, "this is not a sound effect: {why}"),
        }
    }
}
impl std::error::Error for EffectError {}

/// A visual effect: a graph without circles.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    name: String,
    /// Decides everything that happens by chance.
    pub seed: u32,
    nodes: Vec<Node>,
    links: Vec<Link>,
}

impl Effect {
    /// An effect without nodes.
    pub fn new(name: &str) -> Self {
        Self {
            name: shortened(name),
            seed: 0,
            nodes: vec![],
            links: vec![],
        }
    }
    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Gives it another name, or as much of it as a file can hold.
    pub fn set_name(&mut self, name: &str) {
        self.name = shortened(name);
    }
    /// Its nodes. Later ones lie on top in the editor.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    /// Its links, in the order they were made.
    pub fn links(&self) -> &[Link] {
        &self.links
    }
    /// A node.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// A node, to rename it, move it or turn it off.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    fn known(&self, id: NodeId) -> Result<&Node, EffectError> {
        self.node(id).ok_or(EffectError::NoNode(id))
    }

    /// Adds a node with the defaults of its kind.
    ///
    /// # Errors
    ///
    /// If the effect is full.
    pub fn add(&mut self, kind: Kind, name: &str) -> Result<NodeId, EffectError> {
        let next = self
            .nodes
            .iter()
            .map(|n| n.id.0)
            .max()
            .map_or(Some(1), |m| m.checked_add(1));
        let id = next.filter(|_| self.nodes.len() < MAX_NODES);
        let id = NodeId(id.ok_or(EffectError::TooMuch("the effect has too many nodes"))?);
        self.nodes.push(Node {
            id,
            kind,
            name: shortened(name),
            at: [0.; 2],
            off: false,
            settings: BTreeMap::new(),
            favorites: BTreeSet::new(),
        });
        Ok(id)
    }
    /// Gives a node another name, or as much of it as a file can hold.
    ///
    /// # Errors
    ///
    /// If there is no such node.
    pub fn rename(&mut self, id: NodeId, name: &str) -> Result<(), EffectError> {
        let node = self.node_mut(id).ok_or(EffectError::NoNode(id))?;
        node.name = shortened(name);
        Ok(())
    }
    /// Keeps a setting at hand, or not any more.
    ///
    /// # Errors
    ///
    /// If there is no such setting.
    pub fn favor(&mut self, id: NodeId, key: &str, on: bool) -> Result<(), EffectError> {
        let node = self.node_mut(id).ok_or(EffectError::NoNode(id))?;
        let property = node.kind.property(key);
        let property = property.ok_or_else(|| EffectError::NoKey(node.kind, key.into()))?;
        if on {
            node.favorites.insert(property.key);
        } else {
            node.favorites.remove(property.key);
        }
        Ok(())
    }
    /// Some of its nodes as an effect of their own, with the links between them.
    #[must_use]
    pub fn part(&self, ids: &BTreeSet<NodeId>) -> Self {
        let nodes = self.nodes.iter().filter(|n| ids.contains(&n.id));
        let links = self.links.iter();
        let links = links.filter(|l| ids.contains(&l.from.0) && ids.contains(&l.to.0));
        Self {
            name: self.name.clone(),
            seed: self.seed,
            nodes: nodes.cloned().collect(),
            links: links.copied().collect(),
        }
    }
    /// Adds copies of all nodes of another effect with their links, and gives their numbers.
    ///
    /// # Errors
    ///
    /// If there is no room for them. Then some of them may be there already.
    pub fn paste(&mut self, other: &Self) -> Result<Vec<NodeId>, EffectError> {
        let mut ids = BTreeMap::new();
        for node in &other.nodes {
            let id = self.add(node.kind, &node.name)?;
            ids.insert(node.id, id);
            if let Some(new) = self.nodes.last_mut() {
                *new = Node { id, ..node.clone() };
            }
        }
        for link in &other.links {
            let end = |(id, key): (NodeId, &'static str)| (ids[&id], key);
            self.connect(end(link.from), end(link.to))?;
        }
        Ok(ids.into_values().collect())
    }
    /// Removes a node with its links. Nothing happens if it is not there.
    pub fn remove(&mut self, id: NodeId) {
        self.nodes.retain(|n| n.id != id);
        self.links.retain(|l| l.from.0 != id && l.to.0 != id);
    }

    /// Sets something on a node.
    ///
    /// # Errors
    ///
    /// If there is no such setting, or the value does not fit it.
    pub fn set(&mut self, id: NodeId, key: &str, value: Value) -> Result<(), EffectError> {
        let node = self.node_mut(id).ok_or(EffectError::NoNode(id))?;
        let kind = node.kind;
        let property = kind.property(key);
        let property = property.ok_or_else(|| EffectError::NoKey(kind, key.into()))?;
        if !fits(property, &value) {
            return Err(EffectError::BadValue(kind, property.key));
        }
        node.settings.insert(property.key, value);
        Ok(())
    }
    /// Gives a setting its default again.
    pub fn reset(&mut self, id: NodeId, key: &str) {
        if let Some(node) = self.node_mut(id) {
            node.settings.remove(key);
        }
    }

    /// Finds the pins of a link and checks everything about it but circles.
    fn link(&self, from: (NodeId, &str), to: (NodeId, &str)) -> Result<(Link, bool), EffectError> {
        let (a, b) = (self.known(from.0)?.kind, self.known(to.0)?.kind);
        let output = a.output(from.1);
        let output = output.ok_or_else(|| EffectError::NoKey(a, from.1.into()))?;
        let target = b.target(to.1);
        let target = target.ok_or_else(|| EffectError::NoKey(b, to.1.into()))?;
        if output.carries != target.carries() {
            return Err(EffectError::Mismatch(output.carries, target.carries()));
        }
        let link = Link {
            from: (from.0, output.key),
            to: (to.0, target.key()),
        };
        Ok((link, target.many()))
    }
    /// Connects an output with an input, or with a number to drive it. A link that was at an
    /// input for one makes room.
    ///
    /// # Errors
    ///
    /// If the pins do not exist or do not fit, the link is there already, or it would close a
    /// circle.
    pub fn connect(
        &mut self,
        from: (NodeId, &str),
        to: (NodeId, &str),
    ) -> Result<Link, EffectError> {
        let (link, many) = self.link(from, to)?;
        if self.links.contains(&link) {
            let kind = self.known(to.0)?.kind;
            return Err(EffectError::Occupied(kind, link.to.1));
        }
        if self.leads_to(link.to.0, link.from.0) {
            return Err(EffectError::Circle);
        }
        if !many {
            self.links.retain(|l| l.to != link.to);
        }
        if self.links.len() >= MAX_LINKS {
            return Err(EffectError::TooMuch("the effect has too many links"));
        }
        self.links.push(link);
        Ok(link)
    }
    /// Removes a link. Nothing happens if it is not there.
    pub fn disconnect(&mut self, link: Link) {
        self.links.retain(|l| *l != link);
    }
    /// What ends at an input or at a number, in the order it was connected.
    pub fn links_to(&self, id: NodeId, key: &str) -> impl Iterator<Item = &Link> {
        self.links
            .iter()
            .filter(move |l| l.to.0 == id && l.to.1 == key)
    }
    fn leads_to(&self, from: NodeId, to: NodeId) -> bool {
        let (mut seen, mut open) = (BTreeSet::from([from]), vec![from]);
        while let Some(id) = open.pop() {
            if id == to {
                return true;
            }
            for l in self.links.iter().filter(|l| l.from.0 == id) {
                if seen.insert(l.to.0) {
                    open.push(l.to.0);
                }
            }
        }
        false
    }

    /// The nodes in an order in which each comes after all that it needs. The same effect
    /// always gives the same order.
    pub fn order(&self) -> Vec<&Node> {
        self.sorted().expect("links never close a circle")
    }
    /// None if there is a circle.
    fn sorted(&self) -> Option<Vec<&Node>> {
        let place: HashMap<NodeId, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id, i))
            .collect();
        let mut waits = vec![0_usize; self.nodes.len()];
        let mut next = vec![vec![]; self.nodes.len()];
        for l in &self.links {
            let (a, b) = (place[&l.from.0], place[&l.to.0]);
            waits[b] += 1;
            next[a].push(b);
        }
        let mut ready: BTreeSet<usize> = (0..waits.len()).filter(|&i| waits[i] == 0).collect();
        let mut order = Vec::with_capacity(waits.len());
        while let Some(i) = ready.pop_first() {
            order.push(&self.nodes[i]);
            for &n in &next[i] {
                waits[n] -= 1;
                if waits[n] == 0 {
                    ready.insert(n);
                }
            }
        }
        (order.len() == self.nodes.len()).then_some(order)
    }

    /// The effect as the text of a file.
    pub fn to_json(&self) -> String {
        let nodes = self.nodes.iter().map(|n| RawNode {
            id: n.id,
            kind: n.kind,
            name: n.name.clone(),
            at: n.at,
            off: n.off,
            settings: n
                .settings
                .iter()
                .map(|(k, v)| ((*k).into(), v.clone()))
                .collect(),
            favorites: n.favorites.iter().map(|k| (*k).into()).collect(),
        });
        let end = |(id, key): (NodeId, &str)| (id, key.to_owned());
        let raw = RawEffect {
            format: FORMAT,
            name: self.name.clone(),
            seed: self.seed,
            nodes: nodes.collect(),
            links: self
                .links
                .iter()
                .map(|l| (end(l.from), end(l.to)))
                .collect(),
        };
        let mut text = serde_json::to_string_pretty(&raw).expect("an effect can be written");
        text.push('\n');
        text
    }
    /// Reads the text of a file. Files can come from anyone, so everything is checked.
    ///
    /// # Errors
    ///
    /// A sentence about the first thing that is wrong.
    pub fn from_json(text: &str) -> Result<Self, EffectError> {
        let bad = |why: String| EffectError::BadFile(why);
        if text.len() > MAX_FILE {
            return Err(EffectError::TooMuch("the file is too large"));
        }
        // The number first, so that a newer file is not called broken.
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        let read: Format = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
        if read.format != FORMAT {
            let format = read.format;
            return Err(bad(format!(
                "it has format {format}, and this version reads {FORMAT}"
            )));
        }
        let raw: RawEffect = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
        if raw.nodes.len() > MAX_NODES || raw.links.len() > MAX_LINKS {
            return Err(EffectError::TooMuch(
                "the effect has too many nodes or links",
            ));
        }
        if raw.name.len() > MAX_NAME || raw.nodes.iter().any(|n| n.name.len() > MAX_NAME) {
            return Err(EffectError::TooMuch("a name is too long"));
        }
        let mut effect = Self::new(&raw.name);
        effect.seed = raw.seed;
        let mut ids = BTreeSet::new();
        for n in raw.nodes {
            if !ids.insert(n.id) {
                return Err(bad(format!("there are two nodes {}", n.id.0)));
            }
            if !n.at.iter().all(|v| v.is_finite() && v.abs() <= 1e6) {
                return Err(bad(format!("node {} lies nowhere", n.id.0)));
            }
            effect.nodes.push(Node {
                id: n.id,
                kind: n.kind,
                name: n.name,
                at: n.at,
                off: n.off,
                settings: BTreeMap::new(),
                favorites: BTreeSet::new(),
            });
            for (key, value) in n.settings {
                effect.set(n.id, &key, value)?;
            }
            for key in n.favorites {
                effect.favor(n.id, &key, true)?;
            }
        }
        let (mut there, mut taken) = (BTreeSet::new(), BTreeSet::new());
        for (from, to) in &raw.links {
            let (link, many) = effect.link((from.0, &from.1), (to.0, &to.1))?;
            if !there.insert((link.from, link.to)) || !(taken.insert(link.to) || many) {
                let kind = effect.known(link.to.0)?.kind;
                return Err(EffectError::Occupied(kind, link.to.1));
            }
            effect.links.push(link);
        }
        if effect.sorted().is_none() {
            return Err(EffectError::Circle);
        }
        Ok(effect)
    }
}

fn fits(property: &Property, value: &Value) -> bool {
    match (property.holds, value) {
        // Not a number is in no range.
        (Holds::Number { range, .. }, Value::Number(n)) => (range.0..=range.1).contains(n),
        (Holds::Choice(names), Value::Choice(name)) => names.contains(&name.as_str()),
        (Holds::Gradient(..), Value::Gradient(_)) | (Holds::Curve(_), Value::Curve(_)) => true,
        _ => false,
    }
}

fn shortened(name: &str) -> String {
    let mut end = name.len().min(MAX_NAME);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].into()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEffect {
    format: u32,
    name: String,
    #[serde(default)]
    seed: u32,
    #[serde(default)]
    nodes: Vec<RawNode>,
    #[serde(default)]
    links: Vec<((NodeId, String), (NodeId, String))>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNode {
    id: NodeId,
    kind: Kind,
    name: String,
    #[serde(default)]
    at: [f32; 2],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    off: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    settings: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    favorites: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two(a: Kind, b: Kind) -> (Effect, NodeId, NodeId) {
        let mut e = Effect::new("Test");
        let (a, b) = (e.add(a, "A").unwrap(), e.add(b, "B").unwrap());
        (e, a, b)
    }

    #[test]
    fn copies_bring_everything_but_links_to_others() {
        let (mut e, shape, source) = two(Kind::Shape, Kind::Source);
        let sparks = e.add(Kind::Particles, "Sparks").unwrap();
        e.connect((shape, "shape"), (source, "shapes")).unwrap();
        e.connect((source, "source"), (sparks, "sources")).unwrap();
        e.set(source, "speed", Value::Number(3.)).unwrap();
        e.favor(source, "speed", true).unwrap();
        let bell = Value::Curve(crate::Preset::Bell.curve());
        e.set(sparks, "size_over_life", bell).unwrap();
        assert!(e.favor(source, "nothing", true).is_err());
        let part = e.part(&BTreeSet::from([source, sparks]));
        // On its way it is a text, which anybody can have changed.
        let part = Effect::from_json(&part.to_json()).unwrap();
        assert_eq!((part.nodes().len(), part.links().len()), (2, 1));
        let new = e.paste(&part).unwrap();
        assert_eq!((e.nodes().len(), e.links().len()), (5, 3));
        let copy = e.node(new[0]).unwrap();
        assert_eq!(copy.number("speed"), Some(3.));
        assert!(copy.favorites().contains("speed"));
        assert!(e.links_to(new[0], "shapes").next().is_none());
        assert_eq!(Effect::from_json(&e.to_json()).unwrap(), e);
    }

    #[test]
    fn inputs_take_one_link_or_many() {
        let (mut e, push, gas) = two(Kind::Push, Kind::Gas);
        let drag = e.add(Kind::Drag, "Drag").unwrap();
        e.connect((push, "force"), (gas, "forces")).unwrap();
        e.connect((drag, "force"), (gas, "forces")).unwrap();
        assert_eq!(e.links_to(gas, "forces").count(), 2);
        let again = e.connect((push, "force"), (gas, "forces"));
        assert_eq!(again, Err(EffectError::Occupied(Kind::Gas, "forces")));

        let [red, blue] = ["Red", "Blue"].map(|n| e.add(Kind::Gradient, n).unwrap());
        e.connect((red, "color"), (gas, "smoke")).unwrap();
        e.connect((blue, "color"), (gas, "smoke")).unwrap();
        let there: Vec<_> = e.links_to(gas, "smoke").map(|l| l.from.0).collect();
        assert_eq!(there, [blue], "the new link takes the place of the old one");
    }

    #[test]
    fn links_have_to_fit() {
        let (mut e, shape, gas) = two(Kind::Shape, Kind::Gas);
        let forces = e.connect((shape, "shape"), (gas, "forces"));
        assert_eq!(
            forces,
            Err(EffectError::Mismatch(Carries::Shape, Carries::Force))
        );
        let nothing = e.connect((shape, "shape"), (gas, "nothing"));
        assert_eq!(
            nothing,
            Err(EffectError::NoKey(Kind::Gas, "nothing".into()))
        );
        // A choice cannot be driven.
        let (mut e, wave, shape) = two(Kind::Wave, Kind::Shape);
        assert!(e.connect((wave, "number"), (shape, "form")).is_err());
        assert!(e.connect((wave, "number"), (shape, "width")).is_ok());
    }

    #[test]
    fn circles_are_refused() {
        let (mut e, source, sparks) = two(Kind::Source, Kind::Particles);
        e.connect((source, "source"), (sparks, "sources")).unwrap();
        let back = e.connect((sparks, "points"), (source, "points"));
        assert_eq!(back, Err(EffectError::Circle));
        let (mut e, wave, _) = two(Kind::Wave, Kind::Wave);
        let itself = e.connect((wave, "number"), (wave, "high"));
        assert_eq!(itself, Err(EffectError::Circle));
    }

    #[test]
    fn a_removed_node_takes_its_links_along() {
        let (mut e, shape, source) = two(Kind::Shape, Kind::Source);
        e.connect((shape, "shape"), (source, "shapes")).unwrap();
        e.remove(shape);
        assert!(e.links().is_empty() && e.nodes().len() == 1);
    }

    #[test]
    fn values_have_to_fit() {
        let (mut e, shape, _) = two(Kind::Shape, Kind::Gas);
        for bad in [f32::NAN, f32::INFINITY, -1., 1e9] {
            assert!(e.set(shape, "width", Value::Number(bad)).is_err(), "{bad}");
        }
        assert!(e.set(shape, "form", Value::Choice("Cloud".into())).is_err());
        assert!(e.set(shape, "form", Value::Number(1.)).is_err());
        e.set(shape, "form", Value::Choice("Box".into())).unwrap();
        assert_eq!(e.node(shape).unwrap().choice("form"), Some("Box"));
        e.reset(shape, "form");
        assert_eq!(e.node(shape).unwrap().choice("form"), Some("Ball"));
    }

    #[test]
    fn broken_files_are_refused() {
        let file = |nodes: &str, links: &str| {
            format!(r#"{{"format":1,"name":"x","nodes":[{nodes}],"links":[{links}]}}"#)
        };
        let shape = r#"{"id":1,"kind":"shape","name":"a"}"#;
        let source = r#"{"id":2,"kind":"source","name":"b"}"#;
        let sparks = r#"{"id":3,"kind":"particles","name":"c"}"#;
        let color = r#"{"id":4,"kind":"gradient","name":"d"}"#;
        let color2 = r#"{"id":5,"kind":"gradient","name":"e"}"#;
        let l = r#"[[1,"shape"],[2,"shapes"]]"#;
        let good = file(&format!("{shape},{source}"), l);
        assert!(Effect::from_json(&good).is_ok());
        for (why, text) in [
            ("no text", String::new()),
            ("newer", good.replace("\"format\":1", "\"format\":2")),
            (
                "unknown field",
                good.replace("\"name\":\"a\"", "\"name\":\"a\",\"run\":\"x\""),
            ),
            (
                "unknown kind",
                good.replace("\"shape\",\"name\"", "\"script\",\"name\""),
            ),
            ("same id", good.replace("\"id\":2", "\"id\":1")),
            (
                "no such node",
                good.replace("[2,\"shapes\"]", "[7,\"shapes\"]"),
            ),
            (
                "link twice",
                file(&format!("{shape},{source}"), &format!("{l},{l}")),
            ),
            (
                "circle",
                file(
                    &format!("{source},{sparks}"),
                    r#"[[2,"source"],[3,"sources"]],[[3,"points"],[2,"points"]]"#,
                ),
            ),
            (
                "two at an input for one",
                file(
                    &format!("{sparks},{color},{color2}"),
                    r#"[[4,"color"],[3,"color"]],[[5,"color"],[3,"color"]]"#,
                ),
            ),
            (
                "nowhere",
                good.replace("\"name\":\"a\"", "\"name\":\"a\",\"at\":[1e30,0]"),
            ),
            (
                "out of range",
                good.replace(
                    "\"name\":\"a\"",
                    "\"name\":\"a\",\"settings\":{\"width\":-3}",
                ),
            ),
            (
                "long name",
                good.replace("\"name\":\"a\"", &format!("\"name\":{:?}", "a".repeat(300))),
            ),
            ("deep", "[".repeat(100_000)),
        ] {
            assert!(Effect::from_json(&text).is_err(), "{why}");
        }
        let many = (0..=MAX_NODES).map(|i| format!(r#"{{"id":{i},"kind":"wave","name":""}}"#));
        let many = file(&many.collect::<Vec<_>>().join(","), "");
        assert!(matches!(
            Effect::from_json(&many),
            Err(EffectError::TooMuch(_))
        ));
    }

    #[test]
    fn numbers_of_nodes_never_run_out_silently() {
        let text = r#"{"format":1,"name":"","nodes":[{"id":4294967295,"kind":"wave","name":""}]}"#;
        let mut e = Effect::from_json(text).unwrap();
        assert!(matches!(
            e.add(Kind::Wave, ""),
            Err(EffectError::TooMuch(_))
        ));
    }
}
