//! Presents a disc image to Wine as a real CD drive, including the sectors that cannot be read.
//!
//! `build.rs` compiles this file on its own into a small library that Mr. Player carries inside
//! it and preloads into Wine. Copy protection such as SafeDisc looks for the errors pressed into
//! the original disc; an ISO has no way to hold them, so they come from `bad-sectors.txt`.
//! The game's own check runs unchanged and still fails without a faithful copy of the disc.
use std::ffi::{CStr, c_char, c_int, c_ulong, c_void};
use std::fs::File;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::OnceLock;

const SECTOR: usize = 2048;
const RAW_SECTOR: usize = 2352;
/// Sector 0 is two seconds into the disc.
const LEAD_IN: u32 = 150;

const EIO: c_int = 5;
const ENOTTY: c_int = 25;

const CDROMSTOP: c_ulong = 0x5307;
const CDROMSTART: c_ulong = 0x5308;
const CDROMREADTOCHDR: c_ulong = 0x5305;
const CDROMREADTOCENTRY: c_ulong = 0x5306;
const CDROMRESET: c_ulong = 0x5312;
const CDROMREADRAW: c_ulong = 0x5314;
const CDROMCLOSETRAY: c_ulong = 0x5319;
const CDROM_DRIVE_STATUS: c_ulong = 0x5326;
const CDROM_DISC_STATUS: c_ulong = 0x5327;
const CDROM_LOCKDOOR: c_ulong = 0x5329;
const SG_GET_VERSION_NUM: c_ulong = 0x2282;
const SG_IO: c_ulong = 0x2285;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn __errno_location() -> *mut c_int;
}

type Ioctl = unsafe extern "C" fn(c_int, c_ulong, *mut c_void) -> c_int;
type Pread = unsafe extern "C" fn(c_int, *mut c_void, usize, i64) -> isize;

/// The function this library stands in front of.
fn next(name: &CStr) -> *mut c_void {
    const RTLD_NEXT: *mut c_void = -1isize as *mut c_void;
    unsafe { dlsym(RTLD_NEXT, name.as_ptr()) }
}

fn next_ioctl() -> Ioctl {
    static NEXT: OnceLock<Ioctl> = OnceLock::new();
    *NEXT.get_or_init(|| unsafe { std::mem::transmute::<*mut c_void, Ioctl>(next(c"ioctl")) })
}

fn next_pread() -> Pread {
    static NEXT: OnceLock<Pread> = OnceLock::new();
    *NEXT.get_or_init(|| unsafe { std::mem::transmute::<*mut c_void, Pread>(next(c"pread")) })
}

fn fail(errno: c_int) -> c_int {
    unsafe { *__errno_location() = errno };
    -1
}

struct Disc {
    device: u64,
    inode: u64,
    sectors: u32,
    /// Sorted `first..=last` runs.
    bad: Vec<(u32, u32)>,
}

impl Disc {
    fn load() -> Option<Self> {
        let image = std::fs::metadata(std::env::var_os("MRPLAYER_CD_IMAGE")?).ok()?;
        let list = std::fs::read_to_string(std::env::var_os("MRPLAYER_CD_BAD_SECTORS")?).ok()?;
        Some(Self {
            device: image.dev(),
            inode: image.ino(),
            sectors: (image.size() / SECTOR as u64) as u32,
            bad: parse_ranges(&list),
        })
    }

    fn is_bad(&self, sector: u32) -> bool {
        let after = self.bad.partition_point(|&(first, _)| first <= sector);
        after > 0 && sector <= self.bad[after - 1].1
    }
}

fn parse_ranges(text: &str) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = text
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse);
            let first = numbers.next()?.ok()?;
            Some((first, numbers.next().and_then(Result::ok).unwrap_or(first)))
        })
        .collect();
    ranges.sort_unstable();
    ranges
}

