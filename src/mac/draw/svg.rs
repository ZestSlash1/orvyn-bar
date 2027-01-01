//! Just enough SVG for the glyphs: paths, circles and rounded rectangles, filled or drawn as lines. macOS has no
//! public way to draw SVG from memory, and a whole library would weigh more than the rest of the program.
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    Curve([f32; 6]),
    Close,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint {
    None,
    /// The icon's own ink, `currentColor`.
    Own,
    Hex(u32),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Shape {
    pub steps: Vec<Step>,
    pub fill: Paint,
    pub fill_opacity: f32,
    pub stroke: Paint,
    pub stroke_opacity: f32,
    pub width: f32,
    pub round_ends: bool,
    pub dash: Vec<f32>,
}

pub struct Glyph {
    /// The width of the view box; every glyph is square.
    pub side: f32,
    pub shapes: Vec<Shape>,
}

type Attributes<'a> = HashMap<&'a str, &'a str>;

/// The name and the attributes of each opening tag, and for closing tags a name that starts with a slash.
fn tags(text: &str) -> Vec<(&str, Attributes<'_>, bool)> {
    let mut out = Vec::new();
    for piece in text.split('<').skip(1) {
        let Some(tag) = piece.split('>').next().filter(|t| !t.starts_with(['?', '!'])) else { continue };
        let closed = tag.ends_with('/');
        let tag = tag.trim_end_matches('/').trim();
        let (name, mut rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let mut all = HashMap::new();
        while let Some((key, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
            let Some((value, next)) = after[1..].split_once(quote) else { break };
            all.insert(key.trim(), value);
            rest = next;
        }
        out.push((name, all, closed));
    }
    out
}

/// Reads numbers as SVG writes them: `1.4-2.5.6` is three of them.
struct Numbers<'a> {
    text: &'a [u8],
    at: usize,
}

impl Numbers<'_> {
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.at += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.text.get(self.at)?;
        c.is_ascii_alphabetic().then(|| {
            self.at += 1;
            c
        })
    }

    fn next(&mut self) -> Option<f32> {
        self.skip();
        let from = self.at;
        let (mut dot, mut power) = (false, false);
        while let Some(&c) = self.text.get(self.at) {
            let first = self.at == from || matches!(self.text[self.at - 1], b'e' | b'E');
            match c {
                b'0'..=b'9' => {}
                b'+' | b'-' if first => {}
                b'.' if !dot && !power => dot = true,
                b'e' | b'E' if !power && self.at > from => power = true,
                _ => break,
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.text[from..self.at]).ok()?.parse().ok()
    }

    /// The flags of an arc are single digits that need nothing between them.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.text.get(self.at)?;
        self.at += 1;
        matches!(c, b'0' | b'1').then_some(c == b'1')
    }
}

/// An arc as SVG gives it, cut into curves of at most a quarter turn.
fn arc(out: &mut Vec<Step>, from: (f32, f32), r: (f32, f32), tilt: f32, large: bool, sweep: bool, to: (f32, f32)) {
    let (mut rx, mut ry) = (r.0.abs(), r.1.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        return out.push(Step::Line(to.0, to.1));
    }
    let (sin, cos) = tilt.to_radians().sin_cos();
    let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
    // Too small to reach: as large as it has to be.
    let grow = (x / rx).powi(2) + (y / ry).powi(2);
    if grow > 1.0 {
        (rx, ry) = (rx * grow.sqrt(), ry * grow.sqrt());
    }
    let below = (rx * y).powi(2) + (ry * x).powi(2);
    let mut c = (((rx * ry).powi(2) - below).max(0.0) / below).sqrt();
    if large == sweep {
        c = -c;
    }
    let (cx, cy) = (c * rx * y / ry, -c * ry * x / rx);
    let middle = (cos * cx - sin * cy + (from.0 + to.0) / 2.0, sin * cx + cos * cy + (from.1 + to.1) / 2.0);
    let start = ((y - cy) / ry).atan2((x - cx) / rx);
    let mut turn = ((-y - cy) / ry).atan2((-x - cx) / rx) - start;
    if sweep && turn < 0.0 {
        turn += std::f32::consts::TAU;
    } else if !sweep && turn > 0.0 {
        turn -= std::f32::consts::TAU;
    }
    let parts = (turn.abs() / std::f32::consts::FRAC_PI_2 - 1e-3).ceil().max(1.0);
    let each = turn / parts;
    let pull = 4.0 / 3.0 * (each / 4.0).tan();
    let put = |x: f32, y: f32| (middle.0 + cos * rx * x - sin * ry * y, middle.1 + sin * rx * x + cos * ry * y);
    for i in 0..parts as i32 {
        let (s0, c0) = (start + each * i as f32).sin_cos();
        let (s1, c1) = (start + each * (i + 1) as f32).sin_cos();
        let (a, b) = (put(c0 - pull * s0, s0 + pull * c0), put(c1 + pull * s1, s1 - pull * c1));
        let end = if i as f32 == parts - 1.0 { to } else { put(c1, s1) };
        out.push(Step::Curve([a.0, a.1, b.0, b.1, end.0, end.1]));
    }
}

