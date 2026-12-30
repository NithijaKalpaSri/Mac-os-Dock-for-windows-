//! A memory bitmap that windows are drawn into, plus cached text.
use crate::{icons, render::*};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Surface { pub dc: HDC, bmp: HBITMAP, blank: HGDIOBJ, px: *mut u32, pub w: usize, pub h: usize }

impl Surface {
    pub fn new() -> Surface { Surface { dc: unsafe { CreateCompatibleDC(None) }, bmp: HBITMAP::default(), blank: HGDIOBJ::default(), px: std::ptr::null_mut(), w: 0, h: 0 } }
    pub fn resize(&mut self, w: usize, h: usize) {
        if w == self.w && h == self.h || w == 0 || h == 0 { return }
        unsafe {
            let mut bits = std::ptr::null_mut();
            if let Ok(b) = CreateDIBSection(self.dc, &icons::bmi(w as i32, h as i32), DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(self.dc, b);
                if self.bmp.is_invalid() { self.blank = old; } else { let _ = DeleteObject(self.bmp); }
                self.bmp = b; self.px = bits as *mut u32; self.w = w; self.h = h;
            }
        }
    }
    /// Give the pixels back to Windows while the window is closed.
    pub fn free(&mut self) {
        if self.bmp.is_invalid() { return }
        unsafe { SelectObject(self.dc, self.blank); let _ = DeleteObject(self.bmp); }
        self.bmp = HBITMAP::default(); self.px = std::ptr::null_mut(); self.w = 0; self.h = 0;
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        if self.px.is_null() { return &mut [] }
        unsafe { std::slice::from_raw_parts_mut(self.px, self.w * self.h) }
    }
    pub fn present_layered(&self, h: HWND, x: i32, y: i32) {
        let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        unsafe { let _ = UpdateLayeredWindow(h, None, Some(&POINT { x, y }), Some(&SIZE { cx: self.w as i32, cy: self.h as i32 }), self.dc, Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA); }
    }
    pub fn present(&self, h: HWND) {
        unsafe { let dc = GetDC(h); let _ = BitBlt(dc, 0, 0, self.w as i32, self.h as i32, self.dc, 0, 0, SRCCOPY); ReleaseDC(h, dc); }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face { Text, Bold, Glyph }

#[derive(Default)]
pub struct TextCache(HashMap<(String, i32, Face), Rc<Img>>);
impl TextCache {
    pub fn get(&mut self, s: &str, px: i32, f: Face) -> Rc<Img> {
        if self.0.len() > 600 { self.0.clear(); }
        self.0.entry((s.to_string(), px, f)).or_insert_with(|| Rc::new(icons::text(s, px, f))).clone()
    }
    /// Shorten with an ellipsis until it fits.
    pub fn fit(&mut self, s: &str, px: i32, f: Face, max: usize) -> Rc<Img> {
        let full = self.get(s, px, f);
        if full.w <= max { return full }
        let n = s.chars().count();
        let mut keep = (n * max / full.w).min(n);
        loop {
            let t: String = s.chars().take(keep).collect::<String>().trim_end().to_string() + "…";
            let m = self.get(&t, px, f);
            if m.w <= max || keep == 0 { return m }
            keep -= 1;
        }
    }
    pub fn clear(&mut self) { self.0 = HashMap::new(); }
}

pub fn stamp(buf: &mut [u32], w: usize, h: usize, m: &Img, x: i32, y: i32, rgb: [f32; 3], a: f32) {
    let c = pack(rgb[0], rgb[1], rgb[2], a);
    for ty in 0..m.h as i32 { for tx in 0..m.w as i32 {
        let (px, py) = (x + tx, y + ty);
        if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 { continue }
        let k = m.px[ty as usize * m.w + tx as usize] >> 24;
        if k > 0 { over(&mut buf[py as usize * w + px as usize], mul(c, k + (k >> 7))); }
    } }
}
