//! Slide-over Configure Drawer: safe per-game display, upscaling, graphics, compatibility, and artwork controls.
use crate::app::{App, Place, ToastLevel};
use crate::artwork;
#[cfg(target_os = "linux")]
use crate::config::HudMode;
use crate::config::{
    Anisotropic, AntiAliasing, AspectRatio, DosCycles, LaunchProfile, QuickPreset, ResolutionScale, RuntimeMode,
    ShaderPreset, Upscaler, WinCompat, WindowMode,
};
use crate::icons;
use crate::kit::{
    self, choice, dim, notice, paint_mini_art, pill_button, section, segmented, switch, underline_tabs,
};
use crate::library::GamePlatform;
use crate::pages::settings;
use crate::theme::{self, PANEL_RADIUS, RADIUS, t, with_alpha};
use eframe::egui::{
    self, Align, Area, Color32, Frame, Id, Layout, Margin, Order, Rect, Sense, Stroke, Ui, pos2, vec2,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfigTab {
    #[default]
    Display,
    Graphics,
    Launch,
}

const CONFIG_TABS: [(ConfigTab, &str, &str); 3] = [
    (ConfigTab::Display, icons::MONITOR, "Display"),
    (ConfigTab::Graphics, icons::SPARKLE, "Graphics"),
    (ConfigTab::Launch, icons::DISC, "Virtual & Launch"),
];

pub fn drawer(app: &mut App, ui: &mut Ui, stage: Rect) {
    if !app.configure_open {
        return;
    }
    let Some(idx) = app.selected.filter(|&i| i < app.games.len()) else {
        app.configure_open = false;
        return;
    };

    let ctx = ui.ctx().clone();
    let tokens = t();
    let drawer_w = 468.0f32.min((stage.width() - 40.0).max(340.0));
    let drawer_rect = Rect::from_min_max(pos2(stage.right() - drawer_w, stage.top()), stage.max);
    let scrim_rect = Rect::from_min_max(stage.min, pos2(drawer_rect.left(), stage.bottom()));

    // Dimmed click-outside scrim
    Area::new(Id::unique("configure scrim"))
        .order(Order::Foreground)
        .fixed_pos(scrim_rect.min)
        .show(&ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(scrim_rect.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                0,
                Color32::from_rgba_unmultiplied(6, 8, 12, if tokens.dark { 145 } else { 85 }),
            );
            if resp.clicked() {
                app.configure_open = false;
            }
        });

    // Right-anchored drawer sheet
    Area::new(Id::unique("configure drawer"))
        .order(Order::Foreground)
        .fixed_pos(drawer_rect.min)
        .show(&ctx, |ui| {
            ui.set_min_size(drawer_rect.size());
            ui.set_max_size(drawer_rect.size());

            // Subtle drop shadow along left edge
            ui.painter().add(
                egui::Shadow {
                    offset: [-6, 0],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(if tokens.dark { 150 } else { 55 }),
                }
                .as_shape(drawer_rect, 0),
            );

            Frame::new()
                .fill(tokens.panel)
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_min_size(drawer_rect.size() - vec2(40.0, 32.0));
                    ui.painter().vline(
                        drawer_rect.left(),
                        drawer_rect.y_range(),
                        Stroke::new(1.0, tokens.border),
                    );

                    drawer_contents(app, ui, idx);
                });
        });
}

