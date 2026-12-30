use crate::{icons, system};

#[derive(Clone)]
pub struct Settings { pub hide_taskbar: bool, pub topbar: bool, pub zoom: bool, pub size: u8, /** 0 off, 1 smart, 2 always */ pub autohide: u8, /** 0 follow Windows, 1 light, 2 dark */ pub theme: u8, pub pins: Vec<(String, String)>, pub hide_for: Vec<String>, /** tray icons the user switched on or off in the top bar, by program */ pub tray: Vec<(String, bool)> }

impl Settings {
    fn path() -> std::path::PathBuf { system::data_dir().join("dock.ini") }
    pub fn base(&self) -> f32 { [38.0, 46.0, 54.0][self.size.min(2) as usize] }
    pub fn load() -> Settings {
        let mut s = Settings { hide_taskbar: true, topbar: true, zoom: true, size: 1, autohide: 0, theme: 0, pins: vec![], hide_for: vec![], tray: vec![] };
        if let Ok(t) = std::fs::read_to_string(Self::path()) {
            for l in t.trim_start_matches('\u{feff}').lines() {
                match l.split_once('=') {
                    Some(("hide_taskbar", v)) => s.hide_taskbar = v.trim() != "0",
                    Some(("topbar", v)) => s.topbar = v.trim() != "0",
                    Some(("zoom", v)) => s.zoom = v.trim() != "0",
                    Some(("size", v)) => s.size = v.trim().parse().unwrap_or(1).min(2),
                    Some(("autohide", v)) => s.autohide = v.trim().parse().unwrap_or(0).min(2),
                    Some(("theme", v)) => s.theme = v.trim().parse().unwrap_or(0).min(2),
                    Some(("pin", v)) => if let Some((n, t)) = v.split_once('|') { s.pins.push((n.trim().into(), t.trim().into())); },
                    Some(("tray", v)) => if let Some(e) = v.trim().get(1..) { s.tray.push((e.to_lowercase(), v.trim().starts_with('+'))); },
                    Some(("hide_for", v)) => s.hide_for.push(v.trim().to_lowercase()),
                    _ => {}
                }
            }
        } else {
            let all = icons::start_menu();
            for want in ["File Explorer", "Microsoft Edge", "Google Chrome", "Firefox", "Brave", "Visual Studio Code", "Steam", "Among Us", "Roblox", "Spotify", "WhatsApp", "Photos", "Settings"] {
                if let Some((n, id)) = all.iter().find(|(n, _)| n == want) { s.pins.push((n.clone(), id.clone())); }
            }
            s.save();
        }
        s
    }
    /// Icons that Windows was already told to keep visible start out visible here too.
    pub fn shows(&self, i: &crate::tray::Icon) -> bool { self.tray.iter().find(|t| t.0 == i.exe).map_or(i.promoted, |t| t.1) }
    pub fn save(&self) {
        let mut t = format!("hide_taskbar={}\ntopbar={}\nzoom={}\nsize={}\nautohide={}\ntheme={}\n", self.hide_taskbar as u8, self.topbar as u8, self.zoom as u8, self.size, self.autohide, self.theme);
        for (n, id) in &self.pins { t += &format!("pin={n}|{id}\n"); }
        for (e, on) in &self.tray { t += &format!("tray={}{e}\n", if *on { '+' } else { '-' }); }
        for e in &self.hide_for { t += &format!("hide_for={e}\n"); }
        let _ = std::fs::write(Self::path(), t);
    }
}
