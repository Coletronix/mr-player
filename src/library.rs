//! Scanning Mr. Ripper game folders, reading `game.json`, and loading game icons.
use crate::config::{LauncherSettings, mr_ripper_data_dir};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Mirrors `mrr_core::GamePlatform` from Mr. Ripper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GamePlatform {
    WindowsPc,
    DosPc,
    PlayStation,
    PlayStation2,
    Psp,
    GameCube,
    Wii,
    #[default]
    Generic,
}

impl GamePlatform {
    pub fn label(self) -> &'static str {
        match self {
            Self::WindowsPc => "Windows PC",
            Self::DosPc => "DOS PC",
            Self::PlayStation => "PlayStation",
            Self::PlayStation2 => "PlayStation 2",
            Self::Psp => "PSP",
            Self::GameCube => "GameCube",
            Self::Wii => "Wii",
            Self::Generic => "ROM Disc",
        }
    }

    pub fn is_console(self) -> bool {
        matches!(self, Self::PlayStation | Self::PlayStation2 | Self::Psp | Self::GameCube | Self::Wii)
    }

    pub fn emulator_hint(self) -> &'static str {
        match self {
            Self::WindowsPc => {
                if cfg!(windows) {
                    "Built-in Virtual CD-ROM + dgVoodoo 2 & Magpie (or optional VM runtime)"
                } else {
                    "Wine + Gamescope, vkBasalt & MangoHud"
                }
            }
            Self::DosPc => "DOSBox-Staging / DOSBox-X / DOSBox with CRT shaders & scaling",
            Self::PlayStation => "DuckStation or RetroArch with resolution upscaling",
            Self::PlayStation2 => "PCSX2 or RetroArch with HD upscaling & widescreen",
            Self::Psp => "PPSSPP or RetroArch with texture & render scaling",
            Self::GameCube | Self::Wii => "Dolphin with EFB upscaling, MSAA & anisotropic filtering",
            Self::Generic => "Portable disc launcher",
        }
    }
}

/// Manifest written by Mr. Ripper into `<game_dir>/game.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameManifest {
    pub title: String,
    pub slug: String,
    pub platform: GamePlatform,
    pub volume_label: String,
    pub iso_file: String,
    pub disc_dir: Option<String>,
    pub autorun: Option<String>,
    pub installer: Option<String>,
    pub executable: Option<String>,
    pub win_compat: String,
    pub has_audio_tracks: bool,
}

/// A discovered game in one of the library folders.
#[derive(Clone, Debug)]
pub struct GameEntry {
    pub dir: PathBuf,
    pub manifest: GameManifest,
    pub icon_path: Option<PathBuf>,
    pub iso_path: Option<PathBuf>,
    pub has_disc_dir: bool,
    pub size_bytes: u64,
    pub wine_prefix: Option<PathBuf>,
    pub installed_exe: Option<String>,
    /// Arguments the installer's shortcut passes to `installed_exe`.
    #[cfg_attr(windows, allow(dead_code))]
    pub installed_args: String,
    /// The installed program has SafeDisc copy protection, which cannot pass its check here.
    pub copy_protected: bool,
    /// Which sectors of a SafeDisc game's disc are unreadable. With this list its check can pass.
    pub bad_sectors: Option<PathBuf>,
    /// True when this entry comes directly from a raw `.iso` / disc image file (no bundle folder needed).
    pub standalone_iso: bool,
    /// True when the raw disc image contains SafeDisc copy-protection files (`secdrv.sys`, `clcd32.dll`, etc.).
    pub safedisc_on_disc: bool,
    pub demo: bool,
}

impl GameEntry {
    pub fn title(&self) -> &str {
        if self.manifest.title.is_empty() {
            self.dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Untitled Game")
        } else {
            &self.manifest.title
        }
    }

    pub fn slug(&self) -> &str {
        &self.manifest.slug
    }

