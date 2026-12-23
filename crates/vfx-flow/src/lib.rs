//! Smoke, fire and liquids on the graphics card.
//!
//! **A map that is made anew in every step.** Space is divided into blocks of 8 × 8 × 8 cells.
//! A flat map says where each of them lies in the pool. Every step looks where matter will be,
//! makes a new map from that alone, and reads the old blocks while it writes the new ones. So
//! nothing is ever patched, and nothing can be left over.
//!
//! **Pressure on one map.** It is solved on coarser and coarser grids. A block has 8, 4, 2 and
//! then 1 cell along each side, so the same map serves all of these levels.
//!
//! The processor never learns how many blocks there are; the card decides itself how much
//! work comes next.

mod drops;
mod levels;
mod liquid;
mod pack;
mod watch;

use vfx_gpu::{Gpu, Kernel, Scan, Shader, State, Volume};
use vfx_plan::{BLOCK, BODIES, FORCES, Frame, Gas, GasRoom, NodeId, Plan, SPACE};
use wgpu::{BindGroup, Buffer, BufferUsages as Usage, CommandEncoder};

use drops::Drops;
pub use drops::Given;
use levels::Levels;
pub use liquid::Liquids;
use watch::Watch;

const GRID: &str = include_str!("shaders/grid.wgsl");
const PLACE: &str = include_str!("shaders/place.wgsl");
const STEP_: &str = include_str!("shaders/step.wgsl");
/// Cells in a block, and blocks in the space.
const CELLS: u32 = BLOCK * BLOCK * BLOCK;
const MAP: u32 = SPACE * SPACE * SPACE;
/// Where in the numbers of groups those for all cells are, and for an eighth of them.
const ALL: u64 = 0;
const EIGHTH: u64 = 2 * 12;
/// How often the pressure goes down to the coarsest grid and back in a step. It starts from
/// the pressure of the step before.
const ROUNDS: u32 = 1;

