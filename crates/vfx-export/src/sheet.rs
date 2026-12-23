use vfx_draw::{Eye, Glow, Shown, Target, Vec3};
use vfx_gpu::{Gpu, GpuError};

/// With 8 bits, faint light would have only a few steps of colour once its opacity is taken out.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Bytes of a pixel in it.
const PIXEL: u32 = 8;
/// The most pixels along a side of a sheet. Every graphics card can show such a picture.
const LARGEST: u32 = 8192;
/// Rows of a picture that is copied into a buffer begin at multiples of so many bytes.
const ROW: u32 = 256;

/// Takes square pictures of an effect, with nothing behind it.
pub struct Shots {
    gpu: Gpu,
    glow: Glow,
    side: u32,
    picture: wgpu::Texture,
    view: wgpu::TextureView,
    copy: wgpu::Buffer,
}
impl Shots {
    /// With so many pixels along each side.
    #[must_use]
    pub fn new(gpu: &Gpu, side: u32) -> Self {
        let side = side.clamp(1, LARGEST);
        let picture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frame of a sheet"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let words = Self::row(side) / 4 * side;
        Self {
            gpu: gpu.clone(),
            glow: Glow::new(gpu, FORMAT),
            side,
            view: picture.create_view(&Default::default()),
            picture,
            copy: gpu.buffer("copy of a frame", words, wgpu::BufferUsages::empty()),
        }
    }
    fn row(side: u32) -> u32 {
        (side * PIXEL).next_multiple_of(ROW)
    }
    /// Draws and waits for the picture. Colours are already multiplied by their opacity.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn take(&mut self, eye: Eye, shown: Shown<'_>) -> Result<Vec<[f32; 4]>, GpuError> {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let clear = wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        };
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("empty frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                resolve_target: None,
                depth_slice: None,
                ops: clear,
            })],
            ..Default::default()
        });
        let target = Target {
            view: &self.view,
            size: [self.side; 2],
        };
        self.glow
            .draw(&self.gpu.queue, &mut encoder, &target, eye, shown);
        encoder.copy_texture_to_buffer(
            self.picture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.copy,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(Self::row(self.side)),
                    rows_per_image: None,
                },
            },
            self.picture.size(),
        );
        self.gpu.queue.submit([encoder.finish()]);
        let words = self.gpu.read(&self.copy)?;
        let rows = words.chunks((Self::row(self.side) / 4) as usize);
        let pixels = rows.flat_map(|row| row[..self.side as usize * 2].chunks(2));
        let halves = |w: u32| [w & 0xffff, w >> 16].map(whole);
        let pixels = pixels.map(|p| {
            let ([r, g], [b, a]) = (halves(p[0]), halves(p[1]));
            [r, g, b, a]
        });
        Ok(pixels.collect())
    }
}

/// A number of 16 bits. What is below 0 or no number is 0.
fn whole(half: u32) -> f32 {
    let (up, part) = ((half >> 10) & 31, (half & 1023) as f32 / 1024.);
    match up {
        _ if half >> 15 == 1 => 0.,
        0 => part * 2_f32.powi(-14),
        31 => 0.,
        _ => (1. + part) * 2_f32.powi(up as i32 - 15),
    }
}

/// Finds out how near the eye can go so that no frame loses anything worth seeing.
pub struct Fit {
    eye: Eye,
    /// Left, bottom, right and top of all frames, from -1 to 1.
    seen: Option<[f32; 4]>,
}
impl Fit {
    /// How much farther away the eye goes to look for everything.
    const FAR: f32 = 3.;
    /// What is fainter than this does not count, such as the glow around a light.
    const FAINT: f32 = 0.25;
    /// The share of what is seen that may be cut off at each side: a few sparks that fly far
    /// would make everything else tiny.
    const LOST: f32 = 0.02;
    /// Free room around it.
    const ROOM: f32 = 1.12;

