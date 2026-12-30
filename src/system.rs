//! Everything that talks to the rest of the desktop: open windows, games, the Windows taskbar.
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(h: isize) -> HWND { HWND(h as *mut _) }

/// Where settings live: next to the program if a dock.ini is already there, otherwise in the user's own AppData folder,
/// so a single downloaded Dock.exe leaves nothing beside itself.
pub fn data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let here = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        if here.join("dock.ini").exists() { return here }
        let Some(d) = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Dock")) else { return here };
        if std::fs::create_dir_all(&d).is_ok() { d } else { here }
    }).clone()
}

unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
    let v = &mut *(l.0 as *mut Vec<isize>);
    if !IsWindowVisible(h).as_bool() { return TRUE }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    let app = ex & WS_EX_APPWINDOW.0 != 0;
    if !app && (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false)) { return TRUE }
    if GetWindowTextLengthW(h) == 0 { return TRUE }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 { return TRUE }
    if matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { return TRUE }
    if pid_of(h) == std::process::id() { return TRUE }
    v.push(h.0 as isize);
    TRUE
}

/// Windows that belong in a dock, topmost first.
pub fn app_windows() -> Vec<isize> {
    let mut v: Vec<isize> = vec![];
    unsafe { let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize)); }
    v
}

pub fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}
pub fn title(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}
pub fn pid_of(h: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut p)); } p }

/// (AppUserModelID, exe path) of a window. Uses read-only queries, never injects into the app.
pub fn identify(h: HWND) -> (String, String) {
    let (mut id, mut exe) = (String::new(), String::new());
    unsafe {
        if let Ok(ps) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(h) {
            let k = crate::icons::key(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3, 5);
            if let Ok(v) = ps.GetValue(&k) { id = BSTR::try_from(&v).map(|b| b.to_string()).unwrap_or_default(); }
        }
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid_of(h)) {
            let mut b = [0u16; 1024];
            let mut n = 1024;
            if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() { exe = String::from_utf16_lossy(&b[..n as usize]); }
            if id.is_empty() {
                let mut n = 512u32;
                if GetApplicationUserModelId(p, &mut n, PWSTR(b.as_mut_ptr())) == ERROR_SUCCESS && n > 1 { id = String::from_utf16_lossy(&b[..n as usize - 1]); }
            }
            let _ = CloseHandle(p);
        }
    }
    (id, exe)
}

pub fn is_game_path(exe: &str) -> bool {
    let e = exe.to_lowercase();
    if e.contains("\\steamapps\\common\\") || e.contains("\\xboxgames\\") || e.contains("\\gog games\\") || e.contains("\\ubisoft game launcher\\games\\") { return true }
    if (e.contains("\\epic games\\") || e.contains("\\riot games\\")) && !e.contains("launcher") && !e.contains("riot client") { return true }
    Path::new(exe).ancestors().skip(1).take(4).any(|d| d.join("MicrosoftGame.config").exists())
}

pub fn covers_monitor(h: HWND, mon: &RECT) -> bool {
    if matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "ForegroundStaging" | "Windows.UI.Core.CoreWindow") { return false }
    let mut r = RECT::default();
    unsafe {
        if IsZoomed(h).as_bool() && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 { return false }
        GetWindowRect(h, &mut r).is_ok() && r.left <= mon.left && r.top <= mon.top && r.right >= mon.right && r.bottom >= mon.bottom
    }
}

pub fn primary_monitor() -> RECT {
    unsafe {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        i.rcMonitor
    }
}

// ---- Windows taskbar -------------------------------------------------------

fn trays() -> Vec<HWND> {
    let mut v = vec![];
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), None) { v.push(h); }
        let mut prev = HWND::default();
        while let Ok(h) = FindWindowExW(None, prev, w!("Shell_SecondaryTrayWnd"), None) { v.push(h); prev = h; }
    }
    v
}
fn bar() -> APPBARDATA { APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() } }
fn note() -> PathBuf { data_dir().join("taskbar.restore") }

const LAYERED: u32 = WS_EX_LAYERED.0;
fn is_layered(h: HWND) -> bool { unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & LAYERED != 0 } }

/// Fully transparent as well as hidden, so even if Windows shows it for a moment there is nothing to see.
fn conceal(h: HWND) {
    unsafe {
        if !is_layered(h) { SetWindowLongW(h, GWL_EXSTYLE, (GetWindowLongW(h, GWL_EXSTYLE) as u32 | LAYERED) as i32); }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        let _ = ShowWindow(h, SW_HIDE);
    }
}
fn reveal(h: HWND, was_layered: bool) {
    unsafe {
        if is_layered(h) {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            if !was_layered { SetWindowLongW(h, GWL_EXSTYLE, (GetWindowLongW(h, GWL_EXSTYLE) as u32 & !LAYERED) as i32); }
        }
        let _ = ShowWindow(h, SW_SHOWNA);
    }
}

