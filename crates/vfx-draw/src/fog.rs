use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use vfx_gpu::{Gpu, Kernel, Shader, Volume};

use crate::Eye;

/// Where the light comes from that smoke is seen in.
const SUN: Vec3 = Vec3::new(0.52, 0.74, 0.43);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Look {
    position: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    origin: [f32; 3],
    cell: f32,
    sun: [f32; 4],
    smoke: [[f32; 4]; 64],
    fire: [[f32; 4]; 64],
}

/// Draws smoke and fire into a picture of light, with how much they hide as its opacity.
pub struct Fog {
    light: Kernel,
    fog: wgpu::RenderPipeline,
    rooms: Vec<Room>,
}
/// What drawing one volume needs.
struct Room {
    look: wgpu::Buffer,
    shade: wgpu::Buffer,
    blocks: u32,
}
impl Fog {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let source = include_str!("fog.wgsl");
        let light = Shader::new(gpu, "light in smoke", &[source]).kernel("light", &[]);
        let module = (gpu.device).create_shader_module(wgpu::include_wgsl!("fog.wgsl"));
        let part = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let fog = (gpu.device).create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fog"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("fog_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fog_fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: part,
                        alpha: part,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            light,
            fog,
            rooms: Vec::new(),
        }
    }
    /// Fills the whole of `view`, which has so many pixels.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        size: [u32; 2],
        eye: Eye,
        volumes: &[Volume],
    ) {
        let [position, right, up, forward] = eye.vectors(size);
        for (i, volume) in volumes.iter().enumerate() {
            if self.rooms.get(i).is_none_or(|r| r.blocks != volume.blocks) {
                let none = wgpu::BufferUsages::empty();
                let room = Room {
                    look: gpu.buffer(
                        "look of smoke",
                        size_of::<Look>() as u32 / 4,
                        wgpu::BufferUsages::UNIFORM,
                    ),
                    shade: gpu.buffer("light in smoke", volume.blocks * 64, none),
                    blocks: volume.blocks,
                };
                self.rooms.truncate(i);
                self.rooms.push(room);
            }
            let mut look = Look {
                position,
                right,
                up,
                forward,
                origin: volume.origin,
                cell: volume.cell,
                sun: SUN.normalize().extend(0.).to_array(),
                smoke: [[1.; 4]; 64],
                fire: [[1.; 4]; 64],
            };
            for (to, from) in [
                (&mut look.smoke, &volume.smoke),
                (&mut look.fire, &volume.fire),
            ] {
                for (to, color) in to.iter_mut().zip(from) {
                    *to = *color;
                }
            }
            gpu.queue
                .write_buffer(&self.rooms[i].look, 0, bytemuck::bytes_of(&look));
        }
        // The farthest first, as those before it cover it.
        let middle = |v: &Volume| Vec3::from(v.origin) + 256. * v.cell;
        let mut order: Vec<_> = volumes.iter().zip(&self.rooms).collect();
        let far = |v: &Volume| middle(v).distance_squared(eye.position());
        order.sort_by(|(a, _), (b, _)| far(b).total_cmp(&far(a)));
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            for (volume, room) in &order {
                let data = self.light.bind(&[
                    (0, room.look.as_entire_buffer_binding()),
                    (1, volume.map.as_entire_buffer_binding()),
                    (2, volume.places.as_entire_buffer_binding()),
                    (3, volume.matter.as_entire_buffer_binding()),
                    (4, room.shade.as_entire_buffer_binding()),
                ]);
                let (groups, offset) = &volume.groups;
                self.light.run(&mut pass, &data, groups, *offset);
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fog"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.fog);
        for (volume, room) in &order {
            let buffers = [
                (0, &room.look),
                (1, &volume.map),
                (3, &volume.matter),
                (5, &room.shade),
            ];
            let entries = buffers.map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            });
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("fog"),
                layout: &self.fog.get_bind_group_layout(0),
                entries: &entries,
            });
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
