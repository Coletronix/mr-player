# Mr. Player

A game launcher for games ripped with **Mr. Ripper**, built in Rust with the same `egui` interface, themes, typography, and design language. Runs natively on **Windows 11** and **Linux**.

## Features

- **Automatic Mr. Ripper integration**: Reads Mr. Ripper's `settings.json` (`games_dir`) and `window.json` (theme, accent, and zoom) automatically on both Windows 11 and Linux, plus supports extra game folders and drag-and-drop.
- **Emulator-style upscaling & display controls**:
  - **Windows 11:** Native ISO mounting via Mr. Ripper's `Play.ps1`, Windows compatibility shims (`WIN98`, `WINXPSP3`, `WIN7RTM`, `HIGHDPIAWARE`), automatic **dgVoodoo 2** configuration for forced 1080p/1440p/4K resolution, MSAA, anisotropic filtering, and VSync on classic DirectX 1–9 games, plus **Magpie** detection.
  - **Linux:** **Gamescope** integration with AMD FSR 1.0, NVIDIA NIS, Integer, Nearest, and Linear scaling + FSR sharpness control, **vkBasalt** shaders, **MangoHud** FPS/frametime overlay, Feral GameMode, and direct Wine prefix launching with automatic CD-ROM drive symlinks.
  - **DOS & Consoles (Windows 11 & Linux):** Auto-detects DOSBox-Staging/DOSBox-X/DOSBox (with CRT shaders, aspect correction, and CPU cycles), DuckStation, PCSX2, PPSSPP, Dolphin (with CLI EFB upscaling, MSAA, AF, and widescreen hack), and RetroArch.
- **Save snapshots, screenshots & playtime tracking**:
  - Take labeled save snapshots of any game and restore them anytime (with an automatic safety backup before restoring).
  - Built-in screenshot capture (native Windows 11 `.NET` screen capture or Linux screenshot tools) and thumbnail gallery with lightbox viewer.
  - Automatic session playtime tracking, last-played timestamps, and favorites.

## Running on Windows 11

### Option A: Download from GitHub Actions
Every push to `main` builds a ready-to-run `mr-player-windows-x86_64.zip` artifact in the **Actions** tab (with the embedded app icon). Unzip and run `mr-player.exe`.

### Option B: Build from Source on Windows 11
Install [Rust (rustup)](https://rustup.rs) (with the Visual Studio C++ Build Tools), then:

```powershell
git clone https://github.com/connortmaker-svg/mr-player.git
cd mr-player
cargo build --release
.\target\release\mr-player.exe
```

Optional Windows 11 enhancements (auto-detected in **Settings → Tools**):
- **dgVoodoo 2** — extract to `C:\dgVoodoo2` for forced HD resolution, MSAA, and 16x AF on classic DirectX 1–9 games.
- **Magpie** (`winget install Blinue.Magpie`) — window-level FSR/NIS/integer/CRT upscaling.
- **DOSBox-Staging** (`winget install DOSBox-Staging.DOSBox-Staging`), **Dolphin**, **PPSSPP**, **PCSX2**, **DuckStation**, **RetroArch**.

## Running on Linux

```bash
cargo run --release                  # launch with your Mr. Ripper library
cargo run --release -- --demo        # preview the UI with sample games
cargo test
```

Optional Linux enhancements:

```bash
sudo apt install wine winetricks gamescope mangohud vkbasalt gamemode dosbox-staging
```

`mr-player --play NAME` starts a game right away, for a desktop shortcut for example.

## Games on several discs

Put the image of a second or later disc next to the game folders. If its volume label differs from the game's only in the
number (`UT_GOTY_CD1`, `UT_GOTY_CD2`), the game's **⋯** menu offers **Install from disc 2**.

## SafeDisc games on Linux

SafeDisc checks for errors pressed into the original disc, which an ISO cannot hold. If the game folder has a
`bad-sectors.txt` listing them (`first last` sector per line), Mr. Player shows the ISO to Wine as a CD drive with those
errors and the game's own check can pass. The first launch downloads
[SafeDiscShim](https://github.com/RibShark/SafeDiscShim) (GPL-3.0) in place of SafeDisc's Windows driver; this needs `curl`.

## Trying real games without touching your own setup

`scripts/check-games` runs Mr. Player on a hidden screen with silent sound, its own settings and its own Wine prefixes, and
can press keys and take pictures. Only the work folder can be written. It needs `bwrap`, `Xvfb`, PipeWire, WirePlumber and
ImageMagick.

```bash
mkdir -p work/games && cp -r "/path/to/a/ripped game" work/games/ && cp target/release/mr-player work/
mkdir -p work/home/.config/mr-ripper && echo "{\"games_dir\": \"$PWD/work/games\"}" > work/home/.config/mr-ripper/settings.json
SCREEN=1920x1080 scripts/check-games/sandbox.sh work "$PWD/scripts/check-games/serve.sh" --play "ripped game" &
scripts/check-games/drive.sh work 'sleep 20; shot menu; xi key Return'   # work/shots/menu.png
touch work/cmd/quit
```
