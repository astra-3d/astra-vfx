use std::sync::Arc;

use vfx_gpu::{Gpu, Kernel, Shader};
use wgpu::{BindGroup, Buffer, ComputePass};

use crate::GRID;

/// How often the pressure of a level is made better, before and after the coarser ones.
const RELAX: u32 = 2;
/// And on the coarsest, which nothing else helps.
const COARSEST: u32 = 8;

/// A grid that pressure is solved on.
#[derive(Clone, Copy)]
struct Level {
    /// Cells along each side: of a block, or of the space where it is stored whole.
    side: u32,
    base: u32,
    whole: bool,
}
impl Level {
    fn all(blocks: u32) -> [Self; 8] {
        let mut base = 0;
        [8_u32, 4, 2, 1, 32, 16, 8, 4].map(|side| {
            // Blocks come first, and all levels after them are whole.
            let whole = base >= 585 * blocks;
            let level = Self { side, base, whole };
            base += side * side * side * if whole { 1 } else { blocks };
            level
        })
    }
    fn cells(self) -> u32 {
        self.side * self.side * self.side
    }
    fn run(self, half: bool, call: &Call, pass: &mut ComputePass<'_>, groups: &Buffer) {
        if self.whole {
            let cells = self.cells() / if half { 2 } else { 1 };
            return call.0.times(pass, &call.1, cells.div_ceil(256));
        }
        // As in blocks.wgsl.
        let at = match (self.side, half) {
            (8, false) => 0,
            (8, true) => 1,
            (4, false) => 2,
            (4, true) => 3,
            (2, false) => 4,
            (2, true) => 5,
            _ => 6,
        };
        call.0.run(pass, &call.1, groups, at * 12);
    }
}

struct Call(Arc<Kernel>, BindGroup);
impl Clone for Call {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0), self.1.clone())
    }
}

/// The programs for a level: those for each half of its cells, and the ways to and from the
/// next coarser one, with how open that is.
pub struct Programs {
    level: Level,
    relax: [Arc<Kernel>; 2],
    coarser: Option<[Arc<Kernel>; 3]>,
    /// Each half of its cells, and the way from the coarser one, for a list of parts.
    listed: Option<[Arc<Kernel>; 3]>,
}
#[derive(Clone)]
struct Work {
    level: Level,
    relax: [Call; 2],
    coarser: Option<[Call; 3]>,
    /// With the groups for the list.
    listed: Option<([Call; 3], Buffer)>,
}
/// Solves the pressure on coarser and coarser grids.
#[derive(Clone)]
pub struct Levels(Vec<Work>);

