use bytemuck::{Pod, Zeroable};
use vfx_gpu::{Gpu, Kernel, Shader, Surface, Volume};
use vfx_plan::{Body, PackedBody};
use wgpu::BufferUsages as Usage;

/// The most shapes that are drawn as rock at once.
const MOST: usize = 64;
/// Parts of the space of a solver, and of three times half as many along each side.
const PARTS: u32 = 64 * 64 * 64 + 32 * 32 * 32 + 16 * 16 * 16 + 8 * 8 * 8;
/// The most blocks of a liquid.
const BLOCKS: u32 = vfx_plan::MOST_WET_BLOCKS;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Head {
    lava: [f32; 4],
    fire: [f32; 4],
    count: u32,
    grain: f32,
    gaps: [u32; 2],
}

/// Shapes that are seen as rock, and the light that the first lava and the first fire throw on
/// them.
pub struct Rocks {
    pub head: wgpu::Buffer,
    pub bodies: wgpu::Buffer,
    /// Of lava, then of fire.
    pub levels: [wgpu::Buffer; 2],
    sums: wgpu::Buffer,
    gather: Kernel,
    fill: Kernel,
    fill_fire: Kernel,
    shrink: [Kernel; 3],
}
impl Rocks {
    pub fn new(gpu: &Gpu) -> Self {
        let shader = Shader::new(gpu, "light around lava", &[include_str!("lit.wgsl")]);
        let none = Usage::empty();
        Self {
            head: gpu.buffer("head of rock", size_of::<Head>() as u32 / 4, Usage::UNIFORM),
            bodies: gpu.buffer("rock", (MOST * size_of::<PackedBody>() / 4) as u32, none),
            levels: ["light of lava", "light of fire"].map(|n| gpu.buffer(n, PARTS * 4, none)),
            sums: gpu.buffer("light of blocks", BLOCKS * 4, none),
            gather: shader.kernel("gather", &[]),
            fill: shader.kernel("fill", &[]),
            fill_fire: shader.kernel("fill_fire", &[]),
            shrink: [1., 2., 3.].map(|level| shader.kernel("shrink", &[("LEVEL", level)])),
        }
    }
    /// Uploads the shapes and finds out how much light comes from where. `fire` comes with what
    /// is in its blocks.
    pub fn prepare(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        rocks: &[Body],
        surfaces: &[Surface],
        fire: Option<(&Volume, &wgpu::Buffer)>,
    ) {
        let rocks = &rocks[..rocks.len().min(MOST)];
        let packed: Vec<_> = rocks.iter().map(PackedBody::new).collect();
        gpu.queue
            .write_buffer(&self.bodies, 0, bytemuck::cast_slice(&packed));
        let thin: f32 = rocks.iter().map(|b| b.half.min_element()).sum();
        let lava = surfaces.iter().find(|s| s.molten);
        let space = |[x, y, z]: [f32; 3], cell| [x, y, z, cell];
        let head = Head {
            lava: lava.map_or([0.; 4], |s| space(s.origin, s.cell)),
            fire: fire.map_or([0.; 4], |(v, _)| space(v.origin, v.cell)),
            count: rocks.len() as u32,
            // Bulges as large as what is thin among them.
            grain: (thin / rocks.len().max(1) as f32 * 1.1).max(1e-3),
            gaps: [0; 2],
        };
        gpu.queue
            .write_buffer(&self.head, 0, bytemuck::bytes_of(&head));
        let whole = wgpu::Buffer::as_entire_buffer_binding;
        let mut pass = gpu.compute(encoder, "rock: light of lava and fire");
        if let Some((s, paint)) = lava.and_then(|s| Some((s, s.paint.as_ref()?))) {
            let data = self.gather.bind(&[
                (1, whole(&s.map)),
                (2, whole(&s.places)),
                (3, whole(&s.skin)),
                (4, whole(paint)),
                (5, whole(&s.paints)),
                (6, whole(&self.sums)),
            ]);
            self.gather.times(&mut pass, &data, BLOCKS);
            let data = [
                (1, whole(&s.map)),
                (7, whole(&self.sums)),
                (9, whole(&self.levels[0])),
            ];
            self.fill.times(&mut pass, &self.fill.bind(&data), 1024);
            self.halve(&mut pass, &self.levels[0]);
        }
        if let Some((v, found)) = fire {
            let data = [
                (1, whole(&v.map)),
                (8, whole(found)),
                (9, whole(&self.levels[1])),
            ];
            let data = self.fill_fire.bind(&data);
            self.fill_fire.times(&mut pass, &data, 1024);
            self.halve(&mut pass, &self.levels[1]);
        }
    }
    fn halve(&self, pass: &mut wgpu::ComputePass<'_>, levels: &wgpu::Buffer) {
        for (kernel, groups) in self.shrink.iter().zip([512, 64, 8]) {
            let data = kernel.bind(&[(9, levels.as_entire_buffer_binding())]);
            kernel.times(pass, &data, groups);
        }
    }
}
