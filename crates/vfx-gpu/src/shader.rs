use crate::Gpu;

/// Compiled WGSL with one or more entry points.
pub struct Shader {
    gpu: Gpu,
    module: wgpu::ShaderModule,
}
impl Shader {
    /// Compiles these pieces as one source.
    ///
    /// # Panics
    ///
    /// When the source is wrong, with the messages of the compiler.
    #[must_use]
    pub fn new(gpu: &Gpu, label: &str, pieces: &[&str]) -> Self {
        // Without this, wgpu stops with an error that does not say what is wrong.
        let errors = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(pieces.concat().into()),
            });
        if let Some(error) = pollster::block_on(errors.pop()) {
            let info = pollster::block_on(module.get_compilation_info());
            panic!("shader {label}: {error}\n{:#?}", info.messages);
        }
        Self {
            gpu: gpu.clone(),
            module,
        }
    }
    /// One entry point, with values for its `override`s.
    #[must_use]
    pub fn kernel(&self, entry: &str, constants: &[(&str, f64)]) -> Kernel {
        let descriptor = wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: None,
            module: &self.module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            cache: None,
        };
        Kernel {
            gpu: self.gpu.clone(),
            pipeline: self.gpu.device.create_compute_pipeline(&descriptor),
        }
    }
}

/// A program for the graphics card, ready to run.
pub struct Kernel {
    gpu: Gpu,
    pipeline: wgpu::ComputePipeline,
}
impl Kernel {
    /// Its data, each with the number of its binding. Only what the entry point uses.
    #[must_use]
    pub fn bind(&self, data: &[(u32, wgpu::BufferBinding<'_>)]) -> wgpu::BindGroup {
        let entries: Vec<_> = data
            .iter()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: wgpu::BindingResource::Buffer(buffer.clone()),
            })
            .collect();
        self.gpu.meter.bound();
        self.gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
    }
    /// Runs one group.
    pub fn once(&self, pass: &mut wgpu::ComputePass<'_>, data: &wgpu::BindGroup) {
        self.times(pass, data, 1);
    }
    /// Runs so many groups.
    pub fn times(&self, pass: &mut wgpu::ComputePass<'_>, data: &wgpu::BindGroup, groups: u32) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, data, &[]);
        pass.dispatch_workgroups(groups, 1, 1);
    }
    /// Runs so many groups next to each other in so many rows.
    pub fn grid(
        &self,
        pass: &mut wgpu::ComputePass<'_>,
        data: &wgpu::BindGroup,
        [groups, rows]: [u32; 2],
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, data, &[]);
        pass.dispatch_workgroups(groups, rows, 1);
    }
    /// Runs as many groups as three numbers in a buffer say.
    pub fn run(
        &self,
        pass: &mut wgpu::ComputePass<'_>,
        data: &wgpu::BindGroup,
        groups: &wgpu::Buffer,
        offset: u64,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, data, &[]);
        pass.dispatch_workgroups_indirect(groups, offset);
    }
}
