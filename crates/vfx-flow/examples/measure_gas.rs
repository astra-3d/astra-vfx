//! How fast smoke and fire are: `cargo run --release -p vfx-flow --example measure_gas`.

use std::collections::BTreeMap;
use std::error::Error;

use vfx_flow::Flow;
use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, Value};
use vfx_plan::Plan;

/// Steps that are measured, after those that fill the space.
const ROUNDS: usize = 30;

fn main() -> Result<(), Box<dyn Error>> {
    let (gpu, name) = Gpu::headless()?;
    println!("{name}, milliseconds in the middle and at most");
    for cell in [0.05, 0.03, 0.02] {
        let mut e = Effect::new("Fire");
        let shape = e.add(Kind::Shape, "Shape")?;
        let source = e.add(Kind::Source, "Source")?;
        let gas = e.add(Kind::Gas, "Gas")?;
        for (id, key, value) in [
            (shape, "width", 1.5),
            (shape, "height", 0.5),
            (shape, "depth", 1.5),
            (source, "heat", 2.),
            (source, "fuel", 2.),
            (gas, "cell", cell),
        ] {
            e.set(id, key, Value::Number(value))?;
        }
        e.connect((shape, "shape"), (source, "shapes"))?;
        e.connect((source, "source"), (gas, "sources"))?;
        let plan = Plan::new(&e);
        let mut flow = Flow::new(&gpu);
        flow.prepare(&plan);
        for _ in 0..90 {
            flow.step(&plan);
        }
        gpu.measure();
        let mut times: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        for _ in 0..ROUNDS {
            let begin = std::time::Instant::now();
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let frame = plan.frame(flow.next());
            flow.record(&mut encoder, &frame, &[], plan.seed());
            gpu.queue.submit([encoder.finish()]);
            let processor = begin.elapsed().as_secs_f64() * 1e3;
            times.entry("processor").or_default().push(processor);
            let passes = gpu.measured()?.passes;
            let all = passes.iter().map(|p| p.ms).sum();
            times.entry("graphics card").or_default().push(all);
            for pass in passes {
                times.entry(pass.name).or_default().push(pass.ms);
            }
        }
        let [blocks, wanted] = flow.filled()?[0];
        println!("{} cells ({blocks} blocks of {wanted})", blocks * 512);
        for (name, mut ms) in times {
            ms.sort_by(f64::total_cmp);
            println!(
                "  {name:<14} {:6.2} {:6.2}",
                ms[ms.len() / 2],
                ms[ms.len() - 1]
            );
        }
    }
    Ok(())
}
