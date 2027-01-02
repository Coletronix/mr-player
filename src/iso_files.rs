//! Reading disc images (ISO 9660, with Joliet's long names) without mounting them.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

const SECTOR: u64 = 2048;

pub struct Iso {
    file: File,
    size: u64,
    sectors: u64,
    pub label: String,
    joliet: bool,
    root: Entry,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    name: String,
    folder: bool,
    sector: u64,
    size: u64,
}

impl Iso {
    pub fn open(path: &Path) -> Result<Self, String> {
        let fail = |e: std::io::Error| format!("Could not read {}: {e}", path.display());
        let mut file = File::open(path).map_err(fail)?;
        let size = file.metadata().map_err(fail)?.len();
        let (mut plain, mut long) = (None, None);
        for sector in 16..32 {
            let Ok(head) = read_at(&mut file, sector * SECTOR, SECTOR as usize) else { break };
            if &head[1..6] != b"CD001" || head[0] == 255 {
                break;
            }
            match head[0] {
                1 => plain = plain.or(Some(head)),
                2 if head[88..90] == *b"%/" && matches!(head[90], b'@' | b'C' | b'E') => long = Some(head),
                _ => {}
            }
        }
        let plain = plain.ok_or_else(|| format!("{} is not a disc image Mr. Player can read.", path.display()))?;
        let label = String::from_utf8_lossy(&plain[40..72]).trim_matches(['\0', ' ']).to_owned();
        let sectors = u64::from(u32::from_le_bytes([plain[80], plain[81], plain[82], plain[83]]));
        let joliet = long.is_some();
        let root = entry(&long.unwrap_or(plain)[156..190], joliet).ok_or("The disc image has no folder list.")?;
        Ok(Self { file, size, sectors, label, joliet, root })
    }

    fn list(&mut self, folder: &Entry) -> Result<Vec<Entry>, String> {
        // No folder is anywhere near this big; a damaged image may claim otherwise.
        let size = folder.size.min(16 * 1024 * 1024) as usize;
        let data = read_at(&mut self.file, folder.sector * SECTOR, size).map_err(|_| "The disc image is damaged or incomplete.")?;
        let mut out = Vec::new();
        for sector in data.chunks(SECTOR as usize) {
            let mut at = 0;
            while let Some(len) = sector.get(at).map(|l| usize::from(*l)).filter(|l| *l > 33) {
                let Some(record) = sector.get(at..at + len) else { break };
                out.extend(entry(record, self.joliet).filter(|e| !e.name.is_empty()));
                at += len;
            }
        }
        Ok(out)
    }

    /// Whether the file is as long as the disc says it is.
    pub fn is_whole(&self) -> bool {
        self.sectors * SECTOR <= self.size
    }

