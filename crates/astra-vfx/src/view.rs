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

/// The eye, which sees the whole effect until somebody moves it.
fn eye(document: Document) -> Eye {
    document.eye.get().unwrap_or_else(|| {
        let bounds = document.player.plan.with(|p| p.bounds());
        let [low, high] = bounds.unwrap_or([Vec3::splat(-1.), Vec3::ONE]);
        // The floor belongs to the picture, and little happens below it.
        Eye::framing([low.with_y(low.y.clamp(-1., 0.)), high])
    })
}

fn plain(color: Color) -> [f32; 3] {
    [color.r, color.g, color.b]
}

pub fn view(document: Document) -> Element {
    let mut drag: Option<(PointerButton, Point)> = None;
    let mut drawing: Option<Drawing> = None;
    let view = Viewport::new(
        "3D view",
        move |cx| {
            let player = document.player;
            if player.moves() {
                cx.request_animation();
            }
            let moment = player.moment.get();
            Scene {
                eye: eye(document),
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
                let points = d.solvers.go(&scene.plan, scene.moment);
                let (queue, encoder, eye) = (&gpu.queue, frame.encoder, scene.eye);
                d.stage
                    .draw(queue, encoder, &target, eye, colors, &scene.lines);
                d.glow.draw(queue, encoder, &target, eye, &points);
            }
        },
    )
    .on_event(move |cx, event| navigate(document, &mut drag, cx, event));
    Element::new(view)
}

fn navigate(
    document: Document,
    drag: &mut Option<(PointerButton, Point)>,
    cx: &mut EventCx<'_>,
    event: &Event,
) -> Propagation {
    let change = |by: &dyn Fn(&mut Eye)| {
        let mut eye = untrack(|| eye(document));
        by(&mut eye);
        document.eye.set(Some(eye));
    };
    match event {
        Event::AnimationFrame { elapsed } => {
            if document.player.playing.get_untracked() {
                document.player.tick(*elapsed);
            }
        }
        Event::PointerDown {
            clicks: 2,
            button: PointerButton::Primary,
            ..
        } => document.eye.set(None),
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
                    document.eye.set(None);
                    return Propagation::Stop;
                }
                Key::Named(NamedKey::Space) if !k.repeat => {
                    document.player.toggle();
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

    #[test]
    fn the_eye_turns_with_the_mouse_and_comes_back() {
        let document = Document::new((EXAMPLES[0].effect)(), None);
        let mut ui = Ui::with_theme(fonts(), theme(), view(document));
        ui.set_size(Size::new(400., 300.));
        ui.frame(Duration::ZERO);
        assert!(!shapes(document, 0).is_empty());
        let before = eye(document);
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
        let after = document.eye.get_untracked().expect("somebody moved it");
        assert!(after.yaw != before.yaw && after.pitch > before.pitch);
        assert_eq!(after.target, before.target);
        document.eye.set(None);
        assert_eq!(eye(document), before);
    }
}
