//! The 3D view: what the effect looks like and the outlines of its shapes.

use crate::document::Document;
use crate::hands::hands;
use crate::look;
use crate::player::{Moment, Solvers};
use astra::layout::{Extent, SizeHint};
use astra::reactive::{signal, untrack};
use astra::render::GpuFrame;
use astra::render::{GpuContext, Renderer, wgpu};
use astra::ui::{ArrangeCx, Element, Event, EventCx, MeasureCx, PaintCx, Propagation, Ui, Widget};
use astra::viewport::Viewport;
use astra::widgets::Dialog;
use astra::{Color, FileDialogMode, FileDialogRequest, Size};
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vfx_draw::{Eye, Glow, Line, Shown, Stage, Target, Vec3, outline};
use vfx_gpu::Gpu;
use vfx_model::Kind;
use vfx_plan::Plan;

struct Scene {
    eye: Eye,
    lines: Vec<Line>,
    plan: Arc<Plan>,
    moment: Moment,
    playing: bool,
    exact: bool,
    /// Goes on while smoke is on its way to the moment.
    round: u32,
    floor: bool,
}
impl PartialEq for Scene {
    fn eq(&self, o: &Self) -> bool {
        let same = Arc::ptr_eq(&self.plan, &o.plan) && self.moment == o.moment;
        let same = same && self.round == o.round;
        same && self.floor == o.floor && self.eye == o.eye && self.lines == o.lines
    }
}
/// What draws the view, on the device of the window.
struct Drawing {
    stage: Stage,
    glow: Glow,
    solvers: Solvers,
}

/// The lines of all shapes that are on, at a step.
fn shapes(document: Document, step: u32) -> Vec<Line> {
    if !document.layout.outlines.get() {
        return vec![];
    }
    let selection = document.selection.get();
    let bodies = document.player.plan.with(|p| p.bodies(step));
    let lines = bodies.into_iter().flat_map(|(id, body)| {
        let color = if selection.contains(&u64::from(id.0)) {
            look::SELECTED
        } else {
            look::icon(Kind::Shape).1.with_alpha(0.3)
        };
        let color = [color.r, color.g, color.b, color.a].map(|v| (v * 255.).round() as u8);
        let lines = outline(&body).into_iter();
        lines.map(move |ends| Line { ends, color })
    });
    lines.collect()
}

/// Where one sees the whole of an effect.
pub fn whole(plan: &Plan) -> Eye {
    let [low, high] = plan.bounds().unwrap_or([Vec3::splat(-1.), Vec3::ONE]);
    // The floor belongs to the picture, and little happens below it.
    Eye::framing([low.with_y(low.y.clamp(-1., 0.)), high])
}

fn plain(color: Color) -> [f32; 3] {
    [color.r, color.g, color.b]
}

/// Where one can look from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Front,
    Back,
    Left,
    Right,
    Above,
    Below,
}
impl Side {
    pub const ALL: [Self; 6] = [
        Self::Front,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Above,
        Self::Below,
    ];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Front => "The front",
            Self::Back => "The back",
            Self::Left => "The left",
            Self::Right => "The right",
            Self::Above => "Above",
            Self::Below => "Below",
        }
    }
    /// The side at an end of the axis X, Y or Z.
    pub const fn along(axis: usize, positive: bool) -> Self {
        match (axis, positive) {
            (0, true) => Self::Right,
            (0, false) => Self::Left,
            (1, true) => Self::Above,
            (1, false) => Self::Below,
            (_, true) => Self::Front,
            (_, false) => Self::Back,
        }
    }
    /// Around the upright axis and above the floor, in radians.
    pub const fn angles(self) -> (f32, f32) {
        match self {
            Self::Front => (0., 0.),
            Self::Back => (PI, 0.),
            Self::Left => (-FRAC_PI_2, 0.),
            Self::Right => (FRAC_PI_2, 0.),
            // Straight down there would be no telling where the top is.
            Self::Above => (0., 1.55),
            Self::Below => (0., -1.55),
        }
    }
}

