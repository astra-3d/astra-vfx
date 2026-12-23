//! Liquids: drops that carry the speed, and the grid of the gas, whose pressure keeps the
//! volume.
//!
//! **Cells collect, faces look around.** A drop is added to its own cell only: that it is
//! there, where in the cell, how fast, and its paint, all as whole numbers. Each face then
//! takes the cells around it as if all drops of one were in their middle. That is a few
//! additions for a drop, not dozens, and the result does not depend on their order.

use vfx_gpu::{Foam, Gpu, Kernel, Scan, Shader, State, Surface};
use vfx_plan::{BODIES, FORCES, Frame, Liquid, LiquidRoom, Plan};
use wgpu::{BindGroup, Buffer, BufferUsages as Usage, CommandEncoder, ComputePass};

use crate::levels::Levels;
use crate::watch::Watch;
use crate::{ALL, CELLS, GRID, MAP, PLACE, pack};

/// How much each round of evening out the speeds of thick liquid does, as a share of what is
/// stable for one alone: from super time stepping (Alexiades and others 1996) with a damping of
/// 0.02, in the order in which errors grow least.
const ROUNDS: [f32; 8] = [
    0.8256, 1.2065, 0.6392, 2.1029, 0.5450, 4.8742, 0.5048, 16.9980,
];
/// Words of a drop and of what is collected in a cell.
const DROP: u32 = 5;
const CELL: u32 = 7;

/// How many flecks of foam there can be. As in `foam.wgsl`.
const FLECKS: u32 = 1 << 16;
/// How many pieces a surface can have. Even spray has fewer than one in two cells.
fn pieces(room: &LiquidRoom) -> u32 {
    room.blocks * (CELLS / 2)
}

const STEP: &str = include_str!("shaders/liquid/step.wgsl");
pub const PARTS: &str = include_str!("shaders/liquid/parts.wgsl");

