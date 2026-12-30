//! Live tray icons: which apps have one, what it looks like, and pressing it on the user's behalf.
//! Windows records every tray icon under NotifyIconSettings; asking the shell for an icon's place tells us if it is live.
use crate::{render::*, system::{self, hwnd}};
use std::collections::HashMap;
use std::sync::{atomic::{AtomicBool, Ordering::*}, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct Icon { pub exe: String, pub name: String, /** Windows itself keeps it visible, outside the hidden menu */ pub promoted: bool, pub img: Img, /** One flat shade: recolour it to suit the bar */ pub mono: bool, h: isize, uid: u32, guid: u128, stamp: u64 }

impl Icon {
    pub fn same(&self, o: &Icon) -> bool { self.exe == o.exe && self.h == o.h && self.uid == o.uid && self.guid == o.guid && self.promoted == o.promoted && self.stamp == o.stamp }
    pub fn place(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER { cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hwnd(self.h), uID: self.uid, guidItem: GUID::from_u128(self.guid) };
        unsafe { Shell_NotifyIconGetRect(&id).ok() }
    }
}

struct Watch { icons: Vec<Icon>, pids: u64, full: u8, at: Option<Instant>, names: Option<HashMap<String, String>> }
static WATCH: Mutex<Watch> = Mutex::new(Watch { icons: vec![], pids: 0, full: 3, at: None, names: None });
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn icons() -> Vec<Icon> { WATCH.lock().unwrap().icons.clone() }

/// Look again, at most every three seconds, off the main thread. Posts `msg` to `h` if anything changed.
pub fn refresh(h: HWND, msg: u32) {
    if BUSY.load(Relaxed) || WATCH.lock().unwrap().at.map_or(false, |t| t.elapsed() < Duration::from_secs(3)) { return }
    BUSY.store(true, Relaxed);
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if scan() { let _ = PostMessageW(hwnd(h), msg, WPARAM(0), LPARAM(0)); }
        CoUninitialize();
        BUSY.store(false, Relaxed);
    });
}

fn hash(b: &[u8]) -> u64 { b.iter().fold(0xcbf29ce484222325, |h, x| (h ^ *x as u64).wrapping_mul(0x100000001b3)) }

/// The full search only runs for a few rounds after some program starts or ends; otherwise known icons are just re-checked.
unsafe fn scan() -> bool {
    let (mut ids, mut n) = (vec![0u32; 4096], 0u32);
    let _ = K32EnumProcesses(ids.as_mut_ptr(), 16384, &mut n);
    ids.truncate(n as usize / 4);
    let pids = ids.iter().fold(0u64, |a, p| a.wrapping_add((*p as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15)));
    let (old, full, mut names) = {
        let mut w = WATCH.lock().unwrap();
        w.at = Some(Instant::now());
        if w.pids != pids { w.pids = pids; w.full = 3; }
        let full = w.full > 0;
        w.full = w.full.saturating_sub(1);
        (w.icons.clone(), full, w.names.take().unwrap_or_default())
    };
    let new = if full { find(&old, &mut names) } else { old.iter().filter(|i| i.place().is_some()).cloned().collect() };
    let changed = new.len() != old.len() || new.iter().zip(&old).any(|(a, b)| !a.same(b));
    let mut w = WATCH.lock().unwrap();
    w.names = Some(names);
    if changed { w.icons = new; }
    changed
}

fn exe_of(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let (mut b, mut n) = ([0u16; 600], 600u32);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&b[..n as usize]).to_lowercase() } else { String::new() }
    }
}

/// Every window, message-only ones included, grouped by the program that owns it.
unsafe fn windows_by_exe() -> HashMap<String, Vec<isize>> {
    let (mut out, mut exes): (HashMap<String, Vec<isize>>, HashMap<u32, String>) = Default::default();
    for parent in [HWND::default(), HWND_MESSAGE] {
        let mut h = HWND::default();
        for _ in 0..20000 {
            match FindWindowExW(parent, h, None, None) { Ok(n) if !n.is_invalid() => h = n, _ => break }
            let e = exes.entry(system::pid_of(h)).or_insert_with_key(|p| exe_of(*p));
            if !e.is_empty() { out.entry(e.clone()).or_default().push(h.0 as isize); }
        }
    }
    out
}

