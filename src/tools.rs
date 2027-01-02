//! Detecting installed runtimes, upscalers, HUD layers, emulators, and screenshot tools.
use crate::config::ToolPaths;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct Tools {
    pub wine: Option<PathBuf>,
    pub gamescope: Option<PathBuf>,
    pub mangohud: Option<PathBuf>,
    pub vkbasalt: bool,
    pub gamemoderun: Option<PathBuf>,
    pub dgvoodoo: Option<PathBuf>,
    pub magpie: Option<PathBuf>,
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
        let wine = pick(&overrides.wine, &["wine", "wine64"], &[]);
        let gamescope = pick(&overrides.gamescope, &["gamescope"], &[]);
        let mangohud = pick(&overrides.mangohud, &["mangohud"], &[]);
        let vkbasalt = detect_vkbasalt();
        let gamemoderun = find_in_path(&["gamemoderun"]);
        let dgvoodoo = detect_dgvoodoo(&overrides.dgvoodoo);
        let magpie = pick(
            &overrides.magpie,
            &["Magpie", "magpie"],
            &[r"Magpie\Magpie.exe", r"Programs\Magpie\Magpie.exe"],
        );
        let dosbox = pick(
            &overrides.dosbox,
            &["dosbox-staging", "dosbox-x", "dosbox"],
            &[
                r"DOSBox-Staging\dosbox.exe",
                r"DOSBox-X\dosbox-x.exe",
                r"DOSBox-0.74-3\DOSBox.exe",
            ],
        );
        let dosbox_is_staging = dosbox
            .as_ref()
            .and_then(|p| p.to_string_lossy().to_ascii_lowercase().contains("staging").then_some(()))
            .is_some();
        let duckstation = pick(
            &overrides.duckstation,
            &["duckstation-qt", "duckstation", "duckstation-nogui", "duckstation-qt-x64-ReleaseLTCG"],
            &[
                r"DuckStation\duckstation-qt-x64-ReleaseLTCG.exe",
                r"DuckStation\duckstation-qt.exe",
            ],
        );
        let pcsx2 = pick(
            &overrides.pcsx2,
            &["pcsx2-qt", "pcsx2"],
            &[r"PCSX2\pcsx2-qt.exe", r"PCSX2\pcsx2.exe"],
        );
        let ppsspp = pick(
            &overrides.ppsspp,
            &["PPSSPPSDL", "PPSSPPQt", "PPSSPPWindows64", "ppsspp"],
            &[r"PPSSPP\PPSSPPWindows64.exe", r"PPSSPP\PPSSPPWindows.exe"],
        );
        let dolphin = pick(
            &overrides.dolphin,
            &["dolphin-emu", "dolphin-emu-nogui", "Dolphin", "dolphin"],
            &[r"Dolphin-x64\Dolphin.exe", r"Dolphin\Dolphin.exe"],
        );
        let retroarch = pick(
            &overrides.retroarch,
            &["retroarch"],
            &[r"RetroArch\retroarch.exe", r"RetroArch-Win64\retroarch.exe"],
        );
        let screenshot_tool = detect_screenshot_tool();
        let display_res = detect_display_resolution();

        Self {
            wine,
            gamescope,
            mangohud,
            vkbasalt,
            gamemoderun,
            dgvoodoo,
            magpie,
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

fn pick(override_path: &Option<PathBuf>, names: &[&str], win_subpaths: &[&str]) -> Option<PathBuf> {
    if let Some(path) = override_path {
        if path.is_file() {
            return Some(path.clone());
        }
        if let Some(found) = find_in_path(&[&path.to_string_lossy()]) {
            return Some(found);
        }
    }
    if let Some(found) = find_in_path(names) {
        return Some(found);
    }
    find_in_windows_dirs(win_subpaths)
}

#[cfg(windows)]
fn find_in_windows_dirs(subpaths: &[&str]) -> Option<PathBuf> {
    if subpaths.is_empty() {
        return None;
    }
    let mut roots = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "USERPROFILE"] {
        if let Some(val) = std::env::var_os(var) {
            roots.push(PathBuf::from(val));
        }
    }
    roots.push(PathBuf::from(r"C:\"));
    for root in roots {
        for sub in subpaths {
            let candidate = root.join(sub);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn find_in_windows_dirs(_subpaths: &[&str]) -> Option<PathBuf> {
    None
}

fn detect_dgvoodoo(override_path: &Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = override_path
        && (p.is_dir() || p.is_file()) {
            return Some(if p.is_file() {
                p.parent().unwrap_or(p).to_path_buf()
            } else {
                p.clone()
            });
        }
    #[cfg(windows)]
    {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "USERPROFILE"] {
            if let Some(val) = std::env::var_os(var) {
                let root = PathBuf::from(val);
                for sub in ["dgVoodoo2", r"Programs\dgVoodoo2", r"Tools\dgVoodoo2"] {
                    let cand = root.join(sub);
                    if cand.join("MS").join("x86").is_dir() || cand.join("dgVoodooCpl.exe").is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        let c_root = PathBuf::from(r"C:\dgVoodoo2");
        if c_root.join("MS").join("x86").is_dir() || c_root.join("dgVoodooCpl.exe").is_file() {
            return Some(c_root);
        }
    }
    None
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
        None
    }
    #[cfg(windows)]
    {
        Some(("Windows Capture".to_owned(), PathBuf::from("powershell.exe")))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// Best-effort primary display resolution detection (for sensible default output resolution).
fn detect_display_resolution() -> Option<(u32, u32)> {
    #[cfg(target_os = "linux")]
    {
        if let Some(xrandr) = find_in_path(&["xrandr"])
            && let Ok(out) = std::process::Command::new(xrandr).arg("--current").output() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if line.contains('*')
                        && let Some(tok) = line.split_whitespace().next()
                            && let Some((w, h)) = tok.split_once('x')
                                && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
                                    && w >= 640 && h >= 480 {
                                        return Some((w, h));
                                    }
                }
            }
        None
    }
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetSystemMetrics(n_index: i32) -> i32;
        }
        let w = unsafe { GetSystemMetrics(0) };
        let h = unsafe { GetSystemMetrics(1) };
        if w >= 640 && h >= 480 {
            Some((w as u32, h as u32))
        } else {
            None
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// Human-friendly install hint for Linux distros / Windows 11.
pub fn install_hint(tool: &str) -> String {
    if cfg!(windows) {
        return match tool {
            "dgVoodoo 2" => "Download from dege.freeweb.hu/dgVoodoo2 (extract to C:\\dgVoodoo2)",
            "Magpie" => "winget install Blinue.Magpie",
            "DOSBox" => "winget install DOSBox-Staging.DOSBox-Staging",
            "DuckStation" => "Download from duckstation.org",
            "PCSX2" => "Download from pcsx2.net",
            "PPSSPP" => "winget install PPSSPPTeam.PPSSPP",
            "Dolphin" => "winget install DolphinEmulator.Dolphin",
            "RetroArch" => "winget install Libretro.RetroArch",
            _ => "Install from the tool's official website",
        }
        .into();
    }
    let package = match tool {
        "Wine" => "wine",
        "Gamescope" => "gamescope",
        "MangoHud" => "mangohud",
        "vkBasalt" => "vkbasalt",
        "GameMode" => "gamemode",
        "DOSBox" => "dosbox-staging",
        "RetroArch" => "retroarch",
        "Screenshots" => "scrot",
        "DuckStation" => return "flatpak install flathub org.duckstation.DuckStation".into(),
        "PCSX2" => return "flatpak install flathub net.pcsx2.PCSX2".into(),
        "PPSSPP" => return "flatpak install flathub org.ppsspp.PPSSPP".into(),
        "Dolphin" => return "flatpak install flathub org.DolphinEmu.dolphin-emu".into(),
        _ => return String::new(),
    };
    let manager = ["apt", "pacman", "dnf", "zypper"].into_iter().find(|name| find_in_path(&[name]).is_some());
    install_command(manager, package)
}

/// The command that installs a package with this system's package manager.
fn install_command(manager: Option<&str>, package: &str) -> String {
    match manager {
        // These two are only in the AUR.
        Some("pacman") if matches!(package, "vkbasalt" | "dosbox-staging") => format!("Install {package} from the AUR"),
        Some("pacman") => format!("sudo pacman -S {package}"),
        Some(other) => format!("sudo {other} install {package}"),
        None => format!("Install {package} with your system's package manager"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_commands_fit_the_system() {
        assert_eq!(install_command(Some("apt"), "wine"), "sudo apt install wine");
        assert_eq!(install_command(Some("pacman"), "wine"), "sudo pacman -S wine");
        assert!(install_command(Some("pacman"), "vkbasalt").contains("AUR"));
        assert!(!install_command(None, "wine").contains("sudo"));
    }
}
