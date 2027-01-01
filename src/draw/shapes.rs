//! The shapes of the three materials, computed pixel by pixel.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Bar,
    Card,
    Pill,
}

/// How far a point is outside a rounded rectangle. Negative inside.
pub fn outside(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (qx, qy) = ((x - w / 2.0).abs() - w / 2.0 + r, (y - h / 2.0).abs() - h / 2.0 + r);
    qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - r
}

/// Fine grain, from 0 to 1. A cheap hash: the same grain every time, and no table to carry.
pub fn grain(x: f32, y: f32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393).wrapping_add((y as u32).wrapping_mul(668_265_263));
    n = (n ^ n >> 13).wrapping_mul(1_274_126_177);
    ((n ^ n >> 16) & 255) as f32 / 255.0
}

/// A one-pixel edge in a square of `n` pixels, brightest where light from above would catch it. `r` is the corner's
/// radius and `k` the display's scale; `lit` says how bright it is at the top, the sides and the bottom.
pub fn rim_line(x: f32, y: f32, n: f32, r: f32, k: f32, lit: (f32, f32, f32)) -> f32 {
    let (top, side, bottom) = lit;
    let d = outside(x, y, n, n, r);
    let on = (k.max(1.0) + 0.5 + d).clamp(0.0, 1.0) * (0.5 - d).clamp(0.0, 1.0);
    let height = y / n;
    let a = if height < 0.5 { top + (side - top) * height * 2.0 } else { side + (bottom - side) * (height - 0.5) * 2.0 };
    on * a
}

/// How far the shadow around a card reaches.
pub const SHADOW: f32 = 64.0;

/// The shadow in a square of `n`, empty inside so it cannot darken the glass.
pub fn shadow(x: f32, y: f32, n: f32, r: f32) -> f32 {
    let (pad, drop, w) = (SHADOW, 16.0, n - SHADOW * 2.0);
    if outside(x - pad, y - pad, w, w, r) < 0.0 {
        return 0.0;
    }
    let far = |lower: f32, blur: f32| (1.0 - (outside(x - pad, y - pad - lower, w, w, r) + blur * 0.35) / blur).clamp(0.0, 1.0);
    0.42 * far(drop, 44.0).powi(3) + 0.26 * far(4.0, 14.0).powi(2)
}

#[cfg(test)]
mod tests {
    use super::outside;

    #[test]
    fn distance_to_a_rounded_rectangle() {
        assert_eq!(outside(50.0, 50.0, 100.0, 100.0, 10.0), -50.0);
        assert_eq!(outside(110.0, 50.0, 100.0, 100.0, 10.0), 10.0);
        // The very corner is cut away.
        assert!(outside(0.0, 0.0, 100.0, 100.0, 10.0) > 4.0);
    }
}
