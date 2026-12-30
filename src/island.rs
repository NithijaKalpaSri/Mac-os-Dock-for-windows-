//! The music island: a black tab in the middle of the top bar that exists only while something plays.
use crate::{bar, media::{self, Ask, Now}, render::*, surface::*, system::hwnd, Event, QUEUE};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;

const OPEN_W: f32 = 330.0;
const FPS_MS: u32 = 83; // the dancing bars
const BARS: usize = 1; // timers
const HOVER: usize = 2;
const HOLD: usize = 3;

#[derive(Clone, Copy)]
pub enum Ev { /** screen position */ Move(i32, i32), Click(i32, i32), Leave, Bars, Hover, Hold }

pub struct Island {
    h: HWND, sf: Surface, text: TextCache, scale: f32, mon: RECT, now: Option<Now>, art: Option<(u64, Img, Img)>, tint: [f32; 3],
    /// 0 gone, 1 fully down
    show: f32, show_to: f32,
    /// 0 small, 1 open
    open: f32, open_to: f32,
    last: Instant, opened: Instant, inside: bool, hidden: bool, still: bool, hot: Option<u8>, start: Instant, pub dirty: bool,
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let push = |e| QUEUE.with(|q| q.borrow_mut().push(Event::Island(e)));
    let at = || { let mut p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: (l.0 >> 16 & 0xFFFF) as i16 as i32 }; let _ = ClientToScreen(h, &mut p); p };
    match m {
        WM_MOUSEMOVE => { let p = at(); push(Ev::Move(p.x, p.y)) }
        WM_LBUTTONUP => { let p = at(); push(Ev::Click(p.x, p.y)) }
        WM_MOUSELEAVE => push(Ev::Leave),
        WM_TIMER if w.0 == BARS => push(Ev::Bars),
        WM_TIMER => { let _ = KillTimer(h, w.0); push(if w.0 == HOVER { Ev::Hover } else { Ev::Hold }) }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => QUEUE.with(|q| q.borrow_mut().push(Event::Quit)),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

fn time(s: f64) -> String { let s = s as u64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

impl Island {
    pub fn new(mon: RECT, scale: f32) -> Island {
        let h = crate::window(w!("MayDockIsland"), w!("Dock music"), WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_POPUP, Some(proc), mon.left, mon.top, 10, 10);
        let mut on = BOOL(1);
        unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
        let t = Instant::now();
        Island { h, sf: Surface::new(), text: TextCache::default(), scale, mon, now: None, art: None, tint: [1.0; 3], show: 0.0, show_to: 0.0, open: 0.0, open_to: 0.0, last: t, opened: t, inside: false, hidden: false, still: !on.as_bool(), hot: None, start: t, dirty: false }
    }
    pub fn place(&mut self, mon: RECT, scale: f32) {
        if scale != self.scale { self.text.clear(); self.art = None; }
        self.mon = mon; self.scale = scale;
        self.dress(); self.dirty = true;
    }
    fn timer(&self, id: usize, ms: u32) { unsafe { if ms == 0 { let _ = KillTimer(self.h, id); } else { SetTimer(self.h, id, ms, None); } } }
    fn go(&mut self, show: f32, open: f32) {
        if (show, open) == (self.show_to, self.open_to) { return }
        if !self.moving() { self.last = Instant::now(); }
        if open > self.open_to { self.opened = Instant::now(); }
        self.show_to = show; self.open_to = open; self.dirty = true;
    }
    /// Something about the music changed.
    pub fn refresh(&mut self) {
        match media::now() {
            Some(n) => {
                // A song that was already paused when Dock started is not worth showing.
                if !n.playing && self.show_to == 0.0 { return }
                let play = n.playing;
                self.now = Some(n);
                self.dress();
                if play { self.timer(HOLD, 0); self.go(1.0, self.open_to); } else { self.timer(HOLD, 5000); }
            }
            // Players briefly vanish between two songs.
            None => if self.show_to > 0.0 { if let Some(n) = &mut self.now { n.playing = false; } self.timer(HOLD, 1200); }
        }
        self.pulse(); self.dirty = true;
    }
    /// Hidden along with the top bar for games and full screen.
    pub fn conceal(&mut self, on: bool) { if on != self.hidden { self.hidden = on; self.pulse(); self.dirty = true; if on { unsafe { let _ = ShowWindow(self.h, SW_HIDE); } } } }
    fn pulse(&self) {
        let play = self.now.as_ref().map_or(false, |n| n.playing) && self.show_to > 0.0 && !self.hidden;
        self.timer(BARS, if !play { 0 } else if self.still { 1000 } else { FPS_MS });
    }
    /// Prepare the cover in both sizes, and a light colour taken from it.
    fn dress(&mut self) {
        let Some(n) = &self.now else { return };
        if self.art.as_ref().map(|a| a.0) == Some(n.art_id) { return }
        let s = self.scale;
        self.tint = [0.93, 0.58, 0.69];
        let Some(a) = &n.art else { self.art = None; return };
        let cut = |d: f32, r: f32| {
            let t = (d * s).round() as usize;
            let mut i = resize(a, t, t);
            for y in 0..t { for x in 0..t { let c = (0.5 - sdf(x as f32 + 0.5, y as f32 + 0.5, 0.0, 0.0, t as f32, t as f32, r * s)).clamp(0.0, 1.0); let p = &mut i.px[y * t + x]; *p = mul(*p, (c * 256.0) as u32); } }
            i
        };
        let (mut sum, mut all) = ([0.0f32; 3], 0.01f32);
        for p in &a.px {
            let c = [p >> 16 & 255, p >> 8 & 255, p & 255].map(|v| v as f32 / 255.0);
            let k = c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]) + 0.01;
            for i in 0..3 { sum[i] += c[i] * k; } all += k;
        }
        let c = sum.map(|v| v / all);
        let top = c[0].max(c[1]).max(c[2]).max(0.05);
        self.tint = c.map(|v| mix(v / top, 1.0, 0.25));
        self.art = Some((n.art_id, cut(20.0, 5.0), cut(46.0, 9.0)));
    }
    fn timed(&self) -> bool { self.now.as_ref().map_or(false, |n| n.end > 0.5) }
    /// Width, height and corner radius at this moment.
    fn shape(&mut self) -> (f32, f32, f32) {
        let s = self.scale;
        let label = self.label();
        let small = (label.w as f32 / s + 72.0).max(110.0);
        (mix(small, OPEN_W, self.open) * s, mix(bar::HEIGHT, if self.timed() { 132.0 } else { 112.0 }, self.open) * s, mix(13.0, 24.0, self.open) * s)
    }
    fn label(&mut self) -> std::rc::Rc<Img> {
        let t = self.now.as_ref().map(|n| if n.artist.is_empty() { n.title.clone() } else { format!("{} - {}", n.title, n.artist) }).unwrap_or_default();
        self.text.fit(&t, (12.0 * self.scale) as i32, Face::Bold, (164.0 * self.scale) as usize)
    }
    fn centre(&self) -> f32 { (self.mon.left + self.mon.right) as f32 * 0.5 }
    fn buttons_y(&self) -> f32 { if self.timed() { 106.0 } else { 86.0 } }
    fn button(&self, x: i32, y: i32) -> Option<u8> {
        if self.open_to < 0.5 { return None }
        let (dx, dy) = ((x as f32 - self.centre()) / self.scale, (y - self.mon.top) as f32 / self.scale - self.buttons_y());
        if dy.abs() > 18.0 { return None }
        [-54.0f32, 0.0, 54.0].iter().position(|c| (dx - c).abs() < 24.0).map(|i| i as u8)
    }
    pub fn handle(&mut self, e: Ev) {
        match e {
            Ev::Move(x, y) => {
                let b = self.button(x, y);
                if b != self.hot { self.hot = b; self.dirty = true; }
                if !self.inside { self.inside = true; crate::track_leave(self.h); self.timer(HOVER, 250); }
            }
            Ev::Leave => { self.inside = false; if self.hot.take().is_some() { self.dirty = true; } self.timer(HOVER, 350); }
            Ev::Hover => {
                // The window changes size as it opens, so ask where the pointer really is.
                let mut p = POINT::default();
                unsafe { let _ = GetCursorPos(&mut p); }
                let (w, h, _) = self.shape();
                let on = (p.x as f32 - self.centre()).abs() <= w * 0.5 && p.y >= self.mon.top && ((p.y - self.mon.top) as f32) < h;
                self.inside = on;
                if on { crate::track_leave(self.h); }
                self.go(self.show_to, on as u8 as f32);
            }
            Ev::Click(x, y) => match self.button(x, y) {
                Some(0) => media::ask(Ask::Prev),
                Some(1) => { media::ask(Ask::Toggle); }
                Some(_) => media::ask(Ask::Next),
                None if self.open_to < 0.5 => { self.timer(HOVER, 0); self.go(self.show_to, 1.0) }
                // Opened by hovering a moment before the click landed: leave it open.
                None => if self.opened.elapsed() > Duration::from_millis(600) { self.timer(HOVER, 0); self.go(self.show_to, 0.0) }
            },
            Ev::Bars => self.dirty = true,
            // Paused for a while. Someone pointing at it may be about to press play.
            Ev::Hold => if self.inside { self.timer(HOLD, 2000) } else { self.go(0.0, 0.0); self.pulse(); }
        }
    }
    pub fn moving(&self) -> bool { !self.hidden && (self.show != self.show_to || self.open != self.open_to) }
    pub fn step(&mut self) {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let k = 1.0 - (-dt * 16.0).exp();
        self.show += (self.show_to - self.show) * k;
        self.open += (self.open_to - self.open) * k;
        if (self.show - self.show_to).abs() < 0.004 { self.show = self.show_to; }
        if (self.open - self.open_to).abs() < 0.002 { self.open = self.open_to; }
        self.dirty = true;
    }
    pub fn paint(&mut self) {
        self.dirty = false;
        if self.hidden { return }
        if self.show == 0.0 && self.show_to == 0.0 {
            unsafe { let _ = ShowWindow(self.h, SW_HIDE); }
            self.sf.free(); self.text.clear(); self.now = None; self.art = None;
            return
        }
        let Some(n) = self.now.clone() else { return };
        let s = self.scale;
        let (sw, sh, r) = self.shape();
        let drop = (1.0 - self.show) * sh;
        let (w, h) = (sw.ceil() as usize + 1, sh.ceil() as usize);
        let x0 = (w as f32 - sw) * 0.5;
        let px = |v: f32| (v * s) as i32;
        let (small, big) = ((1.0 - self.open * 2.5).clamp(0.0, 1.0), ((self.open - 0.45) / 0.55).clamp(0.0, 1.0));
        let white = [1.0; 3];
        let grey = [0.7; 3];
        let label = self.label();
        let note = self.text.get("\u{EC4F}", px(13.0), Face::Glyph);
        let title = self.text.fit(&n.title, px(14.0), Face::Bold, (OPEN_W * s - 140.0 * s) as usize);
        let by = if n.artist.is_empty() || n.app.is_empty() { format!("{}{}", n.artist, if n.title == n.app { "" } else { &n.app }) } else { format!("{} - {}", n.artist, n.app) };
        let by = self.text.fit(&by, px(12.0), Face::Text, (OPEN_W * s - 140.0 * s) as usize);
        let keys = [("\u{E892}", n.prev), (if n.playing { "\u{E769}" } else { "\u{F5B0}" }, true), ("\u{E893}", n.next)].map(|(g, on)| (self.text.get(g, px(20.0), Face::Glyph), on));
        let pos = n.position();
        // Tabular enough: these are redrawn once a second, so keep them out of the cache.
        let times = (big > 0.0 && n.end > 0.5).then(|| [pos, n.end].map(|t| crate::icons::text(&time(t), px(11.0), Face::Text)));
        self.sf.resize(w, h);
        let (tint, hot, by_y, clock) = (self.tint, self.hot, self.buttons_y(), self.start.elapsed().as_secs_f32());
        let bars = |buf: &mut [u32], right: f32, mid: f32, a: f32| for i in 0..4 {
            let t = clock * (5.1 + i as f32 * 1.37) + i as f32 * 1.9;
            let v = if !n.playing { 0.0 } else if self.still { [0.5, 1.0, 0.7, 0.4][i] } else { (t.sin() * 0.5 + 0.5) * 0.7 + ((t * 0.43).sin() * 0.5 + 0.5) * 0.3 };
            let bh = (4.0 + 10.0 * v) * s;
            round_rect(buf, w, h, right - (17.5 - i as f32 * 4.75) * s, mid - bh * 0.5, 2.75 * s, bh, 1.3 * s, if n.playing { tint } else { grey }, a);
        };
        let art = &self.art;
        let buf = self.sf.pixels();
        if buf.len() != w * h { return }
        buf.fill(0xFF000000);
        let cover = |buf: &mut [u32], big: bool, x: f32, y: f32, a: f32| {
            let d = if big { 46.0 } else { 20.0 } * s;
            match art {
                Some((_, sm, bg)) => { let i = if big { bg } else { sm }; let m = (a * 256.0) as u32; for ty in 0..i.h { for tx in 0..i.w { let (gx, gy) = (x.round() as usize + tx, y.round() as usize + ty); if gx < w && gy < h { over(&mut buf[gy * w + gx], mul(i.px[ty * i.w + tx], m)); } } } }
                None => { round_rect(buf, w, h, x, y, d, d, if big { 9.0 } else { 5.0 } * s, [0.25, 0.26, 0.3], a); stamp(buf, w, h, &note, (x + (d - note.w as f32) * 0.5) as i32, (y + (d - note.h as f32) * 0.5) as i32, white, a); }
            }
        };
        if small > 0.0 {
            let mid = bar::HEIGHT * s * 0.5;
            cover(buf, false, x0 + 10.0 * s, mid - 10.0 * s, small);
            stamp(buf, w, h, &label, (x0 + 38.0 * s) as i32, (mid - label.h as f32 * 0.5) as i32, if n.playing { white } else { grey }, small);
            bars(buf, x0 + sw - 10.0 * s, mid, small);
        }
        if big > 0.0 {
            // Laid out from the middle, so nothing slides while the shape grows.
            let l = w as f32 * 0.5 - OPEN_W * 0.5 * s;
            let rt = l + OPEN_W * s;
            cover(buf, true, (l + 16.0 * s).max(0.0), 12.0 * s, big);
            stamp(buf, w, h, &title, (l + 74.0 * s) as i32, (35.0 * s) as i32 - title.h as i32, white, big);
            stamp(buf, w, h, &by, (l + 74.0 * s) as i32, (36.0 * s) as i32, grey, big);
            bars(buf, rt - 18.0 * s, 35.0 * s, big);
            if let Some([a, b]) = &times {
                let y = 74.0 * s;
                stamp(buf, w, h, a, (l + 16.0 * s) as i32, (y - a.h as f32 * 0.5) as i32, grey, big);
                stamp(buf, w, h, b, (rt - 16.0 * s) as i32 - b.w as i32, (y - b.h as f32 * 0.5) as i32, grey, big);
                let side = a.w.max(b.w) as f32 + 25.0 * s;
                let (bx, bw) = (l + side, OPEN_W * s - side * 2.0);
                round_rect(buf, w, h, bx, y - 2.0 * s, bw, 4.0 * s, 2.0 * s, [0.27; 3], big);
                round_rect(buf, w, h, bx, y - 2.0 * s, (bw * (pos / n.end) as f32).max(4.0 * s), 4.0 * s, 2.0 * s, white, big);
            }
            for (i, (g, on)) in keys.iter().enumerate() {
                let (cx, cy) = (w as f32 * 0.5 + (i as f32 - 1.0) * 54.0 * s, by_y * s);
                if hot == Some(i as u8) && *on { round_rect(buf, w, h, cx - 20.0 * s, cy - 17.0 * s, 40.0 * s, 34.0 * s, 9.0 * s, white, 0.14 * big); }
                stamp(buf, w, h, g, (cx - g.w as f32 * 0.5).round() as i32, (cy - g.h as f32 * 0.5).round() as i32, white, if *on { big } else { big * 0.35 });
            }
        }
        // Slide out of the top edge, and cut everything to the rounded tab.
        let shift = drop.round() as usize;
        if shift > 0 { let keep = h.saturating_sub(shift); buf.copy_within(shift * w..shift * w + keep * w, 0); buf[keep * w..].fill(0); }
        for y in 0..h.saturating_sub(shift) { for x in 0..w {
            let c = (0.5 - sdf(x as f32 + 0.5, (y + shift) as f32 + 0.5, x0, -r * 2.0, sw, sh + r * 2.0, r)).clamp(0.0, 1.0);
            if c < 1.0 { let p = &mut buf[y * w + x]; *p = mul(*p, (c * 256.0) as u32); }
        } }
        let left = (self.centre() - w as f32 * 0.5).round() as i32;
        self.sf.present_layered(self.h, left, self.mon.top);
        unsafe { if !IsWindowVisible(self.h).as_bool() { let _ = SetWindowPos(self.h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); } }
    }
    pub fn close(&mut self) { self.sf.free(); unsafe { let _ = DestroyWindow(self.h); } self.h = hwnd(0); }
}
