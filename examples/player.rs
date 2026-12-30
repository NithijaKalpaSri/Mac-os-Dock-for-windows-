//! player <folder> [first title] [first artist]
//! A silent two-song music player that reports itself to Windows like Spotify does. Used by tests\island.ps1.
use std::{fs, path::Path, time::Duration};
use windows::{core::*, Foundation::Uri, Media::{Core::MediaSource, MediaPlaybackType, Playback::*}, Storage::Streams::*};
fn main() -> Result<()> {
    let dir = std::env::args().nth(1).expect("folder");
    let at = |n: &str| Path::new(&dir).join(n);
    let arg = |i: usize, other: &str| std::env::args().nth(i).unwrap_or(other.to_string());
    let songs = [(arg(2, "Test song one"), arg(3, "Dock band")), ("A second song with a really long name that cannot fit".to_string(), "Another artist".to_string())];
    let list = MediaPlaybackList::new()?;
    for (i, (title, artist)) in songs.iter().enumerate() {
        let item = MediaPlaybackItem::Create(&MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(at("quiet.wav").to_string_lossy().as_ref()))?)?)?;
        let pic = InMemoryRandomAccessStream::new()?;
        let w = DataWriter::CreateDataWriter(&pic)?;
        w.WriteBytes(&fs::read(at(&format!("{i}.png"))).unwrap())?; w.StoreAsync()?.get()?; w.DetachStream()?;
        let d = item.GetDisplayProperties()?;
        d.SetType(MediaPlaybackType::Music)?;
        d.MusicProperties()?.SetTitle(&HSTRING::from(title))?; d.MusicProperties()?.SetArtist(&HSTRING::from(artist))?;
        d.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&pic)?)?;
        item.ApplyDisplayProperties(&d)?;
        list.Items()?.Append(&item)?;
    }
    let p = MediaPlayer::new()?;
    p.SetIsMuted(true)?; p.SetSource(&list)?; p.Play()?;
    while !at("stop").exists() {
        let s = p.PlaybackSession()?.PlaybackState()?;
        let _ = fs::write(at("state"), format!("{} {}", list.CurrentItemIndex()? as i32, if s == MediaPlaybackState::Playing { "Playing" } else if s == MediaPlaybackState::Paused { "Paused" } else { "Other" }));
        if at("pause").exists() { let _ = fs::remove_file(at("pause")); p.Pause()?; }
        std::thread::sleep(Duration::from_millis(60));
    }
    p.Close()
}