    /// Best path where this game's Wine prefix / save files live.
    pub fn save_root(&self) -> Option<PathBuf> {
        match self.manifest.platform {
            GamePlatform::WindowsPc | GamePlatform::Generic => {
                #[cfg(windows)]
                {
                    if let Some(exe) = &self.installed_exe {
                        let p = Path::new(exe);
                        if let Some(parent) = p.parent().filter(|d| d.is_dir()) {
                            return Some(parent.to_path_buf());
                        }
                    }
                    let own_state = player_windows_state_dir(&self.manifest.slug);
                    if own_state.is_dir() {
                        return Some(own_state);
                    }
                    let state = windows_state_dir(&self.manifest.slug);
                    if state.is_dir() {
                        return Some(state);
                    }
                    Some(self.dir.clone())
                }
                #[cfg(not(windows))]
                {
                    if let Some(prefix) = &self.wine_prefix {
                        let drive_c = prefix.join("drive_c");
                        if drive_c.is_dir() {
                            return Some(drive_c);
                        }
                        return Some(prefix.clone());
                    }
                    let portable = self.dir.join(".wine-prefix");
                    if portable.is_dir() {
                        return Some(portable);
                    }
                    None
                }
            }
            GamePlatform::DosPc => {
                let dos = self.dir.join("dos-drive");
                if dos.is_dir() { Some(dos) } else { Some(self.dir.clone()) }
            }
            _ => {
                let saves = self.dir.join("saves");
                if saves.is_dir() { Some(saves) } else { None }
            }
        }
    }
}

/// Returns true if `path` has a supported disc image file extension.
pub fn is_disc_image(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let lower = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    matches!(lower.as_str(), "iso" | "chd" | "cue" | "bin" | "rvz" | "gcm" | "wbfs" | "cso")
}

/// Scans all standalone raw ISO files and configured library folders for games.
pub fn scan_library(settings: &LauncherSettings) -> Vec<GameEntry> {
    let mut games = Vec::new();
    let mut seen_dirs = std::collections::BTreeSet::new();
    let mut seen_isos = std::collections::BTreeSet::new();

    let mut push_entry = |mut entry: GameEntry| {
        if let Some(meta) = settings.games.get(entry.slug())
            && let Some(override_plat) = meta.platform_override
        {
            entry.manifest.platform = override_plat;
        }
        let iso_key = entry
            .iso_path
            .as_ref()
            .map(|p| normalize_key(p));
        if let Some(ref k) = iso_key
            && !seen_isos.insert(k.clone())
        {
            return;
        }
        if !entry.standalone_iso && !seen_dirs.insert(normalize_key(&entry.dir)) {
            return;
        }
        games.push(entry);
    };

    // 1. Standalone raw disc images added directly by the user.
    for iso in &settings.iso_files {
        if is_disc_image(iso)
            && let Some(entry) = load_iso_file(iso)
        {
            push_entry(entry);
        }
    }

    // 2. Configured library folders (both game subfolders AND raw `.iso` files directly inside).
    for root in settings.library_dirs() {
        if !root.is_dir() {
            continue;
        }
        if root.join("game.json").is_file() {
            if let Some(entry) = load_game_dir(&root) {
                push_entry(entry);
            }
            continue;
        }
        let Ok(read_dir) = std::fs::read_dir(&root) else { continue };
        for item in read_dir.flatten() {
            let path = item.path();
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            if path.is_dir() {
                if let Some(entry) = load_game_dir(&path) {
                    push_entry(entry);
                }
            } else if is_disc_image(&path)
                && let Some(entry) = load_iso_file(&path)
            {
                push_entry(entry);
            }
        }
    }

    games.sort_by_key(|a| a.title().to_ascii_lowercase());
    games
}

fn normalize_key(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical.to_string_lossy().to_ascii_lowercase()
}

