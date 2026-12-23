//! Effects that come with the program.

use crate::{Blend, Effect, Gradient, Kind, NodeId, Value};

/// An effect to start from.
pub struct Example {
    /// Its name.
    pub name: &'static str,
    /// Makes it.
    pub effect: fn() -> Effect,
}

/// All examples.
pub const EXAMPLES: &[Example] = &[
    Example {
        name: "Splash",
        effect: splash,
    },
    Example {
        name: "Fireball",
        effect: fireball,
    },
    Example {
        name: "Campfire",
        effect: campfire,
    },
    Example {
        name: "Lava",
        effect: lava,
    },
    Example {
        name: "Thunderstorm",
        effect: thunderstorm,
    },
];

/// Builds an effect of which the program knows that it is sound.
struct Build(Effect);
impl Build {
    fn node(&mut self, kind: Kind, name: &str, at: [f32; 2], numbers: &[(&str, f32)]) -> NodeId {
        let id = self.0.add(kind, name).expect("there is room");
        self.0.node_mut(id).expect("it was just made").at = at;
        for (key, value) in numbers {
            self.set(id, key, Value::Number(*value));
        }
        id
    }
    fn set(&mut self, id: NodeId, key: &str, value: Value) {
        self.0.set(id, key, value).expect("examples are sound");
    }
    fn choose(&mut self, id: NodeId, key: &str, name: &str) {
        self.set(id, key, Value::Choice(name.into()));
    }
    fn gradient(
        &mut self,
        name: &str,
        at: [f32; 2],
        blend: Blend,
        stops: &[(f32, &str)],
    ) -> NodeId {
        let id = self.node(Kind::Gradient, name, at, &[]);
        let colors = Gradient::new(blend, stops).expect("examples are sound");
        self.set(id, "colors", Value::Gradient(colors));
        id
    }
    fn link(&mut self, links: &[(NodeId, &str, NodeId, &str)]) {
        for (a, from, b, to) in links {
            self.0
                .connect((*a, from), (*b, to))
                .expect("examples are sound");
        }
    }
}

/// A ball of liquid in four colours, stirred where it starts.
fn splash() -> Effect {
    let mut b = Build(Effect::new("Splash"));
    let burst = b.node(
        Kind::Envelope,
        "Once",
        [0., 20.],
        &[
            ("rise", 0.02),
            ("hold", 0.05),
            ("fall", 0.02),
            ("peak", 50.),
        ],
    );
    let ball = b.node(Kind::Shape, "Ball", [0., 170.], &[("y", 2.)]);
    let floor = b.node(
        Kind::Shape,
        "Floor",
        [230., 360.],
        &[("width", 5.), ("height", 0.4), ("depth", 5.), ("y", -0.2)],
    );
    b.choose(floor, "form", "Box");
    let rim = b.node(
        Kind::Shape,
        "Rim",
        [230., 456.],
        &[("width", 5.), ("height", 0.6), ("depth", 5.)],
    );
    b.choose(rim, "form", "Ring");
    let colors = b.gradient(
        "Four Colors",
        [0., 330.],
        Blend::Steps,
        &[
            (0., "#ff4aa0"),
            (0.26, "#40e858"),
            (0.55, "#48f8ff"),
            (0.78, "#ffdc48"),
        ],
    );
    let gravity = b.node(Kind::Push, "Gravity", [230., 0.], &[]);
    let stir = b.node(Kind::Turbulence, "Stir", [230., 86.], &[("strength", 9.)]);
    let source = b.node(Kind::Source, "Paint", [230., 172.], &[]);
    let liquid = b.node(Kind::Liquid, "Liquid", [470., 60.], &[("cell", 0.03)]);
    let sun = b.node(
        Kind::Light,
        "Sun",
        [470., 270.],
        &[("strength", 3.), ("turn_x", -50.)],
    );
    b.choose(sun, "form", "Sun");
    let scene = b.node(Kind::Scene, "Scene", [710., 60.], &[]);
    let sheet = b.node(Kind::Sheet, "Sheet", [930., 60.], &[]);
    b.link(&[
        (ball, "shape", stir, "within"),
        (ball, "shape", source, "shapes"),
        (gravity, "force", liquid, "forces"),
        (stir, "force", liquid, "forces"),
        (source, "source", liquid, "sources"),
        (burst, "number", source, "amount"),
        (floor, "shape", liquid, "colliders"),
        (rim, "shape", liquid, "colliders"),
        (colors, "color", liquid, "color"),
        (liquid, "surface", scene, "surfaces"),
        (liquid, "foam", scene, "points"),
        (sun, "light", scene, "lights"),
        (scene, "picture", sheet, "picture"),
    ]);
    b.0
}