    /// Looks from where `eye` does.
    #[must_use]
    pub fn new(mut eye: Eye) -> Self {
        eye.distance *= Self::FAR;
        Self { eye, seen: None }
    }
    /// Where to take pictures from for [`Self::add`].
    #[must_use]
    pub fn eye(&self) -> Eye {
        self.eye
    }
    /// Looks at a frame.
    pub fn add(&mut self, pixels: &[[f32; 4]]) {
        let side = pixels.len().isqrt();
        let (mut columns, mut rows) = (vec![0_f32; side], vec![0_f32; side]);
        for (i, pixel) in pixels.iter().enumerate() {
            if pixel[3] > Self::FAINT {
                columns[i % side] += pixel[3].min(1.);
                rows[i / side] += pixel[3].min(1.);
            }
        }
        let (Some([left, right]), Some([top, bottom])) = (ends(&columns), ends(&rows)) else {
            return;
        };
        let at = |i: usize| i as f32 / side as f32 * 2. - 1.;
        let new = [at(left), -at(bottom), at(right), -at(top)];
        self.seen = Some(self.seen.map_or(new, |old| {
            [
                old[0].min(new[0]),
                old[1].min(new[1]),
                old[2].max(new[2]),
                old[3].max(new[3]),
            ]
        }));
    }
    /// The eye that sees all frames, or none if there was nothing to see.
    #[must_use]
    pub fn found(&self) -> Option<Eye> {
        let [left, bottom, right, top] = self.seen?;
        let mut eye = self.eye;
        let scale = Eye::SPREAD * eye.distance;
        let [x, y, _] = eye.axes();
        let move_: Vec3 = x * (left + right) + y * (bottom + top);
        eye.target += move_ * 0.5 * scale;
        let half = (right - left).max(top - bottom) * 0.5;
        eye.distance *= (half * Self::ROOM).max(0.001);
        Some(eye)
    }
}
/// Where it begins and where it ends, without the little that may be lost.
fn ends(weights: &[f32]) -> Option<[usize; 2]> {
    let lost = weights.iter().sum::<f32>() * Fit::LOST;
    let first = passed(weights.iter(), lost)?;
    let last = passed(weights.iter().rev(), lost)?;
    Some([first, weights.len() - last])
}

/// How many come before the sum of all is more than `lost`.
fn passed<'a>(mut weights: impl Iterator<Item = &'a f32>, lost: f32) -> Option<usize> {
    let mut sum = 0.;
    weights.position(|w| {
        sum += w;
        sum > lost
    })
}

/// Frames next to each other in one picture, from the left to the right and from the top down.
pub struct Sheet {
    columns: u32,
    rows: u32,
    side: u32,
    pixels: Vec<u8>,
    count: u32,
}
impl Sheet {
    /// Without frames yet, which are `side` pixels wide and high.
    ///
    /// # Errors
    ///
    /// When the picture would be too large.
    pub fn new([columns, rows]: [u32; 2], side: u32) -> Result<Self, String> {
        let size = [columns, rows].map(|n| n.saturating_mul(side));
        if size.iter().any(|s| !(1..=LARGEST).contains(s)) {
            let [w, h] = size;
            return Err(format!(
                "The sheet would have {w} × {h} pixels, and {LARGEST} along each side is the most. Use smaller or fewer frames."
            ));
        }
        Ok(Self {
            columns,
            rows,
            side,
            pixels: vec![0; size[0] as usize * size[1] as usize * 4],
            count: 0,
        })
    }
    /// How many frames it has room for.
    #[must_use]
    pub fn frames(&self) -> u32 {
        self.columns * self.rows
    }
    /// Width and height.
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [self.columns, self.rows].map(|n| n * self.side)
    }
    /// Adds what [`Shots::take`] gave. It fades out towards the borders of the frame, so that
    /// nothing ends in a straight line, and nothing reaches into the next one.
    pub fn add(&mut self, frame: &[[f32; 4]]) {
        let side = self.side as usize;
        if self.count >= self.frames() || frame.len() != side * side {
            return;
        }
        let (column, row) = (self.count % self.columns, self.count / self.columns);
        let (left, top) = (column as usize * side, row as usize * side);
        let wide = self.columns as usize * side;
        for (i, pixel) in frame.iter().enumerate() {
            let (x, y) = (i % side, i / side);
            let at = ((top + y) * wide + left + x) * 4;
            // The glow around a light would show as a square, so it begins to fade much earlier.
            let band = 0.04 + 0.36 * (1. - pixel[3] / 0.6).clamp(0., 1.);
            let fade = fade(x, side, band) * fade(y, side, band);
            self.pixels[at..at + 4].copy_from_slice(&apart(*pixel, fade));
        }
        self.count += 1;
    }
    /// Red, green, blue and opacity of all pixels, as files have them: a colour is the same
    /// however thin it is.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}