/// Hide the taskbar. The original state is written down first so it can always be put back.
pub fn hide_taskbar() {
    unsafe {
        if !note().exists() {
            let state = SHAppBarMessage(ABM_GETSTATE, &mut bar());
            let layered = trays().first().map_or(false, |h| is_layered(*h));
            // Without the note we could not restore, so do not go further.
            if std::fs::write(note(), format!("{state} {}", layered as u8)).is_err() { return }
        }
        let mut d = bar();
        d.lParam = LPARAM(ABS_AUTOHIDE as isize);
        SHAppBarMessage(ABM_SETSTATE, &mut d);
        for h in trays() { conceal(h); }
        watch_taskbar();
    }
}
/// Safety net; the watcher below normally gets there first.
pub fn keep_taskbar_hidden() {
    if BORROWED.load(std::sync::atomic::Ordering::Relaxed) { return }
    for h in trays() { if unsafe { IsWindowVisible(h).as_bool() } || !is_layered(h) { conceal(h); } }
}
pub fn restore_taskbar() {
    unwatch_taskbar();
    let Ok(s) = std::fs::read_to_string(note()) else { return };
    let mut p = s.split_whitespace();
    unsafe {
        let mut d = bar();
        d.lParam = LPARAM(p.next().and_then(|v| v.parse().ok()).unwrap_or(0));
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
    let layered = p.next() == Some("1");
    for h in trays() { reveal(h, layered); }
    let _ = std::fs::remove_file(note());
}

static WATCH: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Ask Windows to tell us the instant the taskbar's own thread shows a window.
fn watch_taskbar() {
    unwatch_taskbar();
    let Some(h) = trays().first().copied() else { return };
    unsafe {
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(h, Some(&mut pid));
        let k = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, tid, WINEVENT_OUTOFCONTEXT);
        WATCH.store(k.0 as isize, std::sync::atomic::Ordering::Relaxed);
    }
}
fn unwatch_taskbar() {
    let k = WATCH.swap(0, std::sync::atomic::Ordering::Relaxed);
    if k != 0 { unsafe { let _ = UnhookWinEvent(HWINEVENTHOOK(k as *mut _)); } }
}
unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if BORROWED.load(std::sync::atomic::Ordering::Relaxed) { return }
    if obj == 0 && WATCH.load(std::sync::atomic::Ordering::Relaxed) != 0 && matches!(class(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { conceal(h); }
}

/// True for the moment the (still fully transparent) taskbar is switched on so its tray button can be pressed.
static BORROWED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Open or close Windows' own hidden-icons menu, placed under the top bar with its right edge at `right`.
pub fn toggle_tray(right: i32, top: i32) {
    use std::sync::atomic::Ordering::*;
    if BORROWED.swap(true, AcqRel) { return }
    std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        if let Some(tray) = trays().first().copied() {
            let concealed = !IsWindowVisible(tray).as_bool();
            if concealed { let _ = ShowWindow(tray, SW_SHOWNA); }
            let menu = || FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok();
            let was_open = menu().map_or(false, |m| IsWindowVisible(m).as_bool());
            if was_open {
                crate::bar::tap(0x1B); // Escape closes the menu
                for _ in 0..60 { if !menu().map_or(false, |m| IsWindowVisible(m).as_bool()) { break } std::thread::sleep(std::time::Duration::from_millis(5)); }
            } else if press_chevron(tray).is_some() {
                for _ in 0..200 {
                    if let Some(m) = menu().filter(|m| IsWindowVisible(*m).as_bool()) {
                        // Windows places it beside the taskbar, sometimes twice, so hold it for a few frames.
                        for _ in 0..12 {
                            let mut r = RECT::default();
                            let _ = GetWindowRect(m, &mut r);
                            let x = right - (r.right - r.left);
                            if r.left != x || r.top != top { let _ = SetWindowPos(m, HWND_TOPMOST, x, top, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
                            std::thread::sleep(std::time::Duration::from_millis(12));
                        }
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            if concealed { conceal(tray); }
        }
        BORROWED.store(false, Release);
        windows::Win32::System::Com::CoUninitialize();
    });
}

fn fade(h: HWND, clear: bool) {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if clear { SetWindowLongW(h, GWL_EXSTYLE, (ex | LAYERED) as i32); let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA); }
        else if ex & LAYERED != 0 { let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA); SetWindowLongW(h, GWL_EXSTYLE, (ex & !LAYERED) as i32); }
    }
}

/// Press a tray icon for the user. The menu holding it is opened fully transparent, with the icon right behind the
/// one in the top bar, so anything the app opens appears where the user clicked.
pub fn press_tray(icon: crate::tray::Icon, x: i32, y: i32, context: bool) {
    use std::sync::atomic::Ordering::*;
    use windows::Win32::System::Com::*;
    if BORROWED.swap(true, AcqRel) { return }
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let nap = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        let menu = || FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok();
        let open = || menu().filter(|m| IsWindowVisible(*m).as_bool());
        if let Some(tray) = trays().first().copied() {
            let concealed = !IsWindowVisible(tray).as_bool();
            if concealed { let _ = ShowWindow(tray, SW_SHOWNA); }
            // It may sit on the taskbar itself, or in the hidden-icons menu.
            if !on_taskbar(tray, &icon, context) {
                if open().is_none() {
                    if let Some(m) = menu() { fade(m, true); }
                    let _ = press_chevron(tray);
                    for _ in 0..200 { if open().is_some() { break } nap(5); }
                }
                if let Some(m) = open() {
                    fade(m, true);
                    for _ in 0..8 {
                        let mut r = RECT::default();
                        let _ = GetWindowRect(m, &mut r);
                        if let Some(p) = icon.place() {
                            let (dx, dy) = (x - (p.left + p.right) / 2, y - (p.top + p.bottom) / 2);
                            if dx != 0 || dy != 0 { let _ = SetWindowPos(m, HWND_TOPMOST, r.left + dx, r.top + dy, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
                        }
                        nap(12);
                    }
                    if let Ok(ui) = automation() { for _ in 0..25 { if press_icon(&ui, m, &icon, context) { break } nap(20); } }
                    // It closes by itself once the app takes over; if the app opened nothing, close it.
                    for n in 0..120 {
                        if !IsWindowVisible(m).as_bool() { break }
                        if n == 60 && GetForegroundWindow() == m { crate::bar::tap(0x1B); }
                        nap(10);
                    }
                    if IsWindowVisible(m).as_bool() { let _ = ShowWindow(m, SW_HIDE); }
                }
                if let Some(m) = menu() { fade(m, false); }
            }
            if concealed { conceal(tray); }
        }
        BORROWED.store(false, Release);
        CoUninitialize();
    });
}
unsafe fn automation() -> Result<IUIAutomation> { windows::Win32::System::Com::CoCreateInstance(&CUIAutomation, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER) }

/// Find the button whose corner is where the shell says this icon is, and press it.
unsafe fn press_icon(ui: &IUIAutomation, holder: HWND, icon: &crate::tray::Icon, context: bool) -> bool {
    let go = || -> Option<()> {
        let c = ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("NotifyItemIcon")).ok()?;
        let all = ui.ElementFromHandle(holder).and_then(|e| e.FindAll(TreeScope_Descendants, &c)).ok()?;
        let p = icon.place()?;
        let near = |e: &IUIAutomationElement| e.CurrentBoundingRectangle().map_or(i32::MAX, |r| (r.left - p.left).abs() + (r.top - p.top).abs());
        let (d, e) = (0..all.Length().ok()?).filter_map(|i| all.GetElement(i).ok()).map(|e| (near(&e), e)).min_by_key(|b| b.0)?;
        if d > 24 { return None }
        if context { return e.cast::<IUIAutomationElement3>().ok()?.ShowContextMenu().ok() }
        let v: IUIAutomationInvokePattern = e.GetCurrentPatternAs(UIA_InvokePatternId).ok()?;
        v.Invoke().ok()
    };
    go().is_some()
}
unsafe fn on_taskbar(tray: HWND, icon: &crate::tray::Icon, context: bool) -> bool {
    let Ok(ui) = automation() else { return false };
    let Ok(c) = ui.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("SystemTray.NormalButton")) else { return false };
    for n in 0..40 {
        // A slid-away taskbar unloads its buttons; Win+B loads them again.
        if n == 1 { crate::bar::win_key(b'B'); }
        if ui.ElementFromHandle(tray).and_then(|e| e.FindFirst(TreeScope_Descendants, &c)).is_ok() {
            for _ in 0..3 { if press_icon(&ui, tray, icon, context) { return true } std::thread::sleep(std::time::Duration::from_millis(15)); }
            return false
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}
/// Press the "show hidden icons" arrow through accessibility, which works in every display language.
unsafe fn press_chevron(tray: HWND) -> Option<()> {
    let ui: IUIAutomation = windows::Win32::System::Com::CoCreateInstance(&CUIAutomation, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER).ok()?;
    let id = ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("SystemTrayIcon")).ok()?;
    let cls = ui.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("SystemTray.NormalButton")).ok()?;
    let both = ui.CreateAndCondition(&id, &cls).ok()?;
    for n in 0..75 {
        // A slid-away taskbar unloads its buttons. Win+B is Windows' own shortcut to the tray and loads them again.
        if n == 1 || n == 38 { crate::bar::win_key(b'B'); }
        if let Ok(b) = ui.ElementFromHandle(tray).and_then(|e| e.FindFirst(TreeScope_Descendants, &both)) {
            let p: IUIAutomationInvokePattern = b.GetCurrentPatternAs(UIA_InvokePatternId).ok()?;
            return p.Invoke().ok();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    None
}

/// Tiny second process: sleeps until the dock is gone, then puts the taskbar back if the dock could not.
pub fn guard(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { WaitForSingleObject(p, INFINITE); }
    }
    restore_taskbar();
}
pub fn spawn_guard() {
    // One helper covers the whole run, however often the setting is switched.
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) { return }
    if let Ok(e) = std::env::current_exe() {
        let _ = std::process::Command::new(e).args(["--guard", &std::process::id().to_string()]).spawn();
    }
}

