#![windows_subsystem = "windows"]
mod bar;
mod icons;
mod island;
mod launcher;
mod library;
mod media;
mod render;
mod settings;
mod surface;
mod symbols;
mod system;
mod theme;
mod tray;

use render::*;
use settings::Settings;
use surface::Face;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;
use system::hwnd;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// Sizes in 96-dpi units.
const GROW: f32 = 30.0;
const GAP: f32 = 7.0;
const PAD: f32 = 10.0;
const SEP: f32 = 15.0;
const FLOAT: f32 = 6.0;
const REACH: f32 = 2.6; // how many neighbours the zoom touches

const MSG_FOREGROUND: u32 = WM_APP + 1;
pub const MSG_APPBAR: u32 = WM_APP + 2;
const MSG_WALLPAPER: u32 = WM_APP + 3;
const MSG_ARRANGE: u32 = WM_APP + 4;
const MSG_TRAY: u32 = WM_APP + 5;
const MSG_MEDIA: u32 = WM_APP + 6;
const MSG_OWN: u32 = WM_APP + 7;
const PEEK: usize = 2; // timer: pointer has settled at, or left, the dock

pub enum Event { Move(f32), Leave, Down(f32), Dropped, Click(f32), Menu(f32), Tick, Foreground, Reposition, Rebuild, NewWallpaper, WallpaperReady, ExplorerRestarted, Quit, OpenLauncher, Arrange, ThemeChanged, TrayChanged, /** Dock's own tray icon: right button? */ OwnIcon(bool), Media, Island(island::Ev), BarClick(f32), BarMenu(f32), BarMove(f32), BarWheel(f32), Launcher(launcher::Ev) }

thread_local!(pub static QUEUE: RefCell<Vec<Event>> = RefCell::new(vec![]));
static WALLPAPER: Mutex<Option<Img>> = Mutex::new(None);

/// The window procedure only records what happened; all work is done in the main loop.
unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let push = |e| QUEUE.with(|q| q.borrow_mut().push(e));
    let x = (l.0 & 0xFFFF) as i16 as f32;
    match m {
        WM_MOUSEMOVE => push(Event::Move(x)),
        WM_MOUSELEAVE => push(Event::Leave),
        WM_LBUTTONDOWN => { SetCapture(h); push(Event::Down(x)) }
        WM_LBUTTONUP => { push(Event::Click(x)); let _ = ReleaseCapture(); }
        WM_CAPTURECHANGED => push(Event::Dropped),
        WM_RBUTTONUP => push(Event::Menu(x)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if w.0 == PEEK => { let _ = KillTimer(h, PEEK); push(Event::Arrange) }
        WM_TIMER => push(Event::Tick),
        MSG_ARRANGE => { ARRANGING.store(false, Relaxed); push(Event::Arrange) }
        MSG_FOREGROUND => push(Event::Foreground),
        MSG_APPBAR if w.0 == 1 => push(Event::Reposition),
        MSG_APPBAR if w.0 == 2 => push(Event::Foreground),
        MSG_TRAY => push(Event::TrayChanged),
        MSG_OWN => match (l.0 & 0xFFFF) as u32 { WM_LBUTTONUP => push(Event::OwnIcon(false)), WM_RBUTTONUP => push(Event::OwnIcon(true)), _ => {} },
        MSG_MEDIA => push(Event::Media),
        MSG_WALLPAPER => push(Event::WallpaperReady),
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(Event::Rebuild),
        WM_SETTINGCHANGE if w.0 as u32 == SPI_SETDESKWALLPAPER.0 => push(Event::NewWallpaper),
        WM_SETTINGCHANGE if l.0 != 0 && PCWSTR(l.0 as *const u16).to_string().map_or(false, |t| t == "ImmersiveColorSet") => push(Event::ThemeChanged),
        WM_HOTKEY if w.0 == 2 => push(Event::OpenLauncher),
        WM_HOTKEY | WM_CLOSE => push(Event::Quit),
        WM_ENDSESSION if w.0 != 0 => system::restore_taskbar(),
        _ => {
            if m == TASKBAR_CREATED.load(std::sync::atomic::Ordering::Relaxed) { push(Event::ExplorerRestarted); }
            return DefWindowProcW(h, m, w, l);
        }
    }
    LRESULT(0)
}
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
static DOCK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let _ = PostMessageW(hwnd(DOCK.load(std::sync::atomic::Ordering::Relaxed)), MSG_FOREGROUND, WPARAM(0), LPARAM(0));
}

struct Item {
    name: String, id: String, exe: String, pinned: bool, windows: Vec<isize>,
    big: Img, small: Img, label: Img, bounce: Option<Instant>,
    slide: f32, // how far the icon still has to glide to its new place
}
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
static ARRANGING: AtomicBool = AtomicBool::new(false);
static FOLLOWED: AtomicIsize = AtomicIsize::new(0);

/// A window was moved, resized, minimised or restored. Bursts collapse into one message.
unsafe extern "system" fn on_arrange(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != 0 || child != 0 || h.is_invalid() || ARRANGING.swap(true, Relaxed) { return }
    if PostMessageW(hwnd(DOCK.load(Relaxed)), MSG_ARRANGE, WPARAM(0), LPARAM(0)).is_err() { ARRANGING.store(false, Relaxed); }
}

#[derive(PartialEq, Clone, Copy)]
enum Slot { App(usize), Sep }

/// An icon held by the mouse. It only counts as a drag once the pointer has really moved.
struct Drag { id: String, exe: String, from: f32, active: bool }

struct App {
    drag: Option<Drag>,
    tuck: f32, tuck_to: f32, // 0 on screen, 1 slid away
    follow: HWINEVENTHOOK,
    h: HWND, dc: HDC, bmp: HBITMAP, px: *mut u32, w: usize, ht: usize,
    scale: f32, mon: RECT, bottom: i32,
    set: Settings, items: Vec<Item>, slots: Vec<Slot>, known: HashMap<isize, (String, String)>,
    wall: Option<Img>, back: Vec<u32>, light: bool,
    m: f32, m_to: f32, zoom: f32, zoom_to: f32, inside: bool, hidden: bool, dirty: bool, last: Instant,
    frames: u32, frame_ms: f32, frame_max: f32,
}

pub const START: &str = "dock:start";

