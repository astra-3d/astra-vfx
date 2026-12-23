use bytemuck::{Pod, Zeroable};
use vfx_gpu::{Gpu, Lines, Points, Surface, Volume};

use crate::fog::{Fog, Light};
use crate::wet::{Behind, DEPTH, SAMPLES, Wet, Which};
use crate::{Eye, Stage, Target};

const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// How often the picture is halved to spread light.
const HALVES: usize = 6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Look {
    position: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    size: f32,
    trail: f32,
    first: u32,
    mask: u32,
    variety: f32,
    moment: u32,
    rows: u32,
    newest: u32,
    since: f32,
    apart: f32,
    is_behind: u32,
    gap: u32,
    colors: [[f32; 4]; 64],
}

/// What solvers gave, to be drawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown<'a> {
    /// Particles.
    pub points: &'a [Points],
    /// Lightning and other lines.
    pub lines: &'a [Lines],
    /// Smoke and fire.
    pub volumes: &'a [Volume],
    /// Liquids.
    pub surfaces: &'a [Surface],
    /// What shines on smoke.
    pub lights: &'a [Light],
    /// What was drawn on the target before. Clear liquid bends it, and does not without.
    pub stage: Option<&'a Stage>,
}

/// Draws particles and lines that shine, smoke and fire, on top of what is there.
pub struct Glow {
    gpu: Gpu,
    streak: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    path: wgpu::RenderPipeline,
    smaller: wgpu::RenderPipeline,
    larger: wgpu::RenderPipeline,
    develop: wgpu::RenderPipeline,
    /// Liquid with smooth edges.
    edges: wgpu::RenderPipeline,
    /// Smoke before liquid, and behind it.
    smoke: [wgpu::RenderPipeline; 2],
    /// Only made once there is smoke, as few effects need it.
    fog: Option<Fog>,
    /// The same for liquids.
    wet: Option<Wet>,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    looks: Vec<wgpu::Buffer>,
    pictures: Option<Pictures>,
}
/// Everything that depends on the size of the picture.
struct Pictures {
    size: [u32; 2],
    /// The light itself, then smaller and smaller ones.
    views: Vec<wgpu::TextureView>,
    /// Reading each of them, to make the next smaller or the next larger one.
    down: Vec<wgpu::BindGroup>,
    up: Vec<wgpu::BindGroup>,
    develop: wgpu::BindGroup,
    /// Smoke at half the size, and reading it.
    fog: (wgpu::TextureView, wgpu::BindGroup),
    /// Where smoke hides what is behind it.
    hidden: wgpu::TextureView,
    /// The stage alone, and the light behind clear liquid. Only made once there is some.
    behind: Option<[wgpu::TextureView; 2]>,
    /// How near liquid is, at half the size.
    near: wgpu::TextureView,
    /// All samples of the light and of the depth of liquid, then the mean of its light.
    samples: Option<[wgpu::TextureView; 3]>,
    /// One pixel, which is never drawn on.
    nothing: wgpu::TextureView,
}