/// All gases of an effect.
pub struct Flow {
    gpu: Gpu,
    pools: Vec<Pool>,
    /// The step that comes next.
    next: u32,
}
impl Flow {
    /// Without any yet.
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            gpu: gpu.clone(),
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
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        for pool in &mut self.pools {
            for half in &pool.halves {
                encoder.clear_buffer(&half.map, 0, None);
                encoder.clear_buffer(&half.groups, 0, None);
            }
        }
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Makes room for a plan. A gas whose space stays the same lives on. Says whether all do.
    pub fn prepare(&mut self, plan: &Plan) -> bool {
        let mut old = std::mem::take(&mut self.pools);
        let mut all = true;
        for room in &plan.gas {
            self.gpu.work_for(Some(room.id.0));
            let same = |p: &Pool| {
                let r = &p.room;
                let space = (r.cell, r.origin, r.blocks) == (room.cell, room.origin, room.blocks);
                r.id == room.id && space
            };
            let kept = old.iter().position(same).map(|i| old.swap_remove(i));
            all &= kept.is_some();
            let mut pool = kept.unwrap_or_else(|| Pool::new(&self.gpu, room));
            pool.room = room.clone();
            self.pools.push(pool);
        }
        self.gpu.work_for(None);
        all
    }
    /// Goes on by one step without doing it, where there is no gas.
    pub fn skip(&mut self, to: u32) {
        if self.pools.is_empty() {
            self.next = to;
        }
    }
    /// Does the next step. [`Self::prepare`] has to have seen the plan.
    pub fn step(&mut self, plan: &Plan) {
        self.step_with(plan, &[]);
    }
    /// The same with the results of other nodes as they are after this step, for sources that
    /// take them.
    pub fn step_with(&mut self, plan: &Plan, given: &[(NodeId, Given)]) {
        let frame = plan.frame(self.next);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, &frame, given, plan.seed());
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Records the next step, which has to be handed in before the one after it is recorded.
    pub fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        frame: &Frame,
        given: &[(NodeId, Given)],
        seed: u32,
    ) {
        for (pool, gas) in self.pools.iter_mut().zip(&frame.gas) {
            debug_assert_eq!(pool.room.id, gas.id);
            self.gpu.work_for(Some(gas.id.0));
            pool.upload(&self.gpu, gas, frame.time, seed);
            if gas.feeds.iter().any(|f| !f.from.is_empty()) {
                let new = || Drops::new(&self.gpu, pool.room.blocks);
                let drops = pool.drops.get_or_insert_with(new);
                drops.upload(&self.gpu, &gas.feeds, given);
            } else {
                pool.drops = None;
            }
            pool.record(&self.gpu, encoder);
            let groups = &pool.halves[pool.now].groups;
            pool.watch.record(encoder, groups, 24 * 4);
        }
        self.gpu.work_for(None);
        self.next += 1;
    }
    /// What the next step needs of the last one.
    #[must_use]
    pub fn state(&self) -> State {
        let mut state = State::default();
        for pool in &self.pools {
            let half = &pool.halves[pool.now];
            let blocks = state.counts.len();
            state
                .counts
                .push((half.groups.clone(), 25 * 4, pool.room.blocks));
            state.whole(&half.map);
            state.whole(&half.groups);
            let cells = u64::from(CELLS) * 4;
            let parts = [
                (&half.places, 4),
                (&half.flow, cells * 2),
                (&half.matter, cells * 2),
                (&half.pressure, cells),
            ];
            let parts = parts.map(|(buffer, each)| (buffer.clone(), each, Some(blocks)));
            state.parts.extend(parts);
        }
        state
    }
    /// Goes on from a step whose [`Self::state`] is brought back.
    pub fn resume(&mut self, next: u32) {
        self.next = next;
    }
    /// Smoke and fire as they are after the last step.
    pub fn volumes(&self) -> impl Iterator<Item = Volume> {
        self.pools.iter().map(|pool| {
            let half = &pool.halves[pool.now];
            Volume {
                map: half.map.clone(),
                places: half.places.clone(),
                matter: half.matter.clone(),
                flow: half.flow.clone(),
                groups: (half.groups.clone(), EIGHTH),
                blocks: pool.room.blocks,
                cell: pool.room.cell,
                origin: pool.room.origin.into(),
                smoke: pool.room.smoke.clone(),
                fire: pool.room.fire.clone(),
            }
        })
    }
    /// Whether a gas wanted more blocks than it can have, so that some of it is cut off. The
    /// answer comes a few steps late, as nothing waits for it.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.pools.iter().any(|p| p.watch.is_full)
    }
    /// Waits for the card and tells how many blocks each gas has, and how many it wanted. For
    /// tests and measuring.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn filled(&self) -> Result<Vec<[u32; 2]>, vfx_gpu::GpuError> {
        let pools = self.pools.iter();
        let read = pools.map(|p| self.gpu.read(&p.halves[p.now].groups));
        read.map(|words| words.map(|w: Vec<u32>| [w[25], w[24]]))
            .collect()
    }
    /// Waits for the card and gives the flow through the lower faces of every cell, two words
    /// each with three floats of 16 bits, in the order of [`Volume::matter`]. For tests.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn flow(&self, gas: usize) -> Result<Vec<u32>, vfx_gpu::GpuError> {
        let pool = &self.pools[gas];
        self.gpu.read(&pool.halves[pool.now].flow)
    }
}

/// What there is of a step. The next one reads it while it writes its own.
struct Half {
    map: Buffer,
    places: Buffer,
    groups: Buffer,
    flow: Buffer,
    matter: Buffer,
    pressure: Buffer,
}

/// The gas of one node.
struct Pool {
    room: GasRoom,
    halves: [Half; 2],
    /// Which half has the last step.
    now: usize,
    marks: Buffer,
    sums: Buffer,
    scan: Scan,
    drift: Buffer,
    sides: Buffer,
    open: Buffer,
    drops: Option<Drops>,
    watch: Watch,
    /// What [`pack`] makes: numbers, shapes, sources, forces.
    lists: [Buffer; 4],
    kernels: Kernels,
    /// For writing each half.
    data: [Data; 2],
}
struct Kernels {
    mark: Kernel,
    gather: Kernel,
    place: Kernel,
    look_back: Kernel,
    move_: Kernel,
    feed: Kernel,
    push: Kernel,
    openings: Kernel,
    sides: Kernel,
    press: Kernel,
}
struct Data {
    mark: BindGroup,
    gather: BindGroup,
    place: BindGroup,
    look_back: BindGroup,
    move_: BindGroup,
    feed: BindGroup,
    push: BindGroup,
    openings: BindGroup,
    sides: BindGroup,
    press: BindGroup,
    levels: Levels,
}

