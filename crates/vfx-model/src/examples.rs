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
        &[("width", 2.9), ("height", 0.2), ("depth", 2.9), ("y", -0.1)],
    );
    b.choose(ground, "form", "Cylinder");
    b.choose(ground, "look", "Rock");
    // Stones around it, and wood that leans together in the middle.
    let stones = [
        [0.72, 0.05, 0.36, 0.3, 20.],
        [0.52, 0.5, 0.4, 0.26, 70.],
        [0.02, 0.73, 0.34, 0.32, 10.],
        [-0.5, 0.55, 0.42, 0.28, 130.],
        [-0.74, 0.02, 0.36, 0.34, 50.],
        [-0.5, -0.52, 0.4, 0.3, 160.],
        [0.03, -0.75, 0.38, 0.26, 95.],
        [0.54, -0.5, 0.36, 0.32, 35.],
    ];
    let logs = [[0., 52.], [125., 48.], [240., 55.]];
    for (i, [x, z, width, height, turn]) in stones.into_iter().enumerate() {
        let numbers = [
            ("x", x),
            ("y", 0.08),
            ("z", z),
            ("width", width),
            ("height", height),
            ("depth", 0.3),
            ("turn_y", turn),
        ];
        let at = [-230., i as f32 * 100. - 100.];
        let stone = b.node(Kind::Shape, "Stone", at, &numbers);
        b.choose(stone, "look", "Rock");
    }
    for (i, [turn, lean]) in logs.into_iter().enumerate() {
        let (sin, cos) = libm::sincosf(turn * std::f32::consts::PI / 180.);
        let numbers = [
            ("x", -0.2 * cos),
            ("y", 0.24),
            ("z", 0.2 * sin),
            ("width", 0.11),
            ("height", 0.75),
            ("depth", 0.11),
            ("turn_y", turn),
            ("turn_z", -lean),
        ];
        let log = b.node(
            Kind::Shape,
            "Log",
            [-460., i as f32 * 100. - 100.],
            &numbers,
        );
        b.choose(log, "form", "Capsule");
        b.choose(log, "look", "Rock");
    }
    let wood = b.node(
        Kind::Source,
        "Wood",
        [230., 0.],
        &[("heat", 0.6), ("fuel", 1.9)],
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
            ("cell", 0.024),
            ("rise", 2.6),
            ("swirl", 0.3),
            ("burn", 5.5),
            ("air", 0.2),
            ("flicker", 0.45),
            ("bright", 2.6),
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
            ("width", 0.9),
            ("height", 0.5),
            ("depth", 1.1),
            ("x", -2.5),
            ("y", 2.),
        ],
    );
    let bed = b.node(
        Kind::Shape,
        "Slope",
        [0., 110.],
        &[
            ("width", 7.),
            ("height", 1.),
            ("depth", 5.4),
            ("y", 0.8),
            ("turn_z", -14.),
        ],
    );
    b.choose(bed, "form", "Box");
    b.choose(bed, "look", "Rock");
    // Old lava on both sides, between which the new one winds its way: where, and how large.
    let mounds = [
        [-3.5, 0., 1.4, 1.7, 3.2],
        [-2.3, 1.55, 2.2, 1.5, 1.7],
        [-2.2, -1.5, 1.9, 1.4, 1.6],
        [-0.8, 2.05, 1.9, 1.3, 1.6],
        [-0.6, -1.05, 1.7, 1.2, 1.4],
        [0.8, 1.55, 1.9, 1.3, 1.4],
        [1., -1.6, 2., 1.5, 1.7],
        [2.4, 1.6, 1.8, 1.2, 1.5],
        [2.5, -1.2, 1.8, 1.2, 1.5],
        [0.1, -2.4, 2.4, 1.7, 1.6],
        [-0.2, 2.7, 2.8, 1.4, 1.5],
    ];
    let mut row = -300.;
    let mounds = mounds.map(|[x, z, width, height, depth]: [f32; 5]| {
        let numbers = [
            ("x", x),
            ("y", 1.3 - x * 0.25),
            ("z", z),
            ("width", width),
            ("height", height),
            ("depth", depth),
            ("turn_z", -14.),
        ];
        row += 100.;
        let mound = b.node(Kind::Shape, "Mound", [-230., row], &numbers);
        b.choose(mound, "look", "Rock");
        mound
    });
    let below = b.node(
        Kind::Shape,
        "Below",
        [0., 550.],
        &[
            ("width", 1.),
            ("height", 0.6),
            ("depth", 5.),
            ("x", 4.1),
            ("y", -0.5),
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
            ("thickness", 0.45),
            ("tension", 0.),
            ("splash", 0.2),
            ("glow", 1.),
            ("cool", 0.1),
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
        (below, "shape", lava, "drains"),
        (spatter, "source", sparks, "sources"),
        (gravity, "force", sparks, "forces"),
        (bed, "shape", sparks, "colliders"),
        (glowing, "color", sparks, "color"),
        (lava, "surface", scene, "surfaces"),
        (sparks, "trails", scene, "lines"),
    ]);
    for mound in mounds {
        b.link(&[(mound, "shape", lava, "colliders")]);
    }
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
