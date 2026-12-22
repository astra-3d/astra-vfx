//! Lets lightning strike and looks at its pieces.
use std::sync::LazyLock;

use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, NodeId, Value};
use vfx_plan::{Plan, Vec3};
use vfx_spark::Bolts;

static GPU: LazyLock<Gpu> = LazyLock::new(|| {
    let (gpu, _) = Gpu::headless().expect("tests need a graphics card or a software driver");
    gpu
});
/// Pieces of the bolt itself, which come first.
const MAIN: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    a: Vec3,
    b: Vec3,
    width: f32,
    glow: u32,
}

/// From a ball 10 m up to a flat box whose top is at 0.
fn storm(numbers: &[(&str, f32)]) -> (Effect, [NodeId; 3]) {
    let mut e = Effect::new("Test");
    let ids = [Kind::Shape, Kind::Shape, Kind::Lightning].map(|k| e.add(k, k.name()).unwrap());
    let [cloud, ground, bolt] = ids;
    e.set(ground, "form", Value::Choice("Box".into())).unwrap();
    let mut set = |id, all: &[(&str, f32)]| {
        for (key, value) in all {
            e.set(id, key, Value::Number(*value)).unwrap();
        }
    };
    set(cloud, &[("y", 10.)]);
    set(ground, &[("width", 8.), ("depth", 8.), ("y", -0.5)]);
    set(bolt, numbers);
    e.connect((cloud, "shape"), (bolt, "start")).unwrap();
    e.connect((ground, "shape"), (bolt, "end")).unwrap();
    (e, ids)
}
fn read(bolts: &Bolts) -> Vec<Piece> {
    let lines = bolts.lines().next().unwrap();
    let words = GPU.read(&lines.data).unwrap();
    let (rows, _) = words.as_chunks::<8>();
    let pieces = rows[..lines.count as usize].iter().map(|row| {
        let [ax, ay, az, width, bx, by, bz, _] = row.map(f32::from_bits);
        Piece {
            a: Vec3::new(ax, ay, az),
            b: Vec3::new(bx, by, bz),
            width,
            glow: row[7],
        }
    });
    pieces.collect()
}
fn at(e: &Effect, steps: u32) -> Vec<Piece> {
    let plan = Plan::new(e);
    let mut bolts = Bolts::new(&GPU);
    bolts.prepare(&plan);
    bolts.go(&plan, steps);
    read(&bolts)
}

#[test]
fn a_bolt_goes_from_shape_to_shape_without_gaps() {
    for seed in 0..8 {
        let (mut e, _) = storm(&[("rate", 1.), ("life", 0.5), ("width", 0.1)]);
        e.seed = seed;
        let all = at(&e, 20);
        let main = &all[..MAIN];
        assert!(main.iter().all(|p| p.width == 0.1));
        assert!(main.windows(2).all(|w| w[0].b.distance(w[1].a) < 1e-3));
        assert!(main[0].a.distance(Vec3::Y * 10.) <= 0.501);
        let end = main[MAIN - 1].b;
        assert!(end.y.abs() < 0.02 && end.x.abs() < 4.01, "{end}");
        // Half as jagged as it can be, it is clearly longer than the way it goes.
        let long: f32 = main.iter().map(|p| p.a.distance(p.b)).sum();
        let straight = main[0].a.distance(end);
        assert!(
            (1.05..3.).contains(&(long / straight)),
            "{}",
            long / straight
        );
    }
}
#[test]
fn without_jags_it_is_straight() {
    let (e, _) = storm(&[("jagged", 0.), ("life", 0.5)]);
    let all = at(&e, 20);
    let (a, b) = (all[0].a, all[MAIN - 1].b);
    let way = (b - a).normalize();
    assert!(
        all[..MAIN]
            .iter()
            .all(|p| (p.b - a).cross(way).length() < 1e-3)
    );
}
#[test]
fn it_feels_its_way_before_it_strikes() {
    let (e, _) = storm(&[("rate", 0.5), ("life", 1.)]);
    let [few, more, whole] =
        [3, 8, 20].map(|s| at(&e, s)[..MAIN].iter().filter(|p| p.width > 0.).count());
    assert!(
        0 < few && few < more && more < MAIN && whole == MAIN,
        "{few} {more} {whole}"
    );
}
#[test]
fn branches_leave_the_bolt_and_stop_at_the_ground() {
    let there = |branches| {
        let (e, _) = storm(&[("branches", branches), ("rate", 0.5), ("life", 1.)]);
        let all = at(&e, 30);
        let forks: Vec<_> = all[MAIN..]
            .iter()
            .copied()
            .filter(|p| p.width > 0.)
            .collect();
        (all[..MAIN].to_vec(), forks)
    };
    assert!(there(0.).1.is_empty());
    let (_, some) = there(0.3);
    let (main, many) = there(1.);
    assert!(!some.is_empty() && many.len() > 2 * some.len());
    assert!(many.iter().all(|p| p.a.y > -0.01 && p.b.y > -0.01));
    // The first piece of the first fork begins on the bolt.
    let near = main
        .iter()
        .map(|p| p.a.distance(many[0].a).min(p.b.distance(many[0].a)));
    assert!(near.fold(f32::MAX, f32::min) < 0.2);
}
#[test]
fn a_collider_catches_it() {
    let (mut e, [_, _, bolt]) = storm(&[("life", 0.5)]);
    let roof = e.add(Kind::Shape, "Roof").unwrap();
    e.set(roof, "form", Value::Choice("Box".into())).unwrap();
    for (key, value) in [("width", 50.), ("depth", 50.), ("y", 4.5)] {
        e.set(roof, key, Value::Number(value)).unwrap();
    }
    e.connect((roof, "shape"), (bolt, "colliders")).unwrap();
    let end = at(&e, 20)[MAIN - 1].b;
    assert!((end.y - 5.).abs() < 0.02, "{end}");
}
/// Playing and jumping lead to the same, bit for bit, forwards and backwards.
#[test]
fn every_way_to_a_moment_leads_to_the_same() {
    let (e, _) = storm(&[("rate", 40.), ("life", 0.3)]);
    let plan = Plan::new(&e);
    let mut playing = Bolts::new(&GPU);
    playing.prepare(&plan);
    playing.go(&plan, 0);
    assert_eq!(playing.lines().next().unwrap().count, 0);
    for steps in 1..=90 {
        playing.go(&plan, steps);
        if steps % 30 == 0 {
            assert!(read(&playing) == at(&e, steps), "{steps}");
        }
    }
    for steps in [40, 5000] {
        playing.go(&plan, steps);
        assert!(read(&playing) == at(&e, steps), "{steps}");
    }
    assert!(at(&e, 5000).len() > 8 * MAIN);
}
