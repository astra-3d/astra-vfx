//! The 3D view. It shows the shapes of the effect until there is more to see.

use crate::document::Document;
use crate::look;
use astra::reactive::untrack;
use astra::render::GpuFrame;
use astra::ui::{Element, Event, EventCx, Propagation};
use astra::viewport::Viewport;
use astra::{Color, CursorIcon, Key, NamedKey, Point, PointerButton};
use vfx_draw::{Eye, Line, Stage, Target, Vec3, outline};

#[derive(PartialEq)]
struct Scene {
    eye: Eye,
    lines: Vec<Line>,
}

/// The lines of all shapes that are on.
fn shapes(document: Document) -> Vec<Line> {
    let selection = document.selection.get();
    let effect = document.effect();
    let nodes = effect.nodes().iter().filter(|n| !n.off);
    let lines = nodes.flat_map(|n| {
        let color = if selection.contains(&u64::from(n.id().0)) {
            look::SELECTED
        } else {
            look::icon(n.kind()).1.with_alpha(0.7)
        };
        let color = [color.r, color.g, color.b, color.a].map(|v| (v * 255.).round() as u8);
        outline(n).into_iter().map(move |ends| Line { ends, color })
    });
    lines.collect()
}

/// The eye, which sees all shapes until somebody moves it.
fn eye(document: Document, lines: &[Line]) -> Eye {
    document.eye.get().unwrap_or_else(|| {
        let points = || lines.iter().flat_map(|l| l.ends);
        let low = points().reduce(Vec3::min).unwrap_or(Vec3::splat(-1.));
        let high = points().reduce(Vec3::max).unwrap_or(Vec3::ONE);
        // The floor belongs to the picture.
        Eye::framing([low.min(low.with_y(0.)), high])
    })
}

fn plain(color: Color) -> [f32; 3] {
    [color.r, color.g, color.b]
}

pub fn view(document: Document) -> Element {
    let mut drag: Option<(PointerButton, Point)> = None;
    let mut stage: Option<Stage> = None;
    let view = Viewport::new(
        "3D view",
        move |_| {
            let lines = shapes(document);
            let eye = eye(document, &lines);
            Scene { eye, lines }
        },
        move |scene: &Scene, frame: GpuFrame<'_>| {
            let device = &frame.gpu.device;
            if stage.as_ref().is_none_or(|s| !s.is_on(device)) {
                stage = Some(Stage::new(device, GpuFrame::FORMAT));
            }
            let target = Target {
                view: frame.target.view,
                size: [frame.target.width, frame.target.height],
            };
            let colors = [look::CANVAS, look::WIRE].map(plain);
            if let Some(stage) = &mut stage {
                let queue = &frame.gpu.queue;
                stage.draw(
                    queue,
                    frame.encoder,
                    &target,
                    scene.eye,
                    colors,
                    &scene.lines,
                );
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
        let mut eye = untrack(|| eye(document, &shapes(document)));
        by(&mut eye);
        document.eye.set(Some(eye));
    };
    match event {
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
        assert!(!shapes(document).is_empty());
        let before = eye(document, &shapes(document));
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
        assert_eq!(eye(document, &shapes(document)), before);
    }
}
