//! Many emitters on one device. The caller supplies stable slot numbers in priority order.

use bytemuck::{Pod, Zeroable};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use vfx_gpu::{DrawRange, Gpu, Groups, Kernel, Shader, WEIGHT};
use vfx_plan::{BODIES, FORCES, Frame, PackedBody, Plan, STEP, Strike, whole};
use wgpu::{BindGroup, Buffer, BufferUsages as Usage, CommandEncoder};

use crate::{
    HeightField, Inputs, age,
    bolts::{FORK, MAIN, PackedStrike, forks},
    pack::{self, Packed, Step},
};

const PAGE: u32 = 64;
const ROWS: u32 = 24;

/// Pool sizes, all reserved when the batch is made.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Number of independent clocks, at most 2048.
    pub instances: u32,
    /// Pages of 64 points, at most 32768.
    pub pages: u32,
    /// Pages with up to 24 history samples per point, at most 2048.
    pub trails: u32,
    /// Groups of 64 lightning pieces, at most 8192.
    pub lines: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            instances: 1024,
            pages: 8192,
            trails: 1024,
            lines: 2048,
        }
    }
}

/// An emitter requested for this frame. A reused slot must have a new serial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    /// Index in the fixed pool.
    pub slot: u32,
    /// Changes on restart.
    pub serial: u64,
    /// Plan index.
    pub asset: u32,
    /// Number of complete steps wanted.
    pub target: u32,
}

/// Numbers known on the CPU without waiting for the GPU.
#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    /// Instances admitted this step.
    pub running: u32,
    /// Instances refused for lack of room or invalid requests.
    pub dropped: u32,
    /// Candidate particles including those with shorter lives.
    pub points: u32,
    /// Pieces of lightning.
    pub pieces: u32,
    /// Compute dispatches.
    pub dispatches: u32,
    /// Whether more steps are needed to reach the requested moment.
    pub behind: bool,
}

/// Appearance of a live emitter. Rows and times follow vfx_gpu::Path.
#[derive(Default, Clone, Copy, Debug)]
pub struct Appearance {
    /// Complete steps already simulated.
    pub step: u32,
    /// Number of candidate particles or line pieces in this slot.
    pub count: u32,
    /// Diameter in metres.
    pub size: f32,
    /// Amount of variation.
    pub variety: f32,
    /// Trail length in seconds.
    pub trail: f32,
    /// History samples per particle.
    pub rows: u32,
    /// Last row written.
    pub newest: u32,
    /// Time since the last sample.
    pub since: f32,
    /// Time between samples.
    pub apart: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Work {
    params: Step,
    source: u32,
    force: u32,
    body: u32,
    rows: u32,
    row: u32,
    due: u32,
    side: u32,
    moving: u32,
    turn: [f32; 4],
    ground: [f32; 4],
    axes: [f32; 4],
}

struct Asset {
    plan: Arc<Plan>,
    fixed: Option<Frame>,
    template: Option<Strike>,
}

#[derive(Default)]
struct State {
    key: Option<(u64, u32, u32)>,
    requested: bool,
    work: Option<u32>,
    step: u32,
    living: VecDeque<(u32, u32)>,
    born: u32,
    count: u32,
    first_lane: u32,
    pages: VecDeque<(u32, Option<u32>)>,
    look: Appearance,
    strikes: VecDeque<Strike>,
}

struct Pool {
    free: Vec<u32>,
    paths: Vec<u32>,
}
impl Pool {
    fn trim(&mut self, state: &mut State, n: usize) {
        for (page, trail) in state.pages.drain(..n) {
            self.free.push(page);
            self.paths.extend(trail);
        }
    }
    fn release(&mut self, state: &mut State) {
        self.trim(state, state.pages.len());
        state.living.clear();
        state.strikes.clear();
        state.key = None;
        state.work = None;
        state.born = 0;
        state.count = 0;
        state.first_lane = 0;
        state.step = 0;
        state.look = Appearance::default();
    }
    fn fill(&mut self, state: &mut State) {
        let pages = (state.first_lane + state.count).div_ceil(PAGE) as usize;
        while state.pages.len() < pages {
            let trail = (state.look.rows > 0).then(|| self.paths.pop().unwrap());
            state.pages.push_back((self.free.pop().unwrap(), trail));
        }
    }
}

#[derive(Clone, Copy)]
struct Prepared {
    step: u32,
    end: u32,
    births: u32,
    look: Appearance,
    work: Work,
}

struct Data {
    prepared: Vec<Option<Prepared>>,
    work: Vec<Work>,
    ranges: Vec<[u32; 5]>,
    draw: Vec<DrawRange>,
    packed: Packed,
    strikes: Vec<PackedStrike>,
    limbs: Vec<[u32; 2]>,
}

// Small input lists often repeat for thousands of ticks. Keep the exact
// bytes, including offsets and birth counts. A larger write invalidates
// the snapshot without growing it.
struct Snapshot(Vec<u8>);

impl Snapshot {
    fn new() -> Self {
        Self(Vec::with_capacity(32 * 1024))
    }