/// All liquids of an effect.
pub struct Liquids {
    gpu: Gpu,
    pools: Vec<Pool>,
    next: u32,
}
impl Liquids {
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
        for half in self.pools.iter().flat_map(|p| &p.halves) {
            for buffer in [&half.map, &half.count, &half.groups] {
                encoder.clear_buffer(buffer, 0, None);
            }
        }
        for pool in &self.pools {
            for buffer in [&pool.foam, &pool.newest] {
                encoder.clear_buffer(buffer, 0, None);
            }
        }
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Makes room for a plan. A liquid whose space stays the same lives on. Says whether all do.
    pub fn prepare(&mut self, plan: &Plan) -> bool {
        let mut old = std::mem::take(&mut self.pools);
        let mut all = true;
        for room in &plan.liquids {
            self.gpu.work_for(Some(room.id.0));
            let same = |p: &Pool| {
                let of = |r: &LiquidRoom| (r.id, r.cell, r.origin, r.blocks, r.drops);
                of(&p.room) == of(room)
            };
            let kept = old.iter().position(same).map(|i| old.swap_remove(i));
            all &= kept.is_some();
            let mut pool = kept.unwrap_or_else(|| Pool::new(&self.gpu, room));
            pool.room = room.clone();
            pool.paint(&self.gpu);
            self.pools.push(pool);
        }
        self.gpu.work_for(None);
        all
    }
    /// Goes on without doing anything, where there is no liquid.
    pub fn skip(&mut self, to: u32) {
        if self.pools.is_empty() {
            self.next = to;
        }
    }
    /// Does the next step. [`Self::prepare`] has to have seen the plan.
    pub fn step(&mut self, plan: &Plan) {
        if self.pools.is_empty() {
            self.next += 1;
            return;
        }
        let frame = plan.frame(self.next);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, &frame, plan.seed());
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Records the next step, which has to be handed in before the one after it is recorded.
    pub fn record(&mut self, encoder: &mut CommandEncoder, frame: &Frame, seed: u32) {
        for (pool, liquid) in self.pools.iter_mut().zip(&frame.liquids) {
            debug_assert_eq!(pool.room.id, liquid.id);
            self.gpu.work_for(Some(liquid.id.0));
            pool.upload(&self.gpu, liquid, self.next, seed);
            pool.record(&self.gpu, encoder, liquid, self.next as usize % 2);
        }
        self.gpu.work_for(None);
        self.next += 1;
    }
    /// What the next step needs of the last one. The surface is not in it, only what leads to
    /// the next.
    #[must_use]
    pub fn state(&self) -> State {
        let mut state = State::default();
        for pool in &self.pools {
            let half = &pool.halves[self.last()];
            let blocks = state.counts.len();
            state
                .counts
                .push((half.groups.clone(), 25 * 4, pool.room.blocks));
            state.counts.push((half.count.clone(), 0, pool.room.drops));
            state.whole(&half.map);
            state.whole(&half.groups);
            state.whole(&half.count);
            let cells = u64::from(CELLS) * 4;
            let parts = [
                (&half.places, 4, blocks),
                (&half.pressure, cells, blocks),
                (&pool.skins[0], cells, blocks),
                (&half.drops, u64::from(DROP) * 4, blocks + 1),
            ];
            let parts = parts.map(|(buffer, each, count)| (buffer.clone(), each, Some(count)));
            state.parts.extend(parts);
            if pool.room.foam {
                state.whole(&pool.foam);
                state.whole(&pool.tints);
                state.whole(&pool.newest);
            }
        }
        state
    }
    /// Goes on from a step whose [`Self::state`] is brought back after this. Another step has to
    /// follow before there is a surface.
    pub fn resume(&mut self, next: u32) {
        self.next = next;
    }
    /// Which half of all pairs the last step wrote. Steps take turns.
    fn last(&self) -> usize {
        (self.next as usize + 1) % 2
    }
    /// The surfaces as they are after the last step.
    pub fn surfaces(&self) -> impl Iterator<Item = Surface> {
        let last = self.last();
        self.pools.iter().map(move |pool| {
            let half = &pool.halves[last];
            let colors = pool.room.colors.as_ref();
            Surface {
                map: half.map.clone(),
                places: half.places.clone(),
                skin: pool.skins[0].clone(),
                corners: pool.skins[1].clone(),
                slopes: pool.slopes.clone(),
                pieces: pool.pieces.clone(),
                solids: (pool.lists[0].clone(), pool.solids),
                call: pool.call.clone(),
                spray: half.drops.clone(),
                count: half.count.clone(),
                paint: colors.map(|_| pool.paint.clone()),
                paints: pool.paints.clone(),
                molten: pool.room.molten,
                foam: pool.room.foam.then(|| Foam {
                    data: pool.foam.clone(),
                    tints: pool.tints.clone(),
                    count: FLECKS,
                }),
                cell: pool.room.cell,
                origin: pool.room.origin.into(),
            }
        })
    }
    /// Whether a liquid wanted more blocks or drops than it can have. The answer comes a few
    /// steps late, as nothing waits for it.
    #[must_use]
    pub fn is_full(&self) -> bool {
        let mut all = self.pools.iter().flat_map(|p| &p.watches);
        all.any(|w| w.is_full)
    }
    /// Waits for the card and tells how many blocks and how many drops each liquid has. For
    /// tests and measuring.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn filled(&self) -> Result<Vec<[u32; 2]>, vfx_gpu::GpuError> {
        let read = self.pools.iter().map(|p| {
            let half = &p.halves[self.last()];
            let blocks = self.gpu.read(&half.groups)?[25];
            Ok([blocks, self.gpu.read(&half.count)?[0]])
        });
        read.collect()
    }
    /// Waits for the card and gives the drops of a liquid: place in metres and speed as two
    /// words, five for each. For tests.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn drops(&self, liquid: usize) -> Result<Vec<u32>, vfx_gpu::GpuError> {
        let half = &self.pools[liquid].halves[self.last()];
        let count = self.gpu.read(&half.count)?[0];
        let mut words = self.gpu.read(&half.drops)?;
        words.truncate((count * DROP) as usize);
        Ok(words)
    }
    /// Waits for the card and gives the foam of a liquid, as in [`Foam::data`]. For tests.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn foam(&self, liquid: usize) -> Result<Vec<u32>, vfx_gpu::GpuError> {
        self.gpu.read(&self.pools[liquid].foam)
    }
}

