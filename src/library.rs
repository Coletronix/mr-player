//! Scanning Mr. Ripper game folders, reading `game.json`, and loading game icons.
use crate::config::mr_ripper_data_dir;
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
    /// The library folder it was found in.
    pub root: PathBuf,
    /// The same for every way to reach the same game.
    pub key: String,
    pub manifest: GameManifest,
    pub icon_path: Option<PathBuf>,
    pub iso_path: Option<PathBuf>,
    pub has_disc_dir: bool,
    /// 0 until it has been added up, which takes a while on a network drive.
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
    /// The game's other discs, found next to it.
    pub more_discs: Vec<MoreDisc>,
    /// True when this entry comes directly from a raw `.iso` / disc image file (no bundle folder needed).
    pub standalone_iso: bool,
    /// True when the raw disc image contains SafeDisc copy-protection files (`secdrv.sys`, `clcd32.dll`, etc.).
    pub safedisc_on_disc: bool,
    pub demo: bool,
}

/// Another disc of a game, such as an expansion or the second of a set.
#[derive(Clone, Debug, PartialEq)]
pub struct MoreDisc {
    pub iso: PathBuf,
    pub label: String,
    pub number: u32,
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
                    if !self.standalone_iso && portable.is_dir() {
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

/// What one library folder holds.
#[derive(Debug, Default)]
pub struct Found {
    pub games: Vec<GameEntry>,
    /// Disc images next to the game folders: image and volume label.
    pub loose: Vec<(PathBuf, String)>,
    /// What the user should know, in plain words.
    pub problems: Vec<String>,
}

/// Looks for games in one library folder: both game subfolders and raw disc images directly inside.
/// `root` can also be a single disc image. Can take long on a network drive.
pub fn scan_folder(root: &Path) -> Found {
    let mut found = Found::default();
    if root.is_file() {
        found.add_image(root);
        return found;
    }
    let list = match std::fs::read_dir(root) {
        Ok(list) => list,
        Err(e) => {
            found.problems.push(format!(
                "{} cannot be opened ({}). If it is on a network drive or an external disk, connect that and press Rescan.",
                root.display(),
                e.to_string().split(" (os").next().unwrap_or_default().to_lowercase()
            ));
            return found;
        }
    };
    // If the user added a single game folder directly, support that too.
    if root.join("game.json").is_file() {
        found.add(root);
        return found;
    }
    for path in list.flatten().map(|item| item.path()) {
        // Skip hidden folders like `.Trash-1000`
        if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        if path.is_dir() {
            found.add(&path);
        } else if is_disc_image(&path) {
            found.add_image(&path);
            if let Ok(disc) = crate::iso_files::Iso::open(&path) {
                found.loose.push((path, disc.label));
            }
        }
    }
    found
}

impl Found {
    fn add(&mut self, dir: &Path) {
        let game = load_game_dir(dir);
        if let Some(text) = problem(dir, game.as_ref()) {
            self.problems.push(text);
        }
        self.games.extend(game.map(|mut game| {
            game.key = normalize_key(game.iso_path.as_deref().unwrap_or(dir));
            game
        }));
    }

    fn add_image(&mut self, path: &Path) {
        let Some(mut game) = is_disc_image(path).then(|| load_iso_file(path)).flatten() else { return };
        game.key = normalize_key(path);
        self.problems.extend(image_problem(&game));
        self.games.push(game);
    }
}

/// Why a rip will not work, or only partly.
fn problem(dir: &Path, game: Option<&GameEntry>) -> Option<String> {
    let name = game.map_or_else(|| folder_title(dir), |g| g.title().to_owned());
    let damaged = read_manifest(dir).is_some_and(|m| m.is_none());
    let Some(game) = game else {
        return damaged.then(|| format!("{name} cannot be used: its game.json is damaged and there is no disc image. Rip the disc again."));
    };
    if !game.has_disc_dir && game.iso_path.is_none() {
        return Some(format!("{name} has neither its disc files nor a disc image. Rip the disc again."));
    }
    if damaged {
        return Some(format!("{name} has a damaged game.json, so Mr. Player had to guess how to start it. Ripping the disc again fixes that."));
    }
    // Only what game.json itself names: a name read from the image can differ in letter case.
    let manifest = read_manifest(dir).flatten().unwrap_or_default();
    let disc = dir.join(manifest.disc_dir.as_deref().unwrap_or("disc"));
    if let Some(setup) = manifest.installer.as_ref().filter(|s| game.has_disc_dir && !disc.join(s).is_file()) {
        return Some(format!("{name} is missing {setup} from its disc files, so the copy is not complete. Rip the disc again."));
    }
    image_problem(game)
}

/// Whether the disc image of a PC game is complete.
fn image_problem(game: &GameEntry) -> Option<String> {
    let iso = game.iso_path.as_ref().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")))?;
    let whole = match crate::iso_files::Iso::open(iso) {
        Ok(disc) => disc.is_whole(),
        // Could still be an image with raw sectors.
        Err(_) => crate::iso::inspect(iso).is_iso9660,
    };
    (game.manifest.platform == GamePlatform::WindowsPc && !whole)
        .then(|| format!("The disc image of {} is cut short or damaged. The game may ask for its disc. Rip it again.", game.title()))
}

/// Gives each game the loose images that are other discs of its set.
pub fn assign_discs(games: &mut [GameEntry], loose: &[(PathBuf, String)]) {
    for game in games {
        game.more_discs = loose
            .iter()
            .filter_map(|(iso, label)| {
                let number = crate::iso_files::disc_of_same_set(&game.manifest.volume_label, label)?;
                Some(MoreDisc { iso: iso.clone(), label: label.clone(), number })
            })
            .collect();
        game.more_discs.sort_by_key(|d| d.number);
    }
}

/// The folder's `game.json`: `None` without one, `Some(None)` if it cannot be read.
fn read_manifest(dir: &Path) -> Option<Option<GameManifest>> {
    match std::fs::read(dir.join("game.json")) {
        Ok(bytes) => Some(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(None),
    }
}

/// The game with this slug or title, or else the first whose title contains the name.
pub fn find_by_name(games: &[GameEntry], name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    games
        .iter()
        .position(|g| g.slug().to_lowercase() == name || g.title().to_lowercase() == name)
        .or_else(|| games.iter().position(|g| !name.is_empty() && g.title().to_lowercase().contains(&name)))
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
    let installer = installer_on(iso_path, &iso_info);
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
        installer,
        autorun: iso_info.autorun,
        executable: iso_info.executable,
        win_compat: String::new(),
        has_audio_tracks: false,
    };

    // Extract embedded disc icon directly from the ISO into mr-player's cache so raw ISOs get real art!
    let cache_dir = crate::config::data_dir().join("iso-cache").join(&slug);
    let icon_path = crate::iso::extract_disc_icon(iso_path, iso_info.icon_entry.as_deref(), &cache_dir);

    let size_bytes = iso_path.metadata().map(|m| m.len()).unwrap_or(0);
    let (wine_prefix, installed_exe) = find_wine_state(None, &slug);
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
        root: PathBuf::new(),
        key: String::new(),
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
        more_discs: Vec::new(),
        standalone_iso: true,
        safedisc_on_disc: iso_info.has_safedisc,
        demo: false,
    })
}

