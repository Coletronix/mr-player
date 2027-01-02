//! Persistent launcher settings, per-game emulator profiles, and Mr. Ripper config integration.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Where Mr. Player stores its own configuration files.
pub fn config_dir() -> PathBuf {
    base_config_dir().join("mr-player")
}

/// Where Mr. Ripper stores its configuration files (`settings.json`, `window.json`).
pub fn mr_ripper_config_dir() -> PathBuf {
    base_config_dir().join("mr-ripper")
}

/// Where Mr. Player stores save snapshots, screenshots, and generated runtime configs.
pub fn data_dir() -> PathBuf {
    base_data_dir().join("mr-player")
}

/// Where Mr. Ripper stores fallback Wine prefixes on non-POSIX filesystems.
pub fn mr_ripper_data_dir() -> PathBuf {
    base_data_dir().join("mr-ripper")
}

fn base_config_dir() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.unwrap_or_else(std::env::temp_dir)
}

fn base_data_dir() -> PathBuf {
    // Tests must not write to the user's own folders.
    if cfg!(test) {
        return std::env::temp_dir().join("mr-player-test-data");
    }
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("LOCALAPPDATA").or_else(|| var("APPDATA"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir)
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Reads `games_dir` from Mr. Ripper's `settings.json`, falling back to `~/Games`.
pub fn read_mr_ripper_games_dir() -> Option<PathBuf> {
    let path = mr_ripper_config_dir().join("settings.json");
    let bytes = std::fs::read(&path).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let dir = val.get("games_dir")?.as_str()?;
    if dir.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(dir))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryView {
    #[default]
    Grid,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibrarySort {
    #[default]
    Recent,
    Title,
    Playtime,
    Size,
    Platform,
}

impl LibrarySort {
    pub const ALL: [Self; 5] = [Self::Recent, Self::Title, Self::Playtime, Self::Size, Self::Platform];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recently played",
            Self::Title => "Title (A–Z)",
            Self::Playtime => "Most played",
            Self::Size => "Largest first",
            Self::Platform => "Platform",
        }
    }
}

/// Looks, kept apart from game settings, matching Mr. Ripper's `window.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looks {
    pub theme: String,
    pub accent: Option<u32>,
    pub zoom: f32,
    /// When true, initially loads theme/accent/zoom from Mr. Ripper's `window.json`.
    pub follow_mr_ripper: bool,
    pub rail_collapsed: bool,
    pub library_view: LibraryView,
    pub library_sort: LibrarySort,
}

impl Default for Looks {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            accent: None,
            zoom: 1.0,
            follow_mr_ripper: true,
            rail_collapsed: false,
            library_view: LibraryView::Grid,
            library_sort: LibrarySort::Recent,
        }
    }
}

#[derive(Deserialize)]
struct RipperLooks {
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    accent: Option<u32>,
    #[serde(default)]
    zoom: Option<f32>,
}

impl Looks {
    pub fn load() -> Self {
        let own = config_dir().join("window.json");
        let mut looks: Self = std::fs::read(&own)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if looks.follow_mr_ripper
            && let Some(rip) = Self::read_mr_ripper() {
                looks.theme = rip.theme;
                looks.accent = rip.accent;
                looks.zoom = rip.zoom;
            }
        looks
    }

    pub fn read_mr_ripper() -> Option<Self> {
        let bytes = std::fs::read(mr_ripper_config_dir().join("window.json")).ok()?;
        let r: RipperLooks = serde_json::from_slice(&bytes).ok()?;
        Some(Self {
            theme: r.theme.unwrap_or_else(|| "system".into()),
            accent: r.accent,
            zoom: r.zoom.unwrap_or(1.0).clamp(0.75, 1.5),
            follow_mr_ripper: true,
            ..Self::default()
        })
    }

