//! Measures what an effect costs: every pass on the graphics card, the work of the processor,
//! the memory, and what is made while it plays.
//!
//! The device of the window cannot tell the time, so this opens one of its own and plays the
//! effect there, step by step, with the same solvers and the same drawing.

use crate::player::{Moment, Solvers};
use astra::render::wgpu;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vfx_draw::{Eye, Glow, Shown, Stage, Target, Vec3};
use vfx_gpu::{Gpu, Work};
use vfx_model::Effect;
use vfx_plan::{Plan, STEP};

/// Other programs and a card that slows down when it is idle only ever add time. So every step
/// is done this often, and the fastest turn counts.
const AGAIN: u32 = 3;
/// How many steps of an effect without an end are measured, and the most of any.
const ENDLESS: u32 = 240;
pub const MOST: u32 = 600;
/// Steps that are handed in before their times are read, so that the card has no time to rest.
const BATCH: u32 = 8;
/// How long a step and its picture may take for 60 pictures in a second.
pub const FRAME: f64 = 1000. / 60.;
/// How many moments [`Profile::moments`] has.
const MOMENTS: u32 = 8;

/// What something costs over the whole effect.
#[derive(Clone, Debug)]
pub struct Row {
    /// The name of the node, "Drawing" or "Timeline".
    pub owner: String,
    /// The part of its work.
    pub part: &'static str,
    /// Milliseconds: over all steps on average, and in the slowest one.
    pub mean: f64,
    pub worst: f64,
    /// Seconds from the beginning of the effect to that one.
    pub at: f32,
}
/// How much there is at a moment, and what that costs.
#[derive(Clone, Debug)]
pub struct Instant {
    pub seconds: f32,
    pub card: f64,
    pub processor: f64,
    pub cells: u32,
    /// Particles and pieces of lines.
    pub points: u32,
    pub pieces: u32,
}
/// Buffers of one kind.
#[derive(Clone, Debug)]
pub struct Room {
    pub owner: String,
    pub label: String,
    pub count: u32,
    pub bytes: u64,
}
#[derive(Clone, Debug)]
pub struct Profile {
    pub adapter: String,
    pub size: [u32; 2],
    pub steps: u32,
    /// False where the card cannot tell the time, and `card` is empty.
    pub is_timed: bool,
    /// The most expensive first.
    pub card: Vec<Row>,
    pub processor: Vec<Row>,
    /// Milliseconds of the graphics card in every step.
    pub each: Vec<f64>,
    pub moments: Vec<Instant>,
    /// The largest first.
    pub memory: Vec<Room>,
    /// Buffers that were made after the first second, when nothing new should be needed.
    pub late: Vec<Room>,
    /// Milliseconds that really went by for each step in the fastest turn, with all waiting.
    /// The graphics card cannot have worked for longer.
    pub wall: f64,
    /// Groups of bindings made in a step.
    pub binds: f64,
}