/// Loads a single Mr. Ripper game folder (with `game.json`, or fallback detection).
pub fn load_game_dir(dir: &Path) -> Option<GameEntry> {
    // What the image says about itself is for discs nobody has described, or not fully.
    let (mut described, mut disc_within) = (false, false);
    let mut manifest = if let Some(Some(mut m)) = read_manifest(dir) {
        described = true;
        if m.title.trim().is_empty() {
            m.title = folder_title(dir);
        }
        if m.slug.trim().is_empty() {
            m.slug = slugify(&m.title);
        }
        disc_within = use_disc_within(dir, &mut m);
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
    if let (Some(iso), Some(info)) = (&iso_path, &iso_info) {
        if manifest.volume_label.is_empty() {
            manifest.volume_label.clone_from(&info.volume_label);
        }
        // The image's top folder starts the menu of a disc of several games, not this game.
        if !disc_within {
            if manifest.autorun.is_none() {
                manifest.autorun.clone_from(&info.autorun);
            }
            // With Wine a disc that names only its game runs it straight from the disc.
            if manifest.installer.is_none() && (cfg!(windows) || manifest.executable.is_none()) {
                manifest.installer = installer_on(iso, info);
            }
            if manifest.executable.is_none() {
                manifest.executable.clone_from(&info.executable);
            }
        }
        if !described && info.is_iso9660 {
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
    let (wine_prefix, installed_exe) = find_wine_state(Some(dir), &manifest.slug);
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

    Some(GameEntry {
        dir: dir.to_path_buf(),
        root: PathBuf::new(),
        key: String::new(),
        manifest,
        icon_path,
        iso_path,
        has_disc_dir,
        size_bytes: 0,
        wine_prefix,
        installed_exe,
        installed_args,
        copy_protected,
        bad_sectors,
        more_discs: Vec::new(),
        standalone_iso: false,
        safedisc_on_disc,
        demo: false,
    })
}

/// The setup program of a disc image.
fn installer_on(iso: &Path, info: &crate::iso::IsoInfo) -> Option<String> {
    let found = info.installer.clone();
    // Wine gets the disc's files under their long names, so a path has to be made of those.
    if cfg!(windows) || info.platform != GamePlatform::WindowsPc || found.as_ref().is_some_and(|path| !path.contains('/')) {
        return found;
    }
    crate::iso_files::Iso::open(iso).ok().and_then(|mut disc| disc.start_program()).or(found)
}

/// A collection or demo disc holds several whole discs in folders, and its own installer only sets
/// up a menu. If the game's title names one of those, that folder becomes the game's disc.
fn use_disc_within(dir: &Path, manifest: &mut GameManifest) -> bool {
    let disc_dir = manifest.disc_dir.clone().unwrap_or_else(|| "disc".into());
    let Some(installer) = &manifest.installer else { return false };
    let same = |name: &str| slugify(name) == slugify(&manifest.title);
    let main = dir.join(&disc_dir).join(installer);
    // Most installers do not say what they install; then there is nothing to go by.
    if main.parent().and_then(installer_name).is_none_or(|name| same(&name)) {
        return false;
    }
    let folders = |path: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
    };
    let outer = folders(&dir.join(&disc_dir));
    let inner: Vec<PathBuf> = outer.iter().flat_map(|path| folders(path)).collect();
    let Some(found) = outer.iter().chain(&inner).find(|path| {
        file_named(path, "autorun.inf").is_some() && installer_name(path).is_some_and(|name| same(&name))
    }) else {
        return false;
    };
    let (Some(setup), Ok(rel)) = (file_named(found, "setup.exe"), found.strip_prefix(dir)) else { return false };
    manifest.disc_dir = Some(rel.to_string_lossy().into_owned());
    manifest.installer = setup.file_name().map(|n| n.to_string_lossy().into_owned());
    manifest.autorun = None;
    manifest.executable = None;
    true
}

/// What the InstallShield installer in this folder says it installs.
fn installer_name(folder: &Path) -> Option<String> {
    let text = std::fs::read(file_named(folder, "setup.ini")?).ok()?;
    String::from_utf8_lossy(&text).lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim().eq_ignore_ascii_case("AppName") && !value.trim().is_empty()).then(|| value.trim().to_owned())
    })
}