    /// The contents of a small file in the top folder.
    pub fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        let root = self.root.clone();
        let found = self.list(&root).ok()?.into_iter().find(|e| !e.folder && e.name.eq_ignore_ascii_case(name))?;
        read_at(&mut self.file, found.sector * SECTOR, found.size.min(1 << 20) as usize).ok()
    }

    /// The program the disc starts by itself, or else its setup program.
    pub fn start_program(&mut self) -> Option<String> {
        let text = self.read("autorun.inf").map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
        let open = text.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            key.trim().eq_ignore_ascii_case("open").then(|| without_arguments(value).to_owned())
        });
        open.filter(|o| !o.is_empty()).or_else(|| {
            let root = self.root.clone();
            let top = self.list(&root).ok()?;
            let setup = |list: &[Entry]| {
                ["setup.exe", "install.exe"].iter().find_map(|name| {
                    list.iter().find(|e| !e.folder && e.name.eq_ignore_ascii_case(name)).map(|e| e.name.clone())
                })
            };
            setup(&top).or_else(|| {
                // These hold installers of other things.
                let other = ["directx", "redist", "support", "help", "docs", "register"];
                top.iter().filter(|e| e.folder && !other.contains(&e.name.to_lowercase().as_str())).find_map(|folder| {
                    Some(format!("{}/{}", folder.name, setup(&self.list(folder).ok()?)?))
                })
            })
        })
    }

    /// Copies everything on the disc into `dest`.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn unpack(&mut self, dest: &Path) -> Result<(), String> {
        let mut waiting = vec![(self.root.clone(), dest.to_path_buf())];
        // In a damaged image a folder can hold itself, which would fill the disk.
        let mut seen = std::collections::BTreeSet::from([self.root.sector]);
        while let Some((folder, path)) = waiting.pop() {
            std::fs::create_dir_all(&path).map_err(|e| format!("Could not create {}: {e}", path.display()))?;
            for entry in self.list(&folder)? {
                // A name from the image must not lead out of the folder.
                if !matches!(Path::new(&entry.name).components().collect::<Vec<_>>()[..], [Component::Normal(_)]) {
                    continue;
                }
                let target = path.join(&entry.name);
                if entry.folder {
                    if seen.insert(entry.sector) {
                        waiting.push((entry, target));
                    }
                    continue;
                }
                if entry.sector * SECTOR + entry.size > self.size {
                    return Err(format!("The disc image ends before {} does, so it is incomplete.", entry.name));
                }
                let mut copy = || -> std::io::Result<u64> {
                    self.file.seek(SeekFrom::Start(entry.sector * SECTOR))?;
                    std::io::copy(&mut (&self.file).take(entry.size), &mut File::create(&target)?)
                };
                copy().map_err(|e| format!("Could not copy {}: {e}", entry.name))?;
            }
        }
        Ok(())
    }
}

fn read_at(file: &mut File, at: u64, size: usize) -> std::io::Result<Vec<u8>> {
    let mut data = vec![0; size];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut data)?;
    Ok(data)
}

/// One directory record. The two that stand for the folder itself and its parent have no name.
fn entry(record: &[u8], joliet: bool) -> Option<Entry> {
    let number = |at: usize| Some(u64::from(u32::from_le_bytes(record.get(at..at + 4)?.try_into().ok()?)));
    let raw = record.get(33..33 + usize::from(*record.get(32)?))?;
    let name = if raw.len() == 1 && raw[0] < 2 {
        String::new()
    } else if joliet {
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    };
    let name = name.split(';').next().unwrap_or_default().trim_end_matches('.').to_owned();
    Some(Entry { name, folder: record.get(25)? & 2 != 0, sector: number(2)?, size: number(10)? })
}

/// The program in a command line such as `"My Setup.exe" /auto`.
fn without_arguments(line: &str) -> &str {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest);
    }
    let lower = line.to_ascii_lowercase();
    let end = lower.match_indices(".exe").map(|(at, _)| at + 4).find(|end| lower[*end..].chars().next().is_none_or(char::is_whitespace));
    &line[..end.unwrap_or(line.len())]
}

/// The disc's number, if both labels name discs of one set: `UT_GOTY_CD1` and `UT_GOTY_CD2`.
pub fn disc_of_same_set(label: &str, other: &str) -> Option<u32> {
    let split = |text: &str| {
        let text = text.trim().to_ascii_uppercase();
        let stem = text.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        Some((text[..stem].to_owned(), text[stem..].parse::<u32>().ok()?))
    };
    let ((stem, number), (other_stem, other_number)) = (split(label)?, split(other)?);
    (stem.len() > 3 && stem == other_stem && number != other_number).then_some(other_number)
}

