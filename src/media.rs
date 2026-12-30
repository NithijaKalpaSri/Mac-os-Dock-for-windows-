//! What is playing right now, in any app that tells Windows about it (Spotify, browsers, media players…).
//! One background thread sleeps until Windows reports a change, then publishes the new state.
use crate::{icons, render::*, system::hwnd};
use std::sync::{mpsc::*, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone)]
pub struct Now { pub title: String, pub artist: String, pub app: String, pub playing: bool, pub prev: bool, pub next: bool, pub art: Option<Arc<Img>>, /** changes with the picture */ pub art_id: u64, pos: f64, pub end: f64, at: Instant }
impl Now {
    /// Seconds into the song.
    pub fn position(&self) -> f64 { (self.pos + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 }).clamp(0.0, self.end) }
}

pub enum Ask { Toggle, Prev, Next }
enum Msg { Sessions, Song, State, Ask(Ask) }
static NOW: Mutex<Option<Now>> = Mutex::new(None);
static LINE: Mutex<Option<Sender<Msg>>> = Mutex::new(None);

pub fn now() -> Option<Now> { NOW.lock().unwrap().clone() }
pub fn ask(a: Ask) { if let Some(l) = &*LINE.lock().unwrap() { let _ = l.send(Msg::Ask(a)); } }
/// Start listening; does nothing the second time. Posts `msg` to `h` after every change.
pub fn start(h: HWND, msg: u32) {
    let mut line = LINE.lock().unwrap();
    if line.is_some() { return }
    let (tx, rx) = channel();
    *line = Some(tx.clone());
    let h = h.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Right after sign-in the service may not be up yet.
        let m = loop { match Manager::RequestAsync().and_then(|o| o.get()) { Ok(m) => break m, Err(_) => std::thread::sleep(Duration::from_secs(5)) } };
        listen(m, tx, rx, h, msg);
    });
}

struct Heard { s: Session, tokens: [windows::Foundation::EventRegistrationToken; 3] }
impl Drop for Heard {
    fn drop(&mut self) { let _ = self.s.RemovePlaybackInfoChanged(self.tokens[0]); let _ = self.s.RemoveMediaPropertiesChanged(self.tokens[1]); let _ = self.s.RemoveTimelinePropertiesChanged(self.tokens[2]); }
}
fn hear(s: Session, tx: &Sender<Msg>) -> Result<Heard> {
    let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
    let tokens = [
        s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Msg::State); Ok(()) }))?,
        s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = b.send(Msg::Song); Ok(()) }))?,
        s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = c.send(Msg::State); Ok(()) }))?,
    ];
    Ok(Heard { s, tokens })
}

fn status(s: &Session) -> Option<Status> { s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok() }
fn playing(s: &Session) -> bool { status(s) == Some(Status::Playing) }

fn listen(m: Manager, tx: Sender<Msg>, rx: Receiver<Msg>, h: isize, msg: u32) {
    let t = tx.clone();
    let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| { let _ = t.send(Msg::Sessions); Ok(()) }));
    let t = tx.clone();
    let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = t.send(Msg::State); Ok(()) }));
    let (mut all, mut chosen): (Vec<Heard>, Option<Session>) = (vec![], None);
    let (mut sessions, mut song) = (true, true);
    // The tests listen only to their own player, so they never touch the user's music.
    let only = std::env::var("DOCK_TEST_PLAYER").unwrap_or_default().to_lowercase();
    let ours = |s: &Session| only.is_empty() || s.SourceAppUserModelId().map_or(false, |i| i.to_string().to_lowercase().contains(&only));
    let mut resumed: Option<Instant> = None;
    loop {
        if sessions {
            all.clear();
            if let Ok(v) = m.GetSessions() { for i in 0..v.Size().unwrap_or(0) { if let Ok(x) = v.GetAt(i).and_then(|s| hear(s, &tx)) { if ours(&x.s) { all.push(x); } } } }
        }
        // Whatever is audible wins; a paused song only stays while nothing else plays.
        let current = m.GetCurrentSession().ok().filter(|s| ours(s));
        let id = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
        let pick = chosen.iter().filter(|c| all.iter().any(|a| a.s == **c)).chain(current.iter()).chain(all.iter().map(|a| &a.s)).find(|s| playing(s)).cloned()
            .or_else(|| chosen.as_ref().and_then(|c| all.iter().find(|a| a.s == *c || id(&a.s) == id(c)).map(|a| a.s.clone())));
        if pick != chosen { song = true; resumed = None; }
        chosen = pick;
        let old = now();
        let new = chosen.as_ref().and_then(|s| read(s, old.as_ref().filter(|_| !song), &mut resumed, old.as_ref()));
        *NOW.lock().unwrap() = new;
        unsafe { let _ = PostMessageW(hwnd(h), msg, WPARAM(0), LPARAM(0)); }
        (sessions, song) = (false, false);
        // Apps send several notices per song; answer them together.
        let Ok(first) = rx.recv() else { return };
        let mut next = Some(first);
        let until = Instant::now() + Duration::from_millis(70);
        while let Some(e) = next {
            match e {
                Msg::Sessions => { sessions = true; song = true; }
                Msg::Song => song = true,
                Msg::State => {}
                Msg::Ask(a) => if let Some(s) = &chosen { let _ = match a { Ask::Toggle => s.TryTogglePlayPauseAsync(), Ask::Prev => s.TrySkipPreviousAsync(), Ask::Next => s.TrySkipNextAsync() }; }
            }
            next = rx.recv_timeout(until.saturating_duration_since(Instant::now())).ok();
        }
    }
}