pub fn parse_name(id: &str) -> String { if id.contains("::{") || id.starts_with("shell:") || id.starts_with("com.epicgames") || (id.contains(":\\") && !id.contains('{')) { id.into() } else { format!("shell:AppsFolder\\{id}") } }

/// Finished icons are kept on disk for a week so later starts do not have to rebuild them.
fn cache_file(id: &str, t: usize) -> std::path::PathBuf {
    let h = id.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    system::data_dir().join("cache").join(format!("{h:016x}-{t}.v1"))
}
fn cache_read(id: &str, t: usize) -> Option<(String, Img)> {
    let f = cache_file(id, t);
    if std::fs::metadata(&f).ok()?.modified().ok()?.elapsed().ok()?.as_secs() > 7 * 86400 { return None }
    let d = std::fs::read(f).ok()?;
    let n = u32::from_le_bytes(d.get(0..4)?.try_into().ok()?) as usize;
    let w = u32::from_le_bytes(d.get(4..8)?.try_into().ok()?) as usize;
    let exe = String::from_utf8(d.get(8..8 + n)?.to_vec()).ok()?;
    let px = d.get(8 + n..)?;
    if w == 0 || w > 4096 || px.len() != w * w * 4 { return None }
    Some((exe, Img { w, h: w, px: px.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect() }))
}
fn cache_write(id: &str, t: usize, exe: &str, img: &Img) {
    let mut d = Vec::with_capacity(8 + exe.len() + img.px.len() * 4);
    d.extend((exe.len() as u32).to_le_bytes());
    d.extend((img.w as u32).to_le_bytes());
    d.extend(exe.as_bytes());
    for p in &img.px { d.extend(p.to_le_bytes()); }
    let f = cache_file(id, t);
    if let Some(p) = f.parent() { let _ = std::fs::create_dir_all(p); }
    let _ = std::fs::write(f, d);
}

pub fn tile_size(scale: f32) -> usize { (76.0 * scale).round() as usize }
/// (exe path, finished tile) for anything that can sit in the dock or launcher.
pub fn load_tile(id: &str, exe: &str, t: usize) -> (String, Img) {
    cache_read(id, t).unwrap_or_else(|| {
        let sh = icons::shell_item(&parse_name(id)).or_else(|| icons::shell_item(exe));
        let mut target = exe.to_lowercase();
        if target.is_empty() { if let Some(i) = &sh { target = icons::link_target(i).to_lowercase(); } }
        if id == "Microsoft.Windows.Explorer" { target = format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap_or_default()).to_lowercase(); }
        let art: Option<&[u8]> = if id == "Microsoft.Windows.Explorer" { Some(include_bytes!("../assets/files.png")) }
            else if id == START { Some(include_bytes!("../assets/apps.png")) }
            else if id == "shell:RecycleBinFolder" { Some(include_bytes!("../assets/bin.png")) }
            else if id.starts_with("windows.immersivecontrolpanel") { Some(include_bytes!("../assets/settings.png")) } else { None };
        let raw = match art {
            Some(a) => icons::png(a).ok(),
            None => id.strip_prefix("steam://rungameid/").and_then(icons::steam_cover).or_else(|| sh.as_ref().and_then(icons::shell_icon)),
        };
        let found = raw.is_some();
        let big = tile(&raw.unwrap_or_else(|| Img { w: 1, h: 1, px: vec![0xFF8890A0] }), t, art.is_some());
        if found { cache_write(id, t, &target, &big); }
        (target, big)
    })
}

fn load_item(name: &str, id: &str, exe: &str, pinned: bool, scale: f32, base: f32) -> Item {
    let t = ((base + GROW) * scale).round() as usize;
    let (target, big) = load_tile(id, exe, t);
    let s = (big.w as f32 * base / (base + GROW)).round() as usize;
    let small = resize(&big, s, s);
    let label = icons::text(name, (13.0 * scale) as i32, Face::Text);
    Item { name: name.into(), id: id.into(), exe: target, pinned, windows: vec![], big, small, label, bounce: None, slide: 0.0 }
}

impl App {
    fn slots(&mut self) {
        let mut v = vec![];
        let n = self.items.len();
        for i in 0..n { if self.items[i].pinned && self.items[i].id != "shell:RecycleBinFolder" { v.push(Slot::App(i)); } }
        if self.items.iter().any(|i| !i.pinned) {
            v.push(Slot::Sep);
            for i in 0..n { if !self.items[i].pinned { v.push(Slot::App(i)); } }
        }
        v.push(Slot::Sep);
        for i in 0..n { if self.items[i].id == "shell:RecycleBinFolder" { v.push(Slot::App(i)); } }
        self.slots = v;
    }
    fn pill(&self) -> f32 { self.set.base() + 18.0 }
    fn rest_width(&self) -> f32 { self.slots.iter().map(|s| if *s == Slot::Sep { SEP } else { self.set.base() + GAP }).sum::<f32>() * self.scale }

