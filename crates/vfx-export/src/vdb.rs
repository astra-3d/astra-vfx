//! Smoke and fire as OpenVDB files, which programs for film read.
//!
//! The format is written here and not by its library, which is large and in C++. A file has a
//! head, then grids, and each of them a tree: a root, nodes of 4096 and of 128 cells along each
//! side, and leaves of 8. A leaf is just as large as one of our blocks. Cells that are empty are
//! not written, only a bit for each says so.

use vfx_gpu::{Gpu, GpuError, Volume};

/// Blocks along each side of the space of a volume, and cells along a block and in it.
const SPACE: usize = 64;
const SIDE: usize = 8;
const CELLS: usize = SIDE * SIDE * SIDE;
/// How much light smoke of 1 takes away on a metre, as it is drawn.
const DENSE: f32 = vfx_draw::DENSE;
/// What is thinner than this is not written.
const THIN: [f32; 3] = [0.01, 0.01, 0.003];

/// Which axis points up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Up {
    /// As here, and in Houdini and Maya.
    Y,
    /// As in Blender.
    Z,
}

/// A volume that was read back from the graphics card.
pub struct Smoke {
    map: Vec<u32>,
    /// Smoke, heat, fuel and flame.
    matter: Vec<u32>,
    flow: Vec<u32>,
    cell: f32,
    origin: [f32; 3],
}
impl Smoke {
    /// Waits for the card and reads what there is now.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn read(gpu: &Gpu, volume: &Volume) -> Result<Self, GpuError> {
        let map = gpu.read(&volume.map)?;
        let blocks = map.iter().copied().max().unwrap_or(0).min(volume.blocks);
        let words = blocks * CELLS as u32 * 2;
        Ok(Self {
            map,
            matter: gpu.read_first(&volume.matter, words)?,
            flow: gpu.read_first(&volume.flow, words)?,
            cell: volume.cell,
            origin: volume.origin,
        })
    }
    /// Whether there is nothing in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.matter.is_empty()
    }
    /// Where the two words of a cell are.
    fn spot(&self, c: [usize; 3]) -> Option<usize> {
        if c.iter().any(|v| *v >= SPACE * SIDE) {
            return None;
        }
        let [x, y, z] = c.map(|v| v / SIDE);
        let id = *self.map.get(x + SPACE * (y + SPACE * z))? as usize;
        let [x, y, z] = c.map(|v| v % SIDE);
        let at = (id.checked_sub(1)? * CELLS + x + SIDE * (y + SIDE * z)) * 2;
        (at + 1 < self.matter.len()).then_some(at)
    }
    fn halves(words: &[u32], at: usize) -> [f32; 4] {
        let [a, b] = [words[at], words[at + 1]];
        [a & 0xffff, a >> 16, b & 0xffff, b >> 16].map(from_half)
    }
    /// How fast the air in the middle of a cell is, in m/s. It is known at the lower faces.
    fn speed(&self, c: [usize; 3], at: usize) -> [f32; 3] {
        let mine = Self::halves(&self.flow, at);
        [0, 1, 2].map(|k| {
            let mut next = c;
            next[k] += 1;
            let next = self.spot(next);
            let next = next.map_or(mine[k], |at| Self::halves(&self.flow, at)[k]);
            (mine[k] + next) * 0.5
        })
    }
    /// The whole file: `density`, which is how much light is taken away on a metre,
    /// `temperature` and `flame` as they are here, and `velocity` in metres a second.
    #[must_use]
    pub fn to_vdb(&self, up: Up) -> Vec<u8> {
        let [mut density, mut heat, mut flame] = [const { Vec::new() }; 3];
        let mut speed = Vec::new();
        let there = self.map.iter().enumerate().filter(|(_, id)| **id != 0);
        for (block, _) in there {
            let block = [block, block / SPACE, block / (SPACE * SPACE)].map(|v| v % SPACE);
            let first = place(block.map(|v| v * SIDE), up);
            let first = first.map(|v| v / SIDE * SIDE);
            let mut leaves = [const { Leaf::new() }; 4];
            for i in 0..CELLS {
                // In the order of a leaf, where Z goes first.
                let to = [i / 64, i / 8 % 8, i % 8];
                let c = back([0, 1, 2].map(|k| first[k] + to[k]), up);
                let Some(at) = self.spot(c) else { continue };
                let m = Self::halves(&self.matter, at);
                let mut any = false;
                let values = [m[0] * DENSE, m[1], m[3]];
                for ((leaf, value), thin) in leaves.iter_mut().zip(values).zip(THIN) {
                    if value > thin {
                        leaf.add(i, &[value]);
                        any = true;
                    }
                }
                if any {
                    let [x, y, z] = self.speed(c, at);
                    let turned = match up {
                        Up::Y => [x, y, z],
                        Up::Z => [x, -z, y],
                    };
                    leaves[3].add(i, &turned);
                }
            }
            let all = [&mut density, &mut heat, &mut flame, &mut speed];
            for (all, leaf) in all.into_iter().zip(leaves) {
                if leaf.mask != [0; 8] {
                    all.push((first, leaf));
                }
            }
        }
        let corner = |k: usize| f64::from(self.origin[k]);
        let cell = f64::from(self.cell);
        let from = match up {
            Up::Y => [corner(0), corner(1), corner(2)],
            Up::Z => {
                let far = corner(2) + (SPACE * SIDE) as f64 * cell;
                [corner(0), -far, corner(1)]
            }
        };
        // A number stands for the middle of its cell.
        let from = from.map(|v| v + cell * 0.5);
        let grids = [
            ("density", density),
            ("temperature", heat),
            ("flame", flame),
            ("velocity", speed),
        ];
        write(grids, cell, from)
    }
}
/// The place of a cell in the file.
fn place([x, y, z]: [usize; 3], up: Up) -> [usize; 3] {
    match up {
        Up::Y => [x, y, z],
        Up::Z => [x, SPACE * SIDE - 1 - z, y],
    }
}
fn back([x, y, z]: [usize; 3], up: Up) -> [usize; 3] {
    match up {
        Up::Y => [x, y, z],
        Up::Z => [x, z, SPACE * SIDE - 1 - y],
    }
}

