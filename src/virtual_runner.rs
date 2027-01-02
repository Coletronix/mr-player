//! Built-in Windows Virtual CD-ROM mounter & direct raw-ISO game runner.
//! Eliminates external `Play.ps1` scripts: mounts any raw `.iso` natively, tracks the entire
//! process tree (including InstallShield installers and launcher stubs) so the virtual disc never
//! dismounts prematurely, auto-discovers installed executables, and cleanly toggles dgVoodoo 2 & compat shims.
use crate::launcher::{LaunchMode, LogKind, LogLine, MagpieFallback, watch_and_trigger_magpie};
use crate::library::{player_windows_state_dir, windows_state_dir};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Everything needed to virtually mount a raw `.iso` and run/install it on Windows.
#[derive(Clone, Debug)]
pub struct VirtualIsoSpec {
    pub slug: String,
    pub title: String,
    pub iso_path: Option<PathBuf>,
    pub fallback_disc_dir: Option<PathBuf>,
    pub mode: LaunchMode,
    pub installed_exe: Option<PathBuf>,
    pub custom_exe: Option<PathBuf>,
    pub autorun: Option<String>,
    pub installer: Option<String>,
    pub executable: Option<String>,
    pub compat_layer: Option<String>,
    pub use_dgvoodoo: bool,
    pub dgvoodoo_root: Option<PathBuf>,
    pub dgvoodoo_conf: String,
    pub magpie_exe: Option<PathBuf>,
    pub extra_args: Vec<String>,
    pub extra_env: BTreeMap<String, String>,
    pub safedisc_on_disc: bool,
    pub bad_sectors: Option<PathBuf>,
}

#[derive(Debug)]
pub struct MountedIso {
    pub iso_path: PathBuf,
    pub drive_root: PathBuf,
    pub mounted_by_us: bool,
}

struct MountedIsoGuard {
    mounted: Option<MountedIso>,
    logs: Arc<Mutex<Vec<LogLine>>>,
}

impl Drop for MountedIsoGuard {
    fn drop(&mut self) {
        if let Some(m) = self.mounted.take()
            && m.mounted_by_us
        {
            push_log(
                &self.logs,
                LogKind::Info,
                format!(
                    "Ejecting virtual CD ({})…",
                    m.iso_path.file_name().unwrap_or_default().to_string_lossy()
                ),
            );
            let _ = dismount_iso(&m.iso_path);
        }
    }
}

/// Returns the mounted drive root (e.g. `D:\`) if `iso_path` is currently attached in Windows.
pub fn is_iso_mounted(iso_path: &Path) -> Option<PathBuf> {
    let escaped = ps_escape(&iso_path.display().to_string());
    let script = format!(
        "$img = Get-DiskImage -ImagePath '{escaped}' -ErrorAction SilentlyContinue; \
         if ($img -and $img.Attached) {{ \
           $v = ($img | Get-Volume -ErrorAction SilentlyContinue | Select-Object -First 1); \
           if ($v -and $v.DriveLetter) {{ Write-Output \"$($v.DriveLetter):\\\" }} \
         }}"
    );
    let out = run_hidden_ps(&script).ok()?;
    let trimmed = out.trim();
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        Some(PathBuf::from(trimmed))
    } else {
        None
    }
}