    fn changed(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || self.0 == bytes {
            return false;
        }
        self.0.clear();
        if bytes.len() <= self.0.capacity() {
            self.0.extend_from_slice(bytes);
        }
        true
    }
}

struct Card {
    previous: [Snapshot; 3],
    data: Buffer,
    history: Buffer,
    lines: Buffer,
    colors: Buffer,
    draw: Buffer,
    work: Buffer,
    ranges: Buffer,
    bodies: Buffer,
    sources: Buffer,
    forces: Buffer,
    strikes: Buffer,
    limbs: Buffer,
    fly: (Kernel, BindGroup),
    flash: (Kernel, BindGroup),
}

/// A fixed allocation for one particle or lightning emitter per plan.
pub struct Batch {
    gpu: Gpu,
    limits: Limits,
    assets: Vec<Asset>,
    states: Vec<State>,
    active: Vec<u32>,
    next: Vec<u32>,
    pool: Pool,
    data: Data,
    published: u32,
    pending: AtomicBool,
    card: Card,
    grid: Option<(u32, f32)>,
}

fn table<T: Pod>(gpu: &Gpu, name: &str, count: u32) -> Buffer {
    gpu.buffer(
        name,
        count.max(1) * (size_of::<T>() as u32 / 4),
        Usage::empty(),
    )
}

impl Card {
    fn new(gpu: &Gpu, limits: Limits, palettes: &[[f32; 4]], field: Option<&HeightField>) -> Self {
        let Limits {
            instances,
            pages,
            trails,
            lines: groups,
        } = limits;
        let data = table::<[u32; 8]>(gpu, "points", pages * PAGE);
        let history = table::<[f32; 3]>(gpu, "paths", trails * PAGE * ROWS);
        let lines = table::<[u32; 8]>(gpu, "lines", groups * PAGE);
        let colors = gpu.upload("palettes", bytemuck::cast_slice(palettes), Usage::empty());
        let draw = table::<DrawRange>(gpu, "draw ranges", pages + trails * (ROWS - 1) + groups);
        let work = table::<Work>(gpu, "emitters", instances);
        let ranges = table::<[u32; 5]>(gpu, "ranges", pages);
        let bodies = table::<PackedBody>(gpu, "bodies", instances * 136 + groups / 4 * 10);
        let sources = table::<pack::PackedSource>(gpu, "sources", instances * 8);
        let forces = table::<vfx_plan::PackedForce>(gpu, "forces", instances * 8);
        let strikes = table::<PackedStrike>(gpu, "strikes", groups / 4);
        let limbs = table::<[u32; 2]>(gpu, "limbs", groups);
        let heights = field.map_or(&[0.][..], |f| &f.heights[..]);
        let land = gpu.upload(
            "height field",
            bytemuck::cast_slice(heights),
            Usage::empty(),
        );
        let fly = Shader::new(
            gpu,
            "many sparks",
            &[
                BODIES,
                FORCES,
                WEIGHT,
                include_str!("motion.wgsl"),
                include_str!("batch.wgsl"),
                include_str!("ground.wgsl"),
            ],
        )
        .kernel("fly", &[("HAS_GROUND", f64::from(field.is_some()))]);
        let flash = Shader::new(
            gpu,
            "many bolts",
            &[
                BODIES,
                include_str!("bolts.wgsl"),
                include_str!("batch_bolts.wgsl"),
            ],
        )
        .kernel("flash", &[]);
        let all = Buffer::as_entire_buffer_binding;
        let points = fly.bind(&[
            (0, all(&work)),
            (1, all(&data)),
            (2, all(&bodies)),
            (3, all(&sources)),
            (4, all(&forces)),
            (5, all(&ranges)),
            (6, all(&history)),
            (7, all(&land)),
        ]);
        let bolts = flash.bind(&[
            (1, all(&lines)),
            (2, all(&strikes)),
            (3, all(&bodies)),
            (4, all(&limbs)),
        ]);
        Self {
            previous: std::array::from_fn(|_| Snapshot::new()),
            data,
            history,
            lines,
            colors,
            draw,
            work,
            ranges,
            bodies,
            sources,
            forces,
            strikes,
            limbs,
            fly: (fly, points),
            flash: (flash, bolts),
        }
    }