/// Loads a standalone raw `.iso` (or disc image) directly without needing `game.json`, `Play.ps1`, or `disc/`.
pub fn load_iso_file(iso_path: &Path) -> Option<GameEntry> {
    if !iso_path.is_file() {
        return None;
    }
    let iso_info = crate::iso::inspect(iso_path);
    let title = crate::iso::title_from_iso(iso_path, &iso_info.volume_label);
    let slug = slugify(&title);
    let parent = iso_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let iso_name = iso_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let manifest = GameManifest {
        title,
        slug: slug.clone(),
        platform: iso_info.platform,
        volume_label: iso_info.volume_label,
        iso_file: iso_name,
        disc_dir: None,
        autorun: iso_info.autorun,
        installer: iso_info.installer,
        executable: iso_info.executable,
        win_compat: String::new(),
        has_audio_tracks: false,
    };

    // Extract embedded disc icon directly from the ISO into mr-player's cache so raw ISOs get real art!
    let cache_dir = crate::config::data_dir().join("iso-cache").join(&slug);
    let icon_path = crate::iso::extract_disc_icon(iso_path, iso_info.icon_entry.as_deref(), &cache_dir);

    let size_bytes = iso_path.metadata().map(|m| m.len()).unwrap_or(0);
    let (wine_prefix, installed_exe) = find_wine_state(&parent, &slug);
    #[cfg(not(windows))]
    let (installed_exe, installed_args, copy_protected) = match &wine_prefix {
        Some(prefix) => {
            let game = crate::wine::from_shortcuts(prefix, &manifest.title)
                .or_else(|| installed_exe.map(|exe| crate::wine::InstalledGame { exe, args: String::new() }))
                .or_else(|| crate::wine::find_installed_game(prefix, &manifest.title));
            let protected = game
                .as_ref()
                .is_some_and(|g| crate::wine::is_safedisc(&prefix.join("drive_c").join(&g.exe)));
            let (exe, args) = game.map(|g| (g.exe, g.args)).unzip();
            (exe, args.unwrap_or_default(), protected)
        }
        None => (installed_exe, String::new(), false),
    };
    #[cfg(windows)]
    let (installed_args, copy_protected) = (String::new(), false);

    let sibling_bad = parent.join(format!("{slug}-bad-sectors.txt"));
    let folder_bad = parent.join("bad-sectors.txt");
    let bad_sectors = if cfg!(windows) || (cfg!(target_os = "linux") && copy_protected) {
        if sibling_bad.is_file() {
            Some(sibling_bad)
        } else if folder_bad.is_file() {
            Some(folder_bad)
        } else {
            None
        }
    } else {
        None
    };
    let copy_protected = copy_protected && bad_sectors.is_none();

    Some(GameEntry {
        dir: parent,
        manifest,
        icon_path,
        iso_path: Some(iso_path.to_path_buf()),
        has_disc_dir: false,
        size_bytes,
        wine_prefix,
        installed_exe,
        installed_args,
        copy_protected,
        bad_sectors,
        standalone_iso: true,
        safedisc_on_disc: iso_info.has_safedisc,
        demo: false,
    })
}

