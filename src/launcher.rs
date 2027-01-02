//! Launching games with emulator-style upscaling, shaders, overlays, and live process tracking.
use crate::config::{AspectRatio, LaunchProfile, RuntimeMode, ShaderPreset, WindowMode, data_dir};
#[cfg(target_os = "linux")]
use crate::config::{AntiAliasing, HudMode};
use crate::library::{GameEntry, GamePlatform};
use crate::tools::Tools;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum LaunchMode {
    Play,
    Install,
    AutorunMenu,
    Winecfg,
    ResetPrefix,
    /// Runs the setup of one of the game's other discs, by its place in `more_discs`.
    MoreDisc(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Stdout,
    Stderr,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub kind: LogKind,
    pub text: String,
    /// Already shown to the user outside the log.
    pub told: bool,
}

/// Shown instead of starting a SafeDisc game, which would only crash.
pub const COPY_PROTECTED: &str = "This game has SafeDisc copy protection, which looks for errors pressed into the original \
    disc. This copy does not say where they are, so the game would not start. On Linux, ripping the disc again with a \
    current Mr. Ripper fixes that. An unprotected version can be set as the custom executable under Disc & Files.";

/// A live running game session tracked by the UI.
pub struct RunningSession {
    pub slug: String,
    pub title: String,
    pub mode: LaunchMode,
    pub started: Instant,
    /// Start the game once this installer has finished.
    pub then_play: bool,
    pub logs: Arc<Mutex<Vec<LogLine>>>,
    pub finished: Arc<AtomicBool>,
    pub exit_code: Arc<Mutex<Option<i32>>>,
    cancelled: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    /// Wine and the prefix it runs in. The child is only a wrapper, so stopping it is not enough.
    #[cfg(not(windows))]
    wine: Option<(PathBuf, PathBuf)>,
}

impl RunningSession {
    pub fn was_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// What is going on, for next to the game's name.
    pub fn doing(&self) -> &'static str {
        match self.mode {
            LaunchMode::Play => "Playing",
            LaunchMode::Install | LaunchMode::ResetPrefix | LaunchMode::MoreDisc(_) => "Installing",
            LaunchMode::AutorunMenu | LaunchMode::Winecfg => "Open",
        }
    }

    pub fn is_running(&self) -> bool {
        !self.finished.load(Ordering::Relaxed)
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
        #[cfg(not(windows))]
        if let Some((wine, prefix)) = &self.wine {
            crate::wine::kill_all(wine, prefix);
        }
    }

    /// Warnings and errors of Mr. Player's own that came up since the last call, for the window.
    pub fn new_alerts(&self) -> Vec<LogLine> {
        let Ok(mut log) = self.logs.lock() else { return Vec::new() };
        log.iter_mut()
            .filter(|line| !line.told && matches!(line.kind, LogKind::Warn | LogKind::Error))
            .map(|line| {
                line.told = true;
                line.clone()
            })
            .collect()
    }

    pub fn log_snapshot(&self) -> Vec<LogLine> {
        self.logs.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

/// Prepared command specification (tested independently of spawning).
#[derive(Clone, Debug)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub notes: Vec<String>,
    #[cfg_attr(windows, allow(dead_code))]
    pub wine_reg_tweaks: Option<WineTweaks>,
    #[cfg(windows)]
    pub virtual_iso: Option<crate::virtual_runner::VirtualIsoSpec>,
    pub vbox_session: Option<VBoxSession>,
    pub box86_patch: Option<(PathBuf, PathBuf)>,
}

/// Session specification for attaching a raw `.iso` to a VirtualBox VM and running it.
#[derive(Clone, Debug)]
pub struct VBoxSession {
    pub vboxmanage: PathBuf,
    pub vm_name: String,
    pub iso_path: PathBuf,
}

#[cfg(windows)]
#[derive(Clone, Debug)]
pub struct MagpieFallback {
    pub magpie_exe: PathBuf,
    pub target_exe_name: String,
}

/// `LD_PRELOAD` with this library added to whatever the user already preloads.
#[cfg(not(windows))]
fn preload_with(library: &Path) -> String {
    match std::env::var("LD_PRELOAD") {
        Ok(others) if !others.is_empty() => format!("{}:{others}", library.display()),
        _ => library.display().to_string(),
    }
}

/// Work done in a game's Wine prefix before and after its program runs.
#[derive(Clone, Debug)]
#[cfg_attr(windows, allow(dead_code))]
pub struct WineTweaks {
    pub wine_bin: PathBuf,
    pub prefix: PathBuf,
    pub title: String,
    pub disc_dir: Option<PathBuf>,
    pub iso_path: Option<PathBuf>,
    /// Fill `disc_dir` from `iso_path` first.
    pub unpack: bool,
    /// The game checks its disc with SafeDisc, so its prefix needs the replacement driver.
    pub safedisc: bool,
    pub volume_label: String,
    /// Windows version a new prefix starts with.
    pub initial_version: String,
    pub compat_version: Option<String>,
    pub msaa_samples: Option<u32>,
    pub anisotropy: u32,
    /// The installed program about to run, checked for components Wine lacks.
    pub game_exe: Option<PathBuf>,
    /// Look for the installed game afterwards and record it.
    pub detect_after: bool,
    /// The program runs on Gamescope's private display, which goes away with it.
    pub private_display: bool,
}

/// Whether playing this game means running its disc's installer first.
pub fn needs_install(game: &GameEntry, profile: &LaunchProfile) -> bool {
    cfg!(not(windows))
        && !profile.runtime_mode.is_vm()
        && matches!(game.manifest.platform, GamePlatform::WindowsPc | GamePlatform::Generic)
        && (game.has_disc_dir || game.iso_path.is_some())
        && game.installed_exe.is_none()
        && game.manifest.installer.is_some()
        && profile.custom_exe.as_deref().is_none_or(|s| s.trim().is_empty())
}

/// Builds a launch plan for any game (raw `.iso` or Mr. Ripper bundle) + profile + detected system tools.
pub fn build_plan(
    game: &GameEntry,
    profile: &LaunchProfile,
    tools: &Tools,
    mode: LaunchMode,
) -> Result<LaunchPlan, String> {
    if game.demo {
        return Err("Demo games cannot be launched. Add a real .iso or Mr. Ripper games folder.".into());
    }
    if profile.runtime_mode.is_vm() {
        return build_vm_plan(game, profile, tools);
    }
    match game.manifest.platform {
        GamePlatform::WindowsPc | GamePlatform::Generic => build_windows_plan(game, profile, tools, mode),
        GamePlatform::DosPc => build_dos_plan(game, profile, tools),
        GamePlatform::PlayStation
        | GamePlatform::PlayStation2
        | GamePlatform::Psp
        | GamePlatform::GameCube
        | GamePlatform::Wii => build_console_plan(game, profile, tools),
    }
}

/// Builds a launch plan for running a raw `.iso` inside a Virtual Machine or Retro PC emulator
/// (VirtualBox, DOSBox-X, 86Box, or QEMU) — ideal for Win98/XP and SafeDisc-protected discs.
fn build_vm_plan(game: &GameEntry, profile: &LaunchProfile, tools: &Tools) -> Result<LaunchPlan, String> {
    let iso = game
        .iso_path
        .clone()
        .ok_or_else(|| "VM / Retro PC mode requires a raw .iso disc image.".to_owned())?;
    let mut env = BTreeMap::new();
    apply_extra_env(&profile.extra_env, &mut env);
    let mut notes = Vec::new();

    match profile.runtime_mode {
        RuntimeMode::VirtualBox => {
            let vbox = tools
                .vboxmanage
                .clone()
                .ok_or_else(|| "VirtualBox (VBoxManage) was not found. Install VirtualBox or set its path in Settings → Runtimes & Tools.".to_owned())?;
            let vm_name = profile.vm_name.trim().to_owned();
            if vm_name.is_empty() {
                return Err("Pick a VirtualBox VM name in Configure → Art & Launch first (e.g. a Windows 98 or XP VM).".into());
            }
            notes.push(format!("VirtualBox VM \"{vm_name}\" ← {}", iso.file_name().unwrap_or_default().to_string_lossy()));
            notes.push("Attaches the raw ISO to the VM's virtual optical drive and ejects it automatically on exit.".into());
            Ok(LaunchPlan {
                program: vbox.clone(),
                args: vec!["startvm".into(), vm_name.clone(), "--type".into(), "gui".into()],
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks: None,
                #[cfg(windows)]
                virtual_iso: None,
                vbox_session: Some(VBoxSession {
                    vboxmanage: vbox,
                    vm_name,
                    iso_path: iso,
                }),
                box86_patch: None,
            })
        }
        RuntimeMode::DosBoxX => {
            let bin = tools
                .dosbox_x
                .clone()
                .or_else(|| tools.dosbox.clone())
                .ok_or_else(|| "DOSBox-X was not found. Install it (`winget install joncampbell123.DOSBox-X`) or set its path in Settings → Runtimes & Tools.".to_owned())?;
            let runtime_dir = data_dir().join("runtime").join(game.slug());
            std::fs::create_dir_all(&runtime_dir).map_err(|e| format!("create runtime dir: {e}"))?;
            let conf_path = runtime_dir.join("dosbox-x.conf");
            let autoexec = if let Some(hdd) = profile.vm_image.as_ref().filter(|p| p.is_file()) {
                notes.push(format!("DOSBox-X booting retro HDD {} with raw ISO attached as D:", hdd.display()));
                format!(
                    "[autoexec]\n@echo off\nimgmount c \"{}\" -t hdd\nimgmount d \"{}\" -t iso\nboot c:\n",
                    hdd.display(),
                    iso.display()
                )
            } else {
                let dos_drive = data_dir().join("games").join(game.slug()).join("dos-drive");
                let _ = std::fs::create_dir_all(&dos_drive);
                notes.push("DOSBox-X mounting raw ISO directly as D: (add a Windows 95/98 .img/.vhd in Configure to boot Win9x)".into());
                format!(
                    "[autoexec]\n@echo off\nmount c \"{}\"\nimgmount d \"{}\" -t iso\nd:\ndir\n",
                    dos_drive.display(),
                    iso.display()
                )
            };
            let conf_text = generate_dosbox_conf(profile, false, &autoexec);
            write_if_changed(&conf_path, &conf_text).map_err(|e| format!("write dosbox-x.conf: {e}"))?;
            let mut args = vec!["-conf".into(), conf_path.display().to_string()];
            args.extend(split_args(&profile.extra_args));
            Ok(LaunchPlan {
                program: bin,
                args,
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks: None,
                #[cfg(windows)]
                virtual_iso: None,
                vbox_session: None,
                box86_patch: None,
            })
        }
        RuntimeMode::Box86 => {
            let bin = tools
                .box86
                .clone()
                .ok_or_else(|| "86Box was not found. Install it (`winget install 86Box.86Box`) or set its path in Settings → Runtimes & Tools.".to_owned())?;
            let machine = profile
                .vm_image
                .clone()
                .ok_or_else(|| "Select your 86Box machine folder or 86box.cfg in Configure → Art & Launch first.".to_owned())?;
            let machine_dir = if machine.is_file() {
                machine.parent().unwrap_or(&machine).to_path_buf()
            } else {
                machine
            };
            let cfg_file = machine_dir.join("86box.cfg");
            let mut args = vec!["-P".into(), machine_dir.display().to_string()];
            args.extend(split_args(&profile.extra_args));
            notes.push(format!("86Box machine {} ← {}", machine_dir.display(), iso.file_name().unwrap_or_default().to_string_lossy()));
            Ok(LaunchPlan {
                program: bin,
                args,
                cwd: machine_dir,
                env,
                notes,
                wine_reg_tweaks: None,
                #[cfg(windows)]
                virtual_iso: None,
                vbox_session: None,
                box86_patch: cfg_file.is_file().then_some((cfg_file, iso)),
            })
        }
        RuntimeMode::Qemu => {
            let bin = tools
                .qemu
                .clone()
                .ok_or_else(|| "QEMU was not found. Install it (`winget install SoftwareFreedomConservancy.QEMU`) or set its path in Settings → Runtimes & Tools.".to_owned())?;
            let mut args = vec!["-m".into(), "512".into(), "-cdrom".into(), iso.display().to_string()];
            if let Some(hdd) = profile.vm_image.as_ref().filter(|p| p.is_file()) {
                args.extend(["-hda".into(), hdd.display().to_string(), "-boot".into(), "c".into()]);
                notes.push(format!("QEMU booting {} with raw ISO attached as CD-ROM", hdd.display()));
            } else {
                args.extend(["-boot".into(), "d".into()]);
                notes.push("QEMU booting directly from raw ISO (attach a retro OS disk image in Configure for Win9x/XP)".into());
            }
            args.extend(split_args(&profile.extra_args));
            Ok(LaunchPlan {
                program: bin,
                args,
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks: None,
                #[cfg(windows)]
                virtual_iso: None,
                vbox_session: None,
                box86_patch: None,
            })
        }
        RuntimeMode::VirtualDrive => unreachable!(),
    }
}

fn patch_86box_cdrom(cfg: &str, iso: &Path) -> String {
    let iso_line = format!("cdrom_01_image_path = {}", iso.display().to_string().replace('\\', "/"));
    let mut replaced = false;
    let mut lines: Vec<String> = cfg
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("cdrom_01_image_path") {
                replaced = true;
                iso_line.clone()
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !replaced {
        lines.push(String::new());
        lines.push("[Storage controllers]".into());
        lines.push(iso_line);
    }
    lines.join("\n") + "\n"
}

fn build_windows_plan(
    game: &GameEntry,
    profile: &LaunchProfile,
    tools: &Tools,
    mode: LaunchMode,
) -> Result<LaunchPlan, String> {
    let mut env = BTreeMap::new();
    let mut notes = Vec::new();

    #[cfg(windows)]
    {
        // Only apply an explicit Windows version compatibility shim if the user specifically chose one.
        // Auto-forcing WIN98 from Linux/Wine game.json manifests crashes classic games in AcGenral.DLL on Windows 11.
        let mut compat_tokens: Vec<&str> = Vec::new();
        if let Some(compat) = profile.win_compat.wine_value() {
            match compat {
                "win98" => compat_tokens.push("WIN98"),
                "winxp" => compat_tokens.push("WINXPSP3"),
                "win7" => compat_tokens.push("WIN7RTM"),
                _ => {}
            }
        }
        if profile.win_high_dpi_aware {
            compat_tokens.push("HIGHDPIAWARE");
        }

        // Report dgVoodoo 2 / Magpie status cleanly in preview notes (applied inside `virtual_runner::execute_session`).
        let target_exe_path = profile
            .custom_exe
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(game.installed_exe.as_deref());
        if mode == LaunchMode::Play && profile.use_dgvoodoo {
            let target_dir = target_exe_path
                .and_then(|exe| Path::new(exe).parent())
                .filter(|d| d.is_dir());
            if let Some(exe_dir) = target_dir {
                let has_modern_native_renderer = ["OpenGLDrv.dll", "D3D11Drv.dll", "VulkanDrv.dll", "XOpenGLDrv.dll"]
                    .iter()
                    .any(|f| exe_dir.join(f).is_file());
                if has_modern_native_renderer {
                    notes.push("Native modern renderer detected (skipping dgVoodoo 2 wrapper)".into());
                } else {
                    let has_local = ["DDraw.dll", "D3D8.dll", "D3D9.dll", "dgVoodoo.conf"]
                        .iter()
                        .any(|f| exe_dir.join(f).is_file());
                    let has_global = tools
                        .dgvoodoo
                        .as_ref()
                        .is_some_and(|r| r.join("MS").join("x86").is_dir());
                    if has_local || has_global {
                        notes.push(format!(
                            "dgVoodoo 2 active: {}×{} ({}), MSAA {}, AF {}",
                            profile.output_width,
                            profile.output_height,
                            profile.window_mode.label(),
                            profile.anti_aliasing.label(),
                            profile.anisotropic.label()
                        ));
                    }
                }
            }
        }
        if mode == LaunchMode::Play && profile.window_mode != WindowMode::Windowed && tools.magpie.is_some() {
            notes.push("Magpie fullscreen fallback armed if game opens in a small window".into());
        }

        apply_extra_env(&profile.extra_env, &mut env);

        let compat_layer = (!compat_tokens.is_empty()).then(|| compat_tokens.join(" "));
        let custom_exe = profile
            .custom_exe
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        let installed_exe = game.installed_exe.as_deref().map(PathBuf::from);
        let fallback_disc_dir = game
            .has_disc_dir
            .then(|| game.dir.join(game.manifest.disc_dir.as_deref().unwrap_or("disc")));

        if game.iso_path.is_some() || fallback_disc_dir.is_some() || custom_exe.is_some() || installed_exe.is_some() {
            if let Some(iso) = &game.iso_path {
                notes.push(format!(
                    "Built-in Virtual CD-ROM runner — mounts {} natively",
                    iso.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
            if let Some(layer) = &compat_layer {
                notes.push(format!("Windows compatibility layer: {layer}"));
            }
            if !profile.use_dgvoodoo {
                notes.push("dgVoodoo 2 disabled (stale wrapper DLLs cleaned automatically if present)".into());
            }
            let display_prog = custom_exe
                .clone()
                .or_else(|| installed_exe.clone())
                .or_else(|| game.iso_path.clone())
                .unwrap_or_else(|| game.dir.clone());
            let spec = crate::virtual_runner::VirtualIsoSpec {
                slug: game.slug().to_owned(),
                title: game.title().to_owned(),
                iso_path: game.iso_path.clone(),
                fallback_disc_dir,
                mode,
                installed_exe,
                custom_exe,
                autorun: game.manifest.autorun.clone(),
                installer: game.manifest.installer.clone(),
                executable: game.manifest.executable.clone(),
                compat_layer,
                use_dgvoodoo: profile.use_dgvoodoo,
                dgvoodoo_root: tools.dgvoodoo.clone(),
                dgvoodoo_conf: generate_dgvoodoo_conf(profile),
                magpie_exe: (mode == LaunchMode::Play && profile.window_mode != WindowMode::Windowed)
                    .then(|| tools.magpie.clone())
                    .flatten(),
                extra_args: split_args(&profile.extra_args),
                extra_env: env.clone(),
                safedisc_on_disc: game.safedisc_on_disc,
                bad_sectors: game.bad_sectors.clone(),
            };
            return Ok(LaunchPlan {
                program: display_prog,
                args: split_args(&profile.extra_args),
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks: None,
                virtual_iso: Some(spec),
                vbox_session: None,
                box86_patch: None,
            });
        }
        Err("No raw .iso disc image or executable found for this game.".into())
    }

    #[cfg(not(windows))]
    {
        let wine = tools
            .wine
            .clone()
            .ok_or_else(|| format!("Windows games need Wine, which is not on this PC. To install it: {}", crate::tools::install_hint("Wine")))?;

        // Base Wine environment enhancements
        env.insert("WINE".into(), wine.display().to_string());
        if profile.esync {
            env.insert("WINEESYNC".into(), "1".into());
        }
        if profile.fsync {
            env.insert("WINEFSYNC".into(), "1".into());
        }
        if profile.wine_dri3_disable {
            env.insert("LIBGL_DRI3_DISABLE".into(), "1".into());
        }
        // Games ask for vertical sync themselves. Forcing it on also slows down what they want done
        // at once: LEGO Creator Knights' Kingdom shows its 3D view in hundreds of small pieces, each
        // of which would wait for the next refresh.
        if !profile.vsync {
            env.insert("__GL_SYNC_TO_VBLANK".into(), "0".into());
            env.insert("vblank_mode".into(), "0".into());
        }

        env.insert("WINEDLLOVERRIDES".into(), crate::wine::OVERRIDES.into());
        env.insert("WINEDEBUG".into(), "-all,err+module,err+ole,err+system".into());

        let custom = profile.custom_exe.as_deref().map(str::trim).filter(|s| !s.is_empty() && mode == LaunchMode::Play);
        if mode == LaunchMode::Play && custom.is_none() && game.copy_protected {
            return Err(COPY_PROTECTED.into());
        }

        let use_gamescope = mode == LaunchMode::Play && profile.use_gamescope && tools.gamescope.is_some();
        let prefix = game
            .wine_prefix
            .clone()
            .unwrap_or_else(|| {
                // The folder of a lone image can hold other games, which need prefixes of their own.
                if game.standalone_iso {
                    crate::wine::shared_prefix_path(game.slug())
                } else {
                    crate::wine::new_prefix_path(&game.dir, game.slug())
                }
            });
        let drive_c = prefix.join("drive_c");
        // A rip without the disc's files still has them in its image.
        let unpack = !game.has_disc_dir
            && game.iso_path.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")));
        let disc_dir = if unpack {
            Some(crate::iso_files::unpack_dir(&crate::wine::record_root(&prefix), game.slug()))
        } else {
            game.has_disc_dir.then(|| game.dir.join(game.manifest.disc_dir.as_deref().unwrap_or("disc")))
        };
        let mut tweaks = WineTweaks {
            wine_bin: wine.clone(),
            prefix: prefix.clone(),
            title: game.title().to_owned(),
            disc_dir: disc_dir.clone(),
            iso_path: game.iso_path.clone(),
            unpack,
            safedisc: false,
            volume_label: game.manifest.volume_label.clone(),
            initial_version: game.manifest.win_compat.clone(),
            compat_version: profile.win_compat.wine_value().map(str::to_owned),
            msaa_samples: profile.anti_aliasing.msaa_samples(),
            anisotropy: profile.anisotropic.level(),
            game_exe: None,
            detect_after: false,
            private_display: use_gamescope,
        };
        env.insert("WINEPREFIX".into(), prefix.display().to_string());
        notes.push(format!("Wine prefix: {}", prefix.display()));

        let mut launch_cwd = game.dir.clone();
        let mut args: Vec<String> = Vec::new();
        let installed = game.installed_exe.as_ref().filter(|exe| drive_c.join(exe).is_file());
        let program_on_disc = match mode {
            LaunchMode::AutorunMenu => game.manifest.autorun.as_ref(),
            LaunchMode::Install | LaunchMode::ResetPrefix => {
                game.manifest.installer.as_ref().or(game.manifest.autorun.as_ref()).or(game.manifest.executable.as_ref())
            }
            // A disc without an installer runs its game straight from the disc.
            LaunchMode::Play if game.manifest.installer.is_none() => game.manifest.executable.as_ref(),
            _ => None,
        };

        let exe = if mode == LaunchMode::Winecfg {
            args.push("winecfg".into());
            None
        } else if let LaunchMode::MoreDisc(index) = mode {
            let disc = game.more_discs.get(index).ok_or("That disc is no longer there. Rescan the library.")?;
            if installed.is_none() {
                return Err(format!("Install {} from its first disc before adding disc {}.", game.title(), disc.number));
            }
            let program = crate::iso_files::Iso::open(&disc.iso)?
                .start_program()
                .ok_or_else(|| format!("Disc {} has no setup program.", disc.number))?;
            let folder = crate::iso_files::unpack_dir(&crate::wine::record_root(&prefix), &disc.label);
            notes.push(format!("Disc {} in drive D: ({})", disc.number, disc.iso.display()));
            launch_cwd = folder.clone();
            tweaks.disc_dir = Some(folder);
            tweaks.iso_path = Some(disc.iso.clone());
            tweaks.volume_label = disc.label.clone();
            tweaks.unpack = true;
            tweaks.detect_after = true;
            Some(format!("D:\\{}", program.replace('/', "\\")))
        } else if let Some(custom) = custom {
            let path = Path::new(custom);
            notes.push(format!("Custom executable: {custom}"));
            if path.is_absolute() {
                if let Some(parent) = path.parent() {
                    launch_cwd = parent.to_path_buf();
                }
                tweaks.game_exe = Some(path.to_path_buf());
                Some(crate::wine::windows_path(&prefix, path))
            } else {
                Some(custom.to_owned())
            }
        } else if mode == LaunchMode::Play && let Some(rel_exe) = installed {
            let path = drive_c.join(rel_exe);
            if let Some(parent) = path.parent() {
                launch_cwd = parent.to_path_buf();
            }
            notes.push(format!("Launching installed game: {rel_exe}"));
            if let (Some(iso), Some(bad)) = (&game.iso_path, &game.bad_sectors) {
                let library = crate::wine::virtual_cd_library()?;
                notes.push("SafeDisc: the game's disc check reads the disc image as a CD drive".into());
                env.insert("LD_PRELOAD".into(), preload_with(&library));
                env.insert("MRPLAYER_CD_IMAGE".into(), iso.display().to_string());
                env.insert("MRPLAYER_CD_BAD_SECTORS".into(), bad.display().to_string());
                env.insert("SAFEDISCSHIM_LOGLEVEL".into(), "none".into());
                tweaks.safedisc = true;
                // The replacement driver stands in for the one of Windows NT and later.
                tweaks.compat_version.get_or_insert_with(|| "winxp".into());
            }
            tweaks.game_exe = Some(path.clone());
            Some(crate::wine::windows_path(&prefix, &path))
        } else if let (Some(disc), Some(rel)) = (&disc_dir, program_on_disc) {
            launch_cwd = disc.join(rel).parent().unwrap_or(disc).to_path_buf();
            tweaks.detect_after = mode != LaunchMode::Play;
            Some(format!("D:\\{}", rel.replace('/', "\\")))
        } else if mode == LaunchMode::Play && game.manifest.installer.is_some() && disc_dir.is_some() {
            return Err(format!("{} is not installed yet. Run the disc installer first.", game.title()));
        } else {
            None
        };

        let (inner_prog, mut inner_args) = if let Some(exe) = exe {
            if mode == LaunchMode::Play {
                // Old games ask for a video mode of their own and give up when they cannot have it.
                // A Wine desktop grants any mode up to the size of the screen, also in Gamescope,
                // which itself offers only one.
                if profile.wine_virtual_desktop || (!use_gamescope && profile.window_mode == WindowMode::Windowed) {
                    args.push("explorer".into());
                    args.push(format!(
                        "/desktop={},{}x{}",
                        game.slug(),
                        profile.internal_width.max(320),
                        profile.internal_height.max(240)
                    ));
                }
                let mut overrides = crate::wine::OVERRIDES.to_owned();
                if profile.wine_disable_quartz == Some(true) {
                    overrides.push_str(";quartz=d");
                }
                if tweaks.game_exe.as_deref().is_some_and(crate::wine::uses_superscape) {
                    overrides.push_str(";urlmon=n,b");
                }
                env.insert("WINEDLLOVERRIDES".into(), overrides);
                args.push(exe);
                if custom.is_none() {
                    args.extend(split_args(&game.installed_args));
                }
                args.extend(split_args(&profile.extra_args));
            } else {
                args.push(exe);
            }
            (wine, args)
        } else if mode == LaunchMode::Winecfg {
            (wine, args)
        } else {
            // Only an ISO, no extracted files: Mr. Ripper's script knows how to mount it.
            let play_sh = game.dir.join("play.sh");
            if !play_sh.is_file() {
                return Err(format!(
                    "No program to run was found in {}. Set a custom executable in Disc & Files or re-rip with Mr. Ripper.",
                    game.dir.display()
                ));
            }
            env.remove("WINEPREFIX");
            let mut args = vec![play_sh.display().to_string()];
            match mode {
                LaunchMode::Play if use_gamescope => args.push("--fullscreen".into()),
                LaunchMode::Play | LaunchMode::Winecfg => {}
                LaunchMode::Install => args.push("--install".into()),
                LaunchMode::AutorunMenu => args.push("--menu".into()),
                LaunchMode::ResetPrefix => args.push("--reset".into()),
                LaunchMode::MoreDisc(_) => {}
            }
            args.extend(split_args(&profile.extra_args));
            (PathBuf::from("bash"), args)
        };
        // play.sh prepares the prefix itself.
        let wine_reg_tweaks = (inner_prog != Path::new("bash")).then_some(tweaks);

        // Add vkBasalt / MangoHud / Gamescope / GameMode wrappers when playing
        if mode == LaunchMode::Play {
            apply_linux_enhancements(game, profile, tools, &mut env, &mut notes);
            // The Wine desktop has the internal resolution; Gamescope's screen must have room for
            // whichever mode the game then switches to, and scales the result.
            let screen = (
                profile.output_width.max(profile.internal_width),
                profile.output_height.max(profile.internal_height),
            );
            let (wrapped_prog, wrapped_args) =
                wrap_linux_command(inner_prog, &mut inner_args, profile, screen, tools, &mut notes);
            apply_wine_env(&profile.extra_env, &mut env);
            return Ok(LaunchPlan {
                program: wrapped_prog,
                args: wrapped_args,
                cwd: launch_cwd,
                env,
                notes,
                wine_reg_tweaks,
                vbox_session: None,
                box86_patch: None,
            });
        }

        apply_wine_env(&profile.extra_env, &mut env);
        Ok(LaunchPlan {
            program: inner_prog,
            args: inner_args,
            cwd: launch_cwd,
            env,
            notes,
            wine_reg_tweaks,
            vbox_session: None,
            box86_patch: None,
        })
    }
}

fn build_dos_plan(game: &GameEntry, profile: &LaunchProfile, tools: &Tools) -> Result<LaunchPlan, String> {
    let dosbox = tools
        .dosbox
        .clone()
        .ok_or_else(|| format!("DOS games need DOSBox, which is not on this PC. To install it: {}", crate::tools::install_hint("DOSBox")))?;

    let mut env = BTreeMap::new();
    let mut notes = Vec::new();
    let runtime_dir = data_dir().join("runtime").join(game.slug());
    std::fs::create_dir_all(&runtime_dir).map_err(|e| format!("create runtime dir: {e}"))?;
    let _ = std::fs::create_dir_all(game.dir.join("dos-drive"));

    // Preserve the game's original [autoexec] block while injecting emulator display/shader/CPU settings.
    let autoexec = extract_dosbox_autoexec(&game.dir.join("dosbox.conf"), game);
    let conf_text = generate_dosbox_conf(profile, tools.dosbox_is_staging, &autoexec);
    let conf_path = runtime_dir.join("dosbox.conf");
    write_if_changed(&conf_path, &conf_text).map_err(|e| format!("write dosbox.conf: {e}"))?;
    notes.push(format!(
        "DOSBox config: {} scaling, shader={}, cycles={}",
        profile.upscaler.short(),
        profile.shader.short(),
        profile.dos_cycles.conf_value()
    ));

    let mut args = vec!["-conf".into(), conf_path.display().to_string()];
    args.extend(split_args(&profile.extra_args));

    #[cfg(target_os = "linux")]
    {
        apply_linux_enhancements(game, profile, tools, &mut env, &mut notes);
        let (prog, wrapped_args) = wrap_linux_command(dosbox, &mut args, profile, internal_size(profile), tools, &mut notes);
        apply_extra_env(&profile.extra_env, &mut env);
        Ok(LaunchPlan {
            program: prog,
            args: wrapped_args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks: None,
            vbox_session: None,
            box86_patch: None,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        apply_extra_env(&profile.extra_env, &mut env);
        Ok(LaunchPlan {
            program: dosbox,
            args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks: None,
            #[cfg(windows)]
            virtual_iso: None,
            vbox_session: None,
            box86_patch: None,
        })
    }
}

fn build_console_plan(game: &GameEntry, profile: &LaunchProfile, tools: &Tools) -> Result<LaunchPlan, String> {
    let iso = game
        .iso_path
        .clone()
        .ok_or_else(|| "No disc image (.iso/.chd/.cue) was found in this game folder.".to_owned())?;

    let mut env = BTreeMap::new();
    let mut notes = Vec::new();
    let scale = profile.resolution_scale.multiplier();
    let fullscreen = profile.window_mode != WindowMode::Windowed;

    let (emu_bin, mut args): (PathBuf, Vec<String>) = match game.manifest.platform {
        GamePlatform::PlayStation => {
            if let Some(bin) = &tools.duckstation {
                let mut a = Vec::new();
                if fullscreen {
                    a.push("-fullscreen".into());
                }
                a.push("-batch".into());
                a.push("--".into());
                a.push(iso.display().to_string());
                notes.push(format!("DuckStation · target scale {}x", scale));
                (bin.clone(), a)
            } else if let Some(ra) = &tools.retroarch {
                notes.push("RetroArch (PlayStation)".into());
                (ra.clone(), retroarch_args(fullscreen, &iso))
            } else {
                return Err("DuckStation or RetroArch is required for PlayStation discs (see Settings → Tools).".into());
            }
        }
        GamePlatform::PlayStation2 => {
            if let Some(bin) = &tools.pcsx2 {
                let mut a = Vec::new();
                if fullscreen {
                    a.push("-fullscreen".into());
                }
                a.push("-batch".into());
                a.push("--".into());
                a.push(iso.display().to_string());
                notes.push(format!("PCSX2 · target scale {}x", scale));
                (bin.clone(), a)
            } else if let Some(ra) = &tools.retroarch {
                notes.push("RetroArch (PS2)".into());
                (ra.clone(), retroarch_args(fullscreen, &iso))
            } else {
                return Err("PCSX2 or RetroArch is required for PlayStation 2 discs (see Settings → Tools).".into());
            }
        }
        GamePlatform::Psp => {
            if let Some(bin) = &tools.ppsspp {
                let mut a = Vec::new();
                if fullscreen {
                    a.push("--fullscreen".into());
                }
                a.push(iso.display().to_string());
                notes.push(format!("PPSSPP · target scale {}x", scale));
                (bin.clone(), a)
            } else if let Some(ra) = &tools.retroarch {
                notes.push("RetroArch (PSP)".into());
                (ra.clone(), retroarch_args(fullscreen, &iso))
            } else {
                return Err("PPSSPP or RetroArch is required for PSP discs (see Settings → Tools).".into());
            }
        }
        GamePlatform::GameCube | GamePlatform::Wii => {
            if let Some(bin) = &tools.dolphin {
                let mut a = vec!["-b".into()];
                // Dolphin supports direct CLI config overrides for upscaling, aspect, MSAA & AF!
                a.extend(["-C".into(), format!("Graphics.Settings.EFBScale={scale}")]);
                let aspect_code = match profile.aspect_ratio {
                    AspectRatio::Auto => 0,
                    AspectRatio::Ratio16x9 => 1,
                    AspectRatio::Ratio4x3 => 2,
                    AspectRatio::Stretch => 3,
                    AspectRatio::Ratio16x10 => 1,
                };
                a.extend(["-C".into(), format!("Graphics.Settings.AspectRatio={aspect_code}")]);
                if profile.console_widescreen {
                    a.extend(["-C".into(), "Graphics.Settings.wideScreenHack=True".into()]);
                }
                if let Some(msaa) = profile.anti_aliasing.msaa_samples() {
                    a.extend(["-C".into(), format!("Graphics.Settings.MSAA={msaa}")]);
                }
                let af_idx = match profile.anisotropic.level() {
                    2 => 1,
                    4 => 2,
                    8 => 3,
                    16 => 4,
                    _ => 0,
                };
                a.extend(["-C".into(), format!("Graphics.Enhancements.MaxAnisotropy={af_idx}")]);
                a.extend([
                    "-C".into(),
                    format!("Graphics.Hardware.VSync={}", if profile.vsync { "True" } else { "False" }),
                ]);
                if fullscreen {
                    a.extend(["-C".into(), "Dolphin.Display.Fullscreen=True".into()]);
                }
                a.extend(["-e".into(), iso.display().to_string()]);
                notes.push(format!(
                    "Dolphin · EFB {}x · AF {} · {}",
                    scale,
                    profile.anisotropic.label(),
                    profile.aspect_ratio.short()
                ));
                (bin.clone(), a)
            } else if let Some(ra) = &tools.retroarch {
                notes.push("RetroArch (GameCube/Wii)".into());
                (ra.clone(), retroarch_args(fullscreen, &iso))
            } else {
                return Err("Dolphin or RetroArch is required for GameCube/Wii discs (see Settings → Tools).".into());
            }
        }
        _ => return Err("Unsupported console platform.".into()),
    };

    args.extend(split_args(&profile.extra_args));

    #[cfg(target_os = "linux")]
    {
        apply_linux_enhancements(game, profile, tools, &mut env, &mut notes);
        let (prog, wrapped_args) = wrap_linux_command(emu_bin, &mut args, profile, internal_size(profile), tools, &mut notes);
        apply_extra_env(&profile.extra_env, &mut env);
        Ok(LaunchPlan {
            program: prog,
            args: wrapped_args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks: None,
            vbox_session: None,
            box86_patch: None,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        apply_extra_env(&profile.extra_env, &mut env);
        Ok(LaunchPlan {
            program: emu_bin,
            args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks: None,
            #[cfg(windows)]
            virtual_iso: None,
            vbox_session: None,
            box86_patch: None,
        })
    }
}

fn retroarch_args(fullscreen: bool, iso: &Path) -> Vec<String> {
    let mut a = Vec::new();
    if fullscreen {
        a.push("--fullscreen".into());
    }
    a.push(iso.display().to_string());
    a
}

#[cfg(target_os = "linux")]
fn apply_linux_enhancements(
    game: &GameEntry,
    profile: &LaunchProfile,
    tools: &Tools,
    env: &mut BTreeMap<String, String>,
    notes: &mut Vec<String>,
) {
    // MangoHud overlay & FPS limiter
    if profile.hud != HudMode::Off || profile.fps_limit > 0 {
        if tools.mangohud.is_some() {
            let mut cfg = Vec::new();
            match profile.hud {
                HudMode::Off => cfg.push("no_display".into()),
                HudMode::FpsOnly => cfg.push("fps_only".into()),
                HudMode::Compact => {
                    cfg.push("fps".into());
                    cfg.push("frametime=0".into());
                    cfg.push("cpu_stats".into());
                    cfg.push("gpu_stats".into());
                    cfg.push("legacy_layout=0".into());
                    cfg.push("horizontal".into());
                }
                HudMode::Full => {
                    cfg.push("fps".into());
                    cfg.push("frametime".into());
                    cfg.push("cpu_stats".into());
                    cfg.push("cpu_temp".into());
                    cfg.push("gpu_stats".into());
                    cfg.push("gpu_temp".into());
                    cfg.push("vram".into());
                    cfg.push("ram".into());
                }
            }
            if profile.fps_limit > 0 {
                cfg.push(format!("fps_limit={}", profile.fps_limit));
            }
            env.insert("MANGOHUD".into(), "1".into());
            env.insert("MANGOHUD_CONFIG".into(), cfg.join(","));
            if profile.hud != HudMode::Off {
                notes.push(format!("MangoHud: {}", profile.hud.label()));
            }
        } else if profile.hud != HudMode::Off {
            notes.push("MangoHud requested, but `mangohud` is not installed (see Settings → Tools).".into());
        }
    }

    // vkBasalt post-processing shaders & FXAA/SMAA
    let wants_vkbasalt = profile.shader != ShaderPreset::None
        || matches!(profile.anti_aliasing, AntiAliasing::Fxaa | AntiAliasing::Smaa);
    if wants_vkbasalt {
        if tools.vkbasalt {
            if let Ok(cfg_path) = write_vkbasalt_conf(game.slug(), profile) {
                env.insert("ENABLE_VKBASALT".into(), "1".into());
                env.insert("VKBASALT_CONFIG_FILE".into(), cfg_path.display().to_string());
                notes.push(format!(
                    "vkBasalt shader: {} / AA: {}",
                    profile.shader.short(),
                    profile.anti_aliasing.label()
                ));
            }
        } else if game.manifest.platform != GamePlatform::DosPc {
            notes.push("Shader / post-process AA requested, but `vkbasalt` is not installed (see Settings → Tools).".into());
        }
    }
}

#[cfg(target_os = "linux")]
fn internal_size(profile: &LaunchProfile) -> (u32, u32) {
    (profile.internal_width, profile.internal_height)
}

/// `screen` is the size of the screen the program sees inside Gamescope.
#[cfg(target_os = "linux")]
fn wrap_linux_command(
    inner_prog: PathBuf,
    inner_args: &mut Vec<String>,
    profile: &LaunchProfile,
    screen: (u32, u32),
    tools: &Tools,
    notes: &mut Vec<String>,
) -> (PathBuf, Vec<String>) {
    let mut prog = inner_prog;
    let mut args = std::mem::take(inner_args);

    // Wrap inside Gamescope for FSR / NIS / Integer upscaling & resolution control
    if profile.use_gamescope {
        if let Some(gs) = &tools.gamescope {
            let mut g_args = vec![
                "-w".into(),
                screen.0.max(320).to_string(),
                "-h".into(),
                screen.1.max(240).to_string(),
                "-W".into(),
                profile.output_width.max(640).to_string(),
                "-H".into(),
                profile.output_height.max(480).to_string(),
                "-F".into(),
                profile.upscaler.gamescope_flag().into(),
                "--sharpness".into(),
                profile.sharpness.min(20).to_string(),
            ];
            match profile.window_mode {
                WindowMode::Fullscreen => g_args.push("-f".into()),
                WindowMode::Borderless => g_args.push("-b".into()),
                WindowMode::Windowed => {}
            }
            if profile.fps_limit > 0 {
                g_args.push("-r".into());
                g_args.push(profile.fps_limit.to_string());
            }
            if profile.aspect_ratio == AspectRatio::Stretch {
                g_args.push("-S".into());
                g_args.push("stretch".into());
            } else if profile.upscaler == crate::config::Upscaler::Integer {
                g_args.push("-S".into());
                g_args.push("integer".into());
            }
            g_args.push("--".into());
            g_args.push(prog.display().to_string());
            g_args.extend(args);
            notes.push(format!(
                "Gamescope: {}×{} → {}×{} ({})",
                profile.internal_width,
                profile.internal_height,
                profile.output_width,
                profile.output_height,
                profile.upscaler.short()
            ));
            prog = gs.clone();
            args = g_args;
        } else {
            notes.push("Gamescope not installed — launching directly (install `gamescope` in Settings → Tools for FSR/NIS/Integer upscaling).".into());
        }
    }

    // Wrap with Feral GameMode if enabled & installed
    if profile.gamemode
        && let Some(gm) = &tools.gamemoderun {
            let mut gm_args = vec![prog.display().to_string()];
            gm_args.extend(args);
            prog = gm.clone();
            args = gm_args;
            notes.push("GameMode active".into());
        }

    (prog, args)
}

#[cfg(target_os = "linux")]
fn write_vkbasalt_conf(slug: &str, profile: &LaunchProfile) -> std::io::Result<PathBuf> {
    let dir = data_dir().join("runtime").join(slug);
    std::fs::create_dir_all(&dir)?;
    let mut effects = Vec::new();
    match profile.anti_aliasing {
        AntiAliasing::Fxaa => effects.push("fxaa"),
        AntiAliasing::Smaa => effects.push("smaa"),
        _ => {}
    }
    match profile.shader {
        ShaderPreset::SmoothCas | ShaderPreset::SharpPixels => effects.push("cas"),
        ShaderPreset::RetroWarm => {
            effects.push("deband");
            effects.push("dls");
        }
        ShaderPreset::CrtScanlines | ShaderPreset::CrtAperture => {
            effects.push("cas");
            effects.push("deband");
        }
        ShaderPreset::None => {}
    }
    if effects.is_empty() {
        effects.push("cas");
    }
    let sharpness = (1.0 - (f32::from(profile.sharpness.min(20)) / 20.0)).clamp(0.1, 1.0);
    let text = format!(
        "# Generated by Mr. Player\n\
         effects = {}\n\
         casSharpness = {:.2}\n\
         dlsSharpness = {:.2}\n\
         dlsDenoise = 0.15\n\
         fxaaQualitySubpix = 0.75\n\
         fxaaQualityEdgeThreshold = 0.125\n\
         smaaEdgeDetection = luma\n\
         smaaThreshold = 0.05\n",
        effects.join(":"),
        sharpness,
        sharpness * 0.75
    );
    let path = dir.join("vkBasalt.conf");
    std::fs::write(&path, text)?;
    Ok(path)
}

fn extract_dosbox_autoexec(orig_conf: &Path, game: &GameEntry) -> String {
    if let Ok(text) = std::fs::read_to_string(orig_conf)
        && let Some(pos) = text.to_ascii_lowercase().find("[autoexec]") {
            return text[pos..].to_owned();
        }
    let mount_d = if let Some(iso) = &game.iso_path {
        format!("imgmount d \"{}\" -t iso", iso.display())
    } else if game.has_disc_dir {
        format!("mount d \"disc\" -t cdrom -label \"{}\"", game.manifest.volume_label)
    } else {
        String::new()
    };
    let exe = game
        .manifest
        .executable
        .as_deref()
        .or(game.manifest.installer.as_deref())
        .or(game.manifest.autorun.as_deref())
        .unwrap_or("");
    format!(
        "[autoexec]\n@echo off\nmount c \"dos-drive\"\n{mount_d}\nd:\n{exe}\n"
    )
}

fn generate_dosbox_conf(profile: &LaunchProfile, staging: bool, autoexec: &str) -> String {
    let fullscreen = profile.window_mode != WindowMode::Windowed;
    let aspect = profile.aspect_ratio != AspectRatio::Stretch;
    let glshader = match profile.shader {
        ShaderPreset::CrtScanlines => "crt/easymode",
        ShaderPreset::CrtAperture => "crt/aperture",
        ShaderPreset::SharpPixels => "interpolation/sharp",
        ShaderPreset::SmoothCas => "interpolation/sharp",
        ShaderPreset::RetroWarm => "crt/fakelottes",
        ShaderPreset::None => "none",
    };
    let scaler = match profile.upscaler {
        crate::config::Upscaler::Integer | crate::config::Upscaler::Nearest => match profile.resolution_scale.multiplier() {
            1 => "none",
            2 => "normal2x",
            _ => "normal3x",
        },
        _ => "normal2x",
    };
    let shader_line = if staging {
        format!("glshader={glshader}\n")
    } else {
        String::new()
    };
    let int_scale = if profile.upscaler == crate::config::Upscaler::Integer {
        "integer_scaling=auto\n"
    } else {
        ""
    };
    format!(
        "# Generated by Mr. Player\n\
         [sdl]\n\
         fullscreen={fullscreen}\n\
         fullresolution=desktop\n\
         windowresolution={}x{}\n\
         output=opengl\n\
         autolock=true\n\
         vsync={}\n\
         \n\
         [render]\n\
         aspect={aspect}\n\
         frameskip={}\n\
         scaler={scaler}\n\
         {shader_line}\
         {int_scale}\
         \n\
         [cpu]\n\
         core=auto\n\
         cycles={}\n\
         \n\
         {autoexec}\n",
        profile.output_width.max(640),
        profile.output_height.max(480),
        profile.vsync,
        profile.dos_frameskip.min(10),
        profile.dos_cycles.conf_value(),
    )
}

/// Fills the folder behind drive D: from the disc image, once.
#[cfg(not(windows))]
fn unpack_disc(tweaks: &WineTweaks, logs: &Arc<Mutex<Vec<LogLine>>>) -> Result<(), String> {
    if tweaks.unpack
        && let (Some(iso), Some(folder)) = (&tweaks.iso_path, &tweaks.disc_dir)
        && !folder.is_dir()
    {
        push_log(logs, LogKind::Info, "Copying the disc's files (first time only)…".into());
        // Under another name until it is whole, so an interrupted copy is not taken for the disc.
        let partial = folder.with_extension("partial");
        let _ = std::fs::remove_dir_all(&partial);
        let mut disc = crate::iso_files::Iso::open(iso)?;
        // An installed game would otherwise copy half a disc again at every start.
        if tweaks.game_exe.is_some() && !disc.is_whole() {
            return Err("The disc image is cut short, so its files were not copied.".into());
        }
        disc.unpack(&partial).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&partial);
        })?;
        std::fs::rename(&partial, folder).map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
    }
    Ok(())
}

/// Gets a prefix ready: creates it if needed, inserts the disc, applies settings and installs
/// what the game lacks. Leaves nothing running, because Wine's background processes stay on the
/// display they started on and would clash with a game that starts on Gamescope's.
#[cfg(not(windows))]
fn prepare_prefix(tweaks: &WineTweaks, logs: &Arc<Mutex<Vec<LogLine>>>) -> Result<(), String> {
    use std::time::Duration;
    let (wine, prefix) = (&tweaks.wine_bin, &tweaks.prefix);
    if let Err(e) = unpack_disc(tweaks, logs) {
        // An installed game may well run without its disc; an installer is on it.
        if tweaks.game_exe.is_none() {
            return Err(e);
        }
        push_log(logs, LogKind::Warn, format!("{e} The game may ask for its disc."));
    }
    if !prefix.join("drive_c/windows").is_dir() {
        push_log(logs, LogKind::Info, "Creating the game's Wine prefix (first run only)…".into());
        crate::wine::create_prefix(wine, prefix, &tweaks.initial_version)?;
    }
    // Before the settings below, because this changes the Windows version.
    if tweaks.safedisc && crate::wine::lacks_safedisc_driver(prefix) {
        push_log(logs, LogKind::Info, "Installing SafeDiscShim, which replaces the copy protection's old driver…".into());
        crate::wine::install_safedisc_driver(wine, prefix)?;
    }
    apply_wine_reg_tweaks(tweaks, logs);
    if let Some(exe) = &tweaks.game_exe
        && crate::wine::lacks_media_player(prefix, exe)
    {
        push_log(logs, LogKind::Info, "Installing Windows Media Player's video control, which this game needs…".into());
        if let Err(e) = crate::wine::install_media_player(wine, prefix) {
            push_log(logs, LogKind::Warn, e);
        }
    }
    if !crate::wine::wait_idle(wine, prefix, Some(Duration::from_secs(15))) {
        push_log(logs, LogKind::Warn, "Something else is still running in this game's Wine prefix.".into());
    }
    Ok(())
}

/// After the program ends: waits for what it left running (installers hand over to a second
/// process) and, after an installer, records the game it installed.
#[cfg(not(windows))]
fn finish_prefix(tweaks: &WineTweaks, logs: &Arc<Mutex<Vec<LogLine>>>) {
    let (wine, prefix) = (&tweaks.wine_bin, &tweaks.prefix);
    if tweaks.detect_after {
        crate::wine::wait_installed(wine, prefix);
    }
    let limit = tweaks.private_display.then_some(std::time::Duration::from_secs(5));
    if !crate::wine::wait_idle(wine, prefix, limit) {
        crate::wine::kill_all(wine, prefix);
    }
    if !tweaks.detect_after {
        return;
    }
    match crate::wine::find_installed_game(prefix, &tweaks.title) {
        Some(game) => {
            push_log(logs, LogKind::Info, format!("Installed game: {}", game.exe));
            let _ = std::fs::write(crate::wine::record_root(prefix).join("mrr_launch_rel.txt"), format!("{}\n", game.exe));
        }
        None => push_log(logs, LogKind::Warn, "No installed game was found in the Wine prefix.".into()),
    }
}

/// Refreshes CD-ROM drive symlinks (`d:` / `d::`) and applies Direct3D / Windows compatibility
/// registry tweaks in a single fast `regedit` import.
#[cfg(not(windows))]
fn apply_wine_reg_tweaks(tweaks: &WineTweaks, logs: &Arc<Mutex<Vec<LogLine>>>) {
    if !tweaks.prefix.join("drive_c").is_dir() {
        return;
    }

    // Keep Wine's D: CD-ROM drive pointed at the current game folder (even if moved/re-ripped).
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let dosdevices = tweaks.prefix.join("dosdevices");
        let _ = std::fs::create_dir_all(&dosdevices);
        if let Some(disc_dir) = &tweaks.disc_dir
            && disc_dir.is_dir() {
                let d_link = dosdevices.join("d:");
                let _ = std::fs::remove_file(&d_link);
                let _ = symlink(disc_dir, &d_link);
                if !tweaks.volume_label.is_empty() {
                    let label_file = disc_dir.join(".windows-label");
                    if !label_file.exists() {
                        let _ = std::fs::write(label_file, format!("{}\n", tweaks.volume_label));
                    }
                }
            }
        if let Some(iso) = &tweaks.iso_path
            && iso.is_file() {
                let d_iso = dosdevices.join("d::");
                let _ = std::fs::remove_file(&d_iso);
                let _ = symlink(iso, &d_iso);
            }
    }

    // Batch all Wine registry updates into one fast `wine regedit /s` call.
    let mut reg = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    reg.push_str("[HKEY_LOCAL_MACHINE\\Software\\Wine\\Drives]\r\n\"d:\"=\"cdrom\"\r\n");
    if tweaks.initial_version == "win98" {
        crate::wine::add_floppy_drive(&tweaks.prefix);
        reg.push_str("\"a:\"=\"floppy\"\r\n");
    }
    reg.push_str("\r\n");
    if let Some(compat) = &tweaks.compat_version {
        reg.push_str(&format!("[HKEY_CURRENT_USER\\Software\\Wine]\r\n\"Version\"=\"{compat}\"\r\n\r\n"));
        push_log(logs, LogKind::Info, format!("Applied Wine Windows version: {compat}"));
    }
    reg.push_str("[HKEY_CURRENT_USER\\Software\\Wine\\Direct3D]\r\n");
    if let Some(msaa) = tweaks.msaa_samples {
        reg.push_str(&format!("\"Multisampling\"=\"enabled\"\r\n\"SampleCount\"=\"{msaa}\"\r\n"));
        push_log(logs, LogKind::Info, format!("Applied Wine Direct3D MSAA: {msaa}x"));
    } else {
        reg.push_str("\"Multisampling\"=\"disabled\"\r\n");
    }
    if tweaks.anisotropy > 0 {
        reg.push_str(&format!("\"MaxAnisotropy\"=\"{}\"\r\n", tweaks.anisotropy));
        push_log(
            logs,
            LogKind::Info,
            format!("Applied Wine Direct3D anisotropic filtering: {}x", tweaks.anisotropy),
        );
    }

    let reg_dir = data_dir().join("runtime");
    if std::fs::create_dir_all(&reg_dir).is_ok() {
        let reg_file = reg_dir.join("wine_tweaks.reg");
        if std::fs::write(&reg_file, reg).is_ok() {
            let _ = crate::wine::helper(&tweaks.wine_bin, &tweaks.prefix).args(["regedit", "/s"]).arg(&reg_file).status();
        }
    }
}

/// Spawns a prepared launch plan and returns a handle that streams logs and tracks completion.
pub fn spawn(
    game: &GameEntry,
    mode: LaunchMode,
    plan: LaunchPlan,
    ctx: eframe::egui::Context,
) -> Result<RunningSession, String> {
    let logs = Arc::new(Mutex::new(Vec::new()));
    let finished = Arc::new(AtomicBool::new(false));
    let cancelled = Arc::new(AtomicBool::new(false));
    let exit_code = Arc::new(Mutex::new(None));
    let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));

    push_log(
        &logs,
        LogKind::Info,
        format!(
            "Launching {} ({:?}) → {} {}",
            game.title(),
            mode,
            plan.program.display(),
            plan.args.join(" ")
        ),
    );
    for note in &plan.notes {
        push_log(&logs, LogKind::Info, note.clone());
    }

    let logs_t = Arc::clone(&logs);
    let finished_t = Arc::clone(&finished);
    let cancelled_t = Arc::clone(&cancelled);
    let exit_t = Arc::clone(&exit_code);
    let child_t = Arc::clone(&child_slot);

    #[cfg(not(windows))]
    let wine = plan.wine_reg_tweaks.as_ref().map(|t| (t.wine_bin.clone(), t.prefix.clone()));

    std::thread::spawn(move || {
        // 1. VirtualBox VM session (cross-platform: attaches raw ISO -> boots VM -> waits -> ejects ISO)
        if let Some(vbox) = &plan.vbox_session {
            let code = execute_vbox_session(vbox, &logs_t, &cancelled_t, &ctx);
            if let Ok(mut ec) = exit_t.lock() {
                *ec = code;
            }
            write_last_log(&logs_t);
            finished_t.store(true, Ordering::Relaxed);
            ctx.request_repaint();
            return;
        }

        // 2. Built-in Windows Virtual CD-ROM & direct raw-ISO runner (no Play.ps1 needed!)
        #[cfg(windows)]
        if let Some(spec) = &plan.virtual_iso {
            let code = crate::virtual_runner::execute_session(
                spec,
                &logs_t,
                &finished_t,
                &cancelled_t,
                &child_t,
                &ctx,
            );
            if let Ok(mut ec) = exit_t.lock() {
                *ec = code;
            }
            if let Some(c) = code {
                push_log(&logs_t, LogKind::Info, format!("Session finished with status {c}"));
            }
            write_last_log(&logs_t);
            finished_t.store(true, Ordering::Relaxed);
            ctx.request_repaint();
            return;
        }

        if let Some((cfg_file, iso)) = &plan.box86_patch
            && let Ok(text) = std::fs::read_to_string(cfg_file)
        {
            let updated = patch_86box_cdrom(&text, iso);
            if let Err(e) = write_if_changed(cfg_file, &updated) {
                push_log(&logs_t, LogKind::Warn, format!("Could not update 86box.cfg: {e}"));
            }
        }
        #[cfg(not(windows))]
        if let Some(tweaks) = &plan.wine_reg_tweaks
            && let Err(e) = prepare_prefix(tweaks, &logs_t)
        {
            push_log(&logs_t, LogKind::Error, e);
            write_last_log(&logs_t);
            finished_t.store(true, Ordering::Relaxed);
            ctx.request_repaint();
            return;
        }
        if cancelled_t.load(Ordering::Relaxed) {
            push_log(&logs_t, LogKind::Warn, "Stopped before the game had started.".into());
            write_last_log(&logs_t);
            finished_t.store(true, Ordering::Relaxed);
            ctx.request_repaint();
            return;
        }

        let mut cmd = Command::new(&plan.program);
        // A folder named by the disc can differ in letter case from the copy on this PC.
        let cwd = plan.cwd.ancestors().find(|dir| dir.is_dir()).unwrap_or(&plan.cwd);
        cmd.args(&plan.args)
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in &plan.env {
            cmd.env(k, v);
        }

        match cmd.spawn() {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                if let Ok(mut g) = child_t.lock() {
                    *g = Some(child);
                }

                let logs_out = Arc::clone(&logs_t);
                let ctx_out = ctx.clone();
                let out_handle = stdout.map(|pipe| {
                    std::thread::spawn(move || {
                        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                            push_log(&logs_out, LogKind::Stdout, line);
                            ctx_out.request_repaint();
                        }
                    })
                });

                let logs_err = Arc::clone(&logs_t);
                let ctx_err = ctx.clone();
                let err_handle = stderr.map(|pipe| {
                    std::thread::spawn(move || {
                        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                            push_log(&logs_err, LogKind::Stderr, line);
                            ctx_err.request_repaint();
                        }
                    })
                });

                // Poll child until exit without holding the lock continuously so `stop()` works!
                let status = loop {
                    let done = {
                        if let Ok(mut g) = child_t.lock() {
                            match g.as_mut() {
                                Some(c) => match c.try_wait() {
                                    Ok(Some(st)) => Some(Ok(st)),
                                    Ok(None) => None,
                                    Err(e) => Some(Err(e)),
                                },
                                None => Some(Err(std::io::Error::other("child lost"))),
                            }
                        } else {
                            None
                        }
                    };
                    if let Some(res) = done {
                        break res;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(120));
                };

                #[cfg(not(windows))]
                if let Some(tweaks) = &plan.wine_reg_tweaks {
                    finish_prefix(tweaks, &logs_t);
                }

                if let Some(h) = out_handle {
                    let _ = h.join();
                }
                if let Some(h) = err_handle {
                    let _ = h.join();
                }

                match status {
                    Ok(st) => {
                        let code = st.code().unwrap_or(-1);
                        if let Ok(mut ec) = exit_t.lock() {
                            *ec = Some(code);
                        }
                        push_log(&logs_t, LogKind::Info, format!("Process exited with status {code}"));
                    }
                    Err(e) => {
                        push_log(&logs_t, LogKind::Error, format!("Wait failed: {e}"));
                    }
                }
            }
            Err(e) => {
                push_log(
                    &logs_t,
                    LogKind::Error,
                    format!("Could not start {}: {e}", plan.program.display()),
                );
            }
        }
        write_last_log(&logs_t);
        finished_t.store(true, Ordering::Relaxed);
        ctx.request_repaint();
    });

    Ok(RunningSession {
        slug: game.slug().to_owned(),
        title: game.title().to_owned(),
        mode,
        started: Instant::now(),
        then_play: false,
        logs,
        finished,
        exit_code,
        cancelled,
        child: child_slot,
        #[cfg(not(windows))]
        wine,
    })
}