/// `keep`: the song itself has not changed, so reuse its name and picture.
fn read(s: &Session, keep: Option<&Now>, resumed: &mut Option<Instant>, old: Option<&Now>) -> Option<Now> {
    let info = s.GetPlaybackInfo().ok()?;
    let st = info.PlaybackStatus().ok()?;
    if st == Status::Closed || st == Status::Stopped { return None }
    let playing = st == Status::Playing;
    if playing && old.map_or(false, |o| !o.playing) { *resumed = Some(Instant::now()); }
    let can = info.Controls().ok();
    let (prev, next) = (can.as_ref().and_then(|c| c.IsPreviousEnabled().ok()).unwrap_or(false), can.as_ref().and_then(|c| c.IsNextEnabled().ok()).unwrap_or(false));
    let (mut pos, mut end) = (0.0, 0.0);
    if let Ok(t) = s.GetTimelineProperties() {
        let sec = |v: Result<windows::Foundation::TimeSpan>| v.map(|v| v.Duration as f64 / 1e7).unwrap_or(0.0);
        let start = sec(t.StartTime());
        pos = sec(t.Position()) - start; end = sec(t.EndTime()) - start;
        if playing {
            // The position was true when the app last reported it, which can be a while ago.
            let f = unsafe { GetSystemTimePreciseAsFileTime() };
            let clock = ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64;
            let mut age = t.LastUpdatedTime().map(|d| (clock - d.UniversalTime) as f64 / 1e7).unwrap_or(0.0).max(0.0);
            if let Some(r) = resumed { age = age.min(r.elapsed().as_secs_f64()); }
            if age < end { pos += age; }
        }
    }
    let at = Instant::now();
    if let Some(k) = keep { return Some(Now { playing, prev, next, pos, end, at, ..k.clone() }) }
    let app = app_name(&s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default());
    let mut n = Now { title: String::new(), artist: String::new(), app, playing, prev, next, art: None, art_id: 0, pos, end, at };
    if let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|o| o.get()) {
        let clean = |v: Result<HSTRING>| v.map(|h| h.to_string().split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        n.title = clean(p.Title()); n.artist = clean(p.Artist());
        if let Ok(b) = p.Thumbnail().and_then(|r| picture(&r)) {
            n.art_id = b.iter().fold(0xcbf29ce484222325, |h: u64, x| (h ^ *x as u64).wrapping_mul(0x100000001b3)).max(1);
            n.art = match old { Some(o) if o.art_id == n.art_id => o.art.clone(), _ => icons::png(&b).ok().map(|i| Arc::new(cover(&i))) };
        }
    }
    if n.title.is_empty() { n.title = n.app.clone(); }
    Some(n)
}

fn picture(r: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Vec<u8>> {
    let st = r.OpenReadAsync()?.get()?;
    let n = st.Size()?.min(8 << 20) as u32;
    let rd = DataReader::CreateDataReader(&st.GetInputStreamAt(0)?)?;
    let got = rd.LoadAsync(n)?.get()?;
    let mut b = vec![0u8; got as usize];
    rd.ReadBytes(&mut b)?;
    let _ = rd.Close(); let _ = st.Close();
    Ok(b)
}
/// The middle square, small enough to keep in memory.
fn cover(i: &Img) -> Img {
    let n = i.w.min(i.h);
    let (x, y) = ((i.w - n) / 2, (i.h - n) / 2);
    let mut o = Img::new(n, n);
    for r in 0..n { o.px[r * n..(r + 1) * n].copy_from_slice(&i.px[(y + r) * i.w + x..][..n]); }
    if n > 160 { resize(&o, 160, 160) } else { o }
}
fn app_name(id: &str) -> String {
    let n = icons::shell_item(&format!("shell:AppsFolder\\{id}")).map(|i| icons::item_name(&i)).unwrap_or_default();
    let n = if n.is_empty() { id.rsplit('\\').next().unwrap_or("").split('!').next().unwrap_or("").split('_').next().unwrap_or("").to_string() } else { n };
    n.trim_end_matches(".exe").to_string()
}
