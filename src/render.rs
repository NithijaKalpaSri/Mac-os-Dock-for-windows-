//! Small CPU rasteriser. Pixels are premultiplied 0xAARRGGBB, the layout UpdateLayeredWindow expects.

#[derive(Clone)]
pub struct Img { pub w: usize, pub h: usize, pub px: Vec<u32> }

impl Img {
    pub fn new(w: usize, h: usize) -> Img { Img { w, h, px: vec![0; w * h] } }
}

#[inline] pub fn pack(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let q = |v: f32| (v * a * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
    (q(1.0) << 24) | (q(r) << 16) | (q(g) << 8) | q(b)
}

/// Multiply all four channels by m/256.
#[inline] pub fn mul(c: u32, m: u32) -> u32 {
    let rb = ((c & 0x00FF00FF) * m >> 8) & 0x00FF00FF;
    let ag = ((c >> 8) & 0x00FF00FF) * m & 0xFF00FF00;
    rb | ag
}

#[inline] pub fn over(dst: &mut u32, src: u32) {
    let a = src >> 24;
    if a == 0 { return }
    *dst = if a == 255 { src } else { src + mul(*dst, 256 - a - (a >> 7)) };
}

#[inline] fn lerp(a: u32, b: u32, t: u32) -> u32 {
    let f = |a: u32, b: u32| ((a * (256 - t) + b * t) >> 8) & 0x00FF00FF;
    f(a & 0x00FF00FF, b & 0x00FF00FF) | (f((a >> 8) & 0x00FF00FF, (b >> 8) & 0x00FF00FF) << 8)
}

/// Draw `img` into the square (x, y, w, h) with bilinear filtering.
pub fn blit(dst: &mut [u32], dw: usize, dh: usize, img: &Img, x: f32, y: f32, w: f32, h: f32, dim: u32) {
    let x0 = x.floor().max(0.0) as usize;
    let y0 = y.floor().max(0.0) as usize;
    let x1 = ((x + w).ceil().max(0.0) as usize).min(dw);
    let y1 = ((y + h).ceil().max(0.0) as usize).min(dh);
    let (sx, sy) = (img.w as f32 / w, img.h as f32 / h);
    let at = |ix: i32, iy: i32| -> u32 {
        if ix < 0 || iy < 0 || ix >= img.w as i32 || iy >= img.h as i32 { 0 } else { img.px[iy as usize * img.w + ix as usize] }
    };
    for py in y0..y1 {
        let v = ((py as f32 + 0.5 - y) * sy - 0.5) * 256.0;
        let v = v.floor() as i32;
        let (iy, fy) = (v >> 8, (v & 255) as u32);
        for px in x0..x1 {
            let u = (((px as f32 + 0.5 - x) * sx - 0.5) * 256.0).floor() as i32;
            let (ix, fx) = (u >> 8, (u & 255) as u32);
            let mut c = lerp(lerp(at(ix, iy), at(ix + 1, iy), fx), lerp(at(ix, iy + 1), at(ix + 1, iy + 1), fx), fy);
            if dim < 256 { c = (c & 0xFF000000) | (mul(c, dim) & 0x00FFFFFF); }
            over(&mut dst[py * dw + px], c);
        }
    }
}

/// High-quality resize: area average when shrinking, bilinear when enlarging.
pub fn resize(src: &Img, w: usize, h: usize) -> Img {
    let mut out = Img::new(w, h);
    if src.w <= w || src.h <= h {
        blit(&mut out.px, w, h, src, 0.0, 0.0, w as f32, h as f32, 256);
        return out;
    }
    let (kx, ky) = (src.w as f32 / w as f32, src.h as f32 / h as f32);
    for y in 0..h {
        let (ya, yb) = (y as f32 * ky, (y + 1) as f32 * ky);
        for x in 0..w {
            let (xa, xb) = (x as f32 * kx, (x + 1) as f32 * kx);
            let mut s = [0f32; 4];
            let mut n = 0f32;
            for sy in ya as usize..(yb.ceil() as usize).min(src.h) {
                let wy = (yb.min(sy as f32 + 1.0) - ya.max(sy as f32)).max(0.0);
                for sx in xa as usize..(xb.ceil() as usize).min(src.w) {
                    let k = wy * (xb.min(sx as f32 + 1.0) - xa.max(sx as f32)).max(0.0);
                    let c = src.px[sy * src.w + sx];
                    for i in 0..4 { s[i] += k * ((c >> (i * 8)) & 255) as f32; }
                    n += k;
                }
            }
            let mut c = 0;
            for i in 0..4 { c |= ((s[i] / n + 0.5) as u32).min(255) << (i * 8); }
            out.px[y * w + x] = c;
        }
    }
    out
}

/// Signed distance to a rounded rectangle (negative inside).
#[inline] pub fn sdf(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let qx = (px - x - w * 0.5).abs() - w * 0.5 + r;
    let qy = (py - y - h * 0.5).abs() - h * 0.5 + r;
    if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() - r } else { qx.max(qy) - r }
}