/// A file by its name on the disc, whose letter case may differ.
fn file_named(folder: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|e| e.path())
}

/// `dir` is the game's own folder, which a lone disc image does not have.
fn find_wine_state(dir: Option<&Path>, slug: &str) -> (Option<PathBuf>, Option<String>) {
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
        let portable = dir.map(|dir| dir.join(".wine-prefix"));
        let shared_root = mr_ripper_data_dir().join("games").join(slug);
        let shared_prefix = shared_root.join("prefix");

        // Prefer whichever prefix actually has an installed game recorded and present on disk.
        let candidates: Vec<(PathBuf, PathBuf)> =
            portable.map(|dir| (dir.clone(), dir)).into_iter().chain([(shared_prefix, shared_root)]).collect();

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

    /// A folder with these files, each given as path and contents.
    fn game_folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mr-player-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    #[test]
    fn finds_the_game_on_a_disc_of_several_games() {
        let json = |title: &str| format!(r#"{{"title":"{title}","platform":"WindowsPc","disc_dir":"disc","autorun":"AutoPlay.exe","installer":"Setup.exe"}}"#);
        let dir = game_folder("collection", &[
            ("game.json", &json("LEGO Chess")),
            ("disc/Setup.ini", "[Startup]\r\nAppName=LEGO Software Demo\r\n"),
            ("disc/Setup.exe", ""),
            ("disc/Demos/CREATOR/SETUP.INI", "[Startup]\r\nAppName=LEGO Creator"),
            ("disc/Demos/CREATOR/AUTORUN.INF", ""),
            ("disc/Demos/CHESS/SETUP.INI", "[Startup]\r\nAppName=LEGO Chess\r\n"),
            ("disc/Demos/CHESS/AUTORUN.INF", ""),
            ("disc/Demos/CHESS/SETUP.EXE", ""),
        ]);
        let game = load_game_dir(&dir).unwrap();
        assert_eq!(game.manifest.disc_dir.map(|d| d.replace('\\', "/")).as_deref(), Some("disc/Demos/CHESS"));
        assert_eq!(game.manifest.installer.as_deref(), Some("SETUP.EXE"));
        assert!(game.has_disc_dir);

        // The disc's own name, or one it knows nothing about, keeps the main installer.
        for title in ["LEGO Software Demo", "Another Game"] {
            std::fs::write(dir.join("game.json"), json(title)).unwrap();
            assert_eq!(load_game_dir(&dir).unwrap().manifest.installer.as_deref(), Some("Setup.exe"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn says_what_is_wrong_with_a_rip() {
        let good = r#"{"title":"Good","platform":"WindowsPc","volume_label":"SET_CD1","installer":"Setup.exe"}"#;
        let dir = game_folder("problems", &[
            ("Good/game.json", good),
            ("Good/disc/Setup.exe", ""),
            ("Cut/game.json", &good.replace("Good", "Cut")),
            ("Cut/disc/readme.txt", ""),
            ("Damaged/game.json", "{\"title\": \"Dam"),
            ("Damaged/play.sh", ""),
            ("Damaged/disc/Setup.exe", ""),
            ("Hopeless/game.json", ""),
            ("Empty/game.json", r#"{"title":"Empty","platform":"WindowsPc"}"#),
            ("Holiday photos/a.jpg", ""),
        ]);
        std::fs::write(dir.join("Second.iso"), crate::iso_files::tests::sample("SET_CD2")).unwrap();
        let mut found = scan_folder(&dir);
        let mut names: Vec<_> = found.games.iter().map(|g| g.title().to_owned()).collect();
        names.sort();
        // A lone image is a game too, besides being another disc of "Good".
        assert_eq!(names, ["Cut", "Damaged", "Empty", "Good", "Second"]);
        found.problems.sort();
        let about = |name: &str, word: &str| found.problems.iter().any(|p| p.starts_with(name) && p.contains(word));
        assert!(about("Cut", "missing Setup.exe") && about("Damaged", "guess") && about("Hopeless", "cannot be used"));
        assert!(about("Empty", "neither") && found.problems.len() == 4, "{:?}", found.problems);
        assign_discs(&mut found.games, &found.loose);
        assert!(found.games.iter().all(|g| g.more_discs.len() == usize::from(g.manifest.volume_label == "SET_CD1")));
        std::fs::remove_dir_all(&dir).unwrap();

        let offline = scan_folder(&dir);
        assert!(offline.games.is_empty() && offline.problems[0].contains("network drive"));
    }

    #[test]
    fn a_lone_image_is_the_same_game_however_it_was_added() {
        let dir = game_folder("lone-image", &[("Other.txt", "")]);
        let iso = dir.join("My Game.iso");
        std::fs::write(&iso, crate::iso_files::tests::sample("MY_GAME")).unwrap();
        let (folder, alone) = (scan_folder(&dir), scan_folder(&iso));
        assert_eq!((folder.games.len(), alone.games.len()), (1, 1));
        assert!(!folder.games[0].key.is_empty() && folder.games[0].key == alone.games[0].key);
        assert!(alone.games[0].standalone_iso && alone.problems.is_empty(), "{:?}", alone.problems);
        // Its folder can hold other games, so a prefix there is not its own.
        std::fs::create_dir_all(dir.join(".wine-prefix/drive_c")).unwrap();
        assert!(load_iso_file(&iso).unwrap().wine_prefix.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn a_disc_that_names_only_its_game_gets_no_installer_from_the_image() {
        let dir = game_folder("direct", &[
            ("Game/game.json", r#"{"title":"Game","platform":"WindowsPc","iso_file":"Game.iso","executable":"Game.exe"}"#),
            ("Game/disc/Game.exe", ""),
        ]);
        std::fs::write(dir.join("Game/Game.iso"), crate::iso_files::tests::sample("GAME")).unwrap();
        let game = load_game_dir(&dir.join("Game")).unwrap();
        assert_eq!((game.manifest.installer, game.manifest.executable.as_deref()), (None, Some("Game.exe")));
        assert_eq!(game.manifest.autorun.as_deref(), Some("setup.exe"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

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
