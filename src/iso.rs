//! Pure-Rust raw ISO9660 / console disc image inspector: reads volume label, platform,
//! `autorun.inf`, installer/executable candidates, SafeDisc markers, and embedded disc icons
//! directly from a raw `.iso` file without mounting or external tools.
use crate::library::GamePlatform;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const SECTOR_2048: u64 = 2048;
const SECTOR_2352: u64 = 2352;
const MAX_READ_FILE: usize = 2 * 1024 * 1024; // 2 MB cap for reading autorun.inf / icons

/// Metadata extracted directly from a raw `.iso` (or disc image) file.
#[derive(Clone, Debug, Default)]
pub struct IsoInfo {
    pub volume_label: String,
    pub platform: GamePlatform,
    pub autorun: Option<String>,
    pub installer: Option<String>,
    pub executable: Option<String>,
    pub icon_entry: Option<String>,
    pub has_safedisc: bool,
    pub is_iso9660: bool,
}

#[derive(Clone, Copy, Debug)]
struct IsoLayout {
    sector_size: u64,
    data_offset: u64,
}

#[derive(Clone, Debug)]
struct DirEntry {
    name: String,
    lba: u32,
    size: u32,
    is_dir: bool,
}

/// Inspects a raw disc image file and returns detected platform, volume label, autorun/installer, and SafeDisc info.
pub fn inspect(path: &Path) -> IsoInfo {
    let mut info = IsoInfo::default();
    let Ok(mut file) = File::open(path) else {
        info.platform = platform_from_extension(path);
        return info;
    };

    // 1. Check GameCube / Wii header magic bytes at offset 0x18 / 0x1C.
    let mut header = [0u8; 0x40];
    if file.read_exact(&mut header).is_ok() {
        if &header[0x18..0x1C] == b"\x5D\x1C\x9E\xA3" {
            info.platform = GamePlatform::Wii;
            info.volume_label = clean_ascii(&header[0x20..0x40]);
            return info;
        }
        if &header[0x1C..0x20] == b"\xC2\x33\x9F\x3D" {
            info.platform = GamePlatform::GameCube;
            info.volume_label = clean_ascii(&header[0x20..0x40]);
            return info;
        }
        // RVZ / WIA (Dolphin compressed Wii/GC)
        if &header[0..4] == b"RVZ\x01" || &header[0..4] == b"WIA\x01" {
            info.platform = GamePlatform::GameCube;
            return info;
        }
        if &header[0..4] == b"WBFS" {
            info.platform = GamePlatform::Wii;
            return info;
        }
        if &header[0..4] == b"CISO" {
            info.platform = GamePlatform::Psp;
            return info;
        }
    }

    // 2. Try standard ISO9660 Primary Volume Descriptor (sector 16) in 2048-byte or raw 2352-byte layout.
    let Some((layout, pvd)) = read_pvd(&mut file) else {
        info.platform = platform_from_extension(path);
        return info;
    };
    info.is_iso9660 = true;

    let system_id = clean_ascii(&pvd[8..40]);
    info.volume_label = clean_ascii(&pvd[40..72]);

    let root_lba = u32::from_le_bytes([pvd[158], pvd[159], pvd[160], pvd[161]]);
    let root_size = u32::from_le_bytes([pvd[166], pvd[167], pvd[168], pvd[169]]);
    let root_entries = read_dir(&mut file, layout, root_lba, root_size);

    // Check PlayStation / PSP markers first.
    if system_id.to_ascii_uppercase().contains("PLAYSTATION")
        || root_entries.iter().any(|e| e.name.eq_ignore_ascii_case("SYSTEM.CNF"))
    {
        if let Some(cnf) = find_entry(&root_entries, "SYSTEM.CNF")
            .and_then(|e| read_file_bytes(&mut file, layout, e.lba, e.size, 4096))
        {
            let txt = String::from_utf8_lossy(&cnf).to_ascii_uppercase();
            if txt.contains("BOOT2") {
                info.platform = GamePlatform::PlayStation2;
                return info;
            }
        }
        if root_entries.iter().any(|e| e.name.eq_ignore_ascii_case("PSP_GAME") || e.name.eq_ignore_ascii_case("UMD_DATA.BIN")) {
            info.platform = GamePlatform::Psp;
            return info;
        }
        info.platform = GamePlatform::PlayStation;
        return info;
    }
    if root_entries.iter().any(|e| e.name.eq_ignore_ascii_case("PSP_GAME") || e.name.eq_ignore_ascii_case("UMD_DATA.BIN")) {
        info.platform = GamePlatform::Psp;
        return info;
    }

    // Parse AUTORUN.INF if present.
    if let Some(ar) = find_entry(&root_entries, "AUTORUN.INF")
        && let Some(bytes) = read_file_bytes(&mut file, layout, ar.lba, ar.size, 16 * 1024)
    {
        let (open, icon) = parse_autorun_inf(&String::from_utf8_lossy(&bytes));
        info.autorun = open;
        info.icon_entry = icon;
    }

    // Detect SafeDisc copy-protection files on the disc root.
    info.has_safedisc = root_entries.iter().any(|e| {
        let low = e.name.to_ascii_lowercase();
        matches!(
            low.as_str(),
            "secdrv.sys" | "clcd16.dll" | "clcd32.dll" | "clokspl.exe" | "drvmgt.dll" | "00000001.tmp"
        )
    });

    // Detect installer, direct executable, and icon candidates from root & 1-level subdirectories.
    let mut has_pe_exe = false;
    let mut has_dos_hint = false;
    let mut direct_exes: Vec<(String, u32)> = Vec::new();
    let mut fallback_ico: Option<String> = None;

    for e in &root_entries {
        if e.is_dir {
            let low = e.name.to_ascii_lowercase();
            if low == "directx" || low == "redist" {
                has_pe_exe = true;
            }
            // Scan 1 level deep for Setup.exe (e.g. LEGO Island 2/Setup.exe).
            if info.installer.is_none()
                && !matches!(low.as_str(), "directx" | "redist" | "support" | "help" | "docs" | "register")
            {
                let sub = read_dir(&mut file, layout, e.lba, e.size);
                if let Some(setup) = sub.iter().find(|s| {
                    !s.is_dir && (s.name.eq_ignore_ascii_case("setup.exe") || s.name.eq_ignore_ascii_case("install.exe"))
                }) {
                    info.installer = Some(format!("{}/{}", e.name, setup.name));
                }
            }
            continue;
        }
        let low = e.name.to_ascii_lowercase();
        if low.ends_with(".ico") && fallback_ico.is_none() {
            fallback_ico = Some(e.name.clone());
        }
        if low == "dos4gw.exe" || low == "install.bat" || low == "setup.bat" {
            has_dos_hint = true;
        }
        if low.ends_with(".exe") {
            if is_pe_executable(&mut file, layout, e.lba, e.size) {
                has_pe_exe = true;
            }
            if low == "setup.exe" || low == "install.exe" {
                info.installer = Some(e.name.clone());
            } else if !is_helper_exe(&low) {
                direct_exes.push((e.name.clone(), e.size));
            }
        }
    }

    if info.icon_entry.is_none() {
        info.icon_entry = fallback_ico;
    }

    if !direct_exes.is_empty() {
        direct_exes.sort_by_key(|(_, sz)| std::cmp::Reverse(*sz));
        info.executable = Some(direct_exes[0].0.clone());
    }

    // Decide Windows PC vs DOS PC.
    info.platform = if has_pe_exe || info.autorun.is_some() || info.has_safedisc {
        GamePlatform::WindowsPc
    } else if has_dos_hint {
        GamePlatform::DosPc
    } else {
        GamePlatform::WindowsPc
    };

    info
}

