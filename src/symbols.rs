//! Top bar symbols, drawn from simple shapes so they stay sharp at every display scale.
//! Coordinates are 96-dpi units; each symbol sits in a box 18 units high.
use crate::render::{sdf, Img};

pub const H: f32 = 18.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol { Mark, Chevron, Speaker(u8), Wifi, Wired, Offline, Controls, BatteryFrame, BatteryFill(u8), Bolt }

/// Distance to a line with round ends.
fn line(x: f32, y: f32, a: (f32, f32), b: (f32, f32), half: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((x - a.0 - t * dx).powi(2) + (y - a.1 - t * dy).powi(2)).sqrt() - half
}
fn disc(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 { ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r }
/// Distance to a polygon.
fn poly(x: f32, y: f32, p: &[(f32, f32)]) -> f32 {
    let (mut d, mut inside) = (f32::MAX, false);
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        d = d.min(line(x, y, a, b, 0.0));
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 { inside = !inside; }
    }
    if inside { -d } else { d }
}
/// A ring segment opening `half` radians either side of `dir`.
fn arc(x: f32, y: f32, c: (f32, f32), r: f32, thick: f32, dir: f32, half: f32) -> f32 {
    let (dx, dy) = (x - c.0, y - c.1);
    let mut a = dy.atan2(dx) - dir;
    while a > std::f32::consts::PI { a -= std::f32::consts::TAU }
    while a < -std::f32::consts::PI { a += std::f32::consts::TAU }
    let a = a.clamp(-half, half) + dir;
    disc(x, y, c.0 + a.cos() * r, c.1 + a.sin() * r, thick * 0.5)
}

pub fn width(s: Symbol) -> f32 {
    match s { Symbol::Mark => 16.0, Symbol::Chevron => 11.0, Symbol::Speaker(_) => 20.0, Symbol::Wifi | Symbol::Offline => 18.0, Symbol::Wired => 20.0, Symbol::Controls => 17.0, _ => 26.0 }
}

const BOLT: [(f32, f32); 6] = [(12.9, 1.8), (7.2, 9.9), (11.0, 9.9), (9.6, 16.2), (15.4, 7.9), (11.6, 7.9)];

pub fn draw(sym: Symbol, scale: f32) -> Img {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
    let (w, h) = ((width(sym) * scale).ceil() as usize, (H * scale).ceil() as usize);
    let mut img = Img::new(w, h);
    let k = |d: f32| (0.5 - d * scale).clamp(0.0, 1.0);
    let fan = |x: f32, y: f32| {
        let c = (9.0, 14.6);
        let (dx, dy) = (x - c.0, y - c.1);
        // Bands cut out of a quarter circle, so the ends are straight like a fan.
        let wedge = (dx.abs() + dy) * std::f32::consts::FRAC_1_SQRT_2;
        let r = (dx * dx + dy * dy).sqrt();
        let band = |a: f32, b: f32| (r - b).max(a - r);
        band(-1.0, 3.3).min(band(5.1, 7.5)).min(band(9.3, 11.7)).max(wedge)
    };
    for py in 0..h { for px in 0..w {
        let (x, y) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
        let a = match sym {
            Symbol::Mark => { let q = |cx: f32, cy: f32| sdf(x, y, cx, cy, 6.4, 6.4, 2.0); k(q(1.0, 2.0).min(q(8.6, 2.0)).min(q(1.0, 9.6)).min(q(8.6, 9.6))) }
            Symbol::Chevron => k(line(x, y, (1.6, 7.2), (5.5, 11.1), 0.85).min(line(x, y, (5.5, 11.1), (9.4, 7.2), 0.85))),
            Symbol::Speaker(n) => {
                let body = poly(x, y, &[(1.6, 6.7), (4.2, 6.7), (8.0, 3.5), (8.0, 14.5), (4.2, 11.3), (1.6, 11.3)]) - 0.6;
                let mut c = k(body);
                if n == 0 {
                    let cut = line(x, y, (1.8, 2.8), (15.2, 16.0), 1.9);
                    c = c * (1.0 - k(cut)) + k(line(x, y, (2.4, 3.0), (15.0, 15.6), 0.75));
                } else {
                    for i in 1..=3u8 {
                        let on = if i <= n { 1.0 } else { 0.32 };
                        c = c.max(on * k(arc(x, y, (8.2, 9.0), 0.6 + 3.0 * i as f32, 1.5, 0.0, FRAC_PI_4 * 0.98)));
                    }
                }
                c
            }
            Symbol::Wifi => k(fan(x, y)),
            Symbol::Offline => (0.38 * k(fan(x, y)) * (1.0 - k(line(x, y, (3.4, 3.0), (15.0, 15.6), 1.9)))).max(k(line(x, y, (3.4, 3.0), (15.0, 15.6), 0.75))),
            Symbol::Wired => {
                let l = line(x, y, (5.0, 5.0), (1.4, 9.0), 0.85).min(line(x, y, (1.4, 9.0), (5.0, 13.0), 0.85));
                let r = line(x, y, (15.0, 5.0), (18.6, 9.0), 0.85).min(line(x, y, (18.6, 9.0), (15.0, 13.0), 0.85));
                k(l.min(r).min(disc(x, y, 6.8, 9.0, 1.05)).min(disc(x, y, 10.0, 9.0, 1.05)).min(disc(x, y, 13.2, 9.0, 1.05)))
            }
            Symbol::Controls => {
                // Two switches: one on, one off.
                let on = sdf(x, y, 1.0, 2.4, 15.0, 6.0, 3.0);
                let off = sdf(x, y, 1.6, 10.2, 13.8, 4.8, 2.4).abs() - 0.6;
                (k(on) * (1.0 - k(disc(x, y, 13.0, 5.4, 1.9)))).max(k(off)).max(k(disc(x, y, 4.0, 12.6, 1.6)))
            }
            Symbol::BatteryFrame => (0.5 * k(sdf(x, y, 0.9, 3.4, 21.2, 11.2, 3.6).abs() - 0.5)).max(0.55 * k(arc(x, y, (21.6, 9.0), 2.0, 1.5, 0.0, FRAC_PI_2 * 0.55))),
            Symbol::BatteryFill(p) => k(sdf(x, y, 2.9, 5.4, 17.2, 7.2, 1.9)) * k(x - 2.9 - 17.2 * p.clamp(4, 100) as f32 / 100.0),
            Symbol::Bolt => k(poly(x, y, &BOLT) - 0.2),
        };
        img.px[py * w + px] = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32 * 0x01010101;
    } }
    img
}

/// Clears a gap around the lightning bolt so it reads against the battery.
pub fn carve_bolt(img: &mut Img, scale: f32) {
    for py in 0..img.h { for px in 0..img.w {
        let (x, y) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
        let keep = 1.0 - (0.5 - (poly(x, y, &BOLT) - 1.3) * scale).clamp(0.0, 1.0);
        let p = &mut img.px[py * img.w + px];
        *p = crate::render::mul(*p, (keep * 256.0) as u32);
    } }
}