/// Generates a `dgVoodoo.conf` (and copies x86 DirectX wrapper DLLs if dgVoodoo2 folder is set)
/// so classic DirectX 1–9 PC games upscale cleanly to true fullscreen on Windows 11 with MSAA, AF, and VSync.
#[cfg(any(windows, test))]
fn generate_dgvoodoo_conf(profile: &LaunchProfile) -> String {
    let scaling = match (profile.upscaler, profile.aspect_ratio) {
        (crate::config::Upscaler::Integer, _) => "centered_ar",
        (_, AspectRatio::Stretch) => "stretched",
        (_, AspectRatio::Ratio4x3) => "stretched_4_3",
        _ => "stretched_ar",
    };
    let fullscreen = profile.window_mode == WindowMode::Fullscreen;
    let keep_ar = profile.aspect_ratio != AspectRatio::Stretch;
    let res = format!("{}x{}", profile.output_width.max(640), profile.output_height.max(480));
    let aa = match profile.anti_aliasing.msaa_samples() {
        Some(2) => "2x",
        Some(4) => "4x",
        Some(8) => "8x",
        _ => "appdriven",
    };
    let af = match profile.anisotropic.level() {
        2 => "2",
        4 => "4",
        8 => "8",
        16 => "16",
        _ => "appdriven",
    };
    let vsync = if profile.vsync { "true" } else { "false" };
    let bilinear = !matches!(profile.upscaler, crate::config::Upscaler::Nearest | crate::config::Upscaler::Integer);
    let resampling = match profile.upscaler {
        crate::config::Upscaler::Nearest | crate::config::Upscaler::Integer => "pointsampled",
        crate::config::Upscaler::Linear => "bilinear",
        _ => "lanczos-2",
    };
    let windowed_attrs = match profile.window_mode {
        WindowMode::Windowed => "",
        WindowMode::Borderless | WindowMode::Fullscreen => "borderless, fullscreensize",
    };
    let fullscreen_attrs = if profile.window_mode == WindowMode::Windowed {
        ""
    } else {
        "fake"
    };
    // Leave DesktopResolution blank so dgVoodoo always fills the real physical monitor
    // (setting DesktopResolution to a smaller value like 1920x1080 on a 2560x1600 screen
    // traps the game in the top-left corner).
    format!(
        "; Generated by Mr. Player\r\n\
         Version = 0x287\r\n\
         \r\n\
         [General]\r\n\
         OutputAPI = bestavailable\r\n\
         FullScreenOutput = default\r\n\
         FullScreenMode = {fullscreen}\r\n\
         ScalingMode = {scaling}\r\n\
         ProgressiveScanlineOrder = true\r\n\
         KeepWindowAspectRatio = {keep_ar}\r\n\
         CaptureMouse = true\r\n\
         CenterAppWindow = true\r\n\
         \r\n\
         [GeneralExt]\r\n\
         DesktopResolution =\r\n\
         DeframerSize = 0\r\n\
         Resampling = {resampling}\r\n\
         WindowedAttributes = {windowed_attrs}\r\n\
         FullscreenAttributes = {fullscreen_attrs}\r\n\
         FPSLimit = {}\r\n\
         \r\n\
         [DirectX]\r\n\
         DisableAndPassThru = false\r\n\
         VideoCard = internal3D\r\n\
         VRAM = 256\r\n\
         Resolution = {res}\r\n\
         Antialiasing = {aa}\r\n\
         Filtering = {af}\r\n\
         AppControlledScreenMode = false\r\n\
         DisableAltEnterToToggleScreenMode = false\r\n\
         Bilinear2DOperations = {bilinear}\r\n\
         ForceVerticalSync = {vsync}\r\n\
         FastVideoMemoryAccess = true\r\n\
         dgVoodooWatermark = false\r\n\
         \r\n\
         [DirectXExt]\r\n\
         DefaultEnumeratedResolutions = classics\r\n\
         EnumeratedResolutionBitdepths = 16, 32\r\n",
        profile.fps_limit
    )
}