impl Levels {
    /// How many numbers all levels take together.
    pub fn room(blocks: u32) -> u32 {
        let [.., last] = Level::all(blocks);
        last.base + last.cells()
    }
    /// `airy` where cells that are not open are air and not solid.
    pub fn kernels(gpu: &Gpu, blocks: u32, airy: bool) -> Vec<Programs> {
        let pieces = [
            GRID,
            crate::liquid::PARTS,
            include_str!("shaders/levels.wgsl"),
        ];
        let shader = Shader::new(gpu, "levels", &pieces);
        let levels = Level::all(blocks);
        let programs = levels.iter().enumerate().map(|(i, level)| {
            let number = |b: bool| f64::from(u8::from(b));
            let mut constants = vec![
                ("BLOCKS", f64::from(blocks)),
                ("SIDE", f64::from(level.side)),
                ("BASE", f64::from(level.base)),
                ("WHOLE", number(level.whole)),
                ("AIRY", number(airy)),
            ];
            let relax = [0., 1.].map(|color| {
                let mut constants = constants.clone();
                constants.push(("COLOR", color));
                Arc::new(shader.kernel("relax", &constants))
            });
            let coarser = levels.get(i + 1).map(|next| {
                // Beyond the last cell the pressure is 0, half a cell of the finest grid away
                // and half a cell of this one.
                let far = |side: u32| 0.5 + 0.5 / f64::from(8 / side);
                let nearer = if next.whole {
                    1.
                } else {
                    far(level.side) / far(next.side)
                };
                constants.extend([
                    ("COARSE_SIDE", f64::from(next.side)),
                    ("COARSE_BASE", f64::from(next.base)),
                    ("COARSE_WHOLE", number(next.whole)),
                ]);
                ["go_down", "go_up", "widen"].map(|entry| {
                    let mut constants = constants.clone();
                    if entry == "widen" {
                        constants.push(("NEARER", nearer));
                    }
                    Arc::new(shader.kernel(entry, &constants))
                })
            });
            // Little of a liquid's space is liquid, so on the finest level it lists its cells.
            let listed = (airy && i == 0).then(|| {
                [
                    ("relax_listed", 0.),
                    ("relax_listed", 1.),
                    ("go_up_listed", 0.),
                ]
                .map(|(entry, color)| {
                    let mut constants = constants.clone();
                    constants.push(("COLOR", color));
                    Arc::new(shader.kernel(entry, &constants))
                })
            });
            Programs {
                listed,
                level: *level,
                relax,
                coarser,
            }
        });
        programs.collect()
    }
    /// With the map, the places, the pressure, its sides and how open faces are.
    /// Also the list of cells that have to be solved, with its groups, for those that are
    /// `airy`.
    pub fn new(
        programs: &[Programs],
        buffers: [(u32, &Buffer); 5],
        list: Option<[&Buffer; 2]>,
    ) -> Self {
        let listed = list.map(|[list, _]| (17, list));
        let buffers: Vec<_> = buffers.into_iter().chain(listed).collect();
        // Each program gets only what it uses.
        let call = |kernel: &Arc<Kernel>, uses: &[u32]| {
            let data = buffers.iter().filter(|(i, _)| uses.contains(i));
            let data = data.map(|(i, b)| (*i, b.as_entire_buffer_binding()));
            let data: Vec<_> = data.collect();
            Call(Arc::clone(kernel), kernel.bind(&data))
        };
        let all = [2, 3, 10, 11, 12];
        let works = programs.iter().map(|p| Work {
            level: p.level,
            listed: p
                .listed
                .as_ref()
                .zip(list)
                .map(|([a, b, up], [_, groups])| {
                    let relax = [2, 10, 11, 12, 17];
                    let calls = [call(a, &relax), call(b, &relax), call(up, &[2, 10, 12, 17])];
                    (calls, groups.clone())
                }),
            relax: p.relax.each_ref().map(|k| call(k, &all)),
            coarser: p.coarser.as_ref().map(|[down, up, widen]| {
                [
                    call(down, &all),
                    call(up, &[2, 3, 10, 12]),
                    call(widen, &[2, 3, 12]),
                ]
            }),
        });
        Self(works.collect())
    }
    /// Finds how open the faces of all coarser levels are.
    pub fn widen(&self, pass: &mut ComputePass<'_>, groups: &Buffer) {
        for pair in self.0.windows(2) {
            if let Some([_, _, widen]) = &pair[0].coarser {
                pair[1].level.run(false, widen, pass, groups);
            }
        }
    }
    /// Goes down to the coarsest level and back.
    pub fn round(&self, pass: &mut ComputePass<'_>, groups: &Buffer) {
        let relax = |pass: &mut ComputePass<'_>, work: &Work, times, first: usize| {
            for _ in 0..times {
                for color in [first, 1 - first] {
                    if let Some((calls, groups)) = &work.listed {
                        let Call(kernel, data) = &calls[color];
                        kernel.run(pass, data, groups, 4 * 4);
                    } else {
                        work.level.run(true, &work.relax[color], pass, groups);
                    }
                }
            }
        };
        for pair in self.0.windows(2) {
            relax(pass, &pair[0], RELAX, 0);
            if let Some([down, _, _]) = &pair[0].coarser {
                pair[1].level.run(false, down, pass, groups);
            }
        }
        if let Some(last) = self.0.last() {
            relax(pass, last, COARSEST, 0);
        }
        for work in self.0.iter().rev() {
            if let Some([_, up, _]) = &work.coarser {
                if let Some(([_, _, Call(kernel, data)], groups)) = &work.listed {
                    kernel.run(pass, data, groups, 0);
                } else {
                    work.level.run(false, up, pass, groups);
                }
                // In the other order, so that neither half is better off.
                relax(pass, work, RELAX, 1);
            }
        }
    }
}
