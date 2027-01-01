//! The colours and shapes of Orvyn's light, as numbers. `rim` puts them on screen.
use super::shapes::outside;
use super::Ink;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Card,
    Pill,
}

pub type Stops = &'static [(f32, u32, f32)];

// (degrees clockwise from the top, colour, opacity)
const CARD: Stops = &[
    (0.0, 0xC765FA, 1.0),
    (38.0, 0xDB80FF, 1.0),
    (72.0, 0xC08CFF, 1.0),
    (94.0, 0xE9D8FF, 1.0),
    (116.0, 0xF0A6DE, 1.0),
    (136.0, 0xB04FA8, 1.0),
    (172.0, 0xB04FA8, 0.0),
    (198.0, 0x2F5BEA, 0.0),
    (228.0, 0x2F5BEA, 1.0),
    (248.0, 0x7DBBFF, 1.0),
    (266.0, 0xF0FBFF, 1.0),
    (284.0, 0x8CE4FF, 1.0),
    (300.0, 0x2E93D6, 1.0),
    (322.0, 0x2E93D6, 0.0),
    (326.0, 0x8A48D8, 0.0),
    (342.0, 0xA456EA, 1.0),
    (360.0, 0xC765FA, 1.0),
];
const CARD_GLOW: Stops = &[
    (0.0, 0x8E38E4, 1.0),
    (40.0, 0xA344EE, 1.0),
    (76.0, 0x7D45E4, 1.0),
    (98.0, 0x7D58D0, 1.0),
    (124.0, 0x9A3F92, 1.0),
    (170.0, 0x9A3F92, 0.0),
    (198.0, 0x1E48C4, 0.0),
    (230.0, 0x1E48C4, 1.0),
    (256.0, 0x2F78D6, 1.0),
    (280.0, 0x2F93C4, 1.0),
    (298.0, 0x1F6FA6, 1.0),
    (322.0, 0x1F6FA6, 0.0),
    (326.0, 0x6C2AB8, 0.0),
    (344.0, 0x7C32CE, 1.0),
    (360.0, 0x8E38E4, 1.0),
];
const PILL: Stops = &[
    (0.0, 0xF2D5FF, 1.0),
    (26.0, 0xFFFFFF, 1.0),
    (52.0, 0xCFE2FF, 1.0),
    (84.0, 0x4C9BEA, 1.0),
    (140.0, 0x2F86E0, 1.0),
    (176.0, 0x17407E, 1.0),
    (204.0, 0x17407E, 0.0),
    (230.0, 0x6A1D5A, 0.0),
    (250.0, 0x6A1D5A, 1.0),
    (282.0, 0xC94BD0, 1.0),
    (318.0, 0xF08CC0, 1.0),
    (360.0, 0xF2D5FF, 1.0),
];
const PILL_GLOW: Stops = &[
    (0.0, 0x7A5FC0, 1.0),
    (26.0, 0x8C93E8, 1.0),
    (52.0, 0x5C8FE6, 1.0),
    (84.0, 0x2B7BE0, 1.0),
    (140.0, 0x1C62C4, 1.0),
    (176.0, 0x0E2C62, 1.0),
    (206.0, 0x0E2C62, 0.0),
    (228.0, 0x55154A, 0.0),
    (250.0, 0x55154A, 1.0),
    (282.0, 0xA42FB0, 1.0),
    (318.0, 0xB4508E, 1.0),
    (360.0, 0x7A5FC0, 1.0),
];
const TROUBLE: Stops = &[
    (0.0, 0xF43F5E, 1.0),
    (60.0, 0xFDA4AF, 1.0),
    (120.0, 0xE11D48, 1.0),
    (170.0, 0xE11D48, 0.0),
    (200.0, 0xE11D48, 0.0),
    (240.0, 0xE11D48, 1.0),
    (300.0, 0xFB7185, 1.0),
    (360.0, 0xF43F5E, 1.0),
];

/// How the glow falls away outside the edge, as shares of the spill.
const FALL: [(f32, f32); 8] =
    [(0.0, 0.82), (0.09, 0.52), (0.19, 0.33), (0.31, 0.20), (0.46, 0.11), (0.66, 0.045), (0.84, 0.012), (1.0, 0.0)];

/// How large the picture of the light is, in pixels.
pub const DISC: f32 = 128.0;

pub fn around(stops: Stops, degrees: f32) -> [f32; 4] {
    let i = stops.windows(2).position(|p| degrees <= p[1].0).unwrap_or(stops.len() - 2);
    let (a, b) = (stops[i], stops[i + 1]);
    let f = ((degrees - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let (a, b) = (Ink::hex(a.1).a(a.2).bgra(), Ink::hex(b.1).a(b.2).bgra());
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * f)
}

pub fn fall(share: f32) -> f32 {
    let i = FALL.windows(2).position(|p| share <= p[1].0).unwrap_or(FALL.len() - 2);
    let (a, b) = (FALL[i], FALL[i + 1]);
    a.1 + (b.1 - a.1) * ((share - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
}

/// (spill, corner radius, seconds a turn takes, how much wider than tall the light is, strength)
pub fn look(shape: Shape) -> (f32, f32, f32, f32, f32) {
    match shape {
        Shape::Card => (46.0, 18.0, 15.0, 1.25, 0.66),
        Shape::Pill => (38.0, 12.0, 4.2, 2.1, 0.92),
    }
}

/// The colours of the line and of its glow, and a name for both.
pub fn colours(shape: Shape, trouble: bool) -> (Stops, Stops, &'static str) {
    match (trouble, shape) {
        (true, _) => (TROUBLE, TROUBLE, "trouble"),
        (_, Shape::Card) => (CARD, CARD_GLOW, "card"),
        (_, Shape::Pill) => (PILL, PILL_GLOW, "pill"),
    }
}

/// One pixel of the light: a disc of colour, brightest nowhere and different everywhere.
pub fn disc(stops: Stops, x: f32, y: f32) -> [f32; 4] {
    around(stops, (x - DISC / 2.0).atan2(DISC / 2.0 - y).to_degrees().rem_euclid(360.0))
}

/// One pixel of the shape the light is seen through: the edge itself, or a soft halo outside it. `n` is how large the
/// picture is, `more` how far it reaches beyond the edge and `r` the corner's radius, all in device pixels.
pub fn edge(line: bool, n: f32, more: f32, r: f32, k: f32, x: f32, y: f32) -> f32 {
    let d = outside(x - more, y - more, n - more * 2.0, n - more * 2.0, r);
    if line {
        (0.75 * k.max(1.0) + 0.5 - (d - 0.25 * k).abs()).clamp(0.0, 1.0)
    } else if d > 0.0 {
        fall(d / more)
    } else {
        0.62 * (d / (5.0 * k)).exp()
    }
}

/// The front of the opening: 1 where the light already is, falling softly to 0. `x` runs from 0 to 1.
pub fn front(x: f32) -> f32 {
    let f = ((1.0 - x) / 0.25).clamp(0.0, 1.0);
    f * f * (3.0 - 2.0 * f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_closes_its_circle() {
        for stops in [CARD, CARD_GLOW, PILL, PILL_GLOW, TROUBLE] {
            assert_eq!((stops[0].0, stops[stops.len() - 1].0), (0.0, 360.0));
            assert_eq!(around(stops, 0.0), around(stops, 360.0));
            assert!(stops.windows(2).all(|p| p[0].0 < p[1].0));
        }
        assert_eq!((fall(0.0), fall(1.0)), (0.82, 0.0));
    }
}