/// Loads a single Mr. Ripper game folder (with `game.json`, or fallback detection).
pub fn load_game_dir(dir: &Path) -> Option<GameEntry> {
    let manifest_path = dir.join("game.json");
    let manifest = if manifest_path.is_file() {
        let bytes = std::fs::read(&manifest_path).ok()?;
        let mut m: GameManifest = serde_json::from_slice(&bytes).ok()?;
        if m.title.trim().is_empty() {
            m.title = folder_title(dir);
        }
        if m.slug.trim().is_empty() {
            m.slug = slugify(&m.title);
        }
        m
    } else {
        // Fallback: recognize folders that hold a Mr. Ripper play.sh or ISO disc image.
        let iso = find_disc_image(dir);
        let has_play = dir.join("play.sh").is_file() || dir.join("Play.ps1").is_file();
        if iso.is_none() && !has_play {
            return None;
        }
        let title = folder_title(dir);
        let slug = slugify(&title);
        let platform = if dir.join("dosbox.conf").is_file() {
            GamePlatform::DosPc
        } else {
            GamePlatform::WindowsPc
        };
        GameManifest {
            title,
            slug,
            platform,
            iso_file: iso
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            disc_dir: dir.join("disc").is_dir().then(|| "disc".into()),
            ..Default::default()
        }
    };

    let icon_path = ["icon.png", "icon.ico", "cover.png", "cover.jpg"]
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file());

    let iso_path = if !manifest.iso_file.is_empty() && dir.join(&manifest.iso_file).is_file() {
        Some(dir.join(&manifest.iso_file))
    } else {
        find_disc_image(dir)
    };

    // Enrich metadata directly from the raw ISO when present (fills missing installer/autorun/SafeDisc/icon).
    let iso_info = iso_path.as_deref().map(crate::iso::inspect);
    let mut manifest = manifest;
    if let Some(ref info) = iso_info {
        if manifest.volume_label.is_empty() && !info.volume_label.is_empty() {
            manifest.volume_label = info.volume_label.clone();
        }
        if manifest.autorun.is_none() {
            manifest.autorun = info.autorun.clone();
        }
        if manifest.installer.is_none() {
            manifest.installer = info.installer.clone();
        }
        if manifest.executable.is_none() {
            manifest.executable = info.executable.clone();
        }
        if !manifest_path.is_file() && info.is_iso9660 {
            manifest.platform = info.platform;
        }
    }

    let icon_path = icon_path.or_else(|| {
        let iso = iso_path.as_deref()?;
        let info = iso_info.as_ref()?;
        let cache_dir = crate::config::data_dir().join("iso-cache").join(&manifest.slug);
        crate::iso::extract_disc_icon(iso, info.icon_entry.as_deref(), &cache_dir)
    });

    let has_disc_dir = dir.join(manifest.disc_dir.as_deref().unwrap_or("disc")).is_dir();
    let (wine_prefix, installed_exe) = find_wine_state(dir, &manifest.slug);
    #[cfg(not(windows))]
    let (installed_exe, installed_args, copy_protected) = match &wine_prefix {
        Some(prefix) => {
            // The installer's own shortcut is a better guide than the recorded program: Mr. Ripper's
            // play.sh records the largest one, which can be a level editor or a 3D helper.
            let game = crate::wine::from_shortcuts(prefix, &manifest.title)
                .or_else(|| installed_exe.map(|exe| crate::wine::InstalledGame { exe, args: String::new() }))
                .or_else(|| crate::wine::find_installed_game(prefix, &manifest.title));
            let protected = game.as_ref().is_some_and(|g| crate::wine::is_safedisc(&prefix.join("drive_c").join(&g.exe)));
            let (exe, args) = game.map(|g| (g.exe, g.args)).unzip();
            (exe, args.unwrap_or_default(), protected)
        }
        None => (installed_exe, String::new(), false),
    };
    #[cfg(windows)]
    let (installed_args, copy_protected) = (String::new(), false);
    let bad_sectors = Some(dir.join("bad-sectors.txt")).filter(|list| {
        (cfg!(windows) || (cfg!(target_os = "linux") && copy_protected))
            && iso_path.is_some()
            && list.is_file()
    });
    let copy_protected = copy_protected && bad_sectors.is_none();
    let safedisc_on_disc = iso_info.as_ref().is_some_and(|i| i.has_safedisc)
        || dir.join("bad-sectors.txt").is_file()
        || (has_disc_dir && dir.join("disc").join("secdrv.sys").is_file());
    let size_bytes = folder_size(dir, 0);

    Some(GameEntry {
        dir: dir.to_path_buf(),
        manifest,
        icon_path,
        iso_path,
        has_disc_dir,
        size_bytes,
        wine_prefix,
        installed_exe,
        installed_args,
        copy_protected,
        bad_sectors,
        standalone_iso: false,
        safedisc_on_disc,
        demo: false,
    })
}

