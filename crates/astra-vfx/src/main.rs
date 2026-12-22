//! Astra VFX, a tool for visual effects, built with the Astra GUI framework.
//!
//! ```text
//! astra-vfx [EFFECT.avfx | --example NAME]     open a window
//! astra-vfx … --write OUT.avfx                 write the effect to a file, no window
//! astra-vfx … --screenshot OUT.png [--size 1600x900] [--time SECONDS] [--select NODE]
//!                                              draw the window into a picture, no window
//! astra-vfx … --frames N                       open a window, exit after N frames
//! astra-vfx … --seconds N                      open a window, exit after N seconds
//! ```

mod board;
mod document;
mod graph;
mod look;
mod player;
mod settings;
mod view;
mod window;

use astra::Size;
use astra::app::{AppOptions, WindowOptions};
use astra::render::{GpuContext, Renderer, wgpu};
use astra::ui::Ui;
use document::Document;
use look::{fonts, theme};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use vfx_model::Effect;
use vfx_model::examples::EXAMPLES;

const USAGE: &str = "usage: astra-vfx [EFFECT.avfx | --example NAME]
       [--write OUT.avfx | --screenshot OUT.png [--size WxH] [--time SECONDS] [--select NODE] | --frames N | --seconds N]";

#[derive(Debug, Default, PartialEq)]
struct Args {
    file: Option<PathBuf>,
    example: Option<String>,
    write: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    size: Option<(u32, u32)>,
    frames: Option<u64>,
    time: Option<f32>,
    seconds: Option<u64>,
    select: Option<String>,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut found = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--example" => found.example = Some(value()?),
            "--select" => found.select = Some(value()?),
            "--write" => found.write = Some(value()?.into()),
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
    if let Some(path) = &args.screenshot {
        let size = args.size.unwrap_or((1600, 900));
        let time = args.time.unwrap_or(0.5);
        return screenshot(effect, path, size, time, args.select.as_deref());
    }
    let options = AppOptions {
        window: WindowOptions {
            title: format!("{} – Astra VFX", effect.name()),
            size: Size::new(1440., 860.),
            min_size: Some(Size::new(640., 400.)),
            resizable: true,
            custom_title_bar: false,
        },
        background: theme().anchors.surface,
        text_hinting: false,
        exit_after_frames: args.frames,
        exit_after: args.seconds.map(Duration::from_secs),
        theme: theme(),
        ..AppOptions::default()
    };
    let file = args.file;
    let report = astra::run_ui(options, fonts, move || {
        window::root(Document::new(effect, file))
    });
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
    (width, height): (u32, u32),
    time: f32,
    select: Option<&str>,
) -> Result<(), String> {
    let gpu = GpuContext::new_headless().map_err(|e| e.to_string())?;
    let mut renderer = Renderer::new(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let document = Document::new(effect, None);
    document.player.show(time);
    if let Some(name) = select.filter(|name| !document.select_named(name)) {
        return Err(format!("there is no node {name}"));
    }
    let mut ui = Ui::with_theme(fonts(), theme(), window::root(document));
    ui.set_size(Size::new(width as f32, height as f32));
    ui.frame(Duration::ZERO);
    // Late enough for transitions to end.
    let (list, _) = ui.frame(Duration::from_millis(450));
    let background = theme().anchors.surface;
    let drawn = renderer.render_to_image(&gpu, list, width, height, 1., background);
    let (image, _) = drawn.map_err(|e| e.to_string())?;
    let trouble = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::fs::File::create(path).map_err(|e| trouble(&e))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&image.pixels));
    written.map_err(|e| trouble(&e))?;
    println!("wrote {} on {}", path.display(), gpu.adapter_summary());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra::ui::Role;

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
            "--frames x",
            "--write",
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