/// Where a disc of this label gets unpacked below `root`.
#[cfg_attr(windows, allow(dead_code))]
pub fn unpack_dir(root: &Path, label: &str) -> PathBuf {
    root.join("discs").join(crate::library::slugify(label))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn record(name: &[u8], folder: bool, sector: u32, size: u32) -> Vec<u8> {
        let mut r = vec![0u8; 33];
        r[2..6].copy_from_slice(&sector.to_le_bytes());
        r[10..14].copy_from_slice(&size.to_le_bytes());
        r[25] = if folder { 2 } else { 0 };
        r[32] = name.len() as u8;
        r.extend_from_slice(name);
        if r.len() % 2 == 1 {
            r.push(0);
        }
        r[0] = r.len() as u8;
        r
    }

    /// A disc with `AUTORUN.INF`, `MAPS/A.UNR` and a file whose name tries to escape.
    pub(crate) fn sample(label: &str) -> Vec<u8> {
        let mut image = vec![0u8; 24 * 2048];
        let mut put = |sector: usize, data: &[u8]| image[sector * 2048..sector * 2048 + data.len()].copy_from_slice(data);
        let inf = b"[autorun]\r\nopen=setup.exe\r\n";
        let mut head = vec![0u8; 2048];
        head[0] = 1;
        head[1..6].copy_from_slice(b"CD001");
        head[40..72].fill(b' ');
        head[40..40 + label.len()].copy_from_slice(label.as_bytes());
        head[80..84].copy_from_slice(&24u32.to_le_bytes());
        head[156..190].copy_from_slice(&record(&[0], true, 20, 2048)[..34]);
        put(16, &head);
        put(17, b"\xffCD001");
        put(20, &[
            record(&[0], true, 20, 2048),
            record(&[1], true, 20, 2048),
            record(b"AUTORUN.INF;1", false, 22, inf.len() as u32),
            record(b"MAPS", true, 21, 2048),
            record(b"../ESCAPE.TXT;1", false, 22, 4),
        ].concat());
        put(21, &[record(&[0], true, 21, 2048), record(&[1], true, 20, 2048), record(b"A.UNR;1", false, 23, 3)].concat());
        put(22, inf);
        put(23, b"map");
        image
    }

    #[test]
    fn unpacks_a_disc() {
        let dir = std::env::temp_dir().join(format!("mr-player-iso-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.iso");
        std::fs::write(&path, sample("GAME_CD2")).unwrap();
        let mut iso = Iso::open(&path).unwrap();
        assert_eq!(iso.label, "GAME_CD2");
        assert!(iso.is_whole());
        assert_eq!(iso.start_program().as_deref(), Some("setup.exe"));
        iso.unpack(&dir.join("out")).unwrap();
        assert_eq!(std::fs::read(dir.join("out/MAPS/A.UNR")).unwrap(), b"map");
        assert!(!dir.join("ESCAPE.TXT").exists());

        // Cut off in the last file, and not a disc at all.
        std::fs::write(&path, &sample("GAME_CD2")[..23 * 2048]).unwrap();
        assert!(!Iso::open(&path).unwrap().is_whole());
        assert!(Iso::open(&path).unwrap().unpack(&dir.join("out")).unwrap_err().contains("incomplete"));
        std::fs::write(&path, b"no").unwrap();
        assert!(Iso::open(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_that_holds_itself_is_copied_once() {
        let dir = std::env::temp_dir().join(format!("mr-player-iso-loop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut image = sample("GAME");
        // MAPS leads back to the top folder.
        let at = image.windows(4).position(|name| name == b"MAPS").unwrap() - 33;
        image[at + 2] = 20;
        std::fs::write(dir.join("a.iso"), image).unwrap();
        Iso::open(&dir.join("a.iso")).unwrap().unpack(&dir.join("out")).unwrap();
        assert!(dir.join("out/AUTORUN.INF").is_file() && !dir.join("out/MAPS/MAPS").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_start_program_comes_without_its_arguments() {
        for (line, program) in [
            ("setup.exe /autorun", "setup.exe"),
            (" \"My Setup.exe\" -x", "My Setup.exe"),
            ("Start Me.EXE", "Start Me.EXE"),
            ("a.exe.d\\b.exe c.exe", "a.exe.d\\b.exe"),
            ("setup", "setup"),
        ] {
            assert_eq!(without_arguments(line), program);
        }
    }

    #[test]
    fn discs_of_a_set_share_all_but_the_number() {
        assert_eq!(disc_of_same_set("UT_GOTY_CD1", "UT_GOTY_CD2"), Some(2));
        assert_eq!(disc_of_same_set("UT_GOTY_CD1", "UT_GOTY_CD1"), None);
        assert_eq!(disc_of_same_set("LEGO Island 2", "LEGO_RACERS"), None);
        assert_eq!(disc_of_same_set("CD1", "CD2"), None);
    }
}
