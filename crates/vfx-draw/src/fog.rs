use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use vfx_gpu::{Gpu, Kernel, Lines, Points, Shader, Volume};
use wgpu::BufferUsages as Usage;

use crate::{Eye, Shown};

/// Where the light comes from if there is no sun in the effect.
const SUN: Vec3 = Vec3::new(0.52, 0.74, 0.43);
/// The most lamps at once, and how many stand for all particles or lines of a light.
const LAMPS: usize = 128;
const PICKED: usize = 24;

/// Something that shines on smoke. It lights nothing else yet.
#[derive(Clone, Debug)]
pub struct Light {
    /// What shines.
    pub shine: Shine,
    /// Linear light. That of a lamp is what arrives one metre away.
    pub color: [f32; 3],
}
/// What shines.
#[derive(Clone, Debug)]
pub enum Shine {
    /// From far away. The direction to it, with length 1.
    Sun(Vec3),
    /// From a place.
    Lamp(Vec3),
    /// All these particles together.
    Points(Points),
    /// All these lines together.
    Lines(Lines),
}

/// The direction to the brightest sun, which gives the shadows, with the light of all.
pub fn sun(lights: &[Light]) -> (Vec3, [f32; 3]) {
    let mut found: Option<(Vec3, [f32; 3], f32)> = None;
    for light in lights {
        let Shine::Sun(way) = light.shine else {
            continue;
        };
        let bright = light.color.iter().sum::<f32>();
        found = Some(match found {
            None => (way, light.color, bright),
            Some((old, color, most)) => {
                let way = if bright > most { way } else { old };
                let color = [0, 1, 2].map(|i| color[i] + light.color[i]);
                (way, color, most.max(bright))
            }
        });
    }
    found.map_or((SUN, [1.; 3]), |(way, color, _)| (way, color))
}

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
    lamps: u32,
    sun_color: [f32; 4],
    sky_color: [f32; 4],
    smoke: [[f32; 4]; 64],
    fire: [[f32; 4]; 64],
}
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Lamp {
    place: [f32; 3],
    gap: f32,
    color: [f32; 3],
    gap_: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Pick {
    color: [f32; 3],
    to: u32,
    count: u32,
    first: u32,
    mask: u32,
    all: u32,
}

/// Draws smoke and fire into a picture of light, with how much they hide as its opacity, and
/// into another one that says at what distance they do.
pub struct Fog {
    look_for: Kernel,
    spread: Kernel,
    light: Kernel,
    from_points: Kernel,
    from_lines: Kernel,
    fog: wgpu::RenderPipeline,
    lamps: wgpu::Buffer,
    picks: Vec<wgpu::Buffer>,
    rooms: Vec<Room>,
}
/// What drawing one volume needs.
struct Room {
    look: wgpu::Buffer,
    shade: wgpu::Buffer,
    found: wgpu::Buffer,
    glow: wgpu::Buffer,
    blocks: u32,
}
impl Fog {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let source = include_str!("fog.wgsl");
        let shader = Shader::new(gpu, "light in smoke", &[source]);
        let [look_for, spread, light] =
            ["look_for", "spread", "light"].map(|e| shader.kernel(e, &[]));
        let shader = Shader::new(gpu, "lamps", &[include_str!("lamps.wgsl")]);
        let [from_points, from_lines] =
            ["from_points", "from_lines"].map(|e| shader.kernel(e, &[]));
        let module = (gpu.device).create_shader_module(wgpu::include_wgsl!("fog.wgsl"));
        let blend = |dst_factor, operation| {
            let part = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor,
                operation,
            };
            Some(wgpu::BlendState {
                color: part,
                alpha: part,
            })
        };
        let target = |blend| {
            Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })
        };
        // Of several volumes the nearest hides, and one over its distance is the largest.
        let targets = [
            target(blend(
                wgpu::BlendFactor::OneMinusSrcAlpha,
                wgpu::BlendOperation::Add,
            )),
            target(blend(wgpu::BlendFactor::One, wgpu::BlendOperation::Max)),
        ];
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
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        let words = (LAMPS * size_of::<Lamp>() / 4) as u32;
        Self {
            look_for,
            spread,
            light,
            from_points,
            from_lines,
            fog,
            lamps: gpu.buffer("lamps", words, Usage::empty()),
            picks: Vec::new(),
            rooms: Vec::new(),
        }
    }
    /// Puts all lamps into one list, those of particles and lines by the graphics card. Gives
    /// how many there are, and the sun with its light.
    fn gather(
        &mut self,
        gpu: &Gpu,
        pass: &mut wgpu::ComputePass<'_>,
        lights: &[Light],
    ) -> (u32, Vec3, [f32; 3]) {
        let mut lamps: Vec<Lamp> = Vec::new();
        let mut used = 0;
        for light in lights {
            let picked = PICKED.min(LAMPS - lamps.len());
            let mut pick = Pick {
                color: light.color,
                to: lamps.len() as u32,
                count: picked as u32,
                first: 0,
                mask: u32::MAX,
                all: 0,
            };
            let (kernel, data) = match &light.shine {
                Shine::Sun(_) => continue,
                Shine::Lamp(place) => {
                    if picked > 0 {
                        lamps.push(Lamp {
                            place: place.to_array(),
                            color: light.color,
                            ..Default::default()
                        });
                    }
                    continue;
                }
                Shine::Points(p) => {
                    (pick.first, pick.mask, pick.all) = (p.first, p.capacity - 1, p.count);
                    (&self.from_points, &p.data)
                }
                Shine::Lines(l) => {
                    pick.all = l.count;
                    (&self.from_lines, &l.data)
                }
            };
            if pick.all == 0 || picked == 0 {
                continue;
            }
            if self.picks.len() == used {
                let words = size_of::<Pick>() as u32 / 4;
                self.picks.push(gpu.buffer("pick", words, Usage::UNIFORM));
            }
            let head = &self.picks[used];
            used += 1;
            gpu.queue.write_buffer(head, 0, bytemuck::bytes_of(&pick));
            let data = kernel.bind(&[
                (0, head.as_entire_buffer_binding()),
                (1, data.as_entire_buffer_binding()),
                (2, self.lamps.as_entire_buffer_binding()),
            ]);
            kernel.once(pass, &data);
            lamps.resize(lamps.len() + picked, Lamp::default());
        }
        gpu.queue
            .write_buffer(&self.lamps, 0, bytemuck::cast_slice(&lamps));
        let (way, color) = sun(lights);
        (lamps.len() as u32, way, color)
    }
    /// What is in the blocks of the first volume, which says where its fire shines.
    pub fn found(&self) -> Option<&wgpu::Buffer> {
        self.rooms.first().map(|r| &r.found)
    }
    /// Finds out how light goes through smoke, for a picture with so many pixels.
    pub fn light(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        eye: Eye,
        shown: Shown<'_>,
    ) {
        let volumes = shown.volumes;
        let (lamps, sun, [r, g, b]) = {
            let mut pass = gpu.compute(encoder, "smoke: lamps");
            self.gather(gpu, &mut pass, shown.lights)
        };
        let [position, right, up, forward] = eye.vectors(size);
        for (i, volume) in volumes.iter().enumerate() {
            if self.rooms.get(i).is_none_or(|r| r.blocks != volume.blocks) {
                let words = size_of::<Look>() as u32 / 4;
                let (blocks, none) = (volume.blocks, Usage::empty());
                let room = Room {
                    look: gpu.buffer("look of smoke", words, Usage::UNIFORM),
                    shade: gpu.buffer("light in smoke", blocks * 64 * 2, none),
                    found: gpu.buffer("what is in blocks", blocks * 4, none),
                    glow: gpu.buffer("glow in blocks", blocks * 4, none),
                    blocks,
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
                sun: sun.to_array(),
                lamps,
                // A little warm, and the sky a little blue.
                sun_color: [r, g * 0.94, b * 0.84, 1.],
                sky_color: [r * 0.16, g * 0.2, b * 0.26, 1.],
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
            encoder.clear_buffer(&self.rooms[i].found, 0, None);
        }
        let whole = wgpu::Buffer::as_entire_buffer_binding;
        {
            let mut pass = gpu.compute(encoder, "smoke: light");
            for (volume, room) in volumes.iter().zip(&self.rooms) {
                let look = (0, whole(&room.look));
                let map = (1, whole(&volume.map));
                let places = (2, whole(&volume.places));
                let matter = (3, whole(&volume.matter));
                let found = (7, whole(&room.found));
                let data = self.look_for.bind(&[
                    look.clone(),
                    map.clone(),
                    places.clone(),
                    matter.clone(),
                    (6, whole(&room.found)),
                ]);
                let (groups, offset) = &volume.groups;
                self.look_for.run(&mut pass, &data, groups, *offset);
                let data = self.spread.bind(&[
                    look.clone(),
                    map.clone(),
                    places.clone(),
                    matter.clone(),
                    found.clone(),
                    (8, whole(&room.glow)),
                    (10, whole(&self.lamps)),
                ]);
                // Not many more than there are blocks, as there are four in each of these.
                self.spread.run(&mut pass, &data, groups, *offset);
                let data = self.light.bind(&[
                    look,
                    map,
                    places,
                    matter,
                    (4, whole(&room.shade)),
                    found,
                    (9, whole(&room.glow)),
                ]);
                self.light.run(&mut pass, &data, groups, *offset);
            }
        }
    }
    /// Fills the whole of `views`: the light, and what is hidden. Smoke ends at what is `solid`.
    pub fn draw(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        views: [&wgpu::TextureView; 2],
        solid: &wgpu::TextureView,
        eye: Eye,
        volumes: &[Volume],
    ) {
        // The farthest first, as those before it cover it.
        let middle = |v: &Volume| Vec3::from(v.origin) + 256. * v.cell;
        let mut order: Vec<_> = volumes.iter().zip(&self.rooms).collect();
        let far = |v: &Volume| middle(v).distance_squared(eye.position());
        order.sort_by(|(a, _), (b, _)| far(b).total_cmp(&far(a)));
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut pass = gpu.draw(encoder, "smoke: draw", views.map(|v| (v, clear)));
        pass.set_pipeline(&self.fog);
        for (volume, room) in &order {
            let buffers = [
                (0, &room.look),
                (1, &volume.map),
                (3, &volume.matter),
                (5, &room.shade),
                (7, &room.found),
            ];
            let entries = buffers
                .iter()
                .map(|(binding, buffer)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: buffer.as_entire_binding(),
                });
            let mut entries: Vec<_> = entries.collect();
            entries.push(wgpu::BindGroupEntry {
                binding: 11,
                resource: wgpu::BindingResource::TextureView(solid),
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
