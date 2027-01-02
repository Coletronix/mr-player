//! Everything Wine-specific that happens around a launch: choosing and creating the prefix,
//! finding the program an installer put there, and cleaning up afterwards.
//!
//! Mr. Player does this itself rather than through a bundle's `play.sh`, because those scripts
//! are frozen into each game folder when it is ripped and older ones start the wrong program.
use crate::config::mr_ripper_data_dir;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The program that starts an installed game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstalledGame {
    /// Path below `drive_c`, with forward slashes.
    pub exe: String,
    /// Arguments the installer put in the game's shortcut.
    pub args: String,
}

/// Where a game's prefix goes when none exists yet: in the game folder when its filesystem can
/// hold one, otherwise (FAT, exFAT, most network shares) in Mr. Ripper's data folder.
pub fn new_prefix_path(game_dir: &Path, slug: &str) -> PathBuf {
    static PORTABLE: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let portable = PORTABLE
        .get_or_init(Default::default)
        .lock()
        .map(|mut known| *known.entry(game_dir.to_owned()).or_insert_with(|| supports_symlinks(game_dir)))
        .unwrap_or(false);
    if portable {
        game_dir.join(".wine-prefix")
    } else {
        shared_prefix_path(slug)
    }
}

/// The prefix of a game whose own folder cannot hold one.
pub fn shared_prefix_path(slug: &str) -> PathBuf {
    mr_ripper_data_dir().join("games").join(slug).join("prefix")
}

/// The folder that holds `mrr_launch_rel.txt`, shared with Mr. Ripper's `play.sh`.
pub fn record_root(prefix: &Path) -> PathBuf {
    if prefix.file_name().is_some_and(|n| n == "prefix") {
        prefix.parent().unwrap_or(prefix).to_path_buf()
    } else {
        prefix.to_path_buf()
    }
}

