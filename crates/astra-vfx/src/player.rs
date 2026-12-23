//! Playing the effect: which moment is shown, and the solvers that bring it there.

use astra::reactive::{Signal, batch, signal};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use vfx_draw::{Light, Shine};
use vfx_flow::{Flow, Given, Liquids};
use vfx_gpu::{Gpu, Keep, Lines, Points, Surface, Volume};
use vfx_model::Effect;
use vfx_plan::{Plan, STEP};
use vfx_spark::{Ages, Bolts, Sparks};

/// More steps are not made up for in one frame. A slow machine plays slower instead, and the
/// window stays usable.
const CATCH_UP: u32 = 3;
/// From here on, jumping is cheaper than playing all steps between.
const FAR: u32 = 12;
/// Smoke has to go through all steps, however far a jump was. So many are done in a frame, and
/// the view shows how it gets there.
const AT_ONCE: u32 = 5;
/// Memory on the card for steps that one can go back to, in bytes. Smoke and liquids share it.
const KEPT: u64 = 384 << 20;

/// A moment of the effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// How often it was started. Another run begins with nothing.
    pub run: u32,
    pub step: u32,
}

/// Whether the machine can make up for lost time. Where steps take long, more of them for a
/// late frame make the next one later still, and it never comes out of that again. So it is
/// tried, and if the next frame took longer for it, there is one step a frame for a while.
#[derive(Clone, Copy, Default)]
struct Pace {
    /// How long the last frame took, and whether more steps than usual were done in it.
    last: Duration,
    more: bool,
    /// So many frames are left without trying again.
    rest: u32,
}
impl Pace {
    const REST: u32 = 90;
    fn is_worse(self, took: Duration) -> bool {
        self.more && took > self.last.mul_f32(1.2)
    }
    fn most(self, took: Duration) -> u32 {
        if self.rest > 0 || self.is_worse(took) {
            1
        } else {
            CATCH_UP
        }
    }
    fn went(&mut self, took: Duration, steps: u32, speed: f32) {
        self.rest = if self.is_worse(took) {
            Self::REST
        } else {
            self.rest.saturating_sub(1)
        };
        self.last = took;
        self.more = steps as f32 > speed.max(1.);
    }
}