/// Asks for a file and draws the 3D view into it, twice as large as most screens.
pub fn picture(cx: &mut EventCx<'_>, document: Document) {
    let ask = FileDialogRequest {
        title: "Save a picture".into(),
        mode: FileDialogMode::Save,
        filters: vec![("PNG".into(), vec!["png".into()])],
        ..Default::default()
    };
    let Some(mut path) = cx.pick_path(&ask) else {
        return;
    };
    if path.extension().is_none() {
        path.set_extension("png");
    }
    let drawn = untrack(|| {
        // Another window's worth of everything, so that this one is not disturbed.
        let copy = Document::new((*document.effect()).clone(), None);
        copy.player.playing.set(false);
        copy.player.exact.set(true);
        copy.player.moment.set(document.player.moment.get());
        copy.eye.set(document.eye.get());
        copy.layout.floor.set(document.layout.floor.get());
        copy.layout.outlines.set(false);
        draw(stage(copy), &path, (3840, 2160), 1.)
    });
    match drawn {
        Ok(_) => document.tell(format!("Saved {}", path.display())),
        Err(e) => Dialog::error(cx, &e),
    }
}
/// Draws an interface into a file, without a window. Says on what.
pub fn draw(
    root: Element,
    path: &Path,
    (width, height): (u32, u32),
    scale: f32,
) -> Result<String, String> {
    let gpu = GpuContext::new_headless().map_err(|e| e.to_string())?;
    let mut renderer = Renderer::new(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let mut ui = Ui::with_theme(look::fonts(), look::theme(), root);
    ui.set_size(Size::new(width as f32 / scale, height as f32 / scale));
    ui.frame(Duration::ZERO);
    // Late enough for transitions to end.
    let (list, _) = ui.frame(Duration::from_millis(450));
    let back = look::BAR;
    let drawn = renderer.render_to_image(&gpu, list, width, height, scale, back);
    let (image, _) = drawn.map_err(|e| e.to_string())?;
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&image.pixels));
    written.map_err(|e| format!("{}: {e}", path.display()))?;
    crate::document::write(path, &bytes)?;
    Ok(gpu.adapter_summary())
}

