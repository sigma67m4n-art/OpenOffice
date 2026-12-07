//! Fluid motion primitives: interruptible springs parameterized by damping
//! ratio and response, exponential momentum projection, and soft rubber-banding.

use std::f32::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub damping_ratio: f32,
    pub response: f32,
}

impl Spring {
    /// Critically damped default (no overshoot): calm, direct transitions.
    pub fn smooth(initial: f32) -> Self {
        Spring {
            value: initial,
            target: initial,
            velocity: 0.0,
            damping_ratio: 1.0,
            response: 0.35,
        }
    }

    /// Slightly under-damped spring reserved for momentum-driven gestures.
    pub fn flick(initial: f32) -> Self {
        Spring {
            value: initial,
            target: initial,
            velocity: 0.0,
            damping_ratio: 0.8,
            response: 0.3,
        }
    }

    /// Re-targets from the live presentation value while keeping velocity.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn set_target_with_velocity(&mut self, target: f32, velocity: f32) {
        self.target = target;
        self.velocity = velocity;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.001 && self.velocity.abs() < 0.01
    }

    /// Advances the spring by `dt` seconds. Returns `true` while still moving.
    pub fn step(&mut self, dt: f32, reduced_motion: bool) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        if reduced_motion {
            let alpha = (dt * 14.0).clamp(0.0, 1.0);
            self.value += (self.target - self.value) * alpha;
            self.velocity = 0.0;
            if (self.value - self.target).abs() < 0.002 {
                self.value = self.target;
                return false;
            }
            return true;
        }

        // Sub-step so large frame stalls never destabilize the integrator.
        let dt = dt.clamp(0.0001, 0.05);
        let omega = (2.0 * PI) / self.response.max(0.05);
        let stiffness = omega * omega;
        let damping = 2.0 * self.damping_ratio * omega;

        let substeps = 4;
        let h = dt / substeps as f32;
        for _ in 0..substeps {
            let accel = -stiffness * (self.value - self.target) - damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Projects where a flick will rest using exponential decay (`d = 0.998` for
/// normal scroll feel, `0.99` for snappier snapping).
pub fn project_momentum(velocity_px_per_sec: f32, deceleration_rate: f32) -> f32 {
    let d = deceleration_rate.clamp(0.9, 0.9995);
    (velocity_px_per_sec / 1000.0) * d / (1.0 - d)
}

/// Progressive resistance past a scroll or zoom boundary.
pub fn rubberband(overshoot: f32, dimension: f32, constant: f32) -> f32 {
    if dimension <= 0.0 {
        return 0.0;
    }
    (overshoot * dimension * constant) / (dimension + constant * overshoot.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_spring_reaches_target_without_overshoot() {
        let mut s = Spring::smooth(0.0);
        s.set_target(1.0);
        let mut max_val = 0.0f32;
        for _ in 0..120 {
            s.step(1.0 / 60.0, false);
            max_val = max_val.max(s.value);
        }
        assert!((s.value - 1.0).abs() < 0.01);
        assert!(max_val <= 1.005);
    }

    #[test]
    fn momentum_and_rubberband_behave_monotonically() {
        assert!(project_momentum(1000.0, 0.998) > 400.0);
        let r1 = rubberband(50.0, 500.0, 0.55);
        let r2 = rubberband(200.0, 500.0, 0.55);
        assert!(r1 > 0.0 && r2 > r1 && r2 < 200.0);
    }
}
