use wgpu::{BindGroup, Buffer, BufferBinding, BufferUsages as Usage, ComputePass};

use crate::{Gpu, Kernel, MOST, Shader};

/// Replaces each number of a buffer by the sum of all before it.
pub struct Scan {
    sizes: (Kernel, BindGroup),
    reduce: Kernel,
    scan: Kernel,
    top: (Kernel, BindGroup),
    /// For the lower levels, those of reducing and of the way back.
    levels: Vec<[BindGroup; 2]>,
    groups: Buffer,
}
impl Scan {
    /// For the numbers in `data`, of which the first number of `count` says how many there
    /// are. More than `capacity` are left alone.
    ///
    /// # Panics
    ///
    /// When `capacity` is above [`MOST`].
    #[must_use]
    pub fn new(gpu: &Gpu, data: &Buffer, count: BufferBinding<'_>, capacity: u32) -> Self {
        assert!(capacity <= MOST, "{capacity} numbers are too many");
        let shader = include_str!("shaders/scan_sizes.wgsl");
        let sizes = Shader::new(gpu, "scan sizes", &[shader])
            .kernel("sizes", &[("CAPACITY", f64::from(capacity))]);
        let shader = [
            include_str!("shaders/scan.wgsl"),
            include_str!("shaders/rows.wgsl"),
        ];
        let shader = Shader::new(gpu, "scan", &shader);
        let [reduce, scan, top] = ["reduce", "scan", "top"].map(|e| shader.kernel(e, &[]));

        let counts = gpu.buffer("scan counts", 192, Usage::empty());
        let groups = gpu.buffer("scan groups", 9, Usage::INDIRECT);
        // Each level has one number for 1024 of the one below, down to a single group.
        let mut data = vec![data.clone()];
        let mut len = capacity;
        while len > 1024 {
            len = len.div_ceil(1024);
            data.push(gpu.buffer("scan level", len, Usage::empty()));
        }
        let count_of = |level: usize| BufferBinding {
            buffer: &counts,
            offset: level as u64 * 256,
            size: wgpu::BufferSize::new(4),
        };
        let levels = data.windows(2).enumerate().map(|(i, pair)| {
            [&reduce, &scan].map(|kernel| {
                kernel.bind(&[
                    (0, count_of(i)),
                    (1, pair[0].as_entire_buffer_binding()),
                    (2, pair[1].as_entire_buffer_binding()),
                ])
            })
        });
        let levels = levels.collect();
        let last = data.len() - 1;
        let top_data = top.bind(&[
            (0, count_of(last)),
            (1, data[last].as_entire_buffer_binding()),
        ]);
        let sizes_data = sizes.bind(&[
            (0, count),
            (1, counts.as_entire_buffer_binding()),
            (2, groups.as_entire_buffer_binding()),
        ]);
        Self {
            sizes: (sizes, sizes_data),
            reduce,
            scan,
            top: (top, top_data),
            levels,
            groups,
        }
    }
    /// Adds the work to a pass.
    pub fn run(&self, pass: &mut ComputePass<'_>) {
        self.sizes.0.once(pass, &self.sizes.1);
        for (i, [reduce, _]) in self.levels.iter().enumerate() {
            self.reduce.run(pass, reduce, &self.groups, i as u64 * 12);
        }
        self.top.0.once(pass, &self.top.1);
        for (i, [_, scan]) in self.levels.iter().enumerate().rev() {
            self.scan.run(pass, scan, &self.groups, i as u64 * 12);
        }
    }
}
