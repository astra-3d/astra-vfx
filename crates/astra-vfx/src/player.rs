//! Playing the effect: which moment is shown, and the solvers that bring it there.

use astra::reactive::{Signal, batch, signal};
use std::sync::Arc;
use std::time::Duration;
use vfx_gpu::{Gpu, Lines, Points};
use vfx_model::Effect;
use vfx_plan::{Plan, STEP};
use vfx_spark::{Bolts, Sparks};

/// More steps are not made up for in one frame. A slow machine plays slower instead, and the
/// window stays usable.
const CATCH_UP: u32 = 3;

/// A moment of the effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// How often it was started. Another run begins with nothing.
    pub run: u32,
    pub step: u32,
}

#[derive(Clone, Copy)]
pub struct Player {
    pub plan: Signal<Arc<Plan>>,
    pub playing: Signal<bool>,
    pub moment: Signal<Moment>,
    /// The time of the last frame, and what was left over of it.
    clock: Signal<Option<(Duration, f32)>>,
}
impl Player {
    pub fn new(effect: &Effect) -> Self {
        Self {
            plan: signal(Arc::new(Plan::new(effect))),
            playing: signal(true),
            moment: signal(Moment::default()),
            clock: signal(None),
        }
    }
    /// Plays on with another effect, so that an edit shows at once.
    pub fn load(self, effect: &Effect) {
        self.plan.set(Arc::new(Plan::new(effect)));
    }
    /// Whether anything changes as time goes on.
    pub fn moves(self) -> bool {
        self.playing.get() && self.plan.with(|p| p.moves())
    }
    pub fn toggle(self) {
        self.playing.update(|p| *p = !*p);
        self.clock.set(None);
    }
    pub fn restart(self) {
        self.moment.update(|m| {
            *m = Moment {
                run: m.run.wrapping_add(1),
                step: 0,
            };
        });
    }
    /// Stops at a time in seconds.
    pub fn show(self, time: f32) {
        self.restart();
        self.playing.set(false);
        self.moment
            .update(|m| m.step = (time / STEP).round() as u32);
    }
    /// Goes on to the time of this frame.
    pub fn tick(self, now: Duration) {
        let (last, left) = self.clock.get_untracked().unwrap_or((now, 0.));
        let passed = now.saturating_sub(last).as_secs_f32() + left;
        let due = (passed / STEP) as u32;
        // A little left over is kept, so 60 steps are a second at every rate of frames.
        let left = (passed - due as f32 * STEP).clamp(0., STEP);
        batch(|| {
            self.clock.set(Some((now, left)));
            let steps = due.min(CATCH_UP);
            if steps == 0 {
                return;
            }
            let end = self.plan.get_untracked().steps;
            if end.is_some_and(|end| self.moment.get_untracked().step + steps >= end) {
                self.restart();
            } else {
                self.moment.update(|m| m.step += steps);
            }
        });
    }
}

/// The solvers, which live on the graphics card.
pub struct Solvers {
    gpu: Gpu,
    sparks: Sparks,
    bolts: Bolts,
    plan: Option<Arc<Plan>>,
    run: u32,
}
impl Solvers {
    pub fn new(gpu: Gpu) -> Self {
        Self {
            sparks: Sparks::new(&gpu),
            bolts: Bolts::new(&gpu),
            gpu,
            plan: None,
            run: 0,
        }
    }
    pub fn is_on(&self, gpu: &Gpu) -> bool {
        self.gpu.device == gpu.device
    }
    /// Brings everything to a moment and gives what is there.
    pub fn go(&mut self, plan: &Arc<Plan>, to: Moment) -> (Vec<Points>, Vec<Lines>) {
        if self.plan.as_ref().is_none_or(|p| !Arc::ptr_eq(p, plan)) {
            self.plan = Some(Arc::clone(plan));
            self.bolts.prepare(plan);
            // As if it had been played like this from the beginning. Where that is too much
            // at once, those that are there play on, and only new ones are as the edit says.
            if self.sparks.seek(plan, to.step) {
                self.run = to.run;
            } else {
                self.sparks.prepare(plan);
            }
        }
        if to.run != self.run || to.step < self.sparks.next() {
            self.sparks.restart();
            self.run = to.run;
        }
        while self.sparks.next() < to.step {
            self.sparks.step(plan);
        }
        self.bolts.go(plan, to.step);
        (self.sparks.points().collect(), self.bolts.lines().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vfx_model::examples::EXAMPLES;

    #[test]
    fn a_second_has_sixty_steps_at_every_rate_of_frames() {
        for rate in [30_u32, 60, 75, 144] {
            let effect = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
            let player = Player::new(&(effect.effect)());
            for frame in 0..=rate {
                player.tick(Duration::from_secs(5) + Duration::from_secs(1) * frame / rate);
            }
            let step = player.moment.get_untracked().step;
            assert!((59..=60).contains(&step), "{rate}: {step}");
        }
    }
    #[test]
    fn a_burst_starts_over_and_a_long_wait_is_not_made_up_for() {
        let effect = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let player = Player::new(&(effect.effect)());
        player.tick(Duration::ZERO);
        player.tick(Duration::from_secs(100));
        assert_eq!(player.moment.get_untracked().step, CATCH_UP);
        let end = player.plan.get_untracked().steps.unwrap();
        player.moment.update(|m| m.step = end - 1);
        player.tick(Duration::from_secs(101));
        assert_eq!(player.moment.get_untracked(), Moment { run: 1, step: 0 });
    }
}
