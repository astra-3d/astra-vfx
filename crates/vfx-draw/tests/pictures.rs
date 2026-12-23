//! Draws small pictures and looks at their pixels.
use vfx_draw::{Eye, Glow, Light, Line, Shine, Shown, Stage, Target, Vec3};
use vfx_gpu::{Foam, Gpu, Lines, Points, Surface, Volume};
use vfx_plan::{Body, Form, PackedBody, Quat};

/// One for all tests: some drivers do not survive that many are opened and closed at once.
fn card() -> &'static Gpu {
    static CARD: std::sync::OnceLock<Gpu> = std::sync::OnceLock::new();
    CARD.get_or_init(|| {
        let card = Gpu::headless();
        card.expect("tests need a graphics card or a software driver")
            .0
    })
}

/// A multiple of 64, so rows have no gaps when they are copied.
const SIDE: u32 = 128;

/// With one particle of white light for each of these: place, age, speed and life.
fn picture(eye: Eye, lines: &[Line], sparks: &[[f32; 8]]) -> Vec<[u8; 4]> {
    shining(eye, lines, sparks, &[])
}
/// And with white pieces of lines: one end, the width, the other end, and how they glow.
fn shining(eye: Eye, lines: &[Line], sparks: &[[f32; 8]], pieces: &[[f32; 8]]) -> Vec<[u8; 4]> {
    all(eye, lines, sparks, pieces, None, &[])
}
/// A ball of liquid with a radius of 3 m in the middle, red or clear, before these lines.
fn liquid(eye: Eye, lines: &[Line], is_painted: bool, light: Light) -> Vec<[u8; 4]> {
    liquid_and(eye, lines, is_painted, light, &[], None, None)
}
/// And with these sparks, with smoke, and with a shape in its way.
fn liquid_and(
    eye: Eye,
    lines: &[Line],
    is_painted: bool,
    light: Light,
    sparks: &[[f32; 8]],
    fog: Option<[f32; 2]>,
    solid: Option<Body>,
) -> Vec<[u8; 4]> {
    liquid_with_foam(eye, lines, is_painted, light, (sparks, fog, solid), None)
}
/// And with one fleck of foam: its place, age, speed and life.
fn liquid_with_foam(
    eye: Eye,
    lines: &[Line],
    is_painted: bool,
    light: Light,
    (sparks, fog, solid): (&[[f32; 8]], Option<[f32; 2]>, Option<Body>),
    fleck: Option<[f32; 8]>,
) -> Vec<[u8; 4]> {
    let gpu = card();
    let none = wgpu::BufferUsages::empty();
    let half = |v: f32| u32::from(half_bits(v));
    let mut map = vec![0; 64 * 64 * 64];
    let place = 32 + 64 * (32 + 64 * 32);
    map[place] = 1;
    let far = |c: Vec3| (c - 3.5).length() - 3.;
    let cell = |i: u32| Vec3::from([i % 8, i / 8 % 8, i / 64].map(|v| v as f32));
    let skin = (0..512).map(|i| half(far(cell(i)).min(1.5)));
    // Corners in the middle between cells, which is near enough, and pieces between them.
    let mut slopes = Vec::new();
    let mut pieces = Vec::new();
    for i in 0..512 {
        let c = cell(i);
        let n = c - 3.;
        let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-6);
        let flat = if n.z >= 0. {
            [n.x, n.y]
        } else {
            [
                (1. - n.y.abs()) * n.x.signum(),
                (1. - n.x.abs()) * n.y.signum(),
            ]
        };
        let [x, y] = flat.map(|v| u32::from((v * 32767.) as i16 as u16));
        slopes.push(x | (y << 16));
        for k in 0..3 {
            let mut next = c;
            next[k as usize] += 1.;
            let (a, b) = (far(c) < 0., far(next) < 0.);
            if next[k as usize] < 8. && a != b {
                pieces.push(i | (k << 24) | (u32::from(!a) << 26));
            }
        }
    }
    let call = [4, pieces.len() as u32, 0, 0, 0];
    let red = is_painted.then(|| gpu.upload("paint", &[0xff00_00ff; 512], none));
    let surface = Surface {
        map: gpu.upload("map", &map, none),
        places: gpu.upload("places", &[place as u32], none),
        skin: gpu.upload("skin", &skin.collect::<Vec<_>>(), none),
        corners: gpu.upload("corners", &[512 | (512 << 10) | (512 << 20); 512], none),
        slopes: gpu.upload("slopes", &slopes, none),
        pieces: gpu.upload("pieces", &pieces, none),
        call: gpu.upload("call", &call, wgpu::BufferUsages::INDIRECT),
        solids: solid.map_or_else(
            || (gpu.buffer("solids", 64, none), 0),
            |b| {
                let packed = [PackedBody::new(&b)];
                (gpu.upload("solids", bytemuck::cast_slice(&packed), none), 1)
            },
        ),
        foam: fleck.map(|f| Foam {
            data: gpu.upload("foam", &f.map(f32::to_bits), none),
            tints: gpu.upload("tints", &[0xff00_00ff], none),
            count: 1,
        }),
        spray: gpu.buffer("spray", 5, none),
        count: gpu.buffer("count", 11, wgpu::BufferUsages::INDIRECT),
        paints: gpu.buffer("paints", 256, wgpu::BufferUsages::UNIFORM),
        molten: false,
        paint: red,
        cell: 1.,
        origin: [-260.; 3],
    };
    draw(eye, lines, sparks, &[], fog, &[light], &[surface])
}
/// And with a block of 8 × 8 × 8 m around the middle, evenly full of smoke and flame, and with
/// lights that shine on it.
fn all(
    eye: Eye,
    lines: &[Line],
    sparks: &[[f32; 8]],
    pieces: &[[f32; 8]],
    fog: Option<[f32; 2]>,
    lights: &[Light],
) -> Vec<[u8; 4]> {
    draw(eye, lines, sparks, pieces, fog, lights, &[])
}
fn draw(
    eye: Eye,
    lines: &[Line],
    sparks: &[[f32; 8]],
    pieces: &[[f32; 8]],
    fog: Option<[f32; 2]>,
    lights: &[Light],
    surfaces: &[Surface],
) -> Vec<[u8; 4]> {
    let gpu = card();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let size = wgpu::Extent3d {
        width: SIDE,
        height: SIDE,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let target = Target {
        view: &texture.create_view(&Default::default()),
        size: [SIDE; 2],
    };
    let colors = [[0., 0., 1.], [1.; 3]];
    let mut stage = Stage::new(gpu, format);
    stage.draw(&gpu.queue, &mut encoder, &target, eye, colors, lines);
    let none = wgpu::BufferUsages::empty();
    let bits = |rows: &[[f32; 8]]| -> Vec<u32> {
        rows.as_flattened().iter().map(|v| v.to_bits()).collect()
    };
    let points = (!sparks.is_empty()).then(|| Points {
        data: gpu.upload("sparks", &bits(sparks), none),
        capacity: sparks.len() as u32,
        first: 0,
        count: sparks.len() as u32,
        size: 0.1,
        variety: 0.,
        moment: 0,
        trail: 0.5,
        colors: vec![[1.; 4]; 64],
        path: None,
    });
    let lines = (!pieces.is_empty()).then(|| Lines {
        data: gpu.upload("lines", &bits(pieces), none),
        count: pieces.len() as u32,
        colors: vec![[1.; 4]; 64],
    });
    let volume = fog.map(|[smoke, flame]| {
        let mut map = vec![0; 64 * 64 * 64];
        let place = 32 + 64 * (32 + 64 * 32);
        map[place] = 1;
        let half = |v: f32| u32::from(half_bits(v));
        // Flames are as hot as they are thick here.
        let cell = [half(smoke) | half(flame * 2.) << 16, half(flame) << 16];
        let groups = gpu.upload("groups", &[1; 3], wgpu::BufferUsages::INDIRECT);
        Volume {
            map: gpu.upload("map", &map, none),
            places: gpu.upload("places", &[place as u32], none),
            matter: gpu.upload("matter", &cell.repeat(512), none),
            flow: gpu.buffer("flow", 1024, none),
            groups: (groups, 0),
            blocks: 1,
            cell: 1.,
            origin: [-260.; 3],
            smoke: vec![[0.5, 0.5, 0.5, 1.]; 64],
            fire: vec![[0.02, 0.006, 0., 1.]; 64],
        }
    });
    let shown = Shown {
        surfaces,
        stage: Some(&stage),
        points: points.as_slice(),
        lines: lines.as_slice(),
        volumes: volume.as_slice(),
        lights,
        rocks: &[],
    };
    let mut glow = Glow::new(gpu, format);
    glow.draw(&gpu.queue, &mut encoder, &target, eye, shown);
    let pixels = gpu.buffer("pixels", SIDE * SIDE, wgpu::BufferUsages::empty());
    let copy = wgpu::TexelCopyBufferInfo {
        buffer: &pixels,
        layout: wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIDE * 4),
            rows_per_image: None,
        },
    };
    encoder.copy_texture_to_buffer(texture.as_image_copy(), copy, size);
    gpu.queue.submit([encoder.finish()]);
    let pixels = gpu.read(&pixels).unwrap();
    pixels.into_iter().map(u32::to_le_bytes).collect()
}

