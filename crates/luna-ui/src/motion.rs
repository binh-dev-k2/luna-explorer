//! Signature motion primitives: global reduce-motion flag, spring physics,
//! easing curves and localized click shockwave ripples.

use std::cell::Cell;

/// Largest integration step for [`Spring`], in seconds.
const MAX_SPRING_STEP_S: f32 = 1.0 / 240.0;

thread_local! {
    static ANIMATIONS: Cell<bool> = const { Cell::new(true) };
}

/// Whether bespoke UI transitions and springs are enabled (`Animations` setting).
pub fn enabled() -> bool {
    ANIMATIONS.get()
}

pub fn set_enabled(on: bool) {
    ANIMATIONS.set(on);
}

pub fn ease_out_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * t)
    }
}

pub fn ease_out_quint(t: f32) -> f32 {
    let t = 1.0 - t.clamp(0.0, 1.0);
    1.0 - t * t * t * t * t
}

pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let c1 = 1.35;
    let c3 = c1 + 1.0;
    1.0 + c3 * t * t * t + c1 * t * t
}

/// Damped harmonic scalar spring (used for tab gliders, sidebar indicator, toggles).
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub value: f32,
    pub vel: f32,
    pub target: f32,
    pub initialized: bool,
}

impl Spring {
    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.vel = 0.0;
        self.initialized = true;
    }

    pub fn set_target(&mut self, target: f32) {
        if !self.initialized || !enabled() {
            self.snap(target);
        } else {
            self.target = target;
        }
    }

    pub fn is_active(&self) -> bool {
        self.initialized && ((self.target - self.value).abs() > 0.25 || self.vel.abs() > 0.5)
    }

    /// Semi-implicit Euler spring integration (`omega` ~ `18.0..26.0`, `zeta` ~ `0.85..1.0`).
    pub fn step(&mut self, dt: f32, omega: f32, zeta: f32) -> bool {
        if !self.initialized {
            return false;
        }
        if !enabled() {
            self.snap(self.target);
            return false;
        }
        // Sub-step so a slow frame stays stable (semi-implicit Euler needs omega * h well under 1).
        let dt = dt.clamp(0.001, 0.05);
        let steps = (dt / MAX_SPRING_STEP_S).ceil().max(1.0);
        let h = dt / steps;
        for _ in 0..steps as u32 {
            let disp = self.value - self.target;
            let acc = -omega * omega * disp - 2.0 * zeta * omega * self.vel;
            self.vel += acc * h;
            self.value += self.vel * h;
        }
        if (self.target - self.value).abs() <= 0.01 && self.vel.abs() <= 0.05 {
            self.value = self.target;
            self.vel = 0.0;
            false
        } else {
            true
        }
    }
}

/// Localized radial light ripple emitted on pointer click inside any surface/control.
#[derive(Clone, Copy, Debug)]
pub struct Ripple {
    pub target: u8,
    pub x: f32,
    pub y: f32,
    pub max_r: f32,
    pub progress: f32,
    pub duration: f32,
}

impl Ripple {
    pub fn new(target: u8, x: f32, y: f32, max_r: f32) -> Self {
        Self {
            target,
            x,
            y,
            max_r: max_r.max(24.0),
            progress: 0.0,
            duration: 0.34,
        }
    }

    pub fn radius(&self) -> f32 {
        self.max_r * ease_out_quint(self.progress)
    }

    pub fn alpha(&self) -> f32 {
        (1.0 - self.progress).clamp(0.0, 1.0) * 0.65
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        set_enabled(true);
        let mut s = Spring::default();
        s.snap(0.0);
        s.set_target(100.0);
        assert!(s.is_active());
        for _ in 0..120 {
            s.step(1.0 / 60.0, 22.0, 0.9);
        }
        assert!((s.value - 100.0).abs() < 0.05);
        assert!(!s.is_active());
    }

    #[test]
    fn disabled_animations_snap_immediately() {
        set_enabled(false);
        let mut s = Spring::default();
        s.snap(10.0);
        s.set_target(250.0);
        assert_eq!(s.value, 250.0);
        assert!(!s.is_active());
        set_enabled(true);
    }
}

#[cfg(test)]
mod spring_tests {
    use super::Spring;

    #[test]
    fn spring_moving_up_never_jumps_far_past_target() {
        let mut s = Spring::default();
        s.snap(300.0);
        s.target = 100.0;
        let mut lowest = s.value;
        // A slow first frame (50 ms) must not fling the value well beyond the target.
        s.step(0.05, 24.0, 0.86);
        lowest = lowest.min(s.value);
        for _ in 0..200 {
            s.step(1.0 / 120.0, 24.0, 0.86);
            lowest = lowest.min(s.value);
        }
        assert!(lowest > 100.0 - 10.0, "overshoot too large: {lowest}");
        assert!((s.value - 100.0).abs() < 0.5);
    }
}
