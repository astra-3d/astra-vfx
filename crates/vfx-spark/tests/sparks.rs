//! Plays small effects and looks at their particles.
use std::sync::LazyLock;

use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, NodeId, Value};
use vfx_plan::{Plan, STEP, Vec3};
use vfx_spark::Sparks;

static GPU: LazyLock<Gpu> = LazyLock::new(|| {
    let (gpu, _) = Gpu::headless().expect("tests need a graphics card or a software driver");
    gpu
});

struct Spark {
    place: Vec3,
    age: f32,
    speed: Vec3,
    life: f32,
}

/// A shape that throws particles.
fn effect(form: &str, rate: f32, life: f32) -> (Effect, [NodeId; 3]) {
    let mut e = Effect::new("Test");
    let ids = [Kind::Shape, Kind::Source, Kind::Particles].map(|k| e.add(k, k.name()).unwrap());
    let [shape, source, sparks] = ids;
    e.set(shape, "form", Value::Choice(form.into())).unwrap();
    set(
        &mut e,
        sparks,
        &[("rate", rate), ("life", life), ("variety", 0.)],
    );
    e.connect((shape, "shape"), (source, "shapes")).unwrap();
    e.connect((source, "source"), (sparks, "sources")).unwrap();
    (e, ids)
}
fn set(e: &mut Effect, id: NodeId, numbers: &[(&str, f32)]) {
    for (key, value) in numbers {
        e.set(id, key, Value::Number(*value)).unwrap();
    }
}
fn read(sparks: &Sparks) -> Vec<Spark> {
    let points = sparks.points().next().unwrap();
    let words = GPU.read(&points.data).unwrap();
    let (rows, _) = words.as_chunks::<8>();
    let all = (0..points.count).map(|i| {
        let n = points.first.wrapping_add(i) & (points.capacity - 1);
        let [x, y, z, age, u, v, w, life] = rows[n as usize].map(f32::from_bits);
        Spark {
            place: Vec3::new(x, y, z),
            age,
            speed: Vec3::new(u, v, w),
            life,
        }
    });
    all.collect()
}
fn play(e: &Effect, steps: u32) -> Vec<Spark> {
    let plan = Plan::new(e);
    let mut sparks = Sparks::new(&GPU);
    sparks.prepare(&plan);
    for _ in 0..steps {
        sparks.step(&plan);
    }
    read(&sparks)
}

#[test]
fn as_many_live_as_rate_and_life_say() {
    let (e, _) = effect("Ball", 6000., 0.5);
    // Longer than the ring takes to go around several times.
    for steps in [10, 200, 700] {
        let all = play(&e, steps);
        let living = all.iter().filter(|s| s.age < s.life).count() as f32;
        // They last from 0.75 to 1 of the life.
        let expected = 6000. * (steps as f32 * STEP).min(0.5 * 0.875);
        assert!(
            (living / expected - 1.).abs() < 0.05,
            "{steps}: {living} not {expected}"
        );
        assert!(
            all.iter()
                .all(|s| s.life <= 0.5 && s.life >= 0.37 && s.age <= 0.52)
        );
    }
}

#[test]
fn they_fall_as_everything_falls() {
    let (mut e, [_, _, sparks]) = effect("Ball", 600., 5.);
    let gravity = e.add(Kind::Push, "Gravity").unwrap();
    e.connect((gravity, "force"), (sparks, "forces")).unwrap();
    for s in play(&e, 60) {
        let steps = (s.age / STEP).ceil();
        assert!(
            (s.speed.y + 9.81 * steps * STEP).abs() < 0.01,
            "{}",
            s.speed
        );
        assert!(s.speed.x == 0. && s.speed.z == 0.);
        let start = s.place.y + 9.81 * STEP * STEP * steps * (steps + 1.) / 2.;
        assert!(start.abs() <= 0.5 + 0.01, "{start}");
    }
}

