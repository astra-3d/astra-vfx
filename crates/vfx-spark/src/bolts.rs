//! Lightning on the graphics card.
//!
//! A bolt is a formula of its random number, its ends and its age, see `bolts.wgsl`. So
//! nothing goes on from step to step but the list of strikes that still glow, and that
//! follows from the plan as well.

use std::collections::VecDeque;

use bytemuck::{Pod, Zeroable};
use vfx_gpu::{Gpu, Kernel, Lines, Shader};
use vfx_plan::{BODIES, PackedBody, Plan, Strike};
use wgpu::BufferUsages as Usage;

use crate::list;

/// Pieces of the bolt itself, and of a fork with its twigs. These are in `bolts.wgsl` too.
pub(super) const MAIN: u32 = 256;
pub(super) const FORK: u32 = 64 + 4 * 16;
/// Forks of a bolt that divides as often as it can.
const FORKS: f32 = 24.;
/// Numbers of 32 bits that a piece takes.
const WORDS: u32 = 8;
/// The most pieces of one node. The newest strikes are kept.
const MOST: u32 = 1 << 20;

/// All lightning of an effect.
pub struct Bolts {
    gpu: Gpu,
    grow: Kernel,
    storms: Vec<Storm>,
    /// So many steps are done. None if the plan is new.
    steps: Option<u32>,
}
/// The strikes of one node.
struct Storm {
    living: VecDeque<Strike>,
    data: wgpu::Buffer,
    lists: [wgpu::Buffer; 3],
    count: u32,
    colors: Vec<[f32; 4]>,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct PackedStrike {
    pub(super) aim: [f32; 4],
    pub(super) seed: u32,
    pub(super) age: f32,
    pub(super) life: f32,
    pub(super) jagged: f32,
    pub(super) width: f32,
    pub(super) forks: u32,
    pub(super) body: u32,
    pub(super) bodies: u32,
}

impl Bolts {
    /// Without any yet.
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        let pieces = [BODIES, include_str!("bolts.wgsl")];
        Self {
            gpu: gpu.clone(),
            grow: Shader::new(gpu, "bolts", &pieces).kernel("grow", &[]),
            storms: Vec::new(),
            steps: None,
        }
    }
    /// Makes ready for a plan.
    pub fn prepare(&mut self, plan: &Plan) {
        let gpu = &self.gpu;
        self.storms.truncate(plan.bolts.len());
        while self.storms.len() < plan.bolts.len() {
            self.storms.push(Storm {
                living: VecDeque::new(),
                data: gpu.buffer("bolts", 64 * WORDS, Usage::empty()),
                lists: [true, false, false].map(|uniform| list(gpu, 256, uniform)),
                count: 0,
                colors: Vec::new(),
            });
        }
        for (storm, bolt) in self.storms.iter_mut().zip(&plan.bolts) {
            storm.colors.clone_from(&bolt.colors);
        }
        self.steps = None;
    }
    /// Shows what is there when so many steps are done. [`Self::prepare`] has to have seen
    /// the plan. Any number of steps can follow any other.
    pub fn go(&mut self, plan: &Plan, steps: u32) {
        if self.steps == Some(steps) {
            return;
        }
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, plan, steps);
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Records the same, which has to be handed in before the next one is recorded.
    pub fn record(&mut self, encoder: &mut wgpu::CommandEncoder, plan: &Plan, steps: u32) {
        let before = self.steps.replace(steps).filter(|b| *b <= steps);
        for (i, (storm, bolt)) in self.storms.iter_mut().zip(&plan.bolts).enumerate() {
            let oldest = steps.saturating_sub(bolt.longest);
            if before.is_none() {
                storm.living.clear();
            }
            for step in before.unwrap_or(0).max(oldest)..steps {
                storm.living.extend(plan.strikes(i, step));
            }
            storm.living.retain(|s| s.age(steps).is_some());
            self.gpu.work_for(Some(bolt.id.0));
            storm.record(&self.gpu, &self.grow, encoder, steps);
        }
        self.gpu.work_for(None);
    }
    /// The bolts as they are now.
    pub fn lines(&self) -> impl Iterator<Item = Lines> {
        self.storms.iter().map(|s| Lines {
            data: s.data.clone(),
            count: s.count,
            colors: s.colors.clone(),
        })
    }
}
pub(super) fn forks(strike: &Strike) -> u32 {
    (strike.branches.clamp(0., 1.) * FORKS).round() as u32
}
impl Storm {
    fn record(&mut self, gpu: &Gpu, grow: &Kernel, encoder: &mut wgpu::CommandEncoder, steps: u32) {
        // As much for each as the largest needs, so that a piece knows its strike.
        let forks_ = self.living.iter().map(forks).max().unwrap_or_default();
        let pieces = MAIN + forks_ * FORK;
        while self.living.len() > (MOST / pieces) as usize {
            self.living.pop_front();
        }
        let strikes = self.living.len() as u32;
        self.count = strikes * pieces;
        if strikes == 0 {
            return;
        }
        // Grows in doubles, so soon it does not grow any more.
        let words = self.count * WORDS;
        if self.data.size() < u64::from(words) * 4 {
            self.data = gpu.buffer("bolts", words.next_power_of_two(), Usage::empty());
        }
        let mut bodies: Vec<PackedBody> = Vec::new();
        let packed = self.living.iter().map(|s| {
            let first = bodies.len() as u32;
            bodies.extend(s.ends.iter().chain(&s.colliders).map(PackedBody::new));
            PackedStrike {
                aim: [0.; 4],
                seed: s.seed,
                age: s.age(steps).unwrap_or(s.life),
                life: s.life,
                jagged: s.jagged,
                width: s.width,
                forks: forks(s),
                body: first,
                bodies: bodies.len() as u32 - first,
            }
        });
        let packed: Vec<_> = packed.collect();
        let head = [pieces, strikes, 0, 0];
        let lists: [&[u8]; 3] = [
            bytemuck::cast_slice(&head),
            bytemuck::cast_slice(&packed),
            bytemuck::cast_slice(&bodies),
        ];
        for (i, (buffer, data)) in self.lists.iter_mut().zip(lists).enumerate() {
            if buffer.size() < data.len() as u64 {
                *buffer = list(gpu, data.len(), i == 0);
            }
            gpu.queue.write_buffer(buffer, 0, data);
        }
        let whole = wgpu::Buffer::as_entire_buffer_binding;
        let [head, strikes_, bodies] = self.lists.each_ref().map(whole);
        let data = [
            (0, head),
            (1, whole(&self.data)),
            (2, strikes_),
            (3, bodies),
        ];
        let pass = &mut gpu.compute(encoder, "grow");
        grow.grid(pass, &grow.bind(&data), [pieces.div_ceil(64), strikes]);
    }
}
