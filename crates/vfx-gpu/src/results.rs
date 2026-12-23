/// Code for shaders: `weight(number, variety)` tells how heavy a particle is, as a share of its
/// size. Its number is that from [`Points::first`] on, without the capacity taken off.
pub const WEIGHT: &str = include_str!("weight.wgsl");

/// Particles on the graphics card, as solvers give them to drawing and exports.
///
/// Each takes 32 bytes: its place and its age, then its speed and how long it lives. They lie
/// in a ring: number `n` is at `n % capacity`, and those from `first` on are the living ones.
/// Some of them may be dead already, which their age tells. A life below 0 means that it still
/// flies unseen with another one, until that bursts.
#[derive(Clone, Debug)]
pub struct Points {
    /// The ring.
    pub data: wgpu::Buffer,
    /// A power of two.
    pub capacity: u32,
    /// The number of the oldest.
    pub first: u32,
    /// How many there are.
    pub count: u32,
    /// How large one is, in metres, times its [`WEIGHT`].
    pub size: f32,
    /// How different they are, from 0 to 1.
    pub variety: f32,
    /// How many steps were done, for what flickers.
    pub moment: u32,
    /// How long a trail is, in seconds.
    pub trail: f32,
    /// Linear light and the share of the size, from death to birth. At most 64.
    pub colors: Vec<[f32; 4]>,
    /// Where they were. None where a trail is so short that it is a straight line.
    pub path: Option<Path>,
}

/// Where particles were, for trails that bend.
///
/// Each has so many rows of three numbers, one after the other, in the order of
/// [`Points::data`]. All write the same row at the same moment, and the rows go round.
#[derive(Clone, Debug)]
pub struct Path {
    /// The places.
    pub data: wgpu::Buffer,
    /// How many each has.
    pub rows: u32,
    /// The one that was written last.
    pub newest: u32,
    /// How many seconds ago that was.
    pub since: f32,
    /// How many seconds lie between two rows.
    pub apart: f32,
}

/// Lines on the graphics card, as solvers give them to drawing and exports.
///
/// They are made of straight pieces, in any order. Each takes 32 bytes: one end and how thick
/// it is in metres, then the other end and two floats of 16 bits: where in the colours it is
/// and how bright. A piece without thickness is not there.
#[derive(Clone, Debug)]
pub struct Lines {
    /// The pieces.
    pub data: wgpu::Buffer,
    /// How many there are.
    pub count: u32,
    /// Linear light and the share of the width, from the end of a line's life to its
    /// beginning. At most 64.
    pub colors: Vec<[f32; 4]>,
}

/// Foam on the graphics card, as solvers give it to drawing and exports.
#[derive(Clone, Debug)]
pub struct Foam {
    /// As [`Points::data`]. Those as old as their life are not there.
    pub data: wgpu::Buffer,
    /// A word for each: a byte each for the roots of red, green and blue of the paint that it came
    /// from, then a number by chance.
    pub tints: wgpu::Buffer,
    /// How many there can be.
    pub count: u32,
}

