/// Particles on the graphics card, as solvers give them to drawing and exports.
///
/// Each takes 32 bytes: its place and its age, then its speed and how long it lives. They lie
/// in a ring: number `n` is at `n % capacity`, and those from `first` on are the living ones.
/// Some of them may be dead already, which their age tells.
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
    /// How large one is, in metres.
    pub size: f32,
    /// How long a trail is, in seconds.
    pub trail: f32,
    /// Linear light and the share of the size, from death to birth. At most 64.
    pub colors: Vec<[f32; 4]>,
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
