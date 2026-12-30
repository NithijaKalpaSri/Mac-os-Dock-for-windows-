//! Finds games and apps, and remembers favourites, hidden items and recent use.
use crate::{icons, system};
use std::path::{Path, PathBuf};

#[derive(Clone, Default, Debug)]
pub struct Entry { pub id: String, pub name: String, pub exe: String, pub source: String, pub game: bool, pub fav: bool, pub hidden: bool, pub used: u64, pub count: u32 }

fn field(t: &str, k: &str) -> String {
    // Works for both Steam's  "name"  "Among Us"  and Epic's  "DisplayName": "Fortnite"
    let Some(i) = t.find(&format!("\"{k}\"")) else { return String::new() };
    let rest = &t[i + k.len() + 2..];
    let Some(a) = rest.find('"') else { return String::new() };
    let mut out = String::new();
    let mut ch = rest[a + 1..].chars();
    while let Some(c) = ch.next() { match c { '"' => break, '\\' => out.extend(ch.next()), c => out.push(c) } }
    out
}

fn steam(out: &mut Vec<Entry>) {
    let Some(i) = icons::shell_item("shell:AppsFolder\\{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\Steam\\Steam.exe") else { return };
    let exe = icons::link_target(&i);
    let Some(root) = Path::new(&exe).parent() else { return };
    let mut libs = vec![root.to_path_buf()];
    if let Ok(t) = std::fs::read_to_string(root.join("steamapps\\libraryfolders.vdf")) {
        for (i, _) in t.match_indices("\"path\"") { let p = PathBuf::from(field(&t[i..], "path")); if !libs.iter().any(|l| l.as_os_str().eq_ignore_ascii_case(p.as_os_str())) { libs.push(p); } }
    }
    for l in libs {
        let Ok(d) = std::fs::read_dir(l.join("steamapps")) else { continue };
        for f in d.flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if !n.starts_with("appmanifest_") { continue }
            let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
            let (id, name) = (field(&t, "appid"), field(&t, "name"));
            if id.is_empty() || id == "228980" || name.starts_with("Proton") || name.starts_with("Steam Linux Runtime") { continue }
            out.push(Entry { id: format!("steam://rungameid/{id}"), name, source: "Steam".into(), game: true, used: field(&t, "LastPlayed").parse().unwrap_or(0), ..Default::default() });
        }
    }
}