/// Mounts a raw `.iso` file as a Windows virtual CD-ROM drive and returns its drive letter root.
pub fn mount_iso(iso_path: &Path) -> Result<MountedIso, String> {
    if !iso_path.is_file() {
        return Err(format!("ISO file not found: {}", iso_path.display()));
    }

    // Touch the first 4 KB to trigger OneDrive Files-On-Demand hydration if needed.
    if let Ok(mut f) = File::open(iso_path) {
        let mut probe = [0u8; 4096];
        let _ = f.read(&mut probe);
    }

    if let Some(existing) = is_iso_mounted(iso_path) {
        return Ok(MountedIso {
            iso_path: iso_path.to_path_buf(),
            drive_root: existing,
            mounted_by_us: false,
        });
    }

    let escaped = ps_escape(&iso_path.display().to_string());
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $img = Mount-DiskImage -ImagePath '{escaped}' -PassThru; \
         for ($i = 0; $i -lt 32; $i++) {{ \
           $v = (Get-DiskImage -ImagePath '{escaped}' | Get-Volume -ErrorAction SilentlyContinue | Select-Object -First 1); \
           if ($v -and $v.DriveLetter) {{ Write-Output \"$($v.DriveLetter):\\\"; exit 0 }} \
           Start-Sleep -Milliseconds 250 \
         }} \
         throw 'Virtual drive letter did not appear after mounting ISO.'"
    );
    let out = run_hidden_ps(&script).map_err(|e| {
        if iso_path.to_string_lossy().to_ascii_lowercase().contains("onedrive") {
            format!(
                "Could not mount ISO ({e}). Tip: if this ISO is in OneDrive, right-click it in Explorer and choose \"Always keep on this device\"."
            )
        } else {
            format!("Could not mount ISO: {e}")
        }
    })?;
    let trimmed = out
        .lines()
        .map(str::trim)
        .find(|l| l.len() >= 2 && l.as_bytes()[1] == b':')
        .ok_or_else(|| "Windows mounted the ISO but returned no drive letter.".to_owned())?;
    Ok(MountedIso {
        iso_path: iso_path.to_path_buf(),
        drive_root: PathBuf::from(trimmed),
        mounted_by_us: true,
    })
}

/// Dismounts a previously mounted `.iso` file from Windows.
pub fn dismount_iso(iso_path: &Path) -> Result<(), String> {
    let escaped = ps_escape(&iso_path.display().to_string());
    let script = format!("Dismount-DiskImage -ImagePath '{escaped}' -ErrorAction SilentlyContinue | Out-Null");
    let _ = run_hidden_ps(&script)?;
    Ok(())
}

/// Executes a full virtual-CD launch or installation session natively in Rust.
pub fn execute_session(
    spec: &VirtualIsoSpec,
    logs: &Arc<Mutex<Vec<LogLine>>>,
    finished: &Arc<AtomicBool>,
    cancelled: &Arc<AtomicBool>,
    child_slot: &Arc<Mutex<Option<Child>>>,
    ctx: &eframe::egui::Context,
) -> Option<i32> {
    if spec.mode == LaunchMode::ResetPrefix {
        for dir in [player_windows_state_dir(&spec.slug), windows_state_dir(&spec.slug)] {
            let rec = dir.join("launch.txt");
            if rec.is_file() {
                let _ = std::fs::remove_file(&rec);
            }
        }
        push_log(logs, LogKind::Info, "Cleared saved executable record — running fresh install from virtual CD.".into());
    }

    if spec.safedisc_on_disc && spec.custom_exe.is_none() {
        if spec.bad_sectors.is_some() {
            push_log(
                logs,
                LogKind::Info,
                "SafeDisc disc detected with bad-sectors.txt — built-in user-mode SafeDisc + virtual CD shim will run automatically.".into(),
            );
        } else {
            push_log(
                logs,
                LogKind::Info,
                "SafeDisc disc detected — built-in user-mode SafeDisc shim active (no admin needed).".into(),
            );
        }
    }

    // 1. Mount raw ISO virtually (with RAII guard ensuring clean dismount on exit/Stop).
    let mut guard = MountedIsoGuard {
        mounted: None,
        logs: Arc::clone(logs),
    };
    let disc_root: Option<PathBuf> = if let Some(iso) = &spec.iso_path {
        push_log(
            logs,
            LogKind::Info,
            format!("Mounting virtual CD: {}", iso.display()),
        );
        ctx.request_repaint();
        match mount_iso(iso) {
            Ok(mounted) => {
                let root = mounted.drive_root.clone();
                push_log(
                    logs,
                    LogKind::Info,
                    format!(
                        "Virtual CD ready at {}{}",
                        root.display(),
                        if mounted.mounted_by_us { "" } else { " (already mounted)" }
                    ),
                );
                guard.mounted = Some(mounted);
                Some(root)
            }
            Err(e) => {
                if let Some(fb) = spec.fallback_disc_dir.as_ref().filter(|p| p.is_dir()) {
                    push_log(logs, LogKind::Warn, format!("{e} — falling back to extracted disc folder {}", fb.display()));
                    Some(fb.clone())
                } else {
                    push_log(logs, LogKind::Error, e);
                    return Some(1);
                }
            }
        }
    } else {
        spec.fallback_disc_dir.clone().filter(|p| p.is_dir())
    };
    ctx.request_repaint();

    if cancelled.load(Ordering::Relaxed) {
        return None;
    }

    // 2. Autorun menu mode
    if spec.mode == LaunchMode::AutorunMenu {
        let Some(root) = &disc_root else {
            push_log(logs, LogKind::Error, "No virtual CD or disc folder available for autorun menu.".into());
            return Some(1);
        };
        let target = resolve_disc_autorun(root, spec.autorun.as_deref())
            .or_else(|| resolve_disc_installer(root, spec.installer.as_deref()));
        let Some(exe) = target else {
            push_log(logs, LogKind::Error, format!("No autorun menu found on {}.", root.display()));
            return Some(1);
        };
        return run_and_track(
            &exe,
            &[],
            spec,
            disc_root.as_deref(),
            false,
            logs,
            finished,
            cancelled,
            child_slot,
            ctx,
        );
    }

    // 3. Direct Play of custom or already-installed executable (with virtual CD mounted!)
    let existing_exe = if spec.mode == LaunchMode::Play {
        spec.custom_exe
            .as_ref()
            .filter(|p| p.is_file())
            .or_else(|| spec.installed_exe.as_ref().filter(|p| p.is_file()))
            .cloned()
    } else {
        None
    };

    if let Some(exe) = existing_exe {
        return run_and_track(
            &exe,
            &spec.extra_args,
            spec,
            disc_root.as_deref(),
            true,
            logs,
            finished,
            cancelled,
            child_slot,
            ctx,
        );
    }

    // 4. Not installed yet (or Install / ResetPrefix requested): inspect the mounted virtual CD!
    let Some(root) = &disc_root else {
        push_log(logs, LogKind::Error, "No virtual CD mounted and no installed executable found.".into());
        return Some(1);
    };

    // If mode == Play and disc has no installer, run direct disc executable straight from the virtual CD!
    let installer = resolve_disc_installer(root, spec.installer.as_deref());
    if spec.mode == LaunchMode::Play && installer.is_none() {
        let direct = resolve_disc_direct(root, spec.executable.as_deref(), spec.autorun.as_deref());
        if let Some(exe) = direct {
            push_log(logs, LogKind::Info, format!("Running directly from virtual CD: {}", exe.display()));
            return run_and_track(
                &exe,
                &spec.extra_args,
                spec,
                Some(root.as_path()),
                true,
                logs,
                finished,
                cancelled,
                child_slot,
                ctx,
            );
        }
    }

    let setup_exe = installer
        .or_else(|| resolve_disc_autorun(root, spec.autorun.as_deref()))
        .or_else(|| resolve_disc_direct(root, spec.executable.as_deref(), spec.autorun.as_deref()));
    let Some(setup_exe) = setup_exe else {
        push_log(
            logs,
            LogKind::Error,
            format!("Could not find Setup.exe or a playable .exe on {}. Set a custom executable in Configure → Art & Launch.", root.display()),
        );
        return Some(1);
    };

    // Snapshot Start Menu shortcuts & install timestamp BEFORE running installer.
    let before_links = snapshot_start_menu_links();
    let install_started = SystemTime::now();
    push_log(
        logs,
        LogKind::Info,
        format!("Starting installer from virtual CD: {}", setup_exe.display()),
    );
    ctx.request_repaint();

    let setup_code = run_and_track(
        &setup_exe,
        &[],
        spec,
        Some(root.as_path()),
        false,
        logs,
        finished,
        cancelled,
        child_slot,
        ctx,
    );

    if cancelled.load(Ordering::Relaxed) {
        return None;
    }

    // Small settle pause so installers finish writing Start Menu shortcuts.
    std::thread::sleep(Duration::from_millis(1200));

    // Discover newly installed game executable across Start Menu AND install directories!
    if let Some(found_exe) = discover_installed_exe(&spec.slug, &spec.title, &before_links, install_started) {
        let state_dir = player_windows_state_dir(&spec.slug);
        if std::fs::create_dir_all(&state_dir).is_ok() {
            let _ = std::fs::write(state_dir.join("launch.txt"), found_exe.display().to_string());
        }
        push_log(
            logs,
            LogKind::Info,
            format!("Detected installed game: {}", found_exe.display()),
        );
        ctx.request_repaint();

        // If user clicked Play (not manual Install), launch the installed game immediately while CD is mounted!
        if spec.mode == LaunchMode::Play {
            return run_and_track(
                &found_exe,
                &spec.extra_args,
                spec,
                Some(root.as_path()),
                true,
                logs,
                finished,
                cancelled,
                child_slot,
                ctx,
            );
        }
    } else {
        push_log(
            logs,
            LogKind::Warn,
            "Installer finished, but no new game executable was auto-detected. You can pick it under Configure → Art & Launch → Custom executable.".into(),
        );
    }

    setup_code
}

#[allow(clippy::too_many_arguments)]
fn run_and_track(
    exe: &Path,
    extra_args: &[String],
    spec: &VirtualIsoSpec,
    disc_root: Option<&Path>,
    is_game_play: bool,
    logs: &Arc<Mutex<Vec<LogLine>>>,
    finished: &Arc<AtomicBool>,
    cancelled: &Arc<AtomicBool>,
    child_slot: &Arc<Mutex<Option<Child>>>,
    ctx: &eframe::egui::Context,
) -> Option<i32> {
    let exe_dir = exe.parent().unwrap_or_else(|| Path::new("."));

    // Apply or clean up dgVoodoo 2 wrapper DLLs when launching the game.
    let dgvoodoo_state = if is_game_play {
        sync_compat_registry(exe, spec.compat_layer.as_deref(), logs);
        sync_dgvoodoo_for_exe(exe_dir, spec, logs)
    } else {
        DgVoodooState::Inactive
    };

    let use_safedisc_shim = is_game_play
        && (spec.safedisc_on_disc || is_safedisc_exe(exe))
        && spec.iso_path.is_some();
    let dgvoodoo_redirect = match &dgvoodoo_state {
        DgVoodooState::RedirectDir(dir) if is_pe32_exe(exe) => Some(dir.clone()),
        _ => None,
    };
    let dgvoodoo_active = matches!(dgvoodoo_state, DgVoodooState::LocalDir) || dgvoodoo_redirect.is_some();
    let use_wrapper = use_safedisc_shim || dgvoodoo_redirect.is_some();

    let mut cmd = if use_wrapper {
        match ensure_safedisc_shim_files() {
            Ok((runner_exe, shim_dll)) => {
                let reason = match (use_safedisc_shim, dgvoodoo_redirect.is_some()) {
                    (true, true) => "SafeDisc + Virtual CD + user-mode dgVoodoo 2 shim (no admin required)",
                    (true, false) => "SafeDisc + Virtual CD shim (no admin required)",
                    (false, true) => "user-mode dgVoodoo 2 shim for read-only game folder (no admin required)",
                    (false, false) => unreachable!(),
                };
                push_log(
                    logs,
                    LogKind::Info,
                    format!("Launching {} via built-in {reason}", exe.display()),
                );
                let mut c = Command::new(&runner_exe);
                c.arg(&shim_dll).arg(exe).args(extra_args);
                if use_safedisc_shim {
                    if let Some(iso) = &spec.iso_path {
                        c.env("MRPLAYER_CD_IMAGE", iso);
                    }
                    if let Some(bad) = &spec.bad_sectors {
                        c.env("MRPLAYER_CD_BAD_SECTORS", bad);
                    }
                    if let Some(root) = disc_root {
                        let s = root.to_string_lossy();
                        if let Some(ch) = s.chars().next() {
                            c.env("MRPLAYER_CD_DRIVE", format!("{ch}:"));
                        }
                    }
                }
                if let Some(dgv_dir) = &dgvoodoo_redirect {
                    c.env("MRPLAYER_DGVOODOO_DIR", dgv_dir);
                }
                c
            }
            Err(e) => {
                push_log(logs, LogKind::Warn, format!("Compatibility shim unavailable ({e}); launching directly."));
                let mut c = Command::new(exe);
                c.args(extra_args);
                c
            }
        }
    } else {
        push_log(logs, LogKind::Info, format!("Launching {}", exe.display()));
        let mut c = Command::new(exe);
        c.args(extra_args);
        c
    };
    ctx.request_repaint();

    cmd.current_dir(exe_dir).stdin(Stdio::null());
    for (k, v) in &spec.extra_env {
        cmd.env(k, v);
    }
    if is_game_play && let Some(layer) = &spec.compat_layer {
        cmd.env("__COMPAT_LAYER", layer);
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            // Error 740 = ERROR_ELEVATION_REQUIRED (many classic installers request UAC admin elevation!)
            if e.raw_os_error() == Some(740) {
                push_log(
                    logs,
                    LogKind::Info,
                    "Executable requires administrator elevation (UAC) — launching via ShellExecute…".into(),
                );
                return run_elevated_and_track(exe, extra_args, exe_dir, disc_root, logs, cancelled, ctx);
            }
            push_log(logs, LogKind::Error, format!("Could not launch {}: {e}", exe.display()));
            return Some(1);
        }
    };

    let root_pid = child.id();
    if let Ok(mut g) = child_slot.lock() {
        *g = Some(child);
    }

    // Arm Magpie fullscreen fallback if requested for gameplay (skip when dgVoodoo 2 already handles fullscreen scaling).
    if is_game_play
        && !dgvoodoo_active
        && let Some(magpie_exe) = &spec.magpie_exe
        && let Some(leaf) = exe.file_name().map(|n| n.to_string_lossy().into_owned())
    {
        let fallback = MagpieFallback {
            magpie_exe: magpie_exe.clone(),
            target_exe_name: leaf,
        };
        let finished_m = Arc::clone(finished);
        let logs_m = Arc::clone(logs);
        std::thread::spawn(move || {
            watch_and_trigger_magpie(&fallback, &finished_m, &logs_m);
        });
    }

    wait_for_process_tree(
        root_pid,
        exe_dir,
        disc_root,
        is_game_play,
        child_slot,
        cancelled,
        logs,
    )
}

/// Runs an installer/exe that requires UAC elevation via PowerShell `Start-Process -Verb RunAs`
/// and tracks any spawned processes from the same directory or virtual CD.
fn run_elevated_and_track(
    exe: &Path,
    extra_args: &[String],
    exe_dir: &Path,
    disc_root: Option<&Path>,
    logs: &Arc<Mutex<Vec<LogLine>>>,
    cancelled: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
) -> Option<i32> {
    let exe_esc = ps_escape(&exe.display().to_string());
    let wd_esc = ps_escape(&exe_dir.display().to_string());
    let args_part = if extra_args.is_empty() {
        String::new()
    } else {
        let joined = extra_args
            .iter()
            .map(|a| format!("'{}'", ps_escape(a)))
            .collect::<Vec<_>>()
            .join(", ");
        format!(" -ArgumentList @({joined})")
    };
    let script = format!(
        "$p = Start-Process -FilePath '{exe_esc}' -WorkingDirectory '{wd_esc}'{args_part} -Verb RunAs -PassThru; \
         if ($p) {{ Write-Output $p.Id; $p.WaitForExit(); exit $p.ExitCode }}"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match cmd.spawn() {
        Ok(mut p) => {
            loop {
                if cancelled.load(Ordering::Relaxed) {
                    let _ = p.kill();
                    return None;
                }
                if let Ok(Some(st)) = p.try_wait() {
                    // Wait briefly for any InstallShield child still running off the virtual CD.
                    if let Some(root) = disc_root {
                        wait_while_dir_active(root, cancelled);
                    }
                    ctx.request_repaint();
                    return st.code();
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        Err(e) => {
            push_log(logs, LogKind::Error, format!("Elevated launch failed: {e}"));
            Some(1)
        }
    }
}

/// Waits for `root_pid`, all of its descendant processes, and any process running from `exe_dir`
/// or `disc_root` (catching InstallShield / autorun stub handoffs so the virtual CD never unmounts early!).
fn wait_for_process_tree(
    root_pid: u32,
    exe_dir: &Path,
    disc_root: Option<&Path>,
    is_game_play: bool,
    child_slot: &Arc<Mutex<Option<Child>>>,
    cancelled: &Arc<AtomicBool>,
    logs: &Arc<Mutex<Vec<LogLine>>>,
) -> Option<i32> {
    let mut tracked_pids: HashSet<u32> = HashSet::new();
    tracked_pids.insert(root_pid);
    let mut root_exit: Option<i32> = None;
    let mut empty_ticks = 0u32;

    let watch_exe_dir = exe_dir.to_string_lossy().to_ascii_lowercase();
    let watch_disc = disc_root.map(|d| d.to_string_lossy().to_ascii_lowercase());

    loop {
        if cancelled.load(Ordering::Relaxed) {
            // Kill every tracked descendant as well as the root child.
            if let Ok(mut g) = child_slot.lock()
                && let Some(c) = g.as_mut()
            {
                let _ = c.kill();
            }
            for &pid in &tracked_pids {
                terminate_pid(pid);
            }
            return None;
        }

        // Poll primary child handle so we reap its exit code cleanly.
        if root_exit.is_none()
            && let Ok(mut g) = child_slot.lock()
            && let Some(c) = g.as_mut()
            && let Ok(Some(st)) = c.try_wait()
        {
            root_exit = st.code();
        }

        let procs = snapshot_processes();
        let live_pids: HashSet<u32> = procs.iter().map(|p| p.pid).collect();

        // Add any child of a tracked PID, plus any process executing out of the virtual CD or game dir.
        let self_pid = std::process::id();
        let mut added = true;
        while added {
            added = false;
            for p in &procs {
                if p.pid == self_pid || tracked_pids.contains(&p.pid) {
                    continue;
                }
                let is_descendant = tracked_pids.contains(&p.parent_pid);
                let in_watch_dir = p.image_path.as_ref().is_some_and(|img| {
                    let low = img.to_ascii_lowercase();
                    let matches_disc = watch_disc.as_ref().is_some_and(|d| low.starts_with(d));
                    let matches_game = is_game_play
                        && watch_exe_dir.len() > 4
                        && low.starts_with(&watch_exe_dir);
                    matches_disc || matches_game
                });
                let is_installshield = !is_game_play
                    && p.name_lower.starts_with("_ins")
                    || (!is_game_play && matches!(p.name_lower.as_str(), "ikernel.exe" | "isbe64.exe" | "setup.exe" | "_isdel.exe"));
                if is_descendant || in_watch_dir || (is_installshield && root_exit.is_some() && empty_ticks < 8) {
                    tracked_pids.insert(p.pid);
                    added = true;
                    push_log(
                        logs,
                        LogKind::Info,
                        format!("Tracking handoff process: {} (PID {})", p.name, p.pid),
                    );
                }
            }
        }

        tracked_pids.retain(|pid| live_pids.contains(pid));

        if tracked_pids.is_empty() && root_exit.is_some() {
            empty_ticks += 1;
            // 1.5s settle window catches launcher stubs handing off to a new process.
            if empty_ticks >= 6 {
                return root_exit;
            }
        } else {
            empty_ticks = 0;
        }

        std::thread::sleep(Duration::from_millis(250));
    }
}

fn wait_while_dir_active(dir: &Path, cancelled: &Arc<AtomicBool>) {
    let prefix = dir.to_string_lossy().to_ascii_lowercase();
    for _ in 0..2400 {
        if cancelled.load(Ordering::Relaxed) {
            return;
        }
        let active = snapshot_processes().iter().any(|p| {
            p.image_path
                .as_ref()
                .is_some_and(|img| img.to_ascii_lowercase().starts_with(&prefix))
        });
        if !active {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

enum DgVoodooState {
    Inactive,
    LocalDir,
    RedirectDir(PathBuf),
}

/// Applies or cleanly removes Mr. Player's dgVoodoo 2 DLLs so toggling dgVoodoo OFF actually clears stale DLLs!
/// When the game is installed in a read-only folder (like `Program Files (x86)`), stages dgVoodoo 2 in a
/// per-game user-writable folder so our 32-bit compatibility shim can redirect DirectX DLLs with no admin required.
fn sync_dgvoodoo_for_exe(exe_dir: &Path, spec: &VirtualIsoSpec, logs: &Arc<Mutex<Vec<LogLine>>>) -> DgVoodooState {
    let has_modern_native_renderer = ["OpenGLDrv.dll", "D3D11Drv.dll", "VulkanDrv.dll", "XOpenGLDrv.dll"]
        .iter()
        .any(|f| exe_dir.join(f).is_file());
    if has_modern_native_renderer {
        return DgVoodooState::Inactive;
    }

    let state_dir = player_windows_state_dir(&spec.slug);
    let backup_dir = state_dir.join("dgvoodoo-disabled");
    let dgv_dlls = ["DDraw.dll", "D3DImm.dll", "D3D8.dll", "D3D9.dll"];
    let dgv_files = ["DDraw.dll", "D3DImm.dll", "D3D8.dll", "D3D9.dll", "dgVoodoo.conf"];

    if spec.use_dgvoodoo {
        // Restore previously stashed DLLs if present, or copy fresh from dgVoodoo2 root.
        let has_local = ["DDraw.dll", "D3D8.dll", "D3D9.dll"]
            .iter()
            .any(|f| exe_dir.join(f).is_file());
        if !has_local {
            if backup_dir.is_dir() {
                for f in dgv_files {
                    let src = backup_dir.join(f);
                    let dst = exe_dir.join(f);
                    if src.is_file() && !dst.exists() {
                        let _ = move_file_replace(&src, &dst);
                    }
                }
            } else if let Some(root) = &spec.dgvoodoo_root {
                let x86 = root.join("MS").join("x86");
                if x86.is_dir() {
                    for dll in dgv_dlls {
                        let src = x86.join(dll);
                        let dst = exe_dir.join(dll);
                        if src.is_file() && !dst.exists() {
                            let _ = std::fs::copy(&src, &dst);
                        }
                    }
                }
            }
        }
        let has_now = ["DDraw.dll", "D3D8.dll", "D3D9.dll"]
            .iter()
            .any(|f| exe_dir.join(f).is_file());
        if has_now {
            if let Err(e) = std::fs::write(exe_dir.join("dgVoodoo.conf"), &spec.dgvoodoo_conf) {
                push_log(logs, LogKind::Warn, format!("Could not write dgVoodoo.conf: {e}"));
            } else {
                push_log(logs, LogKind::Info, "dgVoodoo 2 wrapper active for this session.".into());
            }
            return DgVoodooState::LocalDir;
        }

        // Read-only install dir (e.g. Program Files (x86)): stage dgVoodoo 2 in user AppData and redirect!
        if let Some(root) = &spec.dgvoodoo_root {
            let x86 = root.join("MS").join("x86");
            if x86.is_dir() {
                let stage = state_dir.join("dgvoodoo");
                if std::fs::create_dir_all(&stage).is_ok() {
                    let mut staged = 0usize;
                    for dll in dgv_dlls {
                        let src = x86.join(dll);
                        let dst = stage.join(dll);
                        if src.is_file() {
                            let same = dst.is_file()
                                && src.metadata().ok().map(|m| m.len()) == dst.metadata().ok().map(|m| m.len());
                            if same || std::fs::copy(&src, &dst).is_ok() {
                                staged += 1;
                            }
                        }
                    }
                    if staged > 0 && std::fs::write(stage.join("dgVoodoo.conf"), &spec.dgvoodoo_conf).is_ok() {
                        push_log(
                            logs,
                            LogKind::Info,
                            "Game folder is read-only — dgVoodoo 2 staged in user-mode redirect folder (no admin required).".into(),
                        );
                        return DgVoodooState::RedirectDir(stage);
                    }
                }
            }
        }
        DgVoodooState::Inactive
    } else {
        // Only remove DLLs if dgVoodoo.conf was written by Mr. Player!
        let conf_path = exe_dir.join("dgVoodoo.conf");
        let managed = std::fs::read_to_string(&conf_path)
            .map(|t| t.starts_with("; Generated by Mr. Player"))
            .unwrap_or(false);
        if managed {
            let _ = std::fs::create_dir_all(&backup_dir);
            let mut moved = 0usize;
            for f in dgv_files {
                let src = exe_dir.join(f);
                if src.is_file() {
                    let dst = backup_dir.join(f);
                    if move_file_replace(&src, &dst).is_ok() {
                        moved += 1;
                    }
                }
            }
            if moved > 0 {
                push_log(
                    logs,
                    LogKind::Info,
                    format!("dgVoodoo 2 is off — moved {moved} previously injected wrapper file(s) out of the game folder."),
                );
            }
        }
        DgVoodooState::Inactive
    }
}

/// Returns true if `path` is a 32-bit x86 (i386) PE executable.
fn is_pe32_exe(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut dos = [0u8; 64];
    if f.read_exact(&mut dos).is_err() || &dos[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if f.seek(SeekFrom::Start(pe_off)).is_err() {
        return false;
    }
    let mut hdr = [0u8; 6];
    if f.read_exact(&mut hdr).is_err() || &hdr[0..4] != b"PE\0\0" {
        return false;
    }
    u16::from_le_bytes([hdr[4], hdr[5]]) == 0x014C
}

fn ensure_safedisc_shim_files() -> Result<(PathBuf, PathBuf), String> {
    const SHIM_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mrplayer_cd32.dll"));
    const RUNNER_EXE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mrplayer_cd32_run.exe"));
    let dir = crate::config::data_dir().join("runtime").join("safedisc");
    std::fs::create_dir_all(&dir).map_err(|e| format!("create safedisc dir: {e}"))?;
    let dll_path = dir.join("mrplayer_cd32.dll");
    let run_path = dir.join("mrplayer_cd32_run.exe");
    write_embedded_if_changed(&dll_path, SHIM_DLL)?;
    write_embedded_if_changed(&run_path, RUNNER_EXE)?;
    Ok((run_path, dll_path))
}

fn write_embedded_if_changed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|existing| existing == bytes) {
        return Ok(());
    }
    let tmp = path.with_extension("new");
    std::fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    move_file_replace(&tmp, path).map_err(|e| format!("install {}: {e}", path.display()))
}

fn is_safedisc_exe(path: &Path) -> bool {
    const SIG: &[u8] = b"BoG_ *90.0&!!  Yy>";
    if path.metadata().map_or(true, |m| m.len() > 64 * 1024 * 1024) {
        return false;
    }
    std::fs::read(path).is_ok_and(|d| d.windows(SIG.len()).any(|w| w == SIG))
}

fn move_file_replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.exists() {
        let _ = std::fs::remove_file(dst);
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(src, dst)?;
            std::fs::remove_file(src)
        }
    }
}

/// Applies an explicit Windows AppCompatFlags shim or clears any stale `WIN98` shim left by old Play.ps1 scripts.
fn sync_compat_registry(exe: &Path, layer: Option<&str>, logs: &Arc<Mutex<Vec<LogLine>>>) {
    let key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
    let exe_str = exe.display().to_string();
    if let Some(layer) = layer.filter(|l| !l.trim().is_empty()) {
        let _ = Command::new("reg.exe")
            .args(["add", key, "/v", &exe_str, "/t", "REG_SZ", "/d", &format!("~ {layer}"), "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    } else {
        // Clear any leftover shim (like old WIN98 from legacy Play.ps1) so Windows 11 runs cleanly.
        let out = Command::new("reg.exe")
            .args(["delete", key, "/v", &exe_str, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if out.is_ok_and(|o| o.status.success()) {
            push_log(logs, LogKind::Info, "Cleared stale Windows compatibility shim for this executable.".into());
        }
    }
}

fn resolve_disc_autorun(disc_root: &Path, hint: Option<&str>) -> Option<PathBuf> {
    // Check live autorun.inf on the mounted virtual CD first.
    for name in ["autorun.inf", "AUTORUN.INF", "Autorun.inf"] {
        let p = disc_root.join(name);
        if p.is_file()
            && let Ok(txt) = std::fs::read_to_string(&p)
        {
            let (open, _) = crate::iso::parse_autorun_inf(&txt);
            if let Some(rel) = open
                && let Some(found) = resolve_ci_path(disc_root, &rel)
            {
                return Some(found);
            }
        }
    }
    hint.and_then(|h| resolve_ci_path(disc_root, h))
}

fn resolve_disc_installer(disc_root: &Path, hint: Option<&str>) -> Option<PathBuf> {
    if let Some(h) = hint
        && let Some(found) = resolve_ci_path(disc_root, h)
    {
        return Some(found);
    }
    for name in ["Setup.exe", "SETUP.EXE", "Install.exe", "INSTALL.EXE"] {
        let p = disc_root.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    // Check 1 level deep (e.g. D:\LEGO Island 2\Setup.exe)
    let Ok(entries) = std::fs::read_dir(disc_root) else { return None };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let low = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if matches!(low.as_str(), "directx" | "redist" | "support" | "help" | "register") {
            continue;
        }
        for name in ["Setup.exe", "Install.exe"] {
            let cand = p.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn resolve_disc_direct(disc_root: &Path, hint_exe: Option<&str>, hint_autorun: Option<&str>) -> Option<PathBuf> {
    if let Some(h) = hint_exe
        && let Some(found) = resolve_ci_path(disc_root, h)
    {
        return Some(found);
    }
    if let Some(h) = hint_autorun
        && let Some(found) = resolve_ci_path(disc_root, h)
    {
        return Some(found);
    }
    let Ok(entries) = std::fs::read_dir(disc_root) else { return None };
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let low = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !low.ends_with(".exe") || is_ignored_exe(&low) {
            continue;
        }
        let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if best.as_ref().is_none_or(|(bs, _)| sz > *bs) {
            best = Some((sz, p));
        }
    }
    best.map(|(_, p)| p)
}

fn resolve_ci_path(root: &Path, rel: &str) -> Option<PathBuf> {
    let direct = root.join(rel.replace('/', "\\"));
    if direct.is_file() {
        return Some(direct);
    }
    let mut cur = root.to_path_buf();
    for part in rel.replace('\\', "/").split('/').filter(|s| !s.is_empty()) {
        let Ok(entries) = std::fs::read_dir(&cur) else { return None };
        let matched = entries
            .flatten()
            .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part))?;
        cur = matched.path();
    }
    cur.is_file().then_some(cur)
}

fn snapshot_start_menu_links() -> HashMap<String, String> {
    let script = r#"
$roots = @("$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:APPDATA\Microsoft\Windows\Start Menu\Programs") | Where-Object { Test-Path $_ }
$sh = New-Object -ComObject WScript.Shell
foreach ($r in $roots) {
  Get-ChildItem -Path $r -Recurse -Filter '*.lnk' -ErrorAction SilentlyContinue | ForEach-Object {
    try {
      $t = $sh.CreateShortcut($_.FullName).TargetPath
      if ($t -and $t.ToLower().EndsWith('.exe') -and (Test-Path $t)) {
        Write-Output "$($_.FullName)|$t"
      }
    } catch {}
  }
}
"#;
    let mut map = HashMap::new();
    if let Ok(out) = run_hidden_ps(script) {
        for line in out.lines() {
            if let Some((lnk, target)) = line.split_once('|') {
                map.insert(lnk.trim().to_owned(), target.trim().to_owned());
            }
        }
    }
    map
}

fn discover_installed_exe(
    slug: &str,
    title: &str,
    before_links: &HashMap<String, String>,
    since: SystemTime,
) -> Option<PathBuf> {
    // 1. Check new Start Menu shortcuts first.
    let after = snapshot_start_menu_links();
    let mut candidates: Vec<PathBuf> = Vec::new();
    for (lnk, target) in after {
        if !before_links.contains_key(&lnk) {
            let p = PathBuf::from(&target);
            let low = p
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if p.is_file() && !is_ignored_exe(&low) {
                candidates.push(p);
            }
        }
    }
    if !candidates.is_empty() {
        return pick_best_exe(candidates, title);
    }

    // 2. Scan recently modified executables in common install roots!
    let mut scan_roots = vec![
        player_windows_state_dir(slug),
        windows_state_dir(slug),
        PathBuf::from(r"C:\Games"),
    ];
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(v) = std::env::var_os(var) {
            scan_roots.push(PathBuf::from(v));
        }
    }
    let cutoff = since.checked_sub(Duration::from_secs(5)).unwrap_or(since);
    let mut recent = Vec::new();
    for root in scan_roots {
        if root.is_dir() {
            collect_recent_exes(&root, cutoff, 0, &mut recent);
        }
    }
    pick_best_exe(recent, title)
}

fn collect_recent_exes(dir: &Path, cutoff: SystemTime, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            let low = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if depth == 0
                && matches!(
                    low.as_str(),
                    "windows" | "common files" | "internet explorer" | "windows defender" | "microsoft" | "installshield installation information"
                )
            {
                continue;
            }
            collect_recent_exes(&p, cutoff, depth + 1, out);
        } else if meta.is_file() {
            let low = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !low.ends_with(".exe") || is_ignored_exe(&low) {
                continue;
            }
            let fresh = meta.modified().is_ok_and(|t| t >= cutoff) || meta.created().is_ok_and(|t| t >= cutoff);
            if fresh {
                out.push(p);
            }
        }
    }
}

fn pick_best_exe(candidates: Vec<PathBuf>, title: &str) -> Option<PathBuf> {
    let words: Vec<String> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(|w| w.to_ascii_lowercase())
        .collect();
    candidates.into_iter().max_by_key(|p| {
        let path_low = p.to_string_lossy().to_ascii_lowercase();
        let word_hits = words.iter().filter(|w| path_low.contains(w.as_str())).count() as u64;
        let size = p.metadata().map(|m| m.len()).unwrap_or(0);
        (word_hits, size)
    })
}

fn is_ignored_exe(low: &str) -> bool {
    low.contains("unins")
        || low.contains("setup")
        || low.contains("install")
        || low.contains("dxsetup")
        || low.contains("vcredist")
        || low.contains("readme")
        || low.contains("register")
        || low.contains("isdel")
        || low.contains("clokspl")
        || low.contains("config")
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

fn run_hidden_ps(script: &str) -> Result<String, String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("failed to run PowerShell: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        Err(if !err.is_empty() { err } else { stdout })
    }
}

fn push_log(logs: &Arc<Mutex<Vec<LogLine>>>, kind: LogKind, text: String) {
    if let Ok(mut g) = logs.lock() {
        g.push(LogLine { kind, text, told: false });
        if g.len() > 600 {
            let drop_n = g.len() - 500;
            g.drain(0..drop_n);
        }
    }
}

struct ProcInfo {
    pid: u32,
    parent_pid: u32,
    name: String,
    name_lower: String,
    image_path: Option<String>,
}

fn snapshot_processes() -> Vec<ProcInfo> {
    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
        fn Process32FirstW(snap: isize, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snap: isize, entry: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(proc: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
        fn CloseHandle(h: isize) -> i32;
    }

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE_VALUE: isize = -1;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;

    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let end = entry
                .sz_exe_file
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.sz_exe_file.len());
            let name = String::from_utf16_lossy(&entry.sz_exe_file[..end]);
            let name_lower = name.to_ascii_lowercase();

            let hproc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32_process_id) };
            let image_path = if hproc != 0 {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                let ok = unsafe { QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &mut len) };
                unsafe { CloseHandle(hproc) };
                (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
            } else {
                None
            };

            out.push(ProcInfo {
                pid: entry.th32_process_id,
                parent_pid: entry.th32_parent_process_id,
                name,
                name_lower,
                image_path,
            });

            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snap) };
    out
}

fn terminate_pid(pid: u32) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn TerminateProcess(proc: isize, exit_code: u32) -> i32;
        fn CloseHandle(h: isize) -> i32;
    }
    const PROCESS_TERMINATE: u32 = 0x0001;
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if h != 0 {
        unsafe {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}