/// The disc, if this descriptor is open on its image.
fn disc(fd: c_int) -> Option<&'static Disc> {
    static DISC: OnceLock<Option<Disc>> = OnceLock::new();
    let disc = DISC.get_or_init(Disc::load).as_ref()?;
    if fd < 0 {
        return None;
    }
    let meta = borrow(fd).metadata().ok()?;
    (meta.ino() == disc.inode && meta.dev() == disc.device).then_some(disc)
}

/// The descriptor belongs to Wine, so it must not be closed here.
fn borrow(fd: c_int) -> ManuallyDrop<File> {
    ManuallyDrop::new(unsafe { File::from_raw_fd(fd) })
}

fn msf(frame: u32) -> [u8; 3] {
    [(frame / 75 / 60) as u8, (frame / 75 % 60) as u8, (frame % 75) as u8]
}

fn from_msf(m: u8, s: u8, f: u8) -> u32 {
    ((u32::from(m) * 60 + u32::from(s)) * 75 + u32::from(f)).saturating_sub(LEAD_IN)
}

/// One sector with its sync pattern and header; `None` if the disc cannot deliver it. The error
/// correction bytes at the end stay blank.
fn raw_sector(disc: &Disc, image: &File, sector: u32) -> Option<[u8; RAW_SECTOR]> {
    if sector >= disc.sectors || disc.is_bad(sector) {
        return None;
    }
    let mut raw = [0; RAW_SECTOR];
    raw[1..11].fill(0xFF);
    for (at, value) in raw[12..15].iter_mut().zip(msf(sector + LEAD_IN)) {
        *at = value / 10 * 16 + value % 10;
    }
    raw[15] = 1;
    image.read_exact_at(&mut raw[16..16 + SECTOR], u64::from(sector) * SECTOR as u64).ok()?;
    Some(raw)
}

#[derive(Debug, PartialEq)]
enum Reply {
    Data(Vec<u8>),
    /// Sense key and additional sense code.
    Error(u8, u8, u8),
}

/// Answers a SCSI command the way a drive holding this disc would.
fn scsi(disc: &Disc, image: &File, cdb: &[u8], room: usize) -> Reply {
    const UNREADABLE: Reply = Reply::Error(3, 0x11, 5);
    let mut c = [0u8; 16];
    let n = cdb.len().min(16);
    c[..n].copy_from_slice(&cdb[..n]);
    let be32 = |at: usize| u32::from_be_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]]);
    let read = |first: u32, count: u32, part: std::ops::Range<usize>| {
        let count = count.min((room / part.len()) as u32);
        let mut out = Vec::with_capacity(count as usize * part.len());
        for index in 0..count {
            match raw_sector(disc, image, first.saturating_add(index)) {
                Some(raw) => out.extend_from_slice(&raw[part.clone()]),
                None => return UNREADABLE,
            }
        }
        Reply::Data(out)
    };
    let cooked = 16..16 + SECTOR;
    let raw_part = if c[9] & 0xF8 == 0x10 { cooked.clone() } else { 0..RAW_SECTOR };
    match c[0] {
        // Test unit ready, start/stop, lock, seek, set speed.
        0x00 | 0x1B | 0x1E | 0x2B | 0xBB => Reply::Data(Vec::new()),
        0x12 => {
            let mut id = vec![5, 0x80, 2, 2, 31, 0, 0, 0];
            id.extend_from_slice(b"MRPLAYERVIRTUAL CD-ROM  1.00");
            id.truncate(usize::from(c[4]));
            Reply::Data(id)
        }
        0x25 => {
            let mut size = (disc.sectors.saturating_sub(1)).to_be_bytes().to_vec();
            size.extend_from_slice(&(SECTOR as u32).to_be_bytes());
            Reply::Data(size)
        }
        0x08 => read(u32::from_be_bytes([0, c[1] & 31, c[2], c[3]]), u32::from(c[4]), cooked),
        0x28 => read(be32(2), u32::from(c[7]) << 8 | u32::from(c[8]), cooked),
        0xA8 => read(be32(2), be32(6), cooked),
        0xBE => read(be32(2), u32::from_be_bytes([0, c[6], c[7], c[8]]), raw_part),
        0xB9 => {
            let first = from_msf(c[3], c[4], c[5]);
            read(first, from_msf(c[6], c[7], c[8]).saturating_sub(first), raw_part)
        }
        0x43 => {
            let address = |sector: u32| {
                if c[1] & 2 != 0 {
                    let [m, s, f] = msf(sector + LEAD_IN);
                    [0, m, s, f]
                } else {
                    sector.to_be_bytes()
                }
            };
            let mut toc = vec![0, 18, 1, 1, 0, 0x14, 1, 0];
            toc.extend_from_slice(&address(0));
            toc.extend_from_slice(&[0, 0x14, 0xAA, 0]);
            toc.extend_from_slice(&address(disc.sectors));
            Reply::Data(toc)
        }
        // The current profile: CD-ROM.
        0x46 => Reply::Data(vec![0, 0, 0, 4, 0, 0, 0, 8]),
        _ => Reply::Error(5, 0x20, 0),
    }
}

