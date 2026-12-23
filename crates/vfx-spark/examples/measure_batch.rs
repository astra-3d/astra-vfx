//! Offline simulation benchmark. No frame waits for the device. Read timings between rounds.
use std::{sync::Arc, time::Instant};
use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, Value};
use vfx_plan::Plan;
use vfx_spark::{Batch, Instance, Limits};

fn asset(id: usize, rate: f32, exact: bool) -> Arc<Plan> {
    let mut effect = Effect::new("Many");
    effect.seed = id as u32;
    let [a, b, c, d] = [Kind::Shape, Kind::Source, Kind::Particles, Kind::Push]
        .map(|kind| effect.add(kind, kind.name()).unwrap());
    for (node, key, n) in [
        (c, "rate", rate),
        (c, "life", 1.),
        (b, "speed", 2.),
        (d, "x", id as f32 / 100.),
    ] {
        effect.set(node, key, Value::Number(n)).unwrap();
    }
    if exact {
        effect.set(c, "variety", Value::Number(0.)).unwrap();
    }
    effect.connect((a, "shape"), (b, "shapes")).unwrap();
    effect.connect((b, "source"), (c, "sources")).unwrap();
    effect.connect((d, "force"), (c, "forces")).unwrap();
    Arc::new(Plan::new(&effect))
}

fn report(name: &str, mut values: Vec<f64>) {
    if values.is_empty() {
        println!("{name} unavailable");
        return;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    println!(
        "{name} median {:.4} p99 {:.4} worst {:.4} ms",
        values[(n - 1) / 2],
        values[(99 * n).div_ceil(100) - 1],
        values[n - 1]
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (gpu, name) = Gpu::headless()?;
    println!("{name}, simulation only, one force");
    if std::env::args().any(|a| a == "--live") {
        return live(&gpu);
    }
    println!("3 rounds of 500 steps");
    let varied = std::env::args().any(|a| a == "--distinct");
    for count in [0, 1, 100, 300, 1000] {
        let rate = if count == 300 { 656. } else { 196. };
        let assets: Vec<_> = (0..if varied { count.max(1) } else { 1 })
            .map(|n| asset(n, rate, false))
            .collect();
        let mut batch = Batch::new(&gpu, &assets, Limits::default()).unwrap();
        let mut inputs: Vec<_> = (0..count)
            .map(|index| Instance {
                slot: index as u32,
                asset: (index % assets.len()) as u32,
                target: 0,
                serial: 1,
            })
            .collect();
        let mut cpu = Vec::with_capacity(1500);
        let mut card = Vec::with_capacity(1500);
        let mut low = u32::MAX;
        let mut high = 0;
        for target in 1..=1000 {
            for input in &mut inputs {
                input.target = target;
            }
            batch.update(&inputs);
        }
        for round in 0..3 {
            gpu.measure();
            for target in 1..=500 {
                for input in &mut inputs {
                    input.target = 1000 + round * 500 + target;
                }
                let start = Instant::now();
                let stats = batch.update(&inputs);
                cpu.push(start.elapsed().as_secs_f64() * 1000.);
                assert_eq!(stats.running, count as u32);
                assert_eq!(stats.dispatches, u32::from(count != 0));
                low = low.min(stats.points);
                high = high.max(stats.points);
            }
            card.extend(gpu.measured()?.passes.into_iter().map(|p| p.ms));
        }
        println!(
            "{count} instances, {} assets, {low} to {high} candidates",
            assets.len()
        );
        report("CPU", cpu);
        report("GPU", card);
    }
    Ok(())
}

// Step ten has 200 * 670 + 100 * 660 particles. Without variation even
// the shortest life exceeds ten steps. Check the records outside timing.
fn live(gpu: &Gpu) -> Result<(), Box<dyn std::error::Error>> {
    let plans = [asset(0, 4020., true), asset(1, 3960., true)];
    let ground = std::env::args().any(|a| a == "--ground");
    let field = ground.then(|| {
        vfx_spark::HeightField::new(513, 2., |x, z| Some(((x + z) % 3) as f32 * 0.02)).unwrap()
    });
    let mut batch = Batch::with_ground(gpu, &plans, Limits::default(), field.as_ref()).unwrap();
    let mut controls = Vec::new();
    if ground {
        println!("513 by 513 height field, 2 metre spacing");
        for slot in 0..300 {
            let offset = [
                8. + (slot % 20) as f32 * 48.,
                0.1,
                8. + (slot / 20) as f32 * 48.,
            ];
            controls.push(
                vfx_spark::Inputs::default()
                    .ground(offset, [0., 0., 0., 1.])
                    .unwrap(),
            );
        }
    }
    let mut requests: Vec<_> = (0..300)
        .map(|slot| Instance {
            slot,
            asset: u32::from(slot >= 200),
            target: 1,
            serial: 0,
        })
        .collect();
    let mut cpu = Vec::new();
    let mut card = Vec::new();
    for round in 0..=3 {
        gpu.measure();
        for repeat in 0..100 {
            for step in 1..=10 {
                for request in &mut requests {
                    request.serial = 100 * round + repeat;
                    request.target = step;
                }
                let begin = Instant::now();
                let stats = batch.advance_with(&requests, &controls);
                batch.publish(|_| true);
                let elapsed = begin.elapsed();
                assert_eq!(stats.dispatches, 1);
                if step == 10 {
                    assert_eq!(stats.points, 200_000);
                    if round > 0 {
                        cpu.push(elapsed.as_secs_f64() * 1000.);
                    }
                }
            }
        }
        let measured = gpu.measured()?;
        if round == 0 {
            let groups = batch.groups();
            let ranges = gpu.read_first(groups.ranges, groups.count * 8)?;
            let points = gpu.read(groups.points)?;
            let mut live = 0;
            for r in ranges.as_chunks::<8>().0 {
                for slot in r[2]..r[2] + r[3] {
                    let at = slot as usize * 8;
                    let age = f32::from_bits(points[at + 3]);
                    let life = f32::from_bits(points[at + 7]);
                    live += usize::from(age >= 0. && age < life);
                }
            }
            assert_eq!(live, 200_000);
        } else if !measured.passes.is_empty() {
            assert_eq!(measured.passes.len(), 1000);
            card.extend(measured.passes.iter().skip(9).step_by(10).map(|p| p.ms));
        }
    }
    println!("300 instances, 200000 live, step ten, three rounds of 100 samples");
    report("CPU", cpu);
    report("GPU", card);
    Ok(())
}
