//! The slim bar along the top: launcher button, active app, network, volume, battery, clock.
use crate::{render::*, surface::*, symbols::{self, Symbol}, system, Event, QUEUE};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const HEIGHT: f32 = 30.0;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone { Launcher, Tray, Pin(u8), Volume, Battery, Network, Controls, Clock }

#[derive(Clone, PartialEq, Default)]
struct State { net: u8, volume: u8, battery: Option<(u8, bool)>, clock: String }

pub struct Bar {
    pub h: HWND, sf: Surface, text: TextCache, scale: f32, pub mon: RECT, back: Vec<u32>, wall: Option<Img>,
    zones: Vec<(f32, f32, Zone)>, state: State, drawn: std::collections::HashMap<(Symbol, bool), std::rc::Rc<Img>>, audio: Option<IAudioEndpointVolume>, ticks: u32, pins: Vec<(crate::tray::Icon, std::rc::Rc<Img>)>, hover: Option<Zone>,
}

pub unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let push = |e| QUEUE.with(|q| q.borrow_mut().push(e));
    let x = (l.0 & 0xFFFF) as i16 as f32;
    match m {
        WM_LBUTTONUP => push(Event::BarClick(x)),
        WM_RBUTTONUP => push(Event::BarMenu(x)),
        WM_MOUSEMOVE => push(Event::BarMove(x)),
        windows::Win32::UI::Controls::WM_MOUSELEAVE => push(Event::BarMove(-1.0)),
        WM_MOUSEWHEEL => push(Event::BarWheel((w.0 >> 16) as i16 as f32 / 120.0)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        crate::MSG_APPBAR if w.0 == 1 => push(Event::Reposition),
        WM_CLOSE => push(Event::Quit),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

impl Bar {
    pub fn new(mon: RECT, scale: f32) -> Bar {
        let h = crate::window(w!("MayDockBar"), w!("Dock top bar"), WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_POPUP, Some(proc), mon.left, mon.top, 10, 10);
        system::register_edge(h, crate::MSG_APPBAR);
        let mut b = Bar { h, sf: Surface::new(), text: TextCache::default(), scale, mon, back: vec![], wall: None, zones: vec![], state: Default::default(), drawn: Default::default(), audio: None, ticks: 0, pins: vec![], hover: None };
        b.place(mon, scale);
        b
    }
    pub fn place(&mut self, mon: RECT, scale: f32) {
        if scale != self.scale { self.text.clear(); self.drawn.clear(); }
        self.mon = mon; self.scale = scale;
        let need = (HEIGHT * scale) as i32;
        let r = system::reserve_edge(self.h, ABE_TOP, mon, need);
        self.sf.resize((r.right - r.left) as usize, need as usize);
        self.mon.top = r.top;
        self.backdrop();
        self.state = Default::default();
        self.update();
    }
    pub fn wallpaper(&mut self, img: Option<&Img>) { self.wall = img.cloned(); self.backdrop(); self.paint(); }
    pub fn retheme(&mut self) { self.backdrop(); self.paint(); }
    fn backdrop(&mut self) {
        let (w, h) = (self.sf.w, self.sf.h);
        self.back = vec![0xFF2A2F45; w * h];
        if let Some(i) = &self.wall { blit(&mut self.back, w, h, i, 0.0, 0.0, w as f32, (self.mon.bottom - self.mon.top) as f32, 256); }
        if !crate::theme::dark_shell() {
            for p in &mut self.back { *p |= 0xFF000000; over(p, pack(0.95, 0.955, 0.98, 0.72)); }
            return
        }
        for p in &mut self.back { *p = 0xFF000000 | (mul(*p, 150) & 0xFFFFFF); over(p, pack(0.06, 0.07, 0.14, 0.25)); }
    }
    fn volume(&mut self) -> Option<IAudioEndpointVolume> {
        if self.audio.is_none() || self.ticks % 15 == 0 {
            self.audio = unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).and_then(|e| e.GetDefaultAudioEndpoint(eRender, eMultimedia)).and_then(|d| d.Activate(CLSCTX_ALL, None)).ok() };
        }
        self.audio.clone()
    }
    /// Read the current state and repaint only if something visible changed.
    pub fn update(&mut self) {
        unsafe {
            let vol = match self.volume().map(|v| (v.GetMute(), v.GetMasterVolumeLevelScalar())) {
                Some((Ok(m), Ok(l))) => if m.as_bool() { 0 } else { (l * 3.0).ceil().min(3.0) as u8 },
                _ => { self.audio = None; 0 }
            };
            let mut idx = 0;
            let mut row = MIB_IFROW::default();
            let net = if GetBestInterface(0x08080808, &mut idx) == 0 { row.dwIndex = idx; if GetIfEntry(&mut row) == 0 && row.dwType == 71 { 0 } else { 1 } } else { 2 };
            let mut p = SYSTEM_POWER_STATUS::default();
            let _ = GetSystemPowerStatus(&mut p);
            let bat = (p.BatteryLifePercent <= 100).then_some((p.BatteryLifePercent, p.ACLineStatus == 1));
            let (mut d, mut t) = ([0u16; 80], [0u16; 80]);
            let dn = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, w!("ddd d MMM"), Some(&mut d), PCWSTR::null());
            let tn = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut t));
            let clock = format!("{}   {}", String::from_utf16_lossy(&d[..(dn - 1).max(0) as usize]), String::from_utf16_lossy(&t[..(tn - 1).max(0) as usize]));
            self.ticks = self.ticks.wrapping_add(1);
            let s = State { net, volume: vol, battery: bat, clock };
            if s != self.state { self.state = s; self.paint(); }
        }
    }
    fn symbol(&mut self, k: Symbol, carved: bool) -> std::rc::Rc<Img> {
        let s = self.scale;
        self.drawn.entry((k, carved)).or_insert_with(|| { let mut i = symbols::draw(k, s); if carved { symbols::carve_bolt(&mut i, s); } std::rc::Rc::new(i) }).clone()
    }
    pub fn paint(&mut self) {
        let (w, h, s) = (self.sf.w, self.sf.h, self.scale);
        if self.back.len() != w * h || w == 0 { return }
        if self.drawn.len() > 60 { self.drawn.clear(); }
        let ink = if crate::theme::dark_shell() { [1.0; 3] } else { [0.08, 0.085, 0.11] };
        let tp = (13.0 * s) as i32;
        let st = self.state.clone();
        let mut art: Vec<(std::rc::Rc<Img>, f32, [f32; 3])> = vec![];
        let mut colour: Vec<(std::rc::Rc<Img>, f32)> = vec![];
        let mut z = vec![];
        // Left: the launcher mark.
        let mark = self.symbol(Symbol::Mark, false);
        let gx = 16.0 * s;
        z.push((gx - 10.0 * s, gx + mark.w as f32 + 10.0 * s, Zone::Launcher));
        art.push((mark, gx, ink));
        // Right: laid out from the clock inwards.
        let pad = 8.0 * s;
        let clock = self.text.get(&st.clock, tp, Face::Text);
        let mut x = w as f32 - 14.0 * s - clock.w as f32;
        z.push((x - pad, w as f32, Zone::Clock));
        art.push((clock, x, ink));
        let net = [Symbol::Wifi, Symbol::Wired, Symbol::Offline][st.net.min(2) as usize];
        for (k, zone) in [(Symbol::Controls, Zone::Controls), (net, Zone::Network)] {
            let m = self.symbol(k, false);
            x -= 2.0 * pad + m.w as f32;
            z.push((x - pad, x + m.w as f32 + pad, zone));
            art.push((m, x, ink));
        }
        if let Some((p, charging)) = st.battery {
            let right = x - pad;
            let frame = self.symbol(Symbol::BatteryFrame, charging);
            let fill = self.symbol(Symbol::BatteryFill(p), charging);
            x -= 2.0 * pad + frame.w as f32;
            art.push((frame, x, ink));
            art.push((fill, x, if p <= 20 && !charging { if crate::theme::dark_shell() { [1.0, 0.27, 0.23] } else { [0.82, 0.1, 0.08] } } else { ink }));
            if charging { let b = self.symbol(Symbol::Bolt, false); art.push((b, x, ink)); }
            let t = self.text.get(&format!("{p}%"), (12.0 * s) as i32, Face::Text);
            x -= t.w as f32 + 5.0 * s;
            art.push((t, x, ink));
            z.push((x - pad, right, Zone::Battery));
        }
        for (k, zone) in [(Symbol::Speaker(st.volume), Zone::Volume), (Symbol::Chevron, Zone::Tray)] {
            let m = self.symbol(k, false);
            x -= 2.0 * pad + m.w as f32;
            z.push((x - pad, x + m.w as f32 + pad, zone));
            art.push((m, x, ink));
        }
        for (i, (ic, m)) in self.pins.iter().enumerate().rev() {
            x -= 2.0 * pad + m.w as f32;
            z.push((x - pad, x + m.w as f32 + pad, Zone::Pin(i as u8)));
            if ic.mono { art.push((m.clone(), x, ink)); } else { colour.push((m.clone(), x)); }
        }
        let hover = self.hover;
        let buf = self.sf.pixels();
        buf.copy_from_slice(&self.back);
        if let Some(r) = z.iter().find(|r| Some(r.2) == hover) { round_rect(buf, w, h, r.0, 3.0 * s, (r.1.min(w as f32 - 4.0 * s) - r.0).max(1.0), h as f32 - 6.0 * s, 5.0 * s, ink, if crate::theme::dark_shell() { 0.18 } else { 0.10 }); }
        for (m, x, c) in &art { stamp(buf, w, h, m, x.round() as i32, (h as i32 - m.h as i32) / 2, *c, 0.97); }
        for (m, x) in &colour { blit(buf, w, h, m, x.round(), ((h - m.h) / 2) as f32, m.w as f32, m.h as f32, 256); }
        self.zones = z;
        self.sf.present_layered(self.h, self.mon.left, self.mon.top);
    }
    pub fn at(&self, x: f32) -> Option<Zone> { self.zones.iter().find(|z| x >= z.0 && x < z.1).map(|z| z.2) }
    /// Show the tray icons the user chose, drawn at the size of the bar's own symbols.
    pub fn set_pins(&mut self, set: &crate::settings::Settings) {
        let t = (16.0 * self.scale).round() as usize;
        self.pins = crate::tray::icons().into_iter().filter(|i| set.shows(i)).take(12).map(|i| {
            let m = if (i.img.w, i.img.h) == (t, t) { i.img.clone() } else { resize(&i.img, t, t) };
            (i, std::rc::Rc::new(m))
        }).collect();
        self.paint();
    }
    /// Pass a click on to the app: a normal press, or its own right-click menu.
    pub fn press(&self, n: u8, menu: bool) {
        if let (Some((i, _)), Some(z)) = (self.pins.get(n as usize), self.zones.iter().find(|z| z.2 == Zone::Pin(n))) {
            system::press_tray(i.clone(), self.mon.left + ((z.0 + z.1) * 0.5) as i32, self.mon.top + self.sf.h as i32 / 2, menu);
        }
    }
    /// Tick the running tray apps that should stay visible. Returns true if the choice changed.
    pub fn choose(&self, set: &mut crate::settings::Settings) -> bool {
        let mut apps: Vec<crate::tray::Icon> = vec![];
        for i in crate::tray::icons() { if !apps.iter().any(|a| a.exe == i.exe) { apps.push(i); } }
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return false };
            let _ = AppendMenuW(m, MF_STRING | MF_GRAYED, 0, if apps.is_empty() { w!("No tray apps are running") } else { w!("Keep in top bar") });
            for (n, a) in apps.iter().enumerate() { let _ = AppendMenuW(m, if set.shows(a) { MF_STRING | MF_CHECKED } else { MF_STRING }, n + 1, &HSTRING::from(a.name.replace('&', "&&"))); }
            let r = self.zones.iter().find(|z| z.2 == Zone::Tray).map_or(self.sf.w as f32, |z| z.1);
            let _ = SetForegroundWindow(self.h);
            let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTALIGN, self.mon.left + r as i32, self.mon.top + self.sf.h as i32, 0, self.h, None).0;
            let _ = DestroyMenu(m);
            let Some(a) = apps.get((c as usize).wrapping_sub(1)) else { return false };
            let on = !set.shows(a);
            set.tray.retain(|t| t.0 != a.exe);
            set.tray.push((a.exe.clone(), on));
            set.save();
        }
        true
    }
    pub fn tray(&self) {
        let r = self.zones.iter().find(|z| z.2 == Zone::Tray).map_or(self.sf.w as f32, |z| z.1) + 60.0 * self.scale;
        system::toggle_tray(self.mon.left + r.min(self.sf.w as f32) as i32, self.mon.top + self.sf.h as i32 + (6.0 * self.scale) as i32);
    }
    pub fn hover(&mut self, x: f32) {
        let z = self.at(x);
        if z != self.hover {
            if z.is_some() { crate::track_leave(self.h); }
            self.hover = z; self.paint();
        }
    }
    pub fn wheel(&mut self, d: f32) {
        if let Some(v) = self.volume() { unsafe { if let Ok(l) = v.GetMasterVolumeLevelScalar() { let _ = v.SetMasterVolumeLevelScalar((l + d * 0.02).clamp(0.0, 1.0), std::ptr::null()); } } }
        self.update();
    }
    pub fn close(&mut self) { system::release_edge(self.h); self.sf.free(); unsafe { let _ = DestroyWindow(self.h); } }
}

pub fn tap(vk: u16) {
    let key = |up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    unsafe { SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32); }
}
/// Open a built-in Windows panel, e.g. Win+A for quick settings.
pub fn win_key(k: u8) {
    let key = |vk: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    unsafe { SendInput(&[key(0x5B, false), key(k as u16, false), key(k as u16, true), key(0x5B, true)], std::mem::size_of::<INPUT>() as i32); }
}