/// `struct sg_io_hdr`
#[repr(C)]
struct SgIo {
    interface_id: c_int,
    direction: c_int,
    cdb_len: u8,
    sense_max: u8,
    iovec_count: u16,
    data_len: u32,
    data: *mut u8,
    cdb: *const u8,
    sense: *mut u8,
    timeout: u32,
    flags: u32,
    pack_id: c_int,
    user: *mut c_void,
    status: u8,
    masked_status: u8,
    msg_status: u8,
    sense_len: u8,
    host_status: u16,
    driver_status: u16,
    residual: c_int,
    duration: u32,
    info: u32,
}

unsafe fn sg_io(disc: &Disc, image: &File, io: &mut SgIo) {
    let cdb = unsafe { std::slice::from_raw_parts(io.cdb, usize::from(io.cdb_len)) };
    let room = io.data_len as usize;
    (io.status, io.masked_status, io.msg_status, io.sense_len) = (0, 0, 0, 0);
    (io.host_status, io.driver_status, io.duration, io.info) = (0, 0, 1, 0);
    match scsi(disc, image, cdb, room) {
        Reply::Data(data) => {
            let count = data.len().min(room);
            if !io.data.is_null() {
                unsafe { io.data.copy_from_nonoverlapping(data.as_ptr(), count) };
            }
            io.residual = (room - count) as c_int;
        }
        Reply::Error(key, code, qualifier) => {
            let sense = [0x70, 0, key, 0, 0, 0, 0, 10, 0, 0, 0, 0, code, qualifier, 0, 0, 0, 0];
            let count = sense.len().min(usize::from(io.sense_max));
            if !io.sense.is_null() {
                unsafe { io.sense.copy_from_nonoverlapping(sense.as_ptr(), count) };
            }
            (io.status, io.masked_status, io.sense_len) = (2, 1, count as u8);
            (io.driver_status, io.info, io.residual) = (8, 1, room as c_int);
        }
    }
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn ioctl(fd: c_int, request: c_ulong, arg: *mut c_void) -> c_int {
    let for_cd = matches!(request, SG_IO | SG_GET_VERSION_NUM | 0x5300..=0x53FF);
    let Some(disc) = for_cd.then(|| disc(fd)).flatten() else {
        return unsafe { next_ioctl()(fd, request, arg) };
    };
    let image = borrow(fd);
    match request {
        CDROMREADTOCHDR => unsafe { arg.cast::<[u8; 2]>().write([1, 1]) },
        SG_GET_VERSION_NUM => unsafe { arg.cast::<c_int>().write(30_536) },
        SG_IO => unsafe { sg_io(disc, &image, &mut *arg.cast::<SgIo>()) },
        CDROMREADTOCENTRY => {
            let raw = arg.cast::<u8>();
            let sector = if unsafe { *raw } == 0xAA { disc.sectors } else { 0 };
            // struct cdrom_tocentry: track, adr and control nibbles, format, address, data mode.
            unsafe {
                *raw.add(1) = 0x41;
                if *raw.add(2) == 2 {
                    raw.add(4).cast::<[u8; 3]>().write(msf(sector + LEAD_IN));
                } else {
                    raw.add(4).cast::<u32>().write_unaligned(sector);
                }
                *raw.add(8) = 1;
            }
        }
        CDROMREADRAW => {
            let [m, s, f] = unsafe { arg.cast::<[u8; 3]>().read() };
            match raw_sector(disc, &image, from_msf(m, s, f)) {
                Some(raw) => unsafe { arg.cast::<[u8; RAW_SECTOR]>().write(raw) },
                None => return fail(EIO),
            }
        }
        // Disc present; a data disc.
        CDROM_DRIVE_STATUS => return 4,
        CDROM_DISC_STATUS => return 101,
        CDROM_LOCKDOOR | CDROMCLOSETRAY | CDROMSTART | CDROMSTOP | CDROMRESET => {}
        _ => return fail(ENOTTY),
    }
    0
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn pread(fd: c_int, buffer: *mut c_void, size: usize, offset: i64) -> isize {
    let mut size = size;
    // Only whole sectors can be read from a drive, so other reads are of other files.
    if size > 0
        && size.is_multiple_of(SECTOR)
        && offset >= 0
        && (offset as usize).is_multiple_of(SECTOR)
        && let Some(disc) = disc(fd)
    {
        let first = (offset as usize / SECTOR) as u32;
        let good = (0..(size / SECTOR) as u32).take_while(|i| !disc.is_bad(first + i)).count();
        if good == 0 {
            return fail(EIO) as isize;
        }
        size = good * SECTOR;
    }
    unsafe { next_pread()(fd, buffer, size, offset) }
}

#[cfg_attr(not(test), unsafe(no_mangle))]
pub unsafe extern "C" fn pread64(fd: c_int, buffer: *mut c_void, size: usize, offset: i64) -> isize {
    unsafe { pread(fd, buffer, size, offset) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Disc, File) {
        let path = std::env::temp_dir().join(format!("mrplayer-cd-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let data: Vec<u8> = (0..40u8).flat_map(|n| [n; SECTOR]).collect();
        std::fs::write(&path, data).unwrap();
        let file = File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        (Disc { device: 0, inode: 0, sectors: 40, bad: parse_ranges("20 21\n5 5\n") }, file)
    }

    #[test]
    fn bad_sectors_fail_and_their_neighbours_do_not() {
        let (disc, image) = sample();
        let bad: Vec<u32> = (0..40).filter(|&s| disc.is_bad(s)).collect();
        assert_eq!(bad, [5, 20, 21]);
        let read10 = |first: u8, count: u8| scsi(&disc, &image, &[0x28, 0, 0, 0, 0, first, 0, 0, count, 0], 65536);
        assert_eq!(read10(3, 2), Reply::Data([[3; SECTOR], [4; SECTOR]].concat()));
        assert_eq!(read10(3, 3), Reply::Error(3, 0x11, 5));
        assert_eq!(read10(39, 2), Reply::Error(3, 0x11, 5));
    }

    #[test]
    fn raw_reads_have_a_sync_pattern_and_address() {
        let (disc, image) = sample();
        let Reply::Data(raw) = scsi(&disc, &image, &[0xBE, 0, 0, 0, 0, 16, 0, 0, 1, 0xF8, 0, 0], RAW_SECTOR) else { panic!() };
        assert_eq!(raw.len(), RAW_SECTOR);
        // Sector 16 is at 00:02:16, written in BCD.
        assert_eq!(raw[..16], [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 2, 0x16, 1]);
        assert_eq!(raw[16], 16);
        assert_eq!(scsi(&disc, &image, &[0xBE, 0, 0, 0, 0, 20, 0, 0, 1, 0xF8, 0, 0], RAW_SECTOR), Reply::Error(3, 0x11, 5));
    }
}