/// What the next part reads while it writes its own.
struct Half {
    map: Buffer,
    places: Buffer,
    groups: Buffer,
    pressure: Buffer,
    drops: Buffer,
    count: Buffer,
}
struct Pool {
    room: LiquidRoom,
    /// How many shapes it flows around.
    solids: u32,
    halves: [Half; 2],
    /// The numbers of a step, then shapes, sources and forces.
    head: Buffer,
    lists: [Buffer; 3],
    marks: Buffer,
    crowd: Buffer,
    /// Where spray is, for its tension.
    herds: Buffer,
    near: Buffer,
    /// The parts of blocks that drops are near, and the groups for them.
    list: Buffer,
    parts: Buffer,
    /// The same for those that have liquid.
    wet: Buffer,
    wets: Buffer,
    pieces: Buffer,
    slopes: Buffer,
    call: Buffer,
    sums: Buffer,
    tallies: Buffer,
    cells: Buffer,
    /// The flow before forces and pressure, after them, and one to work with.
    flows: [Buffer; 3],
    sides: Buffer,
    open: Buffer,
    skins: [Buffer; 2],
    paint: Buffer,
    paints: Buffer,
    foam: Buffer,
    tints: Buffer,
    /// How many flecks there ever were.
    newest: Buffer,
    scans: [Scan; 2],
    watches: [Watch; 2],
    kernels: Kernels,
    /// One for each of [`ROUNDS`], with its data for each half.
    thicken: Vec<Kernel>,
    data: Vec<(Data, Vec<BindGroup>)>,
}

