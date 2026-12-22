//! How fast the ground is: `cargo run --release -p vfx-gpu --example measure_gpu`.
use vfx_gpu::{Gpu, Scan, Sort, Timer};
use wgpu::BufferUsages as Usage;

const ROUNDS: usize = 30;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (gpu, name) = Gpu::headless()?;
    println!("{name}, middle and slowest of {ROUNDS} rounds, in milliseconds");
    for millions in [1, 4] {
        let len = millions << 20;
        let keys: Vec<u32> = (0..len).map(|i: u32| i.wrapping_mul(0x9e37_79b9)).collect();
        let fresh = gpu.upload("fresh", &keys, Usage::empty());
        let [keys, values, sums] =
            ["keys", "values", "sums"].map(|l| gpu.buffer(l, len, Usage::empty()));
        let count = gpu.upload("count", &[len], Usage::empty());
        let count = || count.as_entire_buffer_binding();
        let scan = Scan::new(&gpu, &sums, count(), len);
        let sort = |bits| Sort::new(&gpu, [&keys, &values], count(), len, bits);
        let (short, long) = (sort(16), sort(32));
        let mut timer = Timer::new(&gpu, 3);
        let mut times: Vec<(&str, Vec<f64>)> = Vec::new();
        for _ in 0..ROUNDS {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            scan.run(&mut timer.pass(&mut encoder, "sums"));
            encoder.copy_buffer_to_buffer(&fresh, 0, &keys, 0, None);
            short.run(&mut timer.pass(&mut encoder, "sort, 16 bits"));
            encoder.copy_buffer_to_buffer(&fresh, 0, &keys, 0, None);
            long.run(&mut timer.pass(&mut encoder, "sort, 32 bits"));
            gpu.queue.submit([encoder.finish()]);
            for (i, (name, ms)) in timer.read(&gpu)?.into_iter().enumerate() {
                if i == times.len() {
                    times.push((name, Vec::new()));
                }
                times[i].1.push(ms);
            }
        }
        if times.is_empty() {
            println!("this graphics card cannot measure times");
        }
        for (name, mut ms) in times {
            ms.sort_by(f64::total_cmp);
            println!(
                "{millions} Mi  {name:<14} {:7.2} {:7.2}",
                ms[ROUNDS / 2],
                ms[ROUNDS - 1]
            );
        }
    }
    Ok(())
}
