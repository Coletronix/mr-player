//! Launching games with emulator-style upscaling, shaders, overlays, and live process tracking.
use crate::config::{
    AntiAliasing, AspectRatio, HudMode, LaunchProfile, ShaderPreset, WindowMode, data_dir,
};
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
pub enum LaunchMode {
    Play,
    Install,
    AutorunMenu,
    Winecfg,
    ResetPrefix,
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
}

/// A live running game session tracked by the UI.
pub struct RunningSession {
    pub slug: String,
    pub title: String,
    pub mode: LaunchMode,
    pub started: Instant,
    pub logs: Arc<Mutex<Vec<LogLine>>>,
    pub finished: Arc<AtomicBool>,
    pub exit_code: Arc<Mutex<Option<i32>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl RunningSession {
    pub fn is_running(&self) -> bool {
        !self.finished.load(Ordering::Relaxed)
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
        }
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
    pub wine_reg_tweaks: Option<WineTweaks>,
}

#[derive(Clone, Debug)]
pub struct WineTweaks {
    pub wine_bin: PathBuf,
    pub prefix: PathBuf,
    pub compat_version: Option<String>,
    pub msaa_samples: Option<u32>,
    pub anisotropy: u32,
}

/// Builds a launch plan for any Mr. Ripper game + profile + detected system tools.
pub fn build_plan(
    game: &GameEntry,
    profile: &LaunchProfile,
    tools: &Tools,
    mode: LaunchMode,
) -> Result<LaunchPlan, String> {
    if game.demo {
        return Err("Demo games cannot be launched. Add your real Mr. Ripper games folder in Settings.".into());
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

fn build_windows_plan(
    game: &GameEntry,
    profile: &LaunchProfile,
    tools: &Tools,
    mode: LaunchMode,
) -> Result<LaunchPlan, String> {
    let mut env = BTreeMap::new();
    let mut notes = Vec::new();
    let mut wine_reg_tweaks = None;

    #[cfg(windows)]
    {
        let _ = tools;
        if let Some(compat) = profile.win_compat.wine_value().or_else(|| {
            (!game.manifest.win_compat.is_empty()).then_some(game.manifest.win_compat.as_str())
        }) {
            let layer = match compat {
                "win98" => "WIN98",
                "winxp" => "WINXPSP3",
                "win7" => "WIN7RTM",
                _ => "",
            };
            if !layer.is_empty() {
                env.insert("__COMPAT_LAYER".into(), layer.into());
                notes.push(format!("Windows compatibility layer: {layer}"));
            }
        }
        apply_extra_env(&profile.extra_env, &mut env);

        if let Some(custom) = profile.custom_exe.as_deref().filter(|s| !s.trim().is_empty()) {
            let mut args = split_args(&profile.extra_args);
            return Ok(LaunchPlan {
                program: PathBuf::from(custom),
                args,
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks: None,
            });
        }

        let ps1 = game.dir.join("Play.ps1");
        if ps1.is_file() {
            let mut args = vec![
                "-NoProfile".into(),
                "-ExecutionPolicy".into(),
                "Bypass".into(),
                "-File".into(),
                ps1.display().to_string(),
            ];
            match mode {
                LaunchMode::Install => args.push("-Install".into()),
                LaunchMode::AutorunMenu => args.push("-Menu".into()),
                LaunchMode::ResetPrefix => args.push("-Reset".into()),
                _ => {}
            }
            args.extend(split_args(&profile.extra_args));
            return Ok(LaunchPlan {
                program: PathBuf::from("powershell.exe"),
                args,
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks: None,
            });
        }
        return Err("No Play.ps1 or custom executable found in this game folder.".into());
    }

    #[cfg(not(windows))]
    {
        let wine = tools
            .wine
            .clone()
            .ok_or_else(|| "Wine was not found. Install it with: sudo apt install wine".to_owned())?;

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
        if profile.vsync {
            env.insert("__GL_SYNC_TO_VBLANK".into(), "1".into());
            env.insert("vblank_mode".into(), "1".into());
        } else {
            env.insert("__GL_SYNC_TO_VBLANK".into(), "0".into());
            env.insert("vblank_mode".into(), "0".into());
        }

        // Preserve existing Wine prefix if Mr. Ripper already initialized one
        if let Some(prefix) = &game.wine_prefix {
            wine_reg_tweaks = Some(WineTweaks {
                wine_bin: wine.clone(),
                prefix: prefix.clone(),
                compat_version: profile.win_compat.wine_value().map(str::to_owned),
                msaa_samples: profile.anti_aliasing.msaa_samples(),
                anisotropy: profile.anisotropic.level(),
            });
        }

        // Compute base inner command (play.sh or custom exe)
        let use_gamescope = mode == LaunchMode::Play && profile.use_gamescope && tools.gamescope.is_some();
        let (inner_prog, mut inner_args) = if let Some(custom) = profile
            .custom_exe
            .as_deref()
            .filter(|s| !s.trim().is_empty() && mode == LaunchMode::Play)
        {
            if let Some(prefix) = &game.wine_prefix {
                env.insert("WINEPREFIX".into(), prefix.display().to_string());
            }
            let mut args = Vec::new();
            if !use_gamescope && profile.wine_virtual_desktop && profile.window_mode == WindowMode::Windowed {
                args.push("explorer".into());
                args.push(format!(
                    "/desktop={},{}x{}",
                    game.slug(),
                    profile.internal_width.max(320),
                    profile.internal_height.max(240)
                ));
            }
            args.push(custom.to_owned());
            args.extend(split_args(&profile.extra_args));
            notes.push(format!("Custom executable: {custom}"));
            (wine, args)
        } else {
            let play_sh = game.dir.join("play.sh");
            if !play_sh.is_file() {
                return Err(format!(
                    "No play.sh found in {}. Set a custom executable in Disc & Files or re-rip with Mr. Ripper.",
                    game.dir.display()
                ));
            }
            let mut args = vec![play_sh.display().to_string()];
            match mode {
                LaunchMode::Play => {
                    if use_gamescope {
                        // Inside Gamescope, let the game run fullscreen so Gamescope upscales cleanly
                        args.push("--fullscreen".into());
                    } else if profile.window_mode == WindowMode::Fullscreen && !profile.wine_virtual_desktop {
                        args.push("--fullscreen".into());
                    } else if profile.wine_virtual_desktop || profile.window_mode == WindowMode::Windowed {
                        args.push("--res".into());
                        args.push(format!(
                            "{}x{}",
                            profile.internal_width.max(320),
                            profile.internal_height.max(240)
                        ));
                    }
                    if let Some(disable_q) = profile.wine_disable_quartz {
                        args.push(if disable_q { "--no-video" } else { "--with-video" }.into());
                    }
                }
                LaunchMode::Install => args.push("--install".into()),
                LaunchMode::AutorunMenu => args.push("--menu".into()),
                LaunchMode::Winecfg => args.push("--winecfg".into()),
                LaunchMode::ResetPrefix => args.push("--reset".into()),
            }
            args.extend(split_args(&profile.extra_args));
            (PathBuf::from("bash"), args)
        };

        // Add vkBasalt / MangoHud / Gamescope / GameMode wrappers when playing
        if mode == LaunchMode::Play {
            apply_linux_enhancements(game, profile, tools, &mut env, &mut notes);
            let (wrapped_prog, wrapped_args) =
                wrap_linux_command(inner_prog, &mut inner_args, profile, tools, &mut notes);
            apply_extra_env(&profile.extra_env, &mut env);
            return Ok(LaunchPlan {
                program: wrapped_prog,
                args: wrapped_args,
                cwd: game.dir.clone(),
                env,
                notes,
                wine_reg_tweaks,
            });
        }

        apply_extra_env(&profile.extra_env, &mut env);
        Ok(LaunchPlan {
            program: inner_prog,
            args: inner_args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks,
        })
    }
}

fn build_dos_plan(game: &GameEntry, profile: &LaunchProfile, tools: &Tools) -> Result<LaunchPlan, String> {
    let dosbox = tools
        .dosbox
        .clone()
        .ok_or_else(|| "DOSBox was not found. Install dosbox-staging or dosbox (Settings → Tools).".to_owned())?;

    let mut env = BTreeMap::new();
    let mut notes = Vec::new();
    let runtime_dir = data_dir().join("runtime").join(game.slug());
    std::fs::create_dir_all(&runtime_dir).map_err(|e| format!("create runtime dir: {e}"))?;
    let _ = std::fs::create_dir_all(game.dir.join("dos-drive"));

    // Preserve the game's original [autoexec] block while injecting emulator display/shader/CPU settings.
    let autoexec = extract_dosbox_autoexec(&game.dir.join("dosbox.conf"), game);
    let conf_text = generate_dosbox_conf(profile, tools.dosbox_is_staging, &autoexec);
    let conf_path = runtime_dir.join("dosbox.conf");
    std::fs::write(&conf_path, conf_text).map_err(|e| format!("write dosbox.conf: {e}"))?;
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
        let (prog, wrapped_args) = wrap_linux_command(dosbox, &mut args, profile, tools, &mut notes);
        apply_extra_env(&profile.extra_env, &mut env);
        return Ok(LaunchPlan {
            program: prog,
            args: wrapped_args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks: None,
        });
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
        let (prog, wrapped_args) = wrap_linux_command(emu_bin, &mut args, profile, tools, &mut notes);
        apply_extra_env(&profile.extra_env, &mut env);
        return Ok(LaunchPlan {
            program: prog,
            args: wrapped_args,
            cwd: game.dir.clone(),
            env,
            notes,
            wine_reg_tweaks: None,
        });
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
fn wrap_linux_command(
    inner_prog: PathBuf,
    inner_args: &mut Vec<String>,
    profile: &LaunchProfile,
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
                profile.internal_width.max(320).to_string(),
                "-h".into(),
                profile.internal_height.max(240).to_string(),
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
    if profile.gamemode {
        if let Some(gm) = &tools.gamemoderun {
            let mut gm_args = vec![prog.display().to_string()];
            gm_args.extend(args);
            prog = gm.clone();
            args = gm_args;
            notes.push("GameMode active".into());
        }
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
    if let Ok(text) = std::fs::read_to_string(orig_conf) {
        if let Some(pos) = text.to_ascii_lowercase().find("[autoexec]") {
            return text[pos..].to_owned();
        }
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

/// Applies Direct3D / Windows compatibility registry tweaks to an existing Wine prefix before launch.
fn apply_wine_reg_tweaks(tweaks: &WineTweaks, logs: &Arc<Mutex<Vec<LogLine>>>) {
    if !tweaks.prefix.join("drive_c").is_dir() {
        return;
    }
    let reg = |key: &str, value: &str, data: &str| {
        let _ = Command::new(&tweaks.wine_bin)
            .env("WINEPREFIX", &tweaks.prefix)
            .env("WINEDEBUG", "-all")
            .args(["reg", "add", key, "/v", value, "/t", "REG_SZ", "/d", data, "/f"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    };
    if let Some(compat) = &tweaks.compat_version {
        reg(r"HKCU\Software\Wine", "Version", compat);
        push_log(logs, LogKind::Info, format!("Applied Wine Windows version: {compat}"));
    }
    if let Some(msaa) = tweaks.msaa_samples {
        reg(r"HKCU\Software\Wine\Direct3D", "Multisampling", "enabled");
        reg(r"HKCU\Software\Wine\Direct3D", "SampleCount", &msaa.to_string());
        push_log(logs, LogKind::Info, format!("Applied Wine Direct3D MSAA: {msaa}x"));
    } else {
        reg(r"HKCU\Software\Wine\Direct3D", "Multisampling", "disabled");
    }
    if tweaks.anisotropy > 0 {
        reg(
            r"HKCU\Software\Wine\Direct3D",
            "MaxAnisotropy",
            &tweaks.anisotropy.to_string(),
        );
        push_log(
            logs,
            LogKind::Info,
            format!("Applied Wine Direct3D anisotropic filtering: {}x", tweaks.anisotropy),
        );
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
    let exit_t = Arc::clone(&exit_code);
    let child_t = Arc::clone(&child_slot);

    std::thread::spawn(move || {
        if let Some(tweaks) = &plan.wine_reg_tweaks {
            apply_wine_reg_tweaks(tweaks, &logs_t);
        }

        let mut cmd = Command::new(&plan.program);
        cmd.args(&plan.args)
            .current_dir(&plan.cwd)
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
                        push_log(
                            &logs_t,
                            if st.success() { LogKind::Info } else { LogKind::Warn },
                            format!("Process exited with status {code}"),
                        );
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
        finished_t.store(true, Ordering::Relaxed);
        ctx.request_repaint();
    });

    Ok(RunningSession {
        slug: game.slug().to_owned(),
        title: game.title().to_owned(),
        mode,
        started: Instant::now(),
        logs,
        finished,
        exit_code,
        child: child_slot,
    })
}

fn push_log(logs: &Arc<Mutex<Vec<LogLine>>>, kind: LogKind, text: String) {
    if let Ok(mut g) = logs.lock() {
        g.push(LogLine { kind, text });
        if g.len() > 600 {
            let drop_n = g.len() - 500;
            g.drain(0..drop_n);
        }
    }
}

fn apply_extra_env(raw: &str, env: &mut BTreeMap<String, String>) {
    for token in raw.split_whitespace() {
        if let Some((k, v)) = token.split_once('=') {
            if !k.trim().is_empty() {
                env.insert(k.trim().to_owned(), v.trim().to_owned());
            }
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
        let mut p = LaunchProfile::default();
        p.shader = ShaderPreset::CrtScanlines;
        p.aspect_ratio = AspectRatio::Ratio4x3;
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
            iso_path: Some(PathBuf::from("/tmp/metroid/Metroid Prime.iso")),
            has_disc_dir: false,
            size_bytes: 1000,
            wine_prefix: None,
            installed_exe: None,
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

    #[cfg(target_os = "linux")]
    #[test]
    fn wraps_gamescope_and_mangohud_for_windows_game() {
        let tmp = std::env::temp_dir().join("mr-player-test-win");
        let _ = std::fs::create_dir_all(&tmp);
        std::fs::write(tmp.join("play.sh"), "#!/bin/sh\n").unwrap();
        let game = GameEntry {
            dir: tmp.clone(),
            manifest: crate::library::GameManifest {
                title: "Test PC Game".into(),
                slug: "test-pc-game".into(),
                platform: GamePlatform::WindowsPc,
                win_compat: "win98".into(),
                ..Default::default()
            },
            icon_path: None,
            iso_path: None,
            has_disc_dir: true,
            size_bytes: 100,
            wine_prefix: None,
            installed_exe: None,
            demo: false,
        };
        let mut profile = LaunchProfile::default();
        profile.use_gamescope = true;
        profile.upscaler = crate::config::Upscaler::Fsr;
        profile.hud = HudMode::Compact;
        profile.fps_limit = 60;
        let tools = Tools {
            wine: Some(PathBuf::from("/usr/bin/wine")),
            gamescope: Some(PathBuf::from("/usr/bin/gamescope")),
            mangohud: Some(PathBuf::from("/usr/bin/mangohud")),
            ..Default::default()
        };
        let plan = build_plan(&game, &profile, &tools, LaunchMode::Play).unwrap();
        assert_eq!(plan.program, PathBuf::from("/usr/bin/gamescope"));
        assert!(plan.args.contains(&"fsr".into()));
        assert!(plan.args.contains(&"--fullscreen".into()));
        assert_eq!(plan.env.get("MANGOHUD").map(String::as_str), Some("1"));
        assert_eq!(plan.env.get("LIBGL_DRI3_DISABLE").map(String::as_str), Some("1"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
