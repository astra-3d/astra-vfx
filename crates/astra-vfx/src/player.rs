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
/// From here on, jumping is cheaper than playing all steps between.
const FAR: u32 = 12;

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
    /// Whether it starts over at its end.
    pub looping: Signal<bool>,
    /// Seconds of the effect in a second.
    pub speed: Signal<f32>,
}
impl Player {
    pub fn new(effect: &Effect) -> Self {
        Self {
            plan: signal(Arc::new(Plan::new(effect))),
            playing: signal(true),
            moment: signal(Moment::default()),
            clock: signal(None),
            looping: signal(true),
            speed: signal(1.),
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
        let step = self.moment.get_untracked().step;
        let end = self.plan.get_untracked().steps;
        // At its end there is nothing left to play.
        if self.playing.get_untracked() && end.is_some_and(|end| step + 1 >= end) {
            self.restart();
        }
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
    /// Goes to a step, however far it is. It plays on if it was playing.
    pub fn jump(self, step: u32) {
        let end = self.plan.get_untracked().steps;
        // The step at the end is the first one of the next run.
        let step = end.map_or(step, |end| step.min(end.saturating_sub(1)));
        self.moment.update(|m| {
            if step != m.step {
                m.run = m.run.wrapping_add(1);
                m.step = step;
            }
        });
        self.clock.set(None);
    }
    /// Stops, and goes forwards or back by single steps.
    pub fn nudge(self, by: i32) {
        self.playing.set(false);
        self.jump(self.moment.get_untracked().step.saturating_add_signed(by));
    }
    /// How many steps the timeline shows: all, or a while longer than it has played.
    pub fn range(self) -> u32 {
        let step = self.moment.get().step;
        let end = self.plan.with(|p| p.steps);
        end.unwrap_or_else(|| (step / 600 + 1).next_power_of_two() * 600)
            .max(1)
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
        let speed = self.speed.get_untracked();
        let passed = now.saturating_sub(last).as_secs_f32() * speed + left;
        let due = (passed / STEP) as u32;
        // A little left over is kept, so 60 steps are a second at every rate of frames.
        let left = (passed - due as f32 * STEP).clamp(0., STEP);
        batch(|| {
            self.clock.set(Some((now, left)));
            let steps = due.min((CATCH_UP as f32 * speed.max(1.)) as u32);
            if steps == 0 {
                return;
            }
            let end = self.plan.get_untracked().steps;
            if let Some(end) = end.filter(|end| self.moment.get_untracked().step + steps >= *end) {
                if self.looping.get_untracked() {
                    self.restart();
                } else {
                    self.playing.set(false);
                    self.moment
                        .update(|m| m.step = m.step.max(end.saturating_sub(1)));
                }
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
        let next = self.sparks.next();
        if to.run != self.run || to.step < next || to.step > next + FAR {
            self.sparks.jump(plan, to.step);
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
    fn one_can_jump_loop_and_slow_down() {
        let effect = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let player = Player::new(&(effect.effect)());
        let end = player.plan.get_untracked().steps.unwrap();
        let step = || player.moment.get_untracked().step;
        player.jump(100_000);
        assert_eq!(step(), end - 1);
        player.nudge(-4);
        assert_eq!((step(), player.playing.get_untracked()), (end - 5, false));
        player.looping.set(false);
        player.toggle();
        player.tick(Duration::from_secs(1));
        for i in 0..10 {
            player.tick(Duration::from_secs(1) + Duration::from_millis(50) * i);
        }
        assert_eq!((step(), player.playing.get_untracked()), (end - 1, false));
        // Playing again begins again.
        player.toggle();
        assert_eq!(step(), 0);
        player.speed.set(0.25);
        for i in 0..=60 {
            player.tick(Duration::from_secs(5) + Duration::from_secs(1) * i / 60);
        }
        assert!((14..=15).contains(&step()), "{}", step());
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
