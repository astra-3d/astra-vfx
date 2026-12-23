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
use vfx_export::{Fit, Sheet, Shot, Shots, Smoke, Up, mix};
use vfx_gpu::Gpu;
use vfx_model::{Effect, Holds, Kind, Node, NodeId, Numbers};
use vfx_plan::{Plan, STEP};

/// Pixels along each side of the pictures that only tell where everything is.
const SMALL: u32 = 160;

/// The settings of a *Picture Sheet*: columns, rows, and pixels along a frame, and the seconds
/// of a loop.
fn sheet_of(effect: &Effect, node: Option<NodeId>) -> ([u32; 3], f32) {
    let id = node_of(effect, Kind::Sheet, node).map(Node::id);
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
                rocks: &r.rocks,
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

/// The node of a kind that is asked for, or the first that is on.
fn node_of(effect: &Effect, kind: Kind, node: Option<NodeId>) -> Option<&Node> {
    let mut all = effect.nodes().iter().filter(|n| n.kind() == kind);
    all.find(|n| node.map_or(!n.off, |id| n.id() == id))
}

/// Writes a file for each frame of a gas, with numbers behind the name in `path`.
pub fn volumes(
    effect: &Effect,
    node: Option<NodeId>,
    path: &Path,
    done: &AtomicU32,
) -> Result<String, String> {
    let failed = |e: vfx_gpu::GpuError| e.to_string();
    let plan = Arc::new(Plan::new(effect));
    let node = node_of(effect, Kind::Volumes, node);
    let linked = node.and_then(|n| effect.links_to(n.id(), "volume").next());
    let gas = match linked {
        Some(link) => plan.gas.iter().position(|g| g.id == link.from.0),
        None => (!plan.gas.is_empty()).then_some(0),
    };
    let gas = gas.ok_or("There is no smoke or fire to write, or it is turned off.")?;
    let numbers = Numbers::at(effect, 0.);
    let number = |key, or| node.and_then(|n| numbers.get(n.id(), key)).unwrap_or(or);
    let rate = number("rate", 30.).clamp(1., 60.);
    let endless = || (number("time", 4.) / STEP).round() as u32;
    let steps = plan.steps.unwrap_or_else(endless).max(1);
    let up = match node.and_then(|n| n.choice("up")) {
        Some("Z") => Up::Z,
        _ => Up::Y,
    };
    let frames = ((steps as f32 * STEP * rate).round() as u32).max(1);
    let files: Vec<_> = (1..=frames).map(|i| numbered(path, i)).collect();
    // The dialog only asks about the name without a number.
    if let Some(old) = files.iter().find(|f| f.exists()) {
        return Err(format!(
            "{} is there already. Nothing was written; choose another name.",
            old.display()
        ));
    }
    let (gpu, _) = Gpu::headless().map_err(failed)?;
    let mut solvers = Solvers::new(gpu.clone()).without_going_back();
    let mut bytes = 0;
    for (i, file) in files.iter().enumerate() {
        // The step that is nearest to the time of the frame.
        let step = ((i as f32 / rate / STEP).round() as u32 + 1).min(steps);
        let r = solvers.go(&plan, Moment { run: 0, step }, true, true);
        let smoke = Smoke::read(&gpu, &r.volumes[gas]).map_err(failed)?;
        let file_ = smoke.to_vdb(up);
        bytes += file_.len();
        crate::document::write(file, &file_)?;
        done.store((i as u32 + 1) * 100 / frames, Ordering::Relaxed);
    }
    Ok(format!(
        "Saved {frames} files, {} to {}: {rate} frames a second, {:.0} MB",
        files[0].display(),
        files[files.len() - 1]
            .file_name()
            .unwrap_or_default()
            .display(),
        bytes as f64 / 1e6
    ))
}
/// `smoke.vdb` becomes `smoke_0001.vdb`.
fn numbered(path: &Path, i: u32) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("_{i:04}.vdb"));
    path.with_file_name(name)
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
    ask_for(cx, title, ("PNG", "png"))
}
fn ask_for(cx: &mut EventCx<'_>, title: &str, (kind, end): (&str, &str)) -> Option<PathBuf> {
    let ask = FileDialogRequest {
        title: title.into(),
        mode: FileDialogMode::Save,
        filters: vec![(kind.into(), vec![end.into()])],
        ..Default::default()
    };
    let mut path = cx.pick_path(&ask)?;
    if path.extension().is_none() {
        path.set_extension(end);
    }
    Some(path)
}

type Answer = Arc<Mutex<Option<Result<String, String>>>>;
/// A file on its way.
#[derive(Clone)]
pub struct Job {
    what: &'static str,
    done: Arc<AtomicU32>,
    answer: Answer,
    /// Whether it played before.
    played: bool,
}
impl Job {
    /// What to say while it lasts.
    pub fn says(&self) -> String {
        let done = self.done.load(Ordering::Relaxed);
        format!("Writing {}, {done} %", self.what)
    }
}