/// A spell: a burst of fire that throws sparks, and the sparks light the smoke.
fn fireball() -> Effect {
    let mut b = Build(Effect::new("Fireball"));
    let burst = b.node(
        Kind::Envelope,
        "Burst",
        [0., 30.],
        &[("peak", 6.), ("hold", 0.15)],
    );
    let core = b.node(
        Kind::Shape,
        "Core",
        [0., 140.],
        &[("width", 0.6), ("height", 0.6), ("depth", 0.6), ("y", 1.)],
    );
    let ground = b.node(
        Kind::Shape,
        "Ground",
        [0., 236.],
        &[("width", 7.), ("height", 0.2), ("depth", 7.), ("y", -0.1)],
    );
    b.choose(ground, "form", "Box");
    let flames = b.gradient(
        "Flames",
        [230., 328.],
        Blend::Even,
        &[
            (0., "#200400"),
            (0.4, "#e03c00"),
            (0.75, "#ffb020"),
            (1., "#fff4d0"),
        ],
    );
    // What such fire leaves is dark, and it still glows where it breaks open.
    let soot = b.gradient(
        "Soot",
        [230., 500.],
        Blend::Even,
        &[(0., "#38322f"), (1., "#26211f")],
    );
    let fuel = b.node(
        Kind::Source,
        "Fuel",
        [230., 0.],
        &[("heat", 2.), ("fuel", 4.), ("speed", 3.)],
    );
    let embers = b.node(Kind::Source, "Embers", [230., 164.], &[("speed", 15.)]);
    b.choose(embers, "from", "Skin");
    let gravity = b.node(Kind::Push, "Gravity", [230., 414.], &[]);
    let air = b.node(Kind::Drag, "Air", [0., 322.], &[("strength", 1.6)]);
    let draught = b.node(
        Kind::Turbulence,
        "Draught",
        [0., 408.],
        &[("strength", 6.), ("size", 1.2)],
    );
    let fire = b.node(
        Kind::Gas,
        "Fire",
        [470., 0.],
        &[
            ("cell", 0.06),
            ("burn", 5.),
            ("air", 0.6),
            ("flicker", 1.2),
            ("bright", 0.15),
            ("soot", 0.5),
            ("spread", 6.),
            ("swirl", 0.3),
            ("fade", 0.8),
            ("cool", 2.),
        ],
    );
    let sparks = b.node(
        Kind::Particles,
        "Sparks",
        [470., 200.],
        &[
            ("rate", 1500.),
            ("life", 2.2),
            ("variety", 1.),
            ("trail", 0.12),
            ("splits", 0.12),
            ("bounce", 0.35),
        ],
    );
    let glow = b.node(Kind::Light, "Glow", [720., 230.], &[("strength", 5.)]);
    let scene = b.node(Kind::Scene, "Scene", [960., 60.], &[]);
    let sheet = b.node(Kind::Sheet, "Sheet", [1180., 60.], &[]);
    b.link(&[
        (burst, "number", fuel, "amount"),
        (burst, "number", embers, "amount"),
        (core, "shape", fuel, "shapes"),
        (core, "shape", embers, "shapes"),
        (fuel, "source", fire, "sources"),
        (embers, "source", sparks, "sources"),
        (gravity, "force", sparks, "forces"),
        (air, "force", sparks, "forces"),
        (ground, "shape", sparks, "colliders"),
        (fire, "volume", sparks, "wind"),
        (draught, "force", sparks, "forces"),
        (soot, "color", fire, "smoke"),
        (flames, "color", sparks, "color"),
        (sparks, "points", glow, "points"),
        (fire, "volume", scene, "volumes"),
        (sparks, "trails", scene, "lines"),
        (glow, "light", scene, "lights"),
        (scene, "picture", sheet, "picture"),
    ]);
    b.0
}

