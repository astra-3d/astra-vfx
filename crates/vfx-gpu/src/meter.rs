use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use wgpu::BufferUsages as Usage;

use crate::{Gpu, GpuError};

/// The most passes that are timed before [`Gpu::measured`] has to be asked: a set of times has
/// at most 4096, and each pass takes two.
const PASSES: usize = 2048;

/// A piece of work and how long it took.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    /// How often [`Gpu::next_round`] was called before.
    pub round: u32,
    /// For whom, as [`Gpu::work_for`] was told.
    pub owner: Option<u32>,
    /// What it was.
    pub name: &'static str,
    /// Milliseconds. For a pass, those that it adds to all before it.
    pub ms: f64,
}
/// Buffers with the same label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// When the last of them was made.
    pub round: u32,
    /// For whom.
    pub owner: Option<u32>,
    /// What they are for.
    pub label: String,
    /// How many were made.
    pub count: u32,
    /// All of them together.
    pub bytes: u64,
}
/// What was measured since the last time.
#[derive(Clone, Debug, Default)]
pub struct Measured {
    /// Passes on the graphics card. Empty where it cannot tell the time.
    pub passes: Vec<Work>,
    /// Work of the processor.
    pub spans: Vec<Work>,
    /// Buffers that were made.
    pub made: Vec<Made>,
    /// How many groups of bindings were made.
    pub binds: u32,
}

/// Counts and times all work, but only while somebody asks for it: otherwise it costs one look
/// at a flag.
#[derive(Debug, Default)]
pub(crate) struct Meter {
    is_on: AtomicBool,
    notes: Mutex<Notes>,
}
#[derive(Debug, Default)]
struct Notes {
    set: Option<wgpu::QuerySet>,
    round: u32,
    owner: Option<u32>,
    /// Their times are still on the card.
    passes: Vec<Work>,
    spans: Vec<Work>,
    made: BTreeMap<(Option<u32>, String), Made>,
    binds: u32,
}
impl Meter {
    fn notes(&self) -> Option<MutexGuard<'_, Notes>> {
        let is_on = self.is_on.load(Ordering::Relaxed);
        // Whoever panicked left at worst a note too few.
        is_on.then(|| self.notes.lock().unwrap_or_else(PoisonError::into_inner))
    }
    pub fn made(&self, label: &str, bytes: u64) {
        if let Some(mut notes) = self.notes() {
            let (owner, round) = (notes.owner, notes.round);
            let key = (owner, label.to_owned());
            let made = notes.made.entry(key).or_insert_with(|| Made {
                round,
                owner,
                label: label.to_owned(),
                count: 0,
                bytes: 0,
            });
            made.round = round;
            made.count += 1;
            made.bytes += bytes;
        }
    }
    pub fn bound(&self) {
        if let Some(mut notes) = self.notes() {
            notes.binds += 1;
        }
    }
    /// Where a pass writes its beginning and its end.
    fn place(&self, name: &'static str) -> Option<(wgpu::QuerySet, u32)> {
        let mut notes = self.notes()?;
        let set = notes.set.clone()?;
        if notes.passes.len() == PASSES {
            return None;
        }
        let at = notes.passes.len() as u32 * 2;
        let (round, owner) = (notes.round, notes.owner);
        notes.passes.push(Work {
            round,
            owner,
            name,
            ms: 0.,
        });
        Some((set, at))
    }
}

/// Work of the processor that is timed until this is dropped.
#[must_use]
pub struct Span<'a> {
    meter: &'a Meter,
    name: &'static str,
    begin: Option<Instant>,
}
impl Drop for Span<'_> {
    fn drop(&mut self) {
        if let (Some(begin), Some(mut notes)) = (self.begin, self.meter.notes()) {
            let (round, owner) = (notes.round, notes.owner);
            notes.spans.push(Work {
                round,
                owner,
                name: self.name,
                ms: begin.elapsed().as_secs_f64() * 1e3,
            });
        }
    }
}