    fn upload(&mut self, gpu: &Gpu, d: &Data) -> u32 {
        let write = |buffer: &Buffer, bytes: &[u8]| {
            if !bytes.is_empty() {
                gpu.queue.write_buffer(buffer, 0, bytes);
            }
        };
        if d.ranges.is_empty() && d.limbs.is_empty() {
            return 0;
        }
        let inputs = [
            (&self.bodies, bytemuck::cast_slice(&d.packed.bodies)),
            (&self.forces, bytemuck::cast_slice(&d.packed.forces)),
            (&self.sources, bytemuck::cast_slice(&d.packed.sources)),
        ];
        for (snapshot, (buffer, bytes)) in self.previous.iter_mut().zip(inputs) {
            if snapshot.changed(bytes) {
                write(buffer, bytes);
            }
        }
        write(&self.work, bytemuck::cast_slice(&d.work));
        write(&self.ranges, bytemuck::cast_slice(&d.ranges));
        write(&self.strikes, bytemuck::cast_slice(&d.strikes));
        write(&self.limbs, bytemuck::cast_slice(&d.limbs));
        u32::from(!d.ranges.is_empty()) + u32::from(!d.limbs.is_empty())
    }
}

impl Batch {
    /// Record the staged step once, before any draw that uses it. Submit the
    /// encoder on the same queue before advancing again. Multiple views can
    /// call this in order on the same encoder.
    pub fn record_pending(&self, encoder: &mut CommandEncoder) -> bool {
        if !self.pending.swap(false, Ordering::Relaxed) {
            return false;
        }
        let pass = &mut self.gpu.compute(encoder, "effects");
        for ((kernel, group), count) in [
            (&self.card.fly, self.data.ranges.len()),
            (&self.card.flash, self.data.limbs.len()),
        ] {
            if count > 0 {
                kernel.times(pass, group, count as u32);
            }
        }
        true
    }

    /// Submit a staged step when there is no frame encoder.
    pub fn submit_pending(&self) {
        if self.pending.load(Ordering::Relaxed) {
            let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
            if self.record_pending(&mut encoder) {
                self.gpu.queue.submit([encoder.finish()]);
            }
        }
    }

    /// Make all pipelines and buffers before playback. Plans must fit the live profile.
    /// Returns None if the limits or the plan shapes are unsupported.
    pub fn new(gpu: &Gpu, plans: &[Arc<Plan>], limits: Limits) -> Option<Self> {
        Self::with_ground(gpu, plans, limits, None)
    }