#[test]
fn lines_are_where_the_eye_says() {
    let eye = Eye::framing([Vec3::splat(4.), Vec3::splat(6.)]);
    let ends = [Vec3::new(4., 5., 5.), Vec3::new(6., 5.5, 5.)];
    // The second one starts far behind the eye.
    let behind = eye.position() - eye.axes()[2] * 50. + Vec3::Y;
    let [red, green] = [[255, 0, 0, 255], [0, 255, 0, 255]];
    let through = [behind, eye.target];
    let lines = [
        Line { ends, color: red },
        Line {
            ends: through,
            color: green,
        },
    ];
    let pixels = picture(eye, &lines, &[]);
    let at = |p: Vec3| {
        let [x, y] = eye.project(p, 1.).unwrap().map(|v| f64::from(v) * 64.);
        pixels[(64. - y) as usize * SIDE as usize + (64. + x) as usize]
    };
    for share in [0.1, 0.3, 0.8] {
        let [r, g, _, a] = at(ends[0].lerp(ends[1], share));
        assert!(r > 120 && g < 200 && a == 255, "{share}: {r} {g} {a}");
    }
    let green = pixels.iter().filter(|p| p[1] > 200 && p[0] < 50).count();
    assert!(
        green > 20,
        "a line through the eye is cut, not lost: {green}"
    );
}

