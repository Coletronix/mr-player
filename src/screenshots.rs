//! Per-game screenshot capture, import, and gallery listing.
use crate::config::data_dir;
use crate::saves::now_unix;
use crate::tools::Tools;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct ScreenshotItem {
    pub path: PathBuf,
    pub modified_unix: u64,
}

pub fn screenshots_dir(slug: &str) -> PathBuf {
    data_dir().join("screenshots").join(slug)
}

pub fn list(slug: &str) -> Vec<ScreenshotItem> {
    let dir = screenshots_dir(slug);
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            continue;
        }
        let meta = entry.metadata().ok();
        let modified_unix = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(ScreenshotItem {
            path,
            modified_unix,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.modified_unix));
    out
}

/// Captures a desktop/game screenshot using an available system tool (or native .NET on Windows 11).
pub fn capture(slug: &str, tools: &Tools) -> Result<PathBuf, String> {
    let dir = screenshots_dir(slug);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create screenshots dir: {e}"))?;
    let dest = dir.join(format!("{}-{}.png", slug, now_unix()));

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = tools;
        let escaped = dest.display().to_string().replace('\'', "''");
        let script = format!(
            "Start-Sleep -Seconds 2; \
             Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \
             $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height); \
             $g = [System.Drawing.Graphics]::FromImage($bmp); \
             $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); \
             $bmp.Save('{escaped}', [System.Drawing.Imaging.ImageFormat]::Png); \
             $g.Dispose(); $bmp.Dispose()"
        );
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("could not run Windows screenshot capture: {e}"))?;
        if status.success() && dest.is_file() {
            return Ok(dest);
        }
        Err("Windows screenshot capture exited without saving a file.".into())
    }

    #[cfg(not(windows))]
    {
        let Some((name, bin)) = &tools.screenshot_tool else {
            return Err("No screenshot tool found (install grim, scrot, gnome-screenshot, spectacle, or imagemagick).".into());
        };

        let mut cmd = Command::new(bin);
        match name.as_str() {
            "grim" => {
                cmd.arg(&dest);
            }
            "scrot" => {
                cmd.args(["-d", "2"]).arg(&dest);
            }
            "gnome-screenshot" => {
                cmd.args(["-d", "2", "-f"]).arg(&dest);
            }
            "spectacle" => {
                cmd.args(["-b", "-n", "-d", "2000", "-o"]).arg(&dest);
            }
            "xfce4-screenshooter" => {
                cmd.args(["-f", "-d", "2", "-s"]).arg(&dest);
            }
            "import" => {
                cmd.args(["-window", "root"]).arg(&dest);
            }
            _ => {
                cmd.arg(&dest);
            }
        }

        let status = cmd
            .status()
            .map_err(|e| format!("could not run {name}: {e}"))?;
        if status.success() && dest.is_file() {
            Ok(dest)
        } else {
            Err(format!("{name} exited without saving a screenshot."))
        }
    }
}

/// Copies an image chosen by the user into this game's screenshot gallery.
pub fn import_file(slug: &str, src: &Path) -> Result<PathBuf, String> {
    let dir = screenshots_dir(slug);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create screenshots dir: {e}"))?;
    let ext = src
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg"))
        .unwrap_or_else(|| "png".into());
    let dest = dir.join(format!("{}-{}.{ext}", slug, now_unix()));
    std::fs::copy(src, &dest).map_err(|e| format!("copy screenshot: {e}"))?;
    Ok(dest)
}

pub fn delete(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| format!("delete screenshot: {e}"))
}