fn supports_symlinks(dir: &Path) -> bool {
    let probe = dir.join(".mrr-symlink-check");
    let _ = std::fs::remove_file(&probe);
    let ok = std::os::unix::fs::symlink(".mrr-test", &probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

// ---------------------------------------------------------------------------------------------
// Finding the installed game

/// Finds the installed game's program from the shortcuts its installer created, or failing that
/// by comparing the installed programs with the game's title. Size alone is no guide: a level
/// editor or a 3D helper is often bigger than the game.
pub fn find_installed_game(prefix: &Path, title: &str) -> Option<InstalledGame> {
    from_shortcuts(prefix, title).or_else(|| from_programs(prefix, title))
}

/// The game according to the Start menu and desktop shortcuts inside the prefix.
pub fn from_shortcuts(prefix: &Path, title: &str) -> Option<InstalledGame> {
    let drive_c = prefix.join("drive_c");
    let mut links = Vec::new();
    collect(&drive_c.join("ProgramData/Microsoft/Windows/Start Menu"), "lnk", 6, &mut links);
    for user in std::fs::read_dir(drive_c.join("users")).into_iter().flatten().flatten() {
        collect(&user.path().join("AppData/Roaming/Microsoft/Windows/Start Menu"), "lnk", 6, &mut links);
        collect(&user.path().join("Desktop"), "lnk", 0, &mut links);
    }
    links
        .iter()
        .filter_map(|path| {
            let link = parse_shortcut(&std::fs::read(path).ok()?)?;
            let exe = resolve_c_path(&drive_c, &link.target)?;
            let lower = exe.to_ascii_lowercase();
            if !lower.ends_with(".exe") || lower.starts_with("windows/") {
                return None;
            }
            let name = stem(path.to_str()?);
            let mut score = similarity(name, title, 100, 60) + similarity(stem(&exe), title, 40, 20);
            score -= tool_penalty(name, title) + tool_penalty(stem(&exe), title);
            if link.args.is_empty() {
                score += 15;
            }
            let size = drive_c.join(&exe).metadata().map(|m| m.len()).unwrap_or(0);
            Some((score, size, InstalledGame { exe, args: link.args }))
        })
        .filter(|(score, ..)| *score > 0)
        .max_by_key(|(score, size, _)| (*score, *size))
        .map(|(.., game)| game)
}

fn from_programs(prefix: &Path, title: &str) -> Option<InstalledGame> {
    let drive_c = prefix.join("drive_c");
    let mut programs = Vec::new();
    collect(&drive_c, "exe", 8, &mut programs);
    programs
        .iter()
        .filter_map(|path| {
            let rel = path.strip_prefix(&drive_c).ok()?.to_str()?;
            let lower = rel.to_ascii_lowercase();
            const NOT_GAMES: &[&str] = &[
                "windows/", "users/", "/internet explorer/", "/windows media player/", "/windows nt/",
                "/common files/", "/installshield installation information/",
            ];
            if NOT_GAMES.iter().any(|dir| if dir.starts_with('/') { lower.contains(dir) } else { lower.starts_with(dir) }) {
                return None;
            }
            let name = stem(rel);
            let score = similarity(name, title, 40, 20) - tool_penalty(name, title);
            // Helpers tend to sit in folders below the game's own.
            let rank = (score, std::cmp::Reverse(rel.matches('/').count()), path.metadata().ok()?.len());
            Some((rank, InstalledGame { exe: rel.to_owned(), args: String::new() }))
        })
        .filter(|((score, ..), _)| *score > -50)
        .max_by_key(|(rank, _)| *rank)
        .map(|(.., game)| game)
}

/// Files with this extension below `dir`. Symlinks are not followed: in a prefix they lead out
/// to the user's own folders and drives.
fn collect(dir: &Path, extension: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.is_symlink() {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() && depth > 0 {
            collect(&path, extension, depth - 1, out);
        } else if kind.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
            out.push(path);
        }
    }
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn similarity(name: &str, title: &str, same: i32, contains: i32) -> i32 {
    let (name, whole) = (squash(name), squash(title));
    if name.is_empty() || whole.is_empty() {
        return 0;
    }
    if name == whole {
        return same;
    }
    if name.contains(&whole) || (name.len() >= 4 && whole.contains(&name)) {
        return contains;
    }
    let words: Vec<String> = title.split_whitespace().map(squash).filter(|w| w.len() >= 3).collect();
    let hits = words.iter().filter(|w| name.contains(w.as_str())).count() as i32;
    contains * hits / (words.len().max(1) as i32 + 1)
}

/// How much a name looks like something that comes with a game rather than the game itself.
fn tool_penalty(name: &str, title: &str) -> i32 {
    const TOOLS: &[&str] = &[
        "unins", "setup", "install", "config", "readme", "regist", "editor", "unrealed", "safemode", "server", "stats",
        "update", "patch", "help", "manual", "dxdiag", "directx", "acrobat", "ar405", "crash", "gamespy", "website",
    ];
    let (name, title) = (squash(name), squash(title));
    TOOLS.iter().filter(|word| name.contains(**word) && !title.contains(**word)).count() as i32 * 60
}

struct Shortcut {
    target: String,
    args: String,
}

/// Reads the target and arguments of a Windows shortcut (MS-SHLLINK).
fn parse_shortcut(data: &[u8]) -> Option<Shortcut> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize);
    let u32_at = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    if u32_at(0)? != 0x4C {
        return None;
    }
    let flags = u32_at(0x14)?;
    let mut at = 0x4C;
    if flags & 0x01 != 0 {
        at += 2 + u16_at(at)?; // item ID list
    }
    if flags & 0x02 == 0 {
        return None; // no path, only a shell item
    }
    if u32_at(at + 8)? & 0x01 == 0 {
        return None; // not on a local drive
    }
    let path = data.get(at + u32_at(at + 16)?..)?;
    let target = path.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
    at += u32_at(at)?;

    // Name, relative path, working folder, arguments: each present only if its flag is set.
    let mut args = String::new();
    for flag in [0x04, 0x08, 0x10, 0x20] {
        if flags & flag == 0 {
            continue;
        }
        let count = u16_at(at)?;
        let width = if flags & 0x80 != 0 { 2 } else { 1 };
        let raw = data.get(at + 2..at + 2 + count * width)?;
        if flag == 0x20 {
            args = if width == 2 {
                let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                String::from_utf16_lossy(&units)
            } else {
                raw.iter().map(|b| *b as char).collect()
            };
        }
        at += 2 + count * width;
    }
    Some(Shortcut { target, args: args.trim_matches(['\0', ' ']).to_owned() })
}