unsafe fn value(k: HKEY, name: PCWSTR) -> Vec<u8> {
    let mut n = 0u32;
    if RegQueryValueExW(k, name, None, None, None, Some(&mut n)) != ERROR_SUCCESS || n > 1 << 20 { return vec![] }
    let mut b = vec![0u8; n as usize];
    if RegQueryValueExW(k, name, None, None, Some(b.as_mut_ptr()), Some(&mut n)) != ERROR_SUCCESS { return vec![] }
    b.truncate(n as usize);
    b
}
fn text(b: &[u8]) -> String { String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).trim_end_matches('\0').to_string() }
fn number(b: &[u8]) -> Option<u32> { b.get(..4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])) }
fn guid(s: &str) -> Option<u128> { let t: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect(); if t.len() == 32 { u128::from_str_radix(&t, 16).ok() } else { None } }
/// Paths are stored as `{known folder}\rest`.
unsafe fn expand(p: &str) -> String {
    if let (true, Some(e)) = (p.starts_with('{'), p.find('}')) {
        if let Some(g) = guid(&p[..=e]) {
            if let Ok(f) = SHGetKnownFolderPath(&GUID::from_u128(g), KNOWN_FOLDER_FLAG(0), None) {
                let s = f.to_string().unwrap_or_default() + &p[e + 1..];
                CoTaskMemFree(Some(f.0 as _));
                return s;
            }
        }
    }
    p.to_string()
}

unsafe fn find(old: &[Icon], names: &mut HashMap<String, String>) -> Vec<Icon> {
    let mut out: Vec<Icon> = vec![];
    let mut root = HKEY::default();
    if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings"), 0, KEY_READ, &mut root) != ERROR_SUCCESS { return out }
    let wins = windows_by_exe();
    for i in 0..2000 {
        let (mut b, mut n) = ([0u16; 128], 128u32);
        if RegEnumKeyExW(root, i, PWSTR(b.as_mut_ptr()), &mut n, None, PWSTR::null(), None, None) != ERROR_SUCCESS { break }
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(b.as_ptr()), 0, KEY_READ, &mut k) != ERROR_SUCCESS { continue }
        let path = expand(&text(&value(k, w!("ExecutablePath"))));
        let low = path.to_lowercase();
        let exe = low.rsplit('\\').next().unwrap_or("").to_string();
        // Explorer's own entries are the volume, network and battery icons the top bar already has.
        if let Some(hs) = wins.get(&low).filter(|_| exe != "explorer.exe") {
            let mut ic = Icon { exe, name: String::new(), promoted: number(&value(k, w!("IsPromoted"))) == Some(1), img: Img::new(0, 0), mono: false, h: 0, uid: 0, guid: 0, stamp: 0 };
            let mut live = false;
            if let Some(g) = guid(&text(&value(k, w!("IconGuid")))) { ic.guid = g; live = ic.place().is_some(); }
            if !live {
                if let Some(u) = number(&value(k, w!("UID"))) {
                    ic.guid = 0; ic.uid = u;
                    // Try the window that worked last time first.
                    let last = old.iter().find(|o| o.exe == ic.exe && o.uid == u && o.guid == 0).map(|o| o.h);
                    for h in last.iter().chain(hs) { ic.h = *h; if ic.place().is_some() { live = true; break } }
                }
            }
            if live && !out.iter().any(|o| o.h == ic.h && o.uid == ic.uid && o.guid == ic.guid) {
                let raw = value(k, w!("IconSnapshot"));
                ic.stamp = hash(&raw);
                match old.iter().find(|o| o.exe == ic.exe && o.stamp == ic.stamp) {
                    Some(o) => { ic.img = o.img.clone(); ic.mono = o.mono; }
                    None => if let Ok(p) = crate::icons::png(&raw) { ic.mono = flat(&p); ic.img = p; }
                }
                ic.name = names.entry(low).or_insert_with(|| {
                    let d = crate::icons::shell_item(&path).map(|i| crate::icons::file_description(&i)).unwrap_or_default();
                    let tip = text(&value(k, w!("InitialTooltip")));
                    let stem = path.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string();
                    [d, tip.lines().next().unwrap_or("").to_string(), stem].into_iter().map(|s| s.trim().to_string()).find(|s| !s.is_empty()).unwrap_or_default().trim_end_matches(".Root").to_string()
                }).clone();
                if ic.img.w > 0 { out.push(ic); }
            }
        }
        let _ = RegCloseKey(k);
    }
    let _ = RegCloseKey(root);
    out.sort_by(|a, b| (a.name.to_lowercase(), a.uid, a.h).cmp(&(b.name.to_lowercase(), b.uid, b.h)));
    out
}

