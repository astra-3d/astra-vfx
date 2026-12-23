//! Particles and lightning on the graphics card.
//!
//! **A ring instead of a list of free places.** Particles are numbered as they start, and
//! number `n` lies at `n % capacity`. As all that start together have died by the same step,
//! the living ones are always one stretch of the ring, whose ends the processor knows from
//! the plan alone. So nothing is counted, searched or read back, and the memory never
//! has to be tidied up.

mod bolts;
mod pack;

pub use bolts::Bolts;

use std::collections::VecDeque;

use vfx_gpu::{Gpu, Kernel, Points, Shader, WEIGHT};
use vfx_plan::{BODIES, FORCES, Frame, Particles, Plan, Room, STEP};
use wgpu::BufferUsages as Usage;

/// Numbers of 32 bits that a particle takes.
const WORDS: u32 = 8;

/// How far [`Sparks::seek`] looks back for what is still alive.
const BACK: u32 = 3600;
/// The most steps it does again, and the most particles it moves for that, each step counted.
const AGAIN: u32 = 600;
const MOVED: u64 = 1 << 24;

/// All particles of an effect.
pub struct Sparks {
    gpu: Gpu,
    start: Kernel,
    move_: Kernel,
    pools: Vec<Pool>,
    /// The step that comes next.
    next: u32,
}

/// The particles of one node.
struct Pool {
    room: Room,
    data: wgpu::Buffer,
    lists: [wgpu::Buffer; 4],
    /// The number that the next particle gets.
    born: u32,
    /// Those that started together: when they are dead, and how many there are.
    living: VecDeque<(u32, u32)>,
    count: u32,
    /// Size, trail and variety.
    look: [f32; 3],
}

/// The step at which the oldest particle started that is alive at `step`, and how many of
/// each node started before.
fn oldest(plan: &Plan, step: u32) -> (u32, Vec<u32>) {
    let mut born = vec![0; plan.particles.len()];
    for s in step.saturating_sub(BACK)..step {
        if plan.frame(s).particles.iter().any(|p| p.end(s) >= step) {
            return (s, born);
        }
        count(plan, s, &mut born);
    }
    (step, born)
}
fn count(plan: &Plan, step: u32, born: &mut [u32]) {
    let frame = plan.frame(step);
    for ((born, room), p) in born.iter_mut().zip(&plan.particles).zip(&frame.particles) {
        *born = born.wrapping_add(p.fresh(room.capacity));
    }
}
/// How many steps can be done again by moving so many particles.
fn affordable(plan: &Plan, moved: u64) -> u32 {
    let room: u64 = (plan.particles.iter().map(|r| u64::from(r.capacity))).sum();
    (moved / room.max(1)).min(u64::from(AGAIN)) as u32
}

