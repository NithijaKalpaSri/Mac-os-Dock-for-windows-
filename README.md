# Dock

A light macOS-style dock, top bar and app launcher for Windows 11, written in Rust. It is a single file of about 1 MB, needs no installation and uses only Windows' own components.

![Dock on a Windows 11 desktop](docs/images/desktop.jpg)

<sub>The clock, weather and other widgets on the right are a separate app and are not part of Dock.</sub>

## Features

- **Dock** with pinned and running apps, icon zoom, drag to rearrange, and smart auto-hide
- **Top bar** with tray apps, volume, battery, network and clock
- **Music island** that appears only while something is playing
- **Launcher** that lists your games and apps, with search, favourites and recent items
- **Light and dark themes** that follow Windows
- **Replaces the taskbar** while it runs, and puts it back when you quit or if Dock crashes
- **Tray icon** for reaching Settings or quitting at any time
- **Steps aside for games**: hides for full-screen apps

### Dock

Icons grow as the pointer passes over them.

![Dock icons growing under the pointer](docs/images/dock-zoom.jpg)

### Music island

Shows the cover and song in the middle of the top bar. Point at it to open the controls. It works with Spotify, browsers and any other player that reports to Windows' media controls.

![The open music island with cover, progress and buttons](docs/images/music-island.jpg)

### Launcher

Press **Alt + `** or click the four squares at the top left, then start typing.

| Games | Apps |
|---|---|
| ![Launcher showing games](docs/images/launcher-games.jpg) | ![Launcher showing apps](docs/images/launcher-apps.jpg) |

### Settings and themes

| Settings | Light theme |
|---|---|
| ![Settings page](docs/images/settings.jpg) | ![Light theme](docs/images/light-theme.jpg) |

## Install

1. Download `Dock.exe` from [Releases](../../releases).
2. Put it in a folder where it can stay, and open it.
3. To open it every time you sign in, turn on **Start with Windows** in the launcher's Settings.

The file is not code-signed, so Windows may show "Windows protected your PC". Choose **More info → Run anyway** if you trust the source, or build it yourself as described below.

**To quit** and get the taskbar back, right-click Dock's icon among the hidden tray icons and choose **Quit Dock**, or press **Ctrl + Alt + Shift + D**. Open `Dock.exe` to start it again.

**To uninstall**, turn off **Start with Windows**, quit Dock, then delete `Dock.exe` and the folder `%LOCALAPPDATA%\Dock`.

## Controls

| Do this | To |
|---|---|
| First dock button | Open the Windows Start menu |
| Alt + ` or the four squares | Open or close the launcher |
| Drag a dock icon | Move it; drag a running app among the pinned ones to keep it |
| Right-click a dock icon | Pin it, close it, or hide the dock for that app |
| Click the arrow on the top bar | Show the hidden tray icons |
| Right-click that arrow | Choose which tray apps stay visible in the top bar |
| Click Dock's own tray icon | Open Settings |
| Right-click Dock's own tray icon | Settings, launcher or Quit |
| Click or right-click a tray icon in the top bar | Open the app, or show its own menu |
| Scroll on the top bar | Change the volume |
| Point at the music island | Open its controls |
| Ctrl + Alt + Shift + D | Quit and restore the normal desktop |

**Auto-hide** has three modes: Off, Smart (hides only when a window needs the space) and Always (slides in when you touch the bottom edge).

## Good to know

- Made for and tested on Windows 11. Windows 10 is untested.
- The dock and top bar appear on the main monitor.
- On the development laptop it uses about 40 MB of memory, and about 1% of one processor core while music plays.
- Settings are kept in `%LOCALAPPDATA%\Dock`, or next to `Dock.exe` if a `dock.ini` is already there.

## Build from source

You need Windows 11 and [Rust](https://rustup.rs).

```powershell
git clone <this repository>
cd Dock
.\build.ps1      # builds app\Dock.exe for yourself
.\release.ps1    # builds dist\Dock.exe and dist\Dock.zip to share
```

The scripts in `tests` check the running program. They open and close windows, move the pointer and expect Dock to be closed first. Several of them click fixed positions meant for a 1920×1080 screen at 125% scaling.

| Folder | Contents |
|---|---|
| `src` | The program |
| `assets` | Dock's own icons |
| `examples` | A silent music player used by the island test |
| `tests` | PowerShell checks |