#[cfg(windows)]
pub(crate) fn watch_and_trigger_magpie(
    magpie: &MagpieFallback,
    finished: &Arc<AtomicBool>,
    logs: &Arc<Mutex<Vec<LogLine>>>,
) {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct DevModeW {
        dm_device_name: [u16; 32],
        dm_spec_version: u16,
        dm_driver_version: u16,
        dm_size: u16,
        dm_driver_extra: u16,
        dm_fields: u32,
        _union: [u8; 16],
        dm_color: i16,
        dm_duplex: i16,
        dm_y_resolution: i16,
        dm_tt_option: i16,
        dm_collate: i16,
        dm_form_name: [u16; 32],
        dm_log_pixels: u16,
        dm_bits_per_pel: u32,
        dm_pels_width: u32,
        dm_pels_height: u32,
        dm_display_flags: u32,
        dm_display_frequency: u32,
        dm_icm_method: u32,
        dm_icm_intent: u32,
        dm_media_type: u32,
        dm_dither_type: u32,
        dm_reserved1: u32,
        dm_reserved2: u32,
        dm_panning_width: u32,
        dm_panning_height: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn FindWindowExW(parent: isize, after: isize, cls: *const u16, title: *const u16) -> isize;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn EnumDisplaySettingsW(dev: *const u16, mode: u32, dm: *mut DevModeW) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(proc: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
        fn CloseHandle(h: isize) -> i32;
    }

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let target_lower = magpie.target_exe_name.to_ascii_lowercase();

    // Wait up to 15s for the game window to appear in the foreground.
    for _ in 0..50 {
        if finished.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let fg = unsafe { GetForegroundWindow() };
        if fg == 0 {
            continue;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(fg, &mut pid) };
        if pid == 0 {
            continue;
        }
        let hproc = unsafe { OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, 0, pid) };
        if hproc == 0 {
            continue;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &mut len) };
        unsafe { CloseHandle(hproc) };
        if ok == 0 {
            continue;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let leaf = Path::new(&full)
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let target_icd = target_lower
            .strip_suffix(".exe")
            .map(|stem| format!("{stem}.icd"));
        if leaf != target_lower && target_icd.as_deref() != Some(leaf.as_str()) {
            continue;
        }

        // Let the game settle its own display mode for 1.5s before checking window coverage.
        std::thread::sleep(std::time::Duration::from_millis(1500));
        if finished.load(Ordering::Relaxed) {
            return;
        }

        let mut dm: DevModeW = unsafe { std::mem::zeroed() };
        dm.dm_size = std::mem::size_of::<DevModeW>() as u16;
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), u32::MAX, &mut dm) } == 0 {
            return;
        }
        let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        if unsafe { GetWindowRect(fg, &mut rect) } == 0 {
            return;
        }
        let win_w = (rect.right - rect.left).max(0) as u32;
        let win_h = (rect.bottom - rect.top).max(0) as u32;
        // Skip small startup dialogs, config popups, and error boxes (e.g. 276×244) — keep waiting for the real game window.
        if win_w < 480 || win_h < 360 {
            continue;
        }
        // Already fills >=95% of the active display mode — nothing for Magpie to do.
        if win_w * 100 >= dm.dm_pels_width * 95 && win_h * 100 >= dm.dm_pels_height * 95 {
            return;
        }

        // Ensure Magpie is running in tray mode, then post WM_HOTKEY (ShortcutAction::Scale = 0).
        const HWND_MESSAGE: isize = -3;
        const WM_HOTKEY: u32 = 0x0312;
        const WM_CLOSE: u32 = 0x0010;
        let hk_cls = wide("Magpie_Hotkey");
        let mut hk_hwnd = unsafe { FindWindowExW(HWND_MESSAGE, 0, hk_cls.as_ptr(), std::ptr::null()) };
        if hk_hwnd == 0 {
            let _ = Command::new(&magpie.magpie_exe).arg("-t").spawn();
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(200));
                hk_hwnd = unsafe { FindWindowExW(HWND_MESSAGE, 0, hk_cls.as_ptr(), std::ptr::null()) };
                if hk_hwnd != 0 {
                    break;
                }
            }
            let main_cls = wide("Magpie_Main");
            let main_hwnd = unsafe { FindWindowExW(0, 0, main_cls.as_ptr(), std::ptr::null()) };
            if main_hwnd != 0 {
                unsafe { PostMessageW(main_hwnd, WM_CLOSE, 0, 0) };
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
        if hk_hwnd != 0 && unsafe { GetForegroundWindow() } == fg {
            unsafe { PostMessageW(hk_hwnd, WM_HOTKEY, 0, 0) };
            push_log(
                logs,
                LogKind::Info,
                format!(
                    "Game window ({win_w}×{win_h}) smaller than display ({}×{}) — triggered Magpie fullscreen scaling",
                    dm.dm_pels_width, dm.dm_pels_height
                ),
            );
        }
        return;
    }
}

