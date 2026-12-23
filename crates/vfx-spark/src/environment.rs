//! Optional inputs in metres, relative to one simulation origin.

/// A square grid of heights in metres, stored in rows along x.
/// Each cell has a diagonal from the low x,z corner to the high one.
pub struct HeightField {
    pub(super) side: u32,
    pub(super) cell: f32,
    pub(super) heights: Vec<f32>,
}

impl HeightField {
    /// Read at most 513 squared samples once, before creating the batch.
    pub fn new(
        side: u32,
        cell: f32,
        mut sample: impl FnMut(u32, u32) -> Option<f32>,
    ) -> Option<Self> {
        if !(2..=513).contains(&side) || !(0.125..=256.).contains(&cell) {
            return None;
        }
        let mut heights = Vec::with_capacity((side * side) as usize);
        for z in 0..side {
            for x in 0..side {
                let y = sample(x, z)?;
                if !(-1e6..=1e6).contains(&y) {
                    return None;
                }
                heights.push(y);
            }
        }
        Some(Self {
            side,
            cell,
            heights,
        })
    }
}

/// Extra inputs for a single slot. Omitted values preserve the authored motion.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Inputs {
    pub(super) seed: Option<u32>,
    pub(super) source: Option<Frame>,
    pub(super) ground: Option<Frame>,
    pub(super) aim: Option<[f32; 3]>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Frame {
    pub shift: [f32; 3],
    pub turn: [f32; 4],
}

impl Frame {
    fn new(shift: [f32; 3], turn: [f32; 4]) -> Option<Self> {
        let norm = turn.iter().map(|x| x * x).sum::<f32>();
        if !(0.9999..=1.0001).contains(&norm) || !shift.iter().all(|x| x.abs() <= 1e6) {
            return None;
        }
        Some(Self { shift, turn })
    }
}

impl Inputs {
    /// Use this seed in place of the document seed. Zero is a valid seed.
    #[must_use]
    pub fn seed(mut self, seed: u32) -> Self {
        self.seed = Some(seed);
        self
    }

    /// Move and turn newborn particles only. Rotation is a unit quaternion in xyzw order.
    #[must_use]
    pub fn source(mut self, shift: [f32; 3], turn: [f32; 4]) -> Option<Self> {
        self.source = Some(Frame::new(shift, turn)?);
        Some(self)
    }

    /// Map simulation positions to the field by rotating, then adding the shift.
    #[must_use]
    pub fn ground(mut self, shift: [f32; 3], turn: [f32; 4]) -> Option<Self> {
        self.ground = Some(Frame::new(shift, turn)?);
        Some(self)
    }

    /// Replace the lightning end shape with a point in simulation space.
    #[must_use]
    pub fn aim(mut self, point: [f32; 3]) -> Option<Self> {
        if point.iter().map(|x| x * x).sum::<f32>() <= 4096. * 4096. {
            self.aim = Some(point);
            Some(self)
        } else {
            None
        }
    }
}