fn epic(out: &mut Vec<Entry>) {
    let base = std::env::var("ProgramData").unwrap_or_default();
    let Ok(d) = std::fs::read_dir(Path::new(&base).join("Epic\\EpicGamesLauncher\\Data\\Manifests")) else { return };
    for f in d.flatten() {
        let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
        let (name, app, dir, exe) = (field(&t, "DisplayName"), field(&t, "AppName"), field(&t, "InstallLocation"), field(&t, "LaunchExecutable"));
        if name.is_empty() || app.is_empty() || exe.is_empty() { continue }
        out.push(Entry { id: format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true"), name, exe: format!("{dir}\\{}", exe.replace('/', "\\")), source: "Epic Games".into(), game: true, ..Default::default() });
    }
}

fn noise(name: &str, target: &str) -> bool {
    let (n, t) = (name.to_lowercase(), target.to_lowercase());
    t.starts_with("http") || [".txt", ".chm", ".html", ".htm", ".url", ".pdf", ".rtf"].iter().any(|e| t.ends_with(e))
        || ["uninstall", "release notes", "documentation", "website", "reset preferences", "module docs", "skinned"].iter().any(|w| n.contains(w))
}

pub fn scan() -> Vec<Entry> {
    let mut v = vec![];
    steam(&mut v);
    epic(&mut v);
    for (name, id) in icons::start_menu() {
        if id.starts_with("steam://") && v.iter().any(|e| e.id == id) { continue }
        if v.iter().any(|e| e.source == "Epic Games" && e.name == name) { continue }
        let sh = icons::shell_item(&crate::parse_name(&id));
        let exe = sh.as_ref().map(icons::link_target).unwrap_or_default();
        if noise(&name, if exe.is_empty() { &id } else { &exe }) { continue }
        let pack = sh.as_ref().map(|i| icons::item_prop(i, icons::key(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3, 15))).unwrap_or_default();
        let store = id.contains('!');
        let known = store && ["Minecraft", "Mahjong", "Solitaire"].iter().any(|k| id.contains(k));
        let game = id.starts_with("steam://") || known || (!pack.is_empty() && Path::new(&pack).join("MicrosoftGame.config").exists()) || (!exe.is_empty() && system::is_game_path(&exe));
        let source = if id.starts_with("steam://") { "Steam" } else if game && store { "Microsoft Store" } else { "" };
        v.push(Entry { id, name, exe: exe.to_lowercase(), source: source.into(), game, ..Default::default() });
    }
    v.sort_by_key(|e| e.name.to_lowercase());
    v
}

fn list() -> PathBuf { system::data_dir().join("cache\\library.txt") }
fn marks() -> PathBuf { system::data_dir().join("library.ini") }

/// Last scan, so the launcher opens instantly while a fresh scan runs behind it.
pub fn cached() -> Vec<Entry> {
    std::fs::read_to_string(list()).unwrap_or_default().lines().filter_map(|l| {
        let p: Vec<&str> = l.split('\t').collect();
        (p.len() == 6).then(|| Entry { id: p[0].into(), name: p[1].into(), exe: p[2].into(), source: p[3].into(), game: p[4] == "1", used: p[5].parse().unwrap_or(0), ..Default::default() })
    }).collect()
}
pub fn store(v: &[Entry]) {
    let _ = std::fs::create_dir_all(system::data_dir().join("cache"));
    let _ = std::fs::write(list(), v.iter().map(|e| format!("{}\t{}\t{}\t{}\t{}\t{}\n", e.id, e.name.replace('\t', " "), e.exe, e.source, e.game as u8, e.used)).collect::<String>());
}
/// Apply the user's own choices on top of a scan.
pub fn apply(v: &mut [Entry]) {
    for l in std::fs::read_to_string(marks()).unwrap_or_default().lines() {
        let Some((k, r)) = l.split_once('=') else { continue };
        let mut p = r.rsplitn(if k == "used" { 3 } else if k == "kind" { 2 } else { 1 }, '|').collect::<Vec<_>>();
        p.reverse();
        let Some(e) = v.iter_mut().find(|e| e.id == p[0]) else { continue };
        match (k, p.len()) {
            ("fav", _) => e.fav = true,
            ("hide", _) => e.hidden = true,
            ("kind", 2) => e.game = p[1] == "game",
            ("used", 3) => { e.used = e.used.max(p[1].parse().unwrap_or(0)); e.count = p[2].parse().unwrap_or(0); }
            _ => {}
        }
    }
}
/// Replace (or, with None, remove) one remembered line.
pub fn mark(kind: &str, id: &str, value: Option<String>) {
    let old = std::fs::read_to_string(marks()).unwrap_or_default();
    let (a, b) = (format!("{kind}={id}"), format!("{kind}={id}|"));
    let mut t: String = old.lines().filter(|l| *l != a && !l.starts_with(&b)).map(|l| format!("{l}\n")).collect();
    if let Some(v) = value { t += &if v.is_empty() { format!("{a}\n") } else { format!("{b}{v}\n") }; }
    let _ = std::fs::write(marks(), t);
}

/// Higher is better; None means no match.
pub fn score(e: &Entry, q: &str) -> Option<i32> {
    let n = e.name.to_lowercase();
    let base = if n == q { 1000 } else if n.starts_with(q) { 800 }
        else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) { 600 }
        else if n.contains(q) { 400 }
        else if n.split_whitespace().filter_map(|w| w.chars().next()).collect::<String>().starts_with(q) { 300 }
        else { let mut it = n.chars(); if q.len() > 2 && q.chars().all(|c| it.any(|x| x == c)) { 100 } else { return None } };
    Some(base + e.count.min(50) as i32 * 2 + e.fav as i32 * 40 - n.len().min(60) as i32 / 4)
}