/// Extracts an icon file (`.ico` / `.png`) directly from an ISO9660 image and writes it to `dest_dir`.
/// Returns the written icon path if extraction succeeded.
pub fn extract_disc_icon(iso_path: &Path, icon_entry: Option<&str>, dest_dir: &Path) -> Option<PathBuf> {
    let icon_rel = icon_entry?;
    let clean_rel = icon_rel.split(',').next()?.trim().replace('\\', "/");
    let lower = clean_rel.to_ascii_lowercase();
    if !(lower.ends_with(".ico") || lower.ends_with(".png")) {
        return None;
    }
    let ext = if lower.ends_with(".png") { "png" } else { "ico" };
    let out_path = dest_dir.join(format!("icon.{ext}"));
    if out_path.is_file() {
        return Some(out_path);
    }

    let mut file = File::open(iso_path).ok()?;
    let (layout, pvd) = read_pvd(&mut file)?;
    let root_lba = u32::from_le_bytes([pvd[158], pvd[159], pvd[160], pvd[161]]);
    let root_size = u32::from_le_bytes([pvd[166], pvd[167], pvd[168], pvd[169]]);
    let entry = resolve_iso_path(&mut file, layout, root_lba, root_size, &clean_rel)?;
    if entry.is_dir || entry.size == 0 || (entry.size as usize) > MAX_READ_FILE {
        return None;
    }
    let bytes = read_file_bytes(&mut file, layout, entry.lba, entry.size, MAX_READ_FILE)?;
    std::fs::create_dir_all(dest_dir).ok()?;
    std::fs::write(&out_path, bytes).ok()?;
    Some(out_path)
}