/// The surface of a liquid on the graphics card, as solvers give it to drawing and exports.
///
/// Its blocks lie as those of a [`Volume`].
#[derive(Clone, Debug)]
pub struct Surface {
    /// The map.
    pub map: wgpu::Buffer,
    /// The number in the map for each block that is there.
    pub places: wgpu::Buffer,
    /// A word for each cell, of which the lower half is a float: how far the middle of the cell
    /// is from the surface, in cells, below 0 inside. No more than about one cell is known.
    pub skin: wgpu::Buffer,
    /// Where in the space between the middles of a cell and the next ones a corner of the
    /// surface is: 10 bits along each axis. Only for cells that have one.
    pub corners: wgpu::Buffer,
    /// Which way the surface faces there: a place on an octahedron laid out flat, as two
    /// numbers of 16 bits.
    pub slopes: wgpu::Buffer,
    /// Pieces with four corners. A word has the cell in 24 bits, two for the axis that the piece
    /// goes across, and one that is set where it faces the lower side. Its corners are that of the
    /// cell and those one before it along the other axes.
    pub pieces: wgpu::Buffer,
    /// What an indirect call needs to draw all pieces with four corners each.
    pub call: wgpu::Buffer,
    /// Drops, of which some fly on their own. Five words each: the place in cells from the
    /// corner of the space, and four floats of 16 bits: the speed and the place in `paints`.
    pub spray: wgpu::Buffer,
    /// From the byte [`Self::SPRAY`] on what an indirect call needs to draw the spray with four
    /// corners each, and then the number of the first one.
    pub count: wgpu::Buffer,
    /// 64 colours for the spray, as linear light.
    pub paints: wgpu::Buffer,
    /// Whether it glows. Then `paint` is how hot it is, from 0 to 1, and `paints` what it sends out.
    pub molten: bool,
    /// Its foam. None where nobody asks for it.
    pub foam: Option<Foam>,
    /// The shapes that it flows around, as the shaders of the plan have them, and how many.
    pub solids: (wgpu::Buffer, u32),
    /// A word for each cell with its paint, a byte each for the roots of red, green and blue.
    /// None for clear water.
    pub paint: Option<wgpu::Buffer>,
    /// The size of a cell in metres.
    pub cell: f32,
    /// The lowest corner of the space in metres.
    pub origin: [f32; 3],
}

impl Surface {
    /// Where in [`Self::count`] the call for drawing spray is.
    pub const SPRAY: u64 = 24;
}

/// Smoke and fire on the graphics card, as solvers give them to drawing and exports.
///
/// Space has 64 blocks along each side, and a block 8 cells. The map has a number for every
/// block, with X first and Z last: 0 where there is nothing, or one more than its place among
/// the blocks that are there.
#[derive(Clone, Debug)]
pub struct Volume {
    /// The map.
    pub map: wgpu::Buffer,
    /// The number in the map for each block that is there.
    pub places: wgpu::Buffer,
    /// Two words for each cell of each block, with four floats of 16 bits: smoke, heat, fuel
    /// and flame.
    pub matter: wgpu::Buffer,
    /// Two words for each cell of each block, with three floats of 16 bits: how fast air flows
    /// through its lower face along each axis, in m/s.
    pub flow: wgpu::Buffer,
    /// How many groups of 256 it takes for 64 parts of each block that is there, as three
    /// numbers from this one on.
    pub groups: (wgpu::Buffer, u64),
    /// The most blocks that there can be.
    pub blocks: u32,
    /// The size of a cell in metres.
    pub cell: f32,
    /// The lowest corner of the space in metres.
    pub origin: [f32; 3],
    /// Linear light that smoke reflects, from none to a lot of it. At most 64.
    pub smoke: Vec<[f32; 4]>,
    /// Linear light that fire gives, from cold to hot. At most 64.
    pub fire: Vec<[f32; 4]>,
}

/// Draw 64 instances per range, skipping lanes at or above count.
/// Slots index the point buffer or, for lines, the line buffer.
/// Path offsets count positions. A part of zero is the particle head.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Zeroable, bytemuck::Pod)]
pub struct DrawRange {
    /// Owner in the caller's list of transforms.
    pub owner: u32,
    /// Original birth number of lane zero.
    pub first: u32,
    /// Physical record for lane zero.
    pub slot: u32,
    /// Number of valid lanes.
    pub count: u32,
    /// History offset for lane zero.
    pub path: u32,
    /// Zero for a head or trunk. Trail segments and forks start at one.
    pub part: u32,
    /// Palette index.
    pub palette: u32,
    /// One for line data, zero for points.
    pub lines: u32,
}

/// A borrowed view of many point, path and line buffers in a single draw.
pub struct Groups<'a> {
    /// Particle records in Points format.
    pub points: &'a wgpu::Buffer,
    /// Trail samples as packed xyz.
    pub paths: &'a wgpu::Buffer,
    /// Line records in Lines format.
    pub lines: &'a wgpu::Buffer,
    /// One DrawRange per group of 64.
    pub ranges: &'a wgpu::Buffer,
    /// 64 linear colours per palette.
    pub colors: &'a wgpu::Buffer,
    /// Number of groups to draw.
    pub count: u32,
}
