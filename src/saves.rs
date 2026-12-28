//! Emulator-style save-file snapshots: capture, list, restore (with safety backup), and delete.
use crate::config::data_dir;
use crate::library::{GameEntry, GamePlatform};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub label: String,
    pub created_unix: u64,
    pub files: u64,
    pub bytes: u64,
    pub source_root: PathBuf,
    #[serde(skip)]
    pub dir: PathBuf,
}

pub fn snapshots_dir(slug: &str) -> PathBuf {
    data_dir().join("snapshots").join(slug)
}

pub fn list(slug: &str) -> Vec<Snapshot> {
    let root = snapshots_dir(slug);
    let Ok(entries) = std::fs::read_dir(&root) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let meta_path = dir.join("snapshot.json");
        if let Ok(bytes) = std::fs::read(&meta_path)
            && let Ok(mut snap) = serde_json::from_slice::<Snapshot>(&bytes) {
                snap.dir = dir;
                out.push(snap);
            }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.created_unix));
    out
}

/// Takes a labeled save snapshot for a game.
pub fn create(game: &GameEntry, label: &str) -> Result<Snapshot, String> {
    if game.demo {
        return Err("Save snapshots work on real games in your Mr. Ripper library.".into());
    }
    let now = now_unix();
    let id = format!("{now}");
    let snap_dir = snapshots_dir(game.slug()).join(&id);
    let data_dest = snap_dir.join("data");
    std::fs::create_dir_all(&data_dest).map_err(|e| format!("create snapshot dir: {e}"))?;

    let mut files = 0u64;
    let mut bytes = 0u64;
    let source_root: PathBuf;

    match game.manifest.platform {
        GamePlatform::WindowsPc | GamePlatform::Generic => {
            #[cfg(windows)]
            {
                let root = game
                    .save_root()
                    .ok_or_else(|| "Install or launch the game once first so its save folder exists.".to_owned())?;
                source_root = root.clone();
                copy_tree_filtered(&root, &root, &data_dest, is_save_data_file, &mut files, &mut bytes)?;
            }
            #[cfg(not(windows))]
            {
                let prefix = game
                    .wine_prefix
                    .clone()
                    .ok_or_else(|| "Launch the game at least once first so its Wine prefix exists.".to_owned())?;
                source_root = prefix.clone();

                // Back up HKCU registry where many classic Windows games store settings/saves.
                let user_reg = prefix.join("user.reg");
                if user_reg.is_file()
                    && let Ok(sz) = copy_file_counted(&user_reg, &data_dest.join("user.reg")) {
                        files += 1;
                        bytes += sz;
                    }
                let drive_c = prefix.join("drive_c");
                if drive_c.is_dir() {
                    copy_wine_saves(&drive_c, &drive_c, &data_dest.join("drive_c"), &mut files, &mut bytes)?;
                }
            }
        }
        GamePlatform::DosPc => {
            let dos_drive = game.dir.join("dos-drive");
            if !dos_drive.is_dir() {
                return Err("No dos-drive/ folder exists yet. Launch the DOS game once first.".into());
            }
            source_root = dos_drive.clone();
            copy_tree_filtered(&dos_drive, &dos_drive, &data_dest, |_| true, &mut files, &mut bytes)?;
        }
        _ => {
            let saves = game.dir.join("saves");
            std::fs::create_dir_all(&saves).map_err(|e| format!("create saves dir: {e}"))?;
            source_root = saves.clone();
            copy_tree_filtered(&saves, &saves, &data_dest, |_| true, &mut files, &mut bytes)?;
        }
    }

    let clean_label = if label.trim().is_empty() {
        format!("Snapshot {}", format_timestamp(now))
    } else {
        label.trim().to_owned()
    };

    let snap = Snapshot {
        id,
        label: clean_label,
        created_unix: now,
        files,
        bytes,
        source_root,
        dir: snap_dir.clone(),
    };
    let json = serde_json::to_vec_pretty(&snap).map_err(|e| format!("serialize snapshot: {e}"))?;
    std::fs::write(snap_dir.join("snapshot.json"), json).map_err(|e| format!("write snapshot.json: {e}"))?;
    Ok(snap)
}