/// Derives a clean, human-readable game title from a raw disc image filename or volume label.
pub fn title_from_iso(path: &Path, volume_label: &str) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cleaned = stem.replace('_', " ").trim().to_owned();
    if !cleaned.is_empty() {
        cleaned
    } else if !volume_label.trim().is_empty() {
        volume_label.replace('_', " ").trim().to_owned()
    } else {
        "Disc Image".into()
    }
}

pub fn parse_autorun_inf(text: &str) -> (Option<String>, Option<String>) {
    let mut open = None;
    let mut icon = None;
    let mut in_autorun = true;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_autorun = line[1..line.len() - 1].trim().eq_ignore_ascii_case("autorun");
            continue;
        }
        if !in_autorun {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches('"').to_owned();
            if val.is_empty() {
                continue;
            }
            match key.as_str() {
                "open" if open.is_none() => {
                    // Strip trailing CLI args if present on `open=setup.exe /autorun`
                    let exe = split_autorun_exe(&val);
                    if !exe.is_empty() {
                        open = Some(exe);
                    }
                }
                "icon" if icon.is_none() => {
                    icon = Some(val);
                }
                _ => {}
            }
        }
    }
    (open, icon)
}

fn split_autorun_exe(val: &str) -> String {
    let trimmed = val.trim().trim_matches('"');
    let low = trimmed.to_ascii_lowercase();
    for ext in [".exe", ".bat", ".com"] {
        if let Some(pos) = low.find(ext) {
            return trimmed[..pos + ext.len()].replace('\\', "/");
        }
    }
    trimmed.split_whitespace().next().unwrap_or("").replace('\\', "/")
}

fn platform_from_extension(path: &Path) -> GamePlatform {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rvz" | "gcm" => GamePlatform::GameCube,
        "wbfs" => GamePlatform::Wii,
        "cso" => GamePlatform::Psp,
        "chd" | "cue" => GamePlatform::PlayStation,
        _ => GamePlatform::WindowsPc,
    }
}

fn read_pvd(file: &mut File) -> Option<(IsoLayout, [u8; 2048])> {
    let layouts = [
        IsoLayout { sector_size: SECTOR_2048, data_offset: 0 },
        IsoLayout { sector_size: SECTOR_2352, data_offset: 16 }, // Mode 1 raw
        IsoLayout { sector_size: SECTOR_2352, data_offset: 24 }, // Mode 2 Form 1 raw
    ];
    let mut buf = [0u8; 2048];
    for layout in layouts {
        for sec in 16u64..22 {
            let offset = sec * layout.sector_size + layout.data_offset;
            if file.seek(SeekFrom::Start(offset)).is_err() || file.read_exact(&mut buf).is_err() {
                break;
            }
            if &buf[1..6] == b"CD001" {
                if buf[0] == 1 {
                    return Some((layout, buf));
                }
                if buf[0] == 255 {
                    break;
                }
            }
        }
    }
    None
}

