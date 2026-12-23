use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use wgpu::{Buffer, BufferUsages as Usage, CommandEncoder, MapMode};

use crate::Gpu;

/// Memory is made in pieces of this size, and given out in pages.
const CHUNK: u64 = 64 << 20;
const PAGE: u64 = 64 << 10;
const PAGES: u32 = (CHUNK / PAGE) as u32;
/// Steps between two that are kept, as long as there is room.
const APART: u32 = 8;
/// The most counts that a state can have.
const COUNTS: usize = 64;

/// A buffer, how many bytes one thing in it takes, and which count says how many there are.
type Part = (Buffer, u64, Option<usize>);

/// What the memory of a [`Keep`] is called.
pub const KEPT: &str = "steps to go back to";

/// Everything a solver needs to go on from a step.
#[derive(Default)]
pub struct State {
    /// Numbers that only the card knows: where they are in bytes, and the most they can be.
    pub counts: Vec<(Buffer, u64, u32)>,
    /// Buffers, how many bytes one thing in them takes, and which count says how many there
    /// are. Without one, it is that many bytes.
    pub parts: Vec<Part>,
}
impl State {
    /// Adds all of a buffer.
    pub fn whole(&mut self, buffer: &Buffer) {
        self.parts.push((buffer.clone(), buffer.size(), None));
    }
    /// Adds what another solver needs.
    pub fn and(&mut self, other: Self) {
        let before = self.counts.len();
        self.counts.extend(other.counts);
        let parts = other.parts.into_iter();
        self.parts
            .extend(parts.map(|(b, each, count)| (b, each, count.map(|c| c + before))));
    }
}

struct Kept<T> {
    /// For each part, in the order of its bytes.
    pages: Vec<Vec<u32>>,
    sizes: Vec<(u64, Option<usize>)>,
    /// What there was room for, and later what there was.
    counts: Vec<u32>,
    /// Whether the card has said that everything had room.
    sure: bool,
    more: T,
}

const FREE: u8 = 0;
const COPIED: u8 = 1;
const COMING: u8 = 2;
const HERE: u8 = 3;
const FAILED: u8 = 4;

