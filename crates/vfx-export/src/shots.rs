/// A frame of a sheet: the step that it shows, and one before the loop that it turns into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Steps that were done.
    pub step: u32,
    /// Another step, and its share from 0 to 1.
    pub mixed: Option<(u32, f32)>,
}

/// Steps before a loop begins, as an effect without an end begins with nothing.
const BEFORE: u32 = 240;

impl Shot {
    /// The frames of an effect that is over after so many steps.
    #[must_use]
    pub fn once(steps: u32, frames: u32) -> Vec<Self> {
        // The first frame shows the first step, and the last one the last.
        let last = u64::from(steps.max(1) - 1);
        let step = |i: u32| 1 + (last * u64::from(i) / u64::from(frames.max(2) - 1)) as u32;
        (0..frames)
            .map(|i| Self {
                step: step(i),
                mixed: None,
            })
            .collect()
    }
    /// The frames of an effect without an end, for about so many steps, so that the first can
    /// follow the last. Also how many steps lie between two, which are always the same.
    ///
    /// No two moments of smoke are the same, so in the last third the frames turn into those
    /// that came just before the first.
    #[must_use]
    pub fn looping(steps: u32, frames: u32) -> (Vec<Self>, u32) {
        let frames = frames.max(1);
        let apart = ((steps + frames / 2) / frames).max(1);
        let turning = frames / 3;
        let all = frames * apart;
        let begin = BEFORE.max(turning * apart);
        let shots = (0..frames).map(|i| {
            let step = begin + i * apart;
            let into = (i + turning).checked_sub(frames).filter(|_| turning > 0);
            Self {
                step,
                mixed: into.map(|i| {
                    let t = (i + 1) as f32 / (turning + 1) as f32;
                    (step - all, t * t * (3. - 2. * t))
                }),
            }
        });
        (shots.collect(), apart)
    }
}

/// Turns a picture into another one by a share from 0 to 1.
pub fn mix(picture: &mut [[f32; 4]], other: &[[f32; 4]], share: f32) {
    for (a, b) in picture.iter_mut().zip(other) {
        for (a, b) in a.iter_mut().zip(b) {
            *a += (b - *a) * share;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_of_an_effect_is_shown() {
        let steps = |s, n| Shot::once(s, n).iter().map(|s| s.step).collect::<Vec<_>>();
        assert_eq!(steps(10, 4), [1, 4, 7, 10]);
        assert_eq!(steps(10, 1), [1]);
        assert_eq!(steps(2, 4), [1, 1, 1, 2]);
    }
    /// A number that grows with every step jumps by no more than usual where the loop closes.
    #[test]
    fn the_first_frame_follows_the_last() {
        for (steps, frames, between) in [(120, 64, 2), (120, 16, 8), (10, 64, 1), (120, 9, 13)] {
            let (shots, apart) = Shot::looping(steps, frames);
            assert_eq!((shots.len(), apart), (frames as usize, between));
            assert!(shots.windows(2).all(|w| w[1].step - w[0].step == apart));
            assert_eq!(shots[0].mixed, None);
            let shown: Vec<_> = (shots.iter())
                .map(|s| {
                    let mut now = [[s.step as f32; 4]];
                    if let Some((step, share)) = s.mixed {
                        assert!(step >= 1 && step < shots[0].step);
                        mix(&mut now, &[[step as f32; 4]], share);
                    }
                    now[0][0]
                })
                .collect();
            let whole = (frames * apart) as f32;
            let jump = (shown[0] - shown[shown.len() - 1]).abs();
            // Without turning it would be nearly the whole length.
            assert!(jump < whole * 0.12, "{frames}: {jump} of {whole}");
        }
        assert_eq!(Shot::looping(0, 0).0.len(), 1);
        assert_eq!(Shot::looping(60, 1).0[0].mixed, None);
    }
}