fn read_file_bytes(
    file: &mut File,
    layout: IsoLayout,
    lba: u32,
    size: u32,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let to_read = (size as usize).min(max_bytes);
    if to_read == 0 {
        return Some(Vec::new());
    }
    if layout.sector_size == SECTOR_2048 && layout.data_offset == 0 {
        let mut out = vec![0u8; to_read];
        file.seek(SeekFrom::Start(u64::from(lba) * SECTOR_2048)).ok()?;
        file.read_exact(&mut out).ok()?;
        return Some(out);
    }
    let mut out = Vec::with_capacity(to_read);
    let mut remaining = to_read;
    let mut sec = u64::from(lba);
    let mut chunk = [0u8; 2048];
    while remaining > 0 {
        let take = remaining.min(2048);
        file.seek(SeekFrom::Start(sec * layout.sector_size + layout.data_offset)).ok()?;
        file.read_exact(&mut chunk[..take]).ok()?;
        out.extend_from_slice(&chunk[..take]);
        remaining -= take;
        sec += 1;
    }
    Some(out)
}

fn read_dir(file: &mut File, layout: IsoLayout, lba: u32, size: u32) -> Vec<DirEntry> {
    let Some(data) = read_file_bytes(file, layout, lba, size, 256 * 1024) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let rec_len = data[pos] as usize;
        if rec_len == 0 {
            // Advance to next 2048-byte sector boundary
            let next_sec = (pos / 2048 + 1) * 2048;
            if next_sec >= data.len() {
                break;
            }
            pos = next_sec;
            continue;
        }
        if pos + rec_len > data.len() || rec_len < 34 {
            break;
        }
        let rec = &data[pos..pos + rec_len];
        let entry_lba = u32::from_le_bytes([rec[2], rec[3], rec[4], rec[5]]);
        let entry_size = u32::from_le_bytes([rec[10], rec[11], rec[12], rec[13]]);
        let flags = rec[25];
        let name_len = rec[32] as usize;
        if 33 + name_len <= rec.len() && name_len > 0 {
            let raw_name = &rec[33..33 + name_len];
            // Skip "." (0x00) and ".." (0x01)
            if !(name_len == 1 && (raw_name[0] == 0 || raw_name[0] == 1)) {
                let s = String::from_utf8_lossy(raw_name);
                let clean = s.split(';').next().unwrap_or("").trim_end_matches('.').to_owned();
                if !clean.is_empty() {
                    entries.push(DirEntry {
                        name: clean,
                        lba: entry_lba,
                        size: entry_size,
                        is_dir: (flags & 0x02) != 0,
                    });
                }
            }
        }
        pos += rec_len;
    }
    entries
}

fn find_entry<'a>(entries: &'a [DirEntry], name: &str) -> Option<&'a DirEntry> {
    entries.iter().find(|e| e.name.eq_ignore_ascii_case(name))
}

fn resolve_iso_path(
    file: &mut File,
    layout: IsoLayout,
    root_lba: u32,
    root_size: u32,
    rel_path: &str,
) -> Option<DirEntry> {
    let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut cur_lba = root_lba;
    let mut cur_size = root_size;
    for (idx, part) in parts.iter().enumerate() {
        let entries = read_dir(file, layout, cur_lba, cur_size);
        let found = find_entry(&entries, part)?.clone();
        if idx + 1 == parts.len() {
            return Some(found);
        }
        if !found.is_dir {
            return None;
        }
        cur_lba = found.lba;
        cur_size = found.size;
    }
    None
}