/// Restores a snapshot back into the game's save root, taking an automatic safety backup first.
pub fn restore(game: &GameEntry, snap: &Snapshot) -> Result<(), String> {
    if game.demo {
        return Err("Cannot restore snapshots in demo mode.".into());
    }
    let data_src = snap.dir.join("data");
    if !data_src.is_dir() {
        return Err("Snapshot data folder is missing.".into());
    }

    // Automatic safety backup before overwriting current saves.
    let _ = create(game, &format!("Auto-backup before restoring \"{}\"", snap.label));

    let dest = &snap.source_root;
    std::fs::create_dir_all(dest).map_err(|e| format!("prepare restore target: {e}"))?;
    let mut files = 0u64;
    let mut bytes = 0u64;
    copy_tree_filtered(&data_src, &data_src, dest, |_| true, &mut files, &mut bytes)?;
    Ok(())
}

pub fn delete(snap: &Snapshot) -> Result<(), String> {
    if snap.dir.is_dir() {
        std::fs::remove_dir_all(&snap.dir).map_err(|e| format!("delete snapshot: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn is_save_data_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else { return false };
    if meta.len() > 8 * 1024 * 1024 {
        return false;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    !matches!(
        ext.as_str(),
        "exe" | "dll" | "cab" | "msi" | "bik" | "bk2" | "smk" | "avi" | "mpg" | "mp4" | "wav" | "mp3" | "ogg" | "iso" | "pak"
    )
}

/// Copies save files from a Wine `drive_c/` while skipping the Windows OS directory and large media/binaries.
#[cfg(not(windows))]
fn copy_wine_saves(
    root: &Path,
    cur: &Path,
    dest_root: &Path,
    files: &mut u64,
    bytes: &mut u64,
) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(cur) else { return Ok(()) };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else { continue };
        let rel_lower = rel.to_string_lossy().to_ascii_lowercase();

        if meta.is_dir() {
            // Skip Wine OS and system boilerplate folders.
            if rel_lower == "windows"
                || rel_lower.starts_with("windows/")
                || rel_lower.contains("internet explorer")
                || rel_lower.contains("windows media player")
                || rel_lower.contains("/temp")
                || rel_lower.ends_with("/temp")
            {
                continue;
            }
            copy_wine_saves(root, &path, dest_root, files, bytes)?;
        } else if meta.is_file() {
            let in_users = rel_lower.starts_with("users/") || rel_lower.starts_with("users\\");
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let is_heavy_binary = matches!(
                ext.as_str(),
                "exe" | "dll" | "cab" | "msi" | "bik" | "bk2" | "smk" | "avi" | "mpg" | "mp4" | "wav" | "mp3" | "ogg" | "iso"
            );
            let keep = if in_users {
                meta.len() <= 32 * 1024 * 1024
            } else {
                !is_heavy_binary && meta.len() <= 8 * 1024 * 1024
            };
            if keep {
                let target = dest_root.join(rel);
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(sz) = copy_file_counted(&path, &target) {
                    *files += 1;
                    *bytes += sz;
                }
            }
        }
    }
    Ok(())
}

fn copy_tree_filtered(
    root: &Path,
    cur: &Path,
    dest_root: &Path,
    pred: impl Fn(&Path) -> bool + Copy,
    files: &mut u64,
    bytes: &mut u64,
) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(cur) else { return Ok(()) };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else { continue };
        if meta.is_dir() {
            copy_tree_filtered(root, &path, dest_root, pred, files, bytes)?;
        } else if meta.is_file() && pred(&path) {
            let target = dest_root.join(rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
            }
            if let Ok(sz) = copy_file_counted(&path, &target) {
                *files += 1;
                *bytes += sz;
            }
        }
    }
    Ok(())
}

fn copy_file_counted(src: &Path, dst: &Path) -> std::io::Result<u64> {
    std::fs::copy(src, dst)
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats a Unix timestamp as a clean UTC `YYYY-MM-DD HH:MM` string without external crates.
pub fn format_timestamp(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let secs_of_day = unix % 86_400;
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}")
}

/// Howard Hinnant's civil-from-days algorithm (exact proleptic Gregorian calendar).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    (y, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_unix_epoch_and_modern_dates() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13");
    }
}
