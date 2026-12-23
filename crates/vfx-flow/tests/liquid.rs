//! Pours liquids and looks at where the drops went.

use vfx_flow::Liquids;
use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, NodeId, Value};
use vfx_plan::{Plan, Vec3};

/// One for all tests: some drivers do not survive that many are opened and closed at once.
fn card() -> &'static Gpu {
    static CARD: std::sync::OnceLock<Gpu> = std::sync::OnceLock::new();
    CARD.get_or_init(|| {
        let card = Gpu::headless();
        card.expect("tests need a graphics card or a software driver")
            .0
    })
}
fn set(e: &mut Effect, id: NodeId, numbers: &[(&str, f32)]) {
    for (key, value) in numbers {
        e.set(id, key, Value::Number(*value)).unwrap();
    }
}
fn block(e: &mut Effect, middle: Vec3, size: Vec3) -> NodeId {
    let id = e.add(Kind::Shape, "Box").unwrap();
    e.set(id, "form", Value::Choice("Box".into())).unwrap();
    let [x, y, z] = middle.to_array();
    set(e, id, &[("x", x), ("y", y), ("z", z)]);
    let [x, y, z] = size.to_array();
    set(e, id, &[("width", x), ("height", y), ("depth", z)]);
    id
}
/// A box full of liquid that is there from the first step on, with gravity and cells of 5 cm.
/// Gives the liquid and its source.
fn pour(middle: Vec3, size: Vec3) -> (Effect, [NodeId; 2]) {
    let mut e = Effect::new("Liquid");
    let shape = block(&mut e, middle, size);
    let source = e.add(Kind::Source, "Source").unwrap();
    let liquid = e.add(Kind::Liquid, "Liquid").unwrap();
    let gravity = e.add(Kind::Push, "Gravity").unwrap();
    set(&mut e, liquid, &[("cell", 0.05)]);
    e.connect((shape, "shape"), (source, "shapes")).unwrap();
    e.connect((source, "source"), (liquid, "sources")).unwrap();
    e.connect((gravity, "force"), (liquid, "forces")).unwrap();
    (e, [liquid, source])
}
/// A tank with its floor at 0 and 1 m between its walls.
fn tank(e: &mut Effect, liquid: NodeId) {
    let parts = [
        (Vec3::new(0., -0.25, 0.), Vec3::new(2., 0.5, 2.)),
        (Vec3::new(-0.75, 1., 0.), Vec3::new(0.5, 2.5, 2.)),
        (Vec3::new(0.75, 1., 0.), Vec3::new(0.5, 2.5, 2.)),
        (Vec3::new(0., 1., -0.75), Vec3::new(2., 2.5, 0.5)),
        (Vec3::new(0., 1., 0.75), Vec3::new(2., 2.5, 0.5)),
    ];
    for (middle, size) in parts {
        let wall = block(e, middle, size);
        e.connect((wall, "shape"), (liquid, "colliders")).unwrap();
    }
}
struct Drop {
    place: Vec3,
    speed: Vec3,
    paint: u32,
}
fn half(bits: u32) -> f32 {
    let (sign, power, rest) = (bits >> 15 & 1, bits >> 10 & 31, bits & 1023);
    let size = if power == 0 {
        rest as f32 / 1024. * 2_f32.powi(-14)
    } else {
        (1. + rest as f32 / 1024.) * 2_f32.powi(power as i32 - 15)
    };
    if sign == 1 { -size } else { size }
}
/// Pours in the first step only, and plays so many more.
fn play(effect: &Effect, source: NodeId, steps: u32) -> Vec<Drop> {
    let mut liquids = Liquids::new(card());
    let mut effect = effect.clone();
    for step in 0..=steps {
        if step < 2 {
            liquids.prepare(&Plan::new(&effect));
        }
        liquids.step(&Plan::new(&effect));
        set(&mut effect, source, &[("amount", 0.)]);
    }
    let surface = liquids.surfaces().next().unwrap();
    let words = liquids.drops(0).unwrap();
    let drops = words.chunks(5).map(|w| {
        let at = [0, 1, 2].map(|i| f32::from_bits(w[i]));
        Drop {
            place: Vec3::from(surface.origin) + Vec3::from(at) * surface.cell,
            speed: Vec3::new(half(w[3] & 0xffff), half(w[3] >> 16), half(w[4] & 0xffff)),
            paint: w[4] >> 16,
        }
    });
    drops.filter(|d| d.place.x > surface.origin[0]).collect()
}
fn mean(drops: &[Drop], of: impl Fn(&Drop) -> f32) -> f32 {
    drops.iter().map(of).sum::<f32>() / drops.len() as f32
}