/// Turns `C:\Dir\File.exe` into the real path below `drive_c`, whatever its letter case on disk.
fn resolve_c_path(drive_c: &Path, windows: &str) -> Option<String> {
    let rest = windows.strip_prefix("C:\\").or_else(|| windows.strip_prefix("c:\\"))?;
    let mut rel = PathBuf::new();
    for part in rest.split('\\').filter(|p| !p.is_empty()) {
        let dir = drive_c.join(&rel);
        if dir.join(part).exists() {
            rel.push(part);
        } else {
            let found = std::fs::read_dir(&dir).ok()?.flatten().find(|e| {
                e.file_name().to_string_lossy().to_lowercase() == part.to_lowercase()
            })?;
            rel.push(found.file_name());
        }
    }
    drive_c.join(&rel).is_file().then(|| rel.to_string_lossy().into_owned())
}

/// The path Wine programs see for a file: `C:\...` inside the prefix, `Z:\...` elsewhere.
pub fn windows_path(prefix: &Path, file: &Path) -> String {
    let (drive, rest) = match file.strip_prefix(prefix.join("drive_c")) {
        Ok(rel) => ("C:\\", rel),
        Err(_) => ("Z:\\", file.strip_prefix("/").unwrap_or(file)),
    };
    format!("{drive}{}", rest.to_string_lossy().replace('/', "\\"))
}

// ---------------------------------------------------------------------------------------------
// Running helpers in the prefix

/// Overrides for every launch: installers must not add menu entries and icons to the host desktop.
pub const OVERRIDES: &str = "winemenubuilder.exe=d";

/// A `wine` command in this prefix with its output discarded.
pub fn helper(wine: &Path, prefix: &Path) -> Command {
    let mut cmd = Command::new(wine);
    cmd.env("WINEPREFIX", prefix)
        .env("WINEDEBUG", "-all")
        .env("WINEDLLOVERRIDES", format!("mscoree,mshtml=;{OVERRIDES}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

/// The `wineserver` that belongs to this `wine`.
fn wineserver(wine: &Path) -> PathBuf {
    let sibling = |p: &Path| p.with_file_name("wineserver");
    let real = std::fs::canonicalize(wine).unwrap_or_else(|_| wine.to_owned());
    [sibling(wine), sibling(&real)]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| crate::tools::find_in_path(&["wineserver"]))
        .unwrap_or_else(|| "wineserver".into())
}

/// Waits until nothing runs in the prefix any more; false if `limit` passed first.
pub fn wait_idle(wine: &Path, prefix: &Path, limit: Option<Duration>) -> bool {
    let Ok(mut child) = Command::new(wineserver(wine)).arg("-w").env("WINEPREFIX", prefix).stderr(Stdio::null()).spawn()
    else {
        return true;
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(None) if limit.is_some_and(|l| started.elapsed() > l) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            _ => return true,
        }
    }
}

/// Ends every program in the prefix.
pub fn kill_all(wine: &Path, prefix: &Path) {
    let _ = Command::new(wineserver(wine)).arg("-k").env("WINEPREFIX", prefix).stderr(Stdio::null()).status();
}

/// Waits until an installer and everything it started are done. Old installers end by opening a
/// window with the shortcuts they made; that window alone is not worth waiting for.
pub fn wait_installed(wine: &Path, prefix: &Path) {
    while !wait_idle(wine, prefix, Some(Duration::from_secs(2))) {
        if only_folder_windows(&running_programs(prefix)) {
            kill_all(wine, prefix);
            return;
        }
    }
}

/// Command lines of everything that runs in this prefix, except Wine's own server.
fn running_programs(prefix: &Path) -> Vec<String> {
    use std::os::unix::ffi::OsStrExt;
    let setting = [b"WINEPREFIX=", prefix.as_os_str().as_bytes()].concat();
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|process| {
            std::fs::read(process.path().join("environ")).is_ok_and(|env| env.split(|b| *b == 0).any(|var| var == setting))
        })
        .filter_map(|process| std::fs::read(process.path().join("cmdline")).ok())
        .map(|line| String::from_utf8_lossy(&line).replace('\0', " ").trim().to_owned())
        .filter(|line| !line.is_empty() && !line.split(' ').next().is_some_and(|program| program.ends_with("wineserver")))
        .collect()
}

