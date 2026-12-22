//! The table of nodes is sound, and `docs/nodes.md` is written from it.

use std::collections::BTreeSet;
use std::fmt::Write;
use vfx_model::examples::EXAMPLES;
use vfx_model::{Effect, Holds, Kind};

#[test]
fn the_table_is_sound() {
    let mut names = BTreeSet::new();
    for &kind in Kind::ALL {
        assert!(names.insert(kind.name()), "two are called {}", kind.name());
        let pins = kind != Kind::Note;
        assert!(!pins || !(kind.inputs().is_empty() && kind.outputs().is_empty()));
        // A link names its end by a key, whether it is a pin or a setting.
        let mut keys = BTreeSet::new();
        let inputs = kind.inputs().iter().map(|i| i.key);
        for key in inputs.chain(kind.properties().iter().map(|p| p.key)) {
            assert!(keys.insert(key), "{kind:?} has {key} twice");
        }
        for p in kind.properties() {
            assert!(p.about.ends_with('.'), "{kind:?} {}", p.key);
            match p.holds {
                Holds::Number { default, range, .. } => {
                    assert!((range.0..=range.1).contains(&default), "{kind:?} {}", p.key);
                }
                Holds::Choice(names) => assert!(names.len() > 1, "{kind:?} {}", p.key),
                Holds::Gradient(..) => assert!(p.default_gradient().is_some()),
                Holds::Curve(_) => assert!(p.default_curve().is_some()),
            }
        }
    }
}

#[test]
fn examples_come_back_from_files() {
    for example in EXAMPLES {
        let effect = (example.effect)();
        assert_eq!(effect.name(), example.name);
        let read = Effect::from_json(&effect.to_json()).unwrap();
        assert_eq!(read, effect, "{}", example.name);
        let order: Vec<_> = effect.order().iter().map(|n| n.id()).collect();
        for l in effect.links() {
            let place = |id| order.iter().position(|o| *o == id);
            assert!(place(l.from.0) < place(l.to.0), "{}: {l:?}", example.name);
        }
    }
}

#[test]
fn the_document_about_nodes_is_up_to_date() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/nodes.md");
    let text = document();
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(path, &text).unwrap();
    }
    // Git may give files other line ends on Windows.
    let there = std::fs::read_to_string(path).unwrap_or_default();
    let there = there.replace("\r\n", "\n");
    assert!(
        there == text,
        "run UPDATE_DOCS=1 cargo test -p vfx-model --test nodes"
    );
}

fn document() -> String {
    let mut t = String::from(
        "# Nodes\n\nWritten from the table in `crates/vfx-model/src/kind.rs`; do not edit. \
         [status.md](status.md) says which of them do something already.\n\n\
         Every number can be driven by a link instead of being typed. Inputs with a + take many \
         links.\n",
    );
    let mut group = "";
    for &kind in Kind::ALL {
        if kind.group() != group {
            group = kind.group();
            write!(t, "\n## {group}\n").unwrap();
        }
        write!(t, "\n### {}\n\n{}\n\n", kind.name(), kind.about()).unwrap();
        let inputs = kind.inputs().iter().map(|i| {
            let more = if i.many { "+" } else { "" };
            format!("{}{more} ({})", i.label, i.carries.name())
        });
        let outputs = kind.outputs().iter();
        let outputs = outputs.map(|o| format!("{} ({})", o.label, o.carries.name()));
        for (side, pins) in [
            ("Takes", inputs.collect::<Vec<_>>()),
            ("Gives", outputs.collect()),
        ] {
            if !pins.is_empty() {
                writeln!(t, "- {side}: {}", pins.join(", ")).unwrap();
            }
        }
        if kind.properties().is_empty() {
            continue;
        }
        t.push_str("\n| Setting | Default | Values | |\n|---|---|---|---|\n");
        for p in kind.properties() {
            let (default, values) = match p.holds {
                Holds::Number {
                    default,
                    range: (low, high),
                    unit,
                } => (
                    format!("{default} {unit}").trim().to_owned(),
                    format!("{low} to {high}"),
                ),
                Holds::Choice(names) => (names[0].into(), names.join(", ")),
                Holds::Gradient(from, to) => (format!("{from} to {to}"), "colours".into()),
                Holds::Curve(preset) => (preset.name().into(), "a curve".into()),
            };
            writeln!(t, "| {} | {default} | {values} | {} |", p.label, p.about).unwrap();
        }
    }
    t
}
