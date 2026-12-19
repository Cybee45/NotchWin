#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
pub fn exp_decay(current: f32, target: f32, speed: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return current;
    }
    let factor = 1.0 - (-speed * dt).exp();
    current + (target - current) * factor
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let x = 1.0 - t.clamp(0.0, 1.0);
    1.0 - x * x * x
}

#[inline]
pub fn ease_out_quint(t: f32) -> f32 {
    let x = 1.0 - t.clamp(0.0, 1.0);
    1.0 - x * x * x * x * x
}