/// Lists every program with the numbers of the bindings that it uses.
macro_rules! programs {
    ($($name:ident: $shader:ident $entry:literal [$($binding:literal $buffer:ident),*];)*) => {
        struct Kernels { $($name: Kernel,)* levels: Vec<crate::levels::Programs> }
        struct Data { $($name: BindGroup,)* levels: Levels }
        impl Kernels {
            fn of(shaders: &Shaders, levels: Vec<crate::levels::Programs>) -> Self {
                Self { $($name: shaders.$shader($entry),)* levels }
            }
        }
        impl Data {
            fn of(k: &Kernels, b: &Buffers<'_>) -> Self {
                let levels = [(2, b.map), (3, b.places), (10, b.pressure), (11, b.sides), (12, b.open)];
                Self {
                    $($name: k.$name.bind(&[$(($binding, b.$buffer.as_entire_buffer_binding())),*]),)*
                    levels: Levels::new(&k.levels, levels, Some([b.wet, b.wets])),
                }
            }
        }
    };
}
programs! {
    meet: drops "meet" [1 drops_old, 2 count_old, 11 crowd];
    mark: drops "mark" [1 drops_old, 2 count_old, 4 marks, 11 crowd];
    gather: drops "gather" [0 head, 4 marks, 5 map, 6 sums, 13 bodies, 14 feeds];
    place: drops "place" [5 map, 6 sums, 7 places, 8 groups];
    tally: drops "tally" [1 drops_old, 2 count_old, 5 map, 9 tallies];
    sort: drops "sort" [1 drops_old, 2 count_old, 3 drops, 5 map, 9 tallies];
    count_sorted: drops "count_sorted" [9 tallies, 10 count];
    count_fed: drops "count_fed" [10 count];
    wipe: cells "wipe" [4 cells];
    collect: cells "collect" [0 head, 2 map, 4 cells, 5 drops, 6 count, 8 paints, 9 near, 13 bodies, 14 feeds];
    feed: cells "feed" [0 head, 2 map, 3 places, 4 cells, 5 drops, 7 count, 8 paints, 9 near, 13 bodies, 14 feeds];
    tell_all: listing "tell_all" [3 places, 8 near, 18 list, 19 parts];
    told: listing "told" [18 list, 19 parts];
    tell_wet: listing "tell_wet" [12 open, 17 list, 20 wet, 21 wets];
    told_wet: listing "told_wet" [20 wet, 21 wets];
    empty_flow: listing "empty_flow" [8 near, 6 flow, 10 pressure, 12 open];
    empty_skin: listing "empty_skin" [8 near, 14 skin, 15 skin_spare, 16 paint];
    herd: spray "herd" [0 head, 2 map, 4 drops, 8 count, 9 herds];
    flock: spray "flock" [0 head, 2 map, 4 drops, 8 count, 9 herds];
    faces: faces "faces" [0 head, 2 map, 4 cells, 5 before, 6 flow, 13 bodies, 15 forces, 17 list];
    openings: faces "openings" [0 head, 1 map_old, 2 map, 4 cells, 7 flow, 12 open, 13 bodies, 14 skin, 17 list];
    carry: faces "carry" [0 head, 1 map_old, 2 map, 9 pressure_old, 10 pressure, 12 open, 17 list];
    gather_sides: faces "gather_sides" [0 head, 2 map, 4 cells, 6 flow, 11 sides, 12 open, 17 list];
    press: faces "press" [2 map, 6 flow, 10 pressure, 12 open, 17 list];
    extend: faces "extend" [2 map, 6 flow, 17 list];
    extend_more: faces "extend 2" [2 map, 6 flow, 17 list];
    move_: move_ "move_" [0 head, 2 map, 4 drops, 5 before, 6 flow, 8 count, 9 warm, 13 bodies, 15 forces];
    skin: skin "skin_of" [2 map, 4 cells, 5 skin, 6 paint, 17 list];
    smooth: skin "smooth_" [2 map, 7 skin, 5 skin_spare, 17 list];
    smooth_back: skin "smooth_" [2 map, 7 skin_spare, 5 skin, 17 list];
    net: skin "net" [2 map, 7 skin, 5 skin_spare, 8 pieces, 10 call, 11 slopes, 17 list];
    net_done: skin "net_done" [10 call];
    drift: foam "drift" [0 head, 1 foam, 2 map, 5 before, 6 flow, 9 skin, 13 bodies, 15 forces];
    froth: foam "froth" [0 head, 1 foam, 2 map, 7 cells, 9 skin, 10 tints, 11 newest, 12 paint, 17 list];
}
struct Buffers<'a> {
    head: &'a Buffer,
    bodies: &'a Buffer,
    feeds: &'a Buffer,
    forces: &'a Buffer,
    map_old: &'a Buffer,
    pressure_old: &'a Buffer,
    drops_old: &'a Buffer,
    count_old: &'a Buffer,
    map: &'a Buffer,
    places: &'a Buffer,
    groups: &'a Buffer,
    pressure: &'a Buffer,
    drops: &'a Buffer,
    count: &'a Buffer,
    marks: &'a Buffer,
    crowd: &'a Buffer,
    herds: &'a Buffer,
    near: &'a Buffer,
    list: &'a Buffer,
    parts: &'a Buffer,
    wet: &'a Buffer,
    wets: &'a Buffer,
    pieces: &'a Buffer,
    slopes: &'a Buffer,
    call: &'a Buffer,
    sums: &'a Buffer,
    tallies: &'a Buffer,
    cells: &'a Buffer,
    /// The same, for the part that lets drops cool.
    warm: &'a Buffer,
    before: &'a Buffer,
    flow: &'a Buffer,
    spare: &'a Buffer,
    sides: &'a Buffer,
    open: &'a Buffer,
    skin: &'a Buffer,
    skin_spare: &'a Buffer,
    paint: &'a Buffer,
    paints: &'a Buffer,
    foam: &'a Buffer,
    tints: &'a Buffer,
    newest: &'a Buffer,
}
struct Shaders {
    drops: Shader,
    cells: Shader,
    faces: Shader,
    move_: Shader,
    skin: Shader,
    spray: Shader,
    listing: Shader,
    foam: Shader,
    sizes: [(&'static str, f64); 2],
    pieces: f64,
}
impl Shaders {
    fn new(gpu: &Gpu, room: &LiquidRoom) -> Self {
        let shader = |label, pieces: &[&str]| {
            let all: Vec<_> = [GRID, STEP].iter().chain(pieces).copied().collect();
            Shader::new(gpu, label, &all)
        };
        let drops = include_str!("shaders/liquid/drops.wgsl");
        let cells = include_str!("shaders/liquid/cells.wgsl");
        let faces = include_str!("shaders/liquid/faces.wgsl");
        // The map, the sums and the places are those of `drops` here.
        let place = PLACE
            .lines()
            .filter(|l| !l.contains("> map:") && !l.contains("> sums:"));
        let place = place.collect::<Vec<_>>().join("\n");
        Self {
            drops: shader("drops", &[BODIES, drops, &place]),
            cells: shader("cells of liquid", &[BODIES, cells]),
            faces: shader("faces", &[BODIES, FORCES, PARTS, faces]),
            listing: shader(
                "listing",
                &[PARTS, include_str!("shaders/liquid/listing.wgsl")],
            ),
            move_: shader(
                "move drops",
                &[BODIES, FORCES, include_str!("shaders/liquid/move.wgsl")],
            ),
            skin: shader("skin", &[PARTS, include_str!("shaders/liquid/skin.wgsl")]),
            spray: shader(
                "spray",
                &[BODIES, include_str!("shaders/liquid/spray.wgsl")],
            ),
            foam: shader(
                "foam",
                &[
                    BODIES,
                    FORCES,
                    PARTS,
                    include_str!("shaders/liquid/move.wgsl"),
                    include_str!("shaders/liquid/foam.wgsl"),
                ],
            ),
            pieces: pieces(room).into(),
            sizes: [("BLOCKS", room.blocks.into()), ("DROPS", room.drops.into())],
        }
    }
    /// Only with the numbers that the entry point uses.
    fn drops(&self, entry: &str) -> Kernel {
        let sizes = match entry {
            "place" | "tally" | "sort" => &self.sizes[..1],
            "count_sorted" => &self.sizes[..],
            "count_fed" => &self.sizes[1..],
            _ => &[],
        };
        self.drops.kernel(entry, sizes)
    }
    fn cells(&self, entry: &str) -> Kernel {
        let sizes = if entry == "feed" {
            &self.sizes[1..]
        } else {
            &[]
        };
        self.cells.kernel(entry, sizes)
    }
    fn faces(&self, entry: &str) -> Kernel {
        match entry {
            "extend 2" => self.faces.kernel("extend", &[("ROUND", 2.)]),
            _ => self.faces.kernel(entry, &[]),
        }
    }
    fn move_(&self, entry: &str) -> Kernel {
        self.move_.kernel(entry, &[])
    }
    fn foam(&self, entry: &str) -> Kernel {
        self.foam.kernel(entry, &[])
    }
    fn listing(&self, entry: &str) -> Kernel {
        self.listing.kernel(entry, &[])
    }
    fn spray(&self, entry: &str) -> Kernel {
        self.spray.kernel(entry, &[])
    }
    fn skin(&self, entry: &str) -> Kernel {
        match entry {
            "net" | "net_done" => self.skin.kernel(entry, &[("PIECES", self.pieces)]),
            _ => self.skin.kernel(entry, &[]),
        }
    }
}

impl Pool {
    fn new(gpu: &Gpu, room: &LiquidRoom) -> Self {
        let cells = room.blocks * CELLS;
        let none = Usage::empty();
        let levels = Levels::room(room.blocks);
        let halves = [(); 2].map(|()| Half {
            map: gpu.buffer("map", MAP, none),
            places: gpu.buffer("places", room.blocks, none),
            groups: gpu.buffer("groups of liquid", 26, Usage::INDIRECT),
            pressure: gpu.buffer("pressure", levels, none),
            drops: gpu.buffer("drops", room.drops * DROP, none),
            count: gpu.buffer("number of drops", 11, Usage::INDIRECT),
        });
        let sums = gpu.buffer("sums of blocks", MAP, none);
        let tallies = gpu.buffer("tallies of drops", room.blocks + 2, none);
        let sizes = [MAP, room.blocks + 2].map(|n| gpu.upload("how many", &[n], none));
        let scan =
            |data, size: &Buffer, n| Scan::new(gpu, data, size.as_entire_buffer_binding(), n);
        let scans = [
            scan(&sums, &sizes[0], MAP),
            scan(&tallies, &sizes[1], room.blocks + 2),
        ];
        let shaders = Shaders::new(gpu, room);
        let mut pool = Self {
            room: room.clone(),
            solids: 0,
            halves,
            head: gpu.buffer("step of liquid", 20, Usage::UNIFORM),
            lists: [(); 3].map(|()| gpu.buffer("lists of liquid", 64, none)),
            marks: gpu.buffer("marks", MAP, none),
            crowd: gpu.buffer("drops in blocks", MAP, none),
            herds: gpu.buffer("where spray is", (1 << 16) * 7, none),
            near: gpu.buffer("where drops are near", room.blocks * 2, none),
            list: gpu.buffer("parts near drops", (room.blocks * 64 + 1) * 2, none),
            parts: gpu.buffer("groups of parts", 4, Usage::INDIRECT),
            wet: gpu.buffer("parts with liquid", (room.blocks * 64 + 1) * 2, none),
            wets: gpu.buffer("groups with liquid", 7, Usage::INDIRECT),
            slopes: gpu.buffer("slopes of surface", cells, none),
            pieces: gpu.buffer("pieces of surface", pieces(room), none),
            call: gpu.buffer("how many pieces", 5, Usage::INDIRECT),
            sums,
            tallies,
            cells: gpu.buffer("cells", cells * CELL, none),
            flows: [(); 3].map(|()| gpu.buffer("flow", cells * 2, none)),
            sides: gpu.buffer("sides", levels, none),
            open: gpu.buffer("open", levels, none),
            skins: [(); 2].map(|()| gpu.buffer("skin", cells, none)),
            paint: gpu.buffer("paint", cells, none),
            paints: gpu.buffer("paints", 64 * 4, Usage::UNIFORM),
            foam: gpu.buffer("foam", FLECKS * 8, none),
            tints: gpu.buffer("tints of foam", FLECKS, none),
            newest: gpu.buffer("newest foam", 1, none),
            scans,
            watches: [(); 2].map(|()| Watch::new(gpu)),
            kernels: Kernels::of(&shaders, Levels::kernels(gpu, room.blocks, true)),
            thicken: Self::thicken(&shaders),
            data: Vec::new(),
        };
        pool.bind();
        pool
    }
    fn thicken(shaders: &Shaders) -> Vec<Kernel> {
        let sum = ROUNDS.iter().sum::<f32>();
        let share = |v: &f32| [("SHARE", f64::from(v / sum))];
        let kernels = ROUNDS.iter();
        kernels
            .map(|v| shaders.faces.kernel("thicken", &share(v)))
            .collect()
    }
    fn bind(&mut self) {
        let data = [0, 1].map(|half| {
            let (old, new) = (&self.halves[1 - half], &self.halves[half]);
            let buffers = Buffers {
                head: &self.head,
                bodies: &self.lists[0],
                feeds: &self.lists[1],
                forces: &self.lists[2],
                map_old: &old.map,
                pressure_old: &old.pressure,
                drops_old: &old.drops,
                count_old: &old.count,
                map: &new.map,
                places: &new.places,
                groups: &new.groups,
                pressure: &new.pressure,
                drops: &new.drops,
                count: &new.count,
                marks: &self.marks,
                crowd: &self.crowd,
                herds: &self.herds,
                near: &self.near,
                list: &self.list,
                parts: &self.parts,
                wet: &self.wet,
                wets: &self.wets,
                pieces: &self.pieces,
                slopes: &self.slopes,
                call: &self.call,
                sums: &self.sums,
                tallies: &self.tallies,
                cells: &self.cells,
                warm: &self.cells,
                before: &self.flows[0],
                flow: &self.flows[1],
                spare: &self.flows[2],
                sides: &self.sides,
                open: &self.open,
                skin: &self.skins[0],
                skin_spare: &self.skins[1],
                paint: &self.paint,
                paints: &self.paints,
                foam: &self.foam,
                tints: &self.tints,
                newest: &self.newest,
            };
            // There and back again.
            let rounds = self.thicken.iter().enumerate().map(|(i, k)| {
                let ways = [buffers.flow, buffers.spare];
                let (from, to) = (ways[i % 2], ways[1 - i % 2]);
                let data = [(0, buffers.head), (2, buffers.map), (3, buffers.places)];
                let data = data
                    .into_iter()
                    .chain([(4, buffers.cells), (7, from), (6, to)]);
                let data = data.map(|(i, b)| (i, b.as_entire_buffer_binding()));
                k.bind(&data.collect::<Vec<_>>())
            });
            let rounds = rounds.collect();
            (Data::of(&self.kernels, &buffers), rounds)
        });
        self.data = data.into();
    }
    fn paint(&self, gpu: &Gpu) {
        if let Some(colors) = &self.room.colors {
            gpu.queue
                .write_buffer(&self.paints, 0, bytemuck::cast_slice(colors));
        }
    }
    fn upload(&mut self, gpu: &Gpu, liquid: &Liquid, step: u32, seed: u32) {
        self.solids = liquid.colliders.len() as u32;
        let packed = pack::wet(liquid, &self.room, step, seed, ROUNDS.iter().sum());
        gpu.queue
            .write_buffer(&self.head, 0, bytemuck::bytes_of(&packed.head));
        let lists: [&[u8]; 3] = [
            bytemuck::cast_slice(&packed.bodies),
            bytemuck::cast_slice(&packed.feeds),
            bytemuck::cast_slice(&packed.forces),
        ];
        let mut grown = false;
        for (buffer, data) in self.lists.iter_mut().zip(lists) {
            // Only an edit makes these lists longer, not playing.
            if buffer.size() < data.len() as u64 {
                let words = data.len().next_power_of_two() as u32 / 4;
                *buffer = gpu.buffer("lists of liquid", words, Usage::empty());
                grown = true;
            }
            gpu.queue.write_buffer(buffer, 0, data);
        }
        if grown {
            self.bind();
        }
    }
    /// Writes this half of all pairs, and reads the other.
    fn record(&mut self, gpu: &Gpu, encoder: &mut CommandEncoder, liquid: &Liquid, half: usize) {
        let k = &self.kernels;
        let (d, rounds) = &self.data[half];
        let (old, new) = (&self.halves[1 - half], &self.halves[half]);
        // For all cells, and for all drops as they were and as they are.
        let cells = |pass: &mut ComputePass<'_>, kernel: &Kernel, data: &BindGroup| {
            kernel.run(pass, data, &new.groups, ALL);
        };
        let before = |pass: &mut ComputePass<'_>, kernel: &Kernel, data: &BindGroup| {
            kernel.run(pass, data, &old.count, 4);
        };
        let drops = |pass: &mut ComputePass<'_>, kernel: &Kernel, data: &BindGroup| {
            kernel.run(pass, data, &new.count, 4);
        };
        // And for those cells that drops are near.
        let near = |pass: &mut ComputePass<'_>, kernel: &Kernel, data: &BindGroup| {
            kernel.run(pass, data, &self.parts, 0);
        };
        encoder.clear_buffer(&self.tallies, 0, None);
        encoder.clear_buffer(&self.crowd, 0, None);
        for buffer in [&self.near, &self.call, &self.parts, &self.wets] {
            encoder.clear_buffer(buffer, 0, None);
        }
        {
            let pass = &mut gpu.compute(encoder, "blocks");
            before(pass, &k.meet, &d.meet);
            before(pass, &k.mark, &d.mark);
            k.gather.times(pass, &d.gather, MAP / 256);
            self.scans[0].run(pass);
            k.place.times(pass, &d.place, MAP / 256);
        }
        {
            let pass = &mut gpu.compute(encoder, "sort");
            before(pass, &k.tally, &d.tally);
            self.scans[1].run(pass);
            before(pass, &k.sort, &d.sort);
            k.count_sorted.once(pass, &d.count_sorted);
        }
        {
            let pass = &mut gpu.compute(encoder, "collect");
            cells(pass, &k.wipe, &d.wipe);
            drops(pass, &k.collect, &d.collect);
            if liquid.feeds.iter().any(|f| f.amount > 0.) {
                cells(pass, &k.feed, &d.feed);
                k.count_fed.once(pass, &d.count_fed);
            }
        }
        {
            let pass = &mut gpu.compute(encoder, "parts");
            cells(pass, &k.tell_all, &d.tell_all);
            k.told.once(pass, &d.told);
            cells(pass, &k.empty_flow, &d.empty_flow);
        }
        if liquid.tension > 0. {
            encoder.clear_buffer(&self.herds, 0, None);
            let pass = &mut gpu.compute(encoder, "spray");
            drops(pass, &k.herd, &d.herd);
            drops(pass, &k.flock, &d.flock);
        }
        {
            let pass = &mut gpu.compute(encoder, "faces");
            near(pass, &k.faces, &d.faces);
        }
        if liquid.thickness > 0. {
            let pass = &mut gpu.compute(encoder, "thicken");
            for (k, data) in self.thicken.iter().zip(rounds) {
                cells(pass, k, data);
            }
        }
        {
            let pass = &mut gpu.compute(encoder, "pressure: before");
            near(pass, &k.openings, &d.openings);
            near(pass, &k.tell_wet, &d.tell_wet);
            k.told_wet.once(pass, &d.told_wet);
            near(pass, &k.carry, &d.carry);
            near(pass, &k.gather_sides, &d.gather_sides);
        }
        {
            let pass = &mut gpu.compute(encoder, "pressure: levels");
            d.levels.widen(pass, &new.groups);
            d.levels.round(pass, &new.groups);
        }
        {
            let pass = &mut gpu.compute(encoder, "pressure: after");
            near(pass, &k.press, &d.press);
            near(pass, &k.extend, &d.extend);
            near(pass, &k.extend_more, &d.extend_more);
        }
        {
            let pass = &mut gpu.compute(encoder, "move");
            drops(pass, &k.move_, &d.move_);
        }
        {
            let pass = &mut gpu.compute(encoder, "skin");
            cells(pass, &k.empty_skin, &d.empty_skin);
            near(pass, &k.skin, &d.skin);
            near(pass, &k.smooth, &d.smooth);
            near(pass, &k.smooth_back, &d.smooth_back);
            near(pass, &k.net, &d.net);
            k.net_done.once(pass, &d.net_done);
        }
        if self.room.foam {
            let pass = &mut gpu.compute(encoder, "foam");
            k.drift.times(pass, &d.drift, FLECKS / 64);
            near(pass, &k.froth, &d.froth);
        }
        self.watches[0].record(encoder, &new.groups, 24 * 4);
        self.watches[1].record(encoder, &new.count, 4 * 4);
    }
}
