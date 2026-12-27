//! Detecting installed runtimes, upscalers, HUD layers, emulators, and screenshot tools.
use crate::config::ToolPaths;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Tools {
    pub wine: Option<PathBuf>,
    pub gamescope: Option<PathBuf>,
    pub mangohud: Option<PathBuf>,
    pub vkbasalt: bool,
    pub gamemoderun: Option<PathBuf>,
    pub dosbox: Option<PathBuf>,
    pub dosbox_is_staging: bool,
    pub duckstation: Option<PathBuf>,
    pub pcsx2: Option<PathBuf>,
    pub ppsspp: Option<PathBuf>,
    pub dolphin: Option<PathBuf>,
    pub retroarch: Option<PathBuf>,
    pub screenshot_tool: Option<(String, PathBuf)>,
    pub display_res: Option<(u32, u32)>,
}

impl Tools {
    pub fn detect(overrides: &ToolPaths) -> Self {
        let wine = pick(&overrides.wine, &["wine", "wine64"]);
        let gamescope = pick(&overrides.gamescope, &["gamescope"]);
        let mangohud = pick(&overrides.mangohud, &["mangohud"]);
        let vkbasalt = detect_vkbasalt();
        let gamemoderun = find_in_path(&["gamemoderun"]);
        let dosbox = pick(&overrides.dosbox, &["dosbox-staging", "dosbox-x", "dosbox"]);
        let dosbox_is_staging = dosbox
            .as_ref()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().contains("staging"));
        let duckstation = pick(&overrides.duckstation, &["duckstation-qt", "duckstation", "duckstation-nogui"]);
        let pcsx2 = pick(&overrides.pcsx2, &["pcsx2-qt", "pcsx2"]);
        let ppsspp = pick(&overrides.ppsspp, &["PPSSPPSDL", "PPSSPPQt", "ppsspp"]);
        let dolphin = pick(&overrides.dolphin, &["dolphin-emu", "dolphin-emu-nogui", "dolphin"]);
        let retroarch = pick(&overrides.retroarch, &["retroarch"]);
        let screenshot_tool = detect_screenshot_tool();
        let display_res = detect_display_resolution();

        Self {
            wine,
            gamescope,
            mangohud,
            vkbasalt,
            gamemoderun,
            dosbox,
            dosbox_is_staging,
            duckstation,
            pcsx2,
            ppsspp,
            dolphin,
            retroarch,
            screenshot_tool,
            display_res,
        }
    }
}

fn pick(override_path: &Option<PathBuf>, names: &[&str]) -> Option<PathBuf> {
    if let Some(path) = override_path {
        if path.is_file() {
            return Some(path.clone());
        }
        if let Some(found) = find_in_path(&[&path.to_string_lossy()]) {
            return Some(found);
        }
    }
    find_in_path(names)
}

pub fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    for name in names {
        let p = Path::new(name);
        if p.is_absolute() && p.is_file() {
            return Some(p.to_path_buf());
        }
        for dir in std::env::split_paths(&path_var) {
            for ext in exts {
                let candidate = dir.join(format!("{name}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn detect_vkbasalt() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let candidates = [
        "/usr/lib/x86_64-linux-gnu/libvkbasalt.so",
        "/usr/lib/libvkbasalt.so",
        "/usr/lib64/libvkbasalt.so",
        "/usr/share/vulkan/implicit_layer.d/vkBasalt.json",
    ];
    candidates.iter().any(|p| Path::new(p).exists())
}

fn detect_screenshot_tool() -> Option<(String, PathBuf)> {
    #[cfg(target_os = "linux")]
    {
        for name in ["grim", "scrot", "gnome-screenshot", "spectacle", "xfce4-screenshooter", "import"] {
            if let Some(path) = find_in_path(&[name]) {
                return Some((name.to_owned(), path));
            }
        }
    }
    None
}

/// Best-effort primary display resolution detection (for sensible default output resolution).
fn detect_display_resolution() -> Option<(u32, u32)> {
    #[cfg(target_os = "linux")]
    {
        if let Some(xrandr) = find_in_path(&["xrandr"]) {
            if let Ok(out) = std::process::Command::new(xrandr).arg("--current").output() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if line.contains('*') {
                        if let Some(tok) = line.split_whitespace().next() {
                            if let Some((w, h)) = tok.split_once('x') {
                                if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                                    if w >= 640 && h >= 480 {
                                        return Some((w, h));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Human-friendly install hint for Linux distros / Windows.
pub fn install_hint(tool: &str) -> &'static str {
    if cfg!(windows) {
        match tool {
            "DOSBox" => "winget install DOSBox-Staging.DOSBox-Staging",
            "DuckStation" => "Download from duckstation.org",
            "PCSX2" => "Download from pcsx2.net",
            "PPSSPP" => "winget install PPSSPPTeam.PPSSPP",
            "Dolphin" => "winget install DolphinEmulator.Dolphin",
            "RetroArch" => "winget install Libretro.RetroArch",
            _ => "Install from the tool's official website",
        }
    } else {
        match tool {
            "Wine" => "sudo apt install wine",
            "Gamescope" => "sudo apt install gamescope",
            "MangoHud" => "sudo apt install mangohud",
            "vkBasalt" => "sudo apt install vkbasalt",
            "GameMode" => "sudo apt install gamemode",
            "DOSBox" => "sudo apt install dosbox-staging  (or dosbox)",
            "DuckStation" => "flatpak install flathub org.duckstation.DuckStation",
            "PCSX2" => "flatpak install flathub net.pcsx2.PCSX2",
            "PPSSPP" => "flatpak install flathub org.ppsspp.PPSSPP",
            "Dolphin" => "flatpak install flathub org.DolphinEmu.dolphin-emu",
            "RetroArch" => "sudo apt install retroarch",
            _ => "",
        }
    }
}