impl Glow {
    /// For pictures of this format, whose colours are written as they are.
    #[must_use]
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glow"),
            source: wgpu::ShaderSource::Wgsl(
                [vfx_gpu::WEIGHT, include_str!("glow.wgsl")].concat().into(),
            ),
        });
        let pipeline = |[vertex, fragment]: [&str; 2], topology, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::PrimitiveTopology::{TriangleList, TriangleStrip};
        let part = |dst_factor| wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = |dst_factor| {
            Some(wgpu::BlendState {
                color: part(dst_factor),
                alpha: part(dst_factor),
            })
        };
        let add = blend(wgpu::BlendFactor::One);
        let over = blend(wgpu::BlendFactor::OneMinusSrcAlpha);
        let whole = |fragment, format, blend| {
            pipeline(["whole_vertex", fragment], TriangleList, format, blend)
        };
        Self {
            gpu: gpu.clone(),
            streak: pipeline(
                ["streak_vertex", "streak_fragment"],
                TriangleStrip,
                LIGHT,
                add,
            ),
            line: pipeline(["line_vertex", "line_fragment"], TriangleStrip, LIGHT, add),
            path: pipeline(["path_vertex", "path_fragment"], TriangleStrip, LIGHT, add),
            smaller: whole("smaller", LIGHT, None),
            larger: whole("larger", LIGHT, add),
            develop: whole("develop", format, over),
            edges: whole("edges", LIGHT, None),
            smoke: ["smoke_before", "smoke_behind"].map(|entry| whole(entry, LIGHT, over)),
            fog: None,
            wet: None,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("glow"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            format,
            looks: Vec::new(),
            pictures: None,
        }
    }

    /// A picture whose sides are halved so often.
    fn picture(
        &self,
        size: [u32; 2],
        halved: usize,
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        self.sampled(size.map(|v| (v >> halved).max(1)), format, 1)
    }
    /// One with so many samples for each pixel. With several it can only be drawn on.
    fn sampled(
        &self,
        [width, height]: [u32; 2],
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> wgpu::TextureView {
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("light"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: if samples == 1 {
                drawn | wgpu::TextureUsages::TEXTURE_BINDING
            } else {
                // Cards that draw tile by tile need no memory for it.
                drawn | wgpu::TextureUsages::TRANSIENT_ATTACHMENT
            },
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        texture.create_view(&Default::default())
    }
    fn pictures(&self, size: [u32; 2]) -> Pictures {
        let picture = |i: usize| self.picture(size, i, LIGHT);
        let views: Vec<_> = (0..=HALVES).map(picture).collect();
        let bind = |pipeline: &wgpu::RenderPipeline, views: &[(u32, &wgpu::TextureView)]| {
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&self.sampler),
            }];
            entries.extend(views.iter().map(|(binding, view)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: wgpu::BindingResource::TextureView(view),
            }));
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("light"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries,
                })
        };
        let fog = picture(1);
        let fog_data = bind(&self.larger, &[(0, &fog)]);
        let down = views[..HALVES].iter();
        let up = views[1..].iter();
        Pictures {
            size,
            down: down.map(|v| bind(&self.smaller, &[(0, v)])).collect(),
            up: up.map(|v| bind(&self.larger, &[(0, v)])).collect(),
            develop: bind(&self.develop, &[(0, &views[0]), (1, &views[1])]),
            views,
            fog: (fog, fog_data),
            hidden: picture(1),
            behind: None,
            near: picture(1),
            samples: None,
            nothing: picture(31),
        }
    }

    /// Adds results of solvers to the target.
    ///
    /// Call it once for each submission, as the eye is uploaded with it.
    pub fn draw(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &Target<'_>,
        eye: Eye,
        shown: Shown<'_>,
    ) {
        let Shown {
            points,
            lines,
            volumes,
            surfaces,
            lights,
            stage,
        } = shown;
        let is_dark = points.iter().all(|p| p.count == 0) && lines.iter().all(|l| l.count == 0);
        if is_dark && volumes.is_empty() && surfaces.is_empty() {
            return;
        }
        let size = target.size.map(|v| v.max(1));
        if self.pictures.as_ref().is_none_or(|p| p.size != size) {
            self.pictures = Some(self.pictures(size));
        }
        if !surfaces.is_empty() && self.pictures.as_ref().is_some_and(|p| p.samples.is_none()) {
            let [light, depth] = [LIGHT, DEPTH].map(|f| self.sampled(size, f, SAMPLES));
            let samples = [light, depth, self.picture(size, 0, LIGHT)];
            if let Some(p) = &mut self.pictures {
                p.samples = Some(samples);
            }
        }
        // Clear liquid shows it bent, and a picture cannot be read while it is drawn on.
        let stage = stage.filter(|_| surfaces.iter().any(|s| s.paint.is_none()));
        if let Some(stage) = stage {
            if self.pictures.as_ref().is_some_and(|p| p.behind.is_none()) {
                let pictures = [self.format, LIGHT].map(|f| self.picture(size, 0, f));
                if let Some(p) = &mut self.pictures {
                    p.behind = Some(pictures);
                }
            }
            if let Some([view, _]) = self.pictures.as_ref().and_then(|p| p.behind.as_ref()) {
                stage.record(encoder, view);
            }
        }
        let Some(pictures) = &self.pictures else {
            return;
        };
        if !volumes.is_empty() {
            let fog = self.fog.get_or_insert_with(|| Fog::new(&self.gpu, LIGHT));
            let half = size.map(|v| (v / 2).max(1));
            fog.draw(
                &self.gpu,
                encoder,
                [&pictures.fog.0, &pictures.hidden],
                half,
                eye,
                shown,
            );
        }
        let mut wet = Vec::new();
        let is_mixed = !surfaces.is_empty() && !(is_dark && volumes.is_empty());
        // Clear liquid is drawn after all that it bends, if there is anything but the stage.
        let is_painted = surfaces.iter().any(|s| s.paint.is_some());
        let behind = stage.and(pictures.behind.as_ref());
        let bent = behind.filter(|_| is_painted || is_mixed);
        let bent = bent.map(|[_, light]| light);
        if !surfaces.is_empty() {
            let liquid = self.wet.get_or_insert_with(|| Wet::new(&self.gpu, LIGHT));
            let behind = Behind {
                stage: behind.map_or(&pictures.nothing, |[stage, _]| stage),
                light: bent.unwrap_or(&pictures.nothing),
                sampler: &self.sampler,
            };
            wet = liquid.prepare(&self.gpu, size, eye, (surfaces, lights), Some(behind));
            liquid.shine(&self.gpu, encoder, &wet);
            if is_mixed {
                let half = size.map(|v| (v / 2).max(1));
                let groups = liquid.prepare(&self.gpu, half, eye, (surfaces, lights), None);
                let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
                let views = [(&pictures.near, clear)];
                let mut pass = self.gpu.draw(encoder, "liquid: what it hides", views);
                liquid.draw(&mut pass, &groups, Which::Hiding);
            }
        }
        // Without smoke or liquid nothing is hidden, and an empty picture says so.
        let or_nothing = |is_there, view| if is_there { view } else { &pictures.nothing };
        let hidden = or_nothing(!volumes.is_empty(), &pictures.hidden);
        let near = or_nothing(is_mixed, &pictures.near);
        // Once for what is before liquid, and once more for what clear liquid bends.
        let many = points.len() + lines.len();
        while self.looks.len() < many * 2 {
            self.looks
                .push(self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("look of particles"),
                    size: size_of::<Look>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        let [position, right, up, forward] = eye.vectors(size);
        let look = Look {
            position,
            right,
            up,
            forward,
            size: 0.,
            trail: 0.,
            first: 0,
            mask: 0,
            variety: 0.,
            moment: 0,
            rows: 0,
            newest: 0,
            since: 0.,
            apart: 0.,
            is_behind: 0,
            gap: 0,
            colors: [[1.; 4]; 64],
        };
        let bind = |pipeline: &wgpu::RenderPipeline, buffers: &[(u32, &wgpu::Buffer)]| {
            let hiding = [(4, hidden), (6, near)].map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
            let entries = buffers.iter().map(|(binding, b)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: b.as_entire_binding(),
            });
            let entries: Vec<_> = entries.chain(hiding).collect();
            let device = &self.gpu.device;
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("what shines"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        let shining = |is_behind: bool| {
            let looks = &self.looks[if is_behind { many } else { 0 }..];
            let points_ = points.iter().map(|p| {
                let look = Look {
                    size: p.size,
                    trail: p.trail,
                    first: p.first,
                    mask: p.capacity - 1,
                    variety: p.variety,
                    moment: p.moment,
                    rows: p.path.as_ref().map_or(0, |p| p.rows),
                    newest: p.path.as_ref().map_or(0, |p| p.newest),
                    since: p.path.as_ref().map_or(0., |p| p.since),
                    apart: p.path.as_ref().map_or(0., |p| p.apart),
                    ..look
                };
                (&self.streak, 1, &p.data, p.count, &p.colors, look)
            });
            let lines = lines.iter();
            let lines = lines.map(|l| (&self.line, 3, &l.data, l.count, &l.colors, look));
            let all = points_.chain(lines).zip(looks);
            let all = all.filter(|((_, _, _, count, ..), _)| *count > 0);
            let mut groups: Vec<_> = all
                .map(
                    |((pipeline, binding, data, count, colors, mut look), buffer)| {
                        for (to, color) in look.colors.iter_mut().zip(colors) {
                            *to = *color;
                        }
                        look.is_behind = is_behind.into();
                        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&look));
                        let group = bind(pipeline, &[(0, buffer), (binding, data)]);
                        (pipeline, group, count)
                    },
                )
                .collect();
            // Trails that bend, a piece for each two places.
            for (p, look) in points.iter().zip(looks) {
                if let Some(path) = p.path.as_ref().filter(|_| p.count > 0) {
                    let buffers = [(0, look), (1, &p.data), (5, &path.data)];
                    let group = bind(&self.path, &buffers);
                    groups.push((&self.path, group, p.count * (path.rows - 1)));
                }
            }
            groups
        };
        let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        {
            // Where there is both smoke and liquid, it has to be said which is before the other.
            let smoke = |pass: &mut wgpu::RenderPass<'_>, is_behind: bool| {
                if volumes.is_empty() {
                    return;
                }
                let pipeline = &self.smoke[usize::from(is_behind)];
                let entries = [(0, &pictures.fog.0), (4, hidden), (6, near)];
                let entries = entries.map(|(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                });
                let group = (self.gpu.device).create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("smoke and liquid"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            };
            let shine = |pass: &mut wgpu::RenderPass<'_>, is_behind| {
                for (pipeline, group, count) in &shining(is_behind) {
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(0..4, 0..*count);
                }
            };
            let samples = pictures.samples.as_ref();
            let depth = samples.map(|[_, d, _]| (d, wgpu::StoreOp::Discard));
            let mean = samples.map(|[_, _, mean]| mean);
            let samples = samples.map(|[light, ..]| light);
            let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
            if let Some((view, liquid)) = bent.zip(self.wet.as_ref()) {
                if is_painted {
                    let views = [(view, clear)];
                    let mut pass =
                        self.gpu
                            .draw_deep(encoder, "liquid: behind", views, depth, samples);
                    liquid.draw(&mut pass, &wet, Which::Painted);
                }
                if is_mixed {
                    let load = if is_painted {
                        wgpu::LoadOp::Load
                    } else {
                        clear
                    };
                    let views = [(view, load)];
                    let mut pass = self.gpu.draw(encoder, "liquid: behind", views);
                    smoke(&mut pass, true);
                    shine(&mut pass, true);
                }
            }
            let mean = mean.filter(|_| !wet.is_empty());
            if let Some((view, liquid)) = mean.zip(self.wet.as_ref()) {
                let views = [(view, clear)];
                let mut pass = self
                    .gpu
                    .draw_deep(encoder, "liquid: draw", views, depth, samples);
                liquid.draw(&mut pass, &wet, Which::All);
            }
            // How opaque the light is, only smoke and liquid say.
            let views = [(&pictures.views[0], clear)];
            let mut pass = self.gpu.draw(encoder, "sparks and lines", views);
            if let Some(view) = mean {
                let group = (self.gpu.device).create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("edges of liquid"),
                    layout: &self.edges.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    }],
                });
                pass.set_pipeline(&self.edges);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
            if is_mixed {
                smoke(&mut pass, false);
            } else if !volumes.is_empty() {
                pass.set_pipeline(&self.larger);
                pass.set_bind_group(0, &pictures.fog.1, &[]);
                pass.draw(0..3, 0..1);
            }
            shine(&mut pass, false);
        }
        let mut whole = |name, view, load, pipeline, group| {
            let mut pass = self.gpu.draw(encoder, name, [(view, load)]);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        };
        for (group, view) in pictures.down.iter().zip(&pictures.views[1..]) {
            whole("halo", view, black, &self.smaller, group);
        }
        // Back up to half the size, which is where the halo is read.
        for i in (1..HALVES).rev() {
            let view = &pictures.views[i];
            whole(
                "halo",
                view,
                wgpu::LoadOp::Load,
                &self.larger,
                &pictures.up[i],
            );
        }
        let load = wgpu::LoadOp::Load;
        whole(
            "develop",
            target.view,
            load,
            &self.develop,
            &pictures.develop,
        );
    }
}