#[derive(Clone, Copy)]
pub struct Player {
    pub plan: Signal<Arc<Plan>>,
    pub playing: Signal<bool>,
    pub moment: Signal<Moment>,
    /// The time of the last frame, and what was left over of it.
    clock: Signal<Option<(Duration, f32)>>,
    pace: Signal<Pace>,
    /// Whether some smoke is cut off, as there is no room for it.
    pub is_full: Signal<bool>,
    /// Whether it starts over at its end.
    pub looping: Signal<bool>,
    /// Seconds of the effect in a second.
    pub speed: Signal<f32>,
    /// Whether every frame shows its moment to the end, however long that takes. For pictures.
    pub exact: Signal<bool>,
    /// How long the last frames took.
    pub live: Signal<Live>,
}
impl Player {
    pub fn new(effect: &Effect) -> Self {
        Self {
            plan: signal(Arc::new(Plan::new(effect))),
            playing: signal(true),
            moment: signal(Moment::default()),
            clock: signal(None),
            pace: signal(Pace::default()),
            is_full: signal(false),
            looping: signal(true),
            speed: signal(1.),
            exact: signal(false),
            live: signal(Live::default()),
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
            let most = self.pace.get_untracked().most(now.saturating_sub(last));
            let steps = due.min((most as f32 * speed.max(1.)) as u32);
            self.pace
                .update(|p| p.went(now.saturating_sub(last), steps, speed));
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

/// Milliseconds of the last frames while it played, the newest at the end: from one to the next,
/// and what the processor did for the 3D view in each.
#[derive(Clone, Default)]
pub struct Live(Arc<Mutex<Frames>>);
#[derive(Default)]
struct Frames {
    last: Option<Duration>,
    busy: f32,
    frames: VecDeque<[f32; 2]>,
}
impl Live {
    pub const MOST: usize = 240;
    fn frames(&self) -> MutexGuard<'_, Frames> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The processor was busy for so long.
    pub fn busy(&self, time: Duration) {
        self.frames().busy += time.as_secs_f32() * 1e3;
    }
    /// A frame begins, or nothing if it stands still.
    pub fn frame(&self, now: Option<Duration>) {
        let mut f = self.frames();
        let busy = std::mem::take(&mut f.busy);
        if let (Some(last), Some(now)) = (f.last, now) {
            if f.frames.len() == Self::MOST {
                f.frames.pop_front();
            }
            let gap = now.saturating_sub(last).as_secs_f32() * 1e3;
            f.frames.push_back([gap, busy]);
        }
        f.last = now;
    }
    pub fn last(&self) -> Vec<[f32; 2]> {
        self.frames().frames.iter().copied().collect()
    }
}

/// What there is at a moment.
pub struct Results {
    pub points: Vec<Points>,
    pub lines: Vec<Lines>,
    pub volumes: Vec<Volume>,
    pub surfaces: Vec<Surface>,
    pub lights: Vec<Light>,
    /// Shapes that are seen as rock.
    pub rocks: Vec<vfx_plan::Body>,
    /// Whether smoke is still on its way there.
    pub is_behind: bool,
    /// Whether there is more smoke than there is room for.
    pub is_full: bool,
}

/// The solvers, which live on the graphics card.
pub struct Solvers {
    gpu: Gpu,
    sparks: Sparks,
    bolts: Bolts,
    flow: Flow,
    liquids: Liquids,
    plan: Option<Arc<Plan>>,
    run: u32,
    /// The runs that the smoke and the liquid belong to.
    smoke: u32,
    wet: u32,
    /// Steps of the smoke, with the sparks that it takes along, and of the liquid.
    kept: Keep<Option<Ages>>,
    kept_wet: Keep<()>,
    /// Whether they are as this plan leads to from the beginning, with no edit on the way.
    pure: bool,
    pure_wet: bool,
    /// Whether steps are kept at all.
    keeps: bool,
}
impl Solvers {
    pub fn new(gpu: Gpu) -> Self {
        Self {
            sparks: Sparks::new(&gpu),
            bolts: Bolts::new(&gpu),
            flow: Flow::new(&gpu),
            liquids: Liquids::new(&gpu),
            kept: Keep::new(&gpu),
            kept_wet: Keep::new(&gpu),
            gpu,
            plan: None,
            run: 0,
            smoke: 0,
            wet: 0,
            pure: true,
            pure_wet: true,
            keeps: true,
        }
    }
    /// Keeps no steps, for playing once from the beginning to the end.
    pub fn without_going_back(mut self) -> Self {
        self.keeps = false;
        self
    }
    pub fn is_on(&self, gpu: &Gpu) -> bool {
        self.gpu.device == gpu.device
    }
    /// Brings everything to a moment and gives what is there. Where a frame has to be `exact`,
    /// it takes as long as it takes.
    pub fn go(&mut self, plan: &Arc<Plan>, to: Moment, playing: bool, exact: bool) -> Results {
        let edited = self.plan.as_ref().is_none_or(|p| !Arc::ptr_eq(p, plan));
        // Particles that the wind of a gas takes along need it as it was in every step.
        let is_gas = |id| plan.gas.iter().any(|g| Some(g.id) == id);
        let rides = plan.particles.iter().any(|r| is_gas(r.wind));
        // While it plays, smoke goes on as the edit says. When it stands still, one wants to see
        // what the edit would have led to.
        let again = edited && (!self.flow.prepare(plan) || !playing);
        if edited {
            self.pure = false;
            let [gas, wet] =
                [!plan.gas.is_empty(), !plan.liquids.is_empty()].map(|b| b && self.keeps);
            let share = KEPT / if gas && wet { 2 } else { 1 };
            self.kept.clear(if gas { share } else { 0 });
            self.kept_wet.clear(if wet { share } else { 0 });
        }
        // All runs of a plan are the same, so another one can go on from here.
        let other = to.run != self.smoke && !self.pure;
        if again || other || to.step < self.flow.next() {
            self.flow.restart();
            if rides {
                self.sparks.prepare(plan);
                self.sparks.restart();
            }
        }
        self.pure |= self.flow.next() == 0;
        self.smoke = to.run;
        if rides {
            self.run = to.run;
        }
        if let Some(step) = self.kept.before(to.step)
            && self.pure
            && step > self.flow.next()
        {
            self.back(step, rides);
        }
        self.flow.skip(to.step);
        let due = to.step - self.flow.next();
        let due = if exact { due } else { due.min(AT_ONCE) };
        self.pour(plan, to, edited, [playing, exact]);
        if edited {
            self.plan = Some(Arc::clone(plan));
            self.bolts.prepare(plan);
        }
        // Where smoke comes from sparks or lightning, these wait for it.
        let mut feeds = plan.frame(0).gas.into_iter().flat_map(|g| g.feeds);
        let step = if rides || feeds.any(|f| !f.from.is_empty()) {
            let end = self.flow.next() + due;
            let mut edited = edited;
            for step in self.flow.next() + 1..=end {
                if rides {
                    self.ride(plan, step, edited);
                } else {
                    self.others(plan, Moment { step, ..to }, edited);
                }
                edited = false;
                let points = plan.particles.iter().map(|r| r.id);
                let points = points.zip(self.sparks.points().map(Given::Points));
                let lines = plan.bolts.iter().map(|b| b.id);
                let lines = lines.zip(self.bolts.lines().map(Given::Lines));
                let given: Vec<_> = points.chain(lines).collect();
                {
                    let _span = self.gpu.span("smoke and fire");
                    self.flow.step_with(plan, &given);
                }
                self.keep(rides);
            }
            if rides {
                self.ride(plan, end, edited);
            } else {
                self.others(plan, Moment { step: end, ..to }, edited);
            }
            end
        } else {
            for _ in 0..due {
                {
                    let _span = self.gpu.span("smoke and fire");
                    self.flow.step(plan);
                }
                self.keep(false);
            }
            self.others(plan, to, edited);
            to.step
        };
        let _span = self.gpu.span("results and lights");
        let points: Vec<_> = self.sparks.points().collect();
        let lines: Vec<_> = self.bolts.lines().collect();
        Results {
            lights: lights(plan, step, &points, &lines),
            rocks: plan.rocks(step),
            points,
            lines,
            volumes: self.flow.volumes().collect(),
            surfaces: self.liquids.surfaces().collect(),
            is_behind: self.flow.next() < to.step || self.liquids.next() < to.step,
            is_full: self.flow.is_full() || self.liquids.is_full(),
        }
    }
    /// Keeps the smoke as it is now, with the sparks if it takes them along.
    fn keep(&mut self, rides: bool) {
        if !self.pure {
            return;
        }
        let mut state = self.flow.state();
        let ages = rides.then(|| {
            let (sparks, ages) = self.sparks.state();
            state.and(sparks);
            ages
        });
        self.kept.save(self.flow.next(), &state, || ages);
    }
    /// Goes to a step that was kept, or to the beginning if that fails.
    fn back(&mut self, step: u32, rides: bool) {
        let mut state = self.flow.state();
        if rides {
            state.and(self.sparks.state().0);
        }
        if let Some(ages) = self.kept.load(step, &state) {
            self.flow.resume(step);
            if let Some(ages) = ages {
                self.sparks.resume(ages);
            }
        } else {
            self.flow.restart();
            if rides {
                self.sparks.restart();
            }
        }
    }
    /// Brings liquids to a moment, as far as one frame allows.
    fn pour(&mut self, plan: &Plan, to: Moment, edited: bool, [playing, exact]: [bool; 2]) {
        let again = edited && (!self.liquids.prepare(plan) || !playing);
        self.pure_wet &= !edited;
        let other = to.run != self.wet && !self.pure_wet;
        if again || other || to.step < self.liquids.next() {
            self.liquids.restart();
        }
        self.pure_wet |= self.liquids.next() == 0;
        self.wet = to.run;
        if let Some(step) = self.kept_wet.before(to.step)
            && self.pure_wet
            && step > self.liquids.next()
        {
            self.liquids.resume(step);
            let state = self.liquids.state();
            if self.kept_wet.load(step, &state).is_none() {
                self.liquids.restart();
            }
        }
        self.liquids.skip(to.step);
        let due = to.step - self.liquids.next();
        let _span = self.gpu.span("liquid");
        for _ in 0..if exact { due } else { due.min(AT_ONCE) } {
            self.liquids.step(plan);
            if self.pure_wet {
                let step = self.liquids.next();
                self.kept_wet.save(step, &self.liquids.state(), || ());
            }
        }
    }
    /// Waits for the card and counts the drops of all liquids.
    pub fn drops(&self) -> Result<u32, String> {
        let pools = self.liquids.filled().map_err(|e| e.to_string())?;
        Ok(pools.iter().map(|[_, drops]| drops).sum())
    }
    /// Waits for the card and counts the cells of all gases and liquids.
    pub fn cells(&self) -> Result<u32, String> {
        let blocks = self.flow.filled().map_err(|e| e.to_string())?;
        let wet = self.liquids.filled().map_err(|e| e.to_string())?;
        Ok(blocks
            .iter()
            .chain(&wet)
            .map(|[there, _]| there * 512)
            .sum())
    }
    /// Brings them there step by step, in the wind of the gases. These are one step behind.
    fn ride(&mut self, plan: &Plan, step: u32, edited: bool) {
        if edited {
            self.sparks.prepare(plan);
        }
        {
            let _span = self.gpu.span("particles");
            let ids = plan.gas.iter().map(|g| g.id);
            while self.sparks.next() < step {
                let winds: Vec<_> = ids.clone().zip(self.flow.volumes()).collect();
                self.sparks.step_in(plan, &winds);
            }
        }
        let _span = self.gpu.span("lightning");
        self.bolts.go(plan, step);
    }
    /// Brings sparks and lightning to a moment.
    fn others(&mut self, plan: &Plan, to: Moment, edited: bool) {
        if edited {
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
        {
            let _span = self.gpu.span("particles");
            while self.sparks.next() < to.step {
                self.sparks.step(plan);
            }
        }
        let _span = self.gpu.span("lightning");
        self.bolts.go(plan, to.step);
    }
}

/// The lights of a step, with the results of the solvers for those that shine with them.
fn lights(plan: &Plan, step: u32, points: &[Points], lines: &[Lines]) -> Vec<Light> {
    // Only smoke and liquids are lit so far.
    if plan.gas.is_empty() && plan.liquids.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for light in plan.frame(step).lights {
        let mut add = |shine| {
            out.push(Light {
                shine,
                color: light.color,
            });
        };
        match &light.shine {
            vfx_plan::Shine::Sun(way) => add(Shine::Sun(*way)),
            vfx_plan::Shine::Lamp(place) => add(Shine::Lamp(*place)),
            vfx_plan::Shine::Results(ids) => {
                for (room, p) in plan.particles.iter().zip(points) {
                    if ids.contains(&room.id) {
                        add(Shine::Points(p.clone()));
                    }
                }
                for (bolt, l) in plan.bolts.iter().zip(lines) {
                    if ids.contains(&bolt.id) {
                        add(Shine::Lines(l.clone()));
                    }
                }
            }
        }
    }
    out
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
    /// A machine that takes 25 ms for each step, on a screen with 60 frames a second.
    #[test]
    fn slow_steps_make_it_play_slower_and_not_stutter() {
        let effect = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let player = Player::new(&(effect.effect)());
        let step = || player.moment.get_untracked().step;
        let (mut now, mut slow) = (Duration::from_secs(1), 0);
        for frame in 0..120 {
            let before = step();
            player.tick(now);
            let work = Duration::from_millis(25) * (step() - before) + Duration::from_millis(5);
            let screen = Duration::from_secs(1) / 60;
            let took = screen * work.as_nanos().div_ceil(screen.as_nanos()) as u32;
            now += took;
            slow += u32::from(frame > 5 && took > screen * 2);
        }
        // Now and then it tries again whether it can go faster.
        assert!(slow <= 3, "{slow} frames were late");
        assert!(step() > 100, "{}", step());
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
    /// Where the smoke is when it was asked for step 40 all at once, and what that costs.
    #[test]
    fn smoke_catches_up_and_edits_show() {
        let (gpu, _) = Gpu::headless().expect("tests need a graphics card or a software driver");
        let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let mut effect = (fireball.effect)();
        let plan = Arc::new(Plan::new(&effect));
        let mut solvers = Solvers::new(gpu.clone());
        let to = |step| Moment { run: 0, step };
        let mut rounds = 1;
        while solvers.go(&plan, to(12), false, false).is_behind {
            rounds += 1;
        }
        assert_eq!(rounds, 12_u32.div_ceil(AT_ONCE));
        let seen = |s: &Solvers| {
            let mut words = gpu.read(&s.flow.volumes().next().unwrap().matter).unwrap();
            // Beyond the blocks that are there lies what was left from other steps.
            words.truncate(s.flow.filled().unwrap()[0][0] as usize * 1024);
            words
        };
        let slow = seen(&solvers);
        // The same comes out at once, and after having been elsewhere.
        assert!(!solvers.go(&plan, to(5), false, true).is_behind);
        assert!(!solvers.go(&plan, to(12), false, true).is_behind);
        assert!(slow == seen(&solvers));
        // Standing still, an edit begins again. While it plays, smoke goes on from where it is.
        let fire = effect
            .nodes()
            .iter()
            .find(|n| n.kind() == vfx_model::Kind::Gas);
        let fire = fire.unwrap().id();
        effect
            .set(fire, "rise", vfx_model::Value::Number(5.))
            .unwrap();
        let edited = Arc::new(Plan::new(&effect));
        assert!(!solvers.go(&edited, to(13), true, false).is_behind);
        assert!(solvers.go(&plan, to(13), false, false).is_behind);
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

    /// Smoke along lightning is the same however one comes to a moment.
    #[test]
    fn smoke_from_lightning_is_the_same_after_a_jump() {
        let example = EXAMPLES.iter().find(|e| e.name == "Thunderstorm").unwrap();
        let plan = Arc::new(Plan::new(&(example.effect)()));
        let (gpu, _) = Gpu::headless().expect("tests need a graphics card or a software driver");
        let mut solvers = Solvers::new(gpu.clone());
        let mut at = |step, run| {
            let r = solvers.go(&plan, Moment { step, run }, true, true);
            assert!(!r.is_behind);
            let mut words = gpu.read(&r.volumes[0].matter).unwrap();
            words.truncate(solvers.flow.filled().unwrap()[0][0] as usize * 1024);
            words
        };
        for step in 1..12 {
            at(step, 0);
        }
        let played = at(12, 0);
        assert!(played == at(12, 1));
    }
    /// Going back takes only the steps after one that was kept, and leads to the same.
    #[test]
    fn going_back_is_short_and_exact() {
        for name in ["Splash", "Fireball", "Campfire", "Lava", "Thunderstorm"] {
            let example = EXAMPLES.iter().find(|e| e.name == name).unwrap();
            let plan = Arc::new(Plan::new(&(example.effect)()));
            let (gpu, _) = Gpu::headless().expect("tests need a graphics card or a driver");
            let look = |solvers: &Solvers, r: &Results| {
                let mut words = Vec::new();
                for (v, [blocks, _]) in r.volumes.iter().zip(solvers.flow.filled().unwrap()) {
                    let mut matter = gpu.read(&v.matter).unwrap();
                    matter.truncate(blocks as usize * 1024);
                    words.extend(matter);
                }
                for (s, [blocks, _]) in r.surfaces.iter().zip(solvers.liquids.filled().unwrap()) {
                    let mut skin = gpu.read(&s.skin).unwrap();
                    skin.truncate(blocks as usize * 512);
                    words.extend(skin);
                }
                words
            };
            let mut solvers = Solvers::new(gpu.clone());
            let mut played = Vec::new();
            for step in 1..=45 {
                let r = solvers.go(&plan, Moment { run: 0, step }, true, true);
                // Reading waits, so the card has always answered.
                played.push(look(&solvers, &r));
            }
            let kept: Vec<_> = solvers
                .kept
                .steps()
                .chain(solvers.kept_wet.steps())
                .collect();
            assert!(kept.len() >= 3, "{name}: {kept:?}");
            for (run, step) in [(1, 39), (2, 21), (3, 40), (4, 5), (5, 44)] {
                let before = kept.iter().filter(|s| **s < step).max();
                if let Some(before) = before {
                    assert!(step - before <= 12, "{name}: {step} after {before}");
                }
                // A frame does no more than five steps, so from the beginning it would take more.
                let mut r = solvers.go(&plan, Moment { run, step }, false, false);
                for _ in 0..2 {
                    if r.is_behind {
                        r = solvers.go(&plan, Moment { run, step }, false, false);
                    }
                }
                assert!(!r.is_behind, "{name} at {step}");
                let now = look(&solvers, &r);
                assert!(now == played[step as usize - 1], "{name} at {step}");
            }
        }
    }
    #[test]
    fn a_splash_is_the_same_after_a_jump() {
        let splash = EXAMPLES.iter().find(|e| e.name == "Splash").unwrap();
        let plan = Arc::new(Plan::new(&(splash.effect)()));
        let (gpu, _) = Gpu::headless().expect("tests need a graphics card or a software driver");
        let mut solvers = Solvers::new(gpu.clone());
        let mut to = |run, step| {
            let r = solvers.go(&plan, Moment { run, step }, true, true);
            // Behind the last block lies what is left from other steps.
            let mut skin = gpu.read(&r.surfaces[0].skin).unwrap();
            skin.truncate(solvers.cells().unwrap() as usize);
            (solvers.drops().unwrap(), skin)
        };
        for step in 1..20 {
            to(0, step);
        }
        let played = to(0, 20);
        assert!(played.0 > 100_000, "{}", played.0);
        assert!(played == to(1, 20));
    }
}