fn drawer_contents(app: &mut App, ui: &mut Ui, idx: usize) {
    let tokens = t();
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let game_dir = app.games[idx].dir.clone();
    let cover = app.game_cover(ui.ctx(), idx);
    let running = app.running_index() == Some(idx);

    // Header
    ui.horizontal(|ui| {
        let (thumb, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
        paint_mini_art(ui, thumb, cover.as_ref(), platform, running);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(egui::RichText::new("Configure Game").font(theme::semibold(11.0)).color(tokens.accent_ink));
            let gal = kit::elide(ui, &title, theme::bold(15.5), tokens.text, ui.available_width() - 42.0);
            ui.add(egui::Label::new(gal));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if kit::icon_button(ui, icons::X, "Close (Esc)").clicked() {
                app.configure_open = false;
            }
        });
    });

    ui.add_space(10.0);

    // Profile Scope Status Banner (safe per-game isolation: NEVER mutates global defaults silently!)
    let mut is_custom = app.settings.meta(&slug).use_custom_profile;
    let mut profile = app.settings.effective_profile(&slug);
    let before = profile.clone();
    let mut reset_to_default = false;
    let mut open_global_defaults = false;

    Frame::new()
        .fill(if is_custom {
            with_alpha(tokens.accent, if tokens.dark { 0.14 } else { 0.10 })
        } else {
            tokens.raised
        })
        .stroke(Stroke::new(
            1.0,
            if is_custom { with_alpha(tokens.accent, 0.45) } else { tokens.border },
        ))
        .corner_radius(RADIUS + 2)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if is_custom {
                        ui.label(
                            egui::RichText::new("Custom profile for this game")
                                .font(theme::semibold(12.5))
                                .color(tokens.accent_ink),
                        );
                        dim(ui, "Changes apply only to this title.");
                    } else {
                        ui.label(
                            egui::RichText::new("Inheriting global defaults")
                                .font(theme::semibold(12.5))
                                .color(tokens.text),
                        );
                        dim(ui, "Any edit below creates a safe per-game override.");
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_custom {
                        if kit::link(ui, "Reset to default").clicked() {
                            reset_to_default = true;
                        }
                    } else if kit::link(ui, "Global defaults →").clicked() {
                        open_global_defaults = true;
                    }
                });
            });
        });

    if open_global_defaults {
        app.configure_open = false;
        app.settings_page = settings::Page::Defaults;
        app.place = Place::Settings;
        return;
    }

    if reset_to_default {
        let defaults = app.settings.defaults.clone();
        let meta = app.settings.meta_mut(&slug);
        meta.use_custom_profile = false;
        meta.profile = defaults;
        app.settings.save();
        app.toast(ToastLevel::Info, "Reset game to global defaults");
        return;
    }

    ui.add_space(10.0);
    underline_tabs(ui, &mut app.configure_tab, &CONFIG_TABS);
    ui.add_space(10.0);

    egui::ScrollArea::vertical()
        .id_salt("configure drawer scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            match app.configure_tab {
                ConfigTab::Display => display_section(app, ui, platform, &mut profile),
                ConfigTab::Graphics => graphics_section(app, ui, platform, &mut profile),
                ConfigTab::Launch => launch_and_art_section(app, ui, &slug, &game_dir, &mut profile),
            }
            ui.add_space(18.0);
        });

    if profile != before {
        let was_global = !is_custom;
        is_custom = true;
        let meta = app.settings.meta_mut(&slug);
        meta.use_custom_profile = is_custom;
        meta.profile = profile;
        app.settings.save();
        if was_global {
            app.toast(ToastLevel::Info, "Created custom profile for this game");
        }
    }
}

