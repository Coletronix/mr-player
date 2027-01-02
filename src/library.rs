//! Scanning Mr. Ripper game folders, reading `game.json`, and loading game icons.
use crate::config::mr_ripper_data_dir;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
            Self::WindowsPc => "Wine / native Windows + Gamescope, vkBasalt & MangoHud",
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
    pub manifest: GameManifest,
    pub icon: Option<Arc<eframe::egui::ColorImage>>,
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
    #[cfg_attr(windows, allow(dead_code))]
    pub bad_sectors: Option<PathBuf>,
    /// The game's other discs, found next to it.
    pub more_discs: Vec<MoreDisc>,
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

/// What one library folder holds.
#[derive(Debug, Default)]
pub struct Found {
    pub games: Vec<GameEntry>,
    /// Disc images next to the game folders: image and volume label.
    pub loose: Vec<(PathBuf, String)>,
    /// What the user should know, in plain words.
    pub problems: Vec<String>,
}

/// Looks for Mr. Ripper games in one library folder. Can take long on a network drive.
pub fn scan_folder(root: &Path) -> Found {
    let mut found = Found::default();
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
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso"))
            && let Ok(disc) = crate::iso::Iso::open(&path)
        {
            found.loose.push((path, disc.label));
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
        self.games.extend(game);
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
    let disc = dir.join(game.manifest.disc_dir.as_deref().unwrap_or("disc"));
    if let Some(setup) = game.manifest.installer.as_ref().filter(|s| game.has_disc_dir && !disc.join(s).is_file()) {
        return Some(format!("{name} is missing {setup} from its disc files, so the copy is not complete. Rip the disc again."));
    }
    let iso = game.iso_path.as_ref().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")))?;
    let whole = crate::iso::Iso::open(iso).is_ok_and(|disc| disc.is_whole());
    (game.manifest.platform == GamePlatform::WindowsPc && !whole)
        .then(|| format!("The disc image of {name} is cut short or damaged. The game may ask for its disc. Rip it again."))
}

/// Gives each game the loose images that are other discs of its set.
pub fn assign_discs(games: &mut [GameEntry], loose: &[(PathBuf, String)]) {
    for game in games {
        game.more_discs = loose
            .iter()
            .filter_map(|(iso, label)| {
                let number = crate::iso::disc_of_same_set(&game.manifest.volume_label, label)?;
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

/// Loads a single Mr. Ripper game folder (with `game.json`, or fallback detection).
pub fn load_game_dir(dir: &Path) -> Option<GameEntry> {
    let mut manifest = if let Some(Some(mut m)) = read_manifest(dir) {
        if m.title.trim().is_empty() {
            m.title = folder_title(dir);
        }
        if m.slug.trim().is_empty() {
            m.slug = slugify(&m.title);
        }
        use_disc_within(dir, &mut m);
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

    let has_disc_dir = dir.join(manifest.disc_dir.as_deref().unwrap_or("disc")).is_dir();
    // An image without a description: the disc itself says what it starts.
    if manifest.platform == GamePlatform::WindowsPc
        && manifest.installer.is_none()
        && manifest.executable.is_none()
        && let Some(mut disc) = iso_path.as_ref().and_then(|p| crate::iso::Iso::open(p).ok())
    {
        manifest.installer = disc.start_program();
        if manifest.volume_label.is_empty() {
            manifest.volume_label.clone_from(&disc.label);
        }
    }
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
    let bad_sectors = Some(dir.join("bad-sectors.txt"))
        .filter(|list| cfg!(target_os = "linux") && copy_protected && iso_path.is_some() && list.is_file());
    let copy_protected = copy_protected && bad_sectors.is_none();

    Some(GameEntry {
        dir: dir.to_path_buf(),
        root: PathBuf::new(),
        manifest,
        icon: icon_path.and_then(|p| load_icon_image(&p)).map(Arc::new),
        iso_path,
        has_disc_dir,
        size_bytes: 0,
        wine_prefix,
        installed_exe,
        installed_args,
        copy_protected,
        bad_sectors,
        more_discs: Vec::new(),
        demo: false,
    })
}

/// A collection or demo disc holds several whole discs in folders, and its own installer only sets
/// up a menu. If the game's title names one of those, that folder becomes the game's disc.
fn use_disc_within(dir: &Path, manifest: &mut GameManifest) {
    let disc_dir = manifest.disc_dir.clone().unwrap_or_else(|| "disc".into());
    let Some(installer) = &manifest.installer else { return };
    let same = |name: &str| slugify(name) == slugify(&manifest.title);
    let main = dir.join(&disc_dir).join(installer);
    // Most installers do not say what they install; then there is nothing to go by.
    if main.parent().and_then(installer_name).is_none_or(|name| same(&name)) {
        return;
    }
    let folders = |path: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
    };
    let outer = folders(&dir.join(&disc_dir));
    let inner: Vec<PathBuf> = outer.iter().flat_map(|path| folders(path)).collect();
    let Some(found) = outer.iter().chain(&inner).find(|path| {
        file_named(path, "autorun.inf").is_some() && installer_name(path).is_some_and(|name| same(&name))
    }) else {
        return;
    };
    let (Some(setup), Ok(rel)) = (file_named(found, "setup.exe"), found.strip_prefix(dir)) else { return };
    manifest.disc_dir = Some(rel.to_string_lossy().into_owned());
    manifest.installer = setup.file_name().map(|n| n.to_string_lossy().into_owned());
    manifest.autorun = None;
    manifest.executable = None;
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

fn find_wine_state(dir: &Path, slug: &str) -> (Option<PathBuf>, Option<String>) {
    #[cfg(windows)]
    {
        let _ = dir;
        let record = windows_state_dir(slug).join("launch.txt");
        if let Ok(text) = std::fs::read_to_string(&record) {
            let trimmed = text.trim();
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                return (None, Some(trimmed.to_owned()));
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
fn windows_state_dir(slug: &str) -> PathBuf {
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
        assert_eq!(game.manifest.disc_dir.as_deref(), Some("disc/Demos/CHESS"));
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
        std::fs::write(dir.join("Second.iso"), crate::iso::tests::sample("SET_CD2")).unwrap();
        let mut found = scan_folder(&dir);
        let mut names: Vec<_> = found.games.iter().map(|g| g.title().to_owned()).collect();
        names.sort();
        assert_eq!(names, ["Cut", "Damaged", "Empty", "Good"]);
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
