//! Astra VFX, a tool for visual effects, built with the Astra GUI framework.
//!
//! ```text
//! astra-vfx [EFFECT.avfx | --example NAME]     open a window
//! astra-vfx … --write OUT.avfx                 write the effect to a file, no window
//! astra-vfx … --screenshot OUT.png [--size 1600x900] [--time SECONDS] [--away TIMES] [--select NODE] [--tab NAME]
//!                                              draw the window into a picture, no window
//! astra-vfx … --sheet OUT.png                  write the frames next to each other, no window
//! astra-vfx … --volumes OUT.vdb                write smoke and fire, one file for each frame, no window
//! astra-vfx … --profile [--size 1600x1300]     say what every part of the effect costs, no window
//! astra-vfx … --frames N                       open a window, exit after N frames
//! astra-vfx … --seconds N                      open a window, exit after N seconds
//! ```

mod bars;
mod board;
mod curves;
mod document;
mod export;
mod files;
mod graph;
mod hands;
mod library;
mod look;
mod parts;
mod player;
mod profile;
mod profiler;
mod settings;
mod timeline;
mod view;
mod window;

use astra::Size;
use astra::app::{AppOptions, WindowOptions};
use document::Document;
use files::Keeper;
use look::{fonts, theme};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;
use vfx_model::Effect;
use vfx_model::examples::EXAMPLES;

const USAGE: &str = "usage: astra-vfx [EFFECT.avfx | --example NAME]
       [--write OUT.avfx | --sheet OUT.png | --volumes OUT.vdb | --profile [--size WxH] | --screenshot OUT.png [--size WxH] [--time SECONDS] [--away TIMES] [--select NODE] [--tab NAME] | --frames N | --seconds N]";

