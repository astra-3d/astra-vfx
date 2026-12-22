use wgpu::{BindGroup, Buffer, BufferBinding, BufferUsages as Usage, ComputePass};

use crate::{Gpu, Kernel, MOST, Scan, Shader};

/// Orders keys from low to high and takes a value along with each. Equal keys keep their
/// order.
pub struct Sort {
    sizes: (Kernel, BindGroup),
    count: Kernel,
    scan: Scan,
    scatter: Kernel,
    rounds: Vec<[BindGroup; 2]>,
    groups: Buffer,
}
impl Sort {
    /// For the first keys and values, as many as the first number of `count` says but no more
    /// than `capacity`. Only the lowest `bits` of the keys count, rounded up to eight: fewer
    /// are faster.
    ///
    /// # Panics
    ///
    /// When `capacity` is above [`MOST`], or `bits` above 32.
    #[must_use]
    pub fn new(
        gpu: &Gpu,
        [keys, values]: [&Buffer; 2],
        count: BufferBinding<'_>,
        capacity: u32,
        bits: u32,
    ) -> Self {
        assert!(capacity <= MOST, "{capacity} keys are too many");
        assert!(bits <= 32, "keys have 32 bits, not {bits}");
        let shader = include_str!("shaders/sort_sizes.wgsl");
        let sizes = Shader::new(gpu, "sort sizes", &[shader])
            .kernel("sizes", &[("CAPACITY", f64::from(capacity))]);
        let shader = [
            include_str!("shaders/sort.wgsl"),
            include_str!("shaders/rows.wgsl"),
        ];
        let shader = Shader::new(gpu, "sort", &shader);
        let [count_digits, scatter] =
            ["count_digits", "scatter"].map(|entry| shader.kernel(entry, &[]));

        let plan = gpu.buffer("sort plan", 65, Usage::empty());
        let groups = gpu.buffer("sort groups", 3, Usage::INDIRECT);
        let cells = capacity.div_ceil(1024) * 16;
        let counters = gpu.buffer("sort counters", cells, Usage::empty());
        let other =
            ["sorted keys", "sorted values"].map(|l| gpu.buffer(l, capacity, Usage::empty()));
        let cell_count = BufferBinding {
            buffer: &plan,
            offset: 256,
            size: wgpu::BufferSize::new(4),
        };
        let scan = Scan::new(gpu, &counters, cell_count, cells);
        // An even number of rounds, so the result ends where the keys were.
        let rounds = (0..bits.div_ceil(8) * 2).map(|round| {
            let shift = gpu.upload("sort shift", &[round * 4, 0, 0, 0], Usage::UNIFORM);
            let here = [keys, values];
            let there = [&other[0], &other[1]];
            let (from, to) = if round % 2 == 0 {
                (here, there)
            } else {
                (there, here)
            };
            let whole = Buffer::as_entire_buffer_binding;
            let counting = count_digits.bind(&[
                (0, whole(&plan)),
                (1, whole(&shift)),
                (2, whole(from[0])),
                (6, whole(&counters)),
            ]);
            let sending = scatter.bind(&[
                (0, whole(&plan)),
                (1, whole(&shift)),
                (2, whole(from[0])),
                (3, whole(from[1])),
                (4, whole(to[0])),
                (5, whole(to[1])),
                (6, whole(&counters)),
            ]);
            [counting, sending]
        });
        let rounds = rounds.collect();
        let sizes_data = sizes.bind(&[
            (0, count),
            (1, plan.as_entire_buffer_binding()),
            (2, groups.as_entire_buffer_binding()),
        ]);
        Self {
            sizes: (sizes, sizes_data),
            count: count_digits,
            scan,
            scatter,
            rounds,
            groups,
        }
    }
    /// Adds the work to a pass.
    pub fn run(&self, pass: &mut ComputePass<'_>) {
        self.sizes.0.once(pass, &self.sizes.1);
        for [counting, sending] in &self.rounds {
            self.count.run(pass, counting, &self.groups, 0);
            self.scan.run(pass);
            self.scatter.run(pass, sending, &self.groups, 0);
        }
    }
}
