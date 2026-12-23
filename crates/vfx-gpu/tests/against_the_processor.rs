//! Compares what the graphics card gives with the plain way to do it.
use std::sync::LazyLock;

use vfx_gpu::{Gpu, Scan, Sort};
use wgpu::BufferUsages as Usage;

static GPU: LazyLock<Gpu> = LazyLock::new(|| {
    let (gpu, name) = Gpu::headless().expect("tests need a graphics card or a software driver");
    println!("on {name}");
    gpu
});

/// Around the borders of groups and of levels.
const SIZES: [u32; 10] = [
    0,
    1,
    4,
    1023,
    1024,
    1025,
    40_000,
    1 << 18,
    1 << 20,
    (1 << 20) + 1025,
];

/// Numbers that look random, the same in every run.
fn numbers(len: u32, seed: u32) -> Vec<u32> {
    let mix = |mut x: u32| {
        x = (x ^ (x >> 16)).wrapping_mul(0x045d_9f3b);
        x = (x ^ (x >> 16)).wrapping_mul(0x045d_9f3b);
        x ^ (x >> 16)
    };
    (0..len)
        .map(|i| mix(i.wrapping_add(seed) ^ 0x9e37_79b9))
        .collect()
}
fn submit(work: impl FnOnce(&mut wgpu::ComputePass<'_>)) {
    let mut encoder = GPU.device.create_command_encoder(&Default::default());
    work(&mut encoder.begin_compute_pass(&Default::default()));
    GPU.queue.submit([encoder.finish()]);
}

fn check_scan(len: u32, count: u32, capacity: u32) {
    let data: Vec<u32> = numbers(len, 1).iter().map(|v| v % 100).collect();
    let buffer = GPU.upload("data", &data, Usage::empty());
    let number = GPU.upload("count", &[count], Usage::empty());
    let scan = Scan::new(&GPU, &buffer, number.as_entire_buffer_binding(), capacity);
    submit(|pass| scan.run(pass));
    let mut sum = 0;
    let mut expected = data.clone();
    for v in expected.iter_mut().take(count.min(capacity) as usize) {
        sum += std::mem::replace(v, sum);
    }
    let got = GPU.read(&buffer).unwrap();
    let wrong = got.iter().zip(&expected).position(|(a, b)| a != b);
    assert_eq!(wrong, None, "{len} {count} {capacity}");
}
#[test]
fn sums() {
    for len in SIZES {
        check_scan(len.max(1), len, len);
    }
}
#[test]
fn sums_of_fewer_or_more_than_there_is_room_for() {
    check_scan(50_000, 3_000, 50_000);
    check_scan(50_000, u32::MAX, 20_000);
}

fn check_sort(keys: &[u32], count: u32, capacity: u32, bits: u32) {
    let values: Vec<u32> = (0..keys.len() as u32).collect();
    let buffers = [keys, &values].map(|data| GPU.upload("data", data, Usage::empty()));
    let number = GPU.upload("count", &[count], Usage::empty());
    let count_of = number.as_entire_buffer_binding();
    let sort = Sort::new(&GPU, buffers.each_ref(), count_of, capacity, bits);
    submit(|pass| sort.run(pass));
    let mask = u32::MAX.checked_shr(32 - bits).unwrap_or(0);
    let mut expected: Vec<(u32, u32)> = keys.iter().copied().zip(values).collect();
    let sorted = count.min(capacity) as usize;
    expected[..sorted].sort_by_key(|(key, _)| key & mask);
    let [got_keys, got_values] = buffers.map(|b| GPU.read(&b).unwrap());
    let got = got_keys.into_iter().zip(got_values);
    let wrong = got.zip(&expected).position(|(a, b)| a != *b);
    assert_eq!(wrong, None, "{} {count} {capacity} {bits}", keys.len());
}
#[test]
fn sorting() {
    for len in SIZES {
        check_sort(&numbers(len.max(1), 2), len, len, 32);
    }
}
#[test]
fn equal_keys_keep_their_order() {
    let few: Vec<u32> = numbers(70_000, 3).iter().map(|k| k % 5).collect();
    check_sort(&few, 70_000, 70_000, 8);
    check_sort(&[7; 5_000], 5_000, 5_000, 8);
    check_sort(&[u32::MAX; 1_500], 1_500, 1_500, 32);
}
#[test]
fn only_the_lowest_bits_count() {
    check_sort(&numbers(30_000, 4), 30_000, 30_000, 16);
}
#[test]
fn sorting_fewer_or_more_than_there_is_room_for() {
    let keys = numbers(50_000, 5);
    check_sort(&keys, 3_000, 50_000, 32);
    check_sort(&keys, u32::MAX, 20_000, 32);
}

#[test]
fn work_is_measured_only_when_asked_for() {
    // One of its own, as others may work at the same time.
    let gpu = Gpu::new(GPU.device.clone(), GPU.queue.clone());
    let work = || {
        gpu.next_round();
        gpu.work_for(Some(7));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        drop(gpu.compute(&mut encoder, "first"));
        drop(gpu.compute(&mut encoder, "second"));
        drop(gpu.buffer("thing", 256, Usage::empty()));
        let _span = gpu.span("handing in");
        gpu.queue.submit([encoder.finish()]);
    };
    work();
    assert!(gpu.measured().unwrap().spans.is_empty());
    gpu.clone().measure();
    let can = (gpu.device.features()).contains(wgpu::Features::TIMESTAMP_QUERY);
    for round in 1..3 {
        work();
        let found = gpu.measured().unwrap();
        let names: Vec<_> = found.passes.iter().map(|p| p.name).collect();
        assert_eq!(names, if can { vec!["first", "second"] } else { vec![] });
        assert!(found.passes.iter().all(|p| p.owner == Some(7)));
        assert_eq!((found.spans.len(), found.spans[0].round), (1, round));
        assert_eq!((found.made[0].count, found.made[0].bytes), (1, 1024));
    }
}
