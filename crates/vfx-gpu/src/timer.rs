use wgpu::BufferUsages as Usage;

use crate::{Gpu, GpuError};

/// How long the graphics card works on each pass.
pub struct Timer {
    /// Missing where the card, or the device of the window, cannot tell the time.
    set: Option<wgpu::QuerySet>,
    names: Vec<&'static str>,
    room: usize,
}
impl Timer {
    /// With room for so many passes; those after them are not timed.
    #[must_use]
    pub fn new(gpu: &Gpu, passes: u32) -> Self {
        let can = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY);
        let set = can.then(|| {
            gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: passes.max(1) * 2,
            })
        });
        Self {
            set,
            names: Vec::new(),
            room: passes as usize,
        }
    }
    /// Begins a pass that is timed under this name.
    pub fn pass<'e>(
        &mut self,
        encoder: &'e mut wgpu::CommandEncoder,
        name: &'static str,
    ) -> wgpu::ComputePass<'e> {
        let first = self.names.len() as u32 * 2;
        let set = self.set.as_ref().filter(|_| self.names.len() < self.room);
        if set.is_some() {
            self.names.push(name);
        }
        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(name),
            timestamp_writes: set.map(|query_set| wgpu::ComputePassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(first),
                end_of_pass_write_index: Some(first + 1),
            }),
        })
    }
    /// Waits for the work that was handed in, gives the milliseconds of every pass and starts
    /// over. Empty where times cannot be measured.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn read(&mut self, gpu: &Gpu) -> Result<Vec<(&'static str, f64)>, GpuError> {
        let names = std::mem::take(&mut self.names);
        let Some(set) = self.set.as_ref().filter(|_| !names.is_empty()) else {
            return Ok(Vec::new());
        };
        // Only when the passes are done: in the same commands, Metal copies the times before
        // the last pass has written its end.
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Read(e.to_string()))?;
        let len = names.len() as u32;
        let ticks = gpu.buffer("pass times", len * 4, Usage::QUERY_RESOLVE);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(set, 0..len * 2, &ticks, 0);
        gpu.queue.submit([encoder.finish()]);
        let words = gpu.read(&ticks)?;
        let ms = f64::from(gpu.queue.get_timestamp_period()) / 1e6;
        let tick = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
        let (times, _) = words.as_chunks::<4>();
        let times = times
            .iter()
            .map(|&[a, b, c, d]| tick(c, d).saturating_sub(tick(a, b)) as f64 * ms);
        Ok(names.into_iter().zip(times).collect())
    }
}
