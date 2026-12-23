//! Playing an effect from its beginning to its end for a file, beside the window.

use crate::document::Document;
use crate::player::{Moment, Solvers};
use crate::profile::MOST;
use crate::view::whole;
use astra::ui::EventCx;
use astra::widgets::Dialog;
use astra::{FileDialogMode, FileDialogRequest};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use vfx_draw::{Eye, Shown};
use vfx_export::{Fit, Sheet, Shot, Shots, mix};
use vfx_gpu::Gpu;
use vfx_model::{Effect, Holds, Kind, Node, NodeId, Numbers};
use vfx_plan::{Plan, STEP};

/// Pixels along each side of the pictures that only tell where everything is.
const SMALL: u32 = 160;

/// The settings of a *Picture Sheet*: columns, rows, and pixels along a frame, and the seconds
/// of a loop.
fn sheet_of(effect: &Effect, node: Option<NodeId>) -> ([u32; 3], f32) {
    let sheets = effect.nodes().iter().filter(|n| n.kind() == Kind::Sheet);
    let mut sheets = sheets.filter(|n| node.map_or(!n.off, |id| n.id() == id));
    let id = sheets.next().map(Node::id);
    let numbers = Numbers::at(effect, 0.);
    let number = |key| {
        let default = || match Kind::Sheet.property(key)?.holds {
            Holds::Number { default, .. } => Some(default),
            _ => None,
        };
        let set = id.and_then(|id| numbers.get(id, key)).or_else(default);
        set.unwrap_or(1.)
    };
    let whole = ["columns", "rows", "size"].map(|key| number(key).round().max(1.) as u32);
    (whole, number("loop"))
}

/// Writes a picture sheet, seen from the side that `way` tells around the upright axis and
/// above the floor. `done` counts up to 100.
pub fn sheet(
    effect: &Effect,
    node: Option<NodeId>,
    way: Option<[f32; 2]>,
    path: &Path,
    done: &AtomicU32,
) -> Result<String, String> {
    let failed = |e: vfx_gpu::GpuError| e.to_string();
    let ([columns, rows, side], seconds) = sheet_of(effect, node);
    let mut sheet = Sheet::new([columns, rows], side)?;
    let plan = Arc::new(Plan::new(effect));
    let (gpu, _) = Gpu::headless().map_err(failed)?;
    let frames = sheet.frames();
    let (shots, rate, ends) = if let Some(steps) = plan.steps {
        let steps = steps.clamp(1, MOST);
        let rate = frames as f32 / (steps as f32 * STEP);
        (Shot::once(steps, frames), rate, "")
    } else {
        let (shots, apart) = Shot::looping((seconds / STEP).round() as u32, frames);
        (
            shots,
            1. / (apart as f32 * STEP),
            ", begins again without a jump",
        )
    };
    let mut eye = whole(&plan);
    if let Some([yaw, pitch]) = way {
        (eye.yaw, eye.pitch) = (yaw, pitch);
    }
    let take = |side: u32, half: u32, eye: Eye, add: &mut dyn FnMut(&[[f32; 4]])| {
        let mut solvers = Solvers::new(gpu.clone()).without_going_back();
        let mut camera = Shots::new(&gpu, side);
        let mut shoot = |step| {
            let r = solvers.go(&plan, Moment { run: 0, step }, true, true);
            let shown = Shown {
                points: &r.points,
                lines: &r.lines,
                volumes: &r.volumes,
                surfaces: &r.surfaces,
                lights: &r.lights,
                stage: None,
            };
            camera.take(eye, shown).map_err(failed)
        };
        // Those before the loop come first, as time only goes on.
        let mixed = shots.iter().filter_map(|s| s.mixed);
        let mixed: Result<Vec<_>, _> = mixed
            .map(|(step, share)| Ok::<_, String>((shoot(step)?, share)))
            .collect();
        let mut mixed = mixed?.into_iter();
        for (frame, shot) in shots.iter().enumerate() {
            let mut picture = shoot(shot.step)?;
            if shot.mixed.is_some()
                && let Some((other, share)) = mixed.next()
            {
                mix(&mut picture, &other, share);
            }
            add(&picture);
            done.store(half * 50 + frame as u32 * 50 / frames, Ordering::Relaxed);
        }
        Ok::<_, String>(())
    };
    let mut fit = Fit::new(eye);
    take(SMALL, 0, fit.eye(), &mut |frame| fit.add(frame))?;
    let near = fit
        .found()
        .ok_or("There is nothing to see in this effect.")?;
    take(side, 1, near, &mut |frame| sheet.add(frame))?;
    let [width, height] = sheet.size();
    write_png(path, [width, height], sheet.pixels())?;
    Ok(format!(
        "Saved {}: {columns} × {rows} frames, {width} × {height} pixels, {rate:.0} frames a second{ends}",
        path.display()
    ))
}

/// Writes red, green, blue and opacity into a file.
pub fn write_png(path: &Path, [width, height]: [u32; 2], pixels: &[u8]) -> Result<(), String> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(pixels));
    written.map_err(|e| format!("{}: {e}", path.display()))?;
    crate::document::write(path, &bytes)
}