fn path(d: &str) -> Vec<Step> {
    let mut n = Numbers { text: d.as_bytes(), at: 0 };
    let mut out = Vec::new();
    let (mut x, mut y, mut home) = (0.0, 0.0, (0.0, 0.0));
    // The second handle of the last curve, which a smooth curve mirrors.
    let mut handle: Option<(f32, f32)> = None;
    let mut command = b'M';
    loop {
        n.skip();
        if n.at >= n.text.len() {
            return out;
        }
        if let Some(c) = n.command() {
            command = c;
            if c.eq_ignore_ascii_case(&b'z') {
                out.push(Step::Close);
                (x, y, handle) = (home.0, home.1, None);
                continue;
            }
        }
        let (ox, oy) = if command.is_ascii_lowercase() { (x, y) } else { (0.0, 0.0) };
        let mut step = || -> Option<()> {
            let mut now = None;
            match command.to_ascii_uppercase() {
                b'M' => {
                    (x, y) = (ox + n.next()?, oy + n.next()?);
                    home = (x, y);
                    out.push(Step::Move(x, y));
                    // More pairs after a move are lines.
                    command = if command == b'm' { b'l' } else { b'L' };
                }
                b'L' => {
                    (x, y) = (ox + n.next()?, oy + n.next()?);
                    out.push(Step::Line(x, y));
                }
                b'H' => {
                    x = ox + n.next()?;
                    out.push(Step::Line(x, y));
                }
                b'V' => {
                    y = oy + n.next()?;
                    out.push(Step::Line(x, y));
                }
                c @ (b'C' | b'S') => {
                    let first = if c == b'C' {
                        (ox + n.next()?, oy + n.next()?)
                    } else {
                        handle.map_or((x, y), |(hx, hy)| (2.0 * x - hx, 2.0 * y - hy))
                    };
                    let second = (ox + n.next()?, oy + n.next()?);
                    (x, y) = (ox + n.next()?, oy + n.next()?);
                    out.push(Step::Curve([first.0, first.1, second.0, second.1, x, y]));
                    now = Some(second);
                }
                b'Q' => {
                    let mid = (ox + n.next()?, oy + n.next()?);
                    let from = (x, y);
                    (x, y) = (ox + n.next()?, oy + n.next()?);
                    let near = |v: f32, m: f32| v + (m - v) * 2.0 / 3.0;
                    out.push(Step::Curve([near(from.0, mid.0), near(from.1, mid.1), near(x, mid.0), near(y, mid.1), x, y]));
                }
                b'A' => {
                    let (rx, ry, tilt) = (n.next()?, n.next()?, n.next()?);
                    let (large, sweep) = (n.flag()?, n.flag()?);
                    let from = (x, y);
                    (x, y) = (ox + n.next()?, oy + n.next()?);
                    arc(&mut out, from, (rx, ry), tilt, large, sweep, (x, y));
                }
                _ => return None,
            }
            handle = now;
            Some(())
        };
        // Something this cannot read: what came before it still shows, as browsers do it.
        if step().is_none() {
            return out;
        }
    }
}