// ---- Screen edges and start-up ------------------------------------------

thread_local!(static GIVEN: std::cell::RefCell<std::collections::HashMap<isize, RECT>> = Default::default());
pub fn register_edge(h: HWND, msg: u32) {
    GIVEN.with(|g| g.borrow_mut().remove(&(h.0 as isize)));
    let mut d = APPBARDATA { hWnd: h, uCallbackMessage: msg, ..bar() };
    unsafe { SHAppBarMessage(ABM_NEW, &mut d); }
}
pub fn release_edge(h: HWND) { GIVEN.with(|g| g.borrow_mut().remove(&(h.0 as isize))); let mut d = APPBARDATA { hWnd: h, ..bar() }; unsafe { SHAppBarMessage(ABM_REMOVE, &mut d); } }

/// Where the strip would go, without taking any space from other windows.
pub fn float_edge(h: HWND, msg: u32, mon: RECT, need: i32) -> RECT {
    if GIVEN.with(|g| g.borrow().contains_key(&(h.0 as isize))) { release_edge(h); register_edge(h, msg); }
    let mut d = APPBARDATA { hWnd: h, uEdge: ABE_BOTTOM, rc: mon, ..bar() };
    d.rc.top = d.rc.bottom - need;
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut d); }
    d.rc
}
/// Does any open window (or our own launcher) reach into this area?
pub fn covered(area: &RECT) -> bool {
    let mut v = app_windows();
    if let Ok(h) = unsafe { FindWindowW(w!("MayDockLauncher"), None) } { v.push(h.0 as isize); }
    v.into_iter().map(hwnd).any(|h| unsafe {
        if IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() { return false }
        // The real frame, without the invisible resize border.
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, 16).is_err() { return false }
        r.left < area.right && r.right > area.left && r.top < area.bottom && r.bottom > area.top
    })
}

/// Reserve screen space the same way the Windows taskbar does, and return the strip we were given.
pub fn reserve_edge(h: HWND, edge: u32, mon: RECT, need: i32) -> RECT {
    let mut d = APPBARDATA { hWnd: h, uEdge: edge, rc: mon, ..bar() };
    let fit = |r: &mut RECT| if edge == ABE_TOP { r.bottom = r.top + need } else { r.top = r.bottom - need };
    unsafe {
        fit(&mut d.rc);
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        fit(&mut d.rc);
        // Every ABM_SETPOS notifies the other bars. Skip it when nothing changed, or two bars would answer each other forever.
        if GIVEN.with(|g| g.borrow().get(&(h.0 as isize)) == Some(&d.rc)) { return d.rc }
        SHAppBarMessage(ABM_SETPOS, &mut d);
        GIVEN.with(|g| g.borrow_mut().insert(h.0 as isize, d.rc));
    }
    d.rc
}

use windows::Win32::System::Registry::*;
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub fn autostart() -> bool { unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Dock"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS } }
pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(e) = std::env::current_exe() else { return };
            let v: Vec<u16> = format!("\"{}\"", e.display()).encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Dock"), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2);
        } else { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Dock")); }
    }
}