/// How full a shape is where its box is 1 wide, and whether a place is inside.
fn inside(form: &str, p: Vec3) -> bool {
    let flat = p.x.hypot(p.z);
    let edge = 1e-3;
    match form {
        "Box" => p.abs().max_element() <= 0.5 + edge,
        "Cylinder" => flat <= 0.5 + edge && p.y.abs() <= 0.5 + edge,
        "Cone" => flat <= (0.5 - p.y) / 2. + edge && p.y >= -0.5 - edge,
        "Ring" => (flat - 0.25).hypot(p.y / 2.) <= 0.25 + edge,
        _ => p.length() <= 0.5 + edge,
    }
}
#[test]
fn they_start_all_over_a_shape() {
    for form in ["Ball", "Box", "Cylinder", "Cone", "Capsule", "Ring"] {
        for skin in [false, true] {
            let (mut e, [_, source, _]) = effect(form, 60_000., 9.);
            if skin {
                e.set(source, "from", Value::Choice("Skin".into())).unwrap();
            }
            let all = play(&e, 3);
            assert!(all.len() > 2900);
            assert!(all.iter().all(|s| inside(form, s.place)), "{form}");
            let count = all.len() as f32;
            let mean = all.iter().map(|s| s.place).sum::<Vec3>() / count;
            assert!(mean.x.abs() < 0.02 && mean.z.abs() < 0.02, "{form} {mean}");
            // On the skin, a little further out leaves the shape in some direction.
            let near = |s: &&Spark| {
                if form == "Ring" {
                    // So thick that its hole is closed, where the way out is no way out.
                    let flat = s.place.x.hypot(s.place.z);
                    return (flat - 0.25).hypot(s.place.y / 2.) > 0.2495;
                }
                let ways = [
                    Vec3::X,
                    Vec3::Y,
                    Vec3::Z,
                    s.place.with_y(0.).normalize_or_zero(),
                ];
                ways.iter()
                    .any(|w| !inside(form, s.place + w * 0.01) || !inside(form, s.place - w * 0.01))
            };
            let on_skin = all.iter().filter(near).count() as f32 / count;
            assert_eq!(on_skin > 0.98, skin, "{form} {skin} {on_skin}");
        }
    }
}

#[test]
fn speed_goes_outwards_and_the_shape_can_be_turned() {
    let (mut e, [shape, source, _]) = effect("Cylinder", 6000., 9.);
    e.set(source, "from", Value::Choice("Skin".into())).unwrap();
    set(&mut e, source, &[("speed", 2.)]);
    // Lying along X, and far away.
    let numbers = [
        ("width", 0.1),
        ("depth", 0.1),
        ("height", 4.),
        ("turn_z", 90.),
        ("x", 50.),
    ];
    set(&mut e, shape, &numbers);
    let mut sides = 0;
    for s in play(&e, 1) {
        assert!((s.speed.length() - 2.).abs() < 0.01, "{}", s.speed);
        assert!(
            (s.place.x - 50.).abs() < 2.1 && s.place.y.abs() < 0.2,
            "{}",
            s.place
        );
        sides += usize::from(s.speed.x.abs() < 0.1);
    }
    assert!(sides > 80, "{sides}");
}

#[test]
fn nothing_gets_through_the_ground() {
    let (mut e, [_, _, sparks]) = effect("Ball", 3000., 9.);
    let ground = e.add(Kind::Shape, "Ground").unwrap();
    e.set(ground, "form", Value::Choice("Box".into())).unwrap();
    set(
        &mut e,
        ground,
        &[("width", 40.), ("depth", 40.), ("y", -2.5)],
    );
    let gravity = e.add(Kind::Push, "Gravity").unwrap();
    e.connect((gravity, "force"), (sparks, "forces")).unwrap();
    e.connect((ground, "shape"), (sparks, "colliders")).unwrap();
    let all = play(&e, 180);
    let lowest = all.iter().map(|s| s.place.y).fold(f32::MAX, f32::min);
    assert!((-2.01..-1.9).contains(&lowest), "{lowest}");
}

#[test]
fn forces_do_what_they_say() {
    let mean = |kind: Kind, numbers: &[(&str, f32)]| {
        let (mut e, [_, source, sparks]) = effect("Ball", 60_000., 9.);
        set(&mut e, source, &[("speed", 1.)]);
        let force = e.add(kind, "Force").unwrap();
        set(&mut e, force, numbers);
        e.connect((force, "force"), (sparks, "forces")).unwrap();
        let all = play(&e, 30);
        assert!(
            all.iter()
                .all(|s| s.place.is_finite() && s.speed.is_finite())
        );
        let count = all.len() as f32;
        let turn = |s: &Spark| s.place.cross(s.speed).y;
        [
            all.iter().map(|s| s.speed.length()).sum::<f32>() / count,
            all.iter().map(|s| s.place.x).sum::<f32>() / count,
            all.iter().map(turn).sum::<f32>() / count,
        ]
    };
    assert!(mean(Kind::Drag, &[("strength", 5.)])[0] < 0.6);
    assert!(mean(Kind::Pull, &[("strength", 20.), ("x", 3.)])[1] > 0.5);
    assert!(mean(Kind::Vortex, &[("strength", 20.)])[2] > 0.3);
    let [speed, x, turn] = mean(Kind::Turbulence, &[("strength", 20.)]);
    assert!(
        speed > 1.5 && x.abs() < 1.5 && turn.abs() < 1.,
        "{speed} {x} {turn}"
    );
}