fn write_if_changed(path: &Path, content: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|existing| existing == content) {
        return Ok(());
    }
    std::fs::write(path, content)
}

/// Attaches a raw `.iso` to a VirtualBox VM's optical drive, boots the VM, tracks it, and ejects on exit.
fn execute_vbox_session(
    vbox: &VBoxSession,
    logs: &Arc<Mutex<Vec<LogLine>>>,
    cancelled: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
) -> Option<i32> {
    let run_vbox = |args: &[&str]| -> Result<String, String> {
        let mut cmd = Command::new(&vbox.vboxmanage);
        cmd.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let out = cmd.output().map_err(|e| format!("VBoxManage failed: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if err.is_empty() {
                String::from_utf8_lossy(&out.stdout).trim().to_owned()
            } else {
                err
            })
        }
    };

    let info = match run_vbox(&["showvminfo", &vbox.vm_name, "--machinereadable"]) {
        Ok(s) => s,
        Err(e) => {
            push_log(logs, LogKind::Error, format!("VirtualBox VM \"{}\" not found: {e}", vbox.vm_name));
            return Some(1);
        }
    };
    let (ctl, port, dev) = find_vbox_optical_slot(&info).unwrap_or_else(|| ("IDE".into(), "1".into(), "0".into()));
    let iso_str = vbox.iso_path.display().to_string();

    push_log(
        logs,
        LogKind::Info,
        format!("Attaching {} to VirtualBox \"{}\" ({ctl} {port}:{dev})…", vbox.iso_path.file_name().unwrap_or_default().to_string_lossy(), vbox.vm_name),
    );
    ctx.request_repaint();

    if let Err(e) = run_vbox(&[
        "storageattach",
        &vbox.vm_name,
        "--storagectl",
        &ctl,
        "--port",
        &port,
        "--device",
        &dev,
        "--type",
        "dvddrive",
        "--medium",
        &iso_str,
    ]) {
        push_log(logs, LogKind::Error, format!("Could not attach ISO to VirtualBox VM: {e}"));
        return Some(1);
    }

    let already_running = info.lines().any(|l| l.trim() == "VMState=\"running\"");
    if !already_running {
        push_log(logs, LogKind::Info, format!("Starting VirtualBox VM \"{}\"…", vbox.vm_name));
        ctx.request_repaint();
        if let Err(e) = run_vbox(&["startvm", &vbox.vm_name, "--type", "gui"]) {
            push_log(logs, LogKind::Error, format!("Could not start VirtualBox VM: {e}"));
            let _ = run_vbox(&[
                "storageattach", &vbox.vm_name, "--storagectl", &ctl, "--port", &port, "--device", &dev, "--type", "dvddrive", "--medium", "emptydrive",
            ]);
            return Some(1);
        }
    } else {
        push_log(logs, LogKind::Info, "VM is already running — raw ISO inserted into its virtual CD drive.".into());
    }

    // Monitor until VM shuts down or user clicks Stop.
    loop {
        if cancelled.load(Ordering::Relaxed) {
            push_log(logs, LogKind::Info, "Ejecting virtual ISO from VirtualBox VM…".into());
            let _ = run_vbox(&[
                "storageattach", &vbox.vm_name, "--storagectl", &ctl, "--port", &port, "--device", &dev, "--type", "dvddrive", "--medium", "emptydrive",
            ]);
            return None;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
        if let Ok(st) = run_vbox(&["showvminfo", &vbox.vm_name, "--machinereadable"])
            && !st.lines().any(|l| {
                let t = l.trim();
                t == "VMState=\"running\"" || t == "VMState=\"starting\"" || t == "VMState=\"paused\""
            })
        {
            break;
        }
    }

    let _ = run_vbox(&[
        "storageattach", &vbox.vm_name, "--storagectl", &ctl, "--port", &port, "--device", &dev, "--type", "dvddrive", "--medium", "emptydrive",
    ]);
    push_log(logs, LogKind::Info, "VirtualBox VM closed and virtual ISO ejected.".into());
    Some(0)
}

