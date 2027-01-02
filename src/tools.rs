//! Detecting installed runtimes, upscalers, HUD layers, emulators, and screenshot tools.
use crate::config::ToolPaths;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Tools {
    #[cfg_attr(windows, allow(dead_code))]
    pub wine: Option<PathBuf>,
    #[cfg_attr(windows, allow(dead_code))]
    pub gamescope: Option<PathBuf>,
    #[cfg_attr(windows, allow(dead_code))]
    pub mangohud: Option<PathBuf>,
    #[cfg_attr(windows, allow(dead_code))]
    pub vkbasalt: bool,
    #[cfg_attr(windows, allow(dead_code))]
    pub gamemoderun: Option<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub dgvoodoo: Option<PathBuf>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub magpie: Option<PathBuf>,
    pub dosbox: Option<PathBuf>,
    pub dosbox_is_staging: bool,
    pub dosbox_x: Option<PathBuf>,
    pub vboxmanage: Option<PathBuf>,
    pub vbox_vms: Vec<String>,
    pub box86: Option<PathBuf>,
    pub qemu: Option<PathBuf>,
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
        let dosbox_x = pick(
            &overrides.dosbox_x,
            &["dosbox-x"],
            &[r"DOSBox-X\dosbox-x.exe", r"dosbox-x\dosbox-x.exe"],
        );
        let vboxmanage = pick(
            &overrides.vboxmanage,
            &["VBoxManage", "vboxmanage"],
            &[r"Oracle\VirtualBox\VBoxManage.exe"],
        );
        let vbox_vms = vboxmanage.as_deref().map(list_vbox_vms).unwrap_or_default();
        let box86 = pick(
            &overrides.box86,
            &["86Box", "86box"],
            &[r"86Box\86Box.exe", r"Programs\86Box\86Box.exe"],
        );
        let qemu = pick(
            &overrides.qemu,
            &["qemu-system-x86_64", "qemu-system-i386"],
            &[r"qemu\qemu-system-x86_64.exe", r"qemu\qemu-system-i386.exe"],
        );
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
            dosbox_x,
            vboxmanage,
            vbox_vms,
            box86,
            qemu,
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

fn list_vbox_vms(vboxmanage: &Path) -> Vec<String> {
    let mut cmd = std::process::Command::new(vboxmanage);
    cmd.args(["list", "vms"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(out) = cmd.output() else { return Vec::new() };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut names = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix('"')
            && let Some((name, _)) = rest.split_once('"')
            && !name.trim().is_empty()
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names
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
        #[repr(C)]
        struct DevModeW {
            dm_device_name: [u16; 32],
            dm_spec_version: u16,
            dm_driver_version: u16,
            dm_size: u16,
            dm_driver_extra: u16,
            dm_fields: u32,
            _union: [u8; 16],
            dm_color: i16,
            dm_duplex: i16,
            dm_y_resolution: i16,
            dm_tt_option: i16,
            dm_collate: i16,
            dm_form_name: [u16; 32],
            dm_log_pixels: u16,
            dm_bits_per_pel: u32,
            dm_pels_width: u32,
            dm_pels_height: u32,
            dm_display_flags: u32,
            dm_display_frequency: u32,
            dm_icm_method: u32,
            dm_icm_intent: u32,
            dm_media_type: u32,
            dm_dither_type: u32,
            dm_reserved1: u32,
            dm_reserved2: u32,
            dm_panning_width: u32,
            dm_panning_height: u32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn EnumDisplaySettingsW(
                device_name: *const u16,
                mode_num: u32,
                dev_mode: *mut DevModeW,
            ) -> i32;
            fn GetSystemMetrics(n_index: i32) -> i32;
        }
        const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;
        let mut dm: DevModeW = unsafe { std::mem::zeroed() };
        dm.dm_size = std::mem::size_of::<DevModeW>() as u16;
        let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) };
        if ok != 0 && dm.dm_pels_width >= 640 && dm.dm_pels_height >= 480 {
            return Some((dm.dm_pels_width, dm.dm_pels_height));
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
            "VirtualBox" => "winget install Oracle.VirtualBox",
            "DOSBox-X" => "winget install joncampbell123.DOSBox-X",
            "86Box" => "winget install 86Box.86Box",
            "QEMU" => "winget install SoftwareFreedomConservancy.QEMU",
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
        "VirtualBox" => "virtualbox",
        "QEMU" => "qemu",
        "Screenshots" => "scrot",
        "DOSBox-X" => return "flatpak install flathub com.dosbox_x.DOSBox-X".into(),
        "86Box" => return "flatpak install flathub net._86box._86Box".into(),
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
        Some("apt") if package == "qemu" => "sudo apt install qemu-system-x86".into(),
        Some("pacman") if package == "qemu" => "sudo pacman -S qemu-desktop".into(),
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