fn find_wine_state(dir: &Path, slug: &str) -> (Option<PathBuf>, Option<String>) {
    #[cfg(windows)]
    {
        let _ = dir;
        for record in [
            player_windows_state_dir(slug).join("launch.txt"),
            windows_state_dir(slug).join("launch.txt"),
        ] {
            if let Ok(text) = std::fs::read_to_string(&record) {
                let trimmed = text.trim();
                if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                    return (None, Some(trimmed.to_owned()));
                }
            }
        }
        (None, None)
    }

    #[cfg(not(windows))]
    {
        let portable = dir.join(".wine-prefix");
        let shared_root = mr_ripper_data_dir().join("games").join(slug);
        let shared_prefix = shared_root.join("prefix");

        // Prefer whichever prefix actually has an installed game recorded and present on disk.
        let candidates: [(PathBuf, PathBuf); 2] = [
            (portable.clone(), portable),
            (shared_prefix, shared_root),
        ];

        for (prefix, record_root) in &candidates {
            if !prefix.join("drive_c").is_dir() {
                continue;
            }
            if let Some(rel) = read_recorded_exe(prefix, record_root) {
                return (Some(prefix.clone()), Some(rel));
            }
        }

        // Fallback: return an initialized prefix even if no launch record exists yet.
        for (prefix, _) in &candidates {
            if prefix.join("drive_c").is_dir() {
                return (Some(prefix.clone()), None);
            }
        }

        (None, None)
    }
}

#[cfg(windows)]
pub fn player_windows_state_dir(slug: &str) -> PathBuf {
    crate::config::data_dir().join("games").join(slug)
}

#[cfg(windows)]
pub fn windows_state_dir(slug: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(mr_ripper_data_dir);
    base.join("MrRipper").join("Games").join(slug)
}

#[cfg(not(windows))]
fn read_recorded_exe(prefix: &Path, record_root: &Path) -> Option<String> {
    let drive_c = prefix.join("drive_c");
    for name in ["mrr_launch_rel.txt", "launch_exe.txt"] {
        let p = record_root.join(name);
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Handle both relative paths (mrr_launch_rel.txt) and absolute paths (legacy launch_exe.txt).
        let rel = if Path::new(trimmed).is_absolute() {
            let abs = Path::new(trimmed);
            if !abs.is_file() {
                continue;
            }
            abs.strip_prefix(&drive_c)
                .ok()
                .map(|r| r.to_string_lossy().replace('\\', "/"))
        } else {
            let norm = trimmed.replace('\\', "/");
            let candidate = drive_c.join(&norm);
            candidate.is_file().then_some(norm)
        };
        if rel.is_some() {
            return rel;
        }
    }
    None
}

fn find_disc_image(dir: &Path) -> Option<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return None };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let lower = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(lower.as_str(), "iso" | "chd" | "cue" | "bin" | "rvz" | "gcm" | "wbfs" | "cso") {
            return Some(p);
        }
    }
    None
}

fn folder_title(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Game".into())
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() { "game".into() } else { trimmed.to_owned() }
}

/// Computes directory size while skipping symlinks and capping recursion depth.
pub fn folder_size(dir: &Path, depth: usize) -> u64 {
    if depth > 6 {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            // Skip Wine dosdevices symlink tree
            if entry.file_name() == "dosdevices" {
                continue;
            }
            total = total.saturating_add(folder_size(&entry.path(), depth + 1));
        }
    }
    total
}

/// Loads a game icon (`.png`, `.jpg`, or `.ico`) into an `egui::ColorImage`.
pub fn load_icon_image(path: &Path) -> Option<eframe::egui::ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mr_ripper_manifest() {
        let raw = r#"{
            "title": "LEGO Island 2",
            "slug": "lego-island-2",
            "platform": "WindowsPc",
            "volume_label": "LEGO Island 2",
            "iso_file": "LEGO Island 2.iso",
            "disc_dir": "disc",
            "autorun": "browse.exe",
            "installer": "LEGO Island 2/Setup.exe",
            "executable": null,
            "win_compat": "win98",
            "has_audio_tracks": false
        }"#;
        let m: GameManifest = serde_json::from_str(raw).unwrap();
        assert_eq!(m.title, "LEGO Island 2");
        assert_eq!(m.platform, GamePlatform::WindowsPc);
        assert_eq!(m.win_compat, "win98");
    }
}
