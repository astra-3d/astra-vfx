//! How fast particles are: `cargo run --release -p vfx-spark --example measure_sparks`.
use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, Value};
use vfx_plan::Plan;
use vfx_spark::{Bolts, Sparks};

const ROUNDS: usize = 60;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (gpu, name) = Gpu::headless()?;
    println!("{name}, median, p99 and slowest of {ROUNDS} steps, in milliseconds");
    let all = [Kind::Push, Kind::Drag, Kind::Vortex, Kind::Turbulence];
    for (label, forces) in [
        ("one force", &all[..1]),
        ("three forces", &all[..3]),
        ("and swirls", &all),
    ] {
        let mut e = Effect::new("Measure");
        let ids = [Kind::Shape, Kind::Source, Kind::Particles].map(|k| e.add(k, k.name()));
        let [shape, source, node] = ids;
        let (shape, source, node) = (shape?, source?, node?);
        // About a million live once the first ones die.
        e.set(node, "rate", Value::Number((1 << 20) as f32))?;
        e.set(node, "life", Value::Number(1.))?;
        e.connect((shape, "shape"), (source, "shapes"))?;
        e.connect((source, "source"), (node, "sources"))?;
        for kind in forces {
            let force = e.add(*kind, kind.name())?;
            e.connect((force, "force"), (node, "forces"))?;
        }
        let plan = Plan::new(&e);
        let mut sparks = Sparks::new(&gpu);
        sparks.prepare(&plan);
        for _ in 0..70 {
            sparks.step(&plan);
        }
        gpu.measure();
        let (mut card, mut processor) = (Vec::new(), Vec::new());
        for _ in 0..ROUNDS {
            let begin = std::time::Instant::now();
            let frame = plan.frame(sparks.next());
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            sparks.record(&mut encoder, &frame, &[], 0);
            gpu.queue.submit([encoder.finish()]);
            processor.push(begin.elapsed().as_secs_f64() * 1e3);
            card.extend(gpu.measured()?.passes.last().map(|p| p.ms));
        }
        let count: u32 = sparks.points().map(|p| p.count).sum();
        for (who, mut ms) in [("graphics card", card), ("processor", processor)] {
            ms.sort_by(f64::total_cmp);
            if let (Some(middle), Some(slowest)) = (ms.get(ms.len() / 2), ms.last()) {
                println!(
                    "{count} {label:<13} {who:<14} {middle:7.4} {:7.4} {slowest:7.4}",
                    ms[(99 * ms.len()).div_ceil(100) - 1]
                );
            }
        }
    }
    // Nine bolts that divide as often as they can: about a thousand branches.
    let mut e = Effect::new("Measure");
    let [start, end, bolt] =
        [Kind::Shape, Kind::Shape, Kind::Lightning].map(|k| e.add(k, k.name()));
    let (start, end, bolt) = (start?, end?, bolt?);
    for (id, key, value) in [
        (end, "y", -10.),
        (bolt, "rate", 540.),
        (bolt, "life", 1.),
        (bolt, "branches", 1.),
    ] {
        e.set(id, key, Value::Number(value))?;
    }
    e.connect((start, "shape"), (bolt, "start"))?;
    e.connect((end, "shape"), (bolt, "end"))?;
    let plan = Plan::new(&e);
    gpu.measure();
    for steps in [1, 60] {
        let (mut card, mut processor) = (Vec::new(), Vec::new());
        let mut pieces = 0;
        for _ in 0..ROUNDS {
            let mut bolts = Bolts::new(&gpu);
            bolts.prepare(&plan);
            bolts.go(&plan, steps - 1);
            let begin = std::time::Instant::now();
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            bolts.record(&mut encoder, &plan, steps);
            gpu.queue.submit([encoder.finish()]);
            processor.push(begin.elapsed().as_secs_f64() * 1e3);
            card.extend(gpu.measured()?.passes.last().map(|p| p.ms));
            pieces = bolts.lines().map(|l| l.count).sum();
        }
        for (who, mut ms) in [("graphics card", card), ("processor", processor)] {
            ms.sort_by(f64::total_cmp);
            if let (Some(middle), Some(slowest)) = (ms.get(ms.len() / 2), ms.last()) {
                println!(
                    "{pieces} pieces of bolts, {who:<14} {middle:7.4} {:7.4} {slowest:7.4}",
                    ms[(99 * ms.len()).div_ceil(100) - 1]
                );
            }
        }
    }
    Ok(())
}