#[test]
fn in_the_air_it_falls_and_keeps_together() {
    let (e, [_, source]) = pour(Vec3::Y * 5., Vec3::splat(0.5));
    let drops = play(&e, source, 30);
    // 10 cells along each side, with 8 drops in each.
    assert!((7900..=8100).contains(&drops.len()), "{}", drops.len());
    let fallen = 5. - mean(&drops, |d| d.place.y);
    let time = 31. / 60.;
    let expected = 9.81 * time * time / 2.;
    assert!(
        (fallen - expected).abs() < 0.08,
        "{fallen} and not {expected}"
    );
    let speed = mean(&drops, |d| -d.speed.y);
    assert!((speed - 9.81 * time).abs() < 0.2, "{speed}");
    let wide = mean(&drops, |d| d.place.x.abs());
    assert!((wide - 0.125).abs() < 0.02, "{wide}");
}
#[test]
fn in_a_tank_it_comes_to_rest_and_keeps_its_volume() {
    // It fills half of the floor, 0.8 m high, and falls over.
    let (mut e, [liquid, source]) = pour(Vec3::new(-0.25, 0.4, 0.), Vec3::new(0.5, 0.8, 1.));
    tank(&mut e, liquid);
    set(&mut e, liquid, &[("splash", 0.5)]);
    let begin = play(&e, source, 0).len();
    let drops = play(&e, source, 480);
    let lost = begin - drops.len();
    assert!(lost * 100 <= begin, "{lost} of {begin} are lost");
    for d in &drops {
        let inside = d.place.x.abs() < 0.51 && d.place.z.abs() < 0.51 && d.place.y > -0.01;
        assert!(inside, "{}", d.place);
    }
    // 0.4 m are full now, so the middle is at 0.2 m.
    let middle = mean(&drops, |d| d.place.y);
    assert!((middle - 0.2).abs() < 0.03, "{middle}");
    let speed = mean(&drops, |d| d.speed.length());
    assert!(speed < 0.15, "{speed}");
    let side = mean(&drops, |d| d.place.x);
    assert!(side.abs() < 0.03, "{side}");
}
#[test]
fn drains_take_it_away() {
    let (mut e, [liquid, source]) = pour(Vec3::new(0., 0.2, 0.), Vec3::new(1., 0.4, 1.));
    tank(&mut e, liquid);
    let drain = block(&mut e, Vec3::ZERO, Vec3::splat(0.4));
    e.connect((drain, "shape"), (liquid, "drains")).unwrap();
    let begin = play(&e, source, 0).len();
    let left = play(&e, source, 120).len();
    assert!(left * 2 < begin, "{left} of {begin}");
}
#[test]
fn what_is_thick_falls_over_slowly() {
    let tower = |thickness| {
        let (mut e, [liquid, source]) = pour(Vec3::Y * 0.5, Vec3::new(0.3, 1., 0.3));
        tank(&mut e, liquid);
        set(&mut e, liquid, &[("thickness", thickness)]);
        mean(&play(&e, source, 40), |d| d.place.y)
    };
    let (syrup, slime) = (tower(0.2), tower(1.));
    println!("{syrup} {slime}");
    assert!(slime > syrup * 2., "{slime} and {syrup}");
}
#[test]
fn it_plays_the_same_every_time() {
    let (mut e, [liquid, source]) = pour(Vec3::Y * 0.8, Vec3::splat(0.5));
    tank(&mut e, liquid);
    let play = || {
        let mut all: Vec<_> = (play(&e, source, 60).iter())
            .map(|d| d.place.to_array().map(f32::to_bits))
            .collect();
        all.sort_unstable();
        all
    };
    assert!(play() == play());
}
#[test]
fn tension_pulls_a_bar_into_a_ball() {
    let (mut e, [liquid, source]) = pour(Vec3::ZERO, Vec3::new(0.8, 0.3, 0.3));
    let gravity = e.nodes().iter().find(|n| n.kind() == Kind::Push);
    let gravity = gravity.unwrap().id();
    e.remove(gravity);
    let mut far = |tension, steps| {
        set(&mut e, liquid, &[("tension", tension)]);
        let drops = play(&e, source, steps);
        let middle = drops.iter().map(|d| d.place).sum::<Vec3>() / drops.len() as f32;
        assert!(middle.length() < 0.05, "it drifts to {middle}");
        let along = mean(&drops, |d| (d.place.x - middle.x).powi(2));
        let across = mean(&drops, |d| (d.place.y - middle.y).powi(2));
        (along / across).sqrt()
    };
    let rest = far(0., 30);
    let pulled = [30, 60].map(|n| far(1., n));
    println!("{rest} {pulled:?}");
    assert!(
        rest > 2.3 && pulled[0] < 2.4 && pulled[1] < 1.4,
        "{rest} {pulled:?}"
    );
}
#[test]
fn strong_tension_in_small_cells_keeps_it_together() {
    // At rest, a ball may swing for a while, but must not gather speed until it bursts.
    let (mut e, [liquid, source]) = pour(Vec3::ZERO, Vec3::splat(0.3));
    let gravity = e.nodes().iter().find(|n| n.kind() == Kind::Push);
    let gravity = gravity.unwrap().id();
    e.remove(gravity);
    set(&mut e, liquid, &[("tension", 1.), ("cell", 0.03)]);
    let drops = play(&e, source, 300);
    let middle = drops.iter().map(|d| d.place).sum::<Vec3>() / drops.len() as f32;
    let flung = drops.iter().filter(|d| d.place.distance(middle) > 0.35);
    let flung = flung.count();
    println!("{flung} of {} left, middle at {middle}", drops.len());
    assert!(flung * 100 < drops.len(), "{flung} of {}", drops.len());
}
#[test]
fn tension_gathers_spray() {
    // A few drops in much space, too few for cells.
    let (mut e, [liquid, source]) = pour(Vec3::ZERO, Vec3::splat(0.3));
    let gravity = e.nodes().iter().find(|n| n.kind() == Kind::Push);
    let gravity = gravity.unwrap().id();
    e.remove(gravity);
    set(&mut e, source, &[("amount", 0.02)]);
    // How far each is from the one nearest to it.
    let mut apart = |tension| {
        set(&mut e, liquid, &[("tension", tension)]);
        let drops = play(&e, source, 90);
        assert!((15..56).contains(&drops.len()), "{} drops", drops.len());
        let nearest = drops.iter().enumerate().map(|(i, a)| {
            let others = drops.iter().enumerate().filter(|(j, _)| *j != i);
            let far = others.map(|(_, b)| a.place.distance(b.place));
            far.fold(f32::MAX, f32::min)
        });
        nearest.sum::<f32>() / drops.len() as f32
    };
    let (alone, gathered) = (apart(0.), apart(1.));
    println!("{alone} and {gathered} apart");
    assert!(gathered < alone * 0.6, "{gathered} and {alone}");
}
#[test]
fn foam_comes_up_where_it_splashes_and_goes_away() {
    let foam = |middle: Vec3, size: Vec3, is_asked: bool, steps: &[u32]| {
        let (mut e, [liquid, source]) = pour(middle, size);
        tank(&mut e, liquid);
        if is_asked {
            let scene = e.add(Kind::Scene, "Scene").unwrap();
            e.connect((liquid, "foam"), (scene, "points")).unwrap();
        }
        let mut liquids = Liquids::new(card());
        let mut most = Vec::new();
        for step in 0..=*steps.last().unwrap() {
            if step < 2 {
                liquids.prepare(&Plan::new(&e));
            }
            liquids.step(&Plan::new(&e));
            set(&mut e, source, &[("amount", 0.)]);
            if steps.contains(&step) {
                let words = liquids.foam(0).unwrap();
                let flecks = words.chunks(8).map(|w| {
                    let w: Vec<_> = w.iter().map(|w| f32::from_bits(*w)).collect();
                    (Vec3::new(w[0], w[1], w[2]), w[3] < w[7])
                });
                let there: Vec<_> = flecks.filter(|f| f.1).map(|f| f.0).collect();
                for p in &there {
                    let inside = p.x.abs() < 0.55 && p.z.abs() < 0.55 && p.y > -0.05;
                    assert!(inside, "foam at {p}");
                }
                most.push(there.len());
            }
        }
        most
    };
    // A block that falls 1 m deep into the tank, then rests for 5 s.
    let high = (Vec3::Y * 1.2, Vec3::new(0.5, 0.5, 0.5));
    let splash = foam(high.0, high.1, true, &[60, 360]);
    let calm = foam(Vec3::Y * 0.2, Vec3::new(1., 0.4, 1.), true, &[60]);
    let unasked = foam(high.0, high.1, false, &[60]);
    println!("{splash:?} {calm:?} {unasked:?} flecks");
    assert!(splash[0] > 300, "{splash:?}");
    assert!(splash[1] * 10 < splash[0], "{splash:?}");
    assert!(calm[0] * 20 < splash[0], "{calm:?}");
    assert_eq!(unasked, [0]);
}
#[test]
fn lava_cools_on_its_skin_and_plays_the_same_every_time() {
    let mut heats = [2., 0.2].map(|cool| {
        let (mut e, [liquid, source]) = pour(Vec3::Y * 0.3, Vec3::new(1., 0.6, 1.));
        tank(&mut e, liquid);
        set(&mut e, liquid, &[("glow", 1.), ("cool", cool)]);
        let play = || {
            let mut all = play(&e, source, 90);
            all.sort_by_key(|d| d.place.to_array().map(f32::to_bits));
            all
        };
        let drops = play();
        let same = play();
        assert_eq!(drops.len(), same.len());
        let both = drops.iter().zip(&same);
        assert!(
            both.clone()
                .all(|(a, b)| a.place == b.place && a.paint == b.paint)
        );
        // 11 bits from 0 to 1.
        let heat = |d: &Drop| (d.paint & 2047) as f32 / 2047.;
        let top = mean(&drops, |d| d.place.y) + 0.2;
        let of = |is_skin: bool| {
            let some = drops.iter().filter(|d| (d.place.y > top) == is_skin);
            let (sum, count) = some.fold((0., 0.), |(s, n), d| (s + heat(d), n + 1.));
            sum / count
        };
        println!("skin {}, inside {}", of(true), of(false));
        assert!(of(true) < of(false) - 0.02 && of(false) > 0.8);
        of(true)
    });
    heats.sort_by(f32::total_cmp);
    assert!(heats[0] < heats[1] - 0.1, "{heats:?}");
}
