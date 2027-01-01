//! Per-game cover art & hero banner resolution, custom imports, and dominant tint extraction.
use crate::config::data_dir;
use crate::library::GameEntry;
use crate::screenshots;
use eframe::egui::{Color32, ColorImage};
use std::path::{Path, PathBuf};

const EXTS: &[&str] = &["png", "jpg", "jpeg", "ico"];

pub fn artwork_dir(slug: &str) -> PathBuf {
    data_dir().join("artwork").join(slug)
}

fn find_custom(slug: &str, stem: &str) -> Option<PathBuf> {
    let dir = artwork_dir(slug);
    EXTS.iter().map(|ext| dir.join(format!("{stem}.{ext}"))).find(|p| p.is_file())
}

pub fn has_custom_cover(slug: &str) -> bool {
    find_custom(slug, "cover").is_some()
}

pub fn has_custom_hero(slug: &str) -> bool {
    find_custom(slug, "hero").is_some()
}

/// Resolves the best cover art path for a game: custom import first, then folder cover/poster/icon.
pub fn resolve_cover(game: &GameEntry) -> Option<PathBuf> {
    if let Some(custom) = find_custom(game.slug(), "cover") {
        return Some(custom);
    }
    for name in [
        "cover.png",
        "cover.jpg",
        "cover.jpeg",
        "poster.png",
        "poster.jpg",
        "boxart.png",
        "boxart.jpg",
        "icon.png",
        "icon.ico",
    ] {
        let p = game.dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    game.icon_path.clone()
}

/// Resolves the best hero banner path: custom hero first, then folder hero/banner, then latest screenshot.
pub fn resolve_hero(game: &GameEntry) -> Option<PathBuf> {
    if let Some(custom) = find_custom(game.slug(), "hero") {
        return Some(custom);
    }
    for name in ["hero.png", "hero.jpg", "hero.jpeg", "banner.png", "banner.jpg", "backdrop.png", "backdrop.jpg"] {
        let p = game.dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    screenshots::list(game.slug()).into_iter().next().map(|s| s.path)
}

pub fn set_cover(slug: &str, src: &Path) -> Result<PathBuf, String> {
    save_custom(slug, "cover", src)
}

pub fn set_hero(slug: &str, src: &Path) -> Result<PathBuf, String> {
    save_custom(slug, "hero", src)
}

pub fn clear_cover(slug: &str) -> Result<(), String> {
    remove_custom(slug, "cover")
}

pub fn clear_hero(slug: &str) -> Result<(), String> {
    remove_custom(slug, "hero")
}

fn save_custom(slug: &str, stem: &str, src: &Path) -> Result<PathBuf, String> {
    let dir = artwork_dir(slug);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create artwork dir: {e}"))?;
    let _ = remove_custom(slug, stem);
    let ext = src
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| EXTS.contains(&e.as_str()))
        .unwrap_or_else(|| "png".into());
    let dest = dir.join(format!("{stem}.{ext}"));
    std::fs::copy(src, &dest).map_err(|e| format!("copy artwork: {e}"))?;
    Ok(dest)
}

fn remove_custom(slug: &str, stem: &str) -> Result<(), String> {
    let dir = artwork_dir(slug);
    for ext in EXTS {
        let p = dir.join(format!("{stem}.{ext}"));
        if p.is_file() {
            std::fs::remove_file(&p).map_err(|e| format!("remove artwork: {e}"))?;
        }
    }
    Ok(())
}

/// Returns true if an image looks like a small square app/disc icon rather than full box art.
pub fn looks_like_icon(size: [usize; 2]) -> bool {
    let [w, h] = size;
    if w == 0 || h == 0 {
        return true;
    }
    let ratio = w as f32 / h as f32;
    let nearly_square = (0.85..=1.18).contains(&ratio);
    w <= 256 && h <= 256 && nearly_square
}

/// Extracts a rich, tasteful dominant accent color from a cover/hero image for atmospheric hero backdrops.
pub fn extract_accent(img: &ColorImage) -> Option<Color32> {
    let [w, h] = img.resolution();
    if w == 0 || h == 0 || img.pixels().is_empty() {
        return None;
    }
    let step_x = (w / 24).max(1);
    let step_y = (h / 24).max(1);
    let mut r_sum = 0.0f64;
    let mut g_sum = 0.0f64;
    let mut b_sum = 0.0f64;
    let mut weight_sum = 0.0f64;

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let p = img.pixels()[y * w + x];
            if p.a() >= 180 {
                let r = f64::from(p.r());
                let g = f64::from(p.g());
                let b = f64::from(p.b());
                let max = r.max(g).max(b);
                let min = r.min(g).min(b);
                let chroma = max - min;
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                if luma > 28.0 && luma < 235.0 {
                    let weight = 0.15 + (chroma / 255.0).powi(2) * 4.0;
                    r_sum += r * weight;
                    g_sum += g * weight;
                    b_sum += b * weight;
                    weight_sum += weight;
                }
            }
            x += step_x;
        }
        y += step_y;
    }

    if weight_sum <= 0.0 {
        return None;
    }
    Some(Color32::from_rgb(
        (r_sum / weight_sum).clamp(0.0, 255.0) as u8,
        (g_sum / weight_sum).clamp(0.0, 255.0) as u8,
        (b_sum / weight_sum).clamp(0.0, 255.0) as u8,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_vivid_accent_from_image() {
        let img = ColorImage::new([32, 32], vec![Color32::from_rgb(40, 120, 220); 32 * 32]);
        let accent = extract_accent(&img).expect("should find accent");
        assert!(accent.b() > 200);
        assert!(accent.r() < 60);
    }

    #[test]
    fn distinguishes_small_icons_from_posters() {
        assert!(looks_like_icon([64, 64]));
        assert!(looks_like_icon([256, 256]));
        assert!(!looks_like_icon([600, 900]));
        assert!(!looks_like_icon([512, 512]));
    }
}