    /// (centre x, icon size) per slot, plus the pill's left and right edges.
    fn layout(&self) -> (Vec<(f32, f32)>, f32, f32) {
        let s = self.scale;
        let total = self.rest_width();
        let x0 = (self.w as f32 - total) * 0.5;
        let m = self.m.clamp(x0, x0 + total);
        let reach = REACH * (self.set.base() + GAP) * s;
        let (mut rest, mut grown, mut at_mouse) = (x0, x0, m);
        let mut out = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let (cell, size) = match slot {
                Slot::Sep => (SEP * s, 0.0),
                Slot::App(_) => {
                    let cell = (self.set.base() + GAP) * s;
                    let d = ((rest + cell * 0.5 - m).abs() / reach).min(1.0);
                    let g = (d * std::f32::consts::FRAC_PI_2).cos().powi(2) * self.zoom;
                    (cell, (self.set.base() + GROW * g * self.set.zoom as u8 as f32) * s)
                }
            };
            let wide = if size > 0.0 { size + GAP * s } else { cell };
            if m >= rest && m <= rest + cell { at_mouse = grown + (m - rest) / cell * wide; }
            out.push((grown + wide * 0.5, size));
            rest += cell;
            grown += wide;
        }
        // Shift so the icon under the pointer stays under the pointer.
        let off = m - at_mouse;
        for o in &mut out { o.0 += off; }
        (out, x0 + off - PAD * s + GAP * s * 0.5, grown + off + PAD * s - GAP * s * 0.5)
    }
    fn hit(&self, x: f32) -> Option<usize> {
        let mut r = (self.w as f32 - self.rest_width()) * 0.5;
        for slot in &self.slots {
            let c = if *slot == Slot::Sep { SEP } else { self.set.base() + GAP } * self.scale;
            if x >= r && x < r + c { return if let Slot::App(i) = slot { Some(*i) } else { None } }
            r += c;
        }
        None
    }

    fn resize_canvas(&mut self) {
        let s = self.scale;
        let w = (self.rest_width() + (2.0 * PAD + 230.0) * s) as usize;
        let ht = ((FLOAT + 8.0 + self.set.base() + GROW + 48.0) * s) as usize;
        if w != self.w || ht != self.ht {
            unsafe {
                let mut bits = std::ptr::null_mut();
                if let Ok(b) = CreateDIBSection(self.dc, &icons::bmi(w as i32, ht as i32), DIB_RGB_COLORS, &mut bits, None, 0) {
                    SelectObject(self.dc, b);
                    if !self.bmp.is_invalid() { let _ = DeleteObject(self.bmp); }
                    self.bmp = b; self.px = bits as *mut u32; self.w = w; self.ht = ht;
                }
            }
        }
        self.backdrop();
        self.dirty = true;
    }
    fn left(&self) -> i32 { (self.mon.left + self.mon.right - self.w as i32) / 2 }

    /// Pre-compute the frosted glass strip once; it costs nothing per frame afterwards.
    fn backdrop(&mut self) {
        let (l, t) = (self.left() - self.mon.left, self.bottom - self.ht as i32 - self.mon.top);
        self.back = vec![0xFF8E9BB4; self.w * self.ht];
        let dark = theme::dark_shell();
        let mut lum = 0u64;
        if let Some(img) = &self.wall {
            blit(&mut self.back, self.w, self.ht, img, -l as f32, -t as f32, (self.mon.right - self.mon.left) as f32, (self.mon.bottom - self.mon.top) as f32, 256);
        }
        for p in &mut self.back {
            let c = [(*p >> 16 & 255) as f32 / 255.0, (*p >> 8 & 255) as f32 / 255.0, (*p & 255) as f32 / 255.0];
            let g = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
            let f = |v: f32| { let v = (g + (v - g) * 1.35).clamp(0.0, 1.0); if dark { v * 0.46 + 0.075 } else { v * 0.55 + 0.45 } };
            *p = pack(f(c[0]), f(c[1]), f(c[2]), 1.0);
            lum += (*p >> 8 & 255) as u64;
        }
        self.light = !dark && lum / self.back.len().max(1) as u64 > 140;
    }

    fn reserve(&mut self) {
        let need = ((self.pill() + FLOAT + 2.0) * self.scale) as i32;
        let r = if self.set.autohide > 0 { system::float_edge(self.h, MSG_APPBAR, self.mon, need) } else { system::reserve_edge(self.h, ABE_BOTTOM, self.mon, need) };
        if r.bottom != self.bottom && r.bottom > self.mon.top { self.bottom = r.bottom; self.backdrop(); self.dirty = true; }
    }

    fn refresh_windows(&mut self) {
        let list = system::app_windows();
        self.known.retain(|k, _| list.contains(k));
        let before: Vec<(String, bool)> = self.items.iter().map(|i| (i.id.clone() + &i.exe, !i.windows.is_empty())).collect();
        let mut found: Vec<Vec<isize>> = vec![vec![]; self.items.len()];
        for h in list {
            let (id, exe) = self.known.entry(h).or_insert_with(|| system::identify(hwnd(h))).clone();
            if exe.is_empty() && id.is_empty() { continue }
            let low = exe.to_lowercase();
            let low = if low.ends_with("\\steamwebhelper.exe") { self.items.iter().map(|i| &i.exe).find(|e| e.ends_with("\\steam.exe")).cloned().unwrap_or(low) } else { low };
            let at = self.items.iter().position(|i| !id.is_empty() && i.id == id)
                .or_else(|| self.items.iter().position(|i| !low.is_empty() && i.exe == low))
                .or_else(|| self.items.iter().position(|i| i.id.starts_with("steam:") && i.name == system::title(hwnd(h))));
            match at {
                Some(i) => found[i].push(h),
                None => {
                    let sh = if id.is_empty() { None } else { icons::shell_item(&parse_name(&id)) };
                    let mut name = sh.as_ref().map(icons::item_name).unwrap_or_default();
                    if name.is_empty() { name = icons::shell_item(&exe).map(|i| icons::file_description(&i)).unwrap_or_default(); }
                    if name.is_empty() { name = system::title(hwnd(h)); }
                    let id = if sh.is_some() { id } else { exe.clone() };
                    self.items.push(load_item(&name, &id, &exe, false, self.scale, self.set.base()));
                    found.push(vec![h]);
                }
            }
        }
        for (i, f) in found.into_iter().enumerate() {
            if self.items[i].id == START { continue }
            if !f.is_empty() { self.items[i].bounce = None; }
            self.items[i].windows = f;
        }
        self.items.retain(|i| i.pinned || !i.windows.is_empty());
        let after: Vec<(String, bool)> = self.items.iter().map(|i| (i.id.clone() + &i.exe, !i.windows.is_empty())).collect();
        if before != after || self.slots.is_empty() { self.slots(); self.resize_canvas(); }
    }

    /// Hide for games and for anything covering this monitor.
    fn check_fullscreen(&mut self) {
        let f = unsafe { GetForegroundWindow() };
        if system::pid_of(f) == std::process::id() && !self.hidden { return }
        let mut hide = false;
        if !f.is_invalid() {
            hide = system::covers_monitor(f, &self.mon);
            if !hide {
                let exe = self.known.get(&(f.0 as isize)).cloned().unwrap_or_else(|| system::identify(f)).1;
                hide = system::is_game_path(&exe) || self.set.hide_for.contains(&exe.to_lowercase());
            }
        }
        if hide != self.hidden {
            self.hidden = hide;
            unsafe {
                let _ = ShowWindow(self.h, if hide { SW_HIDE } else { SW_SHOWNA });
                SetTimer(self.h, 1, if hide { 3000 } else { 1000 }, None);
            }
            self.zoom = 0.0; self.zoom_to = 0.0; self.inside = false; self.dirty = !hide;
        }
    }

    /// Decide whether the dock should be on screen right now.
    fn arrange(&mut self) {
        if self.hidden { return }
        let s = self.scale;
        let half = self.rest_width() * 0.5 + PAD * s;
        let mid = (self.mon.left + self.mon.right) / 2;
        let area = RECT { left: mid - half as i32, right: mid + half as i32, top: self.bottom - ((self.pill() + FLOAT) * s) as i32, bottom: self.bottom };
        let to = if self.set.autohide == 0 || self.drag.is_some() { 0.0 } else {
            let mut p = POINT::default();
            unsafe { let _ = GetCursorPos(&mut p); }
            let reach = if self.tuck_to > 0.5 { 3.0 } else { self.pill() + FLOAT + 6.0 + if self.zoom_to > 0.0 { GROW } else { 0.0 } };
            let near = p.x >= area.left && p.x < area.right && p.y >= self.bottom - (reach * s) as i32 && p.y < self.bottom + 1;
            if near { 0.0 } else if self.set.autohide == 2 || system::covered(&area) { 1.0 } else { 0.0 }
        };
        if to != self.tuck_to {
            self.tuck_to = to; self.last = Instant::now(); self.dirty = true;
            if to > 0.0 { self.zoom_to = 0.0; self.inside = false; }
        }
    }
    /// Listen for moves of the window in front only, so other programs cost nothing.
    fn follow_front(&mut self) {
        unsafe {
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            let want = if self.set.autohide == 1 && !self.hidden && pid != std::process::id() { tid as isize } else { 0 };
            if FOLLOWED.swap(want, Relaxed) == want { return }
            if !self.follow.is_invalid() { let _ = UnhookWinEvent(self.follow); self.follow = HWINEVENTHOOK::default(); }
            if want != 0 { self.follow = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_arrange), pid, tid, WINEVENT_OUTOFCONTEXT); }
        }
    }

    fn moving(&self) -> bool {
        !self.hidden && (self.tuck != self.tuck_to || (self.zoom - self.zoom_to).abs() > 0.003 || (self.zoom_to > 0.0 && (self.m - self.m_to).abs() > 0.3) || self.items.iter().any(|i| i.bounce.is_some() || i.slide != 0.0))
    }
    fn step(&mut self) {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        self.zoom += (self.zoom_to - self.zoom) * (1.0 - (-dt * 15.0).exp());
        self.tuck += (self.tuck_to - self.tuck) * (1.0 - (-dt * 14.0).exp());
        if (self.tuck - self.tuck_to).abs() < 0.004 { self.tuck = self.tuck_to; }
        self.m += (self.m_to - self.m) * (1.0 - (-dt * 38.0).exp());
        if (self.zoom - self.zoom_to).abs() <= 0.003 { self.zoom = self.zoom_to; }
        if (self.m - self.m_to).abs() <= 0.3 { self.m = self.m_to; }
        for i in &mut self.items { i.slide *= (-dt * 16.0).exp(); if i.slide.abs() < 0.5 { i.slide = 0.0; } }
        for i in &mut self.items { if i.bounce.map_or(false, |b| b.elapsed().as_secs_f32() > 3.6) { i.bounce = None; } }
        self.dirty = true;
    }

    fn paint(&mut self) {
        let t0 = Instant::now();
        let (w, h, s) = (self.w, self.ht, self.scale);
        let (slots, l, r) = self.layout();
        let buf = unsafe { std::slice::from_raw_parts_mut(self.px, w * h) };
        buf.fill(0);
        let (ph, pb) = (self.pill() * s, h as f32 - FLOAT * s);
        let (py, rad) = (pb - ph, 20.0 * s);
        for y in (py - 8.0 * s) as usize..h {
            for x in (l - 10.0 * s).max(0.0) as usize..((r + 10.0 * s) as usize).min(w) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = sdf(fx, fy, l, py, r - l, ph, rad);
                let p = &mut buf[y * w + x];
                let sh = (1.0 - (sdf(fx, fy - 2.0 * s, l, py, r - l, ph, rad)).max(0.0) / (8.0 * s)).clamp(0.0, 1.0);
                *p = ((sh * sh * 62.0) as u32) << 24;
                let c = (0.5 - d).clamp(0.0, 1.0);
                if c > 0.0 {
                    over(p, mul(self.back[y * w + x], (c * 256.0) as u32));
                    let rim = (1.0 - (d + 1.1 * s).abs() / (0.9 * s)).clamp(0.0, 1.0);
                    if rim > 0.0 { over(p, pack(1.0, 1.0, 1.0, rim * (0.62 - 0.3 * (fy - py) / ph) * if theme::dark_shell() { 0.5 } else { 1.0 })); }
                }
            }
        }
        let hover = if self.inside { self.hit(self.m_to) } else { None };
        let floor = pb - 10.0 * s;
        let dot = if self.light { [0.12, 0.13, 0.2] } else { [1.0; 3] };
        let held = self.held();
        let mut order: Vec<usize> = (0..self.slots.len()).collect();
        if let Some(k) = held.and_then(|i| self.slots.iter().position(|q| *q == Slot::App(i))) { order.remove(k); order.push(k); }
        for k in order {
            let (slot, (cx, size)) = (&self.slots[k], &slots[k]);
            match slot {
                Slot::Sep => round_rect(buf, w, h, (cx - 0.5 * s).round(), py + 14.0 * s, s.round().max(1.0), ph - 28.0 * s, 0.0, dot, 0.28),
                Slot::App(i) => {
                    let it = &self.items[*i];
                    let lifted = held == Some(*i);
                    let cx = &(if lifted { self.m_to } else { cx + it.slide });
                    let resting = !lifted && it.slide == 0.0 && (size - self.set.base() * s).abs() < 0.5;
                    let img = if resting { &it.small } else { &it.big };
                    let up = it.bounce.map_or(0.0, |b| (b.elapsed().as_secs_f32() * std::f32::consts::PI / 0.6).sin().abs() * 20.0 * s) + if lifted { 8.0 * s } else { 0.0 };
                    let full = size * (1.0 + 2.0 * MARGIN);
                    let (mut x, mut y) = (cx - full * 0.5, floor - size - size * MARGIN - up);
                    if resting && up == 0.0 { x = x.round(); y = y.round(); }
                    let full = if resting { img.w as f32 } else { full };
                    blit(buf, w, h, img, x, y, full, full, 256);
                    if !it.windows.is_empty() && !lifted { round_rect(buf, w, h, cx - 2.0 * s, pb - 6.5 * s, 4.0 * s, 4.0 * s, 2.0 * s, dot, 0.9); }
                }
            }
        }
        if self.zoom > 0.05 {
            // Nearly invisible strip so the pointer does not fall between two enlarged icons.
            for y in (floor - (self.set.base() + GROW * self.zoom * self.set.zoom as u8 as f32) * s).max(0.0) as usize..h { for x in l.max(0.0) as usize..(r as usize).min(w) { let p = &mut buf[y * w + x]; if *p == 0 { *p = 0x01000000; } } }
        }
        if let (Some(i), true) = (hover, self.zoom > 0.3 && held.is_none()) {
            if let Some(k) = self.slots.iter().position(|q| *q == Slot::App(i)) {
                let (cx, size) = slots[k];
                let lab = &self.items[i].label;
                let a = ((self.zoom - 0.3) / 0.7).clamp(0.0, 1.0);
                let (bw, bh) = (lab.w as f32 + 20.0 * s, lab.h as f32 + 8.0 * s);
                let x = (cx - bw * 0.5).clamp(0.0, (w as f32 - bw).max(0.0)).round();
                let y = (floor - size - bh - 9.0 * s).max(0.0).round();
                round_rect(buf, w, h, x, y, bw, bh, 7.0 * s, if theme::dark_shell() { [0.17, 0.175, 0.2] } else { [0.975, 0.977, 0.99] }, 0.94 * a);
                let lab_ink = if theme::dark_shell() { [1.0; 3] } else { [0.11, 0.115, 0.14] };
                let (ox, oy) = ((x + 10.0 * s) as usize, (y + 4.0 * s) as usize);
                surface::stamp(buf, w, h, lab, ox as i32, oy as i32, lab_ink, a);
            }
        }
        if self.set.autohide > 0 {
            // Slide the finished picture down, then leave a strip that is invisible but still feels the pointer.
            let n = ((self.tuck * (h as f32 - py + 12.0 * s)) as usize).min(h);
            if self.tuck >= 1.0 { buf.fill(0); } else if n > 0 { buf.copy_within(0..(h - n) * w, n * w); buf[..n * w].fill(0); }
            let strip = if self.tuck_to > 0.5 { 2 } else { (FLOAT * s) as usize + 1 };
            for y in h - strip..h { for x in l.max(0.0) as usize..(r as usize).min(w) { let p = &mut buf[y * w + x]; if *p == 0 { *p = 0x01000000; } } }
        }
        unsafe {
            let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
            let pos = POINT { x: self.left(), y: self.bottom - h as i32 };
            let _ = UpdateLayeredWindow(self.h, None, Some(&pos), Some(&SIZE { cx: w as i32, cy: h as i32 }), self.dc, Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
        }
        self.dirty = false;
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        self.frames += 1; self.frame_ms += ms; self.frame_max = self.frame_max.max(ms);
    }

    fn held(&self) -> Option<usize> {
        let d = self.drag.as_ref().filter(|d| d.active)?;
        self.items.iter().position(|i| i.id == d.id && i.exe == d.exe)
    }
    fn fixed(&self, i: usize) -> bool { matches!(self.items[i].id.as_str(), START | "shell:RecycleBinFolder") }
    fn centres(&self) -> Vec<(String, f32)> {
        self.slots.iter().zip(self.layout().0).filter_map(|(s, p)| if let Slot::App(i) = s { Some((self.items[*i].id.clone() + &self.items[*i].exe, p.0)) } else { None }).collect()
    }
    /// Move the held icon to the place under the pointer; the others glide aside.
    fn drag_to(&mut self, x: f32) {
        let far = 6.0 * self.scale;
        if let Some(d) = &mut self.drag { if (x - d.from).abs() > far { d.active = true; } }
        let Some(i) = self.held() else { return };
        self.dirty = true;
        let Some(j) = self.hit(x) else { return };
        // Dropping a running app among the pinned ones pins it; pinned apps stay on their side.
        if i == j || self.fixed(j) || (self.items[i].pinned && !self.items[j].pinned) { return }
        let before = self.centres();
        let mut it = self.items.remove(i);
        let pinned_now = self.items[if j > i { j - 1 } else { j }].pinned && !it.pinned;
        it.pinned |= pinned_now;
        self.items.insert(j, it);
        self.slots();
        if pinned_now { let w = self.w; self.resize_canvas(); if w != self.w { return } }
        for (k, now) in self.centres() {
            if let Some((_, was)) = before.iter().find(|b| b.0 == k) {
                if let Some(it) = self.items.iter_mut().find(|i| i.id.clone() + &i.exe == k) { it.slide += was - now; }
            }
        }
    }
    /// Let go. Returns true if this was a drag rather than a click.
    fn drop_icon(&mut self) -> bool {
        let held = self.held();
        let dragged = self.drag.take().map_or(false, |d| d.active);
        if let Some(i) = held {
            let at = self.slots.iter().position(|s| *s == Slot::App(i)).map(|k| self.layout().0[k].0);
            if let Some(c) = at { self.items[i].slide = self.m_to - c; }
            self.save_pins();
            self.last = Instant::now();
            self.dirty = true;
        }
        dragged
    }

    fn click(&mut self, i: usize) {
        if self.items[i].id == START { bar::tap(0x5B); return } // the Windows key opens and closes Start
        let it = &mut self.items[i];
        unsafe {
            if it.windows.is_empty() {
                it.bounce = Some(Instant::now());
                self.last = Instant::now();
                launch(parse_name(&it.id));
            } else {
                let f = GetForegroundWindow().0 as isize;
                let active = it.windows.contains(&f);
                if active && it.windows.len() == 1 { let _ = ShowWindowAsync(hwnd(f), SW_MINIMIZE); return }
                let h = hwnd(if active { *it.windows.last().unwrap() } else { it.windows[0] });
                if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
                let _ = SetForegroundWindow(h);
            }
        }
    }

    fn menu(&mut self, i: Option<usize>) -> bool {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return true };
            let add = |id: usize, t: &str, on: bool| { let _ = AppendMenuW(m, if on { MF_STRING | MF_CHECKED } else { MF_STRING }, id, &HSTRING::from(t)); };
            if let Some(i) = i {
                let it = &self.items[i];
                add(1, &format!("Open {}", it.name.replace('&', "&&")), false);
                if it.id != "shell:RecycleBinFolder" && it.id != START {
                    add(2, "Keep in Dock", it.pinned);
                    if it.exe.ends_with(".exe") { add(3, "Hide Dock while this app is in front", self.set.hide_for.contains(&it.exe)); }
                    if !it.windows.is_empty() { add(4, if it.windows.len() > 1 { "Close all windows" } else { "Close window" }, false); }
                }
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            }
            add(12, "Auto-hide dock", self.set.autohide > 0);
            add(10, "Hide Windows taskbar", self.set.hide_taskbar);
            add(11, "Quit Dock\tCtrl+Alt+Shift+D", false);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetForegroundWindow(self.h);
            let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_CENTERALIGN, p.x, p.y, 0, self.h, None).0;
            let _ = DestroyMenu(m);
            match (c, i) {
                (1, Some(i)) if self.items[i].id == START => self.click(i),
                (1, Some(i)) => { self.items[i].bounce = Some(Instant::now()); launch(parse_name(&self.items[i].id)); }
                (2, Some(i)) => {
                    let it = &mut self.items[i];
                    it.pinned = !it.pinned;
                    let keep = it.pinned || !it.windows.is_empty();
                    if !keep { self.items.remove(i); }
                    self.save_pins(); self.slots(); self.resize_canvas();
                }
                (3, Some(i)) => {
                    let e = self.items[i].exe.clone();
                    if self.set.hide_for.contains(&e) { self.set.hide_for.retain(|x| *x != e); } else { self.set.hide_for.push(e); }
                    self.set.save();
                }
                (4, Some(i)) => for w in &self.items[i].windows { let _ = PostMessageW(hwnd(*w), WM_CLOSE, WPARAM(0), LPARAM(0)); },
                (10, _) => {
                    self.set.hide_taskbar = !self.set.hide_taskbar;
                    self.set.save();
                    self.taskbar();
                }
                (12, _) => { self.set.autohide = (self.set.autohide == 0) as u8; self.set.save(); self.reserve(); }
                (11, _) => return false,
                _ => {}
            }
            self.inside = false; self.zoom_to = 0.0;
        }
        true
    }
    fn taskbar(&mut self) {
        if self.set.hide_taskbar { system::hide_taskbar(); system::spawn_guard(); } else { system::restore_taskbar(); }
        self.reserve();
    }
    fn save_pins(&mut self) {
        self.set.pins = self.items.iter().filter(|i| i.pinned && i.id != "shell:RecycleBinFolder" && i.id != START).map(|i| (i.name.clone(), i.id.clone())).collect();
        self.set.save();
    }
    fn load_pins(&mut self) {
        self.items.clear(); self.slots.clear(); self.known.clear();
        self.items.push(load_item("Start", START, "", true, self.scale, self.set.base()));
        for (n, id) in self.set.pins.clone() { self.items.push(load_item(&n, &id, "", true, self.scale, self.set.base())); }
        self.items.push(load_item("Recycle Bin", "shell:RecycleBinFolder", "", true, self.scale, self.set.base()));
    }
    fn load_wallpaper(&self) {
        let (h, w, ht) = (self.h.0 as isize, self.mon.right - self.mon.left, self.mon.bottom - self.mon.top);
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let img = icons::frosted_wallpaper(w, ht);
            *WALLPAPER.lock().unwrap() = img;
            let _ = PostMessageW(hwnd(h), MSG_WALLPAPER, WPARAM(0), LPARAM(0));
            CoUninitialize();
        });
    }

    /// Returns false when the dock should exit.
    fn handle(&mut self, e: Event) -> bool {
        match e {
            // Touching the edge while tucked away: wait a moment so passing by does not open it.
            Event::Move(_) if self.tuck_to > 0.5 => unsafe { SetTimer(self.h, PEEK, 120, None); },
            Event::Move(x) => {
                if !self.inside {
                    self.inside = true;
                    if self.zoom < 0.05 { self.m = x; }
                    self.last = Instant::now();
                    track_leave(self.h);
                }
                if !self.moving() { self.last = Instant::now(); }
                self.m_to = x; self.zoom_to = 1.0;
                self.drag_to(x);
            }
            Event::Leave if self.drag.is_some() => {}
            Event::Leave => {
                self.inside = false; self.zoom_to = 0.0; self.last = Instant::now();
                if self.set.autohide > 0 { unsafe { SetTimer(self.h, PEEK, 350, None); } }
            }
            Event::Arrange => self.arrange(),
            Event::Down(x) => self.drag = self.hit(x).filter(|i| !self.fixed(*i)).map(|i| Drag { id: self.items[i].id.clone(), exe: self.items[i].exe.clone(), from: x, active: false }),
            Event::Click(x) => if !self.drop_icon() { if let Some(i) = self.hit(x) { self.click(i); } },
            Event::Dropped => {
                self.drop_icon();
                // The pointer may have left while the icon was held.
                let (mut p, mut r) = (POINT::default(), RECT::default());
                unsafe { let _ = GetCursorPos(&mut p); let _ = GetWindowRect(self.h, &mut r); }
                self.inside = false;
                if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom { self.zoom_to = 0.0; self.last = Instant::now(); }
            }
            Event::Menu(x) => { let i = self.hit(x); return self.menu(i) }
            Event::Tick => {
                if self.set.hide_taskbar { system::keep_taskbar_hidden(); }
                self.check_fullscreen();
                if !self.hidden && self.drag.is_none() { self.refresh_windows(); }
            }
            Event::Foreground => { self.check_fullscreen(); if !self.hidden && self.drag.is_none() { self.refresh_windows(); } if self.set.hide_taskbar { system::keep_taskbar_hidden(); } }
            Event::Reposition => self.reserve(),
            Event::Rebuild => {
                self.mon = system::primary_monitor();
                let s = unsafe { GetDpiForSystem() }.max(96) as f32 / 96.0;
                let s2 = unsafe { GetDpiForWindow(self.h) }.max(96) as f32 / 96.0;
                self.scale = if s2 > 0.0 { s2 } else { s };
                self.load_pins(); self.bottom = self.mon.bottom; self.refresh_windows(); self.reserve(); self.load_wallpaper();
            }
            Event::NewWallpaper => self.load_wallpaper(),
            Event::WallpaperReady => { self.wall = WALLPAPER.lock().unwrap().take(); self.backdrop(); self.dirty = true; }
            Event::ExplorerRestarted => {
                self.register();
                if self.set.hide_taskbar { system::hide_taskbar(); }
                self.reserve();
            }
            Event::Quit => return false,
            _ => {}
        }
        true
    }
    fn register(&self) { system::register_edge(self.h, MSG_APPBAR); }
}