type Times = BTreeMap<(Option<u32>, &'static str), Vec<f64>>;
/// Adds up what has the same name in the same step, as there are several halos.
fn sort(work: Vec<Work>, steps: u32, into: &mut Times) {
    for w in work {
        if let Some(step) = w.round.checked_sub(1).filter(|s| *s < steps) {
            let times = into.entry((w.owner, w.name)).or_default();
            times.resize(steps as usize, 0.);
            times[step as usize] += w.ms;
        }
    }
}
/// Steps whose times are only taken together from one turn. The card works on several at once,
/// so what counts for one of them can be missing in the next.
const TOGETHER: usize = 8;
/// Keeps every few steps as they were in the turn that was fastest there, with all parts from
/// the same turn. The shortest times of each part, from different turns, would add up to less
/// than any turn took.
fn keep_fastest(best: &mut Times, times: Times, steps: u32) {
    if best.is_empty() {
        *best = times;
        return;
    }
    let (old, new) = (sums(best, steps), sums(&times, steps));
    for key in times.keys() {
        let empty = || vec![0.; steps as usize];
        best.entry(*key).or_insert_with(empty);
    }
    for from in (0..steps as usize).step_by(TOGETHER) {
        let range = from..(from + TOGETHER).min(steps as usize);
        let sum = |all: &[f64]| all[range.clone()].iter().sum::<f64>();
        if sum(&new) < sum(&old) {
            for (key, row) in best.iter_mut() {
                match times.get(key) {
                    Some(times) => row[range.clone()].copy_from_slice(&times[range.clone()]),
                    None => row[range.clone()].fill(0.),
                }
            }
        }
    }
}
fn sums(times: &Times, steps: u32) -> Vec<f64> {
    let mut all = vec![0.; steps as usize];
    for row in times.values() {
        for (all, ms) in all.iter_mut().zip(row) {
            *all += ms;
        }
    }
    all
}

/// Measures an effect in pictures of a size. `done` counts up to 100. Setting it above that
/// from outside stops the work.
pub fn measure(effect: &Effect, size: [u32; 2], done: &AtomicU32) -> Result<Profile, String> {
    let failed = |e: vfx_gpu::GpuError| e.to_string();
    let (gpu, adapter) = Gpu::headless().map_err(failed)?;
    let plan = Arc::new(Plan::new(effect));
    let steps = plan.steps.unwrap_or(ENDLESS).clamp(1, MOST);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("measured picture"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&Default::default());
    let eye = Eye::framing(plan.bounds().unwrap_or([-Vec3::ONE, Vec3::ONE]));
    let name = |owner: Option<u32>| {
        let node = owner.and_then(|id| effect.nodes().iter().find(|n| n.id().0 == id));
        node.map_or_else(
            || if owner.is_none() { "Drawing" } else { "?" }.to_owned(),
            |n| n.name.clone(),
        )
    };

    let (mut card, mut processor) = (Times::new(), Times::new());
    let (mut memory, mut late): (Vec<Room>, Vec<Room>) = (vec![], vec![]);
    let (mut binds, mut moments) = (0, vec![]);
    let gap = steps.div_ceil(MOMENTS);
    let mut wall = f64::INFINITY;
    for turn in 0..AGAIN {
        gpu.measure();
        let mut solvers = Solvers::new(gpu.clone());
        let mut stage = Stage::new(&gpu, format);
        let mut glow = Glow::new(&gpu, format);
        let (mut card_, mut processor_) = (Times::new(), Times::new());
        let begin = std::time::Instant::now();
        for step in 1..=steps {
            gpu.next_round();
            let to = Moment { run: 0, step };
            let r = solvers.go(&plan, to, true, true);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let target = Target { view: &view, size };
            {
                let _span = gpu.span("drawing");
                let colors = [[0.; 3], [0.1; 3]];
                stage.draw(&gpu.queue, &mut encoder, &target, eye, colors, &[]);
                let shown = Shown {
                    points: &r.points,
                    lines: &r.lines,
                    volumes: &r.volumes,
                    surfaces: &r.surfaces,
                    lights: &r.lights,
                    rocks: &r.rocks,
                    stage: Some(&stage),
                };
                glow.draw(&gpu.queue, &mut encoder, &target, eye, shown);
                gpu.queue.submit([encoder.finish()]);
            }
            if turn == 0 && (step % gap == 0 || step == steps) {
                moments.push(Instant {
                    seconds: step as f32 * STEP,
                    card: 0.,
                    processor: 0.,
                    cells: solvers.cells()?,
                    points: r.points.iter().map(|p| p.count).sum::<u32>() + solvers.drops()?,
                    pieces: r.lines.iter().map(|l| l.count).sum(),
                });
            }
            if step % BATCH == 0 || step == steps {
                let found = gpu.measured().map_err(failed)?;
                sort(found.passes, steps, &mut card_);
                sort(found.spans, steps, &mut processor_);
                if turn == 0 {
                    binds += found.binds;
                    for made in found.made {
                        let room = Room {
                            owner: if made.label == vfx_gpu::KEPT {
                                "Timeline".to_owned()
                            } else {
                                name(made.owner)
                            },
                            label: made.label,
                            count: made.count,
                            bytes: made.bytes,
                        };
                        if made.round as f32 * STEP > 1. {
                            add(&mut late, &room);
                        }
                        add(&mut memory, &room);
                    }
                }
                let share = (turn * steps + step) * 100 / (AGAIN * steps);
                if done.fetch_max(share, Ordering::Relaxed) > 100 {
                    return Err("stopped".into());
                }
            }
        }
        wall = wall.min(begin.elapsed().as_secs_f64() * 1e3 / f64::from(steps));
        keep_fastest(&mut card, card_, steps);
        keep_fastest(&mut processor, processor_, steps);
    }
    let each = sums(&card, steps);
    let busy = sums(&processor, steps);
    for m in &mut moments {
        let step = (m.seconds / STEP).round() as usize - 1;
        (m.card, m.processor) = (each[step], busy[step]);
    }
    let rows = |times: Times| {
        let rows = times.into_iter().map(|((owner, part), times)| {
            let (at, worst) = highest(&times);
            Row {
                owner: name(owner),
                part,
                mean: times.iter().sum::<f64>() / f64::from(steps),
                worst,
                at,
            }
        });
        let mut rows: Vec<_> = rows.collect();
        rows.sort_by(|a, b| b.mean.total_cmp(&a.mean));
        rows
    };
    for list in [&mut memory, &mut late] {
        list.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    }
    Ok(Profile {
        adapter,
        size,
        steps,
        is_timed: !card.is_empty(),
        card: rows(card),
        processor: rows(processor),
        each,
        moments,
        memory,
        late,
        wall,
        binds: f64::from(binds) / f64::from(steps),
    })
}
fn add(list: &mut Vec<Room>, room: &Room) {
    let same = |r: &&mut Room| r.owner == room.owner && r.label == room.label;
    if let Some(old) = list.iter_mut().find(same) {
        old.count += room.count;
        old.bytes += room.bytes;
    } else {
        list.push(room.clone());
    }
}
/// When the longest time was, in seconds, and how long.
fn highest(times: &[f64]) -> (f32, f64) {
    let all = times.iter().enumerate();
    let (step, ms) = all
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or((0, 0.), |(i, ms)| (i, *ms));
    ((step + 1) as f32 * STEP, ms)
}
const MB: f64 = 1024. * 1024.;

impl Profile {
    /// Milliseconds of the graphics card in a step: on average, at worst, and when.
    pub fn total(&self) -> (f64, f64, f32) {
        let mean = self.each.iter().sum::<f64>() / self.each.len().max(1) as f64;
        let (at, worst) = highest(&self.each);
        (mean, worst, at)
    }
    pub fn megabytes(&self) -> f64 {
        self.memory.iter().map(|r| r.bytes as f64).sum::<f64>() / MB
    }
    /// All of it as text, for the terminal and the clipboard.
    pub fn text(&self) -> String {
        let mut out = String::new();
        // Writing into a text cannot fail.
        let _ = self.write(&mut out);
        out
    }
    fn write(&self, out: &mut String) -> std::fmt::Result {
        let [w, h] = self.size;
        writeln!(out, "{}, {w} x {h}, {} steps", self.adapter, self.steps)?;
        writeln!(
            out,
            "Everything was played {AGAIN} times; every few steps count as in the fastest turn."
        )?;
        if self.is_timed {
            let (mean, worst, at) = self.total();
            let over = self.each.iter().filter(|ms| **ms > FRAME).count();
            writeln!(
                out,
                "\nGraphics card: {mean:.2} ms on average, {worst:.2} at {at:.2} s. {over} steps are over {FRAME:.1} ms.\nWith all waiting, {:.2} ms went by for a step.",
                self.wall
            )?;
        } else {
            writeln!(out, "\nThis graphics card cannot tell the time.")?;
        }
        for (name, rows) in [
            ("GRAPHICS CARD", &self.card),
            ("PROCESSOR", &self.processor),
        ] {
            let all: f64 = rows.iter().map(|r| r.mean).sum();
            writeln!(
                out,
                "\n{name:<40} {:>8} {:>6} {:>8} {:>7}",
                "average", "share", "worst", "at"
            )?;
            for r in rows {
                let what = format!("{}: {}", r.owner, r.part);
                writeln!(
                    out,
                    "{what:<40} {:>8.3} {:>5.1}% {:>8.3} {:>6.2}s",
                    r.mean,
                    r.mean / all.max(1e-9) * 100.,
                    r.worst,
                    r.at
                )?;
            }
        }
        writeln!(
            out,
            "\n{:>7} {:>9} {:>9} {:>10} {:>9} {:>9}",
            "TIME", "card", "processor", "cells", "particles", "pieces"
        )?;
        for m in &self.moments {
            writeln!(
                out,
                "{:>6.2}s {:>9.2} {:>9.2} {:>10} {:>9} {:>9}",
                m.seconds, m.card, m.processor, m.cells, m.points, m.pieces
            )?;
        }
        writeln!(
            out,
            "\nMEMORY of buffers, {:.1} MB, without pictures",
            self.megabytes()
        )?;
        for r in self.memory.iter().take(16) {
            let what = format!("{}: {}", r.owner, r.label);
            writeln!(
                out,
                "{what:<40} {:>8.1} MB {:>4} x",
                r.bytes as f64 / MB,
                r.count
            )?;
        }
        writeln!(
            out,
            "\nWHILE IT PLAYS, after the first second: {:.1} groups of bindings in a step",
            self.binds
        )?;
        if self.late.is_empty() {
            writeln!(out, "No new buffers.")?;
        }
        for r in &self.late {
            writeln!(out, "New buffer: {}: {}, {} x", r.owner, r.label, r.count)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_model::examples::EXAMPLES;

    #[test]
    fn it_says_which_node_costs_what() {
        let example = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let done = AtomicU32::new(0);
        let mut effect = (example.effect)();
        // Few cells and a short one, as this runs without a card too.
        let gas = effect.nodes().iter().find(|n| n.name == "Fire").unwrap();
        let gas = gas.id();
        for (key, value) in [("cell", 0.3), ("fade", 10.)] {
            effect
                .set(gas, key, vfx_model::Value::Number(value))
                .unwrap();
        }
        let p = measure(&effect, [64, 64], &done).unwrap();
        assert_eq!(done.load(Ordering::Relaxed), 100);
        assert_eq!(p.each.len(), p.steps as usize);
        let has = |rows: &[Row], owner: &str| rows.iter().any(|r| r.owner == owner);
        assert!(has(&p.processor, "Drawing"));
        if p.is_timed {
            assert!(
                ["Fire", "Sparks", "Drawing"]
                    .iter()
                    .all(|o| has(&p.card, o))
            );
            assert!(p.total().1 > 0.);
        }
        assert_eq!(p.memory[0].owner, "Timeline");
        assert!(p.memory[1].owner == "Fire" && p.megabytes() > 100.);
        assert!(p.moments.iter().any(|m| m.cells > 0 && m.points > 0));
        let text = p.text();
        assert!(text.contains("Fire: move") || !p.is_timed, "{text}");
        // Setting the count beyond its end stops it.
        assert!(measure(&effect, [64, 64], &AtomicU32::new(101)).is_err());
    }

    /// Never less than one of the turns took.
    #[test]
    fn the_fastest_turn_counts_as_a_whole() {
        let turn = |a: f64, b: f64| -> Times {
            [((None, "a"), vec![a; 16]), ((None, "b"), vec![b; 16])].into()
        };
        let mut best = Times::new();
        keep_fastest(&mut best, turn(1., 9.), 16);
        keep_fastest(&mut best, turn(8., 1.), 16);
        assert_eq!(best, turn(8., 1.));
        keep_fastest(&mut best, turn(1., 9.), 16);
        assert_eq!(best, turn(8., 1.));
    }
}