fn is_pe_executable(file: &mut File, layout: IsoLayout, lba: u32, size: u32) -> bool {
    if size < 64 {
        return false;
    }
    let Some(head) = read_file_bytes(file, layout, lba, size, 1024) else {
        return false;
    };
    if head.len() < 64 || &head[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes([head[60], head[61], head[62], head[63]]) as usize;
    if pe_off + 4 <= head.len() {
        return &head[pe_off..pe_off + 4] == b"PE\0\0";
    }
    false
}

fn is_helper_exe(low: &str) -> bool {
    low.contains("unins")
        || low.contains("dxsetup")
        || low.contains("vcredist")
        || low.contains("isdel")
        || low.contains("clokspl")
        || low == "autorun.exe"
        || low == "browse.exe"
        || low == "startup.exe"
        || low == "ar_keyrun.exe"
}

fn clean_ascii(bytes: &[u8]) -> String {
    let s: String = bytes
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .filter(|&b| (0x20..=0x7E).contains(&b))
        .map(char::from)
        .collect();
    s.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_autorun_inf_variants() {
        let txt = "[Autorun]\r\nOPEN=setup.exe /autorun\r\nICON=help\\unreal.ico,0\r\n";
        let (open, icon) = parse_autorun_inf(txt);
        assert_eq!(open.as_deref(), Some("setup.exe"));
        assert_eq!(icon.as_deref(), Some("help\\unreal.ico,0"));
    }

    #[test]
    fn inspects_synthetic_iso9660_image() {
        // Build a minimal valid 20-sector ISO9660 image in a temp file.
        let mut img = vec![0u8; 22 * 2048];
        // Sector 16: Primary Volume Descriptor
        let pvd = &mut img[16 * 2048..17 * 2048];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 1;
        pvd[40..51].copy_from_slice(b"LEGO_RACERS");
        // Root directory record at offset 156: LBA=18, Size=2048
        pvd[156] = 34;
        pvd[158..162].copy_from_slice(&18u32.to_le_bytes());
        pvd[166..170].copy_from_slice(&2048u32.to_le_bytes());
        pvd[181] = 0x02;

        // Sector 19: AUTORUN.INF content
        let ar_bytes = b"[autorun]\r\nOPEN=AR_KeyRun.exe\r\nICON=Racers.ico\r\n";
        img[19 * 2048..19 * 2048 + ar_bytes.len()].copy_from_slice(ar_bytes);

        // Sector 18: Root directory entries
        let push_rec = |buf: &mut [u8], pos: &mut usize, name: &str, lba: u32, size: u32| {
            let name_b = name.as_bytes();
            let mut len = 33 + name_b.len();
            if len % 2 == 1 {
                len += 1;
            }
            buf[*pos] = len as u8;
            buf[*pos + 2..*pos + 6].copy_from_slice(&lba.to_le_bytes());
            buf[*pos + 10..*pos + 14].copy_from_slice(&size.to_le_bytes());
            buf[*pos + 32] = name_b.len() as u8;
            buf[*pos + 33..*pos + 33 + name_b.len()].copy_from_slice(name_b);
            *pos += len;
        };
        let dir = &mut img[18 * 2048..19 * 2048];
        let mut pos = 0usize;
        push_rec(dir, &mut pos, "AUTORUN.INF;1", 19, ar_bytes.len() as u32);
        push_rec(dir, &mut pos, "SETUP.EXE;1", 20, 4096);
        push_rec(dir, &mut pos, "SECDRV.SYS;1", 21, 1024);

        let tmp = std::env::temp_dir().join("mr_player_test_iso9660.iso");
        std::fs::write(&tmp, &img).unwrap();
        let info = inspect(&tmp);
        let _ = std::fs::remove_file(&tmp);

        assert!(info.is_iso9660);
        assert_eq!(info.volume_label, "LEGO_RACERS");
        assert_eq!(info.platform, GamePlatform::WindowsPc);
        assert_eq!(info.autorun.as_deref(), Some("AR_KeyRun.exe"));
        assert_eq!(info.installer.as_deref(), Some("SETUP.EXE"));
        assert_eq!(info.icon_entry.as_deref(), Some("Racers.ico"));
        assert!(info.has_safedisc);
    }
}
