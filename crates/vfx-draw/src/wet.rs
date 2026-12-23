use bytemuck::{Pod, Zeroable};
use vfx_gpu::{Gpu, Surface};
use wgpu::BufferUsages as Usage;

use crate::Eye;
use crate::fog::{Light, sun};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Look {
    position: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    origin: [f32; 3],
    cell: f32,
    sun: [f32; 3],
    kind: u32,
    sun_color: [f32; 4],
    sky_color: [f32; 4],
}

/// Draws surfaces of liquids into a picture of light, with how much they hide as its opacity.
pub struct Wet {
    draw: wgpu::RenderPipeline,
    hide: wgpu::RenderPipeline,
    ball: wgpu::RenderPipeline,
    /// For the picture and for what is hidden, which differ in size.
    looks: [Vec<wgpu::Buffer>; 2],
    /// Read where a liquid has no paint.
    clear: wgpu::Buffer,
}
/// What drawing one liquid needs: its surface, and its spray with how much there is.
pub struct Seen {
    surface: wgpu::BindGroup,
    spray: Option<(wgpu::BindGroup, wgpu::Buffer)>,
}
impl Wet {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let module = (gpu.device).create_shader_module(wgpu::include_wgsl!("wet.wgsl"));
        let pipeline = |[vertex, fragment]: [&str; 2], topology, dst_factor, operation| {
            let part = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor,
                operation,
            };
            (gpu.device).create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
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
                        blend: Some(wgpu::BlendState {
                            color: part,
                            alpha: part,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::PrimitiveTopology::{TriangleList, TriangleStrip};
        use wgpu::{BlendFactor, BlendOperation};
        Self {
            draw: pipeline(
                ["wet_vertex", "wet_fragment"],
                TriangleList,
                BlendFactor::OneMinusSrcAlpha,
                BlendOperation::Add,
            ),
            hide: pipeline(
                ["wet_vertex", "wet_hidden"],
                TriangleList,
                BlendFactor::One,
                BlendOperation::Max,
            ),
            ball: pipeline(
                ["ball_vertex", "ball_fragment"],
                TriangleStrip,
                BlendFactor::OneMinusSrcAlpha,
                BlendOperation::Add,
            ),
            looks: [Vec::new(), Vec::new()],
            clear: gpu.buffer("no paint", 1, Usage::empty()),
        }
    }
    /// Uploads how `surfaces` are seen in a picture of so many pixels, and gives what drawing
    /// them needs, the farthest first. `behind` is a picture of what clear ones bend, or nothing
    /// for telling what is behind them.
    pub fn prepare(
        &mut self,
        gpu: &Gpu,
        size: [u32; 2],
        eye: Eye,
        (surfaces, lights): (&[Surface], &[Light]),
        behind: Option<(&wgpu::TextureView, &wgpu::Sampler)>,
    ) -> Vec<Seen> {
        let [position, right, up, forward] = eye.vectors(size);
        let (way, light) = sun(lights);
        // Smoke sends back only a part of what falls on it, and a surface nearly all of it.
        let [r, g, b] = light.map(|v| v * 0.3);
        let looks = &mut self.looks[usize::from(behind.is_none())];
        while looks.len() < surfaces.len() {
            let words = size_of::<Look>() as u32 / 4;
            looks.push(gpu.buffer("look of liquid", words, Usage::UNIFORM));
        }
        let groups = surfaces.iter().zip(looks).map(|(s, buffer)| {
            let look = Look {
                position,
                right,
                up,
                forward,
                origin: s.origin,
                cell: s.cell,
                sun: way.to_array(),
                // Without a picture of what is behind there is a single pixel.
                kind: match (&s.paint, behind) {
                    (Some(_), _) => 1,
                    (None, Some((view, _))) if view.texture().width() > 1 => 2,
                    _ => 0,
                },
                sun_color: [r, g * 0.94, b * 0.84, 1.],
                sky_color: [r * 0.16, g * 0.2, b * 0.26, 1.],
            };
            gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&look));
            let paint = s.paint.as_ref().unwrap_or(&self.clear);
            let bind = |pipeline: &wgpu::RenderPipeline,
                        buffers: &[(u32, &wgpu::Buffer)],
                        others: &[wgpu::BindGroupEntry<'_>]| {
                let entries = buffers
                    .iter()
                    .map(|(binding, buffer)| wgpu::BindGroupEntry {
                        binding: *binding,
                        resource: buffer.as_entire_binding(),
                    });
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("liquid"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries.chain(others.iter().cloned()).collect::<Vec<_>>(),
                })
            };
            let look = (0, &*buffer);
            let (map, skin, shown) = ((1, &s.map), (2, &s.skin), (4, &s.shown));
            let parts = (8, &s.parts);
            let group = if let Some((view, sampler)) = behind {
                let picture = [
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ];
                let buffers = [look, map, skin, (3, paint), shown, parts];
                let balls = [look, (5, &s.spray), (6, &s.count), (7, &s.paints)];
                Seen {
                    surface: bind(&self.draw, &buffers, &picture),
                    spray: Some((bind(&self.ball, &balls, &[]), s.count.clone())),
                }
            } else {
                Seen {
                    surface: bind(&self.hide, &[look, map, skin, shown, parts], &[]),
                    spray: None,
                }
            };
            let middle = glam::Vec3::from(s.origin) + 256. * s.cell;
            (middle.distance_squared(eye.position()), group)
        });
        let mut groups: Vec<_> = groups.collect();
        groups.sort_by(|a, b| b.0.total_cmp(&a.0));
        groups.into_iter().map(|(_, group)| group).collect()
    }
    /// Draws what [`Self::prepare`] gave.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, groups: &[Seen], hides: bool) {
        for group in groups {
            pass.set_pipeline(if hides { &self.hide } else { &self.draw });
            pass.set_bind_group(0, &group.surface, &[]);
            pass.draw(0..3, 0..1);
            if let Some((group, count)) = &group.spray {
                pass.set_pipeline(&self.ball);
                pass.set_bind_group(0, group, &[]);
                pass.draw_indirect(count, Surface::SPRAY);
            }
        }
    }
}
