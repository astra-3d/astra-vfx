use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::Eye;

/// A thin line between two points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Both ends, in metres.
    pub ends: [Vec3; 2],
    /// Red, green, blue and opacity.
    pub color: [u8; 4],
}

/// What is drawn on.
pub struct Target<'a> {
    /// It has to have the format that the [`Stage`] was made for.
    pub view: &'a wgpu::TextureView,
    /// Width and height in pixels.
    pub size: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    position: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    back: [f32; 4],
    grid: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    from: [f32; 3],
    to: [f32; 3],
    color: [u8; 4],
}

/// The empty stage: a background, a floor with a grid, and lines.
pub struct Stage {
    device: wgpu::Device,
    uniforms: wgpu::Buffer,
    group: wgpu::BindGroup,
    floor: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    lines: wgpu::Buffer,
}
impl Stage {
    /// For pictures of this format, whose colours are written as they are.
    #[must_use]
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("stage.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eye"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4];
        let instances = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        })];
        let pipeline = |[vertex, fragment]: [&str; 2], buffers, topology, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::PrimitiveTopology::{TriangleList, TriangleStrip};
        let floor = pipeline(["floor_vertex", "floor_fragment"], &[], TriangleList, None);
        let over = Some(wgpu::BlendState::ALPHA_BLENDING);
        let line = pipeline(
            ["line_vertex", "line_fragment"],
            &instances,
            TriangleStrip,
            over,
        );
        Self {
            device: device.clone(),
            uniforms,
            group,
            floor,
            line,
            lines: Self::room(device, 1024),
        }
    }
    fn room(device: &wgpu::Device, lines: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lines"),
            size: (lines * size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    /// Whether it was made on this device.
    #[must_use]
    pub fn is_on(&self, device: &wgpu::Device) -> bool {
        self.device == *device
    }
    /// Fills the whole target. `back` and `grid` are the colours of background and floor.
    ///
    /// Call it once for each submission, as the eye and the lines are uploaded with it.
    pub fn draw(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &Target<'_>,
        eye: Eye,
        [back, grid]: [[f32; 3]; 2],
        lines: &[Line],
    ) {
        let [width, height] = target.size.map(|v| v.max(1) as f32);
        let [right, up, forward] = eye.axes();
        let with = |v: Vec3, w: f32| v.extend(w).to_array();
        let uniforms = Uniforms {
            position: with(eye.position(), Eye::SPREAD),
            right: with(right, Eye::SPREAD * width / height),
            up: with(up, height / 2.),
            forward: with(forward, eye.distance),
            back: with(back.into(), 1.),
            grid: with(grid.into(), 1.),
        };
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let instances: Vec<Instance> = lines
            .iter()
            .map(|line| Instance {
                from: line.ends[0].to_array(),
                to: line.ends[1].to_array(),
                color: line.color,
            })
            .collect();
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if self.lines.size() < bytes.len() as u64 {
            self.lines = Self::room(&self.device, lines.len().next_power_of_two());
        }
        queue.write_buffer(&self.lines, 0, bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("stage"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_pipeline(&self.floor);
        pass.draw(0..3, 0..1);
        if !lines.is_empty() {
            pass.set_pipeline(&self.line);
            pass.set_vertex_buffer(0, self.lines.slice(..));
            pass.draw(0..4, 0..lines.len() as u32);
        }
    }
}
