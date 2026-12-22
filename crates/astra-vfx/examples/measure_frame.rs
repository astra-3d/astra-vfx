//! What a frame of an example costs, as large as the 3D view of a big window:
//! `cargo run --release -p astra-vfx --example measure_frame`.

use astra::render::wgpu;
use std::error::Error;
use std::time::Instant;

use vfx_draw::{Eye, Glow, Shown, Target};
use vfx_flow::Flow;
use vfx_gpu::{Gpu, Timer};
use vfx_model::examples::EXAMPLES;
use vfx_plan::Plan;

const SIZE: [u32; 2] = [1600, 1300];
/// Every so many steps are measured, by drawing them so often.
const EVERY: u32 = 60;
const AGAIN: u32 = 16;

fn main() -> Result<(), Box<dyn Error>> {
    let (gpu, name) = Gpu::headless()?;
    println!("{name}, milliseconds at {SIZE:?}: a step, drawing");
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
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
    let wait = || gpu.device.poll(wgpu::PollType::wait_indefinitely());
    for example in EXAMPLES {
        let plan = Plan::new(&(example.effect)());
        let Some(bounds) = plan.bounds().filter(|_| !plan.gas.is_empty()) else {
            continue;
        };
        let eye = Eye::framing(bounds);
        let mut flow = Flow::new(&gpu);
        flow.prepare(&plan);
        let mut glow = Glow::new(&gpu.device, format);
        let mut timer = Timer::new(&gpu, 16);
        for step in 1..=plan.steps.unwrap_or(200) {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let frame = plan.frame(flow.next());
            flow.record(&mut encoder, &frame, &[], plan.seed(), &mut timer);
            gpu.queue.submit([encoder.finish()]);
            let step_ms: f64 = timer.read(&gpu)?.iter().map(|(_, ms)| ms).sum();
            if step % EVERY != 0 {
                continue;
            }
            let volumes: Vec<_> = flow.volumes().collect();
            let mut draw = || {
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                let target = Target {
                    view: &view,
                    size: SIZE,
                };
                let shown = Shown {
                    volumes: &volumes,
                    ..Default::default()
                };
                glow.draw(&gpu.queue, &mut encoder, &target, eye, shown);
                gpu.queue.submit([encoder.finish()]);
            };
            // One wakes the card up, and many in a row leave no time for waiting.
            draw();
            wait()?;
            let begin = Instant::now();
            for _ in 0..AGAIN {
                draw();
            }
            wait()?;
            let ms = begin.elapsed().as_secs_f64() * 1e3 / f64::from(AGAIN);
            let cells = flow.filled()?[0][0] * 512;
            println!(
                "{:<13} {step:4} {cells:8} cells {step_ms:6.2} {ms:6.2}",
                example.name
            );
        }
    }
    Ok(())
}