/// A fire that goes on and on, with embers that fly up in its hot air.
fn campfire() -> Effect {
    let mut b = Build(Effect::new("Campfire"));
    let bed = b.node(
        Kind::Shape,
        "Bed",
        [0., 0.],
        &[("width", 0.8), ("height", 0.2), ("depth", 0.8), ("y", 0.12)],
    );
    let ground = b.node(
        Kind::Shape,
        "Ground",
        [0., 130.],
        &[("width", 5.), ("height", 0.2), ("depth", 5.), ("y", -0.1)],
    );
    b.choose(ground, "form", "Box");
    let wood = b.node(
        Kind::Source,
        "Wood",
        [230., 0.],
        &[("heat", 0.6), ("fuel", 1.5)],
    );
    let embers = b.node(
        Kind::Source,
        "Embers",
        [230., 170.],
        &[("speed", 0.6), ("amount", 0.5)],
    );
    let air = b.node(Kind::Drag, "Air", [230., 340.], &[("strength", 3.)]);
    let glowing = b.gradient(
        "Glowing",
        [470., 340.],
        Blend::Even,
        &[(0., "#4a0c00"), (0.5, "#ff5a0a"), (1., "#ffc060")],
    );
    let fire = b.node(
        Kind::Gas,
        "Fire",
        [470., 0.],
        &[
            ("cell", 0.02),
            ("rise", 2.5),
            ("swirl", 0.4),
            ("burn", 5.),
            ("air", 0.2),
            ("flicker", 0.35),
            ("soot", 0.01),
            ("spread", 0.5),
            ("fade", 1.),
        ],
    );
    let sparks = b.node(
        Kind::Particles,
        "Sparks",
        [700., 170.],
        &[
            ("rate", 45.),
            ("life", 1.8),
            ("variety", 1.),
            ("size", 0.012),
            ("trail", 0.03),
        ],
    );
    let scene = b.node(Kind::Scene, "Scene", [940., 40.], &[]);
    b.link(&[
        (bed, "shape", wood, "shapes"),
        (bed, "shape", embers, "shapes"),
        (wood, "source", fire, "sources"),
        (ground, "shape", fire, "colliders"),
        (embers, "source", sparks, "sources"),
        (air, "force", sparks, "forces"),
        (glowing, "color", sparks, "color"),
        (fire, "volume", sparks, "wind"),
        (ground, "shape", sparks, "colliders"),
        (fire, "volume", scene, "volumes"),
        (sparks, "trails", scene, "lines"),
    ]);
    b.0
}

/// Lava that runs down a channel, gets a crust, and falls over an edge.
fn lava() -> Effect {
    let mut b = Build(Effect::new("Lava"));
    let vent = b.node(
        Kind::Shape,
        "Vent",
        [0., 0.],
        &[
            ("width", 0.7),
            ("height", 0.4),
            ("depth", 0.7),
            ("x", -1.6),
            ("y", 1.95),
        ],
    );
    let bed = b.node(
        Kind::Shape,
        "Bed",
        [0., 110.],
        &[
            ("width", 4.6),
            ("height", 0.4),
            ("depth", 2.6),
            ("y", 1.1),
            ("turn_z", -14.),
        ],
    );
    b.choose(bed, "form", "Box");
    let banks = [("Left Bank", 1.2, 220.), ("Right Bank", -1.2, 330.)].map(|(name, z, at)| {
        let numbers = [
            ("width", 4.6),
            ("height", 0.6),
            ("depth", 0.4),
            ("y", 1.4),
            ("z", z),
            ("turn_z", -14.),
        ];
        let bank = b.node(Kind::Shape, name, [0., at], &numbers);
        b.choose(bank, "form", "Box");
        bank
    });
    let back = b.node(
        Kind::Shape,
        "Back",
        [0., 660.],
        &[
            ("width", 0.4),
            ("height", 1.2),
            ("depth", 2.8),
            ("x", -2.3),
            ("y", 1.9),
        ],
    );
    b.choose(back, "form", "Box");
    let rock = b.node(
        Kind::Shape,
        "Rock",
        [0., 440.],
        &[
            ("width", 0.7),
            ("height", 0.9),
            ("depth", 0.7),
            ("x", 0.3),
            ("y", 1.3),
            ("z", 0.25),
        ],
    );
    let below = b.node(
        Kind::Shape,
        "Below",
        [0., 550.],
        &[
            ("width", 2.),
            ("height", 0.5),
            ("depth", 3.),
            ("x", 3.),
            ("y", -0.6),
        ],
    );
    b.choose(below, "form", "Box");
    let melt = b.node(Kind::Source, "Melt", [230., 0.], &[]);
    let spatter = b.node(
        Kind::Source,
        "Spatter",
        [230., 170.],
        &[("speed", 4.), ("amount", 0.6)],
    );
    b.choose(spatter, "from", "Skin");
    let gravity = b.node(Kind::Push, "Gravity", [230., 340.], &[]);
    let glowing = b.gradient(
        "Glowing",
        [230., 430.],
        Blend::Even,
        &[(0., "#4a0c00"), (0.5, "#ff5a0a"), (1., "#ffc060")],
    );
    let lava = b.node(
        Kind::Liquid,
        "Lava",
        [470., 0.],
        &[
            ("cell", 0.035),
            ("thickness", 0.55),
            ("tension", 0.),
            ("splash", 0.2),
            ("glow", 0.8),
            ("cool", 1.),
        ],
    );
    let sparks = b.node(
        Kind::Particles,
        "Sparks",
        [470., 300.],
        &[
            ("rate", 60.),
            ("life", 1.2),
            ("variety", 1.),
            ("size", 0.015),
            ("trail", 0.05),
        ],
    );
    let scene = b.node(Kind::Scene, "Scene", [710., 60.], &[]);
    b.link(&[
        (vent, "shape", melt, "shapes"),
        (vent, "shape", spatter, "shapes"),
        (melt, "source", lava, "sources"),
        (gravity, "force", lava, "forces"),
        (bed, "shape", lava, "colliders"),
        (banks[0], "shape", lava, "colliders"),
        (banks[1], "shape", lava, "colliders"),
        (rock, "shape", lava, "colliders"),
        (back, "shape", lava, "colliders"),
        (below, "shape", lava, "drains"),
        (spatter, "source", sparks, "sources"),
        (gravity, "force", sparks, "forces"),
        (bed, "shape", sparks, "colliders"),
        (glowing, "color", sparks, "color"),
        (lava, "surface", scene, "surfaces"),
        (sparks, "trails", scene, "lines"),
    ]);
    b.0
}