/// Whether Wine's file manager is open and nothing else is, apart from Wine's own services.
fn only_folder_windows(programs: &[String]) -> bool {
    const SERVICES: &[&str] = &["services", "winedevice", "plugplay", "svchost", "rpcss", "conhost"];
    let mut folder_open = false;
    for line in programs {
        let line = line.to_ascii_lowercase();
        // InstallShield's second stage is called `_INS5576._MP`, and others end in .tmp.
        let Some((path, args)) = line.split_once(".exe") else { return false };
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        if name == "explorer" {
            folder_open |= !args.contains("/desktop");
        } else if !SERVICES.contains(&name) {
            return false;
        }
    }
    folder_open
}

/// Gives the prefix an empty floppy drive, which every PC had when these games were new. LEGO
/// Chess finds no CD drive on a PC without drive A:.
pub fn add_floppy_drive(prefix: &Path) {
    let link = prefix.join("dosdevices/a:");
    if !link.is_symlink() && std::fs::create_dir_all(prefix.join("floppy")).is_ok() {
        let _ = std::os::unix::fs::symlink("../floppy", link);
    }
}

/// Creates the prefix. Its Desktop, Documents and so on are real folders rather than links to
/// the user's own, so installers leave no files there and saves stay with the game.
pub fn create_prefix(wine: &Path, prefix: &Path, windows_version: &str) -> Result<(), String> {
    std::fs::create_dir_all(prefix).map_err(|e| format!("Could not create {}: {e}", prefix.display()))?;
    let _ = helper(wine, prefix).args(["wineboot", "-u"]).status();
    wait_idle(wine, prefix, Some(Duration::from_secs(60)));
    if !prefix.join("drive_c/windows").is_dir() {
        return Err(format!("Wine could not create its prefix in {}.", prefix.display()));
    }
    for user in std::fs::read_dir(prefix.join("drive_c/users")).into_iter().flatten().flatten() {
        for folder in std::fs::read_dir(user.path()).into_iter().flatten().flatten() {
            let path = folder.path();
            if path.is_symlink() && std::fs::remove_file(&path).is_ok() {
                let _ = std::fs::create_dir(&path);
            }
        }
    }
    if !windows_version.is_empty() {
        let _ = helper(wine, prefix)
            .args(["reg", "add", r"HKCU\Software\Wine", "/v", "Version", "/t", "REG_SZ", "/d", windows_version, "/f"])
            .status();
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// What a game needs

/// The class ID of Windows Media Player 6.4's control, which Wine does not have.
const MEDIA_PLAYER_CLSID: [u8; 16] =
    [0x12, 0xF3, 0xD6, 0x22, 0xF6, 0xB0, 0xD0, 0x11, 0x94, 0xAB, 0x00, 0x80, 0xC7, 0x4C, 0x7E, 0x95];

/// Whether the game plays video through the old Media Player control and the prefix lacks it.
/// Such a game waits forever on a black screen for a film that never starts. Games with
/// Superscape's 3D control need something else that comes with it.
pub fn lacks_media_player(prefix: &Path, exe: &Path) -> bool {
    let windows = prefix.join("drive_c/windows");
    let present = ["syswow64/msdxm.ocx", "system32/msdxm.ocx"].iter().any(|f| windows.join(f).is_file());
    !present && (file_contains(exe, &MEDIA_PLAYER_CLSID) || uses_superscape(exe))
}

/// Whether the game shows its world with Superscape's 3D control. The control opens the world like
/// a download and waits to be told that the last of it has arrived. Wine's own urlmon never says
/// so; Microsoft's, which comes with the Media Player control, does.
pub fn uses_superscape(exe: &Path) -> bool {
    let mut controls = Vec::new();
    exe.parent().into_iter().for_each(|dir| collect(dir, "ocx", 2, &mut controls));
    controls.iter().any(|path| path.to_str().is_some_and(|p| stem(p).to_ascii_lowercase().starts_with("ss3d")))
}

/// Installs that control with winetricks, which checks the download against a known hash.
pub fn install_media_player(wine: &Path, prefix: &Path) -> Result<(), String> {
    let winetricks = crate::tools::find_in_path(&["winetricks"])
        .ok_or("This game's videos need winetricks. Install it, or the game may stop at a black screen.")?;
    let done = Command::new(winetricks)
        .args(["-q", "msdxmocx"])
        .env("WINE", wine)
        .env("WINEPREFIX", prefix)
        .env("WINEDEBUG", "-all")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if done { Ok(()) } else { Err("winetricks could not install msdxmocx; the game may stop at a black screen.".into()) }
}

/// Writes out the library that lets Wine use a disc image as a CD drive (see `virtual_cd.rs`).
#[cfg(target_os = "linux")]
pub fn virtual_cd_library() -> Result<PathBuf, String> {
    const LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libmrplayer_cd.so"));
    let dir = crate::config::data_dir().join("runtime");
    let path = dir.join("libmrplayer_cd.so");
    if std::fs::read(&path).is_ok_and(|old| old == LIBRARY) {
        return Ok(path);
    }
    // A running game may have the old one loaded, so it is replaced rather than overwritten.
    let new = dir.join("libmrplayer_cd.so.new");
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&new, LIBRARY))
        .and_then(|()| std::fs::rename(&new, &path))
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(not(target_os = "linux"))]
pub fn virtual_cd_library() -> Result<PathBuf, String> {
    Err("SafeDisc games need Linux.".into())
}