#[test]
fn a_force_stays_in_its_shape() {
    let (mut e, [_, _, sparks]) = effect("Ball", 6000., 9.);
    let wind = e.add(Kind::Push, "Wind").unwrap();
    let half = e.add(Kind::Shape, "Half").unwrap();
    e.set(half, "form", Value::Choice("Box".into())).unwrap();
    set(
        &mut e,
        half,
        &[("width", 20.), ("height", 20.), ("depth", 20.), ("x", 10.)],
    );
    e.connect((half, "shape"), (wind, "within")).unwrap();
    e.connect((wind, "force"), (sparks, "forces")).unwrap();
    let all = play(&e, 5);
    assert!(all.iter().all(|s| (s.speed.y < 0.) == (s.place.x > 0.)));
}

#[test]
fn it_plays_the_same_again() {
    let (mut e, [_, source, sparks]) = effect("Ring", 60_000., 0.4);
    set(&mut e, source, &[("speed", 3.)]);
    let stir = e.add(Kind::Turbulence, "Stir").unwrap();
    e.connect((stir, "force"), (sparks, "forces")).unwrap();
    let plan = Plan::new(&e);
    let mut sparks = Sparks::new(&GPU);
    sparks.prepare(&plan);
    let mut run = || {
        sparks.restart();
        for _ in 0..50 {
            sparks.step(&plan);
        }
        read(&sparks).iter().map(|s| s.place).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

/// What a jump leads to is, bit for bit, what playing leads to.
#[test]
fn a_jump_leads_where_playing_does() {
    let (mut e, [_, source, sparks]) = effect("Ball", 5000., 0.4);
    let down = e.add(Kind::Push, "Down").unwrap();
    e.connect((down, "force"), (sparks, "forces")).unwrap();
    let bits = |all: Vec<Spark>| {
        let words =
            |s: Spark| [s.place.x, s.place.y, s.place.z, s.age, s.speed.y].map(f32::to_bits);
        all.into_iter()
            .filter(|s| s.age < s.life)
            .map(words)
            .collect::<Vec<_>>()
    };
    let mut jumping = Sparks::new(&GPU);
    for wave in [false, true] {
        if wave {
            let wave = e.add(Kind::Wave, "Wave").unwrap();
            e.connect((wave, "number"), (source, "amount")).unwrap();
        }
        for steps in [0, 1, 20, 26, 27, 300, 90] {
            let plan = Plan::new(&e);
            assert!(jumping.seek(&plan, steps));
            assert_eq!(jumping.next(), steps);
            let there = bits(read(&jumping));
            // The wave begins with nothing.
            assert!(steps < 20 || !there.is_empty(), "{steps} {wave}");
            assert!(there == bits(play(&e, steps)), "{steps} {wave}");
        }
    }
    // Too much for one frame is not begun.
    set(&mut e, sparks, &[("rate", 1e6), ("life", 5.)]);
    assert!(!jumping.seek(&Plan::new(&e), 200));
    assert_eq!(jumping.next(), 90);
}

#[test]
fn varied_sparks_are_mostly_slow_and_some_fast() {
    let all = |variety: f32| {
        let (mut e, [_, source, sparks]) = effect("Ball", 60_000., 2.);
        set(&mut e, source, &[("speed", 10.)]);
        set(&mut e, sparks, &[("variety", variety)]);
        let mut speeds: Vec<f32> = play(&e, 10).iter().map(|s| s.speed.length()).collect();
        speeds.sort_by(f32::total_cmp);
        [speeds[speeds.len() / 2], speeds[speeds.len() * 99 / 100]]
    };
    let [middle, fast] = all(0.);
    assert!((middle - 10.).abs() < 0.01 && (fast - 10.).abs() < 0.01);
    let [middle, fast] = all(1.);
    assert!(middle < 6. && fast > middle * 2., "{middle} {fast}");
}
/// The ring of living ones relies on it.
#[test]
fn varied_sparks_live_no_longer_than_they_may() {
    let (mut e, [_, _, sparks]) = effect("Ball", 60_000., 2.);
    set(&mut e, sparks, &[("variety", 1.)]);
    let lives: Vec<f32> = play(&e, 10).iter().map(|s| s.life).collect();
    assert!(lives.iter().all(|l| *l > 0. && *l <= 2.));
    assert!(lives.iter().any(|l| *l < 0.5) && lives.iter().any(|l| *l > 1.5));
}

/// Trails that bend go where the particle was.
#[test]
fn particles_remember_their_way() {
    let (mut e, [_, source, sparks]) = effect("Ball", 600., 5.);
    set(&mut e, source, &[("speed", 3.)]);
    set(&mut e, sparks, &[("trail", 0.5)]);
    let force = e.add(Kind::Push, "Gravity").unwrap();
    e.connect((force, "force"), (sparks, "forces")).unwrap();
    let plan = Plan::new(&e);
    let mut sparks = Sparks::new(&GPU);
    sparks.prepare(&plan);
    // Places of the first ones after every step.
    let mut was: Vec<Vec<Vec3>> = vec![];
    for _ in 0..70 {
        sparks.step(&plan);
        was.push(read(&sparks).iter().take(8).map(|s| s.place).collect());
    }
    let points = sparks.points().next().unwrap();
    let path = points.path.unwrap();
    assert!(path.apart * (path.rows - 2) as f32 >= 0.5);
    let places = GPU.read(&path.data).unwrap();
    for i in 0..8 {
        for back in 0..path.rows {
            let ago = path.since + back as f32 * path.apart;
            let then = 69 - (ago / STEP).round() as usize;
            let row = (path.newest + path.rows - back) % path.rows;
            let at = ((i * path.rows + row) * 3) as usize;
            let place = [0, 1, 2].map(|k| f32::from_bits(places[at + k]));
            let there = was[then][i as usize];
            assert!(there.distance(place.into()) < 1e-5, "{i} {back}");
        }
    }
    // A short one is a straight line.
    let (mut e, [_, _, sparks]) = effect("Ball", 600., 5.);
    set(&mut e, sparks, &[("trail", 0.05)]);
    assert_eq!(Plan::new(&e).particles[0].rows, 0);
}
#[test]
fn some_sparks_burst_into_smaller_ones() {
    let (mut e, [_, source, sparks]) = effect("Ball", 60_000., 4.);
    set(&mut e, source, &[("speed", 5.)]);
    set(&mut e, sparks, &[("splits", 1.), ("variety", 0.6)]);
    let seen = |all: &[Spark]| all.iter().filter(|s| s.life > 0.).count();
    // A thousand start in a step, eight in a family.
    let young = play(&e, 5);
    assert!(seen(&young) < young.len() / 6, "{}", seen(&young));
    // Those that wait are exactly where the first one is.
    let mut together = 0;
    for pair in young.windows(2).filter(|p| p[1].life < 0.) {
        assert_eq!(pair[0].place, pair[1].place);
        together += 1;
    }
    assert!(together > young.len() / 2);
    let old = play(&e, 220);
    assert!(
        seen(&old) > old.len() / 3,
        "{} of {}",
        seen(&old),
        old.len()
    );
    assert!(
        old.iter()
            .all(|s| s.life.abs() <= 4. && s.place.is_finite())
    );
}
#[test]
fn wind_takes_them_along() {
    let (mut e, [_, _, sparks]) = effect("Ball", 6000., 5.);
    set(&mut e, sparks, &[("carry", 20.)]);
    let gas = e.add(Kind::Gas, "Gas").unwrap();
    e.connect((gas, "volume"), (sparks, "wind")).unwrap();
    let plan = Plan::new(&e);
    let none = wgpu::BufferUsages::empty();
    // Cells of half a metre around the middle, all in one block, flow with 2 m/s along X.
    let mut map = vec![0; 64 * 64 * 64];
    map[32 + 64 * (32 + 64 * 32)] = 1;
    let two = 0x4000_u32;
    let wind = vfx_gpu::Volume {
        map: GPU.upload("map", &map, none),
        places: GPU.buffer("places", 1, none),
        matter: GPU.buffer("matter", 1024, none),
        flow: GPU.upload("flow", &[two, 0].repeat(512), none),
        groups: (GPU.buffer("groups", 3, none), 0),
        blocks: 1,
        cell: 0.5,
        origin: [-130.; 3],
        smoke: vec![],
        fire: vec![],
    };
    let mut sparks = Sparks::new(&GPU);
    sparks.prepare(&plan);
    for _ in 0..30 {
        sparks.step_in(&plan, &[(gas, wind.clone())]);
    }
    let all = read(&sparks);
    let old: Vec<_> = all
        .iter()
        .filter(|s| s.age > 0.4 && s.place.x < 1.)
        .collect();
    assert!(old.len() > 50);
    for s in old {
        assert!(s.speed.distance(Vec3::X * 2.) < 0.05, "{}", s.speed);
    }
}
