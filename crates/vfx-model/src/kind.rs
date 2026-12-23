//! The table of every kind of node, with its pins and settings.

use crate::{Blend, Curve, Gradient, Preset};
use serde::{Deserialize, Serialize};

/// What a link carries. Only pins that carry the same can be connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Carries {
    /// A number that may change over time.
    Number,
    /// Colours from 0 to 1.
    Color,
    /// A part of space.
    Shape,
    /// Something that pushes.
    Force,
    /// Where a solver gets its matter from.
    Source,
    /// Results: many single places, such as sparks or foam.
    Points,
    /// Results: trails and lightning.
    Lines,
    /// Results: smoke, heat and fire.
    Volume,
    /// Results: a skin of triangles.
    Surface,
    /// Something that shines.
    Light,
    /// A finished picture.
    Picture,
}
impl Carries {
    /// Its name for people.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Color => "Color",
            Self::Shape => "Shape",
            Self::Force => "Force",
            Self::Source => "Source",
            Self::Points => "Points",
            Self::Lines => "Lines",
            Self::Volume => "Volume",
            Self::Surface => "Surface",
            Self::Light => "Light",
            Self::Picture => "Picture",
        }
    }
}

/// A pin that links end at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    /// Its name in files. Never changes once released.
    pub key: &'static str,
    /// Its name in the editor.
    pub label: &'static str,
    /// What it takes.
    pub carries: Carries,
    /// Whether it takes many links or one.
    pub many: bool,
}

/// A pin that links start from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Output {
    /// Its name in files. Never changes once released.
    pub key: &'static str,
    /// Its name in the editor.
    pub label: &'static str,
    /// What it gives.
    pub carries: Carries,
}

/// What a setting holds, with its default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Holds {
    /// A number in a range.
    Number {
        /// The value of a new node.
        default: f32,
        /// The smallest and the largest value.
        range: (f32, f32),
        /// What it is measured in, or nothing.
        unit: &'static str,
    },
    /// One of several names. The first is the default.
    Choice(&'static [&'static str]),
    /// Colours from 0 to 1. The default runs from the first to the second.
    Gradient(&'static str, &'static str),
    /// A curve from 0 to 1, with the one of a new node.
    Curve(Preset),
}

/// Something that can be set on a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Property {
    /// Its name in files. Never changes once released.
    pub key: &'static str,
    /// Its name in the editor.
    pub label: &'static str,
    /// What it does, in a sentence.
    pub about: &'static str,
    /// Its values.
    pub holds: Holds,
}
impl Property {
    /// The curve of a new node, if this holds one.
    pub fn default_curve(&self) -> Option<Curve> {
        match self.holds {
            Holds::Curve(preset) => Some(preset.curve()),
            _ => None,
        }
    }
    /// The gradient of a new node, if this holds one.
    pub fn default_gradient(&self) -> Option<Gradient> {
        let Holds::Gradient(from, to) = self.holds else {
            return None;
        };
        let ends = [(0., from), (1., to)];
        Some(Gradient::new(Blend::Even, &ends).expect("the table has sound colours"))
    }
}

/// Where a link can end: at a pin, or at a number that it then drives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A pin of the kind.
    Input(Input),
    /// A setting that is a number.
    Driven(Property),
}
impl Target {
    /// Its name in files.
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Input(i) => i.key,
            Self::Driven(p) => p.key,
        }
    }
    /// What it takes.
    pub const fn carries(&self) -> Carries {
        match self {
            Self::Input(i) => i.carries,
            Self::Driven(_) => Carries::Number,
        }
    }
    /// Whether it takes many links.
    pub const fn many(&self) -> bool {
        matches!(self, Self::Input(i) if i.many)
    }
}

/// One kind of node in the table.
struct Row {
    name: &'static str,
    group: &'static str,
    about: &'static str,
    inputs: &'static [Input],
    outputs: &'static [Output],
    properties: &'static [Property],
}