fn find_vbox_optical_slot(vminfo: &str) -> Option<(String, String, String)> {
    // Look for storagecontrollername0="IDE" + "IDE-1-0"="emptydrive" or ".iso"
    let mut controllers = Vec::new();
    for line in vminfo.lines() {
        if line.starts_with("storagecontrollername")
            && let Some((_, val)) = line.split_once('=')
        {
            let name = val.trim().trim_matches('"').to_owned();
            if !name.is_empty() {
                controllers.push(name);
            }
        }
    }
    for ctl in &controllers {
        let prefix = format!("\"{ctl}-");
        for line in vminfo.lines() {
            if let Some(rest) = line.strip_prefix(&prefix)
                && let Some((slot, val)) = rest.split_once("\"=")
            {
                let v = val.trim().trim_matches('"').to_ascii_lowercase();
                if (v == "emptydrive" || v.ends_with(".iso"))
                    && let Some((port, dev)) = slot.split_once('-')
                {
                    return Some((ctl.clone(), port.to_owned(), dev.to_owned()));
                }
            }
        }
    }
    controllers.first().map(|c| (c.clone(), "1".into(), "0".into()))
}

fn write_last_log(logs: &Arc<Mutex<Vec<LogLine>>>) {
    let dir = data_dir();
    if std::fs::create_dir_all(&dir).is_ok()
        && let Ok(g) = logs.lock() {
            let text = g
                .iter()
                .map(|l| format!("[{:?}] {}", l.kind, l.text))
                .collect::<Vec<_>>()
                .join("\n");
            let _ = std::fs::write(dir.join("last-launch.log"), text);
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

/// The user's variables, keeping Mr. Player's own DLL overrides unless they name the same DLL.
#[cfg(not(windows))]
fn apply_wine_env(raw: &str, env: &mut BTreeMap<String, String>) {
    let ours = env.get("WINEDLLOVERRIDES").cloned().unwrap_or_default();
    apply_extra_env(raw, env);
    if let Some(value) = env.get_mut("WINEDLLOVERRIDES")
        && *value != ours
    {
        *value = format!("{ours};{value}");
    }
}

fn apply_extra_env(raw: &str, env: &mut BTreeMap<String, String>) {
    for token in raw.split_whitespace() {
        if let Some((k, v)) = token.split_once('=')
            && !k.trim().is_empty() {
                env.insert(k.trim().to_owned(), v.trim().to_owned());
            }
    }
}

fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in raw.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_args() {
        assert_eq!(split_args(r#"-w 1024 --name "My Game" -f"#), vec!["-w", "1024", "--name", "My Game", "-f"]);
    }

    #[test]
    fn generates_dosbox_shader_conf() {
        let p = LaunchProfile {
            shader: ShaderPreset::CrtScanlines,
            aspect_ratio: AspectRatio::Ratio4x3,
            ..Default::default()
        };
        let conf = generate_dosbox_conf(&p, true, "[autoexec]\nd:\ngame.exe");
        assert!(conf.contains("glshader=crt/easymode"));
        assert!(conf.contains("aspect=true"));
        assert!(conf.contains("[autoexec]"));
    }

    #[test]
    fn builds_dolphin_upscaled_plan() {
        let game = GameEntry {
            dir: PathBuf::from("/tmp/metroid"),
            manifest: crate::library::GameManifest {
                title: "Metroid Prime".into(),
                slug: "metroid-prime".into(),
                platform: GamePlatform::GameCube,
                iso_file: "Metroid Prime.iso".into(),
                ..Default::default()
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from("/tmp/metroid/Metroid Prime.iso")),
            has_disc_dir: false,
            size_bytes: 1000,
            wine_prefix: None,
            installed_exe: None,
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: false,
            safedisc_on_disc: false,
            demo: false,
        };
        let mut profile = LaunchProfile::default();
        profile.apply_preset(crate::config::QuickPreset::HighDef);
        profile.use_gamescope = false;
        let tools = Tools {
            dolphin: Some(PathBuf::from("/usr/bin/dolphin-emu")),
            ..Default::default()
        };
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.program, PathBuf::from("/usr/bin/dolphin-emu"));
        assert!(plan.args.iter().any(|a| a == "Graphics.Settings.EFBScale=4"));
        assert!(plan.args.iter().any(|a| a == "Graphics.Settings.MSAA=4"));
        assert!(plan.args.iter().any(|a| a == "Graphics.Enhancements.MaxAnisotropy=4"));
    }

    /// A Windows game installed in a Wine prefix, and the tools to run it.
    #[cfg(target_os = "linux")]
    fn installed_game(name: &str) -> (GameEntry, Tools) {
        let dir = std::env::temp_dir().join(format!("mr-player-{name}-{}", std::process::id()));
        let prefix = dir.join("prefix");
        let exe_dir = prefix.join("drive_c/Program Files/Game");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::write(exe_dir.join("Game.exe"), b"MZ").unwrap();
        let game = GameEntry {
            dir,
            manifest: crate::library::GameManifest {
                title: "Installed Game".into(),
                slug: "installed-game".into(),
                platform: GamePlatform::WindowsPc,
                installer: Some("Sub/Setup.exe".into()),
                executable: Some("_ISDEL.EXE".into()),
                win_compat: "win98".into(),
                ..Default::default()
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: None,
            has_disc_dir: true,
            size_bytes: 100,
            wine_prefix: Some(prefix),
            installed_exe: Some("Program Files/Game/Game.exe".into()),
            installed_args: "-cd".into(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: false,
            safedisc_on_disc: false,
            demo: false,
        };
        let tools = Tools {
            wine: Some(PathBuf::from("/usr/bin/wine")),
            gamescope: Some(PathBuf::from("/usr/bin/gamescope")),
            mangohud: Some(PathBuf::from("/usr/bin/mangohud")),
            ..Default::default()
        };
        (game, tools)
    }

    #[cfg(target_os = "linux")]
    fn value_after<'a>(plan: &'a LaunchPlan, flag: &str) -> Option<&'a str> {
        let at = plan.args.iter().position(|a| a == flag)?;
        plan.args.get(at + 1).map(String::as_str)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gamescope_leaves_room_for_the_games_own_video_mode() {
        let (game, tools) = installed_game("gamescope");
        let profile = LaunchProfile { hud: HudMode::Compact, ..Default::default() };
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.program, PathBuf::from("/usr/bin/gamescope"));
        // The screen inside is full size; the Wine desktop on it starts at the internal size.
        assert_eq!((value_after(&plan, "-w"), value_after(&plan, "-h")), (Some("1920"), Some("1080")));
        assert_eq!(value_after(&plan, "explorer"), Some("/desktop=installed-game,800x600"));
        assert_eq!(value_after(&plan, "-F"), Some("fsr"));
        assert_eq!(plan.env.get("MANGOHUD").map(String::as_str), Some("1"));
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn integer_scaling_is_a_scaler_and_not_a_filter() {
        let (game, tools) = installed_game("integer");
        let mut profile = LaunchProfile::default();
        profile.apply_preset(crate::config::QuickPreset::CrispRetro);
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        assert_eq!((value_after(&plan, "-S"), value_after(&plan, "-F")), (Some("integer"), Some("nearest")));
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn launches_installed_wine_game_directly() {
        let (game, tools) = installed_game("direct");
        let tools = Tools { gamescope: None, ..tools };
        let plan = build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.program, PathBuf::from("/usr/bin/wine"));
        assert_eq!(plan.cwd, game.dir.join("prefix/drive_c/Program Files/Game"));
        assert_eq!(plan.args[2..], [r"C:\Program Files\Game\Game.exe", "-cd"]);
        // Vertical sync is the game's choice unless it is switched off.
        assert!(!plan.env.contains_key("__GL_SYNC_TO_VBLANK"));
        // Videos stay on unless the user turns them off.
        assert!(!plan.env["WINEDLLOVERRIDES"].contains("quartz"));
        let skip = LaunchProfile {
            wine_disable_quartz: Some(true),
            extra_env: "WINEDLLOVERRIDES=ddraw=n,b".into(),
            ..Default::default()
        };
        let plan = build_plan(&game, &skip, &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.env["WINEDLLOVERRIDES"], "winemenubuilder.exe=d;quartz=d;ddraw=n,b");
        std::fs::write(game.dir.join("prefix/drive_c/Program Files/Game/SS3DLEGO.OCX"), b"MZ").unwrap();
        let plan = build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.env["WINEDLLOVERRIDES"], "winemenubuilder.exe=d;urlmon=n,b");
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn installs_from_the_disc_without_gamescope() {
        let (mut game, tools) = installed_game("install");
        let profile = LaunchProfile::default();
        assert!(!needs_install(&game, &profile));
        game.installed_exe = None;
        assert!(needs_install(&game, &profile));
        assert!(build_plan(&game, &profile, &tools, LaunchMode::Play).is_err());
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Install).unwrap();
        assert_eq!(plan.program, PathBuf::from("/usr/bin/wine"));
        assert_eq!(plan.args, [r"D:\Sub\Setup.exe"]);
        assert_eq!(plan.cwd, game.dir.join("disc/Sub"));
        assert!(plan.wine_reg_tweaks.unwrap().detect_after);
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    /// Without a working Wine there is nothing to run; the reason has to reach the window.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_failed_start_says_why() {
        let (mut game, mut tools) = installed_game("no-wine");
        tools.wine = Some("/nonexistent/wine".into());
        tools.gamescope = None;
        game.wine_prefix = Some(game.dir.join("fresh/prefix"));
        game.installed_exe = None;
        let plan = build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::Install).unwrap();
        let session = spawn(&game, LaunchMode::Install, plan, Default::default()).unwrap();
        while session.is_running() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let alerts = session.new_alerts();
        assert!(alerts.len() == 1 && alerts[0].text.contains("could not create its prefix"), "{alerts:?}");
        assert!(session.new_alerts().is_empty() && !session.was_cancelled());
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn another_disc_is_installed_into_the_same_prefix() {
        let (mut game, tools) = installed_game("disc2");
        let iso = game.dir.join("Disc 2.iso");
        std::fs::write(&iso, crate::iso_files::tests::sample("GAME_CD2")).unwrap();
        game.more_discs.push(crate::library::MoreDisc { iso: iso.clone(), label: "GAME_CD2".into(), number: 2 });
        let plan = build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::MoreDisc(0)).unwrap();
        assert_eq!(plan.args, [r"D:\setup.exe"]);
        let tweaks = plan.wine_reg_tweaks.unwrap();
        assert_eq!(tweaks.disc_dir, Some(game.dir.join("discs/game-cd2")));
        assert_eq!((tweaks.iso_path, tweaks.volume_label.as_str()), (Some(iso), "GAME_CD2"));
        game.installed_exe = None;
        assert!(build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::MoreDisc(0)).is_err());
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_rip_with_only_an_image_is_unpacked() {
        let (mut game, tools) = installed_game("iso-only");
        (game.has_disc_dir, game.installed_exe) = (false, None);
        let profile = LaunchProfile::default();
        assert!(!needs_install(&game, &profile));
        game.iso_path = Some(game.dir.join("Game.iso"));
        std::fs::write(game.iso_path.as_ref().unwrap(), crate::iso_files::tests::sample("GAME")).unwrap();
        assert!(needs_install(&game, &profile));
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Install).unwrap();
        assert_eq!(plan.args, [r"D:\Sub\Setup.exe"]);
        let tweaks = plan.wine_reg_tweaks.unwrap();
        unpack_disc(&tweaks, &Default::default()).unwrap();
        assert!(tweaks.disc_dir.unwrap().join("MAPS/A.UNR").is_file());
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    /// Such a game ran before Mr. Player unpacked images, so a bad image must not stop it now.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_installed_game_starts_although_its_image_is_damaged() {
        let (mut game, mut tools) = installed_game("damaged-iso");
        tools.wine = Some("/nonexistent/wine".into());
        game.has_disc_dir = false;
        std::fs::create_dir_all(game.dir.join("prefix/drive_c/windows")).unwrap();
        let iso = game.dir.join("Game.iso");
        game.iso_path = Some(iso.clone());
        for image in [&crate::iso_files::tests::sample("GAME")[..23 * 2048], b"not a disc"] {
            std::fs::write(&iso, image).unwrap();
            let logs = Arc::new(Mutex::new(Vec::new()));
            let prepare = |mode| prepare_prefix(build_plan(&game, &LaunchProfile::default(), &tools, mode).unwrap().wine_reg_tweaks.as_ref().unwrap(), &logs);
            assert_eq!(prepare(LaunchMode::Play), Ok(()));
            assert!(logs.lock().unwrap().iter().any(|l| l.kind == LogKind::Warn && l.text.contains("may ask for its disc")));
            game.manifest.installer = Some("Setup.exe".into());
            assert!(prepare_prefix(build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::Install).unwrap().wine_reg_tweaks.as_ref().unwrap(), &logs).is_err());
            let left = std::fs::read_dir(game.dir.join("discs")).map_or(0, |entries| entries.count());
            assert_eq!(left, 0, "half a copy stays");
        }
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn copy_protected_game_needs_a_custom_executable() {
        let (mut game, tools) = installed_game("safedisc");
        game.copy_protected = true;
        let mut profile = LaunchProfile::default();
        assert_eq!(build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap_err(), COPY_PROTECTED);
        profile.custom_exe = Some("/games/Unprotected.exe".into());
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.args.last().unwrap(), r"Z:\games\Unprotected.exe");
        assert_eq!(plan.cwd, PathBuf::from("/games"));
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn safedisc_game_with_its_bad_sectors_gets_a_virtual_cd() {
        let (mut game, tools) = installed_game("safedisc-cd");
        game.iso_path = Some("/games/Racers.iso".into());
        game.bad_sectors = Some("/games/bad-sectors.txt".into());
        let plan = build_plan(&game, &LaunchProfile::default(), &tools, LaunchMode::Play).unwrap();
        assert!(plan.env["LD_PRELOAD"].contains("libmrplayer_cd.so"));
        assert_eq!(plan.env["MRPLAYER_CD_IMAGE"], "/games/Racers.iso");
        assert_eq!(plan.env["MRPLAYER_CD_BAD_SECTORS"], "/games/bad-sectors.txt");
        let tweaks = plan.wine_reg_tweaks.unwrap();
        assert!(tweaks.safedisc);
        assert_eq!(tweaks.compat_version.as_deref(), Some("winxp"));
        std::fs::remove_dir_all(&game.dir).unwrap();
    }

    #[test]
    fn generates_dgvoodoo_windows_conf() {
        let mut p = LaunchProfile::default();
        p.apply_preset(crate::config::QuickPreset::HighDef);
        p.output_width = 2560;
        p.output_height = 1440;
        let conf = generate_dgvoodoo_conf(&p);
        assert!(conf.contains("Version = 0x287"));
        assert!(conf.contains("DesktopResolution =\r\n"));
        assert!(conf.contains("AppControlledScreenMode = false"));
        assert!(conf.contains("FullscreenAttributes = fake"));
        assert!(conf.contains("Resolution = 2560x1440"));
        assert!(conf.contains("Antialiasing = 4x"));
        assert!(conf.contains("Filtering = 16"));
        assert!(conf.contains("dgVoodooWatermark = false"));
    }

    #[cfg(windows)]
    #[test]
    fn builds_virtual_cd_plan_from_raw_iso_without_play_ps1() {
        let game = GameEntry {
            dir: PathBuf::from(r"C:\Games"),
            manifest: crate::library::GameManifest {
                title: "Ford Racing".into(),
                slug: "ford-racing".into(),
                platform: GamePlatform::WindowsPc,
                iso_file: "Ford Racing.iso".into(),
                installer: Some("Setup.exe".into()),
                ..Default::default()
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from(r"C:\Games\Ford Racing.iso")),
            has_disc_dir: false,
            size_bytes: 450_000_000,
            wine_prefix: None,
            installed_exe: None,
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: true,
            safedisc_on_disc: false,
            demo: false,
        };
        let profile = LaunchProfile::default();
        let tools = Tools::default();
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        let spec = plan.virtual_iso.expect("should produce built-in virtual ISO runner plan");
        assert_eq!(spec.iso_path, Some(PathBuf::from(r"C:\Games\Ford Racing.iso")));
        assert_eq!(spec.installer.as_deref(), Some("Setup.exe"));
    }

    #[test]
    fn builds_virtualbox_vm_plan_for_raw_iso() {
        let game = GameEntry {
            dir: PathBuf::from("/games"),
            manifest: crate::library::GameManifest {
                title: "LEGO Racers".into(),
                slug: "lego-racers".into(),
                platform: GamePlatform::WindowsPc,
                iso_file: "LEGO Racers.iso".into(),
                ..Default::default()
            },
            icon_path: None,
            root: PathBuf::new(),
            key: String::new(),
            iso_path: Some(PathBuf::from("/games/LEGO Racers.iso")),
            has_disc_dir: false,
            size_bytes: 687_000_000,
            wine_prefix: None,
            installed_exe: None,
            installed_args: String::new(),
            copy_protected: false,
            bad_sectors: None,
            more_discs: Vec::new(),
            standalone_iso: true,
            safedisc_on_disc: true,
            demo: false,
        };
        let profile = LaunchProfile {
            runtime_mode: RuntimeMode::VirtualBox,
            vm_name: "Windows 98".into(),
            ..Default::default()
        };
        let tools = Tools {
            vboxmanage: Some(PathBuf::from("VBoxManage")),
            ..Default::default()
        };
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        let vbox = plan.vbox_session.expect("should produce VirtualBox session");
        assert_eq!(vbox.vm_name, "Windows 98");
        assert_eq!(vbox.iso_path, PathBuf::from("/games/LEGO Racers.iso"));
    }

    #[test]
    fn patches_86box_cdrom_line() {
        let cfg = "[General]\nvid_renderer = qt_software\n\n[Storage controllers]\ncdrom_01_image_path = old.iso\n";
        let out = patch_86box_cdrom(cfg, Path::new(r"C:\Games\Racers.iso"));
        assert!(out.contains("cdrom_01_image_path = C:/Games/Racers.iso"));
        assert!(!out.contains("old.iso"));
    }

    #[test]
    fn finds_vbox_optical_slot_from_vminfo() {
        let sample = "storagecontrollername0=\"IDE\"\n\"IDE-0-0\"=\"win98.vdi\"\n\"IDE-1-0\"=\"emptydrive\"\n";
        assert_eq!(
            find_vbox_optical_slot(sample),
            Some(("IDE".into(), "1".into(), "0".into()))
        );
    }
}