fn rectangle(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Step> {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.0 {
        return vec![Step::Move(x, y), Step::Line(x + w, y), Step::Line(x + w, y + h), Step::Line(x, y + h), Step::Close];
    }
    let mut s = vec![Step::Move(x + r, y), Step::Line(x + w - r, y)];
    let mut corner = |line: Option<(f32, f32)>, from: (f32, f32), to: (f32, f32)| {
        if let Some((x, y)) = line {
            s.push(Step::Line(x, y));
        }
        arc(&mut s, from, (r, r), 0.0, false, true, to);
    };
    corner(None, (x + w - r, y), (x + w, y + r));
    corner(Some((x + w, y + h - r)), (x + w, y + h - r), (x + w - r, y + h));
    corner(Some((x + r, y + h)), (x + r, y + h), (x, y + h - r));
    corner(Some((x, y + r)), (x, y + r), (x + r, y));
    s.push(Step::Close);
    s
}

fn circle(x: f32, y: f32, r: f32) -> Vec<Step> {
    let mut s = vec![Step::Move(x + r, y)];
    arc(&mut s, (x + r, y), (r, r), 0.0, false, true, (x - r, y));
    arc(&mut s, (x - r, y), (r, r), 0.0, false, true, (x + r, y));
    s.push(Step::Close);
    s
}

/// `rotate(angle x y)`, `translate(x y)` and `scale(k)`, as six numbers.
fn transform(text: &str) -> [f32; 6] {
    let mut all = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    for part in text.split(')') {
        let Some((name, inside)) = part.split_once('(') else { continue };
        let mut n = Numbers { text: inside.as_bytes(), at: 0 };
        let v: Vec<f32> = std::iter::from_fn(|| n.next()).collect();
        let at = |i: usize| v.get(i).copied();
        let m = match name.trim().trim_start_matches(',').trim() {
            "rotate" => {
                let (s, c) = at(0).unwrap_or(0.0).to_radians().sin_cos();
                let (x, y) = (at(1).unwrap_or(0.0), at(2).unwrap_or(0.0));
                [c, s, -s, c, x - c * x + s * y, y - s * x - c * y]
            }
            "translate" => [1.0, 0.0, 0.0, 1.0, at(0).unwrap_or(0.0), at(1).unwrap_or(0.0)],
            "scale" => [at(0).unwrap_or(1.0), 0.0, 0.0, at(1).or(at(0)).unwrap_or(1.0), 0.0, 0.0],
            _ => continue,
        };
        let a = all;
        all = [
            a[0] * m[0] + a[2] * m[1],
            a[1] * m[0] + a[3] * m[1],
            a[0] * m[2] + a[2] * m[3],
            a[1] * m[2] + a[3] * m[3],
            a[0] * m[4] + a[2] * m[5] + a[4],
            a[1] * m[4] + a[3] * m[5] + a[5],
        ];
    }
    all
}

fn moved(steps: Vec<Step>, m: [f32; 6]) -> Vec<Step> {
    let p = |x: f32, y: f32| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    steps
        .into_iter()
        .map(|s| match s {
            Step::Move(x, y) => Step::Move(p(x, y).0, p(x, y).1),
            Step::Line(x, y) => Step::Line(p(x, y).0, p(x, y).1),
            Step::Curve(a) => {
                let (b, c, d) = (p(a[0], a[1]), p(a[2], a[3]), p(a[4], a[5]));
                Step::Curve([b.0, b.1, c.0, c.1, d.0, d.1])
            }
            Step::Close => Step::Close,
        })
        .collect()
}

fn paint(text: &str) -> Paint {
    match text.strip_prefix('#') {
        Some(hex) => {
            let wide: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
            u32::from_str_radix(&wide, 16).map_or(Paint::Own, Paint::Hex)
        }
        None if text == "none" => Paint::None,
        None => Paint::Own,
    }
}

pub fn parse(text: &str) -> Glyph {
    let mut glyph = Glyph { side: 18.0, shapes: Vec::new() };
    // What the tags around a shape say counts for it too.
    let mut around: Vec<Attributes> = Vec::new();
    for (name, own, closed) in tags(text) {
        if name.starts_with('/') {
            around.pop();
            continue;
        }
        let number = |key: &str| own.get(key).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
        if name == "svg" {
            let side = own.get("viewBox").and_then(|v| v.split_whitespace().nth(2)?.parse().ok());
            glyph.side = side.unwrap_or(18.0);
        }
        let steps = match name {
            "path" => path(own.get("d").copied().unwrap_or("")),
            "circle" => circle(number("cx"), number("cy"), number("r")),
            "rect" => {
                let r = if own.contains_key("rx") { number("rx") } else { number("ry") };
                rectangle(number("x"), number("y"), number("width"), number("height"), r)
            }
            _ => Vec::new(),
        };
        if !steps.is_empty() {
            let find = |key: &str| own.get(key).or_else(|| around.iter().rev().find_map(|a| a.get(key))).copied();
            let value = |key: &str| find(key).and_then(|v| v.trim().parse::<f32>().ok());
            let steps = around.iter().chain([&own]).rev().filter_map(|a| a.get("transform")).fold(steps, |s, t| moved(s, transform(t)));
            let faded = value("opacity").unwrap_or(1.0);
            let mut n = Numbers { text: find("stroke-dasharray").unwrap_or("").as_bytes(), at: 0 };
            glyph.shapes.push(Shape {
                steps,
                fill: find("fill").map_or(Paint::Own, paint),
                fill_opacity: value("fill-opacity").unwrap_or(1.0) * faded,
                stroke: find("stroke").map_or(Paint::None, paint),
                stroke_opacity: value("stroke-opacity").unwrap_or(1.0) * faded,
                width: value("stroke-width").unwrap_or(1.0),
                round_ends: find("stroke-linecap") == Some("round"),
                dash: std::iter::from_fn(|| n.next()).collect(),
            });
        }
        if !closed {
            around.push(own);
        }
    }
    glyph
}

#[cfg(test)]
mod tests {
    use super::super::icon;
    use super::*;

    fn ends(steps: &[Step]) -> Vec<(f32, f32)> {
        steps
            .iter()
            .filter_map(|s| match s {
                Step::Move(x, y) | Step::Line(x, y) => Some((*x, *y)),
                Step::Curve(a) => Some((a[4], a[5])),
                Step::Close => None,
            })
            .collect()
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 0.01
    }

    #[test]
    fn reads_compact_paths() {
        assert_eq!(path("M1 2l.5-.5.5.5"), [Step::Move(1.0, 2.0), Step::Line(1.5, 1.5), Step::Line(2.0, 2.0)]);
        assert_eq!(ends(&path("m5 5h2v-1Zl1 1")), [(5.0, 5.0), (7.0, 5.0), (7.0, 4.0), (6.0, 6.0)]);
        // The flags of an arc may stand together.
        let a = path("M10.3 7.3a2.5 2.5 0 010 3.4");
        assert!(near(*ends(&a).last().unwrap(), (10.3, 10.7)), "{a:?}");
    }

    #[test]
    fn arcs_stay_on_their_circle() {
        for s in [circle(9.0, 9.0, 7.2), path("M9 1.8A7.2 7.2 0 1 1 1.8 9")] {
            for p in ends(&s) {
                assert!(((p.0 - 9.0).hypot(p.1 - 9.0) - 7.2).abs() < 0.01, "{p:?}");
            }
            // The middle of each curve as well, not only its ends.
            let mut from = (0.0, 0.0);
            for step in &s {
                if let Step::Curve(a) = step {
                    let mid = |i: usize, f: f32| (f + 3.0 * a[i] + 3.0 * a[i + 2] + a[i + 4]) / 8.0;
                    let m = (mid(0, from.0), mid(1, from.1));
                    assert!(((m.0 - 9.0).hypot(m.1 - 9.0) - 7.2).abs() < 0.01, "{m:?}");
                    from = (a[4], a[5]);
                } else if let Step::Move(x, y) = step {
                    from = (*x, *y);
                }
            }
        }
    }

    #[test]
    fn turns_around_a_point() {
        let g = parse(r#"<svg viewBox="0 0 18 18" fill="none" stroke="currentColor"><path d="M9 2v1" transform="rotate(90 9 9)"/></svg>"#);
        let at = ends(&g.shapes[0].steps);
        assert!(near(at[0], (16.0, 9.0)) && near(at[1], (15.0, 9.0)), "{at:?}");
        assert_eq!((g.shapes[0].fill, g.shapes[0].stroke), (Paint::None, Paint::Own));
    }

    #[test]
    fn reads_every_glyph() {
        let drawn = [icon::servers(), icon::chip(0.6, 0.4), icon::speaker(80, false), icon::speaker(0, true)];
        let more = [icon::battery(50, false), icon::battery(50, true), icon::arrow(true).into(), icon::arrow(false).into()];
        for svg in icon::all().map(String::from).chain(drawn).chain(more) {
            let g = parse(&svg);
            let shapes = ["<path", "<circle", "<rect"].map(|t| svg.matches(t).count()).iter().sum::<usize>();
            assert_eq!(g.shapes.len(), shapes, "{svg}");
            for (x, y) in g.shapes.iter().flat_map(|s| ends(&s.steps)) {
                assert!((-0.1..=g.side + 0.1).contains(&x) && (-0.1..=g.side + 0.1).contains(&y), "{x} {y} leaves {svg}");
            }
            // Every command was understood: a path ends where its last number says.
            for d in svg.split(" d=\"").skip(1).map(|d| d.split('"').next().unwrap_or("")) {
                let commands = d.bytes().filter(u8::is_ascii_alphabetic).count();
                assert!(path(d).len() >= commands, "{d}");
            }
        }
    }
}