    pub fn save(&self) {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(config_dir())?;
            std::fs::write(config_dir().join("window.json"), serde_json::to_vec_pretty(self)?)
        };
        if let Err(error) = write() {
            log::warn!("window settings were not saved: {error}");
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Upscaler {
    #[default]
    Auto,
    Integer,
    Fsr,
    Nis,
    Nearest,
    Linear,
}

impl Upscaler {
    pub const ALL: [Self; 6] = [Self::Auto, Self::Fsr, Self::Nis, Self::Integer, Self::Nearest, Self::Linear];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Fsr => "AMD FSR 1.0",
            Self::Nis => "NVIDIA Image Scaling (NIS)",
            Self::Integer => "Integer (pixel-perfect)",
            Self::Nearest => "Nearest (crisp pixels)",
            Self::Linear => "Linear (smooth)",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Self::Auto => "Uses FSR for 3D games or integer/nearest when suited",
            Self::Fsr => "Edge-adaptive upscaling with sharpening — great for 3D classics",
            Self::Nis => "Directional scaling + sharpening filter via Gamescope",
            Self::Integer => "Exact whole-number multiples (2x, 3x, 4x) with zero distortion",
            Self::Nearest => "Fills screen with sharp unfiltered pixels",
            Self::Linear => "Soft bilinear scaling to fit the display",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Fsr => "FSR 1.0",
            Self::Nis => "NIS",
            Self::Integer => "Integer",
            Self::Nearest => "Nearest",
            Self::Linear => "Linear",
        }
    }