const fn one(key: &'static str, label: &'static str, carries: Carries) -> Input {
    Input {
        key,
        label,
        carries,
        many: false,
    }
}
const fn many(key: &'static str, label: &'static str, carries: Carries) -> Input {
    Input {
        key,
        label,
        carries,
        many: true,
    }
}
const fn out(key: &'static str, label: &'static str, carries: Carries) -> Output {
    Output {
        key,
        label,
        carries,
    }
}
const fn number(
    (key, label, unit): (&'static str, &'static str, &'static str),
    default: f32,
    range: (f32, f32),
    about: &'static str,
) -> Property {
    Property {
        key,
        label,
        about,
        holds: Holds::Number {
            default,
            range,
            unit,
        },
    }
}
const fn choice(
    (key, label): (&'static str, &'static str),
    names: &'static [&'static str],
    about: &'static str,
) -> Property {
    Property {
        key,
        label,
        about,
        holds: Holds::Choice(names),
    }
}

const fn curve(
    (key, label): (&'static str, &'static str),
    preset: Preset,
    about: &'static str,
) -> Property {
    Property {
        key,
        label,
        about,
        holds: Holds::Curve(preset),
    }
}

const X: Property = number(
    ("x", "X", "m"),
    0.,
    (-1e4, 1e4),
    "Place from left to right.",
);
const Y: Property = number(("y", "Y", "m"), 0., (-1e4, 1e4), "Height above the ground.");
const Z: Property = number(
    ("z", "Z", "m"),
    0.,
    (-1e4, 1e4),
    "Place from back to front.",
);

const TURN_X: Property = number(
    ("turn_x", "Turn X", "°"),
    0.,
    (-360., 360.),
    "Turns it around the X axis, before Y and Z.",
);
const TURN_Y: Property = number(
    ("turn_y", "Turn Y", "°"),
    0.,
    (-360., 360.),
    "Turns it around the upright axis.",
);
const TURN_Z: Property = number(
    ("turn_z", "Turn Z", "°"),
    0.,
    (-360., 360.),
    "Turns it around the Z axis, after X and Y.",
);

const WITHIN: Input = many("within", "Within", Carries::Shape);
const FORCES: Input = many("forces", "Forces", Carries::Force);
const SOURCES: Input = many("sources", "Sources", Carries::Source);
const COLLIDERS: Input = many("colliders", "Colliders", Carries::Shape);
const DRAINS: Input = many("drains", "Drains", Carries::Shape);
const FORCE: &[Output] = &[out("force", "Force", Carries::Force)];

const CELL: Property = number(
    ("cell", "Cell size", "m"),
    0.05,
    (0.001, 10.),
    "The smallest thing that can be seen. Half of it takes about eight times the memory.",
);
const LIFE: Property = number(
    ("life", "Life", "s"),
    2.,
    (0.01, 600.),
    "How long one of them lasts.",
);

