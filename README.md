# Mr. Player

A game launcher for games ripped with **Mr. Ripper**, built in Rust with the same `egui` interface, themes, typography, and design language.

## Features

- **Automatic Mr. Ripper integration**: Reads Mr. Ripper's `settings.json` (`games_dir`) and `window.json` (theme, accent, and zoom) automatically, plus lets you add extra game folders.
- **Emulator-style upscaling & display controls**:
  - Gamescope integration with AMD FSR 1.0, NVIDIA NIS, Integer scaling, Crisp Pixel (Nearest), and Linear scaling + FSR sharpness control.
  - Custom internal & output resolutions, 1x–6x resolution scaling, aspect ratio lock (Auto, 4:3, 16:9, 16:10, Stretch), Fullscreen / Borderless / Windowed modes, VSync, and FPS cap.
  - Wine virtual desktop fallback when Gamescope is not installed.
- **Graphics, shaders & performance**:
  - Post-processing shader presets (CRT Scanlines, CRT Aperture, Sharp Pixels, Smooth CAS, Retro Warmth) via vkBasalt and DOSBox shaders.
  - Anti-aliasing (FXAA, SMAA, MSAA 2x–8x) and Anisotropic Filtering (2x–16x).
  - MangoHud performance overlay (FPS, Compact, Full), Feral GameMode, ESYNC/FSYNC, and Wine compatibility tweaks (Win98/XP/7/10, DRI3 fix, DirectShow/Quartz video toggle).
- **Save snapshots, screenshots & playtime tracking**:
  - Take labeled save snapshots of any game's Wine prefix / DOS drive / saves and restore them anytime (with an automatic safety backup before restoring).
  - Capture and browse per-game screenshots with a built-in gallery and lightbox viewer.
  - Automatic session playtime tracking, last-played timestamps, and favorites.
- **Multi-platform support**: Launches Windows PC (Wine / native), DOS PC (DOSBox / DOSBox-Staging / DOSBox-X), and console ROM discs (DuckStation, PCSX2, PPSSPP, Dolphin, RetroArch).

## Building & Running

```bash
cargo run --release                  # launch with your Mr. Ripper library
cargo run --release -- --demo        # try the UI with sample games
cargo test
```