#[test]
fn the_floor_ends_at_the_horizon() {
    let eye = Eye {
        yaw: 0.3,
        pitch: 0.1,
        distance: 5.,
        target: Vec3::Y,
    };
    let pixels = picture(eye, &[], &[]);
    let (above, below) = pixels.split_at(pixels.len() * 30 / 100);
    assert!(above.iter().all(|p| *p == [0, 0, 255, 255]));
    let grid = below.iter().filter(|p| p[0] > 60).count();
    assert!(grid > 200 && grid < below.len() / 2, "{grid}");
}

#[test]
fn particles_shine_where_they_are_and_leave_a_trail() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 4.,
        target: Vec3::Y * 50.,
    };
    let alive = [0., 50., 0., 1., 2., 0., 0., 2.];
    let dead = [0., 51., 0., 2., 0., 0., 0., 2.];
    let pixels = picture(eye, &[], &[alive, dead]);
    let at = |x: f32, y: f32| {
        let [x, y] = eye.project(Vec3::new(x, y, 0.), 1.).unwrap();
        pixels[(64. - y * 64.) as usize * SIDE as usize + (64. + x * 64.) as usize]
    };
    assert!(at(0., 50.)[0] > 230, "{:?}", at(0., 50.));
    // It flies to the right, so its trail of a metre lies at the left.
    let (left, right) = (at(-0.4, 50.)[0], at(0.4, 50.)[0]);
    assert!(left > 100 && right < left / 2, "{left} {right}");
    assert!(at(0., 51.)[0] < 60, "{:?}", at(0., 51.));
}