/// The picture with everything that lies over it.
struct View;
impl Widget for View {
    fn measure(&mut self, _: &mut MeasureCx<'_>) -> SizeHint {
        SizeHint::new(Extent::expanding(0., 0.), Extent::expanding(0., 0.))
    }
    fn arrange(&mut self, cx: &mut ArrangeCx<'_>) {
        let r = cx.rect();
        cx.place_child(0, r);
        cx.place_child(1, r);
    }
    fn paint(&mut self, _: &mut PaintCx<'_>) {}
}
pub fn view(document: Document) -> Element {
    Element::new(View).children([stage(document), hands(document)])
}

/// The picture itself.
fn stage(document: Document) -> Element {
    let mut drawing: Option<Drawing> = None;
    let round = signal(0_u32);
    let is_behind = Arc::new(AtomicBool::new(false));
    let is_waiting = Arc::clone(&is_behind);
    let is_full = Arc::new(AtomicBool::new(false));
    let was_full = Arc::clone(&is_full);
    let live = document.player.live.get_untracked();
    let view = Viewport::new(
        "3D view",
        move |cx| {
            let player = document.player;
            // Standing still, one more frame tells whether smoke has got there.
            if player.moves() || player.plan.with(|p| !p.gas.is_empty()) {
                cx.request_animation();
            }
            let moment = player.moment.get();
            Scene {
                eye: document.eye.get(),
                lines: shapes(document, moment.step),
                plan: player.plan.get(),
                moment,
                playing: player.playing.get(),
                exact: player.exact.get(),
                round: round.get(),
                floor: document.layout.floor.get(),
            }
        },
        move |scene: &Scene, frame: GpuFrame<'_>| {
            let begin = std::time::Instant::now();
            let gpu = Gpu::new(frame.gpu.device.clone(), frame.gpu.queue.clone());
            if drawing.as_ref().is_none_or(|d| !d.solvers.is_on(&gpu)) {
                drawing = Some(Drawing {
                    stage: Stage::new(&gpu, GpuFrame::FORMAT),
                    glow: Glow::new(&gpu, GpuFrame::FORMAT),
                    solvers: Solvers::new(gpu.clone()),
                });
            }
            let target = Target {
                view: frame.target.view,
                size: [frame.target.width, frame.target.height],
            };
            let floor = if scene.floor {
                look::WIRE
            } else {
                look::CANVAS
            };
            let colors = [look::CANVAS, floor].map(plain);
            if let Some(d) = &mut drawing {
                let r = d
                    .solvers
                    .go(&scene.plan, scene.moment, scene.playing, scene.exact);
                is_behind.store(r.is_behind, Ordering::Relaxed);
                is_full.store(r.is_full, Ordering::Relaxed);
                let (queue, encoder, eye) = (&gpu.queue, frame.encoder, scene.eye);
                d.stage
                    .draw(queue, encoder, &target, eye, colors, &scene.lines);
                let shown = Shown {
                    points: &r.points,
                    lines: &r.lines,
                    volumes: &r.volumes,
                    surfaces: &r.surfaces,
                    lights: &r.lights,
                    stage: Some(&d.stage),
                };
                d.glow.draw(queue, encoder, &target, eye, shown);
            }
            live.busy(begin.elapsed());
        },
    )
    .on_event(move |cx, event| {
        if let Event::AnimationFrame { elapsed } = event {
            let is_full = was_full.load(Ordering::Relaxed);
            document.player.is_full.set_if_changed(is_full);
            let moves = untrack(|| document.player.moves());
            let live = document.player.live.get_untracked();
            live.frame(moves.then_some(*elapsed));
            if moves {
                document.player.tick(*elapsed);
                // Also when no step was due, or it would stand still until the next event.
                cx.request_animation();
            } else if is_waiting.load(Ordering::Relaxed) {
                round.update(|r| *r = r.wrapping_add(1));
                cx.request_animation();
            }
            return Propagation::Stop;
        }
        Propagation::Continue
    });
    Element::new(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::ui::InputEvent;
    use astra::{Key, NamedKey, Point, PointerButton};
    use vfx_model::examples::EXAMPLES;

    /// Frames as a window makes them: only when the interface asks for one.
    fn watch(ui: &mut Ui, from: f32, seconds: f32, rate: f32) {
        for i in 0..(seconds * rate) as u16 {
            ui.set_time(Duration::from_secs_f32(from + f32::from(i) / rate));
            if ui.needs_frame() {
                ui.frame(Duration::from_secs_f32(from + f32::from(i) / rate));
            }
        }
    }
    #[test]
    fn it_plays_on_without_a_hand_on_the_mouse() {
        for rate in [30., 60., 120., 144.] {
            let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
            let document = Document::new((fireball.effect)(), None);
            let mut ui = Ui::with_theme(fonts(), theme(), crate::window::root(document));
            ui.set_size(Size::new(900., 700.));
            watch(&mut ui, 0., 1.5, rate);
            let step = document.player.moment.get_untracked().step;
            assert!((85..=90).contains(&step), "{rate}: {step}");
            // Beyond its end it starts over.
            watch(&mut ui, 1.5, 2.5, rate);
            assert_eq!(document.player.moment.get_untracked().run, 1, "{rate}");
        }
    }
    #[test]
    fn space_plays_and_pauses_wherever_one_clicked() {
        let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let document = Document::new((fireball.effect)(), None);
        let mut ui = Ui::with_theme(fonts(), theme(), crate::window::root(document));
        ui.set_size(Size::new(1400., 900.));
        watch(&mut ui, 0., 0.1, 60.);
        let button = PointerButton::Primary;
        let playing = || document.player.playing.get_untracked();
        let press = |ui: &mut Ui, pressed| {
            ui.handle_input(InputEvent::Key {
                key: Key::Named(NamedKey::Space),
                pressed,
                repeat: false,
                text: None,
            });
        };
        // Nowhere yet, in the view, on free space of the graph, and on a button of its bar.
        let middle = |ui: &mut Ui, name: &str| {
            let tree = ui.access_tree();
            let mut all = tree.nodes.iter();
            let found = all.find(|n| n.label.as_deref() == Some(name));
            let c = found.unwrap_or_else(|| panic!("{name}")).rect.center();
            (c.x, c.y)
        };
        let (graph, _) = document.view.get_untracked().unwrap();
        let free = (graph.x() + 6., graph.y() + 6.);
        let on_bar = middle(&mut ui, "Show what is selected");
        let places = [None, Some((300., 200.)), Some(free), Some(on_bar)];
        for place in places {
            if let Some((x, y)) = place {
                ui.handle_input(InputEvent::PointerMove(Point::new(x, y)));
                for pressed in [true, false] {
                    ui.handle_input(InputEvent::PointerButton { button, pressed });
                }
            }
            let before = playing();
            for _ in 0..2 {
                press(&mut ui, true);
                press(&mut ui, false);
            }
            assert_eq!(playing(), before, "{place:?}");
            press(&mut ui, true);
            press(&mut ui, false);
            assert_ne!(playing(), before, "{place:?}");
        }
        // In a text it is a space, and nothing else.
        document.select_named("Core");
        watch(&mut ui, 0.2, 0.2, 60.);
        let (x, y) = middle(&mut ui, "Name of the node");
        ui.handle_input(InputEvent::PointerMove(Point::new(x, y)));
        for pressed in [true, false] {
            ui.handle_input(InputEvent::PointerButton { button, pressed });
        }
        let before = playing();
        ui.handle_input(InputEvent::Key {
            key: Key::Named(NamedKey::Space),
            pressed: true,
            repeat: false,
            text: Some(" ".into()),
        });
        press(&mut ui, false);
        assert_eq!(playing(), before);
        let name = document.node(document.selected().unwrap()).unwrap().name;
        assert_eq!((name.len(), name.replace(' ', "").as_str()), (5, "Core"));
        // Held down in the graph, it moves the graph and nothing else.
        let before = playing();
        ui.handle_input(InputEvent::PointerMove(Point::new(free.0, free.1)));
        for pressed in [true, false] {
            ui.handle_input(InputEvent::PointerButton { button, pressed });
        }
        press(&mut ui, true);
        for pressed in [true, false] {
            ui.handle_input(InputEvent::PointerButton { button, pressed });
            ui.handle_input(InputEvent::PointerMove(Point::new(
                free.0 + 40.,
                free.1 + 20.,
            )));
        }
        press(&mut ui, false);
        assert_eq!(playing(), before);
        assert!(document.camera.get_untracked().is_some());
    }

    #[test]
    fn the_eye_turns_with_the_mouse_and_comes_back() {
        let fireball = EXAMPLES.iter().find(|e| e.name == "Fireball").unwrap();
        let document = Document::new((fireball.effect)(), None);
        let mut ui = Ui::with_theme(fonts(), theme(), view(document));
        ui.set_size(Size::new(400., 300.));
        ui.frame(Duration::ZERO);
        assert!(!shapes(document, 0).is_empty());
        let before = document.eye.get_untracked();
        let button = PointerButton::Primary;
        ui.handle_input(InputEvent::PointerMove(Point::new(100., 100.)));
        ui.handle_input(InputEvent::PointerButton {
            button,
            pressed: true,
        });
        ui.handle_input(InputEvent::PointerMove(Point::new(150., 120.)));
        ui.handle_input(InputEvent::PointerButton {
            button,
            pressed: false,
        });
        let after = document.eye.get_untracked();
        assert!(after.yaw != before.yaw && after.pitch > before.pitch);
        assert_eq!(after.target, before.target);
        // No edit moves it, however large the effect gets.
        let far = document.eye.get_untracked();
        assert!(document.select_named("Core"));
        let core = document.selected().unwrap();
        document.set(core, "width", vfx_model::Value::Number(50.));
        document.apply(crate::document::Edit::Switch(core));
        document.apply(crate::document::Edit::Undo);
        document.apply(crate::document::Edit::Undo);
        assert_eq!(document.eye.get_untracked(), far);
        document.see_all();
        assert_eq!(document.eye.get_untracked(), before);
        document.apply(crate::document::Edit::Switch(core));
        assert_eq!(document.eye.get_untracked(), before);
    }
}
