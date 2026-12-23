//! Compare the shared pool with the original solver in birth order, including a wrap.
use std::sync::Arc;
use vfx_gpu::Gpu;
use vfx_model::{Effect, Kind, Value};
use vfx_plan::Plan;
use vfx_spark::{Batch, Bolts, Instance, Limits, Sparks};

fn particles(rate: f32, trail: f32) -> Arc<Plan> {
    seeded_particles(rate, trail, Effect::new("Shared").seed)
}
fn seeded_particles(rate: f32, trail: f32, seed: u32) -> Arc<Plan> {
    let mut effect = Effect::new("Shared");
    effect.seed = seed;
    let [shape, source, node, push] = [Kind::Shape, Kind::Source, Kind::Particles, Kind::Push]
        .map(|kind| effect.add(kind, kind.name()).unwrap());
    for (key, n) in [
        ("rate", rate),
        ("life", 0.15),
        ("trail", trail),
        ("splits", 0.4),
    ] {
        effect.set(node, key, Value::Number(n)).unwrap();
    }
    effect.set(source, "speed", Value::Number(2.)).unwrap();
    effect
        .connect((shape, "shape"), (source, "shapes"))
        .unwrap();
    effect
        .connect((source, "source"), (node, "sources"))
        .unwrap();
    effect.connect((push, "force"), (node, "forces")).unwrap();
    Arc::new(Plan::new(&effect))
}

fn instance(slot: u32, asset: u32, target: u32) -> Instance {
    Instance {
        slot,
        asset,
        target,
        serial: 1,
    }
}

#[test]
fn a_moving_window_has_the_same_particles_and_history_as_the_ring() {
    let (gpu, _) = Gpu::headless().unwrap();
    let plans = [particles(1217., 0.14), particles(673., 0.)];
    let mut one = Sparks::new(&gpu);
    one.prepare(&plans[0]);
    let limits = Limits {
        instances: 3,
        pages: 24,
        trails: 12,
        lines: 0,
    };
    let mut many = Batch::new(&gpu, &plans, limits).unwrap();
    for target in 1..=39 {
        one.step(&plans[0]);
        let stats = many.update(&[
            instance(1, 1, target),
            instance(0, 0, target),
            instance(2, 0, target),
        ]);
        assert_eq!((stats.running, stats.dropped, stats.dispatches), (3, 0, 1));
    }
    let original = one.points().next().unwrap();
    let expected = gpu.read(&original.data).unwrap();
    let path = original.path.unwrap();
    let samples = gpu.read(&path.data).unwrap();
    let groups = many.groups();
    let points = gpu.read(groups.points).unwrap();
    let history = gpu.read(groups.paths).unwrap();
    let ranges = gpu.read_first(groups.ranges, groups.count * 8).unwrap();
    let mut seen = 0;
    for range in ranges
        .as_chunks::<8>()
        .0
        .iter()
        .filter(|r| r[0] == 0 && r[5] == 0)
    {
        for lane in 0..range[3] {
            assert_eq!(range[1] + lane, original.first + seen);
            let index = ((range[1] + lane) & (original.capacity - 1)) as usize;
            let slot = (range[2] + lane) as usize;
            assert_eq!(
                points[slot * 8..slot * 8 + 8],
                expected[index * 8..index * 8 + 8]
            );
            let n = 3 * path.rows as usize;
            let base = 3 * range[4] as usize + lane as usize * n;
            assert_eq!(history[base..base + n], samples[index * n..index * n + n]);
            seen += 1;
        }
    }
    assert_eq!(seen, original.count);
    assert!(seen > 64);
    let stopped = many.update(&[]);
    assert_eq!(
        (stopped.points, stopped.dispatches, many.groups().count),
        (0, 0, 0)
    );
}

#[test]
fn full_pool_reclaims_lower_priority_and_handles_same_tick_restarts() {
    let (gpu, _) = Gpu::headless().unwrap();
    let limits = Limits {
        instances: 2,
        pages: 1,
        trails: 0,
        lines: 0,
    };
    let mut batch = Batch::new(&gpu, &[particles(600., 0.)], limits).unwrap();
    let a = instance(0, 0, 1);
    let b = instance(1, 0, 1);
    assert_eq!(batch.update(&[a]).points, 10);
    let stats = batch.update(&[b, a]);
    assert_eq!((stats.dropped, stats.running), (1, 1));
    assert!(batch.appearance(0).is_none());
    assert!(batch.appearance(1).is_some());
    assert_eq!(batch.update(&[b]).dispatches, 0);
    assert_eq!(batch.update(&[Instance { serial: 2, ..b }]).dispatches, 1);
    batch.update(&[]);
    assert_eq!(batch.update(&[a]).points, 10);
}