impl Gpu {
    /// Begins to measure, on this handle and all others that were cloned from it or will be.
    pub fn measure(&self) {
        let can = wgpu::Features::TIMESTAMP_QUERY;
        let set = self.device.features().contains(can).then(|| {
            self.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("times of passes"),
                ty: wgpu::QueryType::Timestamp,
                count: PASSES as u32 * 2,
            })
        });
        self.meter.is_on.store(true, Ordering::Relaxed);
        if let Some(mut notes) = self.meter.notes() {
            *notes = Notes {
                set,
                ..Notes::default()
            };
        }
    }
    /// What is measured from now on belongs to the next round, such as a frame.
    pub fn next_round(&self) {
        if let Some(mut notes) = self.meter.notes() {
            notes.round += 1;
        }
    }
    /// What is measured from now on is for this one, such as a node.
    pub fn work_for(&self, owner: Option<u32>) {
        if let Some(mut notes) = self.meter.notes() {
            notes.owner = owner;
        }
    }
    /// Times the processor until the answer is dropped.
    pub fn span(&self, name: &'static str) -> Span<'_> {
        let is_on = self.meter.is_on.load(Ordering::Relaxed);
        Span {
            meter: &self.meter,
            name,
            begin: is_on.then(Instant::now),
        }
    }
    /// Begins a pass that computes.
    pub fn compute<'e>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        name: &'static str,
    ) -> wgpu::ComputePass<'e> {
        let place = self.meter.place(name);
        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(name),
            timestamp_writes: place
                .as_ref()
                .map(|(set, at)| wgpu::ComputePassTimestampWrites {
                    query_set: set,
                    beginning_of_pass_write_index: Some(*at),
                    end_of_pass_write_index: Some(at + 1),
                }),
        })
    }
    /// Begins a pass that draws into pictures, each with what happens to it first.
    pub fn draw<'e, const N: usize>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        name: &'static str,
        views: [(&wgpu::TextureView, wgpu::LoadOp<wgpu::Color>); N],
    ) -> wgpu::RenderPass<'e> {
        self.draw_deep(encoder, name, views, None, None)
    }
    /// The same with a picture of depth, which is 0 far away. It is cleared before, and only
    /// kept if that is said. With `samples`, a picture with several samples for each pixel, all is
    /// drawn there, and the view gets their mean. Then the view has to be cleared first.
    pub fn draw_deep<'e, const N: usize>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        name: &'static str,
        views: [(&wgpu::TextureView, wgpu::LoadOp<wgpu::Color>); N],
        depth: Option<(&wgpu::TextureView, wgpu::StoreOp)>,
        samples: Option<&wgpu::TextureView>,
    ) -> wgpu::RenderPass<'e> {
        let place = self.meter.place(name);
        let views = views.map(|(view, load)| {
            // With more samples, only their mean is kept.
            let (view, mean) = match samples {
                Some(all) => (all, Some(view)),
                None => (view, None),
            };
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: mean,
                ops: wgpu::Operations {
                    load,
                    store: match mean {
                        Some(_) => wgpu::StoreOp::Discard,
                        None => wgpu::StoreOp::Store,
                    },
                },
            })
        });
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(name),
            color_attachments: &views,
            depth_stencil_attachment: depth.map(|(view, store)| {
                wgpu::RenderPassDepthStencilAttachment {
                    view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.),
                        store,
                    }),
                    stencil_ops: None,
                }
            }),
            timestamp_writes: place
                .as_ref()
                .map(|(set, at)| wgpu::RenderPassTimestampWrites {
                    query_set: set,
                    beginning_of_pass_write_index: Some(*at),
                    end_of_pass_write_index: Some(at + 1),
                }),
            ..Default::default()
        })
    }
    /// Waits for the work that was handed in and gives all that was measured since the last
    /// time.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn measured(&self) -> Result<Measured, GpuError> {
        let Some(mut notes) = self.meter.notes() else {
            return Ok(Measured::default());
        };
        let mut out = Measured {
            passes: std::mem::take(&mut notes.passes),
            spans: std::mem::take(&mut notes.spans),
            made: std::mem::take(&mut notes.made).into_values().collect(),
            binds: std::mem::take(&mut notes.binds),
        };
        let set = notes.set.clone();
        drop(notes);
        let Some(set) = set.filter(|_| !out.passes.is_empty()) else {
            return Ok(out);
        };
        // Only when the passes are done: in the same commands, Metal copies the times before
        // the last pass has written its end.
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Read(e.to_string()))?;
        let len = out.passes.len() as u32;
        let ticks = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("times of passes"),
            size: u64::from(len) * 16,
            usage: Usage::QUERY_RESOLVE | Usage::COPY_SRC,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(&set, 0..len * 2, &ticks, 0);
        self.queue.submit([encoder.finish()]);
        let words = self.read(&ticks)?;
        let ms = f64::from(self.queue.get_timestamp_period()) / 1e6;
        let tick = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
        // A pass can begin before the one ahead of it is done, and then waits for it. Only what
        // it adds to the end of all before it is its own, so that the sum is the time that
        // really went by.
        let mut done = 0;
        for (pass, [a, b, c, d]) in out.passes.iter_mut().zip(words.as_chunks::<4>().0) {
            let (begin, end) = (tick(*a, *b).max(done), tick(*c, *d));
            pass.ms = end.saturating_sub(begin) as f64 * ms;
            done = done.max(end);
        }
        Ok(out)
    }
}
