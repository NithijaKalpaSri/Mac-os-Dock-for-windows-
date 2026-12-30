//! The launcher: an ordinary Windows window with a searchable grid of games and apps.
use crate::{icons, library::{self, Entry}, render::*, settings::Settings, surface::*, system, Event, QUEUE};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Ev { Move(f32, f32), Leave, Down(f32, f32), Menu(f32, f32), Wheel(f32), Char(char), Key(u16), Paint, Close, Library, Art }
pub enum Act { None, Launch(String), Pin(String, String), Settings, Quit }

const SIDE: f32 = 190.0;
const HEAD: f32 = 92.0;
const PAGES: [(&str, u32); 5] = [("Games", 0xE7FC), ("Apps", 0xE71D), ("Favourites", 0xE734), ("Recent", 0xE823), ("Settings", 0xE713)];
const MSG_LIBRARY: u32 = WM_APP + 10;
const MSG_ART: u32 = WM_APP + 11;
static FOUND: Mutex<Option<Vec<Entry>>> = Mutex::new(None);
static ART: Mutex<Vec<(String, Img)>> = Mutex::new(vec![]);

pub unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let push = |e| QUEUE.with(|q| q.borrow_mut().push(Event::Launcher(e)));
    let (x, y) = ((l.0 & 0xFFFF) as i16 as f32, (l.0 >> 16 & 0xFFFF) as i16 as f32);
    match m {
        // Drop the standard title bar but keep a true Windows frame: shadow, round corners, snapping.
        WM_NCCALCSIZE if w.0 != 0 => {
            if IsZoomed(h).as_bool() {
                let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() { p.rgrc[0] = i.rcWork; }
            }
        }
        WM_NCHITTEST => {
            let mut p = POINT { x: x as i32, y: y as i32 };
            let _ = ScreenToClient(h, &mut p);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let s = windows::Win32::UI::HiDpi::GetDpiForWindow(h).max(96) as f32 / 96.0;
            let caption = (p.y as f32) < 40.0 * s && (p.x as f32) < r.right as f32 - 138.0 * s;
            return LRESULT(if caption { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_NCACTIVATE => return LRESULT(1),
        WM_MOUSEMOVE => push(Ev::Move(x, y)),
        WM_MOUSELEAVE => push(Ev::Leave),
        WM_LBUTTONUP => push(Ev::Down(x, y)),
        WM_RBUTTONUP => push(Ev::Menu(x, y)),
        WM_MOUSEWHEEL => push(Ev::Wheel((w.0 >> 16) as i16 as f32 / 120.0)),
        WM_CHAR => if let Some(c) = char::from_u32(w.0 as u32) { push(Ev::Char(c)) },
        WM_KEYDOWN => push(Ev::Key(w.0 as u16)),
        WM_PAINT => { let _ = ValidateRect(h, None); push(Ev::Paint) }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE | WM_MOVE | WM_ACTIVATE => { push(Ev::Paint); return DefWindowProcW(h, m, w, l) }
        WM_CLOSE => push(Ev::Close),
        MSG_LIBRARY => push(Ev::Library),
        MSG_ART => push(Ev::Art),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}

pub struct Launcher {
    pub h: HWND, sf: Surface, text: TextCache, scale: f32, pub open: bool, pub dirty: bool,
    page: usize, query: String, all: Vec<Entry>, view: Vec<usize>, sel: usize, hover: (f32, f32),
    scroll: f32, scroll_to: f32, art: HashMap<String, Rc<Img>>, asked: HashSet<String>, last: Instant, wall: Option<Img>, mon: RECT, autostart: bool,
}

impl Launcher {
    pub fn new(mon: RECT, scale: f32) -> Launcher {
        Launcher { h: HWND::default(), sf: Surface::new(), text: TextCache::default(), scale, open: false, dirty: false, page: 0, query: String::new(), all: vec![], view: vec![], sel: 0, hover: (-1.0, -1.0), scroll: 0.0, scroll_to: 0.0, art: HashMap::new(), asked: HashSet::new(), last: Instant::now(), wall: None, mon, autostart: false }
    }
    pub fn place(&mut self, mon: RECT, scale: f32) { self.mon = mon; self.scale = scale; if self.open { self.text.clear(); self.art.clear(); self.asked.clear(); self.dirty = true; } }

    pub fn toggle(&mut self) {
        unsafe {
            if self.open && GetForegroundWindow() == self.h && !IsIconic(self.h).as_bool() { self.close() } else { self.show() }
        }
    }
    pub fn settings(&mut self) { self.show(); self.page = 4; self.query.clear(); self.filter(); self.dirty = true; }
    pub fn show(&mut self) {
        unsafe {
            if !self.open {
                let (w, h) = ((960.0 * self.scale) as i32, (640.0 * self.scale) as i32);
                let mut work = RECT::default();
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
                let (w, h) = (w.min(work.right - work.left), h.min(work.bottom - work.top));
                self.h = crate::window(w!("MayDockLauncher"), w!("Launcher"), WINDOW_EX_STYLE(0), WS_POPUP | WS_THICKFRAME | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX, Some(proc), (work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2, w, h);
                let round = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(self.h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
                self.frame_theme();
                let _ = DwmExtendFrameIntoClientArea(self.h, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 });
                let _ = SetWindowPos(self.h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
                self.open = true; self.page = 0; self.query.clear(); self.scroll = 0.0; self.scroll_to = 0.0;
                self.wall = icons::frosted_wallpaper(self.mon.right - self.mon.left, self.mon.bottom - self.mon.top);
                self.autostart = system::autostart();
                self.all = library::cached();
                library::apply(&mut self.all);
                self.filter();
                self.paint(None);
                let _ = ShowWindow(self.h, SW_SHOWNORMAL);
                let h = self.h.0 as isize;
                std::thread::spawn(move || {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let v = library::scan();
                    library::store(&v);
                    *FOUND.lock().unwrap() = Some(v);
                    let _ = PostMessageW(system::hwnd(h), MSG_LIBRARY, WPARAM(0), LPARAM(0));
                    CoUninitialize();
                });
            } else if IsIconic(self.h).as_bool() { let _ = ShowWindow(self.h, SW_RESTORE); }
            let _ = SetForegroundWindow(self.h);
            self.dirty = true;
        }
    }
    /// Tell Windows which colour of window frame to draw.
    pub fn frame_theme(&self) {
        let dark = BOOL::from(crate::theme::dark_apps());
        unsafe { let _ = DwmSetWindowAttribute(self.h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4); }
    }
    pub fn retheme(&mut self) { if self.open { self.frame_theme(); self.dirty = true; } }
    /// Closing releases everything the window used.
    pub fn close(&mut self) {
        if !self.open { return }
        self.open = false; self.dirty = false;
        unsafe { let _ = DestroyWindow(self.h); }
        self.h = HWND::default();
        self.sf.free(); self.text.clear();
        self.art = HashMap::new(); self.asked = HashSet::new(); self.all = vec![]; self.view = vec![]; self.wall = None;
        ART.lock().unwrap().clear();
    }

    fn filter(&mut self) {
        let q = self.query.trim().to_lowercase();
        let mut v: Vec<usize> = vec![];
        if !q.is_empty() {
            let mut s: Vec<(i32, usize)> = self.all.iter().enumerate().filter(|(_, e)| !e.hidden).filter_map(|(i, e)| library::score(e, &q).map(|k| (-k, i))).collect();
            s.sort();
            v = s.into_iter().map(|x| x.1).collect();
        } else {
            for (i, e) in self.all.iter().enumerate() {
                if e.hidden { continue }
                if match self.page { 0 => e.game, 1 => !e.game, 2 => e.fav, 3 => e.used > 0, _ => false } { v.push(i); }
            }
            if self.page == 3 { v.sort_by_key(|i| std::cmp::Reverse(self.all[*i].used)); v.truncate(24); }
        }
        self.view = v; self.sel = 0; self.scroll_to = 0.0; self.scroll = 0.0; self.dirty = true;
    }
    fn cards(&self) -> bool { self.page == 0 && self.query.trim().is_empty() }
    fn cell(&self) -> (f32, f32) { let s = self.scale; if self.cards() { (156.0 * s, 226.0 * s) } else { (112.0 * s, 116.0 * s) } }
    fn cols(&self) -> usize { (((self.sf.w as f32 - (SIDE + 40.0) * self.scale) / self.cell().0) as usize).max(1) }
    fn max_scroll(&self) -> f32 { ((self.view.len().div_ceil(self.cols())) as f32 * self.cell().1 + (HEAD + 16.0) * self.scale - self.sf.h as f32).max(0.0) }
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let s = self.scale;
        if self.page == 4 && self.query.is_empty() || x < (SIDE + 20.0) * s || y < HEAD * s { return None }
        let (cw, ch) = self.cell();
        let c = ((x - (SIDE + 20.0) * s) / cw) as usize;
        if c >= self.cols() { return None }
        let i = ((y - HEAD * s + self.scroll) / ch) as usize * self.cols() + c;
        (i < self.view.len()).then_some(i)
    }
    fn row(&self, i: usize) -> f32 { (112.0 + i as f32 * 58.0) * self.scale }
    fn page_y(&self, i: usize) -> f32 { if i == 4 { self.sf.h as f32 - 50.0 * self.scale } else { (56.0 + i as f32 * 38.0) * self.scale } }

    fn run(&mut self, i: usize) -> Act {
        let Some(e) = self.view.get(i).map(|k| &self.all[*k]) else { return Act::None };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        library::mark("used", &e.id, Some(format!("{now}|{}", e.count + 1)));
        let id = e.id.clone();
        self.close();
        Act::Launch(id)
    }

    pub fn handle(&mut self, e: Ev, set: &mut Settings) -> Act {
        if !self.open { return Act::None }
        let s = self.scale;
        match e {
            Ev::Paint => self.dirty = true,
            Ev::Close => self.close(),
            Ev::Leave => { self.hover = (-1.0, -1.0); self.dirty = true; }
            Ev::Move(x, y) => { if self.hover.0 < 0.0 { crate::track_leave(self.h); } self.hover = (x, y); self.dirty = true; }
            Ev::Wheel(d) => { self.last = Instant::now(); self.scroll_to = (self.scroll_to - d * 110.0 * s).clamp(0.0, self.max_scroll()); self.dirty = true; }
            Ev::Char(c) => {
                if c == '\u{8}' { self.query.pop(); self.filter(); }
                else if !c.is_control() && self.query.chars().count() < 60 { if c != ' ' || !self.query.is_empty() { self.query.push(c); self.filter(); } }
            }
            Ev::Key(k) => {
                let c = self.cols();
                let n = self.view.len();
                match VIRTUAL_KEY(k) {
                    VK_ESCAPE => if self.query.is_empty() { self.close(); return Act::None } else { self.query.clear(); self.filter(); },
                    VK_RETURN => return self.run(self.sel),
                    VK_LEFT => self.sel = self.sel.saturating_sub(1),
                    VK_RIGHT => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
                    VK_UP => if self.sel >= c { self.sel -= c },
                    VK_DOWN => if self.sel + c < n { self.sel += c } else { self.sel = n.saturating_sub(1) },
                    VK_TAB => { self.query.clear(); self.page = (self.page + if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 { 4 } else { 1 }) % 5; self.filter(); }
                    _ => return Act::None,
                }
                let top = (self.sel / c) as f32 * self.cell().1;
                let room = self.sf.h as f32 - HEAD * s;
                self.last = Instant::now();
                self.scroll_to = self.scroll_to.min(top).max(top + self.cell().1 + 12.0 * s - room).clamp(0.0, self.max_scroll());
                self.dirty = true;
            }
            Ev::Library => if let Some(v) = FOUND.lock().unwrap().take() {
                let (sel, sc) = (self.sel, self.scroll_to);
                self.all = v; library::apply(&mut self.all); self.filter();
                self.sel = sel.min(self.view.len().saturating_sub(1)); self.scroll_to = sc; self.scroll = sc;
            },
            Ev::Art => { for (k, i) in ART.lock().unwrap().drain(..) { self.art.insert(k, Rc::new(i)); } self.dirty = true; }
            Ev::Down(x, y) => {
                let w = self.sf.w as f32;
                if y < 32.0 * s && x > w - 138.0 * s {
                    unsafe { match ((w - x) / (46.0 * s)) as i32 {
                        0 => { self.close(); return Act::None }
                        1 => { let _ = ShowWindow(self.h, if IsZoomed(self.h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
                        _ => { let _ = ShowWindow(self.h, SW_MINIMIZE); }
                    } }
                    return Act::None
                }
                if x < SIDE * s {
                    for i in 0..5 { let t = self.page_y(i); if y >= t && y < t + 34.0 * s { self.page = i; self.query.clear(); self.filter(); } }
                    return Act::None
                }
                if self.page == 4 && self.query.is_empty() {
                    for i in 0..8 {
                        let t = self.row(i);
                        if y < t || y >= t + 50.0 * s { continue }
                        self.dirty = true;
                        match i {
                            0 => { self.autostart = !self.autostart; system::set_autostart(self.autostart); self.autostart = system::autostart(); return Act::None }
                            1 => set.hide_taskbar = !set.hide_taskbar,
                            2 => set.autohide = (set.autohide + 1) % 3,
                            3 => set.theme = (set.theme + 1) % 3,
                            4 => set.topbar = !set.topbar,
                            5 => set.zoom = !set.zoom,
                            6 => set.size = (set.size + 1) % 3,
                            _ => return Act::Quit,
                        }
                        set.save();
                        return Act::Settings
                    }
                    return Act::None
                }
                if let Some(i) = self.hit(x, y) { return self.run(i) }
            }
            Ev::Menu(x, y) => if let Some(i) = self.hit(x, y) { self.sel = i; self.paint(None); return self.menu(self.view[i]) },
        }
        Act::None
    }

    fn menu(&mut self, k: usize) -> Act {
        let e = self.all[k].clone();
        let c = unsafe {
            let Ok(m) = CreatePopupMenu() else { return Act::None };
            let add = |id: usize, t: PCWSTR| { let _ = AppendMenuW(m, MF_STRING, id, t); };
            add(1, w!("Open"));
            add(2, if e.fav { w!("Remove from favourites") } else { w!("Add to favourites") });
            add(3, w!("Keep in Dock"));
            add(4, if e.game { w!("Move to Apps") } else { w!("Move to Games") });
            add(5, w!("Hide from launcher"));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let c = TrackPopupMenu(m, TPM_RETURNCMD, p.x, p.y, 0, self.h, None).0;
            let _ = DestroyMenu(m);
            c
        };
        match c {
            1 => return self.view.iter().position(|v| *v == k).map_or(Act::None, |i| self.run(i)),
            2 => { self.all[k].fav = !e.fav; library::mark("fav", &e.id, (!e.fav).then(String::new)); }
            3 => return Act::Pin(e.name, e.id),
            4 => { self.all[k].game = !e.game; library::mark("kind", &e.id, Some(if e.game { "app" } else { "game" }.into())); }
            5 => { self.all[k].hidden = true; library::mark("hide", &e.id, Some(String::new())); }
            _ => return Act::None,
        }
        self.filter();
        Act::None
    }

    pub fn moving(&self) -> bool { self.open && (self.scroll - self.scroll_to).abs() > 0.4 }
    pub fn step(&mut self) {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        self.scroll += (self.scroll_to - self.scroll) * (1.0 - (-dt * 16.0).exp());
        if (self.scroll - self.scroll_to).abs() <= 0.4 { self.scroll = self.scroll_to; }
        self.dirty = true;
    }

    fn request(&mut self, want: Vec<(String, Entry, bool)>) {
        if want.is_empty() { return }
        for w in &want { self.asked.insert(w.0.clone()); }
        let (h, s) = (self.h.0 as isize, self.scale);
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            for (n, (k, e, card)) in want.iter().enumerate() {
                let img = if *card { cover(e, s) } else { crate::load_tile(&e.id, &e.exe, crate::tile_size(s)).1 };
                ART.lock().unwrap().push((k.clone(), img));
                if n % 6 == 5 || n + 1 == want.len() { if PostMessageW(system::hwnd(h), MSG_ART, WPARAM(0), LPARAM(0)).is_err() { break } }
            }
            CoUninitialize();
        });
    }

    pub fn paint(&mut self, set: Option<&Settings>) {
        self.dirty = false;
        if !self.open || unsafe { IsIconic(self.h).as_bool() } { return }
        let s = self.scale;
        let pal = crate::theme::palette();
        let (mut r, mut o) = (RECT::default(), POINT::default());
        unsafe { let _ = GetClientRect(self.h, &mut r); let _ = ClientToScreen(self.h, &mut o); }
        self.sf.resize(r.right.max(1) as usize, r.bottom.max(1) as usize);
        let (w, h) = (self.sf.w, self.sf.h);
        let (side, head) = ((SIDE * s) as usize, HEAD * s);
        let settings = self.page == 4 && self.query.is_empty();
        let (cw, ch) = self.cell();
        let (cols, cards, hot) = (self.cols(), self.cards(), self.hit(self.hover.0, self.hover.1));
        self.scroll = self.scroll.min(self.max_scroll());
        // Work out what is on screen first, so text and art can be fetched before drawing.
        let mut want = vec![];
        let mut cells = vec![];
        if !settings {
            for (i, k) in self.view.iter().enumerate() {
                let (x, y) = ((SIDE + 20.0) * s + (i % cols) as f32 * cw, head + (i / cols) as f32 * ch - self.scroll);
                if y > h as f32 || y + ch < head { continue }
                let e = &self.all[*k];
                let key = format!("{}{}", if cards { "c:" } else { "t:" }, e.id);
                let img = self.art.get(&key).cloned();
                if img.is_none() && !self.asked.contains(&key) { want.push((key, e.clone(), cards)); }
                let t = self.text.fit(&e.name, ((if cards { 13.0 } else { 12.0 }) * s) as i32, if cards { Face::Bold } else { Face::Text }, (cw - 16.0 * s) as usize);
                let sub = if cards { Some(self.text.fit(if e.source.is_empty() { "PC" } else { &e.source }, (11.5 * s) as i32, Face::Text, (cw - 16.0 * s) as usize)) } else { None };
                cells.push((i, x, y, img, t, sub, e.fav));
            }
        }
        let mut words: Vec<(Rc<Img>, i32, i32, [f32; 3])> = vec![];
        let mut fills: Vec<(f32, f32, f32, f32, f32, [f32; 3], f32)> = vec![];
        let mut g = |t: &str, px: f32, f: Face| self.text.get(t, (px * s) as i32, f);
        let ic = |c: u32| char::from_u32(c).unwrap().to_string();
        let title = if self.query.is_empty() { PAGES[self.page].0 } else { "Search results" };
        words.push((g(title, 22.0, Face::Bold), ((SIDE + 28.0) * s) as i32, (44.0 * s) as i32, pal.ink));
        // Search box
        let sx = (w as f32 - 268.0 * s).max((SIDE + 180.0) * s);
        fills.push((sx, 44.0 * s, 240.0 * s, 32.0 * s, 8.0 * s, pal.field, 1.0));
        words.push((g(&ic(0xE721), 14.0, Face::Glyph), (sx + 11.0 * s) as i32, (53.0 * s) as i32, pal.grey));
        let q = if self.query.is_empty() { "Type to search".to_string() } else { format!("{}|", self.query) };
        let qm = g(&q, 13.0, Face::Text);
        words.push((qm, (sx + 34.0 * s) as i32, (51.0 * s) as i32, if self.query.is_empty() { pal.grey } else { pal.ink }));
        if settings {
            if let Some(set) = set {
                let rows: [(&str, &str, Option<bool>); 8] = [
                    ("Start with Windows", "Open the dock when you sign in", Some(self.autostart)),
                    ("Hide Windows taskbar", "It comes back when you quit Dock", Some(set.hide_taskbar)),
                    ("Auto-hide dock", ["Off: the dock is always visible", "Smart: hides only when a window needs the space", "Always: slides in when you touch the bottom edge"][set.autohide.min(2) as usize], None),
                    ("Theme", ["Automatic: follows the Windows theme", "Light", "Dark"][set.theme.min(2) as usize], None),
                    ("Top bar", "Right-click its arrow to choose which tray apps stay visible", Some(set.topbar)),
                    ("Icon zoom", "Icons grow as the pointer passes over them", Some(set.zoom)),
                    ("Dock size", ["Small", "Medium", "Large"][set.size.min(2) as usize], None),
                    ("Quit Dock", "Close everything and return to the normal desktop", None),
                ];
                let x0 = (SIDE + 28.0) * s;
                for (i, (a, b, on)) in rows.iter().enumerate() {
                    let y = (112.0 + i as f32 * 58.0) * s;
                    let wide = w as f32 - x0 - 28.0 * s;
                    let over_row = self.hover.0 > x0 && self.hover.1 >= y && self.hover.1 < y + 50.0 * s;
                    fills.push((x0, y, wide, 50.0 * s, 9.0 * s, if over_row { pal.row_hot } else { pal.row }, 1.0));
                    words.push((g(a, 13.5, Face::Bold), (x0 + 14.0 * s) as i32, (y + 6.0 * s) as i32, pal.ink));
                    words.push((g(b, 12.0, Face::Text), (x0 + 14.0 * s) as i32, (y + 26.0 * s) as i32, pal.grey));
                    if let Some(on) = on {
                        let tx = x0 + wide - 54.0 * s;
                        fills.push((tx, y + 14.0 * s, 40.0 * s, 22.0 * s, 11.0 * s, if *on { pal.blue } else { pal.off }, 1.0));
                        fills.push((tx + if *on { 21.0 } else { 3.0 } * s, y + 17.0 * s, 16.0 * s, 16.0 * s, 8.0 * s, [1.0; 3], 1.0));
                    }
                }
            }
        } else if self.view.is_empty() {
            let m = if !self.query.is_empty() { "Nothing matches that search." } else { match self.page { 2 => "Right-click any game or app to add it here.", 3 => "Things you open will show up here.", _ => "Looking for games and apps…" } };
            words.push((g(m, 14.0, Face::Text), ((SIDE + 28.0) * s) as i32, (head + 20.0 * s) as i32, pal.grey));
        }
        // Standard Windows caption buttons
        let zoomed = unsafe { IsZoomed(self.h).as_bool() };
        for (i, c) in [0xE8BB, if zoomed { 0xE923 } else { 0xE922 }, 0xE921].into_iter().enumerate() {
            let x = w as f32 - (i as f32 + 1.0) * 46.0 * s;
            let on = self.hover.1 >= 0.0 && self.hover.1 < 32.0 * s && self.hover.0 >= x && self.hover.0 < x + 46.0 * s;
            if on { fills.push((x, 0.0, 46.0 * s, 32.0 * s, 0.0, if i == 0 { [0.77, 0.17, 0.11] } else { pal.hold }, 1.0)); }
            let m = g(&ic(c), 10.0, Face::Glyph);
            words.push((m.clone(), (x + 23.0 * s) as i32 - m.w as i32 / 2, (16.0 * s) as i32 - m.h as i32 / 2, if on && i == 0 { [1.0; 3] } else { pal.ink }));
        }
        let mut sidew = vec![(g("Library", 14.0, Face::Bold), (20.0 * s) as i32, (18.0 * s) as i32, pal.ink)];
        let mut sidef = vec![];
        for (i, (n, c)) in PAGES.iter().enumerate() {
            let y = if i == 4 { h as f32 - 50.0 * s } else { (56.0 + i as f32 * 38.0) * s };
            let on = self.page == i && self.query.is_empty();
            let over_it = self.hover.0 >= 0.0 && self.hover.0 < side as f32 && self.hover.1 >= y && self.hover.1 < y + 34.0 * s;
            if on || over_it { sidef.push((10.0 * s, y, side as f32 - 20.0 * s, 34.0 * s, 8.0 * s, pal.mark, if on { 0.14 } else { 0.07 })); }
            let (gi, t) = (g(&ic(*c), 16.0, Face::Glyph), g(n, 13.5, if on { Face::Bold } else { Face::Text }));
            sidew.push((gi.clone(), (20.0 * s) as i32, (y + 17.0 * s) as i32 - gi.h as i32 / 2, pal.blue));
            sidew.push((t.clone(), (46.0 * s) as i32, (y + 17.0 * s) as i32 - t.h as i32 / 2, pal.ink));
        }
        let star = g(&ic(0xE735), 13.0, Face::Glyph);
        let (mon, sel) = (self.mon, self.sel);
        let wall = self.wall.take();
        let buf = self.sf.pixels();
        buf.fill(pal.paper);
        for (i, x, y, img, t, sub, fav) in cells {
            let hovered = hot == Some(i);
            if i == sel || hovered { round_rect(buf, w, h, x + 2.0 * s, y + 2.0 * s, cw - 4.0 * s, ch - 4.0 * s, 12.0 * s, if i == sel { pal.blue } else { pal.mark }, if i == sel { pal.sel } else { 0.05 }); }
            if cards {
                let (iw, ih) = (132.0 * s, 170.0 * s);
                let (ix, iy) = ((x + (cw - iw) / 2.0).round(), (y + 10.0 * s).round());
                match &img { Some(m) => blit(buf, w, h, m, ix, iy, m.w as f32, m.h as f32, 256), None => round_rect(buf, w, h, ix, iy, iw, ih, 11.0 * s, pal.hold, 1.0) }
                stamp(buf, w, h, &t, ix as i32, (iy + ih + 5.0 * s) as i32, pal.ink, 1.0);
                if let Some(b) = sub { stamp(buf, w, h, &b, ix as i32, (iy + ih + 22.0 * s) as i32, pal.grey, 1.0); }
            } else {
                let z = 62.0 * s;
                let (ix, iy) = (x + (cw - z) / 2.0, y + 12.0 * s);
                match &img { Some(m) => { let f = z * (1.0 + 2.0 * MARGIN); blit(buf, w, h, m, ix - z * MARGIN, iy - z * MARGIN, f, f, 256) }, None => round_rect(buf, w, h, ix, iy, z, z, 14.0 * s, pal.hold, 1.0) }
                stamp(buf, w, h, &t, (x + (cw - t.w as f32) / 2.0) as i32, (iy + z + 9.0 * s) as i32, pal.ink, 1.0);
            }
            if fav { stamp(buf, w, h, &star, (x + cw - 26.0 * s) as i32, (y + 16.0 * s) as i32, [0.96, 0.68, 0.1], 1.0); }
        }
        // The header covers anything scrolled underneath it.
        for y in 0..(head as usize).min(h) { buf[y * w + side.min(w)..(y + 1) * w].fill(pal.paper); }
        for f in &fills { round_rect(buf, w, h, f.0, f.1, f.2, f.3, f.4, f.5, f.6); }
        for t in &words { stamp(buf, w, h, &t.0, t.1, t.2, t.3, 1.0); }
        // Frosted sidebar
        let mut strip = vec![pal.side; side * h];
        if let Some(i) = &wall { blit(&mut strip, side, h, i, (mon.left - o.x) as f32, (mon.top - o.y) as f32, (mon.right - mon.left) as f32, (mon.bottom - mon.top) as f32, 256); }
        let veil = pack(pal.veil[0], pal.veil[1], pal.veil[2], pal.veil_a);
        for y in 0..h { for x in 0..side.min(w) { let mut c = strip[y * side + x]; if c >> 24 < 255 { c = pal.side; } over(&mut c, veil); if x + 1 == side { over(&mut c, pal.edge); } buf[y * w + x] = c; } }
        for f in &sidef { round_rect(buf, w, h, f.0, f.1, f.2, f.3, f.4, f.5, f.6); }
        for t in &sidew { stamp(buf, w, h, &t.0, t.1, t.2, t.3, 1.0); }
        self.wall = wall;
        self.sf.present(self.h);
        self.request(want);
    }
}

/// Portrait game card: Steam's own cover, or the app icon on its own colour.
fn cover(e: &Entry, s: f32) -> Img {
    let (w, h) = ((132.0 * s) as usize, (170.0 * s) as usize);
    let mut out = Img::new(w, h);
    if let Some(c) = e.id.strip_prefix("steam://rungameid/").and_then(icons::steam_full_cover) {
        let k = (w as f32 / c.w as f32).max(h as f32 / c.h as f32);
        let (cw, ch) = (((c.w as f32 * k).ceil()) as usize, ((c.h as f32 * k).ceil()) as usize);
        let c = resize(&c, cw, ch);
        for y in 0..h { for x in 0..w { out.px[y * w + x] = c.px[(y + (ch - h) / 2) * cw + x + (cw - w) / 2]; } }
    } else {
        let t = crate::load_tile(&e.id, &e.exe, crate::tile_size(s)).1;
        let mut m = [0f32; 4];
        for p in &t.px {
            let c = [(p >> 16 & 255) as f32, (p >> 8 & 255) as f32, (p & 255) as f32];
            let v = c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
            if p >> 24 > 250 { for i in 0..3 { m[i] += c[i] / 255.0 * v; } m[3] += v; }
        }
        let c = if m[3] > 2000.0 { [m[0] / m[3], m[1] / m[3], m[2] / m[3]] } else { [0.36, 0.4, 0.52] };
        for y in 0..h {
            let k = 0.95 - 0.55 * y as f32 / h as f32;
            out.px[y * w..(y + 1) * w].fill(pack(c[0] * k, c[1] * k, c[2] * k, 1.0));
        }
        let f = t.w as f32 * 0.9;
        blit(&mut out.px, w, h, &t, (w as f32 - f) / 2.0, (h as f32 - f) / 2.0, f, f, 256);
    }
    for y in 0..h { for x in 0..w {
        let d = sdf(x as f32 + 0.5, y as f32 + 0.5, 0.0, 0.0, w as f32, h as f32, 11.0 * s);
        let p = &mut out.px[y * w + x];
        *p = mul(*p, ((0.5 - d).clamp(0.0, 1.0) * 256.0) as u32);
    } }
    out
}