fn display_section(app: &App, ui: &mut Ui, platform: GamePlatform, profile: &mut LaunchProfile) {
    let monitor_res = app.tools.display_res;

    section(ui, "Quick presets");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for preset in QuickPreset::ALL {
            if kit::button(ui, icons::SPARKLE, preset.label())
                .on_hover_text(preset.note())
                .clicked()
            {
                profile.apply_preset(preset);
            }
        }
    });

    ui.add_space(6.0);

    #[cfg(target_os = "linux")]
    {
        section(ui, "Compositor upscaling");
        switch(
            ui,
            &mut profile.use_gamescope,
            "Upscale through Gamescope",
            "Runs the game in a virtual display with FSR 1.0, NIS, or integer scaling.",
        );
        if profile.use_gamescope && app.tools.gamescope.is_none() {
            ui.add_space(4.0);
            notice(
                ui,
                icons::INFO,
                t().warning,
                &format!("Gamescope is not installed yet ({}). Games launch directly until installed.", crate::tools::install_hint("Gamescope")),
            );
        }
    }

    #[cfg(windows)]
    {
        if matches!(platform, GamePlatform::WindowsPc | GamePlatform::Generic) {
            section(ui, "Windows 11 upscaling");
            switch(
                ui,
                &mut profile.use_dgvoodoo,
                "Use dgVoodoo 2 for DirectX 1–9",
                "Forces output resolution, MSAA, anisotropic filtering, and VSync on classic DirectX titles.",
            );
            if profile.use_dgvoodoo && app.tools.dgvoodoo.is_none() {
                ui.add_space(4.0);
                notice(
                    ui,
                    icons::INFO,
                    t().accent_ink,
                    "Extract dgVoodoo 2 to C:\\dgVoodoo2 (or set its path in Settings → Tools) to activate hardware HD upscaling.",
                );
            }
            if app.tools.magpie.is_some() && profile.window_mode != WindowMode::Windowed {
                ui.add_space(4.0);
                notice(
                    ui,
                    icons::SPARKLE,
                    t().good,
                    "Magpie fullscreen fallback is armed automatically if this game opens smaller than your display.",
                );
            }
        }
    }

    section(ui, "Upscaling filter");
    let up_opts = Upscaler::ALL.map(|u| (u, u.label(), u.note()));
    choice(ui, "cfg upscaler", &mut profile.upscaler, &up_opts);

    if matches!(profile.upscaler, Upscaler::Fsr | Upscaler::Nis | Upscaler::Auto) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Sharpness").size(12.5).color(t().dim));
            ui.add(egui::Slider::new(&mut profile.sharpness, 0..=20).text("0 crisp · 20 soft"));
        });
    }

    if platform.is_console() || platform == GamePlatform::DosPc {
        section(ui, "Internal render scale");
        let scale_opts: Vec<(ResolutionScale, &str)> = ResolutionScale::ALL.iter().map(|&s| (s, s.short())).collect();
        segmented(ui, &mut profile.resolution_scale, &scale_opts);
    }

    section(ui, "Internal game resolution");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (w, h) in [(640, 480), (800, 600), (1024, 768), (1280, 720), (1920, 1080)] {
            let selected = profile.internal_width == w && profile.internal_height == h;
            if pill_button(ui, &format!("{w}×{h}"), selected).clicked() {
                profile.internal_width = w;
                profile.internal_height = h;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut profile.internal_width).range(320..=7680).prefix("W "));
        ui.label("×");
        ui.add(egui::DragValue::new(&mut profile.internal_height).range(240..=4320).prefix("H "));
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("OUTPUT RESOLUTION").font(theme::semibold(10.5)).color(t().dim));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some((mw, mh)) = monitor_res
                && kit::link(ui, &format!("Match display ({mw}×{mh})")).clicked()
            {
                profile.output_width = mw;
                profile.output_height = mh;
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
            let selected = profile.output_width == w && profile.output_height == h;
            if pill_button(ui, &format!("{w}×{h}"), selected).clicked() {
                profile.output_width = w;
                profile.output_height = h;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut profile.output_width).range(640..=7680).prefix("W "));
        ui.label("×");
        ui.add(egui::DragValue::new(&mut profile.output_height).range(480..=4320).prefix("H "));
    });

    section(ui, "Window mode");
    let win_opts: Vec<(WindowMode, &str)> = WindowMode::ALL.iter().map(|&m| (m, m.label())).collect();
    segmented(ui, &mut profile.window_mode, &win_opts);

    section(ui, "Aspect ratio");
    let asp_opts: Vec<(AspectRatio, &str)> = AspectRatio::ALL.iter().map(|&a| (a, a.short())).collect();
    segmented(ui, &mut profile.aspect_ratio, &asp_opts);

    ui.add_space(8.0);
    switch(ui, &mut profile.vsync, "Vertical sync (VSync)", "Prevents horizontal screen tearing");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("FPS cap").size(12.5).color(t().dim));
        ui.add(
            egui::Slider::new(&mut profile.fps_limit, 0..=240)
                .step_by(5.0)
                .custom_formatter(|v, _| if v <= 0.0 { "Uncapped".into() } else { format!("{v:.0} fps") }),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for preset_fps in [0u32, 30, 60, 120] {
            let label = if preset_fps == 0 { "Uncapped".into() } else { format!("{preset_fps} fps") };
            if pill_button(ui, &label, profile.fps_limit == preset_fps).clicked() {
                profile.fps_limit = preset_fps;
            }
        }
    });
}

