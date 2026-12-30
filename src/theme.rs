//! Light and dark looks. Automatic mode follows Windows: the dock and top bar use the "Windows mode" colour,
//! the launcher uses the "app mode" colour.
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
static NOW: AtomicU8 = AtomicU8::new(0); // bit 0: dark shell, bit 1: dark apps

fn windows_is_dark(value: PCWSTR) -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, value, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) } == ERROR_SUCCESS;
    ok && v == 0
}
/// `choice`: 0 follow Windows, 1 light, 2 dark. Returns true if anything changed.
pub fn refresh(choice: u8) -> bool {
    let v = match choice { 1 => 0, 2 => 3, _ => windows_is_dark(w!("SystemUsesLightTheme")) as u8 | (windows_is_dark(w!("AppsUseLightTheme")) as u8) << 1 };
    let changed = NOW.swap(v, Relaxed) != v;
    menus(v & 1 != 0);
    changed
}
pub fn dark_shell() -> bool { NOW.load(Relaxed) & 1 != 0 }
pub fn dark_apps() -> bool { NOW.load(Relaxed) & 2 != 0 }

/// Right-click menus. Windows has no documented switch for these, so do nothing if it is missing.
fn menus(dark: bool) {
    unsafe {
        let Ok(m) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(f) = GetProcAddress(m, PCSTR(135 as *const u8)) { let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f); f(if dark { 2 } else { 3 }); }
        if let Some(f) = GetProcAddress(m, PCSTR(136 as *const u8)) { let f: extern "system" fn() = std::mem::transmute(f); f(); }
    }
}

type Rgb = [f32; 3];
pub struct Palette { pub paper: u32, pub ink: Rgb, pub grey: Rgb, pub blue: Rgb, pub field: Rgb, pub row: Rgb, pub row_hot: Rgb, pub off: Rgb, pub hold: Rgb, pub mark: Rgb, pub sel: f32, pub side: u32, pub veil: Rgb, pub veil_a: f32, pub edge: u32 }
pub fn palette() -> Palette {
    if dark_apps() {
        Palette { paper: 0xFF1D1E22, ink: [0.95, 0.955, 0.97], grey: [0.64, 0.655, 0.70], blue: [0.38, 0.62, 1.0], field: [0.175, 0.18, 0.205], row: [0.15, 0.155, 0.175], row_hot: [0.19, 0.195, 0.22], off: [0.36, 0.37, 0.41], hold: [0.2, 0.205, 0.23], mark: [1.0; 3], sel: 0.24, side: 0xFF26282F, veil: [0.12, 0.125, 0.15], veil_a: 0.80, edge: 0x60000000 }
    } else {
        Palette { paper: 0xFFFCFCFE, ink: [0.11, 0.115, 0.14], grey: [0.38, 0.39, 0.44], blue: [0.16, 0.40, 0.92], field: [0.93, 0.932, 0.95], row: [0.955, 0.957, 0.97], row_hot: [0.925, 0.93, 0.95], off: [0.72, 0.73, 0.77], hold: [0.9, 0.905, 0.925], mark: [0.15, 0.2, 0.36], sel: 0.12, side: 0xFFDDE1EE, veil: [0.93, 0.94, 0.975], veil_a: 0.80, edge: 0x18000000 }
    }
}
