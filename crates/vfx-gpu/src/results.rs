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
    /// Linear light, from death to birth. At most 64.
    pub colors: Vec<[f32; 3]>,
}