fn graphics_section(app: &App, ui: &mut Ui, platform: GamePlatform, profile: &mut LaunchProfile) {
    #[cfg(not(target_os = "linux"))]
    let _ = app;

    section(ui, "Post-processing shader / CRT filter");
    let shader_opts = ShaderPreset::ALL.map(|s| (s, s.label(), s.note()));
    choice(ui, "cfg shader", &mut profile.shader, &shader_opts);

    #[cfg(target_os = "linux")]
    if profile.shader != ShaderPreset::None && platform == GamePlatform::WindowsPc && !app.tools.vkbasalt {
        ui.add_space(4.0);
        notice(
            ui,
            icons::INFO,
            t().accent_ink,
            &format!("vkBasalt adds Vulkan post-processing shaders to PC games: {}", crate::tools::install_hint("vkBasalt")),
        );
    }

    section(ui, "Anti-aliasing");
    let aa_opts: Vec<(AntiAliasing, &str, &str)> = AntiAliasing::ALL.iter().map(|&a| (a, a.label(), "")).collect();
    choice(ui, "cfg aa", &mut profile.anti_aliasing, &aa_opts);

    section(ui, "Anisotropic texture filtering");
    let af_opts: Vec<(Anisotropic, &str)> = Anisotropic::ALL.iter().map(|&a| (a, a.label())).collect();
    segmented(ui, &mut profile.anisotropic, &af_opts);

    if platform.is_console() {
        ui.add_space(8.0);
        switch(
            ui,
            &mut profile.console_widescreen,
            "Widescreen hack (16:9)",
            "Expands 3D camera frustum in supported GameCube/Wii/PS2 titles",
        );
    }

    #[cfg(target_os = "linux")]
    {
        section(ui, "Performance HUD & Linux Engine");
        let hud_opts: Vec<(HudMode, &str)> = HudMode::ALL.iter().map(|&h| (h, h.label())).collect();
        segmented(ui, &mut profile.hud, &hud_opts);
        if profile.hud != HudMode::Off && app.tools.mangohud.is_none() {
            ui.add_space(4.0);
            notice(
                ui,
                icons::INFO,
                t().warning,
                &format!("MangoHud displays FPS and frametime graphs: {}", crate::tools::install_hint("MangoHud")),
            );
        }
        ui.add_space(6.0);
        switch(ui, &mut profile.gamemode, "Feral GameMode", "Requests performance CPU governor while playing");
        if platform == GamePlatform::WindowsPc {
            switch(ui, &mut profile.esync, "Wine ESYNC", "Reduces thread synchronization overhead in Wine");
            switch(ui, &mut profile.fsync, "Wine FSYNC", "Uses Linux futex2 for smoother frame pacing");
        }
    }

    match platform {
        GamePlatform::WindowsPc | GamePlatform::Generic => {
            section(
                ui,
                if cfg!(windows) {
                    "Windows 11 compatibility"
                } else {
                    "Windows & Wine compatibility"
                },
            );
            let compat_opts: Vec<(WinCompat, &str, &str)> = WinCompat::ALL.iter().map(|&c| (c, c.label(), "")).collect();
            choice(ui, "cfg compat", &mut profile.win_compat, &compat_opts);
            ui.add_space(6.0);
            #[cfg(windows)]
            {
                switch(
                    ui,
                    &mut profile.win_high_dpi_aware,
                    "Override high-DPI scaling (HIGHDPIAWARE)",
                    "Prevents 125%–200% display scaling from cropping classic games",
                );
            }
            #[cfg(not(windows))]
            {
                switch(
                    ui,
                    &mut profile.wine_virtual_desktop,
                    "Wine virtual desktop",
                    "Lets Win98/XP games switch resolution safely with or without Gamescope",
                );
                switch(
                    ui,
                    &mut profile.wine_dri3_disable,
                    "Legacy DirectDraw fix (LIBGL_DRI3_DISABLE=1)",
                    "Fixes black screens on late-90s / early-2000s DirectX 7/8 games",
                );
                section(ui, "DirectShow / Quartz intro videos");
                let mut vid_choice = match profile.wine_disable_quartz {
                    None => 0u8,
                    Some(true) => 1u8,
                    Some(false) => 2u8,
                };
                if segmented(ui, &mut vid_choice, &[(0, "Auto"), (1, "Skip videos"), (2, "Enable videos")]) {
                    profile.wine_disable_quartz = match vid_choice {
                        1 => Some(true),
                        2 => Some(false),
                        _ => None,
                    };
                }
            }
        }
        GamePlatform::DosPc => {
            section(ui, "DOSBox CPU & timing");
            let cyc_opts: Vec<(DosCycles, &str, &str)> = DosCycles::ALL.iter().map(|&c| (c, c.label(), "")).collect();
            choice(ui, "cfg dos cycles", &mut profile.dos_cycles, &cyc_opts);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Frameskip").size(12.5).color(t().dim));
                ui.add(egui::Slider::new(&mut profile.dos_frameskip, 0..=10));
            });
        }
        _ => {}
    }
}