/// Declares [`Kind`] together with its table, so that neither can lack a line.
macro_rules! kinds {
    ($($(#[$doc:meta])* $kind:ident => $row:expr;)*) => {
        /// What a node does.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum Kind { $($(#[$doc])* $kind,)* }
        impl Kind {
            /// Every kind, in the order of the library.
            pub const ALL: &[Kind] = &[$(Kind::$kind,)*];
            const fn row(self) -> &'static Row {
                match self { $(Kind::$kind => const { &$row },)* }
            }
        }
    };
}

kinds! {
    /// A simple body, such as a ball or a box.
    Shape => Row {
        name: "Shape",
        group: "Shapes",
        about: "A simple body: where something starts, what is in the way, or where a force works.",
        inputs: &[],
        outputs: &[out("shape", "Shape", Carries::Shape)],
        properties: &[
            choice(
                ("form", "Form"),
                &["Ball", "Box", "Cylinder", "Cone", "Capsule", "Ring"],
                "What it looks like.",
            ),
            number(("width", "Width", "m"), 1., (0.001, 1e4), "Its size from left to right."),
            number(("height", "Height", "m"), 1., (0.001, 1e4), "Its size from bottom to top."),
            number(("depth", "Depth", "m"), 1., (0.001, 1e4), "Its size from back to front."),
            X, Y, Z, TURN_X, TURN_Y, TURN_Z,
            choice(("look", "Look"), &["Outline", "Rock"], "Whether it is only a help and never in a picture, or part of the scene as dark rock. Rocks that touch melt into each other."),
        ],
    };
    /// Where matter comes from.
    Source => Row {
        name: "Source",
        group: "Shapes",
        about: "Sets matter free, from shapes or from the results of another solver, such as smoke along lightning.",
        inputs: &[
            many("shapes", "Shapes", Carries::Shape),
            many("points", "Points", Carries::Points),
            many("lines", "Lines", Carries::Lines),
        ],
        outputs: &[out("source", "Source", Carries::Source)],
        properties: &[
            choice(("from", "From"), &["Inside", "Skin"], "Whether matter starts in the whole shape or on its skin."),
            number(("amount", "Amount", ""), 1., (0., 100.), "How much comes out. Drive it with an envelope for a burst."),
            number(("heat", "Heat", ""), 0., (0., 10.), "How hot it is. Hot gas rises."),
            number(("fuel", "Fuel", ""), 0., (0., 10.), "How much of it can burn."),
            number(("speed", "Speed", "m/s"), 0., (-1e3, 1e3), "How fast it leaves the shape, outwards."),
        ],
    };
    /// Pushes evenly in one direction.
    Push => Row {
        name: "Push",
        group: "Forces",
        about: "Pushes evenly in one direction, such as gravity or wind.",
        inputs: &[WITHIN],
        outputs: FORCE,
        properties: &[
            number(("x", "X", "m/s²"), 0., (-1e3, 1e3), "How strongly to the right."),
            number(("y", "Y", "m/s²"), -9.81, (-1e3, 1e3), "How strongly upwards. Gravity is -9.81."),
            number(("z", "Z", "m/s²"), 0., (-1e3, 1e3), "How strongly to the front."),
        ],
    };
    /// Pulls to a place or pushes away from it.
    Pull => Row {
        name: "Pull",
        group: "Forces",
        about: "Pulls towards a place, or pushes away from it.",
        inputs: &[WITHIN],
        outputs: FORCE,
        properties: &[
            number(("strength", "Strength", "m/s²"), 10., (-1e3, 1e3), "How strongly. Below zero it pushes away."),
            number(("reach", "Reach", "m"), 5., (0.001, 1e4), "How far away it is half as strong."),
            X, Y, Z,
        ],
    };
    /// Turns everything around an axis.
    Vortex => Row {
        name: "Vortex",
        group: "Forces",
        about: "Turns everything around an axis, such as a whirl or a portal.",
        inputs: &[WITHIN],
        outputs: FORCE,
        properties: &[
            number(("strength", "Strength", "m/s²"), 10., (-1e3, 1e3), "How strongly. Below zero it turns the other way."),
            number(("reach", "Reach", "m"), 2., (0.001, 1e4), "How far from the axis it is half as strong."),
            X, Y, Z, TURN_X, TURN_Y, TURN_Z,
        ],
    };
    /// Stirs with swirls of many sizes.
    Turbulence => Row {
        name: "Turbulence",
        group: "Forces",
        about: "Stirs with swirls that change over time.",
        inputs: &[WITHIN],
        outputs: FORCE,
        properties: &[
            number(("strength", "Strength", "m/s²"), 5., (0., 1e3), "How strongly."),
            number(("size", "Size", "m"), 1., (0.001, 1e3), "How large the largest swirls are."),
            number(("change", "Change", "1/s"), 0.5, (0., 100.), "How quickly the swirls change."),
        ],
    };
    /// Slows down.
    Drag => Row {
        name: "Drag",
        group: "Forces",
        about: "Slows everything down, as thick air does.",
        inputs: &[WITHIN],
        outputs: FORCE,
        properties: &[
            number(("strength", "Strength", "1/s"), 1., (0., 100.), "How strongly."),
        ],
    };
    /// Water, slime, lava.
    Liquid => Row {
        name: "Liquid",
        group: "Solvers",
        about: "Water, blood, slime or lava, with a surface and foam.",
        inputs: &[SOURCES, FORCES, COLLIDERS, DRAINS, one("color", "Color", Carries::Color)],
        outputs: &[out("surface", "Surface", Carries::Surface), out("foam", "Foam", Carries::Points)],
        properties: &[
            CELL,
            number(("thickness", "Thickness", ""), 0., (0., 1.), "From water at 0 over honey to something that hardly flows."),
            number(("tension", "Tension", ""), 0.1, (0., 1.), "How much the surface pulls together into drops."),
            number(("splash", "Splash", ""), 0.95, (0., 1.), "How lively it is. Less is calmer."),
            number(("glow", "Glow", ""), 0., (0., 100.), "How brightly it glows while it is hot, as lava does. It gets dark and stiff where it cools. At 0 it is not hot at all."),
            number(("cool", "Cool", "1/s"), 0.5, (0., 100.), "How quickly the skin of what glows cools down."),
            number(("foaming", "Foam", ""), 0.5, (0., 1.), "How much foam comes up where liquid runs into liquid."),
        ],
    };
    /// Smoke, fire, explosions.
    Gas => Row {
        name: "Gas",
        group: "Solvers",
        about: "Smoke, dust, fire and explosions.",
        inputs: &[SOURCES, FORCES, COLLIDERS, one("smoke", "Smoke color", Carries::Color), one("fire", "Fire color", Carries::Color)],
        outputs: &[out("volume", "Volume", Carries::Volume)],
        properties: &[
            CELL,
            number(("rise", "Rise", ""), 1., (-10., 10.), "How strongly heat rises."),
            number(("swirl", "Swirl", ""), 0.3, (0., 1.), "How much small swirls are kept alive."),
            number(("burn", "Burn rate", "1/s"), 2., (0., 100.), "How quickly fuel burns."),
            number(("air", "Air", ""), 0.05, (0., 1.), "How much air is in the fuel already. At 0 it burns only where it meets air, in tongues; at 1 all at once, as in an explosion."),
            number(("flicker", "Flicker", ""), 0.5, (0., 3.), "How unevenly heat rises. This tears flames into tongues."),
            number(("bright", "Brightness", ""), 1., (0., 100.), "How brightly its fire shines. It is the same as long as the effect plays."),
            number(("soot", "Soot", ""), 0.35, (0., 5.), "How much smoke is left of what burns."),
            number(("spread", "Spread", ""), 1., (0., 100.), "How much burning gas expands. High for explosions."),
            number(("fade", "Fade", "1/s"), 0.2, (0., 100.), "How quickly smoke vanishes."),
            number(("cool", "Cool", "1/s"), 0.5, (0., 100.), "How quickly it cools down."),
        ],
    };
    /// Sparks, embers, magic dust, with trails.
    Particles => Row {
        name: "Particles",
        group: "Solvers",
        about: "Sparks, embers, snow and magic dust, with trails.",
        inputs: &[SOURCES, FORCES, COLLIDERS, one("wind", "Wind", Carries::Volume), one("color", "Color", Carries::Color)],
        outputs: &[out("points", "Points", Carries::Points), out("trails", "Trails", Carries::Lines)],
        properties: &[
            number(("rate", "Rate", "1/s"), 1000., (0., 1e7), "How many start in a second, where the source has the amount 1."),
            LIFE,
            number(("size", "Size", "m"), 0.02, (0.0001, 100.), "How large one is."),
            number(("variety", "Variety", ""), 0.5, (0., 1.), "How different they are. Most get small, slow and short-lived, few large and fast, and they fly in uneven jets."),
            number(("trail", "Trail", "s"), 0., (0., 60.), "How long its trail stays."),
            number(("bounce", "Bounce", ""), 0.3, (0., 1.), "How much speed is left after it hits something."),
            number(("splits", "Splits", ""), 0., (0., 1.), "How many burst into smaller ones on their way, so that they branch. Until then there are fewer to see."),
            number(("carry", "Carry", "1/s"), 4., (0., 1e3), "How strongly the smoke or fire linked to Wind takes it along."),
            curve(("size_over_life", "Size over life"), Preset::High, "How large it is from its start to its end, as a share of its size."),
            curve(("light_over_life", "Light over life"), Preset::High, "How bright it is from its start to its end."),
        ],
    };
    /// Thunderbolts and arcs.
    Lightning => Row {
        name: "Lightning",
        group: "Solvers",
        about: "Thunderbolts, arcs and beams that branch from one shape to another.",
        inputs: &[one("start", "Start", Carries::Shape), one("end", "End", Carries::Shape), COLLIDERS, one("color", "Color", Carries::Color)],
        outputs: &[out("lines", "Lines", Carries::Lines)],
        properties: &[
            number(("rate", "Rate", "1/s"), 4., (0., 1e3), "How many strike in a second."),
            number(("life", "Life", "s"), 0.2, (0.001, 60.), "How long one glows."),
            number(("jagged", "Jagged", ""), 0.5, (0., 1.), "How far it leaves the straight line."),
            number(("branches", "Branches", ""), 0.4, (0., 1.), "How often it divides."),
            number(("width", "Width", "m"), 0.02, (0.0001, 100.), "How thick the main bolt is."),
            curve(("width_over_life", "Width over life"), Preset::High, "How thick it is from its start to its end, as a share of its width."),
            curve(("light_over_life", "Light over life"), Preset::High, "How bright it is from its start to its end, besides its flicker."),
        ],
    };
    /// A frame with a title around other nodes.
    Note => Row {
        name: "Note",
        group: "Notes",
        about: "A frame with a title that keeps nodes together. It changes nothing.",
        inputs: &[],
        outputs: &[],
        properties: &[
            number(("width", "Width", ""), 320., (80., 1e5), "How wide the frame is."),
            number(("height", "Height", ""), 220., (60., 1e5), "How high the frame is."),
        ],
    };
    /// Colours from 0 to 1.
    Gradient => Row {
        name: "Gradient",
        group: "Values",
        about: "Colours from 0 to 1: a spark begins at 1 and dies at 0, and a flame has them by its heat.",
        inputs: &[],
        outputs: &[out("color", "Color", Carries::Color)],
        properties: &[Property {
            key: "colors",
            label: "Colors",
            about: "The colours, and how they blend into each other.",
            holds: Holds::Gradient("#000000", "#ffffff"),
        }],
    };
    /// Goes up and down.
    Wave => Row {
        name: "Wave",
        group: "Values",
        about: "A number that goes up and down again and again.",
        inputs: &[],
        outputs: &[out("number", "Number", Carries::Number)],
        properties: &[
            choice(("form", "Form"), &["Sine", "Triangle", "Saw", "Square"], "How it goes from low to high and back."),
            number(("low", "Low", ""), 0., (-1e6, 1e6), "The lowest value."),
            number(("high", "High", ""), 1., (-1e6, 1e6), "The highest value."),
            number(("period", "Period", "s"), 1., (0.001, 1e4), "How long until it repeats."),
            number(("shift", "Shift", "s"), 0., (-1e4, 1e4), "Lets it start later."),
        ],
    };
    /// Rises, stays and falls once.
    Envelope => Row {
        name: "Envelope",
        group: "Values",
        about: "A number that rises, stays and falls once: the burst of a spell.",
        inputs: &[],
        outputs: &[out("number", "Number", Carries::Number)],
        properties: &[
            number(("rest", "Rest", ""), 0., (-1e6, 1e6), "The value before and after."),
            number(("peak", "Peak", ""), 1., (-1e6, 1e6), "The value at the top."),
            number(("start", "Start", "s"), 0., (0., 1e4), "When it begins to rise."),
            number(("rise", "Rise", "s"), 0.1, (0., 1e4), "How long it rises."),
            number(("hold", "Hold", "s"), 0.5, (0., 1e4), "How long it stays at the top."),
            number(("fall", "Fall", "s"), 0.5, (0., 1e4), "How long it falls."),
        ],
    };
    /// Follows a curve that somebody draws.
    Curve => Row {
        name: "Curve",
        group: "Values",
        about: "A number that follows a curve you draw: any way of changing over time.",
        inputs: &[],
        outputs: &[out("number", "Number", Carries::Number)],
        properties: &[
            curve(("curve", "Curve"), Preset::Rise, "The way from low to high, from its start to its end."),
            number(("low", "Low", ""), 0., (-1e6, 1e6), "The value at the bottom of the curve."),
            number(("high", "High", ""), 1., (-1e6, 1e6), "The value at the top of the curve."),
            number(("start", "Start", "s"), 0., (0., 1e4), "When it begins."),
            number(("duration", "Duration", "s"), 1., (0.001, 1e4), "How long it takes from start to end."),
            choice(("repeat", "Repeat"), &["Once", "Again", "Back and forth"], "What happens at its end."),
        ],
    };
    /// Something that shines.
    Light => Row {
        name: "Light",
        group: "Look",
        about: "A lamp or the sun. Points and lines can shine too, such as lightning in a cloud.",
        inputs: &[one("color", "Color", Carries::Color), many("points", "Points", Carries::Points), many("lines", "Lines", Carries::Lines)],
        outputs: &[out("light", "Light", Carries::Light)],
        properties: &[
            choice(("form", "Form"), &["Lamp", "Sun"], "Shines from a place, or from far away in one direction."),
            number(("strength", "Strength", ""), 1., (0., 1e6), "How bright it is."),
            X, Y, Z, TURN_X, TURN_Y,
        ],
    };
    /// Puts results and lights into one picture.
    Scene => Row {
        name: "Scene",
        group: "Look",
        about: "Puts everything that should be seen into one picture, with its lights.",
        inputs: &[
            many("volumes", "Volumes", Carries::Volume),
            many("surfaces", "Surfaces", Carries::Surface),
            many("points", "Points", Carries::Points),
            many("lines", "Lines", Carries::Lines),
            many("lights", "Lights", Carries::Light),
        ],
        outputs: &[out("picture", "Picture", Carries::Picture)],
        properties: &[],
    };
    /// Writes all frames into one picture.
    Sheet => Row {
        name: "Picture Sheet",
        group: "Export",
        about: "Writes the frames next to each other into one picture, as games use them.",
        inputs: &[one("picture", "Picture", Carries::Picture)],
        outputs: &[],
        properties: &[
            number(("columns", "Columns", ""), 8., (1., 64.), "How many frames lie next to each other."),
            number(("rows", "Rows", ""), 8., (1., 64.), "How many frames lie below each other."),
            number(("size", "Frame size", "px"), 256., (16., 4096.), "The width and height of a frame."),
            number(("loop", "Loop", "s"), 2., (0.1, 10.), "For an effect without an end: after about how long it begins again, without a jump."),
        ],
    };
    /// Writes smoke and fire as volumes.
    Volumes => Row {
        name: "Volume Files",
        group: "Export",
        about: "Writes smoke and fire as OpenVDB files, one for each frame, as programs for film read them.",
        inputs: &[one("volume", "Volume", Carries::Volume)],
        outputs: &[],
        properties: &[
            number(("rate", "Frames a second", ""), 30., (1., 60.), "How many files there are for a second."),
            number(("time", "Time", "s"), 4., (0.1, 60.), "How much is written of an effect without an end."),
            choice(("up", "Up"), &["Y", "Z"], "Which axis points up: Y for Houdini and Maya, Z for Blender."),
        ],
    };
}

impl Kind {
    /// Its name for people.
    pub const fn name(self) -> &'static str {
        self.row().name
    }
    /// The group of the library that it is in.
    pub const fn group(self) -> &'static str {
        self.row().group
    }
    /// What it does, in a sentence.
    pub const fn about(self) -> &'static str {
        self.row().about
    }
    /// The pins that links end at.
    pub const fn inputs(self) -> &'static [Input] {
        self.row().inputs
    }
    /// The pins that links start from.
    pub const fn outputs(self) -> &'static [Output] {
        self.row().outputs
    }
    /// What can be set on it.
    pub const fn properties(self) -> &'static [Property] {
        self.row().properties
    }
    /// A setting by its key.
    pub fn property(self, key: &str) -> Option<&'static Property> {
        self.properties().iter().find(|p| p.key == key)
    }
    /// An output by its key.
    pub fn output(self, key: &str) -> Option<&'static Output> {
        self.outputs().iter().find(|o| o.key == key)
    }
    /// Where a link with this key would end.
    pub fn target(self, key: &str) -> Option<Target> {
        if let Some(input) = self.inputs().iter().find(|i| i.key == key) {
            return Some(Target::Input(*input));
        }
        let property = self.property(key).filter(|_| self != Self::Note)?;
        matches!(property.holds, Holds::Number { .. }).then_some(Target::Driven(*property))
    }
}
