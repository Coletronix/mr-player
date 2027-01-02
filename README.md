# Mr. Player

A modern showcase game launcher for raw `.iso` disc images and **Mr. Ripper** game libraries, built natively in Rust with `egui`. Runs on **Windows 11** and **Linux**.

## Features

- **Direct Raw `.iso` Support (No Bundle Required):**
  - Drop raw `.iso` (or `.chd`, `.cue`, `.rvz`, `.gcm`, `.wbfs`, `.cso`) disc images anywhere on the window, click **Add raw ISO…**, or scan folders containing loose disc images—no `game.json`, `Play.ps1`, or extracted `disc/` folder needed.
  - Pure-Rust ISO9660 & console disc inspector reads the volume label, platform, `autorun.inf`, installer/executable candidates, SafeDisc copy-protection markers, and embedded `.ico` disc icon directly out of the raw `.iso`.
  - Still automatically integrates with **Mr. Ripper** (`settings.json` library path and optional `window.json` theme/accent/zoom sync).
- **Built-In Virtual CD-ROM & Optional VM Runtimes:**
  - **Windows 11 Virtual CD Runner, SafeDisc Shim & User-Mode dgVoodoo 2:** Mounts raw `.iso` files natively inside Mr. Player, tracks the full process tree (including InstallShield installers and autorun launcher stubs) so the virtual CD never unmounts prematurely, auto-discovers newly installed executables, runs classic **SafeDisc** discs in user mode without admin privileges or `secdrv.sys` when paired with `bad-sectors.txt`, applies/removes **dgVoodoo 2** DLLs (including automatic user-mode DLL redirection for read-only `Program Files (x86)` installs with no admin required), clears stale Windows compatibility shims, and arms **Magpie** fullscreen fallback when dgVoodoo 2 is inactive.
  - **Optional Per-Game VM / Retro PC Runtimes:** Switch stubborn Win98/XP or SafeDisc (`secdrv.sys`) discs to **VirtualBox VM** (auto-detects your VMs and attaches/ejects the raw `.iso` automatically), **DOSBox-X** (DOS or Win95/98 HDD images), **86Box**, or **QEMU**.
  - **Linux:** **Gamescope** (AMD FSR 1.0, NVIDIA NIS, Integer, Nearest, Linear + sharpness), **vkBasalt** shaders, **MangoHud** overlay, Feral GameMode, Wine prefix management, and SafeDisc virtual CD support.
  - **DOS & Consoles:** Auto-detects DOSBox-Staging/DOSBox-X/DOSBox, DuckStation, PCSX2, PPSSPP, Dolphin (with EFB upscaling, MSAA, AF, and widescreen hack), and RetroArch.
- **Showcase Launcher UI & Session Tools:**
  - **Home Hub** with Spotlight "Jump Back In" hero, library stats, Recently Played & Favorites shelves, and platform quick-filters.
  - **Library** with 2:3 collector poster cards, Grid/List toggle, live search, platform counts, sorting, and `Ctrl+K` / `/` floating Quick Launcher Command Palette.
  - **Game Showcase** with atmospheric hero banners, custom cover & hero artwork manager (plus 1-click "Set as Hero Banner" from any screenshot), **Game Notes**, **Save Snapshots**, screenshot gallery with lightbox, a safe slide-over **Configure Drawer**, and a persistent **Now-Playing** live dock.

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

Optional Windows 11 enhancements (auto-detected in **Settings → Runtimes & Tools**):
- **dgVoodoo 2** — extract to `C:\dgVoodoo2` or `%LOCALAPPDATA%\Programs\dgVoodoo2` for forced HD resolution, MSAA, 16x AF, and 1999 VRAM clamping on classic DirectX 1–9 games (works automatically even for games installed in read-only `Program Files (x86)` folders).
- **Magpie** (`winget install Blinue.Magpie`) — automatic window-level FSR/NIS/integer/CRT fullscreen upscaling.
- **VirtualBox** (`winget install Oracle.VirtualBox`), **DOSBox-X** (`winget install joncampbell123.DOSBox-X`), **86Box** (`winget install 86Box.86Box`), **QEMU** — optional VM runtimes for Win98/XP & SafeDisc discs.
- **DOSBox-Staging**, **Dolphin**, **PPSSPP**, **PCSX2**, **DuckStation**, **RetroArch**.

## Running on Linux

```bash
cargo run --release                  # launch with your library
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

## SafeDisc games (Windows 11 & Linux)

SafeDisc checks for errors pressed into the original disc, which an ISO cannot hold. If the game folder has a
`bad-sectors.txt` listing them (`first last` sector per line):
- **On Windows 11:** Mr. Player uses its built-in user-mode SafeDisc + virtual CD bad-sector shim (`mrplayer_cd32.dll`) to satisfy the disc check directly against your ISO with no administrator privileges or `secdrv.sys` kernel driver required.
- **On Linux:** Mr. Player preloads `libmrplayer_cd.so` so Wine sees the ISO as a CD drive with those bad sectors and downloads [SafeDiscShim](https://github.com/RibShark/SafeDiscShim) (GPL-3.0) on first launch (needs `curl`).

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