pub fn window(class: PCWSTR, title: PCWSTR, ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, proc: WNDPROC, x: i32, y: i32, w: i32, h: i32) -> HWND {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: proc, hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        CreateWindowExW(ex, class, title, style, x, y, w, h, None, None, inst, None).unwrap()
    }
}
pub fn track_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe { let _ = TrackMouseEvent(&mut t); }
}

/// Windows leaves about 30 small registry handles open in the program that starts a Start-menu app. Starting it from a
/// helper process avoids that but takes a quarter of a second longer, so the handles are the better deal.
fn launch(target: String) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL);
        CoUninitialize();
    });
}

fn since_process_start() -> f32 {
    unsafe {
        let (mut c, mut a, mut b, mut d) = Default::default();
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut a, &mut b, &mut d);
        let n = windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime();
        let f = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
        (f(n) - f(c)) as f32 / 10_000.0
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--guard") { system::guard(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0)); return }
    let snapshot = args.get(1).map(|s| s == "--snapshot").unwrap_or(false);
    let timing = args.iter().any(|a| a == "--timing");
    unsafe {
        if !snapshot {
            let _keep = CreateMutexW(None, true, w!("Local\\MayDockSingleInstance"));
            if GetLastError() == ERROR_ALREADY_EXISTS { return }
            std::mem::forget(_keep);
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let set = Settings::load();
        if !set.hide_taskbar { system::restore_taskbar(); }
        theme::refresh(set.theme);
        let mon = system::primary_monitor();
        let h = window(w!("MayDock"), w!("Dock"), WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_POPUP, Some(wndproc), mon.left, mon.bottom - 100, 10, 10);
        DOCK.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), std::sync::atomic::Ordering::Relaxed);
        let mut app = App {
            drag: None, tuck: 0.0, tuck_to: 0.0, follow: HWINEVENTHOOK::default(),
            h, dc: CreateCompatibleDC(None), bmp: HBITMAP::default(), px: std::ptr::null_mut(), w: 0, ht: 0,
            scale: GetDpiForWindow(h).max(96) as f32 / 96.0, mon, bottom: mon.bottom,
            set, items: vec![], slots: vec![], known: HashMap::new(), wall: None, back: vec![], light: false,
            m: 0.0, m_to: 0.0, zoom: 0.0, zoom_to: 0.0, inside: false, hidden: false, dirty: true, last: Instant::now(),
            frames: 0, frame_ms: 0.0, frame_max: 0.0,
        };
        app.load_pins();
        if snapshot { return snapshot_to_file(&mut app, &args); }
        app.load_wallpaper();
        if app.set.hide_taskbar { system::hide_taskbar(); system::spawn_guard(); }
        app.register();
        app.refresh_windows();
        app.reserve();
        app.paint();
        let _ = ShowWindow(h, SW_SHOWNA);
        let first = since_process_start();
        app.check_fullscreen();
        SetTimer(h, 1, if app.hidden { 3000 } else { 1000 }, None);
        let _ = RegisterHotKey(h, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 'D' as u32);
        let _ = RegisterHotKey(h, 2, MOD_ALT | MOD_NOREPEAT, VK_OEM_3.0 as u32);
        let mut bar: Option<bar::Bar> = None;
        let mut pad = launcher::Launcher::new(app.mon, app.scale);
        let mut isle: Option<island::Island> = None;
        set_bar(&mut bar, &app);
        set_island(&mut isle, &app);
        tray::show_own(h, MSG_OWN);
        let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);

        let ends = [EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND].map(|e| SetWinEventHook(e, e, None, Some(on_arrange), 0, 0, WINEVENT_OUTOFCONTEXT));
        app.follow_front();
        app.arrange();
        let mut msg = MSG::default();
        'run: loop {
            if !app.moving() && !app.dirty && !pad.moving() && !pad.dirty && !isle.as_ref().map_or(false, |i| i.dirty || i.moving()) && QUEUE.with(|q| q.borrow().is_empty()) { if !GetMessageW(&mut msg, None, 0, 0).as_bool() { break } let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            for e in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) { if !route(e, &mut app, &mut bar, &mut pad, &mut isle) { break 'run } }
            if app.moving() { app.step(); }
            if pad.moving() { pad.step(); }
            if let Some(i) = &mut isle { if i.moving() { i.step(); } }
            let animate = app.moving() || pad.moving() || isle.as_ref().map_or(false, |i| i.moving());
            if let Some(i) = &mut isle { if i.dirty { i.paint(); } }
            if pad.dirty { pad.paint(Some(&app.set)); }
            if app.dirty && !app.hidden {
                app.paint();
            } else if app.hidden { app.dirty = false; }
            if animate { let _ = DwmFlush(); }
        }
        let _ = UnhookWinEvent(hook);
        for k in ends { let _ = UnhookWinEvent(k); }
        if !app.follow.is_invalid() { let _ = UnhookWinEvent(app.follow); }
        pad.close();
        tray::hide_own(h);
        if let Some(i) = &mut isle { i.close(); }
        if let Some(b) = &mut bar { b.close(); }
        system::release_edge(h);
        system::restore_taskbar();
        if timing {
            let _ = std::fs::write(system::data_dir().join("timing.txt"), format!("first_paint_ms={first:.1}\nframes={}\navg_frame_ms={:.3}\nmax_frame_ms={:.3}\n", app.frames, app.frame_ms / app.frames.max(1) as f32, app.frame_max));
        }
    }
}

