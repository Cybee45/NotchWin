use std::f32::consts::PI;

/// Tuned spring parameters derived from DynamicWin V1 & Alcove motion feel,
/// with fixed target-velocity response (k3 * xd) and sub-stepped integration.
#[derive(Debug, Clone, Copy)]
pub struct SpringPreset {
    /// Natural frequency in Hz (higher = snappier).
    pub f: f32,
    /// Damping ratio (0..1 = underdamped elastic bounce, >=1 = critically/overdamped).
    pub z: f32,
    /// Initial response / anticipation multiplier.
    pub r: f32,
}

impl SpringPreset {
    /// Opening / expanding the notch: crisp elastic feel like Alcove / Dynamic Island.
    pub const EXPAND: Self = Self {
        f: 2.75,
        z: 0.68,
        r: 0.12,
    };

    /// Closing / contracting back to compact notch: fast, settled, minimal overshoot.
    pub const CONTRACT: Self = Self {
        f: 3.3,
        z: 0.92,
        r: 0.08,
    };

    /// Snappy HUD pop for volume / notification banners.
    pub const HUD_POP: Self = Self {
        f: 3.4,
        z: 0.72,
        r: 0.25,
    };

    /// Reduced-motion compliant critically damped fast settle.
    pub const REDUCED_MOTION: Self = Self {
        f: 6.5,
        z: 1.0,
        r: 0.0,
    };
}

/// Stable 1D Second-Order Dynamics integrator (t3ssel8r formulation).
#[derive(Debug, Clone, Copy)]
pub struct SecondOrder {
    xp: f32,
    y: f32,
    yd: f32,
    k1: f32,
    k2: f32,
    k3: f32,
}

impl SecondOrder {
    pub fn new(initial: f32, preset: SpringPreset) -> Self {
        let mut s = Self {
            xp: initial,
            y: initial,
            yd: 0.0,
            k1: 0.0,
            k2: 0.0,
            k3: 0.0,
        };
        s.set_preset(preset);
        s
    }

    pub fn set_preset(&mut self, preset: SpringPreset) {
        let f = preset.f.max(0.1);
        let z = preset.z.max(0.05);
        let w = 2.0 * PI * f;
        self.k1 = z / (PI * f);
        self.k2 = 1.0 / (w * w);
        self.k3 = preset.r * z / w;
    }

    pub fn value(&self) -> f32 {
        self.y
    }

    pub fn velocity(&self) -> f32 {
        self.yd
    }

    pub fn snap(&mut self, value: f32) {
        self.xp = value;
        self.y = value;
        self.yd = 0.0;
    }

    /// Update state over `dt` seconds toward target `x`.
    /// Clamps `dt` and sub-steps at <= 1/120s so high/low refresh rates stay rock-solid.
    pub fn update(&mut self, dt: f32, x: f32) -> f32 {
        let total_dt = dt.clamp(0.0005, 0.05);
        const MAX_STEP: f32 = 1.0 / 120.0;
        let steps = ((total_dt / MAX_STEP).ceil() as usize).clamp(1, 8);
        let step_dt = total_dt / (steps as f32);

        // Compute target velocity once across the frame (fixes DynamicWin V1's `if (xd != null)` bug!)
        let xd = (x - self.xp) / total_dt;
        self.xp = x;

        for _ in 0..steps {
            let k2_stable = self
                .k2
                .max(step_dt * step_dt * 0.5 + step_dt * self.k1 * 0.5)
                .max(step_dt * self.k1);
            self.y += step_dt * self.yd;
            self.yd += step_dt * (x + self.k3 * xd - self.y - self.k1 * self.yd) / k2_stable;
        }

        if self.is_settled(x) {
            self.y = x;
            self.yd = 0.0;
        }
        self.y
    }

    pub fn is_settled(&self, target: f32) -> bool {
        (self.y - target).abs() < 0.08 && self.yd.abs() < 0.15
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SecondOrder2D {
    pub x: SecondOrder,
    pub y: SecondOrder,
}

impl SecondOrder2D {
    pub fn new(ix: f32, iy: f32, preset: SpringPreset) -> Self {
        Self {
            x: SecondOrder::new(ix, preset),
            y: SecondOrder::new(iy, preset),
        }
    }

    pub fn set_preset(&mut self, preset: SpringPreset) {
        self.x.set_preset(preset);
        self.y.set_preset(preset);
    }

    pub fn update(&mut self, dt: f32, tx: f32, ty: f32) -> (f32, f32) {
        (self.x.update(dt, tx), self.y.update(dt, ty))
    }

    pub fn value(&self) -> (f32, f32) {
        (self.x.value(), self.y.value())
    }

    pub fn is_settled(&self, tx: f32, ty: f32) -> bool {
        self.x.is_settled(tx) && self.y.is_settled(ty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_cleanly() {
        let mut s = SecondOrder::new(200.0, SpringPreset::EXPAND);
        for _ in 0..180 {
            s.update(1.0 / 60.0, 408.0);
        }
        assert!(s.is_settled(408.0));
        assert!((s.value() - 408.0).abs() < 0.1);
    }

    #[test]
    fn spring_remains_finite_on_large_dt() {
        let mut s = SecondOrder::new(34.0, SpringPreset::HUD_POP);
        let v = s.update(0.5, 162.0);
        assert!(v.is_finite());
        assert!(v > 34.0 && v < 250.0);
    }
}
