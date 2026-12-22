use std::f32::consts::TAU;

use glam::Vec3;

/// Where the effect is looked at from. X goes right, Y up and Z to the viewer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    /// Around the upright axis, in radians.
    pub yaw: f32,
    /// Above the floor, in radians.
    pub pitch: f32,
    /// To what is looked at, in metres.
    pub distance: f32,
    /// What is looked at.
    pub target: Vec3,
}
impl Eye {
    /// The tangent of half the angle of view, from the middle to the top.
    pub const SPREAD: f32 = 0.36;

    /// Sees a whole box, a little from above.
    #[must_use]
    pub fn framing([low, high]: [Vec3; 2]) -> Self {
        let radius = (low.distance(high) / 2.).max(0.01);
        let angle = Self::SPREAD.atan();
        Self {
            yaw: 0.6,
            pitch: 0.28,
            distance: radius / angle.sin() * 1.1,
            target: low.midpoint(high),
        }
    }
    /// Right, up and forward.
    #[must_use]
    pub fn axes(self) -> [Vec3; 3] {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        let forward = Vec3::new(-sy * cp, -sp, -cy * cp);
        let right = Vec3::new(cy, 0., -sy);
        [right, right.cross(forward), forward]
    }
    /// What shaders need for a picture of so many pixels: the place with the spread upwards,
    /// right with the spread to the right, up with half the height, forward with the distance.
    pub(crate) fn vectors(self, size: [u32; 2]) -> [[f32; 4]; 4] {
        let [width, height] = size.map(|v| v.max(1) as f32);
        let [right, up, forward] = self.axes();
        [
            self.position().extend(Self::SPREAD),
            right.extend(Self::SPREAD * width / height),
            up.extend(height / 2.),
            forward.extend(self.distance),
        ]
        .map(|v| v.to_array())
    }
    /// Where the eye is.
    #[must_use]
    pub fn position(self) -> Vec3 {
        self.target - self.axes()[2] * self.distance
    }
    /// Goes around what is looked at, by radians.
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        self.yaw = (self.yaw + yaw).rem_euclid(TAU);
        self.pitch = (self.pitch + pitch).clamp(-1.55, 1.55);
    }
    /// Goes nearer, or away with negative steps.
    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.88_f32.powf(steps)).clamp(0.01, 50_000.);
    }
    /// Moves along with the pointer, in shares of the height of the picture.
    pub fn pan(&mut self, x: f32, y: f32) {
        let [right, up, _] = self.axes();
        self.target += (up * y - right * x) * 2. * self.distance * Self::SPREAD;
    }
    /// Where a point is in a picture of this shape: -1 to 1 from left to right and from
    /// bottom to top. None behind the eye.
    #[must_use]
    pub fn project(self, point: Vec3, width_by_height: f32) -> Option<[f32; 2]> {
        let [right, up, forward] = self.axes();
        let to = point - self.position();
        let far = to.dot(forward) * Self::SPREAD;
        (far > 0.).then(|| [to.dot(right) / (far * width_by_height), to.dot(up) / far])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_shows_every_corner() {
        let (low, high) = (Vec3::new(-20., -0.5, -3.), Vec3::new(10., 30., 5.));
        let mut eye = Eye::framing([low, high]);
        for _ in 0..12 {
            eye.orbit(0.5, 0.2);
            for i in 0..8 {
                let pick = |bit: i32| if i & bit == 0 { 0. } else { 1. };
                let corner = low + (high - low) * Vec3::new(pick(1), pick(2), pick(4));
                let [x, y] = eye.project(corner, 1.).unwrap();
                assert!(x.abs() < 1. && y.abs() < 1., "{x} {y}");
            }
        }
    }
    #[test]
    fn what_is_looked_at_follows_the_pointer() {
        let mut eye = Eye::framing([Vec3::ZERO, Vec3::ONE]);
        let point = eye.target;
        eye.pan(0.25, 0.1);
        let [x, y] = eye.project(point, 2.).unwrap();
        // The picture is 2 high and, twice as wide, 1 is half of its width.
        assert!((x - 0.25).abs() < 1e-3 && (y + 0.2).abs() < 1e-3, "{x} {y}");
    }
}
