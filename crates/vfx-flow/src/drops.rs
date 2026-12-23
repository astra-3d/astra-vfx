//! Matter from particles and lines of other solvers.

use bytemuck::{Pod, Zeroable};
use vfx_gpu::{Gpu, Kernel, Lines, Points, Shader};
use vfx_plan::{Feed, NodeId};
use wgpu::{Buffer, BufferUsages as Usage, ComputePass};

use crate::{ALL, CELLS, GRID, Half, STEP_};

/// The result of a node of another solver, from which matter can come.
#[derive(Clone, Debug)]
pub enum Given {
    /// Particles.
    Points(Points),
    /// Lines.
    Lines(Lines),
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Head {
    first: u32,
    mask: u32,
    count: u32,
    size: f32,
    amount: f32,
    heat: f32,
    fuel: f32,
    gap: u32,
}
/// Only there for a gas that needs it, as it has a number for each cell.
pub struct Drops {
    announce: Kernel,
    fall: Kernel,
    soak: Kernel,
    wet: Buffer,
    heads: Vec<Buffer>,
    /// What is used in this step: numbers, data and how many groups.
    now: Vec<(Buffer, u32)>,
}
impl Drops {
    pub fn new(gpu: &Gpu, blocks: u32) -> Self {
        let shader = Shader::new(
            gpu,
            "drops",
            &[GRID, STEP_, include_str!("shaders/drops.wgsl")],
        );
        let [announce, fall, soak] =
            ["announce", "fall", "soak"].map(|entry| shader.kernel(entry, &[]));
        Self {
            announce,
            fall,
            soak,
            wet: gpu.buffer("marks of drops", blocks * CELLS, Usage::empty()),
            heads: Vec::new(),
            now: Vec::new(),
        }
    }
    /// Notes what comes in a step.
    pub fn upload(&mut self, gpu: &Gpu, feeds: &[Feed], given: &[(NodeId, Given)]) {
        self.now.clear();
        for feed in feeds.iter().filter(|f| f.amount > 0.) {
            for (_, given) in given.iter().filter(|(id, _)| feed.from.contains(id)) {
                let mut head = Head {
                    first: 0,
                    mask: u32::MAX,
                    count: 0,
                    size: 0.,
                    amount: feed.amount,
                    heat: feed.heat,
                    fuel: feed.fuel,
                    gap: 0,
                };
                let data = match given {
                    Given::Points(p) => {
                        (head.first, head.mask) = (p.first, p.capacity - 1);
                        (head.count, head.size) = (p.count, p.size.max(1e-6));
                        &p.data
                    }
                    Given::Lines(l) => {
                        head.count = l.count;
                        &l.data
                    }
                };
                if head.count == 0 {
                    continue;
                }
                let at = self.now.len();
                if self.heads.len() == at {
                    let words = size_of::<Head>() as u32 / 4;
                    self.heads.push(gpu.buffer("drops", words, Usage::UNIFORM));
                }
                gpu.queue
                    .write_buffer(&self.heads[at], 0, bytemuck::bytes_of(&head));
                let groups = head.count.div_ceil(64).min(65_535);
                self.now.push((data.clone(), groups));
            }
        }
    }
    /// Before the map is made.
    pub fn announce(&self, pass: &mut ComputePass<'_>, step: &Buffer, marks: &Buffer) {
        for ((data, groups), head) in self.now.iter().zip(&self.heads) {
            let buffers = [(0, step), (1, head), (2, data), (3, marks)];
            let data = buffers.map(|(i, b)| (i, b.as_entire_buffer_binding()));
            self.announce
                .times(pass, &self.announce.bind(&data), *groups);
        }
    }
    /// When matter has moved.
    pub fn fall(&self, pass: &mut ComputePass<'_>, step: &Buffer, half: &Half) {
        for ((data, groups), head) in self.now.iter().zip(&self.heads) {
            let wet = (5, &self.wet);
            let buffers = [(0, step), (1, head), (2, data), (4, &half.map), wet];
            let data = buffers.map(|(i, b)| (i, b.as_entire_buffer_binding()));
            self.fall.times(pass, &self.fall.bind(&data), *groups);
            let buffers = [(0, step), (1, head), wet, (6, &half.matter)];
            let data = buffers.map(|(i, b)| (i, b.as_entire_buffer_binding()));
            self.soak
                .run(pass, &self.soak.bind(&data), &half.groups, ALL);
        }
    }
}