/// Asks for a file and writes the sheet of a node, or of the first one, while the window stays
/// usable.
pub fn ask_for_sheet(cx: &mut EventCx<'_>, document: Document, node: Option<NodeId>) {
    if is_busy(document) {
        return;
    }
    let effect = (*document.effect()).clone();
    let ([columns, rows, side], _) = sheet_of(&effect, node);
    // What cannot work is said before asking for a name.
    if let Err(e) = Sheet::new([columns, rows], side) {
        return Dialog::error(cx, &e);
    }
    if let Some(path) = ask(cx, "Save a picture sheet") {
        start_sheet(document, node, path);
    }
}
/// The same for the volumes of a node.
pub fn ask_for_volumes(cx: &mut EventCx<'_>, document: Document, node: Option<NodeId>) {
    if is_busy(document) {
        return;
    }
    if document.player.plan.get_untracked().gas.is_empty() {
        return document.tell("There is no smoke or fire in this effect.");
    }
    if let Some(path) = ask_for(cx, "Save volumes", ("OpenVDB", "vdb")) {
        start(document, "volumes", move |effect, done| {
            volumes(effect, node, &path, done)
        });
    }
}
fn is_busy(document: Document) -> bool {
    let is_busy = document.job.get_untracked().is_some();
    if is_busy {
        document.tell("Something is being written already.");
    }
    is_busy
}
fn start_sheet(document: Document, node: Option<NodeId>, path: PathBuf) {
    let eye = document.eye.get_untracked();
    let way = Some([eye.yaw, eye.pitch]);
    start(document, "the picture sheet", move |effect, done| {
        sheet(effect, node, way, &path, done)
    });
}
fn start(
    document: Document,
    what: &'static str,
    write: impl FnOnce(&Effect, &AtomicU32) -> Result<String, String> + Send + 'static,
) {
    let player = document.player;
    let job = Job {
        what,
        done: Arc::default(),
        answer: Answer::default(),
        played: player.playing.get_untracked(),
    };
    // Both would share the graphics card.
    player.playing.set(false);
    let effect = (*document.effect()).clone();
    let mine = job.clone();
    std::thread::spawn(move || {
        let found = write(&effect, &mine.done);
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
            (gas, "air", 1.),
        ] {
            effect.set(id, key, Value::Number(value)).unwrap();
        }
        let document = Document::new(effect, None);
        let mut ui = Ui::with_theme(fonts(), theme(), crate::bars::status(document));
        ui.set_size(Size::new(700., 26.));
        let name = format!("astra-vfx-sheet-{}.png", std::process::id());
        let path = std::env::temp_dir().join(name);
        start_sheet(document, None, path.clone());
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
            let seen = (0..4096).filter(|i| at(i % 64, i / 64) > 20).count();
            assert!(seen > 100, "{column} {row}: {seen}");
            assert_eq!(at(0, 0), 0);
        }
    }

    /// One file for each frame, and none of those that are there is written over.
    #[test]
    fn volumes_are_written_and_nothing_is_lost() {
        let mut effect = (EXAMPLES
            .iter()
            .find(|e| e.name == "Fireball")
            .unwrap()
            .effect)();
        let gas = effect.nodes().iter().find(|n| n.kind() == Kind::Gas);
        let gas = gas.unwrap().id();
        effect.set(gas, "cell", Value::Number(0.3)).unwrap();
        let files = effect.add(Kind::Volumes, "Files").unwrap();
        effect.set(files, "rate", Value::Number(1.)).unwrap();
        let folder = std::env::temp_dir().join(format!("astra-vfx-volumes-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("smoke.vdb");
        let said = volumes(&effect, None, &path, &AtomicU32::new(0)).unwrap();
        assert!(said.contains("Saved 3 files"), "{said}");
        let size = |i| std::fs::metadata(numbered(&path, i)).unwrap().len();
        assert!(size(2) > size(1) && size(3) > 10_000);
        let before = std::fs::read(numbered(&path, 2)).unwrap();
        std::fs::remove_file(numbered(&path, 1)).unwrap();
        let again = volumes(&effect, None, &path, &AtomicU32::new(0));
        assert!(
            again
                .unwrap_err()
                .contains("smoke_0002.vdb is there already")
        );
        assert!(!numbered(&path, 1).exists());
        assert!(before == std::fs::read(numbered(&path, 2)).unwrap());
        // A link to a gas that is off does not fall back to another one.
        effect.connect((gas, "volume"), (files, "volume")).unwrap();
        effect.node_mut(gas).unwrap().off = true;
        assert!(volumes(&effect, None, &path, &AtomicU32::new(0)).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