impl Kernels {
    fn new(gpu: &Gpu, blocks: u32) -> Self {
        let all = [("BLOCKS", f64::from(blocks))];
        let shader = |label, pieces: &[&str]| Shader::new(gpu, label, pieces);
        let blocks = shader(
            "blocks",
            &[
                GRID,
                STEP_,
                BODIES,
                PLACE,
                include_str!("shaders/blocks.wgsl"),
            ],
        );
        let move_ = shader("move", &[GRID, STEP_, include_str!("shaders/move.wgsl")]);
        let pieces = [
            GRID,
            STEP_,
            BODIES,
            FORCES,
            include_str!("shaders/feed.wgsl"),
        ];
        let feed = shader("feed", &pieces);
        let project = shader(
            "project",
            &[GRID, STEP_, BODIES, include_str!("shaders/project.wgsl")],
        );
        Self {
            mark: blocks.kernel("mark", &[]),
            gather: blocks.kernel("gather", &[]),
            place: blocks.kernel("place", &all),
            look_back: move_.kernel("look_back", &[]),
            move_: move_.kernel("move_", &[]),
            feed: feed.kernel("feed", &[]),
            push: feed.kernel("push_", &[]),
            openings: project.kernel("openings", &[]),
            sides: project.kernel("gather_sides", &[]),
            press: project.kernel("press", &[]),
        }
    }
}

impl Pool {
    fn new(gpu: &Gpu, room: &GasRoom) -> Self {
        let cells = room.blocks * CELLS;
        let none = Usage::empty();
        let levels = Levels::room(room.blocks);
        let halves = [(); 2].map(|()| Half {
            map: gpu.buffer("map", MAP, none),
            places: gpu.buffer("places", room.blocks, none),
            groups: gpu.buffer("groups of gas", 26, Usage::INDIRECT),
            flow: gpu.buffer("flow", cells * 2, none),
            matter: gpu.buffer("matter", cells * 2, none),
            pressure: gpu.buffer("pressure", levels, none),
        });
        let sums = gpu.buffer("sums of blocks", MAP, none);
        let count = gpu.upload("blocks in space", &[MAP], none);
        let drift = gpu.buffer("drift", cells * 2, none);
        let sides = gpu.buffer("sides", levels, none);
        let open = gpu.buffer("open", levels, none);
        let marks = gpu.buffer("marks", MAP, none);
        let lists = [Usage::UNIFORM, none, none, none];
        let lists = lists.map(|usage| gpu.buffer("step of gas", 64, usage));
        let kernels = Kernels::new(gpu, room.blocks);
        let levels = Levels::kernels(gpu, room.blocks, false);
        let data = [0, 1].map(|to: usize| {
            let (old, new) = (&halves[1 - to], &halves[to]);
            let buffers = [
                (2, &new.map),
                (3, &new.places),
                (10, &new.pressure),
                (11, &sides),
                (12, &open),
            ];
            let levels = Levels::new(&levels, buffers, None);
            let parts = (&marks, &sums, &drift, &sides, &open);
            Data::new(&kernels, old, new, parts, &lists, levels)
        });
        Self {
            room: room.clone(),
            now: 0,
            scan: Scan::new(gpu, &sums, count.as_entire_buffer_binding(), MAP),
            halves,
            marks,
            sums,
            drift,
            sides,
            open,
            drops: None,
            watch: Watch::new(gpu),
            lists,
            kernels,
            data,
        }
    }
    fn upload(&mut self, gpu: &Gpu, gas: &Gas, time: f32, seed: u32) {
        let packed = pack::pack(gas, &self.room, time, seed);
        let mut grown = false;
        let lists: [&[u8]; 4] = [
            bytemuck::bytes_of(&packed.head),
            bytemuck::cast_slice(&packed.bodies),
            bytemuck::cast_slice(&packed.feeds),
            bytemuck::cast_slice(&packed.forces),
        ];
        for (buffer, data) in self.lists.iter_mut().zip(lists) {
            // Only an edit makes these lists longer, not playing.
            if buffer.size() < data.len() as u64 {
                let words = data.len().next_power_of_two() as u32 / 4;
                *buffer = gpu.buffer("step of gas", words, Usage::empty());
                grown = true;
            }
            gpu.queue.write_buffer(buffer, 0, data);
        }
        if grown {
            for to in [0, 1] {
                let (old, new) = (&self.halves[1 - to], &self.halves[to]);
                let parts = (
                    &self.marks,
                    &self.sums,
                    &self.drift,
                    &self.sides,
                    &self.open,
                );
                let levels = self.data[to].levels.clone();
                self.data[to] = Data::new(&self.kernels, old, new, parts, &self.lists, levels);
            }
        }
    }
    fn record(&mut self, gpu: &Gpu, encoder: &mut CommandEncoder) {
        let to = 1 - self.now;
        let (k, d) = (&self.kernels, &self.data[to]);
        let (before, groups) = (&self.halves[self.now].groups, &self.halves[to].groups);
        {
            let pass = &mut gpu.compute(encoder, "blocks");
            k.mark.run(pass, &d.mark, before, ALL);
            if let Some(drops) = &self.drops {
                drops.announce(pass, &self.lists[0], &self.marks);
            }
            k.gather.times(pass, &d.gather, MAP / 256);
            self.scan.run(pass);
            k.place.times(pass, &d.place, MAP / 256);
        }
        {
            let pass = &mut gpu.compute(encoder, "look back");
            k.look_back.run(pass, &d.look_back, groups, ALL);
        }
        {
            let pass = &mut gpu.compute(encoder, "move");
            k.move_.run(pass, &d.move_, groups, ALL);
        }
        if let Some(drops) = &self.drops {
            let pass = &mut gpu.compute(encoder, "feed from others");
            drops.fall(pass, &self.lists[0], &self.halves[to]);
        }
        {
            let pass = &mut gpu.compute(encoder, "feed");
            k.feed.run(pass, &d.feed, groups, ALL);
            k.push.run(pass, &d.push, groups, ALL);
        }
        {
            let pass = &mut gpu.compute(encoder, "pressure: before");
            k.openings.run(pass, &d.openings, groups, ALL);
            k.sides.run(pass, &d.sides, groups, ALL);
        }
        {
            let pass = &mut gpu.compute(encoder, "pressure: levels");
            d.levels.widen(pass, groups);
            for _ in 0..ROUNDS {
                d.levels.round(pass, groups);
            }
        }
        {
            let pass = &mut gpu.compute(encoder, "pressure: after");
            k.press.run(pass, &d.press, groups, ALL);
        }
        self.now = to;
    }
}