/// The music island belongs to the top bar and comes and goes with it.
fn set_island(isle: &mut Option<island::Island>, app: &App) {
    if app.set.topbar && isle.is_none() {
        let mut i = island::Island::new(app.mon, app.scale);
        i.conceal(app.hidden); i.refresh();
        *isle = Some(i);
        media::start(app.h, MSG_MEDIA);
    } else if !app.set.topbar { if let Some(mut i) = isle.take() { i.close(); } }
}

fn set_bar(bar: &mut Option<bar::Bar>, app: &App) {
    if app.set.topbar && bar.is_none() {
        let mut b = bar::Bar::new(app.mon, app.scale);
        b.wallpaper(app.wall.as_ref());
        b.set_pins(&app.set);
        if !app.hidden { unsafe { let _ = ShowWindow(b.h, SW_SHOWNA); } }
        *bar = Some(b);
    } else if !app.set.topbar { if let Some(mut b) = bar.take() { b.close(); } }
}

/// Send each event to the part it belongs to. Returns false to quit.
fn route(e: Event, app: &mut App, bar: &mut Option<bar::Bar>, pad: &mut launcher::Launcher, isle: &mut Option<island::Island>) -> bool {
    match e {
        Event::OpenLauncher => pad.toggle(),
        Event::OwnIcon(menu) => match if menu { tray::own_menu(app.h) } else { tray::Choice::Settings } {
            tray::Choice::Settings => pad.settings(),
            tray::Choice::Launcher => pad.show(),
            tray::Choice::Quit => return false,
            tray::Choice::Nothing => {}
        },
        Event::ThemeChanged => if theme::refresh(app.set.theme) { app.backdrop(); app.dirty = true; if let Some(b) = bar { b.retheme(); } pad.retheme(); },
        Event::Media => if let Some(i) = isle { i.refresh() },
        Event::Island(e) => if let Some(i) = isle { i.handle(e) },
        Event::TrayChanged => if let Some(b) = bar { b.set_pins(&app.set) },
        Event::BarMenu(x) => if let Some(b) = bar { match b.at(x) {
            Some(bar::Zone::Pin(n)) => b.press(n, true),
            Some(bar::Zone::Tray) => if b.choose(&mut app.set) { b.set_pins(&app.set); },
            _ => {}
        } },
        Event::BarMove(x) => if let Some(b) = bar { b.hover(x) },
        Event::BarWheel(d) => if let Some(b) = bar { b.wheel(d) },
        Event::BarClick(x) => if let Some(b) = bar { match b.at(x) {
            Some(bar::Zone::Launcher) => pad.toggle(),
            Some(bar::Zone::Tray) => b.tray(),
            Some(bar::Zone::Pin(n)) => b.press(n, false),
            Some(bar::Zone::Volume | bar::Zone::Battery | bar::Zone::Network | bar::Zone::Controls) => bar::win_key(b'A'),
            Some(bar::Zone::Clock) => bar::win_key(b'N'),
            None => {}
        } },
        Event::Launcher(ev) => match pad.handle(ev, &mut app.set) {
            launcher::Act::None => {}
            launcher::Act::Launch(id) => match app.items.iter().position(|i| i.id == id) { Some(i) if !app.items[i].windows.is_empty() => app.click(i), Some(i) => app.click(i), None => launch(parse_name(&id)) },
            launcher::Act::Pin(n, id) => if !app.set.pins.iter().any(|p| p.1 == id) {
                app.set.pins.push((n, id)); app.set.save(); app.load_pins(); app.refresh_windows();
            },
            launcher::Act::Settings => {
                if theme::refresh(app.set.theme) { if let Some(b) = bar { b.retheme(); } pad.retheme(); }
                app.load_pins(); app.refresh_windows(); app.taskbar(); set_bar(bar, app); set_island(isle, app); app.follow_front(); app.arrange(); pad.dirty = true; }
            launcher::Act::Quit => return false,
        },
        e => {
            let (was, wall, moved) = (app.hidden, matches!(e, Event::WallpaperReady), matches!(e, Event::Rebuild | Event::Reposition | Event::ExplorerRestarted));
            let restarted = matches!(e, Event::ExplorerRestarted);
            let look = matches!(e, Event::Tick | Event::Foreground);
            let settle = look || moved || matches!(e, Event::Dropped | Event::Menu(_));
            if !app.handle(e) { return false }
            if settle { app.follow_front(); app.arrange(); }
            if restarted { tray::show_own(app.h, MSG_OWN); }
            if let Some(b) = bar {
                if restarted { system::register_edge(b.h, MSG_APPBAR); }
                if moved { b.place(app.mon, app.scale); b.set_pins(&app.set); }
                if wall { b.wallpaper(app.wall.as_ref()); }
                if was != app.hidden { unsafe { let _ = ShowWindow(b.h, if app.hidden { SW_HIDE } else { SW_SHOWNA }); } }
                if look && !app.hidden { b.update(); tray::refresh(app.h, MSG_TRAY); }
            }
            if let Some(i) = isle { if moved { i.place(app.mon, app.scale); } i.conceal(app.hidden); }
            if moved { pad.place(app.mon, app.scale); }
        }
    }
    true
}

