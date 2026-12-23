//! The tab that shows what the effect costs: the last frames of the window at the left, and a
//! table of everything that the graphics card and the processor do at the right.

use crate::document::Document;
use crate::look;
use crate::parts::{button, trace};
use crate::player::Live;
use crate::profile::{self, FRAME, Profile};
use astra::layout::{Extent, SizeHint};
use astra::reactive::{Signal, signal};
use astra::ui::{
    ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Role, Widget,
};
use astra::widgets::TextCache;
use astra::{Color, Point, Rect};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// Heights of the top with its button, and of a row of the table.
const TOP: f32 = 34.;
const ROW: f32 = 22.;

type Answer = Arc<Mutex<Option<Result<Profile, String>>>>;
/// A measurement on its way.
/// The picture that is measured. Small in tests, as some machines draw with the processor.
const SIZE: [u32; 2] = if cfg!(test) { [64, 64] } else { [1600, 1300] };

#[derive(Clone)]
struct Job {
    done: Arc<AtomicU32>,
    answer: Answer,
    /// Whether it played before.
    played: bool,
}
/// What was measured last. It outlives the tab.
#[derive(Clone, Copy)]
pub struct Measuring {
    job: Signal<Option<Job>>,
    found: Signal<Option<Result<Rc<Profile>, String>>>,
}
impl Measuring {
    pub fn new() -> Self {
        Self {
            job: signal(None),
            found: signal(None),
        }
    }
    /// Begins, unless it is under way.
    pub fn start(self, document: Document) {
        if self.job.get_untracked().is_some() {
            return;
        }
        let player = document.player;
        let job = Job {
            done: Arc::default(),
            answer: Answer::default(),
            played: player.playing.get_untracked(),
        };
        // Both would share the graphics card.
        player.playing.set(false);
        let effect = (*document.effect()).clone();
        let mine = job.clone();
        std::thread::spawn(move || {
            let found = profile::measure(&effect, SIZE, &mine.done);
            *mine.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
        });
        self.job.set(Some(job));
    }
    /// Shows this, for pictures.
    pub fn show(self, found: Profile) {
        self.found.set(Some(Ok(Rc::new(found))));
    }
    /// Takes the answer if it is there. Says whether there is more to wait for.
    fn look(self, document: Document) -> bool {
        let Some(job) = self.job.get_untracked() else {
            return false;
        };
        let answer = job.answer.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = { answer }.take();
        let Some(answer) = answer else {
            // The thread is gone without an answer if it broke.
            if Arc::strong_count(&job.answer) > 2 {
                return true;
            }
            self.end(document, &job, Err("Measuring broke off.".into()));
            return false;
        };
        self.end(document, &job, answer.map(Rc::new));
        false
    }
    fn end(self, document: Document, job: &Job, found: Result<Rc<Profile>, String>) {
        self.found.set(Some(found));
        self.job.set(None);
        document.player.playing.set(job.played);
    }
}