/// Lightning that lights a cloud and leaves smoke where it strikes.
fn thunderstorm() -> Effect {
    let mut b = Build(Effect::new("Thunderstorm"));
    let cloud = b.node(
        Kind::Shape,
        "Cloud",
        [0., 0.],
        &[("width", 30.), ("height", 5.), ("depth", 20.), ("y", 25.)],
    );
    let heap = b.node(
        Kind::Shape,
        "Heap",
        [0., 450.],
        &[
            ("width", 16.),
            ("height", 11.),
            ("depth", 13.),
            ("x", -4.),
            ("y", 28.),
        ],
    );
    let tower = b.node(
        Kind::Shape,
        "Tower",
        [0., 600.],
        &[
            ("width", 9.),
            ("height", 13.),
            ("depth", 9.),
            ("x", 5.),
            ("y", 30.),
            ("z", -2.),
        ],
    );
    let churn = b.node(
        Kind::Turbulence,
        "Churn",
        [470., 520.],
        &[("strength", 1.5)],
    );
    let ground = b.node(
        Kind::Shape,
        "Ground",
        [0., 150.],
        &[("width", 40.), ("depth", 40.), ("y", -0.5)],
    );
    b.choose(ground, "form", "Box");
    let vapour = b.node(Kind::Source, "Vapour", [230., 0.], &[("amount", 0.5)]);
    let bolt = b.node(
        Kind::Lightning,
        "Bolt",
        [230., 150.],
        &[
            ("rate", 0.7),
            ("life", 0.4),
            ("branches", 0.7),
            ("width", 0.1),
        ],
    );
    let electric = b.gradient(
        "Electric",
        [0., 300.],
        Blend::Light,
        &[(0., "#3a1a8c"), (0.5, "#5a78ff"), (1., "#d4e4ff")],
    );
    let scorch = b.node(
        Kind::Source,
        "Scorch",
        [470., 330.],
        &[("heat", 0.3), ("amount", 0.03)],
    );
    let flash = b.node(Kind::Light, "Flash", [470., 190.], &[("strength", 400.)]);
    let gas = b.node(
        Kind::Gas,
        "Clouds",
        [700., 0.],
        &[("cell", 0.25), ("fade", 0.02), ("rise", 0.2)],
    );
    let scene = b.node(Kind::Scene, "Scene", [940., 60.], &[]);
    b.link(&[
        (cloud, "shape", vapour, "shapes"),
        (heap, "shape", vapour, "shapes"),
        (tower, "shape", vapour, "shapes"),
        (churn, "force", gas, "forces"),
        (cloud, "shape", bolt, "start"),
        (ground, "shape", bolt, "end"),
        (electric, "color", bolt, "color"),
        (ground, "shape", gas, "colliders"),
        (bolt, "lines", scorch, "lines"),
        (bolt, "lines", flash, "lines"),
        (vapour, "source", gas, "sources"),
        (scorch, "source", gas, "sources"),
        (gas, "volume", scene, "volumes"),
        (bolt, "lines", scene, "lines"),
        (flash, "light", scene, "lights"),
    ]);
    b.0
}
