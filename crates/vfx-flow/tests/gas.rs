//! Lets smoke fly and looks at what came out.

use vfx_flow::{Flow, Given};
use vfx_gpu::{Gpu, Lines, Points};
use vfx_model::{Effect, Kind, NodeId, Value};
use vfx_plan::Plan;

/// One for all tests: some drivers do not survive that many are opened and closed at once.
fn card() -> &'static Gpu {
    static CARD: std::sync::OnceLock<Gpu> = std::sync::OnceLock::new();
    CARD.get_or_init(|| {
        let card = Gpu::headless();
        card.expect("tests need a graphics card or a software driver")
            .0
    })
}

/// A ball of 1 m that gives smoke, with cells of 5 cm.
fn smoke(numbers: &[(Kind, &str, f32)]) -> (Effect, [NodeId; 3]) {
    let mut e = Effect::new("Smoke");
    let ids = [Kind::Shape, Kind::Source, Kind::Gas].map(|k| e.add(k, k.name()).unwrap());
    e.connect((ids[0], "shape"), (ids[1], "shapes")).unwrap();
    e.connect((ids[1], "source"), (ids[2], "sources")).unwrap();
    for (kind, key, value) in numbers {
        let id = e.nodes().iter().find(|n| n.kind() == *kind).unwrap().id();
        e.set(id, key, Value::Number(*value)).unwrap();
    }
    (e, ids)
}