/// Which of its cells have something, and only what these have.
struct Leaf {
    mask: [u64; 8],
    values: Vec<u16>,
}
impl Leaf {
    const fn new() -> Self {
        Self {
            mask: [0; 8],
            values: Vec::new(),
        }
    }
    fn add(&mut self, i: usize, values: &[f32]) {
        self.mask[i / 64] |= 1 << (i % 64);
        self.values.extend(values.iter().map(|v| to_half(*v)));
    }
}
type Leaves = Vec<([usize; 3], Leaf)>;

struct Out(Vec<u8>);
impl Out {
    fn text(&mut self, text: &str) {
        self.u32(text.len() as u32);
        self.0.extend(text.as_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
    fn f64s(&mut self, v: [f64; 3]) {
        for v in v {
            self.0.extend(v.to_le_bytes());
        }
    }
    fn note(&mut self, name: &str, kind: &str, value: &[u8]) {
        self.text(name);
        self.text(kind);
        self.u32(value.len() as u32);
        self.0.extend(value);
    }
    /// Which of the children of a node are there. It has no values of its own.
    fn node(&mut self, side: usize, children: impl Iterator<Item = usize>) {
        let mut mask = vec![0_u64; side * side * side / 64];
        for i in children {
            mask[i / 64] |= 1 << (i % 64);
        }
        for word in &mask {
            self.u64(*word);
        }
        for _ in &mask {
            self.u64(0);
        }
        // All that is not there is empty.
        self.0.push(0);
    }
}

const MAGIC: u64 = 0x5644_4220;
const FORMAT: u32 = 224;
/// Only cells that are there are written.
const ACTIVE_ONLY: u32 = 2;

fn write(grids: [(&str, Leaves); 4], cell: f64, from: [f64; 3]) -> Vec<u8> {
    let mut out = Out(Vec::new());
    out.u64(MAGIC);
    out.u32(FORMAT);
    // The version of the library that knows this format.
    out.u32(10);
    out.u32(0);
    // It is said where each grid begins.
    out.0.push(1);
    // A name for the file that programs do not compare. Always the same, so that the same
    // effect gives the same file.
    out.0.extend(b"00000000-0000-4000-8000-000000000000");
    out.u32(1);
    out.note("creator", "string", b"Astra VFX");
    // Also those without anything, as programs miss a grid that comes only in later frames.
    out.u32(grids.len() as u32);
    for (name, leaves) in grids {
        grid(&mut out, name, leaves, cell, from);
    }
    out.0
}
fn grid(out: &mut Out, name: &str, mut leaves: Leaves, cell: f64, from: [f64; 3]) {
    let is_speed = name == "velocity";
    out.text(name);
    out.text(if is_speed {
        "Tree_vec3s_5_4_3_HalfFloat"
    } else {
        "Tree_float_5_4_3_HalfFloat"
    });
    out.text("");
    // Where it begins, where its values begin, and where it ends.
    let places = out.0.len();
    for _ in 0..3 {
        out.u64(0);
    }
    let mark = |out: &mut Out, i: usize| {
        let at = (out.0.len() as u64).to_le_bytes();
        out.0[places + i * 8..][..8].copy_from_slice(&at);
    };
    mark(out, 0);
    out.u32(ACTIVE_ONLY);
    out.u32(if is_speed { 4 } else { 3 });
    let class: &[u8] = if is_speed { b"unknown" } else { b"fog volume" };
    out.note("class", "string", class);
    out.note("is_saved_as_half_float", "bool", &[1]);
    out.note("name", "string", name.as_bytes());
    if is_speed {
        out.note("vector_type", "string", b"contravariant relative");
    }
    // Where cells are: moved, scaled, and what follows from the scale.
    out.text("UniformScaleTranslateMap");
    out.f64s(from);
    out.f64s([cell; 3]);
    out.f64s([cell; 3]);
    out.f64s([1. / cell; 3]);
    out.f64s([1. / (cell * cell); 3]);
    out.f64s([0.5 / cell; 3]);

    // The tree. All of the space lies in one node of 4096 cells.
    out.u32(1);
    // What there is where nothing is.
    for _ in 0..if is_speed { 3 } else { 1 } {
        out.u32(0);
    }
    out.u32(0);
    out.u32(u32::from(!leaves.is_empty()));
    if !leaves.is_empty() {
        tree(out, &mut leaves);
    }
    mark(out, 1);
    for (_, leaf) in &leaves {
        for word in leaf.mask {
            out.u64(word);
        }
        out.0.push(0);
        for v in &leaf.values {
            out.0.extend(v.to_le_bytes());
        }
    }
    mark(out, 2);
}
/// The nodes and what they have, and puts the leaves in their order.
fn tree(out: &mut Out, leaves: &mut Leaves) {
    for _ in 0..3 {
        out.u32(0);
    }
    let large = |c: &[usize; 3]| (c[0] >> 7) << 10 | (c[1] >> 7) << 5 | c[2] >> 7;
    let small = |c: &[usize; 3]| {
        let [x, y, z] = c.map(|v| (v & 127) >> 3);
        x << 8 | y << 4 | z
    };
    leaves.sort_unstable_by_key(|(c, _)| (large(c), small(c)));
    let nodes: Vec<_> = leaves
        .chunk_by(|(a, _), (b, _)| large(a) == large(b))
        .collect();
    out.node(32, nodes.iter().map(|n| large(&n[0].0)));
    for node in nodes {
        out.node(16, node.iter().map(|(c, _)| small(c)));
        for (_, leaf) in node {
            for word in leaf.mask {
                out.u64(word);
            }
        }
    }
}

fn from_half(half: u32) -> f32 {
    let (up, part) = ((half >> 10) & 31, (half & 1023) as f32 / 1024.);
    let size = match up {
        0 => part * 2_f32.powi(-14),
        // Endless or no number at all.
        31 => 0.,
        _ => (1. + part) * 2_f32.powi(up as i32 - 15),
    };
    if half >> 15 & 1 == 1 { -size } else { size }
}
fn to_half(v: f32) -> u16 {
    let sign = if v < 0. { 0x8000 } else { 0 };
    let v = if v.is_finite() {
        v.abs().min(65504.)
    } else {
        0.
    };
    // Numbers of 32 bits have 127 in the middle and 13 bits more. Small ones have no 1 in front.
    let bits = if v < 2_f32.powi(-14) {
        (v * 2_f32.powi(24)).round() as u32
    } else {
        ((v.to_bits() - (112 << 23)) + 0xfff + (v.to_bits() >> 13 & 1)) >> 13
    };
    sign | bits.min(0x7bff) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_go_there_and_back() {
        for half in (0..0x7c00).chain(0x8001..0xfc00) {
            assert_eq!(u32::from(to_half(from_half(half))), half);
        }
        assert_eq!(to_half(1e9), 0x7bff);
        assert_eq!(to_half(f32::NAN), 0);
        assert_eq!(from_half(u32::from(to_half(0.3))), 0.300_048_83);
    }
    /// One cell with smoke, whose neighbour only has air that moves.
    fn speck() -> Smoke {
        let mut map = vec![0; SPACE * SPACE * SPACE];
        map[1 + SPACE * (2 + SPACE * 3)] = 1;
        let (mut matter, mut flow) = (vec![0; CELLS * 2], vec![0; CELLS * 2]);
        // Cell 4, 5, 6 of the block, so 12, 21, 30 of the space.
        let at = (4 + SIDE * (5 + SIDE * 6)) * 2;
        matter[at] = u32::from(to_half(0.5)) | u32::from(to_half(2.)) << 16;
        flow[at] = u32::from(to_half(1.));
        flow[at + 2] = u32::from(to_half(3.));
        flow[at + 1] = u32::from(to_half(-8.));
        Smoke {
            map,
            matter,
            flow,
            cell: 0.1,
            origin: [-25.6; 3],
        }
    }
    #[test]
    fn a_file_has_what_is_there_and_nothing_else() {
        let file = speck().to_vdb(Up::Y);
        assert_eq!(&file[..8], &[0x20, 0x42, 0x44, 0x56, 0, 0, 0, 0]);
        let has = |text: &str| file.windows(text.len()).any(|w| w == text.as_bytes());
        assert!(
            ["density", "temperature", "flame", "velocity"]
                .into_iter()
                .all(has)
        );
        // The one for flame is empty. Three grids of one leaf each, whose size is mostly that of the two large nodes.
        let nodes = 3 * (2 * 4096 + 2 * 512 + 2 * 64);
        assert!(
            (nodes..nodes + 2000).contains(&file.len()),
            "{}",
            file.len()
        );
    }
    #[test]
    fn cells_are_turned_and_found_again() {
        let smoke = speck();
        for up in [Up::Y, Up::Z] {
            assert_eq!(back(place([12, 21, 30], up), up), [12, 21, 30]);
        }
        assert_eq!(place([12, 21, 30], Up::Z), [12, 481, 21]);
        let at = smoke.spot([12, 21, 30]).unwrap();
        // Between both faces, or as the only one that is known.
        assert_eq!(smoke.speed([12, 21, 30], at), [2., 0., -4.]);
        assert_eq!(smoke.spot([0, 0, 0]), None);
        assert_eq!(smoke.spot([512, 0, 0]), None);
    }
}