/// All one shade of white, grey or black?
fn flat(i: &Img) -> bool {
    let (mut lo, mut hi, mut seen) = (255u32, 0u32, 0);
    for p in &i.px {
        let a = p >> 24;
        if a < 200 { continue }
        let c = [p >> 16 & 255, p >> 8 & 255, p & 255].map(|v| v * 255 / a);
        let (mn, mx) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        if mx - mn > 24 { return false }
        lo = lo.min(mn); hi = hi.max(mx); seen += 1;
    }
    seen > 0 && hi - lo < 60 && (lo > 190 || hi < 70)
}

// ---- Dock's own icon ------------------------------------------------------

fn own(h: HWND) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() } }

/// Put Dock's icon in the tray, so its settings and Quit are always within reach. Presses arrive as `msg`.
/// Off the main thread, because Explorer can be slow to answer, above all right after signing in.
pub fn show_own(h: HWND, msg: u32) {
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut d = NOTIFYICONDATAW { uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: msg, hIcon: own_picture(), ..own(hwnd(h)) };
        for (a, b) in d.szTip.iter_mut().zip("Dock".encode_utf16()) { *a = b; }
        for _ in 0..10 {
            if Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() { break }
            std::thread::sleep(Duration::from_secs(1));
        }
        // Explorer keeps its own copy of the picture.
        let _ = DestroyIcon(d.hIcon);
        CoUninitialize();
    });
}
pub fn hide_own(h: HWND) { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &own(h)); } }

unsafe fn own_picture() -> HICON {
    use windows::Win32::Graphics::Gdi::*;
    let t = GetSystemMetrics(SM_CXSMICON).max(16);
    let Ok(i) = crate::icons::png(include_bytes!("../assets/apps.png")) else { return HICON::default() };
    let mut i = resize(&i, t as usize, t as usize);
    // Icons store plain colours, not ones already multiplied by their opacity.
    for p in &mut i.px { let a = *p >> 24; if a > 0 { let c = |s: u32| ((*p >> s & 255) * 255 / a).min(255) << s; *p = a << 24 | c(16) | c(8) | c(0); } }
    let colour = CreateBitmap(t, t, 1, 32, Some(i.px.as_ptr() as _));
    let mask = CreateBitmap(t, t, 1, 1, Some(vec![0u8; (t * t) as usize].as_ptr() as _));
    let icon = CreateIconIndirect(&ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: colour }).unwrap_or_default();
    let _ = DeleteObject(colour); let _ = DeleteObject(mask);
    icon
}

pub enum Choice { Launcher, Settings, Quit, Nothing }
pub fn own_menu(h: HWND) -> Choice {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return Choice::Nothing };
        let _ = AppendMenuW(m, MF_STRING, 1, w!("Settings\u{2026}"));
        let _ = AppendMenuW(m, MF_STRING, 2, w!("Open launcher"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 3, w!("Quit Dock"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(h);
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, 0, h, None).0;
        let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        match c { 1 => Choice::Settings, 2 => Choice::Launcher, 3 => Choice::Quit, _ => Choice::Nothing }
    }
}