#[derive(Debug, Default, PartialEq)]
struct Args {
    file: Option<PathBuf>,
    example: Option<String>,
    write: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    sheet: Option<PathBuf>,
    volumes: Option<PathBuf>,
    size: Option<(u32, u32)>,
    frames: Option<u64>,
    time: Option<f32>,
    away: Option<f32>,
    seconds: Option<u64>,
    select: Option<String>,
    tab: Option<usize>,
    lower: Option<usize>,
    profile: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut found = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--example" => found.example = Some(value()?),
            "--select" => found.select = Some(value()?),
            "--tab" => {
                let v = value()?;
                let named = |t: &&str| t.eq_ignore_ascii_case(&v);
                found.lower = window::LOWER.iter().position(named);
                if found.lower.is_some() {
                    continue;
                }
                let tab = window::TABS.iter().position(|t| t.eq_ignore_ascii_case(&v));
                let names = window::TABS.join(", ");
                found.tab = Some(tab.ok_or_else(|| format!("--tab expects one of {names}"))?);
            }
            "--profile" => found.profile = true,
            "--write" => found.write = Some(value()?.into()),
            "--sheet" => found.sheet = Some(value()?.into()),
            "--volumes" => found.volumes = Some(value()?.into()),
            "--screenshot" => found.screenshot = Some(value()?.into()),
            "--size" => {
                let v = value()?;
                let size = v.split_once('x');
                let size = size.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                let sound = size.filter(|(w, h)| (1..=8192).contains(w) && (1..=8192).contains(h));
                found.size =
                    Some(sound.ok_or_else(|| format!("--size expects WIDTHxHEIGHT, got {v}"))?);
            }
            // Unlike with --frames, it only draws when it would for people.
            "--seconds" => {
                let v = value()?;
                let count = v.parse();
                found.seconds =
                    Some(count.map_err(|_| format!("--seconds expects a count, got {v}"))?);
            }
            "--time" => {
                let v = value()?;
                let sound = v.parse().ok().filter(|t| (0. ..=60.).contains(t));
                found.time =
                    Some(sound.ok_or_else(|| format!("--time expects 0 to 60 seconds, got {v}"))?);
            }
            // How many times as far away the eye is than where it sees the whole effect.
            "--away" => {
                let v = value()?;
                let sound = v.parse().ok().filter(|t| (0.1..=20.).contains(t));
                found.away =
                    Some(sound.ok_or_else(|| format!("--away expects 0.1 to 20, got {v}"))?);
            }
            "--frames" => {
                let v = value()?;
                let count = v.parse();
                found.frames =
                    Some(count.map_err(|_| format!("--frames expects a count, got {v}"))?);
            }
            "--help" | "-h" => return Err(USAGE.into()),
            file if !file.starts_with('-') && found.file.is_none() => {
                found.file = Some(file.into())
            }
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(found)
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("astra-vfx: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), String> {
    let effect = match (&args.file, &args.example) {
        (Some(file), _) => document::read(file)?,
        (_, Some(name)) => example(name)?,
        _ => (EXAMPLES[0].effect)(),
    };
    if let Some(path) = &args.write {
        document::write(path, effect.to_json().as_bytes())?;
        println!("wrote {}", path.display());
        return Ok(());
    }
    if let Some(path) = &args.sheet {
        let said = export::sheet(&effect, None, None, path, &Default::default())?;
        println!("{said}");
        return Ok(());
    }
    if let Some(path) = &args.volumes {
        let said = export::volumes(&effect, None, path, &Default::default())?;
        println!("{said}");
        return Ok(());
    }
    if args.profile {
        let (w, h) = args.size.unwrap_or((1600, 1300));
        let found = profile::measure(&effect, [w, h], &Default::default())?;
        println!("{}: {}", effect.name(), found.text());
        return Ok(());
    }
    if let Some(path) = &args.screenshot {
        let size = args.size.unwrap_or((1600, 900));
        let time = args.time.unwrap_or(0.5);
        let tabs = [args.tab, args.lower];
        return screenshot(
            effect,
            path,
            size,
            (time, args.away.unwrap_or(1.)),
            args.select.as_deref(),
            tabs,
        );
    }
    let options = AppOptions {
        window: WindowOptions {
            title: format!("{} – Astra VFX", effect.name()),
            size: Size::new(1440., 860.),
            min_size: Some(Size::new(640., 400.)),
            resizable: true,
            custom_title_bar: true,
        },
        background: theme().anchors.surface,
        text_hinting: false,
        exit_after_frames: args.frames,
        exit_after: args.seconds.map(Duration::from_secs),
        theme: theme(),
        ..AppOptions::default()
    };
    let named = args.file.is_some() || args.example.is_some();
    // Counted frames are for trying it out, which should leave nothing behind.
    let trying = args.frames.is_some() || args.seconds.is_some();
    let kept = files::folder().filter(|_| !trying).and_then(Keeper::new);
    let (keeper, left) = kept.map_or((None, None), |(k, left)| (Some(Rc::new(k)), left));
    let (file, mine) = (args.file, keeper.clone());
    let report = astra::run_ui(options, fonts, move || {
        let document = match left {
            Some((file, effect)) if !named => {
                let document = Document::new(effect, file);
                document.unsaved();
                document
            }
            left => {
                let document = Document::new(effect, file);
                if let (Some((_, left)), Some(keeper)) = (left, &mine)
                    && keeper.put_aside(&left)
                {
                    let text = "Something was not saved last time. It is in File, Open recent.";
                    document.tell(text);
                }
                document
            }
        };
        if let Some(keeper) = mine {
            document.keep(keeper);
        }
        window::root(document)
    });
    // Whatever closed the window, the last changes are on the disk before the program ends.
    if let Some(keeper) = keeper {
        keeper.finish();
    }
    let report = report.map_err(|e| e.to_string())?;
    println!("{} frames on {}", report.frames, report.adapter);
    Ok(())
}

fn example(name: &str) -> Result<Effect, String> {
    let found = EXAMPLES.iter().find(|e| e.name.eq_ignore_ascii_case(name));
    let names: Vec<_> = EXAMPLES.iter().map(|e| e.name).collect();
    let found = found.ok_or_else(|| {
        let names = names.join(", ");
        format!("there is no example {name}, but there are {names}")
    })?;
    Ok((found.effect)())
}

fn screenshot(
    effect: Effect,
    path: &Path,
    size: (u32, u32),
    (time, away): (f32, f32),
    select: Option<&str>,
    [tab, lower]: [Option<usize>; 2],
) -> Result<(), String> {
    let document = Document::new(effect, None);
    document.eye.update(|e| e.distance *= away);
    document.player.show(time);
    document.player.exact.set(true);
    if let Some(name) = select.filter(|name| !document.select_named(name)) {
        return Err(format!("there is no node {name}"));
    }
    if lower == Some(window::PROFILER) {
        let found = profile::measure(&document.effect(), [1600, 1300], &Default::default())?;
        document.measuring.show(found);
    }
    document.layout.lower.set(lower.unwrap_or(0));
    document.layout.tab.set(tab.unwrap_or(window::DETAILS));
    let adapter = view::draw(window::root(document), path, size, 1.)?;
    println!("wrote {} on {adapter}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra::ui::{Role, Ui};

    fn args(text: &str) -> Result<Args, String> {
        parse(text.split_whitespace().map(String::from))
    }

    #[test]
    fn arguments_are_checked() {
        assert_eq!(args("a.avfx").unwrap().file, Some("a.avfx".into()));
        assert_eq!(args("--size 640x480").unwrap().size, Some((640, 480)));
        for bad in [
            "--size 0x4",
            "--size 9",
            "--time -1",
            "--time NaN",
            "--away 0",
            "--frames x",
            "--write",
            "--tab nothing",
            "--magic",
            "a b",
        ] {
            assert!(args(bad).is_err(), "{bad}");
        }
        assert!(example("splash").is_ok() && example("nothing").is_err());
    }

    /// Every example can be shown, and every control has a name for screen readers.
    #[test]
    fn the_window_shows_every_example() {
        for example in EXAMPLES {
            let root = window::root(Document::new((example.effect)(), None));
            let mut ui = Ui::with_theme(fonts(), theme(), root);
            ui.set_size(Size::new(1200., 800.));
            ui.frame(Duration::ZERO);
            let tree = ui.access_tree();
            assert!(!tree.nodes.is_empty());
            for n in tree.nodes.iter().filter(|n| n.role == Role::Button) {
                assert!(n.label.is_some(), "{}: {n:?}", example.name);
            }
        }
    }
}
