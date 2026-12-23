//! Bounds for discarding work. The editor framing estimate can crop outliers.

use vfx_plan::{Body, Plan, Push, STEP};

/// A conservative sphere about the emitter origin and the largest sprite diameter.
/// Distances are in metres, before any pixel filter.
#[derive(Clone, Copy, Debug)]
pub struct Extent {
    /// Includes trails and the largest cap.
    pub radius: f32,
    /// The widest particle or bolt including variation and its width curve.
    pub diameter: f32,
    /// An upper bound on the length of a trail or one lightning segment.
    pub length: f32,
}

fn distance(body: &Body) -> f32 {
    body.place.length() + body.half.length()
}

impl Extent {
    /// For a single live emitter. Return None if its motion cannot be bounded
    /// here, for example if the shape moves or a collision pushes particles out.
    #[must_use]
    pub fn of(plan: &Plan) -> Option<Self> {
        if !plan.constant_inputs() {
            return None;
        }
        let width = |colors: &[[f32; 4]]| colors.iter().map(|c| c[3].abs()).fold(0., f32::max);
        let (reach, diameter, length) = match (&plan.particles[..], &plan.bolts[..]) {
            ([room], []) if room.wind.is_none() => {
                let frame = plan.frame(0);
                let p = frame.particles.first()?;
                if !p.colliders.is_empty() {
                    return None;
                }
                let start = p
                    .sources
                    .iter()
                    .flat_map(|s| &s.bodies)
                    .map(distance)
                    .fold(0., f32::max);
                let speed = p.sources.iter().map(|s| s.speed.abs()).fold(0., f32::max);
                // born() adds sideways speed and varies the jet speed.
                let v = p.variety;
                let mut speed = speed * (1. + 0.35 * v) * (1. + (1.37 * 1.45 - 1.) * v);
                let mut gain = 0.;
                for f in &p.forces {
                    gain += match f.push {
                        Push::Even(a) => a.length(),
                        Push::Towards { strength, .. } | Push::Around { strength, .. } => {
                            strength.abs()
                        }
                        // Nine unit waves, scaled by 0.7, divided by weight >= 0.3.
                        Push::Swirls { strength, .. } => strength.abs() * 21.,
                        Push::Slow(rate) if rate >= 0. => 0.,
                        Push::Slow(_) => return None,
                    };
                }
                let time = p.life + 3. * STEP;
                speed += gain * time;
                if p.splits > 0. {
                    speed += (speed * 0.45 + p.size * 30.) * 1.4;
                }
                let trail = p.trail.min(time);
                let extra = if room.rows == 0 { trail } else { 0. };
                (
                    start + speed * (time + extra),
                    p.size * (1. + 1.2 * v) * width(&room.colors),
                    speed * trail,
                )
            }
            ([], [bolt]) => {
                let s = plan.strikes(0, 0).into_iter().next()?;
                let start = distance(&s.ends[0]);
                let span = (start + distance(&s.ends[1])).max(1e-5);
                // Offsets sum to less than one limb length. Branch length is
                // at most half the trunk and a twig at most 0.45 of a branch.
                (start + 3.5 * span, s.width * width(&bolt.colors), 3. * span)
            }
            _ => return None,
        };
        let radius = (reach + diameter) * 1.02 + 0.001;
        radius.is_finite().then_some(Self {
            radius,
            diameter,
            length,
        })
    }
}