/// `--snapshot out.bmp [pointer 0..1]`: draw one frame to a file without touching the desktop.
fn snapshot_to_file(app: &mut App, args: &[String]) {
    app.wall = icons::frosted_wallpaper(app.mon.right - app.mon.left, app.mon.bottom - app.mon.top);
    app.refresh_windows();
    if let Some(p) = args.get(3).and_then(|v| v.parse::<f32>().ok()) {
        app.m = (app.w as f32 - app.rest_width()) * 0.5 + app.rest_width() * p;
        app.m_to = app.m; app.zoom = 1.0; app.zoom_to = 1.0; app.inside = true;
    }
    app.paint();
    let t = Instant::now();
    for _ in 0..200 { app.paint(); }
    let ms = t.elapsed().as_secs_f32() * 5.0;
    let px = unsafe { std::slice::from_raw_parts(app.px, app.w * app.ht) };
    let flat: Vec<u32> = px.iter().zip(&app.back).map(|(p, b)| { let mut d = *b; over(&mut d, *p); d }).collect();
    save_bmp(&args[2], app.w, app.ht, &flat);
    let _ = std::fs::write(format!("{}.txt", args[2]), format!("{}x{} frame_ms={ms:.3} items={:?}", app.w, app.ht, app.items.iter().map(|i| (&i.name, i.windows.len())).collect::<Vec<_>>()));
}

pub fn save_bmp(path: &str, w: usize, h: usize, px: &[u32]) {
    let mut out = vec![0u8; 54];
    out[0] = b'B'; out[1] = b'M';
    out[10] = 54; out[14] = 40; out[26] = 1; out[28] = 32;
    out[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes());
    for p in px { out.extend_from_slice(&p.to_le_bytes()); }
    let _ = std::fs::write(path, out);
}
