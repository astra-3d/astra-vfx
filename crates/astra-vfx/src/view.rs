//! The 3D view: the particles of the effect and the outlines of its shapes.

use crate::document::Document;
use crate::look;
use crate::player::{Moment, Solvers};
use astra::reactive::untrack;
use astra::render::GpuFrame;
use astra::ui::{Element, Event, EventCx, Propagation};
use astra::viewport::Viewport;
use astra::{Color, CursorIcon, Key, NamedKey, Point, PointerButton};
use std::sync::Arc;
use vfx_draw::{Eye, Glow, Line, Stage, Target, Vec3, outline};
use vfx_gpu::Gpu;
use vfx_model::Kind;
use vfx_plan::Plan;

struct Scene {
    eye: Eye,
    lines: Vec<Line>,
    plan: Arc<Plan>,
    moment: Moment,
}
impl PartialEq for Scene {
    fn eq(&self, o: &Self) -> bool {
        let same = Arc::ptr_eq(&self.plan, &o.plan) && self.moment == o.moment;
        same && self.eye == o.eye && self.lines == o.lines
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

pub fn view(document: Document) -> Element {
    let mut drag: Option<(PointerButton, Point)> = None;
    let mut drawing: Option<Drawing> = None;
    let (mut is_new, mut has_keys) = (true, false);
    let view = Viewport::new(
        "3D view",
        move |cx| {
            let player = document.player;
            // The first time in any case, to take the keyboard.
            if player.moves() || std::mem::take(&mut is_new) {
                cx.request_animation();
            }
            let moment = player.moment.get();
            Scene {
                eye: document.eye.get(),
                lines: shapes(document, moment.step),
                plan: player.plan.get(),
                moment,
            }
        },
        move |scene: &Scene, frame: GpuFrame<'_>| {
            let gpu = Gpu::new(frame.gpu.device.clone(), frame.gpu.queue.clone());
            if drawing.as_ref().is_none_or(|d| !d.solvers.is_on(&gpu)) {
                drawing = Some(Drawing {
                    stage: Stage::new(&gpu.device, GpuFrame::FORMAT),
                    glow: Glow::new(&gpu.device, GpuFrame::FORMAT),
                    solvers: Solvers::new(gpu.clone()),
                });
            }
            let target = Target {
                view: frame.target.view,
                size: [frame.target.width, frame.target.height],
            };
            let colors = [look::CANVAS, look::WIRE].map(plain);
            if let Some(d) = &mut drawing {
                let (points, lines) = d.solvers.go(&scene.plan, scene.moment);
                let (queue, encoder, eye) = (&gpu.queue, frame.encoder, scene.eye);
                d.stage
                    .draw(queue, encoder, &target, eye, colors, &scene.lines);
                d.glow.draw(queue, encoder, &target, eye, &points, &lines);
            }
        },
    )
    .on_event(move |cx, event| {
        if let Event::AnimationFrame { elapsed } = event {
            // Without this, keys reach nothing until somebody clicks.
            if !std::mem::replace(&mut has_keys, true) {
                cx.request_focus();
            }
            if untrack(|| document.player.moves()) {
                document.player.tick(*elapsed);
                // Also when no step was due, or it would stand still until the next event.
                cx.request_animation();
            }
            return Propagation::Stop;
        }
        navigate(document, &mut drag, cx, event)
    });
    Element::new(view)
}

fn navigate(
    document: Document,
    drag: &mut Option<(PointerButton, Point)>,
    cx: &mut EventCx<'_>,
    event: &Event,
) -> Propagation {
    let change = |by: &dyn Fn(&mut Eye)| document.eye.update(|eye| by(eye));
    match event {
        Event::PointerDown {
            clicks: 2,
            button: PointerButton::Primary,
            ..
        } => document.see_all(),
        Event::PointerDown {
            position, button, ..
        } => {
            *drag = Some((*button, *position));
            cx.set_cursor(CursorIcon::Grabbing);
        }
        Event::PointerMove { position } => {
            let Some((button, from)) = *drag else {
                return Propagation::Continue;
            };
            let by = *position - from;
            *drag = Some((button, *position));
            let height = cx.rect().height().max(1.);
            let pan = button != PointerButton::Primary || cx.modifiers().shift;
            change(&|eye| {
                if pan {
                    eye.pan(by.x / height, by.y / height);
                } else {
                    eye.orbit(-by.x * 0.008, by.y * 0.008);
                }
            });
            cx.set_cursor(CursorIcon::Grabbing);
        }
        Event::PointerUp { .. } | Event::WindowFocusLost | Event::FocusOut => *drag = None,
        Event::Scroll { delta, .. } => {
            let steps = delta.zoom_steps();
            change(&|eye| eye.zoom(steps));
        }
        Event::Key(k) if k.pressed && !cx.modifiers().command() => {
            let (yaw, pitch) = match &k.key {
                Key::Named(NamedKey::ArrowLeft) => (0.1, 0.),
                Key::Named(NamedKey::ArrowRight) => (-0.1, 0.),
                Key::Named(NamedKey::ArrowUp) => (0., 0.08),
                Key::Named(NamedKey::ArrowDown) => (0., -0.08),
                Key::Character(c) if c.eq_ignore_ascii_case("f") => {
                    document.see_all();
                    return Propagation::Stop;
                }
                _ => return Propagation::Continue,
            };
            change(&|eye| eye.orbit(yaw, pitch));
        }
        _ => return Propagation::Continue,
    }
    Propagation::Stop
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{fonts, theme};
    use astra::Size;
    use astra::ui::{InputEvent, Ui};
    use std::time::Duration;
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
            watch(&mut ui, 1.5, 1.5, rate);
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
        let places = [
            None,
            Some((300., 200.)),
            Some((20., 800.)),
            Some((1379., 417.)),
        ];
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
        ui.handle_input(InputEvent::PointerMove(Point::new(1250., 60.)));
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
        ui.handle_input(InputEvent::PointerMove(Point::new(20., 800.)));
        for pressed in [true, false] {
            ui.handle_input(InputEvent::PointerButton { button, pressed });
        }
        press(&mut ui, true);
        for pressed in [true, false] {
            ui.handle_input(InputEvent::PointerButton { button, pressed });
            ui.handle_input(InputEvent::PointerMove(Point::new(60., 780.)));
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
