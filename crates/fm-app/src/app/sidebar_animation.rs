//! Width-only sidebar motion, independent of table state and the GPUI test clock.
use std::time::{Duration, Instant};

const DURATION: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(super) struct SidebarAnimation {
    transition: Option<Transition>,
    settled: Option<f32>,
}

struct Transition {
    from: f32,
    to: f32,
    started: Instant,
}

impl Transition {
    fn sample(&self, now: Instant) -> (f32, bool) {
        let t = (now.saturating_duration_since(self.started).as_secs_f32()
            / DURATION.as_secs_f32())
        .clamp(0., 1.);
        let eased = 1. - (1. - t).powi(3);
        (self.from + (self.to - self.from) * eased, t < 1.)
    }
}

impl SidebarAnimation {
    /// Retarget from the currently visible width, never the previous endpoint.
    pub(super) fn width(&mut self, target: f32, now: Instant, animate: bool) -> (f32, bool) {
        if !animate {
            self.transition = None;
            self.settled = Some(target);
            return (target, false);
        }
        let current = if let Some(transition) = &self.transition {
            let (width, active) = transition.sample(now);
            if transition.to == target && active {
                return (width, true);
            }
            width
        } else {
            self.settled.unwrap_or(target)
        };
        if (current - target).abs() < 0.01 {
            self.transition = None;
            self.settled = Some(target);
            return (target, false);
        }
        self.transition = Some(Transition {
            from: current,
            to: target,
            started: now,
        });
        (current, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_settled_and_finishes_at_target() {
        let now = Instant::now();
        let mut a = SidebarAnimation::default();
        assert_eq!(a.width(340., now, true), (340., false));
        assert_eq!(a.width(60., now, true), (340., true));
        let (mid, active) = a.width(60., now + DURATION / 2, true);
        assert!(active && mid > 60. && mid < 340.);
        assert_eq!(a.width(60., now + DURATION, true), (60., false));
    }

    #[test]
    fn reverses_and_retargets_without_jumping() {
        let now = Instant::now();
        let mut a = SidebarAnimation::default();
        a.width(340., now, true);
        a.width(60., now, true);
        let halfway = now + DURATION / 2;
        let (mid, _) = a.width(60., halfway, true);
        assert_eq!(a.width(280., halfway, true), (mid, true));
        assert_eq!(a.width(280., halfway + DURATION, true), (280., false));
        assert_eq!(a.width(220., halfway + DURATION, false), (220., false));
    }
}