    /// Upload one immutable surface for the batch. Only slots that request it collide.
    pub fn with_ground(
        gpu: &Gpu,
        plans: &[Arc<Plan>],
        limits: Limits,
        ground: Option<&HeightField>,
    ) -> Option<Self> {
        let Limits {
            instances,
            pages,
            trails,
            lines,
        } = limits;
        if !(1..=2048).contains(&instances)
            || !(1..=32768).contains(&pages)
            || trails > 2048
            || lines > 8192
            || plans.is_empty()
            || plans.len() > 2048
        {
            return None;
        }
        let mut assets = Vec::with_capacity(plans.len());
        let mut colors = Vec::with_capacity(plans.len() * 64);
        for plan in plans {
            if !plan.gas.is_empty() || !plan.liquids.is_empty() {
                return None;
            }
            let mut fixed = None;
            let mut template = None;
            let palette = match (&plan.particles[..], &plan.bolts[..]) {
                ([room], [])
                    if room.wind.is_none()
                        && room.capacity <= 65536
                        && room.rows <= ROWS
                        && room.apart > 0 =>
                {
                    if plan.constant_inputs() {
                        fixed = Some(plan.frame(0));
                    }
                    &room.colors
                }
                ([], [bolt]) if bolt.longest <= 602 => {
                    if plan.constant_inputs() {
                        template = plan.strikes(0, 0).into_iter().next();
                    }
                    &bolt.colors
                }
                _ => return None,
            };
            if palette.len() != 64 {
                return None;
            }
            colors.extend_from_slice(palette);
            assets.push(Asset {
                plan: plan.clone(),
                fixed,
                template,
            });
        }
        let cap = instances as usize;
        let data = Data {
            prepared: vec![None; plans.len()],
            work: Vec::with_capacity(cap),
            ranges: Vec::with_capacity(pages as usize),
            draw: Vec::with_capacity((pages + trails * (ROWS - 1) + lines) as usize),
            packed: Packed {
                bodies: Vec::with_capacity(cap * 136 + lines as usize / 4 * 10),
                forces: Vec::with_capacity(cap * 8),
                sources: Vec::with_capacity(cap * 8),
            },
            strikes: Vec::with_capacity(lines as usize / 4),
            limbs: Vec::with_capacity(lines as usize),
        };
        let states = (0..instances)
            .map(|_| State {
                pages: VecDeque::with_capacity(1025.min(pages as usize)),
                living: VecDeque::with_capacity(604),
                ..State::default()
            })
            .collect();
        Some(Self {
            gpu: gpu.clone(),
            limits,
            assets,
            states,
            active: Vec::with_capacity(cap),
            next: Vec::with_capacity(cap),
            data,
            published: 0,
            pending: AtomicBool::new(false),
            pool: Pool {
                free: (0..pages).rev().collect(),
                paths: (0..trails).rev().collect(),
            },
            card: Card::new(gpu, limits, &colors, ground),
            grid: ground.map(|g| (g.side, g.cell)),
        })
    }

    /// The current drawing inputs. The draw uses the same queue as the simulation.
    pub fn groups(&self) -> Groups<'_> {
        Groups {
            points: &self.card.data,
            paths: &self.card.history,
            lines: &self.card.lines,
            ranges: &self.card.draw,
            colors: &self.card.colors,
            count: self.published,
        }
    }

    /// The appearance of one slot, if active.
    pub fn appearance(&self, slot: u32) -> Option<Appearance> {
        let state = self.states.get(slot as usize)?;
        state.key.map(|_| Appearance {
            step: state.step,
            count: state.count.max(state.look.count),
            ..state.look
        })
    }

    /// Advance each particle emitter by one live tick. Omit stopped slots.
    /// For fixed inputs, skip history older than the longest possible life.
    /// Calling again with the same target completes the remaining live ticks.
    /// The caller orders the requests by priority, highest first.
    pub fn update(&mut self, requests: &[Instance]) -> Stats {
        let stats = self.advance(requests);
        self.publish(|_| true);
        stats
    }

    /// Finish the latest advance. Removes hidden ranges from this frame only.
    /// Call once after the final step to avoid uploading intermediate draw lists.
    pub fn publish(&mut self, keep: impl FnMut(&DrawRange) -> bool) -> u32 {
        let draw = &mut self.data.draw;
        draw.retain(keep);
        self.published = draw.len() as u32;
        if !draw.is_empty() {
            self.gpu
                .queue
                .write_buffer(&self.card.draw, 0, bytemuck::cast_slice(draw));
        }
        self.published
    }

    /// Like update, but leave the draw list unpublished until the caller
    /// decides which ranges it needs. Motion is independent of that choice.
    pub fn advance(&mut self, requests: &[Instance]) -> Stats {
        self.advance_with(requests, &[])
    }

    /// Take one step with controls indexed by slot. Missing slots use defaults.
    /// Supply a matching sample for every replayed step of a moving source.
    pub fn advance_with(&mut self, requests: &[Instance], controls: &[Inputs]) -> Stats {
        let stats = self.stage_with(requests, controls);
        self.submit_pending();
        stats
    }

