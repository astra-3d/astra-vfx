//! Colours, sizes and texts of the window, and an icon for every kind of node.

use astra::style::{Anchors, Theme};
use astra::text::FontSystem;
use astra::ui::PaintCx;
use astra::widgets::TextCache;
use astra::{Color, FontFamily, FontWeight, Point, Size, TextStyle};
use std::cell::RefCell;
use std::collections::HashMap;
use vfx_model::{Carries, Kind};

pub const fn hex(color: u32) -> Color {
    Color::from_hex(color)
}

/// Behind the cards.
pub const CANVAS: Color = hex(0x1B2124);
/// Bars around the canvas.
pub const BAR: Color = hex(0x14191C);
/// Cards.
pub const CARD: Color = hex(0x0F1316);
/// Titles of cards.
pub const TITLE: Color = hex(0xB8BABA);
/// Names of pins, and titles of what is turned off.
pub const LABEL: Color = hex(0x6A6E70);
/// Wires, and buttons on cards.
pub const WIRE: Color = hex(0x454A4C);
/// Around what is selected.
pub const SELECTED: Color = hex(0x138FA3);

/// Sizes of cards at full zoom.
pub mod card {
    /// Corners.
    pub const RADIUS: f32 = 7.;
    /// From the top to the middle of the title.
    pub const TITLE: f32 = 17.;
    /// From the top to the middle of the first pin.
    pub const FIRST: f32 = 48.;
    /// Between two pins.
    pub const ROW: f32 = 26.;
    /// From the last pin to the bottom.
    pub const END: f32 = 16.;
    /// From the side to the middle of a pin, and to its name.
    pub const PIN: f32 = 12.5;
    pub const LABEL: f32 = 25.;
    /// The radius of a pin.
    pub const DOT: f32 = 4.;
    /// From the side to the middle of the icon and of the button at the other end.
    pub const SIDE: f32 = 17.;
    pub const ICON: f32 = 20.;
    /// From the side to the title, and what is kept free after it.
    pub const NAME: f32 = 35.;
    pub const REST: f32 = 44.;
    /// The height of the title of a note.
    pub const BAR: f32 = 34.;
}

/// Bundled, so that the window looks the same on every machine.
const INTER: &[u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
/// The icons.
const PHOSPHOR: &[u8] = include_bytes!("../../../assets/fonts/Phosphor-Duotone.ttf");

/// The theme of the window. Outlines have the colour of the canvas: so its dots and its edge
/// cannot be seen, and fields are flat and dark like the cards.
pub fn theme() -> Theme {
    let mut theme = Theme::dark().with_font_family(FontFamily::named("Inter Variable"));
    theme.anchors = Anchors {
        background: CARD,
        surface: BAR,
        text: TITLE,
        text_muted: LABEL,
        accent: SELECTED,
        border: CANVAS,
        canvas: CANVAS,
    };
    // Not zero: entries of menus have one less.
    theme.metrics.card_radius = 1.;
    theme
}
pub fn fonts() -> FontSystem {
    let mut fonts = FontSystem::without_system_fonts();
    fonts.register_font(INTER.to_vec());
    fonts.register_font(PHOSPHOR.to_vec());
    fonts
}
/// The style of names of panels.
pub fn panel() -> TextStyle {
    text(1.).with_size(PANEL)
}
/// Its size, and that of titles of cards.
pub const PANEL: f32 = 12.;
const CARD_TITLE: f32 = 14.;
/// The style of titles of cards, at a zoom.
pub fn title(zoom: f32) -> TextStyle {
    text(zoom).with_size(CARD_TITLE * zoom)
}
/// The style of names of pins, at a zoom.
pub fn text(zoom: f32) -> TextStyle {
    let body = theme().typography.body;
    body.with_size(13. * zoom)
        .with_weight(FontWeight::new(620.))
}
/// The size of the name of a pin, or of a title, at full zoom. Every text is measured once.
pub fn measure(line: &str, is_title: bool) -> Size {
    thread_local! {
        static KNOWN: [RefCell<(FontSystem, HashMap<String, Size>)>; 2] =
            [(); 2].map(|()| RefCell::new((fonts(), HashMap::new())));
    }
    let style = if is_title { title(1.) } else { text(1.) };
    KNOWN.with(|known| {
        let (fonts, known) = &mut *known[usize::from(is_title)].borrow_mut();
        if let Some(size) = known.get(line) {
            return *size;
        }
        // Names come from files too, so what is kept has an end.
        if known.len() > 4096 {
            known.clear();
        }
        let size = TextCache::default().get(fonts, line, &style).size();
        known.insert(line.into(), size);
        size
    })
}

/// The colour of what a pin carries.
pub const fn color(carries: Carries) -> Color {
    hex(match carries {
        Carries::Number => 0xB49CF5,
        Carries::Color => 0xE07BE6,
        Carries::Shape => 0x9DB4C4,
        Carries::Force => 0xFF7A5C,
        Carries::Source => 0x4DB2FF,
        Carries::Points => 0xFFB43D,
        Carries::Lines => 0xF2E34B,
        Carries::Volume => 0xC4B8A8,
        Carries::Surface => 0x35D0C0,
        Carries::Light => 0xFFE08A,
        Carries::Picture => 0x6FDB8B,
    })
}

/// An icon of Phosphor, in two tones: a faint body and lines.
///
/// The library comes as a font, made from its SVG files. So an icon is drawn as text is:
/// sharp at every zoom, in any colour, and without reading SVG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    body: &'static str,
    lines: &'static str,
}
const fn duotone(body: &'static str, lines: &'static str) -> Icon {
    Icon { body, lines }
}