/// SafeDisc talks to a Windows kernel driver that Wine cannot load.
pub fn lacks_safedisc_driver(prefix: &Path) -> bool {
    let windows = prefix.join("drive_c/windows");
    !["syswow64/drvmgt.dll", "system32/drvmgt.dll"].iter().any(|f| windows.join(f).is_file())
}

/// Installs SafeDiscShim (github.com/RibShark/SafeDiscShim), which answers for that driver. The
/// disc check itself stays in place. Leaves the prefix set to Windows 10, which the installer needs.
pub fn install_safedisc_driver(wine: &Path, prefix: &Path) -> Result<(), String> {
    const NAME: &str = "SafeDiscShim_Setup_0.9.0.exe";
    const URL: &str = "https://github.com/RibShark/SafeDiscShim/releases/download/v0.9.0/SafeDiscShim_Setup_0.9.0.exe";
    const SHA256: &str = "b4c355ec63047a09c20c286c083fcad1031d47a2c17eac0de12b96d377ec369f";
    let setup = prefix.join("drive_c/windows/temp").join(NAME);
    let fetched = std::fs::create_dir_all(prefix.join("drive_c/windows/temp")).is_ok()
        && Command::new("curl")
            .args(["-fsSL", "--max-time", "120", "-o"])
            .arg(&setup)
            .arg(URL)
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
    if !fetched {
        return Err("Could not download SafeDiscShim, which this game's copy protection needs. Check the internet connection and that curl is installed.".into());
    }
    let sum = Command::new("sha256sum").arg(&setup).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let genuine = sum.is_ok_and(|line| line.trim_start_matches('\\').starts_with(SHA256));
    if genuine {
        let _ = helper(wine, prefix)
            .args(["reg", "add", r"HKCU\Software\Wine", "/v", "Version", "/d", "win10", "/f"])
            .status();
        let _ = helper(wine, prefix)
            .arg(format!(r"C:\windows\temp\{NAME}"))
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            .status();
        wait_idle(wine, prefix, Some(Duration::from_secs(30)));
    }
    let _ = std::fs::remove_file(&setup);
    if !genuine {
        return Err("The SafeDiscShim download is not the expected file, so it was not run.".into());
    }
    if lacks_safedisc_driver(prefix) { Err("SafeDiscShim could not be installed in the game's Wine prefix.".into()) } else { Ok(()) }
}