/// Keeps some steps on the card, so that going back needs only the few steps after one of them.
///
/// Nothing waits: how much there is to copy is guessed from what the card said a few steps ago.
/// When it says how much there really was, what is left over is given back, or the step is
/// dropped if it did not fit. Where memory ends, every other step goes.
pub struct Keep<T> {
    gpu: Gpu,
    chunks: Vec<Buffer>,
    used: Vec<bool>,
    kept: BTreeMap<u32, Kept<T>>,
    apart: u32,
    /// The counts as the card said last.
    known: Vec<u32>,
    answer: Buffer,
    state: Arc<AtomicU8>,
    /// How many counts come, and the step that they are about if it is kept.
    asked: (usize, Option<u32>),
}
impl<T: Clone> Keep<T> {
    /// Without any memory yet.
    #[must_use]
    pub fn new(gpu: &Gpu) -> Self {
        let answer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("how much is kept"),
            size: COUNTS as u64 * 4,
            usage: Usage::MAP_READ | Usage::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            gpu: gpu.clone(),
            chunks: Vec::new(),
            used: Vec::new(),
            kept: BTreeMap::new(),
            apart: APART,
            known: Vec::new(),
            answer,
            state: Arc::new(AtomicU8::new(FREE)),
            asked: (0, None),
        }
    }
    /// Forgets all steps, and takes so much memory from now on.
    pub fn clear(&mut self, bytes: u64) {
        self.kept.clear();
        self.apart = APART;
        self.asked.1 = None;
        let chunks = (bytes / CHUNK) as usize;
        self.chunks.truncate(chunks);
        while self.chunks.len() < chunks {
            let words = (CHUNK / 4) as u32;
            let chunk = self.gpu.buffer(KEPT, words, Usage::empty());
            self.chunks.push(chunk);
        }
        self.used.clear();
        self.used.resize(chunks * PAGES as usize, false);
    }
    /// All steps that one can go back to.
    pub fn steps(&self) -> impl Iterator<Item = u32> {
        self.kept.iter().filter(|(_, k)| k.sure).map(|(s, _)| *s)
    }
    /// The last one before `step`.
    #[must_use]
    pub fn before(&self, step: u32) -> Option<u32> {
        let mut kept = self.kept.range(..step).rev();
        kept.find(|(_, k)| k.sure).map(|(s, _)| *s)
    }
    /// Keeps a step if it is far enough from the others. The work that led to it has to have
    /// been handed in.
    pub fn save(&mut self, step: u32, state: &State, more: impl FnOnce() -> T) {
        self.listen();
        let fits = !state.counts.is_empty() && state.counts.len() <= COUNTS;
        if self.chunks.is_empty() || !fits || self.state.load(Ordering::Acquire) != FREE {
            return;
        }
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let kept = if self.known.len() == state.counts.len() && self.is_due(step) {
            self.room(step, state)
        } else {
            None
        };
        if let Some((counts, pages)) = kept {
            for ((buffer, each, count), pages) in state.parts.iter().zip(&pages) {
                let size = each * count.map_or(1, |c| u64::from(counts[c]));
                self.copy(&mut encoder, (buffer, size), pages, true);
            }
            let kept = Kept {
                pages,
                sizes: state.parts.iter().map(|p| (p.1, p.2)).collect(),
                counts,
                sure: false,
                more: more(),
            };
            self.kept.insert(step, kept);
            self.asked.1 = Some(step);
        }
        for (i, (buffer, at, _)) in state.counts.iter().enumerate() {
            encoder.copy_buffer_to_buffer(buffer, *at, &self.answer, i as u64 * 4, 4);
        }
        self.asked.0 = state.counts.len();
        self.state.store(COPIED, Ordering::Release);
        self.gpu.queue.submit([encoder.finish()]);
    }
    /// Brings a step back that [`Self::before`] gave.
    pub fn load(&mut self, step: u32, state: &State) -> Option<T> {
        let kept = self.kept.get(&step)?;
        let same = kept.pages.len() == state.parts.len() && kept.counts.len() == state.counts.len();
        if !kept.sure || !same {
            return None;
        }
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        for ((buffer, each, count), pages) in state.parts.iter().zip(&kept.pages) {
            let size = each * count.map_or(1, |c| u64::from(kept.counts[c]));
            self.copy(&mut encoder, (buffer, size), pages, false);
        }
        self.gpu.queue.submit([encoder.finish()]);
        self.known.clone_from(&kept.counts);
        Some(kept.more.clone())
    }
    fn is_due(&self, step: u32) -> bool {
        let near = step.saturating_sub(self.apart - 1)..step.saturating_add(self.apart);
        self.kept.range(near).next().is_none()
    }
    /// Finds pages for as much as there may be.
    fn room(&mut self, step: u32, state: &State) -> Option<(Vec<u32>, Vec<Vec<u32>>)> {
        let counts = self.known.iter().zip(&state.counts);
        // It may have grown since the card spoke.
        let counts = counts.map(|(n, (_, _, most))| (n + n / 2 + most / 32).min(*most));
        let counts: Vec<u32> = counts.collect();
        let needs: Vec<usize> = (state.parts.iter())
            .map(|(_, each, count)| needs((*each, *count), &counts))
            .collect();
        let all: usize = needs.iter().sum();
        if all > self.used.len() {
            return None;
        }
        while self.used.iter().filter(|u| !**u).count() < all {
            self.thin();
            if !self.is_due(step) {
                return None;
            }
        }
        let mut free = (0..self.used.len()).filter(|i| !self.used[*i]);
        let mut take = |n: &usize| free.by_ref().take(*n).map(|i| i as u32).collect();
        let pages: Vec<Vec<u32>> = needs.iter().map(&mut take).collect();
        for page in pages.iter().flatten() {
            self.used[*page as usize] = true;
        }
        Some((counts, pages))
    }
    /// Lets about every other step go.
    fn thin(&mut self) {
        self.apart = self.apart.saturating_mul(2);
        let mut last = None;
        let mut gone = Vec::new();
        for step in self.kept.keys() {
            if last.is_some_and(|last| step - last < self.apart) {
                gone.push(*step);
            } else {
                last = Some(*step);
            }
        }
        if gone.is_empty() {
            // They are far apart already. The oldest is the quickest to come to without it.
            gone.extend(self.kept.keys().next());
        }
        for step in gone {
            self.drop(step);
        }
    }
    fn drop(&mut self, step: u32) {
        for page in self.kept.remove(&step).into_iter().flat_map(|k| k.pages) {
            for page in page {
                self.used[page as usize] = false;
            }
        }
    }
    /// Takes the answer of the card if it is there.
    fn listen(&mut self) {
        match self.state.load(Ordering::Acquire) {
            // What copied it has been handed in by now.
            COPIED => {
                self.state.store(COMING, Ordering::Release);
                let state = Arc::clone(&self.state);
                self.answer.map_async(MapMode::Read, .., move |result| {
                    let next = if result.is_ok() { HERE } else { FAILED };
                    state.store(next, Ordering::Release);
                });
            }
            HERE => {
                self.known.clear();
                if let Ok(view) = self.answer.get_mapped_range(..) {
                    let words: &[u32] = bytemuck::cast_slice(&view);
                    self.known.extend(&words[..self.asked.0]);
                }
                self.answer.unmap();
                self.state.store(FREE, Ordering::Release);
                if let Some(step) = self.asked.1.take() {
                    self.prove(step);
                }
            }
            FAILED => {
                self.state.store(FREE, Ordering::Release);
                if let Some(step) = self.asked.1.take() {
                    self.drop(step);
                }
            }
            _ => {}
        }
    }
    /// Now it is known how much there was in a step.
    fn prove(&mut self, step: u32) {
        let Some(kept) = self.kept.get_mut(&step) else {
            return;
        };
        let mut both = self.known.iter().zip(&kept.counts);
        if self.known.len() != kept.counts.len() || both.any(|(is, room)| is > room) {
            return self.drop(step);
        }
        kept.counts.clone_from(&self.known);
        kept.sure = true;
        for (pages, size) in kept.pages.iter_mut().zip(&kept.sizes) {
            for page in pages.drain(needs(*size, &kept.counts)..) {
                self.used[page as usize] = false;
            }
        }
    }
    fn copy(
        &self,
        encoder: &mut CommandEncoder,
        (buffer, size): (&Buffer, u64),
        pages: &[u32],
        save: bool,
    ) {
        let (mut at, mut i) = (0, 0);
        while at < size && i < pages.len() {
            // Pages next to each other go together.
            let first = pages[i];
            let next = |n: &usize| {
                let page = first + *n as u32;
                pages.get(i + n) == Some(&page) && page / PAGES == first / PAGES
            };
            let run = 1 + (1..).take_while(next).count();
            let bytes = (run as u64 * PAGE).min(size - at);
            let chunk = &self.chunks[(first / PAGES) as usize];
            let from = u64::from(first % PAGES) * PAGE;
            if save {
                encoder.copy_buffer_to_buffer(buffer, at, chunk, from, bytes);
            } else {
                encoder.copy_buffer_to_buffer(chunk, from, buffer, at, bytes);
            }
            at += bytes;
            i += run;
        }
    }
}
fn needs((each, count): (u64, Option<usize>), counts: &[u32]) -> usize {
    let size = each * count.map_or(1, |c| u64::from(counts[c]));
    size.div_ceil(PAGE) as usize
}