/// Where pieces meet there is neither a knot nor a gap.
#[test]
fn a_line_looks_the_same_in_one_piece_and_in_many() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 4.,
        target: Vec3::Y * 50.,
    };
    // One and a tenth as floats of 16 bits.
    let glow = f32::from_bits(0x2e66_3c00);
    let line = |parts: u8| {
        let x = |i: u8| f32::from(i) / f32::from(parts) * 2. - 1.;
        let pieces = (0..parts).map(|i| [x(i), 50., 0., 0.1, x(i + 1), 50., 0., glow]);
        shining(eye, &[], &[], &pieces.collect::<Vec<_>>())
    };
    let (one, many) = (line(1), line(16));
    assert!(one.iter().any(|p| p[0] > 120));
    let off = one.iter().zip(&many).map(|(a, b)| a[0].abs_diff(b[0]));
    assert!(off.max().unwrap() <= 3);
}

/// The bits of 0 or a number from 0.001 to 60 000, or below 0, as a float of 16 bits.
fn half_bits(v: f32) -> u16 {
    let sign = if v < 0. { 0x8000 } else { 0 };
    let v = v.abs();
    // Below this it would need another form, and it does not matter here.
    if v < 1e-4 {
        return sign;
    }
    let bits = v.to_bits();
    sign | ((((bits >> 23) - 112) << 10) | ((bits >> 13) & 0x3ff)) as u16
}
#[test]
fn smoke_hides_what_is_behind_and_fire_glows() {
    let eye = Eye::framing([Vec3::splat(-6.), Vec3::splat(6.)]);
    let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
    let [none, smoke, fire] =
        [[0., 0.], [1., 0.], [0.2, 1.]].map(|fog| all(eye, &[], &[], &[], Some(fog), &[]));
    // The background is blue.
    assert_eq!(none, picture(eye, &[], &[]));
    let [r, g, b, _] = smoke[middle];
    assert!(
        r > 40 && r.abs_diff(g) < 30 && g.abs_diff(b) < 40,
        "{r} {g} {b}"
    );
    let [r, g, b, _] = fire[middle].map(i32::from);
    assert!(r > 180 && r > g + 20 && g > b + 20, "{r} {g} {b}");
    // At the corner there is neither.
    assert!(smoke[0][0] < 10 && smoke[0][2] == 255, "{:?}", smoke[0]);
}