fn icon_style(size: f32) -> TextStyle {
    let mut style = TextStyle::default().with_size(size);
    style.family = FontFamily::named("Phosphor-Duotone");
    style
}

/// Only the lines, for buttons.
const fn outline(lines: &'static str) -> Icon {
    Icon { body: "", lines }
}

/// The laid-out icon, kept from frame to frame.
#[derive(Default)]
pub struct IconText([TextCache; 2]);
impl IconText {
    /// Draws an icon of this size around a point.
    pub fn paint(&mut self, cx: &mut PaintCx<'_>, icon: Icon, at: Point, size: f32, color: Color) {
        let style = icon_style(size);
        let tones = [(icon.body, color.with_alpha(0.28)), (icon.lines, color)];
        for (cache, (glyph, color)) in self.0.iter_mut().zip(tones) {
            let text = cache.get(cx.fonts(), glyph, &style);
            let size = text.size();
            let corner = Point::new(at.x - size.width / 2., at.y - size.height / 2.);
            cx.list().text(corner, &text, color);
        }
    }
}

/// The icon of a kind and its colour.
pub const fn icon(kind: Kind) -> (Icon, Color) {
    const RED: u32 = 0xFF7A5C;
    const VIOLET: u32 = 0xB49CF5;
    let (icon, color) = match kind {
        Kind::Shape => (duotone("\u{e1da}", "\u{e1db}"), 0xA9B8C1), // cube
        Kind::Source => (duotone("\u{e210}", "\u{e211}"), 0x4DB2FF), // drop
        Kind::Push => (duotone("\u{e51c}", "\u{e51d}"), RED),       // arrow-fat-line-down
        Kind::Pull => (duotone("\u{e682}", "\u{e683}"), RED),       // magnet-straight
        Kind::Vortex => (duotone("\u{e88c}", "\u{e88d}"), RED),     // tornado
        Kind::Turbulence => (duotone("\u{e5d2}", "\u{e5d3}"), RED), // wind
        Kind::Drag => (duotone("\u{ea7c}", "\u{ea7d}"), RED),       // parachute
        Kind::Liquid => (duotone("\u{e6de}", "\u{e6df}"), 0x35D0C0), // waves
        Kind::Gas => (duotone("\u{e242}", "\u{e243}"), 0xFF9A3D),   // fire
        Kind::Particles => (duotone("\u{e6a2}", "\u{e6a3}"), 0xFFB43D), // sparkle
        Kind::Lightning => (duotone("\u{e2de}", "\u{e2df}"), 0xF2E34B), // lightning
        Kind::Note => (duotone("\u{e348}", "\u{e349}"), 0x9DB4C4),  // note
        Kind::Gradient => (duotone("\u{e6c8}", "\u{e6c9}"), 0xE07BE6), // palette
        Kind::Curve => (duotone("\u{e156}", "\u{e157}"), VIOLET),   // chart-line-up
        Kind::Wave => (duotone("\u{ea9a}", "\u{ea9b}"), VIOLET),    // wave-sine
        Kind::Envelope => (duotone("\u{eb00}", "\u{eb01}"), VIOLET), // bezier-curve
        Kind::Light => (duotone("\u{e472}", "\u{e473}"), 0xFFE08A), // sun
        Kind::Scene => (duotone("\u{e2ca}", "\u{e2cb}"), 0xF06BBE), // image
        Kind::Sheet => (duotone("\u{e296}", "\u{e297}"), 0x6FDB8B), // grid-four
        Kind::Volumes => (duotone("\u{e1aa}", "\u{e1ab}"), 0x6FDB8B), // cloud
    };
    (icon, hex(color))
}
/// The switch on a card.
pub const POWER: Icon = outline("\u{e3db}");
/// Buttons of the bars.
pub const PLAY: Icon = outline("\u{e3d1}");
pub const PAUSE: Icon = outline("\u{e39f}");
pub const RESET: Icon = outline("\u{e039}");
pub const SEARCH: Icon = outline("\u{e30d}");
pub const FOCUS: Icon = outline("\u{e1d7}");
pub const FULL: Icon = outline("\u{ed6f}");
pub const FIT: Icon = outline("\u{e1d1}");
pub const FLIP: Icon = outline("\u{ed6b}");
pub const FLOP: Icon = outline("\u{ed6d}");
pub const SMALL: Icon = outline("\u{e1cf}");
pub const STAR: Icon = outline("\u{e46b}");
pub const STAR_ON: Icon = duotone("\u{e46a}", "\u{e46b}");
pub const DICE: Icon = outline("\u{e1ef}");
pub const TIDY: Icon = outline("\u{e67d}");
pub const NOTE: Icon = outline("\u{e349}");
pub const START: Icon = outline("\u{e5a5}");
pub const END: Icon = outline("\u{e5a7}");
pub const CLOCK: Icon = outline("\u{e493}");
pub const COPY: Icon = outline("\u{e1cb}");
pub const DOWN: Icon = outline("\u{e136}");
pub const BACK: Icon = outline("\u{e139}");
pub const NEXT: Icon = outline("\u{e13b}");
pub const LOOP: Icon = outline("\u{e3f9}");
pub const MOVE: Icon = outline("\u{e0a5}");
pub const TURN: Icon = outline("\u{e037}");
pub const SIZE: Icon = outline("\u{e6cf}");
pub const LOGO: Icon = duotone("\u{e6a2}", "\u{e6a3}");

/// The width of the name of a panel. Texts grow evenly with their size.
pub fn panel_width(name: &str) -> f32 {
    measure(name, true).width * PANEL / CARD_TITLE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_an_icon_that_the_font_has() {
        let mut fonts = fonts();
        for (i, &kind) in Kind::ALL.iter().enumerate() {
            let (icon, _) = icon(kind);
            for other in &Kind::ALL[i + 1..] {
                assert!(icon != super::icon(*other).0, "{kind:?} {other:?}");
            }
            let style = icon_style(20.);
            for glyph in [icon.body, icon.lines] {
                let size = TextCache::default().get(&mut fonts, glyph, &style).size();
                // Icons are as wide as the font is high.
                assert!((size.width - 20.).abs() < 0.1, "{kind:?} {size:?}");
            }
        }
    }
}