/// Asks where a picture should go.
pub fn ask(cx: &mut EventCx<'_>, title: &str) -> Option<PathBuf> {
    let ask = FileDialogRequest {
        title: title.into(),
        mode: FileDialogMode::Save,
        filters: vec![("PNG".into(), vec!["png".into()])],
        ..Default::default()
    };
    let mut path = cx.pick_path(&ask)?;
    if path.extension().is_none() {
        path.set_extension("png");
    }
    Some(path)
}

type Answer = Arc<Mutex<Option<Result<String, String>>>>;
/// A file on its way.
#[derive(Clone)]
pub struct Job {
    done: Arc<AtomicU32>,
    answer: Answer,
    /// Whether it played before.
    played: bool,
}
impl Job {
    /// What to say while it lasts.
    pub fn says(&self) -> String {
        let done = self.done.load(Ordering::Relaxed);
        format!("Writing the picture sheet, {done} %")
    }
}

/// Asks for a file and writes the sheet of a node, or of the first one, while the window stays
/// usable.
pub fn ask_for_sheet(cx: &mut EventCx<'_>, document: Document, node: Option<NodeId>) {
    if document.job.get_untracked().is_some() {
        return document.tell("A picture sheet is being written already.");
    }
    let effect = (*document.effect()).clone();
    let ([columns, rows, side], _) = sheet_of(&effect, node);
    // What cannot work is said before asking for a name.
    if let Err(e) = Sheet::new([columns, rows], side) {
        return Dialog::error(cx, &e);
    }
    if let Some(path) = ask(cx, "Save a picture sheet") {
        start(document, node, path);
    }
}
fn start(document: Document, node: Option<NodeId>, path: PathBuf) {
    let player = document.player;
    let job = Job {
        done: Arc::default(),
        answer: Answer::default(),
        played: player.playing.get_untracked(),
    };
    // Both would share the graphics card.
    player.playing.set(false);
    let effect = (*document.effect()).clone();
    let eye = document.eye.get_untracked();
    let mine = job.clone();
    std::thread::spawn(move || {
        let way = Some([eye.yaw, eye.pitch]);
        let found = sheet(&effect, node, way, &path, &mine.done);
        *mine.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
    });
    document.job.set(Some(job));
}
/// Takes the answer if it is there. Says whether there is more to wait for.
pub fn look(document: Document) -> bool {
    let Some(job) = document.job.get_untracked() else {
        return false;
    };
    // The thread is gone without an answer if it broke. Asked first, as it may end meanwhile.
    let is_alone = Arc::strong_count(&job.answer) <= 2;
    let answer = job.answer.lock().unwrap_or_else(PoisonError::into_inner);
    let answer = { answer }.take();
    let Some(answer) = answer.or(is_alone.then(|| Err("Writing broke off.".into()))) else {
        return true;
    };
    document.job.set(None);
    document.player.playing.set(job.played);
    document.tell(answer.unwrap_or_else(|e| e));
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::Ui;
    use std::time::Duration;
    use vfx_model::Value;
    use vfx_model::examples::EXAMPLES;

    /// A sheet of a few small frames of sparks and lightning, written beside the window.
    #[test]
    fn a_sheet_is_written_beside_the_window() {
        let storm = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let mut effect = (storm.effect)();
        let find = |e: &Effect, kind| e.nodes().iter().find(|n| n.kind() == kind).unwrap().id();
        let (sheet, gas) = (find(&effect, Kind::Sheet), find(&effect, Kind::Gas));
        // Coarse, as this runs without a card too.
        for (id, key, value) in [
            (sheet, "columns", 3.),
            (sheet, "rows", 2.),
            (sheet, "size", 64.),
            (gas, "cell", 0.3),
        ] {
            effect.set(id, key, Value::Number(value)).unwrap();
        }
        let document = Document::new(effect, None);
        let mut ui = Ui::with_theme(fonts(), theme(), crate::bars::status(document));
        ui.set_size(Size::new(700., 26.));
        let name = format!("astra-vfx-sheet-{}.png", std::process::id());
        let path = std::env::temp_dir().join(name);
        start(document, None, path.clone());
        assert!(!document.player.playing.get_untracked());
        for i in 0..6000 {
            ui.frame(Duration::from_millis(i * 16));
            if document.job.get_untracked().is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(document.player.playing.get_untracked());
        let note = document.note().unwrap();
        assert!(note.contains("3 × 2 frames, 192 × 128 pixels"), "{note}");
        let file = std::io::BufReader::new(std::fs::File::open(&path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        std::fs::remove_file(&path).unwrap();
        // Every frame but the first few steps shows something, and its corner is empty.
        for (column, row) in [(1, 0), (2, 0), (0, 1), (1, 1)] {
            let at = |x: usize, y: usize| pixels[((row * 64 + y) * 192 + column * 64 + x) * 4 + 3];
            let seen = (0..4096).filter(|i| at(i % 64, i / 64) > 60).count();
            assert!(seen > 40, "{column} {row}: {seen}");
            assert_eq!(at(0, 0), 0);
        }
    }
}