fn launch_and_art_section(
    app: &mut App,
    ui: &mut Ui,
    slug: &str,
    game_dir: &std::path::Path,
    profile: &mut LaunchProfile,
) {
    let tokens = t();

    section(ui, "Virtual ISO execution runtime");
    let rt_opts = RuntimeMode::ALL.map(|r| (r, r.label(), r.note()));
    choice(ui, "cfg runtime", &mut profile.runtime_mode, &rt_opts);

    match profile.runtime_mode {
        RuntimeMode::VirtualDrive => {
            dim(ui, "Mounts the raw .iso as a virtual CD-ROM drive and runs directly on this PC.");
        }
        RuntimeMode::VirtualBox => {
            ui.add_space(6.0);
            if !app.tools.vbox_vms.is_empty() {
                ui.label(egui::RichText::new("Detected VirtualBox VMs").size(12.0).color(tokens.dim));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let vms = app.tools.vbox_vms.clone();
                    for vm in vms {
                        let sel = profile.vm_name == vm;
                        if pill_button(ui, &vm, sel).clicked() {
                            profile.vm_name = vm;
                        }
                    }
                });
                ui.add_space(4.0);
            } else if app.tools.vboxmanage.is_none() {
                notice(
                    ui,
                    icons::INFO,
                    tokens.warning,
                    "VirtualBox not detected yet. Install it (winget install Oracle.VirtualBox) or set VBoxManage in Settings → Runtimes & Tools.",
                );
            }
            ui.add(
                egui::TextEdit::singleline(&mut profile.vm_name)
                    .hint_text("VirtualBox VM name (e.g. Windows 98 SE)")
                    .desired_width(ui.available_width()),
            );
            dim(ui, "Mr. Player attaches the raw .iso to the VM's optical drive, starts the VM, and ejects the disc when closed.");
        }
        RuntimeMode::DosBoxX | RuntimeMode::Box86 | RuntimeMode::Qemu => {
            ui.add_space(6.0);
            let is_86box = profile.runtime_mode == RuntimeMode::Box86;
            let hint = if is_86box {
                "86Box machine folder (containing 86box.cfg)…"
            } else {
                "Optional Windows 95/98/XP HDD image (.img, .vhd, .qcow2)…"
            };
            let mut img_str = profile
                .vm_image
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 108.0).max(140.0);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut img_str)
                            .font(theme::mono(11.5))
                            .hint_text(hint)
                            .desired_width(w),
                    )
                    .changed()
                {
                    let trimmed = img_str.trim();
                    profile.vm_image = (!trimmed.is_empty()).then(|| std::path::PathBuf::from(trimmed));
                }
                if kit::button(ui, icons::FOLDER_OPEN, "Browse").clicked() {
                    let picked = if is_86box {
                        rfd::FileDialog::new().set_title("Choose 86Box machine folder").pick_folder()
                    } else {
                        rfd::FileDialog::new()
                            .set_title("Choose retro OS disk image")
                            .add_filter("Disk images", &["img", "vhd", "vhdx", "qcow2", "vdi", "raw"])
                            .pick_file()
                    };
                    if let Some(p) = picked {
                        profile.vm_image = Some(p);
                    }
                }
            });
            if profile.vm_image.is_some() && kit::link(ui, "Clear VM disk / folder").clicked() {
                profile.vm_image = None;
            }
        }
    }

    section(ui, "Platform override");
    let current_override = app.settings.meta(slug).platform_override;
    let mut selected_plat = current_override;
    let plat_opts = [
        (None, "Auto-detected from ISO", ""),
        (Some(GamePlatform::WindowsPc), "Windows PC", ""),
        (Some(GamePlatform::DosPc), "DOS PC", ""),
        (Some(GamePlatform::PlayStation), "PlayStation", ""),
        (Some(GamePlatform::PlayStation2), "PlayStation 2", ""),
        (Some(GamePlatform::Psp), "PSP", ""),
        (Some(GamePlatform::GameCube), "GameCube", ""),
        (Some(GamePlatform::Wii), "Wii", ""),
    ];
    if choice(ui, "cfg platform override", &mut selected_plat, &plat_opts) {
        app.settings.meta_mut(slug).platform_override = selected_plat;
        app.settings.save();
        app.rescan();
    }

    section(ui, "Custom artwork");
    Frame::new()
        .fill(tokens.raised)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(PANEL_RADIUS - 2)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            dim(ui, "Customize this game's vertical box cover and widescreen hero banner without modifying the original rip folder.");
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if kit::button(ui, icons::IMAGE, "Choose cover…").clicked() {
                    app.pick_cover_for(slug);
                }
                if artwork::has_custom_cover(slug) && kit::link(ui, "Reset cover").clicked() {
                    app.clear_cover_for(slug);
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if kit::button(ui, icons::IMAGES, "Choose hero banner…").clicked() {
                    app.pick_hero_for(slug);
                }
                if artwork::has_custom_hero(slug) && kit::link(ui, "Reset hero").clicked() {
                    app.clear_hero_for(slug);
                }
            });
        });

    section(ui, "Custom executable (optional)");
    let mut custom_exe_str = profile.custom_exe.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 108.0).max(140.0);
        if ui
            .add(
                egui::TextEdit::singleline(&mut custom_exe_str)
                    .font(theme::mono(12.0))
                    .hint_text("Auto-detected from Mr. Ripper")
                    .desired_width(w),
            )
            .changed()
        {
            profile.custom_exe = (!custom_exe_str.trim().is_empty()).then_some(custom_exe_str.clone());
        }
        if kit::button(ui, icons::FOLDER_OPEN, "Browse").clicked()
            && let Some(picked) = rfd::FileDialog::new().set_directory(game_dir).pick_file()
        {
            profile.custom_exe = Some(picked.display().to_string());
        }
    });
    if profile.custom_exe.is_some() && kit::link(ui, "Clear custom executable").clicked() {
        profile.custom_exe = None;
    }

    section(ui, "Extra launch arguments");
    ui.add(
        egui::TextEdit::singleline(&mut profile.extra_args)
            .font(theme::mono(12.0))
            .hint_text("e.g. -windowed -novid")
            .desired_width(ui.available_width()),
    );

    section(ui, "Extra environment variables");
    ui.add(
        egui::TextEdit::singleline(&mut profile.extra_env)
            .font(theme::mono(12.0))
            .hint_text("e.g. DXVK_HUD=fps WINEDLLOVERRIDES=ddraw=n,b")
            .desired_width(ui.available_width()),
    );
}