impl Data {
    fn new(
        k: &Kernels,
        old: &Half,
        new: &Half,
        (marks, sums, drift, sides, open): (&Buffer, &Buffer, &Buffer, &Buffer, &Buffer),
        [head, bodies, feeds, forces]: &[Buffer; 4],
        levels: Levels,
    ) -> Self {
        let bind = |kernel: &Kernel, data: &[(u32, &Buffer)]| {
            let data = data.iter().map(|(i, b)| (*i, b.as_entire_buffer_binding()));
            kernel.bind(&data.collect::<Vec<_>>())
        };
        let step = (0, head);
        let (map, places) = ((2, &new.map), (3, &new.places));
        let (flow, matter) = ((6, &new.flow), (7, &new.matter));
        let pressure = (10, &new.pressure);
        let (sides, open) = ((11, sides), (12, open));
        let bodies = (13, bodies);
        let (feeds, forces) = ((14, feeds), (15, forces));
        Self {
            mark: bind(
                &k.mark,
                &[
                    step,
                    (1, &old.places),
                    (2, &old.flow),
                    (3, &old.matter),
                    (4, marks),
                ],
            ),
            gather: bind(
                &k.gather,
                &[step, (4, marks), (5, &new.map), (6, sums), bodies, feeds],
            ),
            place: bind(
                &k.place,
                &[(5, &new.map), (6, sums), (7, &new.places), (8, &new.groups)],
            ),
            look_back: bind(
                &k.look_back,
                &[
                    step,
                    (1, &old.map),
                    places,
                    (4, &old.flow),
                    (5, &old.matter),
                    (8, drift),
                    (9, &old.pressure),
                    pressure,
                ],
            ),
            move_: bind(
                &k.move_,
                &[
                    step,
                    (1, &old.map),
                    map,
                    places,
                    (4, &old.flow),
                    (5, &old.matter),
                    flow,
                    matter,
                    (8, drift),
                ],
            ),
            feed: bind(&k.feed, &[step, places, matter, sides, bodies, feeds]),
            push: bind(
                &k.push,
                &[step, map, places, flow, matter, bodies, feeds, forces],
            ),
            openings: bind(&k.openings, &[step, places, open, bodies]),
            sides: bind(&k.sides, &[step, map, places, flow, sides, open]),
            press: bind(&k.press, &[map, places, flow, pressure, open]),
            levels,
        }
    }
}