#[test]
fn batched_lightning_matches_the_original() {
    let (gpu, _) = Gpu::headless().unwrap();
    let mut effect = Effect::new("Bolt");
    let [a, b, node] = [Kind::Shape, Kind::Shape, Kind::Lightning]
        .map(|kind| effect.add(kind, kind.name()).unwrap());
    effect.set(b, "x", Value::Number(4.)).unwrap();
    effect.connect((a, "shape"), (node, "start")).unwrap();
    effect.connect((b, "shape"), (node, "end")).unwrap();
    let plan = Arc::new(Plan::new(&effect));
    let mut bolts = Bolts::new(&gpu);
    bolts.prepare(&plan);
    bolts.go(&plan, 6);
    let lines = bolts.lines().next().unwrap();
    let mut batch = Batch::new(
        &gpu,
        &[plan],
        Limits {
            instances: 1,
            pages: 1,
            trails: 0,
            lines: 128,
        },
    )
    .unwrap();
    let stats = batch.update(&[instance(0, 0, 6)]);
    assert_eq!(stats.pieces, lines.count);
    assert!(stats.pieces > 0);
    assert_eq!(
        gpu.read_first(batch.groups().lines, stats.pieces * 8)
            .unwrap(),
        gpu.read_first(&lines.data, lines.count * 8).unwrap()
    );
    let changed = effect.seed ^ 93;
    let control = vfx_spark::Inputs::default().seed(changed);
    let again = batch.advance_with(&[instance(0, 0, 6)], &[control]);
    effect.seed = changed;
    let other = Plan::new(&effect);
    let mut expected = Bolts::new(&gpu);
    expected.prepare(&other);
    expected.go(&other, 6);
    let line = expected.lines().next().unwrap();
    assert_eq!(line.count, again.pieces);
    let actual = gpu
        .read_first(batch.groups().lines, line.count * 8)
        .unwrap();
    assert_eq!(actual, gpu.read_first(&line.data, line.count * 8).unwrap());
    assert_ne!(actual, gpu.read_first(&lines.data, line.count * 8).unwrap());
    let aim = [3., 2., -1.];
    let control = vfx_spark::Inputs::default().aim(aim).unwrap();
    let stats = batch.advance_with(&[instance(0, 0, 6)], &[control]);
    assert_eq!(stats.pieces, lines.count);
    let points = gpu.read_first(batch.groups().lines, 256 * 8).unwrap();
    for (i, expected) in aim.into_iter().enumerate() {
        let end = f32::from_bits(points[255 * 8 + 4 + i]);
        assert!((end - expected).abs() < 0.0001, "end {end}");
    }
}

#[test]
fn waking_reconstructs_birth_numbers_points_and_history() {
    let (gpu, _) = Gpu::headless().unwrap();
    let plan = particles(1217., 0.14);
    let extent = vfx_spark::Extent::of(&plan).unwrap();
    let limits = Limits {
        instances: 1,
        pages: 12,
        trails: 12,
        lines: 0,
    };
    let mut batch = Batch::new(&gpu, &[plan], limits).unwrap();
    let last = 129;
    for step in 1..=last {
        let stats = batch.update(&[instance(0, 0, step)]);
        assert!(!stats.behind);
    }
    let snapshot = |batch: &Batch| {
        let rows = batch.appearance(0).unwrap().rows as usize;
        assert!(rows > 0);
        let groups = batch.groups();
        let ranges = gpu.read_first(groups.ranges, groups.count * 8).unwrap();
        let points = gpu.read(groups.points).unwrap();
        let paths = gpu.read(groups.paths).unwrap();
        let mut result = Vec::new();
        for r in ranges.as_chunks::<8>().0.iter().filter(|r| r[5] == 0) {
            for lane in 0..r[3] {
                let at = (r[2] + lane) as usize * 8;
                let xyz = points[at..at + 3]
                    .iter()
                    .map(|v| f32::from_bits(*v).powi(2))
                    .sum::<f32>();
                assert!(xyz.sqrt() <= extent.radius);
                let path = r[4] as usize * 3 + lane as usize * rows * 3;
                result.push(r[1] + lane);
                result.extend_from_slice(&points[at..at + 8]);
                result.extend_from_slice(&paths[path..path + 3 * rows]);
            }
        }
        assert!(!result.is_empty());
        result
    };
    let expected = snapshot(&batch);
    batch.update(&[]);
    let request = instance(0, 0, last);
    let mut steps = 0;
    loop {
        let stats = batch.advance(&[request]);
        steps += 1;
        assert!(steps <= 12);
        assert_eq!(batch.groups().count, 0);
        if !stats.behind {
            break;
        }
    }
    let all = batch.publish(|_| true);
    assert_eq!(snapshot(&batch), expected);
    let stats = batch.advance(&[request]);
    assert_eq!(stats.dispatches, 0);
    let heads = batch.publish(|range| range.part == 0);
    assert!(heads > 0 && heads < all);
    assert_eq!(snapshot(&batch), expected);
}