/// Every cell that there is: its middle in metres, its matter, and the flow at its lower faces.
struct Seen {
    cells: Vec<([f32; 3], [f32; 4], [f32; 3])>,
    /// The most and the usual difference between what flows into a cell and out of it, in m/s.
    leaks: [f32; 2],
    blocks: u32,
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
fn play(effect: &Effect, steps: u32) -> Seen {
    let gpu = card();
    let plan = Plan::new(effect);
    let mut flow = Flow::new(gpu);
    flow.prepare(&plan);
    for _ in 0..steps {
        flow.step(&plan);
    }
    look(&flow)
}
fn look(flow: &Flow) -> Seen {
    let gpu = card();
    let [blocks, _] = flow.filled().unwrap()[0];
    let volume = flow.volumes().next().unwrap();
    let read = |b| gpu.read(b).unwrap();
    let (map, places, matter) = (
        read(&volume.map),
        read(&volume.places),
        read(&volume.matter),
    );
    let faces = flow.flow(0).unwrap();
    let speed = |at: usize| {
        let [a, b] = [faces[at * 2], faces[at * 2 + 1]];
        [half(a & 0xffff), half(a >> 16), half(b & 0xffff)]
    };
    let mut cells = Vec::new();
    let (mut most, mut sum, mut count) = (0_f32, 0_f64, 0_u32);
    for (block, place) in places.iter().take(blocks as usize).enumerate() {
        let corner = [place & 63, place >> 6 & 63, place >> 12].map(|v| v * 8);
        for i in 0..512_u32 {
            let c = [
                corner[0] + (i & 7),
                corner[1] + (i >> 3 & 7),
                corner[2] + (i >> 6),
            ];
            let at = block * 512 + i as usize;
            let middle = [0, 1, 2].map(|k| volume.origin[k] + (c[k] as f32 + 0.5) * volume.cell);
            let [a, b] = [matter[at * 2], matter[at * 2 + 1]];
            let m = [a & 0xffff, a >> 16, b & 0xffff, b >> 16].map(half);
            let v = speed(at);
            cells.push((middle, m, v));
            let next = |k: usize| {
                let mut c = c;
                c[k] += 1;
                if c[k] > 511 {
                    return None;
                }
                let id = map[((c[0] >> 3) + 64 * ((c[1] >> 3) + 64 * (c[2] >> 3))) as usize];
                let inside = (c[0] & 7) + 8 * (c[1] & 7) + 64 * (c[2] & 7);
                (id > 0).then(|| speed(((id - 1) * 512 + inside) as usize)[k])
            };
            let ends = [next(0), next(1), next(2)];
            if let [Some(x), Some(y), Some(z)] = ends {
                let leak = (x + y + z - v[0] - v[1] - v[2]).abs();
                most = most.max(leak);
                sum += f64::from(leak * leak);
                count += 1;
            }
        }
    }
    let usual = (sum / f64::from(count.max(1))).sqrt() as f32;
    Seen {
        cells,
        leaks: [most, usual],
        blocks,
    }
}
impl Seen {
    fn all(&self, of: impl Fn(&[f32; 3], &[f32; 4]) -> f32) -> f32 {
        self.cells.iter().map(|(p, m, _)| of(p, m)).sum()
    }
    fn height(&self) -> f32 {
        self.all(|p, m| p[1] * m[0]) / self.all(|_, m| m[0])
    }
    fn fastest(&self) -> f32 {
        let speeds = self
            .cells
            .iter()
            .map(|(_, _, v)| v.iter().map(|v| v * v).sum::<f32>());
        speeds.fold(0., f32::max).sqrt()
    }
}

#[test]
fn hot_smoke_rises_and_cold_smoke_stays() {
    let (cold, _) = smoke(&[]);
    let (hot, _) = smoke(&[(Kind::Source, "heat", 1.)]);
    let [cold, hot] = [cold, hot].map(|e| play(&e, 60));
    assert!(cold.all(|_, m| m[0]) > 100.);
    // Not quite in the middle, as sources are uneven.
    assert!(cold.height().abs() < 0.1, "{}", cold.height());
    // About 0.4, which the rounding of a graphics card changes a little.
    assert!(hot.height() > 0.3, "{}", hot.height());
    let all = |s: &Seen| {
        s.cells
            .iter()
            .all(|(_, m, _)| m.iter().all(|v| v.is_finite()))
    };
    assert!(all(&hot) && hot.fastest() < 20., "{}", hot.fastest());
}
#[test]
fn as_much_flows_out_of_a_cell_as_into_it() {
    let (e, _) = smoke(&[(Kind::Source, "heat", 3.)]);
    let seen = play(&e, 45);
    let [most, usual] = seen.leaks;
    let fast = seen.fastest();
    println!(
        "{} blocks, {fast} m/s, leaks {most} and {usual}",
        seen.blocks
    );
    assert!(fast > 1.);
    assert!(
        usual < fast * 0.002 && most < fast * 0.05,
        "{most} {usual} {fast}"
    );
}
#[test]
fn smoke_goes_around_what_is_in_its_way() {
    let (mut e, [_, _, gas]) = smoke(&[(Kind::Source, "heat", 4.)]);
    let wall = e.add(Kind::Shape, "Wall").unwrap();
    e.set(wall, "form", Value::Choice("Box".into())).unwrap();
    for (key, value) in [("width", 1.6), ("height", 0.4), ("depth", 1.6), ("y", 1.2)] {
        e.set(wall, key, Value::Number(value)).unwrap();
    }
    e.connect((wall, "shape"), (gas, "colliders")).unwrap();
    let seen = play(&e, 150);
    let is_inside =
        |p: &[f32; 3]| p[0].abs() < 0.7 && p[2].abs() < 0.7 && (p[1] - 1.2).abs() < 0.12;
    let within = seen.all(|p, m| if is_inside(p) { m[0] } else { 0. });
    let above = seen.all(|p, m| if p[1] > 1.45 { m[0] } else { 0. });
    let all = seen.all(|_, m| m[0]);
    println!("in {within}, above {above}, of {all}; {:?}", seen.leaks);
    assert!(within < all * 0.001, "{within} of {all}");
    assert!(above > all * 0.02, "{above} of {all}");
}
#[test]
fn fuel_burns_only_when_hot_and_then_spreads() {
    let fuel = (Kind::Source, "fuel", 2.);
    let heat = (Kind::Source, "heat", 1.);
    let air = (Kind::Gas, "air", 1.);
    let cold = play(&smoke(&[fuel, air]).0, 30);
    let hot = play(&smoke(&[fuel, heat, air]).0, 30);
    let blast = play(&smoke(&[fuel, heat, air, (Kind::Gas, "spread", 20.)]).0, 30);
    let flame = |s: &Seen| s.all(|_, m| m[3]);
    // Without air in the fuel only its skin burns, so far less at once.
    let skin = play(&smoke(&[fuel, heat, (Kind::Gas, "air", 0.)]).0, 30);
    let [some, all] = [&skin, &hot].map(flame);
    assert!(some > 0. && some < all * 0.5, "{some} of {all}");
    assert_eq!(flame(&cold), 0.);
    assert!(flame(&hot) > 100.);
    let size = |s: &Seen| s.all(|_, m| f32::from(u8::from(m[1] > 0.1)));
    assert!(
        size(&blast) > size(&hot) * 1.5,
        "{} {}",
        size(&blast),
        size(&hot)
    );
}
#[test]
fn where_nothing_comes_out_nothing_is_there() {
    let (e, _) = smoke(&[(Kind::Source, "amount", 0.)]);
    assert_eq!(play(&e, 5).blocks, 0);
}

#[test]
fn smoke_comes_from_particles_and_lines() {
    let mut e = Effect::new("Trails");
    let kinds = [Kind::Source, Kind::Gas, Kind::Particles, Kind::Lightning];
    let [source, gas, sparks, bolt] = kinds.map(|k| e.add(k, k.name()).unwrap());
    e.connect((source, "source"), (gas, "sources")).unwrap();
    e.connect((sparks, "points"), (source, "points")).unwrap();
    e.connect((bolt, "lines"), (source, "lines")).unwrap();
    let plan = Plan::new(&e);
    let gpu = card();
    let words = |v: &[f32]| -> Vec<u32> { v.iter().map(|v| v.to_bits()).collect() };
    let none = wgpu::BufferUsages::empty();
    // One lives and one is dead. The ring begins at the second place.
    let ring = [
        [0., -2., 0., 3., 0., 0., 0., 2.],
        [0., 2., 0., 1., 0., 0., 0., 2.],
    ];
    let points = Points {
        data: gpu.upload("points", &words(ring.as_flattened()), none),
        capacity: 2,
        first: 1,
        count: 2,
        size: 0.1,
        variety: 0.,
        moment: 0,
        trail: 0.,
        colors: vec![],
        path: None,
    };
    // From the left to the right, and one without thickness.
    let pieces = [
        [-1., 0., 0., 0.02, 1., 0., 0., 0.],
        [0., 0., -3., 0., 0., 0., 3., 0.],
    ];
    let lines = Lines {
        data: gpu.upload("lines", &words(pieces.as_flattened()), none),
        count: 2,
        colors: vec![],
    };
    let given = [(sparks, Given::Points(points)), (bolt, Given::Lines(lines))];
    let mut flow = Flow::new(gpu);
    flow.prepare(&plan);
    for _ in 0..5 {
        flow.step_with(&plan, &given);
    }
    let seen = look(&flow);
    let near = |p: [f32; 3]| {
        let cells = seen.cells.iter();
        let near = cells.filter(|(at, ..)| (0..3).all(|k| (at[k] - p[k]).abs() < 0.1));
        near.map(|(_, m, _)| m[0]).fold(0., f32::max)
    };
    for place in [[0., 2., 0.], [-0.95, 0., 0.], [0., 0., 0.], [0.95, 0., 0.]] {
        assert!(near(place) > 0.2, "{place:?} {}", near(place));
    }
    for place in [[0., -2., 0.], [0., 0., 2.], [1.5, 0., 0.]] {
        assert!(near(place) < 0.01, "{place:?} {}", near(place));
    }
}

#[test]
fn it_says_when_there_is_no_room() {
    let full = |size: f32| {
        let sizes = ["width", "height", "depth"].map(|key| (Kind::Shape, key, size));
        let plan = Plan::new(&smoke(&sizes).0);
        let mut flow = Flow::new(card());
        flow.prepare(&plan);
        for _ in 0..6 {
            flow.step(&plan);
            card()
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
        }
        let [there, wanted] = flow.filled().unwrap()[0];
        assert_eq!(flow.is_full(), there < wanted, "{there} of {wanted}");
        flow.is_full()
    };
    assert!(!full(1.));
    assert!(full(15.));
}