#[test]
fn sparks_shine_before_smoke_and_not_behind_it() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 14.,
        target: Vec3::ZERO,
    };
    let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
    let to_eye = (eye.position() - eye.target).normalize();
    let red = |far: f32, fog| {
        let [x, y, z] = (to_eye * far).to_array();
        let spark = [x, y, z, 1., 0., 0., 0., 2.];
        i32::from(all(eye, &[], &[spark], &[], fog, &[])[middle][0])
    };
    let smoke = Some([1., 0.]);
    let without = i32::from(all(eye, &[], &[], &[], smoke, &[])[middle][0]);
    assert!(red(-6., None) > 200, "seen through clear air");
    let (before, behind) = (red(6., smoke), red(-6., smoke));
    assert!(before > without + 60, "{before} {without}");
    assert!((behind - without).abs() < 10, "{behind} {without}");
}
#[test]
fn lamps_and_the_sun_light_smoke() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 14.,
        target: Vec3::ZERO,
    };
    let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
    let to_eye = (eye.position() - eye.target).normalize();
    let lit = |shine, color| {
        let light = Light { shine, color };
        all(eye, &[], &[], &[], Some([1., 0.]), &[light])[middle].map(i32::from)
    };
    let dark = lit(Shine::Sun(to_eye), [0.; 3]);
    assert!(dark[0] < 40, "{dark:?}");
    let green = lit(Shine::Sun(to_eye), [0., 1., 0.]);
    assert!(green[1] > green[0] + 40, "{green:?}");
    let away = lit(Shine::Sun(-to_eye), [0., 1., 0.]);
    assert!(green[1] > away[1] + 20, "{green:?} {away:?}");
    let sunny = all(eye, &[], &[], &[], Some([1., 0.]), &[])[middle].map(i32::from);
    let red = lit(Shine::Lamp(to_eye * 7.), [600., 0., 0.]);
    assert!(red[0] > sunny[0] + 30, "{red:?} {sunny:?}");
    assert!((red[1] - sunny[1]).abs() < 10, "{red:?} {sunny:?}");
}
#[test]
fn liquid_covers_bends_and_throws_a_shadow() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 14.,
        target: Vec3::ZERO,
    };
    let to_eye = (eye.position() - eye.target).normalize();
    let aside = to_eye.cross(Vec3::Y).normalize();
    let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
    let sun = |way| Light {
        shine: Shine::Sun(way),
        color: [6.; 3],
    };
    // A line behind it, a little off the middle.
    let place = aside * 1.5 - to_eye * 8.;
    let green = Line {
        ends: [place - Vec3::Y * 9., place + Vec3::Y * 9.],
        color: [0, 255, 0, 255],
    };
    let row = |pixels: &[[u8; 4]]| {
        let from = middle - SIDE as usize / 2 - 4 * SIDE as usize;
        let row = &pixels[from..from + SIDE as usize];
        row.iter().position(|p| p[1] > p[2].max(p[0]))
    };
    let alone = row(&picture(eye, &[green], &[]));
    assert!(alone.is_some());
    let red = liquid(eye, &[green], true, sun((to_eye + Vec3::Y).normalize()));
    let [r, g, b, _] = red[middle].map(i32::from);
    assert!(r > g.max(b) + 60, "{:?}", red[middle]);
    assert_eq!(row(&red), None, "paint hides the line");
    assert_ne!(
        row(&liquid(
            eye,
            &[green],
            false,
            sun((to_eye + Vec3::Y).normalize())
        )),
        alone
    );
    // From above, the sun low from the left darkens the floor on the right only.
    let above = Eye {
        pitch: 0.9,
        distance: 24.,
        ..eye
    };
    let light = sun((aside + Vec3::Y * 0.3).normalize());
    let (with, without) = (liquid(above, &[], true, light), picture(above, &[], &[]));
    let differs = |x: usize| {
        let at = middle + x - SIDE as usize / 2;
        i32::from(without[at][2]) - i32::from(with[at][2])
    };
    let sides = [16, SIDE as usize - 16].map(differs);
    println!("{sides:?}");
    assert!((sides[0] - sides[1]).abs() > 40, "{sides:?}");
}
#[test]
fn clear_liquid_shows_sparks_behind_it_and_paint_hides_them() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 14.,
        target: Vec3::ZERO,
    };
    let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
    let to_eye = (eye.position() - eye.target).normalize();
    // From above and black, so there is only the light of the spark.
    let light = || Light {
        shine: Shine::Sun(Vec3::Y),
        color: [0.; 3],
    };
    // Blue, as so much water takes away all of the red.
    let blue = |is_painted, far: f32| {
        let [x, y, z] = (to_eye * far).to_array();
        let spark = [x, y, z, 1., 0., 0., 0., 2.];
        let with = liquid_and(eye, &[], is_painted, light(), &[spark], None, None);
        let without = liquid(eye, &[], is_painted, light());
        i32::from(with[middle][2]) - i32::from(without[middle][2])
    };
    let [clear, paint] = [false, true].map(|p| [blue(p, -6.), blue(p, 6.)]);
    println!("{clear:?} {paint:?}");
    assert!(clear[0] > 10 && clear[1] > 60, "{clear:?}");
    assert!(paint[0].abs() < 5 && paint[1] > 60, "{paint:?}");
}
#[test]
fn the_shadow_of_liquid_falls_on_shapes() {
    let eye = Eye {
        yaw: 0.6,
        pitch: -0.18,
        distance: 30.,
        target: Vec3::ZERO,
    };
    let to_eye = (eye.position() - eye.target).normalize();
    let aside = to_eye.cross(Vec3::Y).normalize();
    // Under the floor, seen from there, or the shadow would fall on the floor first.
    let place = aside * 6. - Vec3::Y * 5.;
    let light = || Light {
        shine: Shine::Sun((to_eye * 2. - place).normalize()),
        color: [6.; 3],
    };
    let solid = Body {
        form: Form::Ball,
        half: Vec3::splat(3.),
        place,
        turn: Quat::IDENTITY,
    };
    let [with, without] =
        [Some(solid), None].map(|s| liquid_and(eye, &[], true, light(), &[], None, s));
    let darker = with.iter().zip(&without);
    let darker = darker.filter(|(a, b)| i32::from(a[2]) + 40 < i32::from(b[2]));
    let darker = darker.count();
    println!("{darker}");
    assert!(darker > 40, "{darker}");
}
#[test]
fn the_edges_of_liquid_are_smooth() {
    // The eye moves by far less than a pixel. A hard edge then jumps over whole pixels, a smooth
    // one changes them a little.
    let seen = |aside: f32| {
        let eye = Eye {
            yaw: 0.,
            pitch: 0.,
            distance: 30.,
            target: Vec3::X * aside,
        };
        let light = Light {
            // From the side, so that one edge is bright.
            shine: Shine::Sun(Vec3::new(1., 0.4, 0.3).normalize()),
            color: [3.; 3],
        };
        liquid(eye, &[], true, light)
    };
    let bright = |p: &[u8; 4]| p[..3].iter().map(|v| i32::from(*v)).sum::<i32>();
    // About a pixel in all.
    let pictures = [0., 0.04, 0.08, 0.12, 0.16, 0.2, 0.24, 0.28].map(seen);
    let side = SIDE as usize;
    // How much of the step between its neighbours a pixel jumps, where that step is an edge.
    let mut shares = Vec::new();
    for two in pictures.windows(2) {
        for i in (1..two[0].len() - 1).filter(|i| i % side > 0 && i % side < side - 1) {
            let [a, b, c, d] = [&two[0][i - 1], &two[0][i + 1], &two[0][i], &two[1][i]].map(bright);
            let step = (a - b).abs();
            if step > 150 {
                shares.push((c - d).abs() * 100 / step);
            }
        }
    }
    shares.sort_unstable_by(|a, b| b.cmp(a));
    println!(
        "{} at edges, {:?}",
        shares.len(),
        &shares[..shares.len().min(30)]
    );
    assert!(shares.len() > 50, "{}", shares.len());
    let jumps = shares.iter().filter(|s| **s > 85).count();
    assert!(jumps * 50 < shares.len(), "{jumps} of {}", shares.len());
}
#[test]
fn foam_is_white_on_paint_and_hidden_behind_it() {
    let eye = Eye {
        yaw: 0.,
        pitch: 0.,
        distance: 14.,
        target: Vec3::ZERO,
    };
    let middle = (SIDE / 2 * SIDE + SIDE / 2) as usize;
    let to_eye = (eye.position() - eye.target).normalize();
    let green = |far: Option<f32>, age: f32| {
        let light = Light {
            // From above, or the bright spot of the sun would be white too.
            shine: Shine::Sun((Vec3::Y + to_eye * 0.3).normalize()),
            color: [1.; 3],
        };
        let fleck = far.map(|far| {
            let [x, y, z] = (to_eye * far).to_array();
            [x, y, z, age, 0., 0., 0., 1.]
        });
        let others = (&[][..], None, None);
        i32::from(liquid_with_foam(eye, &[], true, light, others, fleck)[middle][1])
    };
    let [none, before, behind, burst] = [
        green(None, 0.),
        green(Some(6.), 0.),
        green(Some(-6.), 0.),
        green(Some(6.), 1.),
    ];
    println!("{none}, {before} before, {behind} behind, {burst} burst");
    // The paint is red, so only foam has much green.
    assert!(before > none + 40, "{none} {before}");
    assert!(
        (behind - none).abs() < 3 && burst == none,
        "{behind} {burst}"
    );
}