pub fn round_rect(dst: &mut [u32], dw: usize, dh: usize, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [f32; 3], a: f32) {
    for py in y.floor().max(0.0) as usize..((y + h).ceil() as usize).min(dh) {
        for px in x.floor().max(0.0) as usize..((x + w).ceil() as usize).min(dw) {
            let c = (0.5 - sdf(px as f32 + 0.5, py as f32 + 0.5, x, y, w, h, r)).clamp(0.0, 1.0);
            if c > 0.0 { over(&mut dst[py * dw + px], pack(rgb[0], rgb[1], rgb[2], a * c)); }
        }
    }
}

/// Three box passes approximate a gaussian.
pub fn blur(img: &mut Img, r: usize) {
    let (w, h) = (img.w as i32, img.h as i32);
    let r = r as i32;
    let n = (2 * r + 1) as u32;
    for _ in 0..3 {
        for pass in 0..2 {
            let src = img.px.clone();
            let (outer, inner) = if pass == 0 { (h, w) } else { (w, h) };
            let at = |o: i32, i: i32| { let i = i.clamp(0, inner - 1); (if pass == 0 { o * w + i } else { i * w + o }) as usize };
            for o in 0..outer {
                let mut s = [0u32; 4];
                for i in -r..=r { let c = src[at(o, i)]; for k in 0..4 { s[k] += (c >> (k * 8)) & 255; } }
                for i in 0..inner {
                    let mut c = 0;
                    for k in 0..4 { c |= (s[k] / n) << (k * 8); }
                    img.px[at(o, i)] = c;
                    let (add, sub) = (src[at(o, i + r + 1)], src[at(o, i - r)]);
                    for k in 0..4 { s[k] = s[k] + ((add >> (k * 8)) & 255) - ((sub >> (k * 8)) & 255); }
                }
            }
        }
    }
}

pub const MARGIN: f32 = 0.12;

/// Turn any app icon into a dock tile: `t` pixels square, plus a margin that holds the soft shadow.
pub fn tile(raw: &Img, t: usize, finished: bool) -> Img {
    let m = (t as f32 * MARGIN).round() as usize;
    let full = t + 2 * m;
    let mut face = Img::new(t, t);
    if finished {
        face = resize(raw, t, t);
    } else {
        let (mut x0, mut y0, mut x1, mut y1) = (raw.w, raw.h, 0, 0);
        for y in 0..raw.h { for x in 0..raw.w {
            if raw.px[y * raw.w + x] >> 24 > 24 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + 1); y1 = y1.max(y + 1); }
        } }
        if x1 <= x0 || y1 <= y0 { x0 = 0; y0 = 0; x1 = raw.w; y1 = raw.h; }
        let (bw, bh) = (x1 - x0, y1 - y0);
        let mut crop = Img::new(bw, bh);
        let (mut solid, mut edge, mut ne) = (0usize, [0f32; 3], 0f32);
        for y in 0..bh { for x in 0..bw {
            let c = raw.px[(y + y0) * raw.w + x + x0];
            crop.px[y * bw + x] = c;
            if c >> 24 > 200 {
                solid += 1;
                let near = x.min(bw - 1 - x) * 12 < bw || y.min(bh - 1 - y) * 12 < bh;
                if near { for k in 0..3 { edge[k] += ((c >> (16 - 8 * k)) & 255) as f32 / 255.0; } ne += 1.0; }
            }
        } }
        let ratio = bw as f32 / bh as f32;
        let plate = solid as f32 > 0.88 * (bw * bh) as f32 && ratio > 0.92 && ratio < 1.09;
        for y in 0..t {
            let k = y as f32 / t as f32;
            let c = if plate && ne > 0.0 { pack(edge[0] / ne, edge[1] / ne, edge[2] / ne, 1.0) }
                    else { pack(1.0 - 0.14 * k, 1.0 - 0.12 * k, 1.0 - 0.075 * k, 1.0) };
            face.px[y * t..(y + 1) * t].fill(c);
        }
        let s = if plate { t as f32 } else { t as f32 * 0.72 };
        let k = s / bw.max(bh) as f32;
        let (iw, ih) = if plate { (t, t) } else { (((bw as f32 * k) as usize).max(1), ((bh as f32 * k) as usize).max(1)) };
        let icon = resize(&crop, iw, ih);
        let (ox, oy) = ((t - iw) / 2, (t - ih) / 2);
        for y in 0..ih { for x in 0..iw { over(&mut face.px[(y + oy) * t + x + ox], icon.px[y * iw + x]); } }
        let (tf, r) = (t as f32, t as f32 * 0.23);
        for y in 0..t { for x in 0..t {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5, 0.0, 0.0, tf, tf, r);
            let p = &mut face.px[y * t + x];
            let rim = (1.0 - (d + tf * 0.018).abs() / (tf * 0.018)).clamp(0.0, 1.0);
            over(p, pack(1.0, 1.0, 1.0, rim * (0.5 - 0.38 * y as f32 / tf)));
            *p = mul(*p, ((0.5 - d).clamp(0.0, 1.0) * 256.0) as u32);
        } }
    }
    let mut out = Img::new(full, full);
    let drop = (t as f32 * 0.035) as usize;
    for y in 0..t { for x in 0..t {
        out.px[(y + m + drop) * full + x + m] = ((face.px[y * t + x] >> 24) * 90 / 255) << 24;
    } }
    blur(&mut out, (t / 40).max(1));
    for y in 0..t { for x in 0..t { over(&mut out.px[(y + m) * full + x + m], face.px[y * t + x]); } }
    out
}