impl Sparks {
    /// Without any yet.
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        let pieces = [BODIES, FORCES, WEIGHT, include_str!("step.wgsl")];
        let shader = Shader::new(gpu, "sparks", &pieces);
        Self {
            gpu: gpu.clone(),
            start: shader.kernel("start", &[]),
            move_: shader.kernel("move_", &[]),
            pools: Vec::new(),
            next: 0,
        }
    }
    /// The step that comes next. It is 0 after [`Self::restart`].
    #[must_use]
    pub fn next(&self) -> u32 {
        self.next
    }
    /// Goes back to the beginning, where there is nothing.
    pub fn restart(&mut self) {
        self.next = 0;
        for pool in &mut self.pools {
            pool.living.clear();
            pool.count = 0;
            pool.born = 0;
        }
    }
    /// Makes room for a plan. Particles whose room stays as large as it was live on.
    pub fn prepare(&mut self, plan: &Plan) {
        let mut old = std::mem::take(&mut self.pools);
        for room in &plan.particles {
            self.gpu.work_for(Some(room.id.0));
            let same = |p: &Pool| p.room.id == room.id && p.room.capacity == room.capacity;
            let kept = old.iter().position(same).map(|i| old.swap_remove(i));
            let mut pool = kept.unwrap_or_else(|| Pool::new(&self.gpu, room));
            pool.room = room.clone();
            self.pools.push(pool);
        }
        self.gpu.work_for(None);
    }
    /// Goes straight to a step of a plan, with the particles that playing would have led to.
    ///
    /// A particle depends only on what happened since it started, so nothing is done again
    /// but the steps since the oldest one that is still alive did. If even that is too much
    /// for one frame, nothing happens and the answer is no.
    pub fn seek(&mut self, plan: &Plan, step: u32) -> bool {
        let from = oldest(plan, step);
        if step - from.0 > affordable(plan, MOVED) {
            return false;
        }
        self.go(plan, from, step);
        true
    }
    /// Goes straight to a step in any case. Where [`Self::seek`] would give up, more is done
    /// at once, and if that is still too little, the oldest particles are missing at first.
    pub fn jump(&mut self, plan: &Plan, step: u32) {
        let (mut from, mut born) = oldest(plan, step);
        let first = step.saturating_sub(affordable(plan, MOVED * 16));
        while from < first {
            count(plan, from, &mut born);
            from += 1;
        }
        self.go(plan, (from, born), step);
    }
    fn go(&mut self, plan: &Plan, (from, born): (u32, Vec<u32>), step: u32) {
        self.prepare(plan);
        self.restart();
        self.next = from;
        for (pool, born) in self.pools.iter_mut().zip(born) {
            pool.born = born;
        }
        while self.next < step {
            self.step(plan);
        }
    }
    /// Does the next step. [`Self::prepare`] has to have seen the plan.
    pub fn step(&mut self, plan: &Plan) {
        let step = self.next;
        let frame = plan.frame(step);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, &frame, plan.seed());
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Records the next step, which has to be handed in before the one after it is recorded.
    pub fn record(&mut self, encoder: &mut wgpu::CommandEncoder, frame: &Frame, seed: u32) {
        for (pool, particles) in self.pools.iter_mut().zip(&frame.particles) {
            debug_assert_eq!(pool.room.id, particles.id);
            let fresh = pool.age(self.next, particles);
            pool.look = [particles.size, particles.trail, particles.variety];
            if pool.count == 0 {
                continue;
            }
            self.gpu.work_for(Some(particles.id.0));
            let pass = &mut self.gpu.compute(encoder, "fly");
            let packed = pack::pack(particles, fresh, pool.count);
            let head = pack::Step {
                time: frame.time,
                dt: STEP,
                seed: seed ^ particles.id.0.wrapping_mul(0x9e37_79b9),
                mask: pool.room.capacity - 1,
                first: pool.first(),
                count: pool.count,
                fresh,
                colliders: particles.colliders.len() as u32,
                forces: particles.forces.len() as u32,
                sources: particles.sources.len() as u32,
                life: particles.life,
                bounce: particles.bounce,
                variety: particles.variety,
                gaps: [0; 3],
            };
            let lists: [&[u8]; 4] = [
                bytemuck::bytes_of(&head),
                bytemuck::cast_slice(&packed.bodies),
                bytemuck::cast_slice(&packed.sources),
                bytemuck::cast_slice(&packed.forces),
            ];
            for (i, (buffer, data)) in pool.lists.iter_mut().zip(lists).enumerate() {
                // Only an edit makes these lists longer, not playing.
                if buffer.size() < data.len() as u64 {
                    *buffer = list(&self.gpu, data.len(), i == 0);
                }
                self.gpu.queue.write_buffer(buffer, 0, data);
            }
            let whole = wgpu::Buffer::as_entire_buffer_binding;
            let [head, bodies, sources, forces] = pool.lists.each_ref().map(whole);
            if fresh > 0 {
                let data = [
                    (0, head.clone()),
                    (1, whole(&pool.data)),
                    (2, bodies.clone()),
                    (3, sources),
                ];
                let data = self.start.bind(&data);
                self.start.times(pass, &data, fresh.div_ceil(64));
            }
            let data = [(0, head), (1, whole(&pool.data)), (2, bodies), (4, forces)];
            let data = self.move_.bind(&data);
            self.move_.times(pass, &data, pool.count.div_ceil(64));
        }
        self.gpu.work_for(None);
        self.next += 1;
    }
    /// The particles as they are after the last step.
    pub fn points(&self) -> impl Iterator<Item = Points> {
        self.pools.iter().map(|pool| Points {
            data: pool.data.clone(),
            capacity: pool.room.capacity,
            first: pool.first(),
            count: pool.count,
            size: pool.look[0],
            trail: pool.look[1],
            variety: pool.look[2],
            moment: self.next,
            colors: pool.room.colors.clone(),
        })
    }
}

fn list(gpu: &Gpu, bytes: usize, uniform: bool) -> wgpu::Buffer {
    let usage = if uniform {
        Usage::UNIFORM
    } else {
        Usage::empty()
    };
    let words = bytes.next_power_of_two().max(256) as u32 / 4;
    gpu.buffer("step of sparks", words, usage)
}

impl Pool {
    fn new(gpu: &Gpu, room: &Room) -> Self {
        Self {
            room: room.clone(),
            data: gpu.buffer("sparks", room.capacity * WORDS, Usage::empty()),
            lists: [true, false, false, false].map(|uniform| list(gpu, 256, uniform)),
            born: 0,
            living: VecDeque::new(),
            count: 0,
            look: [0.; 3],
        }
    }
    fn first(&self) -> u32 {
        self.born.wrapping_sub(self.count)
    }
    /// Lets those go that are dead, or for which there is no room, and starts new ones. Gives
    /// how many.
    fn age(&mut self, step: u32, particles: &Particles) -> u32 {
        while let Some((_, dead)) = self.living.pop_front_if(|(end, _)| *end <= step) {
            self.count -= dead;
        }
        let fresh = particles.fresh(self.room.capacity);
        let mut over = (self.count + fresh).saturating_sub(self.room.capacity);
        while over > 0 {
            let Some((_, oldest)) = self.living.front_mut() else {
                break;
            };
            let gone = over.min(*oldest);
            *oldest -= gone;
            over -= gone;
            self.count -= gone;
            if *oldest == 0 {
                self.living.pop_front();
            }
        }
        if fresh > 0 {
            self.living.push_back((particles.end(step), fresh));
            self.count += fresh;
            self.born = self.born.wrapping_add(fresh);
        }
        fresh
    }
}