#[test]
fn a_fast_point_hits_the_first_slope_even_when_it_ends_above_ground() {
    use vfx_spark::{HeightField, Inputs};
    let (gpu, _) = Gpu::headless().unwrap();
    let grid = HeightField::new(9, 1., |x, _| Some(if x == 4 { 2. } else { 0. })).unwrap();
    let limits = Limits {
        instances: 1,
        pages: 4,
        lines: 0,
        trails: 0,
    };
    let mut batch = Batch::with_ground(&gpu, &[particles(600., 0.)], limits, Some(&grid)).unwrap();
    let turn = [0., 0., 0., 1.];
    let frame = Inputs::default().ground([0.; 3], turn).unwrap();
    batch.update(&[instance(0, 0, 1)]);
    let records = batch.groups();
    let first = gpu.read_first(records.ranges, 8).unwrap()[2] as u64;
    let start: [f32; 8] = [2., 1., 3.5, 0., 240., 0., 0., 0.14];
    gpu.queue
        .write_buffer(records.points, first * 32, bytemuck::bytes_of(&start));
    let moved = frame.source([6., 3., 4.], turn).unwrap();
    let stats = batch.advance_with(&[instance(0, 0, 2)], &[moved]);
    assert_eq!(stats.dispatches, 1);
    batch.publish(|_| true);
    let points = gpu.read(batch.groups().points).unwrap();
    let old = first as usize * 8;
    let x = f32::from_bits(points[old]);
    assert!((x - 3.5).abs() < 0.01, "hit at {x}");
    assert!(f32::from_bits(points[old + 1]) >= 0.99);
    assert!(f32::from_bits(points[old + 4]) <= 0.);
    let new = gpu.read_first(batch.groups().ranges, 8).unwrap();
    assert_eq!(new[3], 20);
    for i in (new[2] + 10)..(new[2] + 20) {
        assert!(f32::from_bits(points[i as usize * 8]) > 5.);
    }
}

#[test]
fn field_and_pose_inputs_reject_invalid_values_before_upload() {
    use vfx_spark::{HeightField, Inputs};
    assert!(HeightField::new(514, 1., |_, _| panic!()).is_none());
    assert!(HeightField::new(2, 1., |_, _| None).is_none());
    assert!(HeightField::new(2, 1., |_, _| Some(f32::NAN)).is_none());
    let controls = Inputs::default();
    assert!(controls.aim([f32::INFINITY; 3]).is_none());
    assert!(controls.source([0.; 3], [0.; 4]).is_none());
    assert!(controls.ground([0.; 3], [0., f32::NAN, 0., 1.]).is_none());
}

#[test]
fn two_seeds_share_a_plan_and_reseeding_replaces_history() {
    let (gpu, _) = Gpu::headless().unwrap();
    let plans = [0, 42].map(|seed| seeded_particles(600., 0., seed));
    let mut pool = Batch::new(
        &gpu,
        &plans,
        Limits {
            instances: 3,
            pages: 3,
            trails: 0,
            lines: 0,
        },
    )
    .unwrap();
    let requests = [instance(0, 0, 1), instance(1, 0, 1), instance(2, 1, 1)];
    for seed in [42, 0] {
        let inputs = [
            vfx_spark::Inputs::default(),
            vfx_spark::Inputs::default().seed(seed),
        ];
        let stats = pool.advance_with(&requests, &inputs);
        assert_eq!(stats.points, 30);
        pool.publish(|_| true);
        let groups = pool.groups();
        let points = gpu.read(groups.points).unwrap();
        let ranges = gpu.read_first(groups.ranges, groups.count * 8).unwrap();
        let data = |slot| {
            let r = ranges
                .as_chunks::<8>()
                .0
                .iter()
                .find(|r| r[0] == slot)
                .unwrap();
            let start = r[2] as usize * 8;
            &points[start..start + 80]
        };
        assert_ne!(data(0), data(2));
        assert_eq!(data(1), data(if seed == 42 { 2 } else { 0 }));
    }
}

#[test]
fn skipped_frames_and_two_views_run_each_step_once() {
    let (gpu, _) = Gpu::headless().unwrap();
    let plans = [particles(1217., 0.14)];
    let limits = Limits {
        instances: 1,
        pages: 12,
        trails: 12,
        lines: 0,
    };
    let mut reference = Batch::new(&gpu, &plans, limits).unwrap();
    let mut staged = Batch::new(&gpu, &plans, limits).unwrap();
    for target in 1..=26 {
        let requests = [instance(0, 0, target)];
        reference.update(&requests);
        staged.stage_with(&requests, &[]);
        if target % 2 == 0 {
            staged.publish(|_| true);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            assert!(staged.record_pending(&mut encoder));
            assert!(!staged.record_pending(&mut encoder));
            gpu.queue.submit([encoder.finish()]);
        }
    }
    let a = reference.groups();
    let b = staged.groups();
    assert_eq!(a.count, b.count);
    for (expected, actual) in [
        (a.points, b.points),
        (a.paths, b.paths),
        (a.ranges, b.ranges),
    ] {
        assert_eq!(gpu.read(expected).unwrap(), gpu.read(actual).unwrap());
    }
    assert_eq!(staged.stage_with(&[], &[]).dispatches, 0);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    assert!(!staged.record_pending(&mut encoder));
}