/// From 0 at the border to 1 at this share of the frame.
fn fade(at: usize, side: usize, share: f32) -> f32 {
    let near = at.min(side - 1 - at) as f32;
    let t = (near / (side as f32 * share)).min(1.);
    t * t * (3. - 2. * t)
}
/// Takes the opacity out of the colour.
fn apart([r, g, b, a]: [f32; 4], fade: f32) -> [u8; 4] {
    let byte = |v: f32| (v.min(1.) * 255.).round() as u8;
    if byte(a) == 0 {
        return [0; 4];
    }
    let color = |v: f32| byte(v / a);
    [color(r), color(g), color(b), byte(a * fade)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_lie_in_order_and_colors_stay() {
        let mut sheet = Sheet::new([2, 2], 50).unwrap();
        for i in 0..5_u8 {
            let blue = f32::from(i) * 0.1;
            // Half open red, multiplied already.
            sheet.add(&vec![[0.4, 0., blue, 0.5]; 2500]);
        }
        assert_eq!(sheet.size(), [100, 100]);
        let at = |x: usize, y: usize| &sheet.pixels()[(y * 100 + x) * 4..][..4];
        assert_eq!(at(25, 25), [204, 0, 0, 128]);
        assert_eq!(at(75, 25), [204, 0, 51, 128]);
        assert_eq!(at(25, 75), [204, 0, 102, 128]);
        assert_eq!(at(75, 75), [204, 0, 153, 128]);
        // The border is empty.
        assert_eq!(at(49, 25)[3], 0);
        assert_eq!(at(50, 25)[3], 0);
        assert!(Sheet::new([64, 64], 256).is_err());
        assert!(Sheet::new([1, 0], 256).is_err());
        assert!(Sheet::new([u32::MAX, 2], 256).is_err());
    }
    #[test]
    fn the_eye_goes_where_everything_is_seen() {
        let eye = Eye::framing([Vec3::splat(-1.), Vec3::ONE]);
        let mut fit = Fit::new(eye);
        assert!(fit.found().is_none());
        fit.add(&vec![[0.; 4]; 10_000]);
        assert!(fit.found().is_none());
        // Something at the upper right, and a speck at the lower left.
        let mut pixels = vec![[0.; 4]; 10_000];
        for y in 10..30 {
            pixels[y * 100 + 60..][..20].fill([1.; 4]);
        }
        pixels[99 * 100] = [1.; 4];
        fit.add(&pixels);
        let found = fit.found().unwrap();
        let [x, y, z] = eye.axes();
        let moved = (found.target - eye.target) / (Eye::SPREAD * fit.eye().distance);
        assert!((moved.dot(x) - 0.4).abs() < 0.03, "{moved}");
        assert!((moved.dot(y) - 0.6).abs() < 0.03, "{moved}");
        assert!(moved.dot(z).abs() < 1e-4);
        let nearer = found.distance / fit.eye().distance;
        assert!((nearer - 0.2 * Fit::ROOM).abs() < 0.02, "{nearer}");
    }
}