pub fn profiler(document: Document) -> Element {
    let measuring = document.measuring;
    let measure = button(look::CLOCK, "Measure the whole effect", move |cx| {
        measuring.start(document);
        cx.request_animation();
    });
    let copy = button(look::COPY, "Copy the whole report as text", move |cx| {
        if let Some(Ok(p)) = measuring.found.get_untracked() {
            cx.set_clipboard_text(&p.text());
            document.tell("The report is in the clipboard.");
        }
    });
    let panel = Profiler {
        document,
        scroll: 0.,
        texts: vec![],
    };
    Element::new(panel).children([measure, copy])
}
struct Profiler {
    document: Document,
    scroll: f32,
    texts: Vec<TextCache>,
}
/// One line of text, in the next cache.
struct Pen<'a> {
    texts: std::slice::IterMut<'a, TextCache>,
}
impl Pen<'_> {
    fn write(&mut self, cx: &mut PaintCx<'_>, at: Point, room: f32, line: &str, ink: Color) {
        if let Some(text) = self.texts.next().filter(|_| room > 8.) {
            let text = text.get_elided(cx.fonts(), line, &look::text(0.92), room);
            let y = (at.y - text.size().height / 2.).round();
            cx.list().text(Point::new(at.x.round(), y), &text, ink);
        }
    }
    /// Ends at `at`.
    fn number(&mut self, cx: &mut PaintCx<'_>, at: Point, line: &str, ink: Color) {
        if let Some(text) = self.texts.next() {
            let text = text.get(cx.fonts(), line, &look::text(0.92));
            let size = text.size();
            let corner = Point::new(
                (at.x - size.width).round(),
                (at.y - size.height / 2.).round(),
            );
            cx.list().text(corner, &text, ink);
        }
    }
}
/// Green while there is time left, then yellow, then red.
fn heat(ms: f64) -> Color {
    let share = ms / FRAME;
    look::hex(if share > 1. {
        0xFF6B5C
    } else if share > 0.6 {
        0xFFB43D
    } else {
        0x6FDB8B
    })
}
impl Profiler {
    fn sides(r: Rect) -> [Rect; 2] {
        let x = (r.x() + r.width() * 0.36).round();
        [
            Rect::new(r.x(), r.y() + TOP, x - 1., r.max.y),
            Rect::new(x + 1., r.y() + TOP, r.max.x, r.max.y),
        ]
    }
    fn live(&self, cx: &mut PaintCx<'_>, pen: &mut Pen<'_>, r: Rect) {
        cx.list().fill_rect(r, look::CARD);
        let frames = self.document.player.live.get_untracked().last();
        let (x, room) = (r.x() + 14., r.width() - 28.);
        let gaps = frames.iter().map(|f| f64::from(f[0]));
        let count = frames.len().max(1) as f64;
        let (mean, worst) = (gaps.clone().sum::<f64>() / count, gaps.fold(0., f64::max));
        let busy = frames.iter().map(|f| f64::from(f[1])).sum::<f64>() / count;
        let lines = if frames.is_empty() {
            [
                "Play to see the frames of the window.".into(),
                String::new(),
            ]
        } else {
            [
                format!(
                    "{:.0} frames a second  ·  slowest {worst:.1} ms",
                    1e3 / mean
                ),
                format!("Processor {busy:.2} ms a frame"),
            ]
        };
        for (i, (line, ink)) in lines.iter().zip([look::TITLE, look::LABEL]).enumerate() {
            pen.write(
                cx,
                Point::new(x, r.y() + 15. + i as f32 * 19.),
                room,
                line,
                ink,
            );
        }
        let plot = Rect::new(x, r.y() + 50., r.max.x - 14., r.max.y - 10.);
        if plot.height() < 16. || plot.width() < 16. {
            return;
        }
        // Up to three frames of a screen with 60 of them.
        let y = |ms: f32| plot.max.y - (ms / (FRAME as f32 * 3.)).min(1.) * plot.height();
        for part in 1..=3_u8 {
            let y = y(FRAME as f32 * f32::from(part)).round();
            let line = Rect::new(plot.x(), y, plot.max.x, y + 1.);
            cx.list().fill_rect(line, look::CANVAS);
        }
        let points = |which: usize| {
            let all = frames.iter().enumerate();
            let all = all.map(|(i, f)| {
                let x = plot.x() + i as f32 / Live::MOST as f32 * plot.width();
                Point::new(x, y(f[which]))
            });
            all.collect::<Vec<_>>()
        };
        trace(cx.list(), &points(0), 1.4, heat(mean));
        trace(cx.list(), &points(1), 1.4, look::SELECTED);
    }
    /// The rows of the table and how high all of them are.
    fn table(&mut self, r: Rect, p: &Profile) -> Vec<(String, Option<[f64; 2]>)> {
        let mut rows: Vec<(String, Option<[f64; 2]>)> = vec![];
        for (title, list) in [("Graphics card", &p.card), ("Processor", &p.processor)] {
            rows.push((title.to_owned(), None));
            let lines = list.iter().filter(|l| l.worst >= 0.005);
            rows.extend(lines.map(|l| {
                let name = format!("{}  ·  {}", l.owner, l.part);
                (name, Some([l.mean, l.worst]))
            }));
        }
        rows.push((format!("Memory  ·  {:.0} MB", p.megabytes()), None));
        for m in p.memory.iter().take(8) {
            let mb = m.bytes as f64 / 1024. / 1024.;
            rows.push((format!("{}  ·  {}  ·  {mb:.1} MB", m.owner, m.label), None));
        }
        let most = rows.len() as f32 * ROW - r.height() + 6.;
        self.scroll = self.scroll.clamp(0., most.max(0.));
        rows
    }
}
impl Widget for Profiler {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        for i in 0..cx.child_count() {
            let x = r.x() + 8. + i as f32 * 28.;
            cx.place_child(i, Rect::from_xywh(x, r.y() + 4., 26., 26.));
        }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let r = cx.rect();
        if r.is_empty() {
            return;
        }
        // Drawn again with every step.
        let _ = self.document.player.moment.get();
        let measuring = self.document.measuring;
        let (job, found) = (measuring.job.get(), measuring.found.get());
        let mut texts = std::mem::take(&mut self.texts);
        texts.resize_with(200, TextCache::default);
        let mut pen = Pen {
            texts: texts.iter_mut(),
        };
        let top = Point::new(r.x() + 72., r.y() + TOP / 2.);
        let [left, right] = Self::sides(r);
        let (line, ink) = match (&job, &found) {
            (Some(job), _) => {
                cx.request_animation();
                let done = job.done.load(Ordering::Relaxed);
                (format!("Measuring, {done} %"), look::TITLE)
            }
            (_, Some(Err(e))) => (e.clone(), heat(FRAME * 2.)),
            (_, Some(Ok(p))) if p.is_timed => {
                let (mean, worst, at) = p.total();
                let line = format!(
                    "Graphics card {mean:.1} ms on average, {worst:.1} ms at {at:.1} s  ·  60 frames a second need {FRAME:.1}"
                );
                (line, heat(worst))
            }
            (_, Some(Ok(_))) => (
                "This graphics card cannot tell the time.".into(),
                look::LABEL,
            ),
            _ => (
                "Measure plays the effect on its own and shows what every part costs.".into(),
                look::LABEL,
            ),
        };
        pen.write(cx, top, r.max.x - top.x - 12., &line, ink);
        self.live(cx, &mut pen, left);
        cx.list().fill_rect(right, look::CARD);
        if let Some(Ok(p)) = &found {
            let rows = self.table(right, p);
            let most = rows.iter().filter_map(|r| r.1).map(|r| r[0]);
            let most = most.fold(1e-9, f64::max);
            cx.list().push_clip(right);
            for (i, (name, times)) in rows.iter().enumerate() {
                let y = right.y() + 3. + (i as f32 + 0.5) * ROW - self.scroll;
                if y < right.y() - ROW || y > right.max.y + ROW {
                    continue;
                }
                let (x, end) = (right.x() + 14., right.max.x - 14.);
                let Some([mean, worst]) = times else {
                    let is_title = !name.contains(" MB") || name.starts_with("Memory");
                    let ink = if is_title { look::TITLE } else { look::LABEL };
                    let at = Point::new(if is_title { x } else { x + 10. }, y);
                    pen.write(cx, at, end - at.x, name, ink);
                    if *name == "Graphics card" {
                        pen.number(cx, Point::new(end - 62., y), "average", look::LABEL);
                        pen.number(cx, Point::new(end, y), "worst", look::LABEL);
                    }
                    continue;
                };
                let room = (end - 124. - x).max(1.);
                let long = (mean / most) as f32 * room;
                let bar = Rect::new(x + 4., y - 8., x + 4. + long, y + 8.);
                cx.list()
                    .fill_rounded_rect(bar, 3., heat(*worst).mix(look::CARD, 0.7));
                pen.write(cx, Point::new(x + 10., y), room - 10., name, look::TITLE);
                let number = |ms: f64| format!("{ms:.2}");
                pen.number(cx, Point::new(end - 62., y), &number(*mean), look::TITLE);
                pen.number(cx, Point::new(end, y), &number(*worst), look::LABEL);
            }
            cx.list().pop_clip();
        }
        self.texts = texts;
    }
    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> Propagation {
        match event {
            Event::AnimationFrame { .. } => {
                if self.document.measuring.look(self.document) {
                    cx.request_animation();
                }
                cx.request_paint();
            }
            Event::Scroll { delta, .. } => {
                self.scroll -= delta.zoom_steps() * ROW * 2.;
                cx.request_paint();
            }
            _ => return Propagation::Continue,
        }
        Propagation::Stop
    }
    fn role(&self) -> Role {
        Role::Group
    }
    fn label(&self) -> Option<String> {
        Some("Profiler".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::Ui;
    use std::time::Duration;
    use vfx_model::Effect;

    /// It stops the player, comes back with an answer and lets it go on.
    #[test]
    fn it_measures_beside_the_window() {
        let document = Document::new(Effect::new("Empty"), None);
        let mut ui = Ui::with_theme(fonts(), theme(), profiler(document));
        ui.set_size(Size::new(700., 240.));
        document.measuring.start(document);
        assert!(!document.player.playing.get_untracked());
        for i in 0..3000 {
            ui.frame(Duration::from_millis(i * 16));
            if document.measuring.found.get_untracked().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let found = document.measuring.found.get_untracked().unwrap();
        assert!(found.is_ok(), "{found:?}");
        assert!(document.player.playing.get_untracked());
        ui.frame(Duration::from_secs(60));
    }
}
