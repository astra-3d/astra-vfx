use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use vfx_gpu::{Gpu, Surface, Volume};
use vfx_plan::Body;
use wgpu::BufferUsages as Usage;

use crate::Eye;
use crate::fog::{Light, sun};
use crate::rock::Rocks;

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
    sun_right: [f32; 4],
    sun_up: [f32; 4],
    sun_middle: [f32; 4],
}

/// The picture that the sun sees, which has only depth, has so many pixels along each side.
const SHADE: u32 = 2048;
/// Samples of each pixel, for smooth edges. All cards have so many.
pub const SAMPLES: u32 = 4;
/// Depth is 0 far away.
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Draws surfaces of liquids into a picture of light, with how much they hide as its opacity.
pub struct Wet {
    draw: wgpu::RenderPipeline,
    hide: wgpu::RenderPipeline,
    ball: wgpu::RenderPipeline,
    foam: wgpu::RenderPipeline,
    shade: wgpu::RenderPipeline,
    catch: wgpu::RenderPipeline,
    /// What the sun sees.
    sunny: wgpu::TextureView,
    /// For the picture and for what is hidden, which differ in size.
    looks: [Vec<wgpu::Buffer>; 2],
    /// Read where a liquid has no paint.
    clear: wgpu::Buffer,
    /// Shapes in the scene, and how they are seen in both pictures.
    rock: [wgpu::RenderPipeline; 2],
    rocks: Option<Rocks>,
    rock_looks: [wgpu::Buffer; 2],
    rock_data: [Option<wgpu::BindGroup>; 2],
}
/// What clear liquid bends: the stage and the light behind it, and how to read them.
#[derive(Clone, Copy)]
pub struct Behind<'a> {
    pub stage: &'a wgpu::TextureView,
    pub light: &'a wgpu::TextureView,
    pub sampler: &'a wgpu::Sampler,
}
/// What drawing one liquid needs.
pub struct Seen {
    is_clear: bool,
    /// Its pieces, and how many there are.
    surface: wgpu::BindGroup,
    call: wgpu::Buffer,
    /// Its spray, the same.
    spray: Option<(wgpu::BindGroup, wgpu::Buffer)>,
    /// Its foam, and how many flecks there can be.
    foam: Option<(wgpu::BindGroup, u32)>,
    /// Its pieces as the sun sees them, and what catches the shadow.
    shadow: Option<[wgpu::BindGroup; 2]>,
}
/// Which liquids are drawn, or all as what hides others.
#[derive(Clone, Copy)]
pub enum Which {
    All,
    Painted,
    Hiding,
}
impl Wet {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let shader = |label, pieces: [&str; 2]| {
            let code = [include_str!("look.wgsl"), pieces[0], pieces[1]].concat();
            (gpu.device).create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(code.into()),
            })
        };
        let wet = shader(
            "liquid",
            [include_str!("bumps.wgsl"), include_str!("wet.wgsl")],
        );
        let catch = shader(
            "shadow of liquid",
            [vfx_plan::BODIES, include_str!("catch.wgsl")],
        );
        let code = concat!(include_str!("bumps.wgsl"), include_str!("rock.wgsl"));
        let rock = shader("rock", [vfx_plan::BODIES, code]);
        use wgpu::PrimitiveTopology::{TriangleList, TriangleStrip};
        use wgpu::{BlendFactor, BlendOperation, CompareFunction as Compare};
        let blend = |dst_factor, operation| {
            let part = wgpu::BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor,
                operation,
            };
            wgpu::BlendState {
                color: part,
                alpha: part,
            }
        };
        let over = Some(blend(BlendFactor::OneMinusSrcAlpha, BlendOperation::Add));
        let most = Some(blend(BlendFactor::One, BlendOperation::Max));
        // Pieces and balls are made of strips, and what covers the whole picture is a triangle.
        let pipeline = |module, vertex, fragment: Option<(&str, _)>, depth: Option<(bool, _)>| {
            let targets = fragment.map(|(_, blend)| {
                [Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })]
            });
            (gpu.device).create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: None,
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: if ["catch_vertex", "rock_vertex"].contains(&vertex) {
                        TriangleList
                    } else {
                        TriangleStrip
                    },
                    // What faces away lies behind something, and in thin sheets it would come
                    // through.
                    cull_mode: (vertex == "wet_vertex").then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: depth.map(|(writes, compare)| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(writes),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: if [
                        "wet_fragment",
                        "ball_fragment",
                        "foam_fragment",
                        "catch_fragment",
                        "rock_fragment",
                    ]
                    .contains(&fragment.map_or("", |(entry, _)| entry))
                    {
                        SAMPLES
                    } else {
                        1
                    },
                    ..Default::default()
                },
                fragment: fragment.zip(targets.as_ref()).map(|((entry, _), targets)| {
                    wgpu::FragmentState {
                        module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets,
                    }
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sunny = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("what the sun sees"),
            size: wgpu::Extent3d {
                width: SHADE,
                height: SHADE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            draw: pipeline(
                &wet,
                "wet_vertex",
                Some(("wet_fragment", None)),
                Some((true, Compare::Greater)),
            ),
            hide: pipeline(&wet, "wet_vertex", Some(("wet_hidden", most)), None),
            ball: pipeline(
                &wet,
                "ball_vertex",
                Some(("ball_fragment", over)),
                Some((false, Compare::Greater)),
            ),
            foam: pipeline(
                &wet,
                "foam_vertex",
                Some(("foam_fragment", over)),
                Some((false, Compare::Greater)),
            ),
            shade: pipeline(&wet, "shade_vertex", None, Some((true, Compare::Greater))),
            catch: pipeline(
                &catch,
                "catch_vertex",
                Some(("catch_fragment", over)),
                Some((false, Compare::Always)),
            ),
            sunny: sunny.create_view(&Default::default()),
            looks: [Vec::new(), Vec::new()],
            clear: gpu.buffer("no paint", 1, Usage::empty()),
            rock: [
                pipeline(
                    &rock,
                    "rock_vertex",
                    Some(("rock_fragment", None)),
                    Some((true, Compare::Greater)),
                ),
                pipeline(&rock, "rock_vertex", Some(("rock_hidden", most)), None),
            ],
            rocks: None,
            rock_looks: [(); 2]
                .map(|()| gpu.buffer("look of rock", size_of::<Look>() as u32 / 4, Usage::UNIFORM)),
            rock_data: [None, None],
        }
    }
    /// Uploads the shapes that are rock, and finds out how lava and fire light them.
    pub fn stand(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        rocks: &[Body],
        surfaces: &[Surface],
        fire: Option<(&Volume, &wgpu::Buffer)>,
    ) {
        self.rock_data = [None, None];
        if rocks.is_empty() {
            self.rocks = None;
            return;
        }
        let room = self.rocks.get_or_insert_with(|| Rocks::new(gpu));
        room.prepare(gpu, encoder, rocks, surfaces, fire);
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
        behind: Option<Behind<'_>>,
    ) -> Vec<Seen> {
        let [position, right, up, forward] = eye.vectors(size);
        let (way, light) = sun(lights);
        // Smoke sends back only a part of what falls on it, and a surface nearly all of it.
        let [r, g, b] = light.map(|v| v * 0.3);
        // The sun sees a ball around the spaces of all liquids.
        let middle = |s: &Surface| Vec3::from(s.origin) + 256. * s.cell;
        let all = surfaces.iter().map(middle).sum::<Vec3>() / surfaces.len().max(1) as f32;
        let wide = surfaces
            .iter()
            .map(|s| middle(s).distance(all) + 256. * 3_f32.sqrt() * s.cell)
            .fold(1e-3, f32::max);
        let sun_right = way.any_orthonormal_vector();
        let sun_up = way.cross(sun_right);
        let picture = usize::from(behind.is_none());
        let seen_as = |[x, y, z]: [f32; 3], cell, kind, solids: u32| Look {
            position,
            right,
            up,
            forward,
            origin: [x, y, z],
            cell,
            sun: way.to_array(),
            kind,
            sun_color: [r, g * 0.94, b * 0.84, 1.],
            sky_color: [r * 0.16, g * 0.2, b * 0.26, 1.],
            sun_right: sun_right.extend(1. / wide).to_array(),
            sun_up: sun_up.extend(solids as f32).to_array(),
            sun_middle: all.extend(0.).to_array(),
        };
        if let Some(rocks) = &self.rocks {
            let cell = surfaces.first().map_or(0.01, |s| s.cell);
            let look = seen_as([0.; 3], cell, 0, 0);
            let buffer = &self.rock_looks[picture];
            gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&look));
            let mut entries = vec![
                (0, buffer.as_entire_binding()),
                (2, rocks.bodies.as_entire_binding()),
                (3, rocks.head.as_entire_binding()),
            ];
            if behind.is_some() {
                entries.extend([
                    (1, wgpu::BindingResource::TextureView(&self.sunny)),
                    (4, rocks.levels[0].as_entire_binding()),
                    (5, rocks.levels[1].as_entire_binding()),
                ]);
            }
            let entries = entries.into_iter();
            let entries =
                entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
            let data = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rock"),
                layout: &self.rock[picture].get_bind_group_layout(0),
                entries: &entries.collect::<Vec<_>>(),
            });
            self.rock_data[picture] = Some(data);
        }
        let looks = &mut self.looks[picture];
        while looks.len() < surfaces.len() {
            let words = size_of::<Look>() as u32 / 4;
            looks.push(gpu.buffer("look of liquid", words, Usage::UNIFORM));
        }
        let groups = surfaces.iter().zip(looks).map(|(s, buffer)| {
            // Without a picture of what is behind there is a single pixel.
            let kind = match (&s.paint, behind) {
                (Some(_), _) if s.molten => 3,
                (Some(_), _) => 1,
                (None, Some(b)) if b.stage.texture().width() > 1 => 2,
                _ => 0,
            };
            let look = seen_as(s.origin, s.cell, kind, s.solids.1);
            gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&look));
            let paint = s.paint.as_ref().unwrap_or(&self.clear);
            let bind = |pipeline: &wgpu::RenderPipeline,
                        buffers: &[(u32, &wgpu::Buffer)],
                        others: &[(u32, wgpu::BindingResource<'_>)]| {
                let buffers = buffers.iter().map(|(i, b)| (*i, b.as_entire_binding()));
                let entries = buffers
                    .chain(others.iter().cloned())
                    .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("liquid"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries.collect::<Vec<_>>(),
                })
            };
            use wgpu::BindingResource::{Sampler, TextureView};
            let look = (0, &*buffer);
            let pieces = [
                look,
                (1, &s.map),
                (4, &s.places),
                (8, &s.pieces),
                (11, &s.corners),
            ];
            let call = s.call.clone();
            let seen = if let Some(behind) = behind {
                let picture = [
                    (9, TextureView(behind.stage)),
                    (10, Sampler(behind.sampler)),
                    (14, TextureView(behind.light)),
                    (13, TextureView(&self.sunny)),
                ];
                let buffers = [
                    &pieces[..],
                    &[(2, &s.skin), (3, paint), (7, &s.paints), (12, &s.slopes)],
                ]
                .concat();
                let balls = [look, (5, &s.spray), (6, &s.count), (7, &s.paints)];
                let foam = s.foam.as_ref().map(|f| {
                    let buffers = [look, (15, &f.data), (16, &f.tints)];
                    let sunny = [(13, TextureView(&self.sunny))];
                    (bind(&self.foam, &buffers, &sunny), f.count)
                });
                let sunny = [(1, TextureView(&self.sunny))];
                Seen {
                    is_clear: s.paint.is_none(),
                    surface: bind(&self.draw, &buffers, &picture),
                    call,
                    spray: Some((bind(&self.ball, &balls, &[]), s.count.clone())),
                    foam,
                    shadow: Some([
                        bind(&self.shade, &pieces, &[]),
                        bind(&self.catch, &[look, (2, &s.solids.0)], &sunny),
                    ]),
                }
            } else {
                Seen {
                    is_clear: s.paint.is_none(),
                    surface: bind(
                        &self.hide,
                        &[&pieces[..], &[(3, paint), (12, &s.slopes)]].concat(),
                        &[],
                    ),
                    call,
                    spray: None,
                    foam: None,
                    shadow: None,
                }
            };
            (middle(s).distance_squared(eye.position()), seen)
        });
        let mut groups: Vec<_> = groups.collect();
        groups.sort_by(|a, b| b.0.total_cmp(&a.0));
        groups.into_iter().map(|(_, group)| group).collect()
    }
    /// Draws what the sun sees, before all else.
    pub fn shine(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, groups: &[Seen]) {
        let depth = Some((&self.sunny, wgpu::StoreOp::Store));
        let mut pass = gpu.draw_deep(encoder, "liquid: shadow", [], depth, None);
        pass.set_pipeline(&self.shade);
        for seen in groups {
            if let Some([shade, _]) = &seen.shadow {
                pass.set_bind_group(0, shade, &[]);
                pass.draw_indirect(&seen.call, 0);
            }
        }
    }
    /// Draws those that [`Self::prepare`] gave of which this is asked.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, groups: &[Seen], which: Which) {
        // One picture has the shadows of all.
        let shadow = groups.first().and_then(|g| g.shadow.as_ref());
        if let Some([_, catch]) = shadow {
            pass.set_pipeline(&self.catch);
            pass.set_bind_group(0, catch, &[]);
            pass.draw(0..3, 0..1);
        }
        let picture = usize::from(matches!(which, Which::Hiding));
        if let Some(data) = &self.rock_data[picture] {
            pass.set_pipeline(&self.rock[picture]);
            pass.set_bind_group(0, data, &[]);
            pass.draw(0..3, 0..1);
        }
        let is_asked = |seen: &&Seen| !matches!(which, Which::Painted) || !seen.is_clear;
        for seen in groups.iter().filter(is_asked) {
            pass.set_pipeline(match which {
                Which::Hiding => &self.hide,
                _ => &self.draw,
            });
            pass.set_bind_group(0, &seen.surface, &[]);
            pass.draw_indirect(&seen.call, 0);
        }
        // Spray after all surfaces, as it does not cover all of a pixel.
        for (group, count) in groups
            .iter()
            .filter(is_asked)
            .filter_map(|g| g.spray.as_ref())
        {
            pass.set_pipeline(&self.ball);
            pass.set_bind_group(0, group, &[]);
            pass.draw_indirect(count, Surface::SPRAY);
        }
        let foams = groups.iter().filter(is_asked);
        for (group, count) in foams.filter_map(|g| g.foam.as_ref()) {
            pass.set_pipeline(&self.foam);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, 0..*count);
        }
    }
}