    /// Like advance_with, but let the caller record the last step in its frame.
    /// A skipped frame or catch-up step must run before we reuse its inputs.
    pub fn stage_with(&mut self, requests: &[Instance], controls: &[Inputs]) -> Stats {
        self.submit_pending();
        self.published = 0;
        let mut stats = Stats::default();
        let d = &mut self.data;
        d.packed.bodies.clear();
        d.packed.sources.clear();
        d.packed.forces.clear();
        d.work.clear();
        d.ranges.clear();
        d.draw.clear();
        d.strikes.clear();
        d.limbs.clear();
        let mut pages = self.limits.pages;
        let mut trails = self.limits.trails;
        // Plan all admissions before assigning pages. A low priority owner
        // may still hold the last page needed by a new high priority one.
        for &request in requests {
            let Some(state) = self.states.get_mut(request.slot as usize) else {
                stats.dropped += 1;
                continue;
            };
            let Some(asset) = self.assets.get(request.asset as usize) else {
                stats.dropped += 1;
                continue;
            };
            let input = controls
                .get(request.slot as usize)
                .copied()
                .unwrap_or_default();
            if state.requested
                || (input.ground.is_some() && self.grid.is_none())
                || (asset.plan.bolts.is_empty() && input.aim.is_some())
                || (!asset.plan.bolts.is_empty()
                    && (input.ground.is_some() || input.source.is_some()))
                || request.target == 0
                || request.target > u32::MAX - 3601
                || asset.plan.steps.is_some_and(|end| request.target > end)
            {
                stats.dropped += 1;
                continue;
            }
            let seed = input.seed.unwrap_or_else(|| asset.plan.seed());
            let key = Some((request.serial, request.asset, seed));
            if state.key != key || request.target < state.step {
                self.pool.release(state);
                state.key = key;
            }
            if let Some(fixed) = &asset.fixed {
                let p = &fixed.particles[0];
                let oldest = request.target.saturating_sub(p.end(0));
                if state.step < oldest {
                    // Nothing born before oldest can survive to the target.
                    // Reconstruct the birth counter before replaying live steps.
                    self.pool.release(state);
                    state.key = key;
                    state.step = oldest;
                    state.born = p.births_before(oldest, asset.plan.particles[0].capacity);
                }
            }
            state.requested = true;
            self.next.push(request.slot);
            let admitted = if asset.plan.bolts.is_empty() {
                let advance = request.target > state.step;
                let old = state.count;
                let work = if advance {
                    d.points(asset, state, request.asset as usize)
                } else {
                    Some(0)
                };
                if let Some(fresh) = work {
                    let gone = old - (state.count - fresh);
                    let skip = state.first_lane + gone;
                    let discard = if state.count == fresh {
                        state.pages.len()
                    } else {
                        (skip / PAGE) as usize
                    };
                    self.pool.trim(state, discard);
                    state.first_lane = if state.count == fresh { 0 } else { skip % PAGE };
                    let needed = (state.first_lane + state.count).div_ceil(PAGE);
                    if needed <= pages && (state.look.rows == 0 || needed <= trails) {
                        pages -= needed;
                        if state.look.rows != 0 {
                            trails -= needed;
                        }
                        stats.behind |= state.step < request.target;
                        stats.points += state.count;
                        if advance && state.count > 0 {
                            let at = d.work.len() - 1;
                            let work = &mut d.work[at];
                            // Keep the node mix from the shared plan.
                            work.params.seed ^= seed;
                            if let Some(source) = input.source {
                                work.params.origin = source.shift;
                                work.turn = source.turn;
                                work.moving = 1;
                            }
                            if let (Some(frame), Some((side, cell))) = (input.ground, self.grid) {
                                work.side = side;
                                work.ground[..3].copy_from_slice(&frame.shift);
                                work.axes = frame.turn;
                                work.params.cell = cell;
                            }
                            state.work = Some(at as u32);
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                let first = d.strikes.len();
                let ok = d.bolts(asset, state, request, self.limits.lines, seed);
                if let Some([x, y, z]) = input.aim {
                    for strike in &mut d.strikes[first..] {
                        strike.aim = [x, y, z, 1.];
                    }
                }
                ok
            };
            if admitted {
                stats.running += 1;
            } else {
                self.pool.release(state);
                stats.dropped += 1;
            }
        }
        for owner in self.active.drain(..) {
            let state = &mut self.states[owner as usize];
            if !state.requested && state.key.is_some() {
                self.pool.release(state);
            }
        }
        // Every page has exactly one writer. Frozen emitters only need draw ranges.
        std::mem::swap(&mut self.active, &mut self.next);
        for &owner in &self.active {
            let state = &mut self.states[owner as usize];
            state.requested = false;
            let Some((_, palette, _)) = state.key else {
                continue;
            };
            if state.count == 0 {
                continue;
            }
            self.pool.fill(state);
            let mut first = state.born.wrapping_sub(state.count);
            let mut left = state.count;
            let mut lane = state.first_lane;
            for &(page, history) in &state.pages {
                let count = left.min(PAGE - lane);
                let slot = page * PAGE + lane;
                let path = history.unwrap_or_default() * PAGE * ROWS + lane * state.look.rows;
                if let Some(work) = state.work {
                    d.ranges.push([work, first, slot, count, path]);
                }
                for part in 0..state.look.rows.max(1) {
                    d.draw.push(DrawRange {
                        owner,
                        first,
                        slot,
                        count,
                        path,
                        part,
                        palette,
                        lines: 0,
                    });
                }
                first = first.wrapping_add(count);
                left -= count;
                lane = 0;
            }
            state.work = None;
        }
        // Failed admissions may also have packed inputs. Never keep offsets across submissions.
        for request in requests {
            if let Some(entry) = d.prepared.get_mut(request.asset as usize) {
                *entry = None;
            }
        }
        stats.pieces = d.limbs.len() as u32 * PAGE;
        stats.dispatches = self.card.upload(&self.gpu, d);
        *self.pending.get_mut() = stats.dispatches != 0;
        stats
    }
}

impl Data {
    fn points(&mut self, asset: &Asset, state: &mut State, index: usize) -> Option<u32> {
        let step = state.step;
        // The input lists are identical for the same plan and step. Each instance
        // still has its own retirement queue, birth counter and physical pages.
        let prepared = match self.prepared[index] {
            Some(entry) if entry.step == step => entry,
            _ => {
                let entry = self.prepare_points(asset, step)?;
                self.prepared[index] = Some(entry);
                entry
            }
        };
        let fresh = age(
            &mut state.living,
            &mut state.born,
            &mut state.count,
            asset.plan.particles[0].capacity,
            step,
            prepared.end,
            prepared.births,
        );
        state.step += 1;
        state.look = prepared.look;
        if state.count > 0 {
            let mut work = prepared.work;
            work.params.first = state.born.wrapping_sub(state.count);
            work.params.count = state.count;
            work.params.fresh = fresh;
            self.work.push(work);
        }
        Some(fresh)
    }

    fn prepare_points(&mut self, asset: &Asset, step: u32) -> Option<Prepared> {
        let room = &asset.plan.particles[0];
        let frame;
        let inputs = if let Some(fixed) = &asset.fixed {
            fixed
        } else {
            frame = asset.plan.frame(step);
            &frame
        };
        let p = &inputs.particles[0];
        if p.life > 10.
            || p.sources.len() > 8
            || p.forces.len() > 8
            || p.colliders.len() > 8
            || p.sources.iter().any(|s| s.bodies.len() > 8)
            || p.forces.iter().any(|f| f.within.len() > 8)
        {
            return None;
        }
        let source = self.packed.sources.len();
        let body = self.packed.bodies.len() as u32;
        let force = self.packed.forces.len() as u32;
        pack::append(p, &mut self.packed);
        let mut total = 0;
        for (s, out) in p.sources.iter().zip(&mut self.packed.sources[source..]) {
            total += whole(s.per_step, step);
            out.end = total;
        }
        let row = step / room.apart % room.rows.max(1);
        let since = step % room.apart;
        let look = Appearance {
            step: 0,
            count: 0,
            size: p.size,
            variety: p.variety,
            trail: p.trail,
            rows: room.rows,
            newest: row,
            since: since as f32 * STEP,
            apart: room.apart as f32 * STEP,
        };
        let work = Work {
            params: Step {
                time: step as f32 * STEP,
                dt: STEP,
                seed: p.id.0.wrapping_mul(0x9e37_79b9),
                mask: room.capacity - 1,
                first: 0,
                count: 0,
                fresh: 0,
                colliders: p.colliders.len() as u32,
                forces: p.forces.len() as u32,
                sources: p.sources.len() as u32,
                life: p.life,
                bounce: p.bounce,
                variety: p.variety,
                splits: p.splits,
                carry: p.carry,
                size: p.size,
                origin: [0.; 3],
                cell: 1.,
            },
            source: source as u32,
            force,
            body,
            rows: room.rows,
            row,
            due: u32::from(since == 0),
            side: 0,
            moving: 0,
            turn: [0.; 4],
            ground: [0.; 4],
            axes: [0.; 4],
        };
        Some(Prepared {
            step,
            end: p.end(step),
            births: total,
            look,
            work,
        })
    }

    fn bolts(
        &mut self,
        asset: &Asset,
        state: &mut State,
        request: Instance,
        limit: u32,
        seed: u32,
    ) -> bool {
        let bolt = &asset.plan.bolts[0];
        let now = request.target;
        let oldest = now.saturating_sub(bolt.longest);
        let start = state.step.max(oldest);
        let saved = (
            self.limbs.len(),
            self.strikes.len(),
            self.packed.bodies.len(),
            self.draw.len(),
        );
        state.step = now;
        let ok = if let Some(template) = &asset.template {
            while state
                .living
                .front()
                .is_some_and(|&(birth, _)| birth < oldest)
            {
                state.living.pop_front();
            }
            for birth in start..now {
                let count = Strike::count(bolt.per_step, birth);
                if count > 0 {
                    state.living.push_back((birth, count));
                }
            }
            state.living.iter().all(|&(birth, count)| {
                let Some(age) = template.age(now - birth) else {
                    return true;
                };
                (0..count).all(|index| {
                    let seed = Strike::seed_at(seed, bolt.id, birth, index);
                    self.strike(template, age, seed, request, limit)
                })
            })
        } else {
            state.strikes.retain(|s| s.age(now).is_some());
            for birth in start..now {
                for (index, mut strike) in asset.plan.strikes(0, birth).into_iter().enumerate() {
                    strike.seed = Strike::seed_at(seed, bolt.id, birth, index as u32);
                    if strike.age(now).is_some() {
                        if state.strikes.len() >= limit as usize / 4 {
                            return false;
                        }
                        state.strikes.push_back(strike);
                    }
                }
            }
            state
                .strikes
                .iter()
                .all(|s| self.strike(s, s.age(now).unwrap_or_default(), s.seed, request, limit))
        };
        state.look.count = (self.limbs.len() - saved.0) as u32 * PAGE;
        if !ok {
            self.limbs.truncate(saved.0);
            self.strikes.truncate(saved.1);
            self.packed.bodies.truncate(saved.2);
            self.draw.truncate(saved.3);
        }
        ok
    }

    fn strike(&mut self, s: &Strike, age: f32, seed: u32, request: Instance, limit: u32) -> bool {
        let branches = forks(s);
        let pieces = MAIN + branches * FORK;
        if s.colliders.len() > 8 || self.limbs.len() as u32 + pieces / PAGE > limit {
            return false;
        }
        let body = self.packed.bodies.len() as u32;
        self.packed
            .bodies
            .extend(s.ends.iter().chain(&s.colliders).map(PackedBody::new));
        let index = self.strikes.len() as u32;
        self.strikes.push(PackedStrike {
            aim: [0.; 4],
            seed,
            age,
            life: s.life,
            jagged: s.jagged,
            width: s.width,
            forks: branches,
            body,
            bodies: s.colliders.len() as u32 + 2,
        });
        for offset in (0..pieces).step_by(PAGE as usize) {
            self.draw.push(DrawRange {
                owner: request.slot,
                palette: request.asset,
                slot: self.limbs.len() as u32 * PAGE,
                first: 0,
                path: 0,
                part: if offset < MAIN {
                    0
                } else {
                    1 + (offset - MAIN) / FORK
                },
                count: PAGE,
                lines: 1,
            });
            self.limbs.push([index, offset]);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Snapshot;

    #[test]
    fn a_large_write_invalidates_the_small_snapshot() {
        let mut snapshot = Snapshot::new();
        let size = snapshot.0.capacity();
        assert!(snapshot.changed(&[1, 2]));
        assert!(!snapshot.changed(&[]));
        assert!(!snapshot.changed(&[1, 2]));
        assert!(snapshot.changed(&[1, 3]));
        assert!(snapshot.changed(&vec![5; size + 1]));
        assert!(snapshot.changed(&[1, 3]));
        assert_eq!(snapshot.0.capacity(), size);
    }
}