    #[cfg(target_os = "linux")]
    pub fn gamescope_flag(self) -> &'static str {
        match self {
            Self::Auto | Self::Fsr => "fsr",
            Self::Nis => "nis",
            // Integer is one of Gamescope's scalers (-S), not a filter.
            Self::Integer | Self::Nearest => "nearest",
            Self::Linear => "linear",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowMode {
    #[default]
    Fullscreen,
    Borderless,
    Windowed,
}

impl WindowMode {
    pub const ALL: [Self; 3] = [Self::Fullscreen, Self::Borderless, Self::Windowed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fullscreen => "Fullscreen",
            Self::Borderless => "Borderless",
            Self::Windowed => "Windowed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AspectRatio {
    #[default]
    Auto,
    Ratio4x3,
    Ratio16x9,
    Ratio16x10,
    Stretch,
}

impl AspectRatio {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Ratio4x3, Self::Ratio16x9, Self::Ratio16x10, Self::Stretch];

    pub fn short(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ratio4x3 => "4:3",
            Self::Ratio16x9 => "16:9",
            Self::Ratio16x10 => "16:10",
            Self::Stretch => "Stretch",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolutionScale {
    Native1x,
    #[default]
    Scale2x,
    Scale3x,
    Scale4x,
    Scale6x,
}

impl ResolutionScale {
    pub const ALL: [Self; 5] = [Self::Native1x, Self::Scale2x, Self::Scale3x, Self::Scale4x, Self::Scale6x];

    pub fn multiplier(self) -> u32 {
        match self {
            Self::Native1x => 1,
            Self::Scale2x => 2,
            Self::Scale3x => 3,
            Self::Scale4x => 4,
            Self::Scale6x => 6,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Native1x => "1x Native",
            Self::Scale2x => "2x (720p)",
            Self::Scale3x => "3x (1080p)",
            Self::Scale4x => "4x (1440p)",
            Self::Scale6x => "6x (4K UHD)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Native1x => "1x",
            Self::Scale2x => "2x",
            Self::Scale3x => "3x",
            Self::Scale4x => "4x",
            Self::Scale6x => "6x",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShaderPreset {
    #[default]
    None,
    CrtScanlines,
    CrtAperture,
    SharpPixels,
    SmoothCas,
    RetroWarm,
}

impl ShaderPreset {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::CrtScanlines,
        Self::CrtAperture,
        Self::SharpPixels,
        Self::SmoothCas,
        Self::RetroWarm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None (clean)",
            Self::CrtScanlines => "CRT Scanlines",
            Self::CrtAperture => "CRT Aperture Grille",
            Self::SharpPixels => "Sharp Pixels",
            Self::SmoothCas => "Contrast Adaptive Sharpen (CAS)",
            Self::RetroWarm => "Retro Warmth & Deband",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Self::None => "No post-processing filter",
            Self::CrtScanlines => "Subtle scanlines and phosphor softening for classic games",
            Self::CrtAperture => "Sony Trinitron-style grille look (DOSBox / vkBasalt)",
            Self::SharpPixels => "Crisp pixel edges without shimmering on non-integer displays",
            Self::SmoothCas => "AMD FidelityFX CAS sharpening for crisp textures and text",
            Self::RetroWarm => "Gentle debanding and nostalgic contrast lift",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::CrtScanlines => "CRT",
            Self::CrtAperture => "Trinitron",
            Self::SharpPixels => "Sharp",
            Self::SmoothCas => "CAS",
            Self::RetroWarm => "Retro",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AntiAliasing {
    #[default]
    Off,
    Fxaa,
    Smaa,
    Msaa2x,
    Msaa4x,
    Msaa8x,
}

impl AntiAliasing {
    pub const ALL: [Self; 6] = [Self::Off, Self::Fxaa, Self::Smaa, Self::Msaa2x, Self::Msaa4x, Self::Msaa8x];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Fxaa => "FXAA (fast post-process)",
            Self::Smaa => "SMAA (clean edges)",
            Self::Msaa2x => "2x MSAA",
            Self::Msaa4x => "4x MSAA",
            Self::Msaa8x => "8x MSAA",
        }
    }

    pub fn msaa_samples(self) -> Option<u32> {
        match self {
            Self::Msaa2x => Some(2),
            Self::Msaa4x => Some(4),
            Self::Msaa8x => Some(8),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anisotropic {
    Off,
    X2,
    X4,
    #[default]
    X8,
    X16,
}

impl Anisotropic {
    pub const ALL: [Self; 5] = [Self::Off, Self::X2, Self::X4, Self::X8, Self::X16];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::X2 => "2x",
            Self::X4 => "4x",
            Self::X8 => "8x",
            Self::X16 => "16x",
        }
    }

    pub fn level(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::X2 => 2,
            Self::X4 => 4,
            Self::X8 => 8,
            Self::X16 => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HudMode {
    #[default]
    Off,
    FpsOnly,
    Compact,
    Full,
}

#[cfg(target_os = "linux")]
impl HudMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::FpsOnly, Self::Compact, Self::Full];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::FpsOnly => "FPS only",
            Self::Compact => "Compact",
            Self::Full => "Full telemetry",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WinCompat {
    #[default]
    Auto,
    Win98,
    WinXp,
    Win7,
    Win10,
}

impl WinCompat {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Win98, Self::WinXp, Self::Win7, Self::Win10];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (from game.json)",
            Self::Win98 => "Windows 98",
            Self::WinXp => "Windows XP",
            Self::Win7 => "Windows 7",
            Self::Win10 => "Windows 10",
        }
    }

    pub fn wine_value(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Win98 => Some("win98"),
            Self::WinXp => Some("winxp"),
            Self::Win7 => Some("win7"),
            Self::Win10 => Some("win10"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DosCycles {
    #[default]
    Auto,
    Max,
    Fixed3000,
    Fixed10000,
    Fixed25000,
    Fixed60000,
}

impl DosCycles {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Max,
        Self::Fixed3000,
        Self::Fixed10000,
        Self::Fixed25000,
        Self::Fixed60000,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Max => "Max (100%)",
            Self::Fixed3000 => "3,000 (386 / early DOS)",
            Self::Fixed10000 => "10,000 (486)",
            Self::Fixed25000 => "25,000 (Pentium)",
            Self::Fixed60000 => "60,000 (Late DOS 3D)",
        }
    }

    pub fn conf_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Max => "max",
            Self::Fixed3000 => "fixed 3000",
            Self::Fixed10000 => "fixed 10000",
            Self::Fixed25000 => "fixed 25000",
            Self::Fixed60000 => "fixed 60000",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickPreset {
    Balanced,
    CrispRetro,
    HighDef,
    AuthenticCrt,
}

impl QuickPreset {
    pub const ALL: [Self; 4] = [Self::Balanced, Self::CrispRetro, Self::HighDef, Self::AuthenticCrt];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::CrispRetro => "Crisp Pixel",
            Self::HighDef => "HD Upscale",
            Self::AuthenticCrt => "Classic CRT",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Self::Balanced => "FSR 1.0 upscaling, 2x internal scale, 8x AF, VSync on",
            Self::CrispRetro => "Integer/Nearest pixel scaling, 4:3 aspect, sharp edges",
            Self::HighDef => "4x resolution scale (1440p+), FSR + CAS sharpening, 4x MSAA, 16x AF",
            Self::AuthenticCrt => "Native 4:3 resolution with CRT scanlines and classic feel",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeMode {
    #[default]
    VirtualDrive,
    VirtualBox,
    DosBoxX,
    Box86,
    Qemu,
}

impl RuntimeMode {
    pub const ALL: [Self; 5] = [
        Self::VirtualDrive,
        Self::VirtualBox,
        Self::DosBoxX,
        Self::Box86,
        Self::Qemu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::VirtualDrive => "Virtual CD Drive (Native)",
            Self::VirtualBox => "VirtualBox VM",
            Self::DosBoxX => "DOSBox-X (Win9x / DOS)",
            Self::Box86 => "86Box Retro PC",
            Self::Qemu => "QEMU VM",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::VirtualDrive => "Virtual CD",
            Self::VirtualBox => "VirtualBox",
            Self::DosBoxX => "DOSBox-X",
            Self::Box86 => "86Box",
            Self::Qemu => "QEMU",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Self::VirtualDrive => "Mounts the raw ISO virtually and runs directly on this PC (with dgVoodoo 2 / Magpie / Wine / emulators)",
            Self::VirtualBox => "Attaches the raw ISO to a VirtualBox VM optical drive and boots the VM (great for Win98/XP & SafeDisc)",
            Self::DosBoxX => "Mounts the raw ISO inside DOSBox-X — supports classic DOS and Windows 95/98 HDD images",
            Self::Box86 => "Launches an 86Box retro PC configuration with the raw ISO attached",
            Self::Qemu => "Boots a retro Windows/DOS disk image in QEMU with the raw ISO attached as CD-ROM",
        }
    }

    pub fn is_vm(self) -> bool {
        !matches!(self, Self::VirtualDrive)
    }
}

/// Complete emulator & display configuration (used both as global defaults and per-game overrides).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchProfile {
    // Virtual execution runtime
    pub runtime_mode: RuntimeMode,
    /// VirtualBox VM name (when `runtime_mode == RuntimeMode::VirtualBox`).
    pub vm_name: String,
    /// Optional disk image / machine config path (for DOSBox-X Win9x HDD, 86Box config, or QEMU disk).
    pub vm_image: Option<PathBuf>,

    // Display & upscaling
    pub use_gamescope: bool,
    pub upscaler: Upscaler,
    /// Gamescope FSR/NIS sharpness (0 = sharpest, 20 = softest in gamescope, displayed cleanly as 0..=20).
    pub sharpness: u8,
    pub window_mode: WindowMode,
    pub aspect_ratio: AspectRatio,
    pub internal_width: u32,
    pub internal_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub resolution_scale: ResolutionScale,
    pub vsync: bool,
    /// 0 = uncapped.
    pub fps_limit: u32,

    // Graphics & filters
    pub shader: ShaderPreset,
    pub anti_aliasing: AntiAliasing,
    pub anisotropic: Anisotropic,
    pub hud: HudMode,
    pub gamemode: bool,
    pub esync: bool,
    pub fsync: bool,

    // Platform tweaks
    pub win_compat: WinCompat,
    pub win_high_dpi_aware: bool,
    pub use_dgvoodoo: bool,
    pub wine_virtual_desktop: bool,
    pub wine_dri3_disable: bool,
    pub wine_disable_quartz: Option<bool>,
    pub dos_cycles: DosCycles,
    pub dos_frameskip: u8,
    pub console_widescreen: bool,

    // Custom launch overrides
    pub custom_exe: Option<String>,
    pub extra_args: String,
    pub extra_env: String,
}

impl Default for LaunchProfile {
    fn default() -> Self {
        Self {
            runtime_mode: RuntimeMode::VirtualDrive,
            vm_name: String::new(),
            vm_image: None,
            use_gamescope: true,
            upscaler: Upscaler::Fsr,
            sharpness: 5,
            window_mode: WindowMode::Fullscreen,
            aspect_ratio: AspectRatio::Auto,
            internal_width: 800,
            internal_height: 600,
            output_width: 1920,
            output_height: 1080,
            resolution_scale: ResolutionScale::Scale2x,
            vsync: true,
            fps_limit: 60,
            shader: ShaderPreset::None,
            anti_aliasing: AntiAliasing::Off,
            anisotropic: Anisotropic::X8,
            hud: HudMode::Off,
            gamemode: true,
            esync: true,
            fsync: true,
            win_compat: WinCompat::Auto,
            win_high_dpi_aware: true,
            use_dgvoodoo: true,
            wine_virtual_desktop: true,
            wine_dri3_disable: true,
            wine_disable_quartz: None,
            dos_cycles: DosCycles::Auto,
            dos_frameskip: 0,
            console_widescreen: false,
            custom_exe: None,
            extra_args: String::new(),
            extra_env: String::new(),
        }
    }
}

impl LaunchProfile {
    pub fn apply_preset(&mut self, preset: QuickPreset) {
        match preset {
            QuickPreset::Balanced => {
                self.upscaler = Upscaler::Fsr;
                self.sharpness = 5;
                self.resolution_scale = ResolutionScale::Scale2x;
                self.aspect_ratio = AspectRatio::Auto;
                self.shader = ShaderPreset::None;
                self.anti_aliasing = AntiAliasing::Off;
                self.anisotropic = Anisotropic::X8;
                self.vsync = true;
                self.fps_limit = 60;
                self.console_widescreen = false;
            }
            QuickPreset::CrispRetro => {
                self.upscaler = Upscaler::Integer;
                self.sharpness = 0;
                self.resolution_scale = ResolutionScale::Scale2x;
                self.aspect_ratio = AspectRatio::Ratio4x3;
                self.shader = ShaderPreset::SharpPixels;
                self.anti_aliasing = AntiAliasing::Off;
                self.anisotropic = Anisotropic::Off;
                self.vsync = true;
                self.console_widescreen = false;
            }
            QuickPreset::HighDef => {
                self.upscaler = Upscaler::Fsr;
                self.sharpness = 3;
                self.resolution_scale = ResolutionScale::Scale4x;
                self.aspect_ratio = AspectRatio::Ratio16x9;
                self.shader = ShaderPreset::SmoothCas;
                self.anti_aliasing = AntiAliasing::Msaa4x;
                self.anisotropic = Anisotropic::X16;
                self.vsync = true;
                self.fps_limit = 0;
                self.console_widescreen = true;
            }
            QuickPreset::AuthenticCrt => {
                self.upscaler = Upscaler::Nearest;
                self.sharpness = 8;
                self.resolution_scale = ResolutionScale::Native1x;
                self.aspect_ratio = AspectRatio::Ratio4x3;
                self.shader = ShaderPreset::CrtScanlines;
                self.anti_aliasing = AntiAliasing::Off;
                self.anisotropic = Anisotropic::Off;
                self.vsync = true;
                self.fps_limit = 60;
                self.console_widescreen = false;
            }
        }
    }

    /// Short human-readable summary for the bottom launch bar.
    pub fn summary(&self) -> String {
        let mut parts = vec![
            self.upscaler.short().to_owned(),
            format!("{}×{}", self.output_width, self.output_height),
            self.window_mode.label().to_owned(),
        ];
        if self.shader != ShaderPreset::None {
            parts.push(self.shader.short().to_owned());
        }
        if self.fps_limit > 0 {
            parts.push(format!("{} fps", self.fps_limit));
        }
        if self.hud != HudMode::Off {
            parts.push("HUD".into());
        }
        parts.join("  ·  ")
    }
}

/// Optional manual paths for runtime & emulator binaries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolPaths {
    pub wine: Option<PathBuf>,
    pub gamescope: Option<PathBuf>,
    pub mangohud: Option<PathBuf>,
    pub dgvoodoo: Option<PathBuf>,
    pub magpie: Option<PathBuf>,
    pub dosbox: Option<PathBuf>,
    pub dosbox_x: Option<PathBuf>,
    pub vboxmanage: Option<PathBuf>,
    pub box86: Option<PathBuf>,
    pub qemu: Option<PathBuf>,
    pub duckstation: Option<PathBuf>,
    pub pcsx2: Option<PathBuf>,
    pub ppsspp: Option<PathBuf>,
    pub dolphin: Option<PathBuf>,
    pub retroarch: Option<PathBuf>,
}

/// Per-game persisted metadata (playtime, favorites, custom profile).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameMeta {
    pub favorite: bool,
    pub playtime_secs: u64,
    pub last_played_unix: Option<u64>,
    pub launch_count: u32,
    pub use_custom_profile: bool,
    pub profile: LaunchProfile,
    pub notes: String,
    pub platform_override: Option<crate::library::GamePlatform>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherSettings {
    /// Automatically include the `games_dir` configured in Mr. Ripper.
    pub use_mr_ripper_dir: bool,
    /// Additional game library folders to scan.
    pub extra_dirs: Vec<PathBuf>,
    /// Standalone raw disc images (`.iso`, `.chd`, `.cue`, `.rvz`, etc.) added directly.
    pub iso_files: Vec<PathBuf>,
    /// Global default launch profile.
    pub defaults: LaunchProfile,
    /// Optional binary overrides.
    pub tool_paths: ToolPaths,
    /// Per-game metadata keyed by game slug.
    pub games: BTreeMap<String, GameMeta>,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            use_mr_ripper_dir: true,
            extra_dirs: Vec::new(),
            iso_files: Vec::new(),
            defaults: LaunchProfile::default(),
            tool_paths: ToolPaths::default(),
            games: BTreeMap::new(),
        }
    }
}

impl LauncherSettings {
    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("{} is not readable ({e}); using defaults", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let write = || -> std::io::Result<()> {
            let dir = config_dir();
            std::fs::create_dir_all(&dir)?;
            let tmp = dir.join("settings.json.new");
            std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
            std::fs::rename(tmp, dir.join("settings.json"))
        };
        if let Err(error) = write() {
            log::warn!("launcher settings were not saved: {error}");
        }
    }

    /// All library roots that should be scanned for ripped games.
    pub fn library_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if self.use_mr_ripper_dir {
            if let Some(dir) = read_mr_ripper_games_dir() {
                dirs.push(dir);
            } else {
                let fallback = home_dir().join("Games");
                if fallback.is_dir() {
                    dirs.push(fallback);
                }
            }
        }
        for d in &self.extra_dirs {
            if !dirs.iter().any(|existing| existing == d) {
                dirs.push(d.clone());
            }
        }
        dirs
    }

    pub fn meta(&self, slug: &str) -> GameMeta {
        self.games.get(slug).cloned().unwrap_or_else(|| GameMeta {
            profile: self.defaults.clone(),
            ..Default::default()
        })
    }

    pub fn meta_mut(&mut self, slug: &str) -> &mut GameMeta {
        let defaults = self.defaults.clone();
        self.games.entry(slug.to_owned()).or_insert_with(|| GameMeta {
            profile: defaults,
            ..Default::default()
        })
    }

    pub fn effective_profile(&self, slug: &str) -> LaunchProfile {
        match self.games.get(slug) {
            Some(meta) if meta.use_custom_profile => meta.profile.clone(),
            _ => self.defaults.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_update_profile() {
        let mut p = LaunchProfile::default();
        p.apply_preset(QuickPreset::AuthenticCrt);
        assert_eq!(p.shader, ShaderPreset::CrtScanlines);
        assert_eq!(p.aspect_ratio, AspectRatio::Ratio4x3);
        assert_eq!(p.resolution_scale, ResolutionScale::Native1x);

        p.apply_preset(QuickPreset::HighDef);
        assert_eq!(p.resolution_scale, ResolutionScale::Scale4x);
        assert_eq!(p.anisotropic, Anisotropic::X16);
        assert_eq!(p.anti_aliasing, AntiAliasing::Msaa4x);
    }
}
