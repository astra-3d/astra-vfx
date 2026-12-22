//! Learns from the card whether everything has room, a few steps late and without waiting.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use vfx_gpu::Gpu;
use wgpu::{Buffer, BufferUsages as Usage, CommandEncoder, MapMode};

const FREE: u8 = 0;
const COPIED: u8 = 1;
const COMING: u8 = 2;
const HERE: u8 = 3;

pub struct Watch {
    copy: Buffer,
    state: Arc<AtomicU8>,
    pub is_full: bool,
}
impl Watch {
    pub fn new(gpu: &Gpu) -> Self {
        let copy = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("blocks wanted"),
            size: 8,
            usage: Usage::MAP_READ | Usage::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            copy,
            state: Arc::new(AtomicU8::new(FREE)),
            is_full: false,
        }
    }
    /// `counts` has at `at` how many blocks were wanted, and then how many there are.
    pub fn record(&mut self, encoder: &mut CommandEncoder, counts: &Buffer, at: u64) {
        match self.state.load(Ordering::Acquire) {
            // The step that copied has been handed in by now.
            COPIED => {
                self.state.store(COMING, Ordering::Release);
                let state = Arc::clone(&self.state);
                self.copy.map_async(MapMode::Read, .., move |result| {
                    let next = if result.is_ok() { HERE } else { FREE };
                    state.store(next, Ordering::Release);
                });
            }
            HERE => {
                if let Ok(view) = self.copy.get_mapped_range(..) {
                    let words: &[u32] = bytemuck::cast_slice(&view);
                    self.is_full = words[0] > words[1];
                }
                self.copy.unmap();
                self.state.store(FREE, Ordering::Release);
            }
            _ => {}
        }
        if self.state.load(Ordering::Acquire) == FREE {
            encoder.copy_buffer_to_buffer(counts, at, &self.copy, 0, 8);
            self.state.store(COPIED, Ordering::Release);
        }
    }
}