/// Whether a program is wrapped in SafeDisc copy protection. Its check looks for deliberately bad
/// sectors with the help of a kernel driver, so it fails with a plain ISO, and without help also
/// in Wine and on Windows 10 and 11.
pub fn is_safedisc(exe: &Path) -> bool {
    file_contains(exe, b"BoG_ *90.0&!!  Yy>")
}

fn file_contains(path: &Path, needle: &[u8]) -> bool {
    if path.metadata().map_or(true, |m| m.len() > 64 * 1024 * 1024) {
        return false;
    }
    std::fs::read(path).is_ok_and(|data| data.windows(needle.len()).any(|w| w == needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAMS: &str = "ProgramData/Microsoft/Windows/Start Menu/Programs";

    fn temp_prefix(name: &str) -> PathBuf {
        let prefix = std::env::temp_dir().join(format!("mr-player-wine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&prefix);
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        prefix
    }

    fn add(prefix: &Path, rel: &str, data: &[u8]) {
        let path = prefix.join("drive_c").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    /// A shortcut with an item list, a local path, a working folder and Unicode arguments.
    fn shortcut(target: &str, args: &str) -> Vec<u8> {
        let mut out = vec![0u8; 0x4C];
        out[0] = 0x4C;
        out[0x14] = 0x01 | 0x02 | 0x10 | 0x20 | 0x80;
        out.extend([4, 0, 9, 9, 0, 0]);
        let mut info = vec![0u8; 0x1C];
        info[4] = 0x1C;
        info[8] = 1;
        info[16] = 0x1C;
        info.extend(target.bytes());
        info.push(0);
        info[0] = info.len() as u8;
        out.extend(info);
        for text in ["C:\\Dir", args] {
            out.extend((text.len() as u16).to_le_bytes());
            out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        }
        out
    }

    #[test]
    fn picks_the_game_and_not_the_bigger_level_editor() {
        let prefix = temp_prefix("ut");
        for (exe, size) in [("UnrealTournament", 240), ("UnrealEd", 1400), ("UCC", 110), ("Setup", 300)] {
            add(&prefix, &format!("UnrealTournament/System/{exe}.exe"), &vec![0; size]);
        }
        let game = |args: &str| InstalledGame { exe: "UnrealTournament/System/UnrealTournament.exe".into(), args: args.into() };
        assert_eq!(find_installed_game(&prefix, "Unreal Tournament"), Some(game("")));

        let target = r"C:\UNREALTOURNAMENT\System\UnrealTournament.exe";
        for (name, args) in [
            ("Unreal Tournament Safe Mode", "-safe"),
            ("Play Unreal Tournament on HEAT", "consolecommand=heat"),
            ("Play Unreal Tournament", ""),
        ] {
            add(&prefix, &format!("{PROGRAMS}/UT/{name}.lnk"), &shortcut(target, args));
        }
        assert_eq!(from_shortcuts(&prefix, "Unreal Tournament"), Some(game("")));
        std::fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn shortcut_beats_a_bigger_helper_and_keeps_its_arguments() {
        let prefix = temp_prefix("kk");
        add(&prefix, "Program Files (x86)/LEGO/CreatorKK.exe", &[0; 700]);
        add(&prefix, "Program Files (x86)/LEGO/3D Control/ss3dlego2000.exe", &[0; 800]);
        add(&prefix, "Program Files (x86)/LEGO/setup.exe", &[0; 900]);
        let find = || find_installed_game(&prefix, "LEGO Creator Knights' Kingdom").unwrap();
        assert_eq!(find().exe, "Program Files (x86)/LEGO/CreatorKK.exe");
        for (name, exe, args) in [("LEGO Creator Knights' Kingdom", "CreatorKK", "-cd"), ("Uninstall LEGO Creator Knights' Kingdom", "setup", "")] {
            let target = format!(r"C:\Program Files (x86)\LEGO\{exe}.exe");
            add(&prefix, &format!("{PROGRAMS}/{name}.lnk"), &shortcut(&target, args));
        }
        assert_eq!(find(), InstalledGame { exe: "Program Files (x86)/LEGO/CreatorKK.exe".into(), args: "-cd".into() });
        std::fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn a_fresh_prefix_has_no_game() {
        let prefix = temp_prefix("fresh");
        add(&prefix, "Program Files/Windows NT/Accessories/wordpad.exe", b"MZ");
        add(&prefix, "windows/notepad.exe", b"MZ");
        assert_eq!(find_installed_game(&prefix, "Any Game"), None);
        std::fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn damaged_shortcuts_are_ignored() {
        let whole = shortcut(r"C:\Game\Game.exe", "-x");
        assert_eq!(parse_shortcut(&whole).unwrap().args, "-x");
        for end in 0..whole.len() {
            let _ = parse_shortcut(&whole[..end]);
        }
        assert!(parse_shortcut(b"not a shortcut").is_none());
    }

    #[test]
    fn recognises_safedisc_and_the_old_media_player() {
        let prefix = temp_prefix("scan");
        add(&prefix, "a.exe", b"MZ....BoG_ *90.0&!!  Yy>....");
        add(&prefix, "b.exe", &[b"MZ".as_slice(), &MEDIA_PLAYER_CLSID].concat());
        let (a, b) = (prefix.join("drive_c/a.exe"), prefix.join("drive_c/b.exe"));
        assert!(is_safedisc(&a) && !is_safedisc(&b));
        assert!(lacks_media_player(&prefix, &b) && !lacks_media_player(&prefix, &a));
        add(&prefix, "windows/syswow64/msdxm.ocx", b"MZ");
        assert!(!lacks_media_player(&prefix, &b));
        std::fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn a_folder_window_does_not_keep_an_installer_open() {
        let list = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let services = [r"C:\windows\system32\services.exe", r"C:\windows\system32\explorer.exe /desktop"];
        let window = r"C:\windows\explorer.exe C:\users\me\Start Menu\Programs\LEGO Media";
        assert!(!only_folder_windows(&list(&services)));
        assert!(only_folder_windows(&list(&[services[0], services[1], window])));
        let second_stage = r"C:\users\me\Temp\_INS5576._MP.exe";
        assert!(!only_folder_windows(&list(&[services[0], window, second_stage])));
        // As /proc shows it when the first stage starts it by its name alone.
        assert!(!only_folder_windows(&list(&[services[0], window, "_INS5576._MP -f0x9"])));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn programs_without_exe_in_their_name_are_seen() {
        use std::os::unix::process::CommandExt;
        let prefix = temp_prefix("running");
        let start = |name: &str| Command::new("sleep").arg0(name).arg("30").env("WINEPREFIX", &prefix).spawn().unwrap();
        let mut children = [start("_INS5576._MP"), start("/usr/bin/wineserver")];
        let mut found = Vec::new();
        for _ in 0..100 {
            found = running_programs(&prefix);
            if found == ["_INS5576._MP 30"] {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        children.iter_mut().for_each(|child| {
            let _ = child.kill();
            let _ = child.wait();
        });
        assert_eq!(found, ["_INS5576._MP 30"]);
        let _ = std::fs::remove_dir_all(prefix);
    }

    #[test]
    fn floppy_drive_is_an_empty_folder() {
        let prefix = temp_prefix("floppy");
        std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        add_floppy_drive(&prefix);
        add_floppy_drive(&prefix);
        assert_eq!(std::fs::read_dir(prefix.join("dosdevices/a:")).unwrap().count(), 0);
        std::fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn superscape_games_need_what_comes_with_the_media_player() {
        let prefix = temp_prefix("superscape");
        add(&prefix, "Game/Creator.exe", b"MZ");
        let exe = prefix.join("drive_c/Game/Creator.exe");
        assert!(!uses_superscape(&exe) && !lacks_media_player(&prefix, &exe));
        add(&prefix, "Game/3D Control/ss3dlego.ocx", b"MZ");
        assert!(uses_superscape(&exe) && lacks_media_player(&prefix, &exe));
        std::fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn maps_paths_to_wine_drives() {
        let prefix = Path::new("/p");
        assert_eq!(windows_path(prefix, Path::new("/p/drive_c/A B/c.exe")), r"C:\A B\c.exe");
        assert_eq!(windows_path(prefix, Path::new("/games/c.exe")), r"Z:\games\c.exe");
    }
}
