//! Damped harmonic oscillator used to drive the notch geometry.
//!
//! The PRD specifies a slightly underdamped spring (zeta ~= 0.72) instead of
//! CSS-style easing so the notch can reverse direction mid-flight when the
//! pointer enters or leaves the target area.

#[derive(Debug, Clone, Copy)]
pub struct SpringConfig {
    /// Natural frequency in radians per second.
    pub omega: f32,
    /// Damping ratio. 1.0 is critically damped; below 1.0 overshoots.
    pub zeta: f32,
}

impl SpringConfig {
    /// Silky iOS Dynamic Island opening bounce (~3.8% overshoot, settles ~360 ms).
    pub const fn expand() -> Self {
        Self {
            omega: 16.5,
            zeta: 0.72,
        }
    }

    /// Crisp return toward the top bezel with minimal overshoot.
    pub const fn collapse() -> Self {
        Self {
            omega: 21.5,
            zeta: 0.86,
        }
    }

    /// Snappy Live Activity / transient hardware HUD pop-in.
    pub const fn hud() -> Self {
        Self {
            omega: 22.5,
            zeta: 0.74,
        }
    }

    /// Critically damped rapid settle when OS Reduced Motion is enabled.
    pub const fn reduced() -> Self {
        Self {
            omega: 36.0,
            zeta: 1.05,
        }
    }
}

impl Default for SpringConfig {
    fn default() -> Self {
        Self::expand()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
}

impl Spring {
    pub const fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Advance one tick. Returns `true` while the spring is still moving.
    pub fn step(&mut self, dt: f32, config: SpringConfig) -> bool {
        // Clamp dt and substep so the semi-implicit integrator matches the
        // continuous damping curve across 20 Hz..240 Hz refresh rates.
        let dt = dt.clamp(0.001, 0.05);
        let substeps = ((dt * config.omega) / 0.25).ceil().clamp(1.0, 16.0) as usize;
        let sub_dt = dt / substeps as f32;
        for _ in 0..substeps {
            let displacement = self.value - self.target;
            let acceleration = -config.omega * config.omega * displacement
                - 2.0 * config.zeta * config.omega * self.velocity;
            self.velocity += acceleration * sub_dt;
            self.value += self.velocity * sub_dt;
        }

        if (self.target - self.value).abs() < 0.05 && self.velocity.abs() < 0.5 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(spring: &mut Spring, seconds: f32) -> f32 {
        let config = SpringConfig::default();
        let step = 1.0 / 60.0;
        let mut peak: f32 = spring.value();
        for _ in 0..(seconds / step) as usize {
            spring.step(step, config);
            peak = peak.max(spring.value());
        }
        peak
    }

    #[test]
    fn spring_settles_on_target() {
        let mut spring = Spring::new(336.0);
        spring.set_target(580.0);
        run(&mut spring, 1.5);
        assert!((spring.value() - 580.0).abs() < 0.01);
        assert_eq!(spring.target, 580.0);
    }

    #[test]
    fn spring_overshoots_softly() {
        let mut spring = Spring::new(336.0);
        spring.set_target(580.0);
        let peak = run(&mut spring, 1.5);
        let overshoot = (peak - 580.0) / (580.0 - 336.0);
        assert!(
            overshoot > 0.005,
            "expected a visible bounce, got {overshoot}"
        );
        assert!(overshoot < 0.09, "overshoot too large: {overshoot}");
    }

    #[test]
    fn spring_retargets_mid_flight() {
        let mut spring = Spring::new(336.0);
        spring.set_target(580.0);
        run(&mut spring, 0.12);
        spring.set_target(336.0);
        run(&mut spring, 1.5);
        assert!((spring.value() - 336.0).abs() < 0.01);
    }

    #[test]
    fn collapse_has_minimal_overshoot_and_reduced_has_none() {
        let step = 1.0 / 60.0;

        let mut expand = Spring::new(260.0);
        expand.set_target(476.0);
        let mut expand_peak: f32 = 260.0;
        for _ in 0..90 {
            expand.step(step, SpringConfig::expand());
            expand_peak = expand_peak.max(expand.value());
        }
        let expand_overshoot = (expand_peak - 476.0) / (476.0 - 260.0);
        assert!(expand_overshoot > 0.005 && expand_overshoot < 0.09);

        let mut collapse = Spring::new(476.0);
        collapse.set_target(128.0);
        let mut collapse_min: f32 = 476.0;
        for _ in 0..90 {
            collapse.step(step, SpringConfig::collapse());
            collapse_min = collapse_min.min(collapse.value());
        }
        let collapse_overshoot = (128.0 - collapse_min) / (476.0 - 128.0);
        assert!(
            collapse_overshoot < 0.015,
            "collapse overshoot too high: {collapse_overshoot}"
        );
        assert!((collapse.value() - 128.0).abs() < 0.2);

        let mut reduced = Spring::new(260.0);
        reduced.set_target(476.0);
        let mut reduced_peak: f32 = 260.0;
        for _ in 0..60 {
            reduced.step(step, SpringConfig::reduced());
            reduced_peak = reduced_peak.max(reduced.value());
        }
        assert!(
            reduced_peak <= 476.05,
            "reduced spring must not overshoot: {reduced_peak}"
        );
        assert!((reduced.value() - 476.0).abs() < 0.2);

        let hud = SpringConfig::hud();
        assert!(hud.omega > SpringConfig::expand().omega);
    }
}
