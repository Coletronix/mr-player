//! The page of one game: header, emulator display/upscaling/graphics tabs, saves & screenshots, and the launch bar.
use super::column;
use crate::app::{App, ToastLevel};
use crate::config::{
    Anisotropic, AntiAliasing, AspectRatio, DosCycles, LaunchProfile, QuickPreset, ResolutionScale,
    ShaderPreset, Upscaler, WinCompat, WindowMode,
};
#[cfg(target_os = "linux")]
use crate::config::HudMode;
use crate::icons;
use crate::kit::{
    self, bytes, card, chip, choice, danger_button, dim, elide, notice, paint_game_art, playtime, primary_button,
    section, segmented, switch,
};
use crate::launcher::{LaunchMode, LogKind};
use crate::library::GamePlatform;
use crate::saves;
use crate::screenshots;
use crate::theme::{self, RADIUS, mix, t};
use eframe::egui::{self, Align, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

const LAUNCH_BAR_HEIGHT: f32 = 96.0;
const ART_SIZE: f32 = 128.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameTab {
    #[default]
    Display,
    Graphics,
    Saves,
    Files,
}

const TABS: [(GameTab, &str); 4] = [
    (GameTab::Display, "Display & Upscaling"),
    (GameTab::Graphics, "Graphics & HUD"),
    (GameTab::Saves, "Saves & Media"),
    (GameTab::Files, "Disc & Files"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(idx) = app.selected.filter(|&i| i < app.games.len()) else {
        super::library::show(app, ui);
        return;
    };

    let area = ui.max_rect();
    let (page, foot) = area.split_top_bottom_at_y(area.bottom() - LAUNCH_BAR_HEIGHT);
    let mut body = ui.new_child(UiBuilder::new().max_rect(page).id_salt("game contents"));

    column(&mut body, "game page", 940.0, |ui| {
        header(app, ui, idx);
        ui.add_space(12.0);
        if app.games[idx].copy_protected
            && app.settings.effective_profile(app.games[idx].slug()).custom_exe.as_deref().is_none_or(|s| s.trim().is_empty())
        {
            kit::notice(ui, icons::WARNING, t().warning, crate::launcher::COPY_PROTECTED);
            ui.add_space(12.0);
        }
        if app.games[idx].manifest.has_audio_tracks {
            kit::notice(ui, icons::INFO, t().accent_ink, "This disc also has music tracks, which a disc image cannot hold. The game runs without that music.");
            ui.add_space(12.0);
        }
        segmented(ui, &mut app.game_tab, &TABS);
        ui.add_space(10.0);

        match app.game_tab {
            GameTab::Display => display_tab(app, ui, idx),
            GameTab::Graphics => graphics_tab(app, ui, idx),
            GameTab::Saves => saves_tab(app, ui, idx),
            GameTab::Files => files_tab(app, ui, idx),
        }
    });

    launch_bar(app, ui, foot, idx);
}

fn header(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let size = app.games[idx].size_bytes;
    let game_dir = app.games[idx].dir.clone();
    let has_autorun = app.games[idx].manifest.autorun.is_some();
    let running = app.running.as_ref().is_some_and(|r| r.is_running() && r.slug == slug);
    let elapsed = app
        .running
        .as_ref()
        .filter(|r| r.is_running() && r.slug == slug)
        .map(|r| r.elapsed_secs())
        .unwrap_or(0);
    let doing = app.running.as_ref().map_or("", |r| r.doing());
    let meta = app.settings.meta(&slug);
    let tex = app.game_icon_texture(ui.ctx(), idx);

    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ART_SIZE, ART_SIZE), Sense::hover());
        paint_game_art(ui, rect, tex.as_ref(), platform, &title, running);
        ui.add_space(14.0);

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                chip(ui, platform.label(), t().accent_ink);
                ui.label(egui::RichText::new(if size > 0 { format!("{}  ·  {}", bytes(size), playtime(meta.playtime_secs)) } else { playtime(meta.playtime_secs) }).size(12.5).color(t().dim));
                if let Some(ts) = meta.last_played_unix {
                    ui.label(egui::RichText::new(format!("·  Last played {}", saves::format_timestamp(ts))).size(12.0).color(t().dim));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let more = kit::icon_button(ui, icons::MORE, "More actions");
                    egui::Popup::menu(&more).show(|ui| {
                        ui.set_min_width(190.0);
                        if ui.button("Open game folder").clicked() {
                            let _ = open::that(&game_dir);
                            ui.close();
                        }
                        if platform == GamePlatform::WindowsPc {
                            if ui.button("Run disc installer").clicked() {
                                let ctx = ui.ctx().clone();
                                app.launch_selected(LaunchMode::Install, ctx);
                                ui.close();
                            }
                            #[cfg(not(windows))]
                            for index in 0..app.games[idx].more_discs.len() {
                                let number = app.games[idx].more_discs[index].number;
                                if ui.button(format!("Install from disc {number}")).clicked() {
                                    let ctx = ui.ctx().clone();
                                    app.launch_selected(LaunchMode::MoreDisc(index), ctx);
                                    ui.close();
                                }
                            }
                            if has_autorun && ui.button("Open disc autorun menu").clicked() {
                                let ctx = ui.ctx().clone();
                                app.launch_selected(LaunchMode::AutorunMenu, ctx);
                                ui.close();
                            }
                            #[cfg(not(windows))]
                            if ui.button("Open Winecfg").clicked() {
                                let ctx = ui.ctx().clone();
                                app.launch_selected(LaunchMode::Winecfg, ctx);
                                ui.close();
                            }
                            if ui.button("Reset saved launcher & reinstall").clicked() {
                                let ctx = ui.ctx().clone();
                                app.launch_selected(LaunchMode::ResetPrefix, ctx);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Show launch log").clicked() {
                            app.show_log = true;
                            ui.close();
                        }
                    });

                    let star_color = if meta.favorite { t().warning } else { t().dim };
                    let star_tip = if meta.favorite { "Remove from favorites" } else { "Add to favorites" };
                    if kit::icon_button_colored(ui, icons::STAR, star_tip, star_color).clicked() {
                        let m = app.settings.meta_mut(&slug);
                        m.favorite = !m.favorite;
                        app.settings.save();
                    }
                    if kit::icon_button(ui, icons::FOLDER_OPEN, "Open game folder").clicked() {
                        let _ = open::that(&game_dir);
                    }
                });
            });

            ui.label(egui::RichText::new(&title).font(theme::semibold(22.0)));
            dim(ui, platform.emulator_hint());

            if running {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    chip(ui, &format!("{doing}  ·  {}", format_clock(elapsed)), t().good);
                    if kit::button(ui, icons::CAMERA, "Screenshot").clicked() {
                        app.capture_screenshot(&slug);
                    }
                    if kit::button(ui, icons::FLOPPY_DISK, "Quick save snapshot").clicked() {
                        app.create_snapshot(idx, "Quick snapshot");
                    }
                    if kit::button(ui, icons::TERMINAL, "Log").clicked() {
                        app.show_log = true;
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
        });
    });
}

fn display_tab(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let platform = app.games[idx].manifest.platform;
    #[cfg(target_os = "linux")]
    let has_gamescope = app.tools.gamescope.is_some();
    #[cfg(windows)]
    let has_dgvoodoo = app.tools.dgvoodoo.is_some();
    let monitor_res = app.tools.display_res;

    let mut custom = app.settings.meta(&slug).use_custom_profile;
    let mut profile = app.settings.effective_profile(&slug);
    let before = profile.clone();
    let before_custom = custom;

    card(ui, |ui| {
        switch(
            ui,
            &mut custom,
            "Use custom settings for this game",
            "When off, changes update your global default profile (Settings → Defaults).",
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Quick presets").font(theme::medium(12.5)).color(t().dim));
            for preset in QuickPreset::ALL {
                if kit::button(ui, icons::SPARKLE, preset.label())
                    .on_hover_text(preset.note())
                    .clicked()
                {
                    profile.apply_preset(preset);
                    custom = true;
                }
            }
        });
    });

    ui.add_space(10.0);

    // Upscaling & Display Resolution Card
    card(ui, |ui| {
        kit::heading(ui, "Upscaling & Resolution", 15.0, |ui| {
            if let Some((mw, mh)) = monitor_res
                && kit::link(ui, &format!("Match display ({mw}×{mh})")).clicked() {
                    profile.output_width = mw;
                    profile.output_height = mh;
                }
        });
        ui.add_space(6.0);

        #[cfg(target_os = "linux")]
        {
            switch(
                ui,
                &mut profile.use_gamescope,
                "Upscale through Gamescope",
                "Runs the game in a virtual display and upscales cleanly with FSR 1.0, NIS, or integer scaling.",
            );
            if profile.use_gamescope && !has_gamescope {
                ui.add_space(4.0);
                notice(
                    ui,
                    icons::INFO,
                    t().warning,
                    &format!("Gamescope is not installed on this PC yet ({}). Without it, games launch directly using Wine virtual desktop / emulator scaling.", crate::tools::install_hint("Gamescope")),
                );
            }
            ui.add_space(6.0);
        }
        #[cfg(windows)]
        {
            if platform == GamePlatform::WindowsPc {
                switch(
                    ui,
                    &mut profile.use_dgvoodoo,
                    "Upscale classic DirectX games with dgVoodoo 2",
                    "Forces output resolution, MSAA, anisotropic filtering, and VSync for DirectX 1–9 games on Windows 11.",
                );
                if profile.use_dgvoodoo && !has_dgvoodoo {
                    ui.add_space(4.0);
                    notice(
                        ui,
                        icons::INFO,
                        t().accent_ink,
                        "Optional: extract dgVoodoo 2 to C:\\dgVoodoo2 (or set its path in Settings → Tools) to enable hardware HD upscaling, MSAA, and AF on older DirectX games.",
                    );
                }
                ui.add_space(6.0);
            }
        }

        section(ui, "Upscaling filter");
        let up_opts = Upscaler::ALL.map(|u| (u, u.label(), u.note()));
        choice(ui, "upscaler", &mut profile.upscaler, &up_opts);

        if matches!(profile.upscaler, Upscaler::Fsr | Upscaler::Nis | Upscaler::Auto) {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("FSR / NIS sharpness").size(12.5).color(t().dim));
                ui.add(
                    egui::Slider::new(&mut profile.sharpness, 0..=20)
                        .text("0 sharpest · 20 softest"),
                );
            });
        }

        if platform.is_console() || platform == GamePlatform::DosPc {
            section(ui, "Internal render scale multiplier");
            let scale_opts: Vec<(ResolutionScale, &str)> = ResolutionScale::ALL
                .iter()
                .map(|&s| (s, s.label()))
                .collect();
            segmented(ui, &mut profile.resolution_scale, &scale_opts);
        }

        section(ui, "Internal game resolution (before upscaling)");
        ui.horizontal_wrapped(|ui| {
            for (w, h) in [(640, 480), (800, 600), (1024, 768), (1280, 720), (1920, 1080)] {
                let selected = profile.internal_width == w && profile.internal_height == h;
                if selectable_pill(ui, &format!("{w}×{h}"), selected) {
                    profile.internal_width = w;
                    profile.internal_height = h;
                }
            }
            ui.add_space(8.0);
            ui.add(egui::DragValue::new(&mut profile.internal_width).range(320..=7680).prefix("W "));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut profile.internal_height).range(240..=4320).prefix("H "));
        });

        section(ui, "Output display resolution");
        ui.horizontal_wrapped(|ui| {
            for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
                let selected = profile.output_width == w && profile.output_height == h;
                if selectable_pill(ui, &format!("{w}×{h}"), selected) {
                    profile.output_width = w;
                    profile.output_height = h;
                }
            }
            ui.add_space(8.0);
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

        ui.add_space(6.0);
        switch(ui, &mut profile.vsync, "Vertical sync (VSync)", "Eliminates screen tearing");
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Frame rate cap").size(12.5).color(t().dim));
            ui.add(
                egui::Slider::new(&mut profile.fps_limit, 0..=240)
                    .step_by(5.0)
                    .custom_formatter(|v, _| if v <= 0.0 { "Uncapped".into() } else { format!("{v:.0} fps") }),
            );
            for preset_fps in [0u32, 30, 60, 120] {
                let label = if preset_fps == 0 { "Off".into() } else { format!("{preset_fps}") };
                if selectable_pill(ui, &label, profile.fps_limit == preset_fps) {
                    profile.fps_limit = preset_fps;
                }
            }
        });
    });

    commit_profile(app, &slug, custom, before_custom, profile, before);
}

fn graphics_tab(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let platform = app.games[idx].manifest.platform;
    #[cfg(target_os = "linux")]
    let has_vkbasalt = app.tools.vkbasalt;
    #[cfg(target_os = "linux")]
    let has_mangohud = app.tools.mangohud.is_some();

    let custom = app.settings.meta(&slug).use_custom_profile;
    let mut profile = app.settings.effective_profile(&slug);
    let before = profile.clone();

    card(ui, |ui| {
        kit::heading(ui, "Shaders, Filtering & Anti-Aliasing", 15.0, |_| {});
        section(ui, "Post-processing shader / CRT filter");
        let shader_opts = ShaderPreset::ALL.map(|s| (s, s.label(), s.note()));
        choice(ui, "shader", &mut profile.shader, &shader_opts);

        #[cfg(target_os = "linux")]
        if profile.shader != ShaderPreset::None && platform == GamePlatform::WindowsPc && !has_vkbasalt {
            ui.add_space(4.0);
            notice(
                ui,
                icons::INFO,
                t().accent_ink,
                &format!("vkBasalt adds Vulkan post-processing shaders & CAS sharpening to PC games: {}", crate::tools::install_hint("vkBasalt")),
            );
        }

        section(ui, "Anti-aliasing");
        let aa_opts: Vec<(AntiAliasing, &str, &str)> = AntiAliasing::ALL.iter().map(|&a| (a, a.label(), "")).collect();
        choice(ui, "aa", &mut profile.anti_aliasing, &aa_opts);

        section(ui, "Anisotropic texture filtering");
        let af_opts: Vec<(Anisotropic, &str)> = Anisotropic::ALL.iter().map(|&a| (a, a.label())).collect();
        segmented(ui, &mut profile.anisotropic, &af_opts);

        if platform.is_console() {
            ui.add_space(6.0);
            switch(
                ui,
                &mut profile.console_widescreen,
                "Widescreen hack (16:9)",
                "Expands 3D camera frustum in supported GameCube/Wii/PS2 titles",
            );
        }
    });

    ui.add_space(10.0);

    #[cfg(target_os = "linux")]
    {
        card(ui, |ui| {
            kit::heading(ui, "Performance Overlay & Engine", 15.0, |_| {});
            section(ui, "MangoHud performance overlay");
            let hud_opts: Vec<(HudMode, &str)> = HudMode::ALL.iter().map(|&h| (h, h.label())).collect();
            segmented(ui, &mut profile.hud, &hud_opts);
            if profile.hud != HudMode::Off && !has_mangohud {
                ui.add_space(4.0);
                notice(
                    ui,
                    icons::INFO,
                    t().warning,
                    &format!("MangoHud is not installed yet. It shows FPS and frametime graphs: {}", crate::tools::install_hint("MangoHud")),
                );
            }

            ui.add_space(6.0);
            switch(ui, &mut profile.gamemode, "Feral GameMode", "Requests performance CPU governor while the game runs");
            if platform == GamePlatform::WindowsPc {
                switch(ui, &mut profile.esync, "Wine ESYNC", "Reduces thread synchronization overhead in Wine");
                switch(ui, &mut profile.fsync, "Wine FSYNC", "Uses Linux futex2 for smoother frame pacing when supported");
            }
        });
        ui.add_space(10.0);
    }

    // Platform-specific compatibility tweaks
    match platform {
        GamePlatform::WindowsPc | GamePlatform::Generic => {
            card(ui, |ui| {
                kit::heading(
                    ui,
                    if cfg!(windows) { "Windows 11 Compatibility" } else { "Windows & Wine Compatibility" },
                    15.0,
                    |_| {},
                );
                section(ui, "Windows version");
                let compat_opts: Vec<(WinCompat, &str, &str)> = WinCompat::ALL.iter().map(|&c| (c, c.label(), "")).collect();
                choice(ui, "win compat", &mut profile.win_compat, &compat_opts);
                ui.add_space(4.0);
                #[cfg(windows)]
                {
                    switch(
                        ui,
                        &mut profile.win_high_dpi_aware,
                        "Override high-DPI scaling (HIGHDPIAWARE)",
                        "Keeps classic games sharp and uncropped on 125%–200% Windows 11 displays",
                    );
                }
                #[cfg(not(windows))]
                {
                    switch(
                        ui,
                        &mut profile.wine_virtual_desktop,
                        "Wine virtual desktop",
                        "Lets Win98/XP era games switch to their own resolution, with or without Gamescope",
                    );
                    switch(
                        ui,
                        &mut profile.wine_dri3_disable,
                        "Legacy DirectDraw black-screen fix (LIBGL_DRI3_DISABLE=1)",
                        "Recommended for late-90s and early-2000s DirectX 7/8 games on Mesa/XWayland",
                    );
                    section(ui, "DirectShow / Quartz intro videos");
                    let mut vid_choice = match profile.wine_disable_quartz {
                        None => 0u8,
                        Some(true) => 1u8,
                        Some(false) => 2u8,
                    };
                    if segmented(ui, &mut vid_choice, &[(0, "Auto (on)"), (1, "Skip videos"), (2, "Enable videos")]) {
                        profile.wine_disable_quartz = match vid_choice {
                            1 => Some(true),
                            2 => Some(false),
                            _ => None,
                        };
                    }
                }
            });
        }
        GamePlatform::DosPc => {
            card(ui, |ui| {
                kit::heading(ui, "DOSBox Emulation", 15.0, |_| {});
                section(ui, "CPU cycles");
                let cyc_opts: Vec<(DosCycles, &str, &str)> = DosCycles::ALL.iter().map(|&c| (c, c.label(), "")).collect();
                choice(ui, "dos cycles", &mut profile.dos_cycles, &cyc_opts);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Frameskip").size(12.5).color(t().dim));
                    ui.add(egui::Slider::new(&mut profile.dos_frameskip, 0..=10));
                });
            });
        }
        _ => {}
    }

    commit_profile(app, &slug, custom, custom, profile, before);
}

fn saves_tab(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let save_root = app.games[idx].save_root();
    let snapshots = saves::list(&slug);
    let shots = screenshots::list(&slug);

    // Save Snapshots Card
    card(ui, |ui| {
        kit::heading(ui, "Save Snapshots", 15.0, |ui| {
            if let Some(root) = &save_root
                && kit::link(ui, "Open save folder").clicked() {
                    let _ = open::that(root);
                }
        });
        dim(ui, "Back up this game's save files and settings anytime — like emulator save slots. Restoring automatically backs up your current saves first.");
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 180.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.snapshot_label)
                    .hint_text("Label (e.g. Before boss fight, Chapter 3…)")
                    .desired_width(edit_w),
            );
            if kit::button(ui, icons::FLOPPY_DISK, "Save snapshot").clicked() {
                let label = app.snapshot_label.clone();
                app.create_snapshot(idx, &label);
                app.snapshot_label.clear();
            }
        });

        ui.add_space(10.0);
        if snapshots.is_empty() {
            dim(ui, "No snapshots taken for this game yet.");
        } else {
            let mut do_restore = None;
            let mut do_delete = None;
            for snap in &snapshots {
                egui::Frame::new()
                    .fill(t().raised)
                    .corner_radius(RADIUS)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(egui::RichText::new(&snap.label).font(theme::medium(13.0)));
                                dim(
                                    ui,
                                    format!(
                                        "{}  ·  {} files  ·  {}",
                                        saves::format_timestamp(snap.created_unix),
                                        snap.files,
                                        bytes(snap.bytes)
                                    ),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if kit::icon_button_colored(ui, icons::TRASH, "Delete snapshot", t().error).clicked() {
                                    do_delete = Some(snap.clone());
                                }
                                if kit::button(ui, icons::UNDO, "Restore").clicked() {
                                    do_restore = Some(snap.clone());
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(snap) = do_restore {
                match saves::restore(&app.games[idx], &snap) {
                    Ok(()) => app.toast(ToastLevel::Info, format!("Restored snapshot \"{}\"", snap.label)),
                    Err(e) => app.toast(ToastLevel::Error, e),
                }
            }
            if let Some(snap) = do_delete {
                match saves::delete(&snap) {
                    Ok(()) => app.toast(ToastLevel::Info, format!("Deleted snapshot \"{}\"", snap.label)),
                    Err(e) => app.toast(ToastLevel::Error, e),
                }
            }
        }
    });

    ui.add_space(10.0);

    // Screenshots Gallery Card
    card(ui, |ui| {
        kit::heading(ui, "Screenshots", 15.0, |ui| {
            if kit::link(ui, "Open folder").clicked() {
                let dir = screenshots::screenshots_dir(&slug);
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that(&dir);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if kit::button(ui, icons::CAMERA, "Capture screenshot").clicked() {
                app.capture_screenshot(&slug);
            }
            if kit::button(ui, icons::IMAGE, "Import image…").clicked() {
                app.import_screenshot(&slug);
            }
        });
        ui.add_space(10.0);

        if shots.is_empty() {
            dim(ui, "No screenshots yet. Capture one while playing or import an image.");
        } else {
            let cols = 3usize;
            let gap = 10.0;
            let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).max(120.0);
            let tile_h = tile_w * 0.6;
            let mut del_path = None;

            for chunk in shots.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for item in chunk {
                        let tex = app.screenshot_texture(ui.ctx(), &item.path);
                        let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                        ui.painter().rect(
                            rect,
                            RADIUS,
                            t().field,
                            Stroke::new(1.0, if resp.hovered() { t().accent } else { t().border }),
                            StrokeKind::Inside,
                        );
                        if let Some(tex) = tex {
                            egui::Image::new((tex.id(), rect.shrink(2.0).size()))
                                .corner_radius(RADIUS - 1)
                                .paint_at(ui, rect.shrink(2.0));
                        }
                        if resp.clicked() {
                            app.lightbox = Some(item.path.clone());
                        }
                        let del_rect = Rect::from_min_size(pos2(rect.right() - 28.0, rect.top() + 4.0), vec2(24.0, 24.0));
                        let del_resp = ui
                            .interact(del_rect, ui.scope_id().with(("del shot", &item.path)), Sense::click())
                            .on_hover_text("Delete screenshot");
                        if del_resp.hovered() || resp.hovered() {
                            ui.painter().rect_filled(del_rect, 5, t().panel.gamma_multiply(0.85));
                            kit::icon_text(ui, del_rect.center(), icons::TRASH, 13.0, t().error);
                        }
                        if del_resp.clicked() {
                            del_path = Some(item.path.clone());
                        }
                    }
                });
                ui.add_space(gap);
            }
            if let Some(p) = del_path {
                match screenshots::delete(&p) {
                    Ok(()) => {
                        app.shot_textures.remove(&p);
                        app.toast(ToastLevel::Info, "Deleted screenshot");
                    }
                    Err(e) => app.toast(ToastLevel::Error, e),
                }
            }
        }
    });
}

fn files_tab(app: &mut App, ui: &mut Ui, idx: usize) {
    let g = app.games[idx].clone();
    let slug = g.slug().to_owned();
    let custom = app.settings.meta(&slug).use_custom_profile;
    let mut profile = app.settings.effective_profile(&slug);
    let before = profile.clone();

    card(ui, |ui| {
        kit::heading(ui, "Mr. Ripper Bundle Details", 15.0, |ui| {
            if kit::link(ui, "Open folder").clicked() {
                let _ = open::that(&g.dir);
            }
        });
        ui.add_space(6.0);
        detail(ui, "Folder", &g.dir.display().to_string());
        detail(ui, "Platform", g.manifest.platform.label());
        if !g.manifest.volume_label.is_empty() {
            detail(ui, "Volume label", &g.manifest.volume_label);
        }
        if let Some(iso) = &g.iso_path {
            detail(ui, "Disc image", &iso.file_name().unwrap_or_default().to_string_lossy());
        }
        for disc in &g.more_discs {
            detail(ui, &format!("Disc {}", disc.number), &disc.iso.file_name().unwrap_or_default().to_string_lossy());
        }
        detail(ui, "Extracted disc/", if g.has_disc_dir { "Present (mount-free)" } else { "Not extracted (copied from the image when needed)" });
        if let Some(installer) = &g.manifest.installer {
            detail(ui, "Installer", installer);
        }
        if let Some(autorun) = &g.manifest.autorun {
            detail(ui, "Autorun", autorun);
        }
        if let Some(prefix) = &g.wine_prefix {
            detail(ui, "Wine prefix", &prefix.display().to_string());
        }
        if let Some(exe) = &g.installed_exe {
            detail(ui, "Installed exe", exe);
        }
    });

    ui.add_space(10.0);

    card(ui, |ui| {
        kit::heading(ui, "Custom Launch Overrides", 15.0, |_| {});
        section(ui, "Custom executable (optional)");
        let mut custom_exe_str = profile.custom_exe.clone().unwrap_or_default();
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 110.0).max(160.0);
            if ui
                .add(
                    egui::TextEdit::singleline(&mut custom_exe_str)
                        .font(theme::mono(12.0))
                        .hint_text("Leave blank to use Mr. Ripper's launcher automatically")
                        .desired_width(w),
                )
                .changed()
            {
                profile.custom_exe = (!custom_exe_str.trim().is_empty()).then_some(custom_exe_str.clone());
            }
            if kit::button(ui, icons::FOLDER_OPEN, "Browse").clicked()
                && let Some(picked) = rfd::FileDialog::new().set_directory(&g.dir).pick_file() {
                    profile.custom_exe = Some(picked.display().to_string());
                }
        });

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
    });

    ui.add_space(10.0);

    // Live command preview card
    card(ui, |ui| {
        kit::heading(ui, "Effective Launch Command", 15.0, |ui| {
            if kit::link(ui, "Show launch log").clicked() {
                app.show_log = true;
            }
        });
        ui.add_space(4.0);
        match crate::launcher::build_plan(&g, &profile, &app.tools, LaunchMode::Play) {
            Ok(plan) => {
                let cmd_line = format!("{} {}", plan.program.display(), plan.args.join(" "));
                egui::Frame::new()
                    .fill(t().field)
                    .corner_radius(RADIUS)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(egui::RichText::new(cmd_line).font(theme::mono(11.5))).wrap());
                    });
                for note in &plan.notes {
                    dim(ui, format!("• {note}"));
                }
            }
            Err(reason) => {
                dim(ui, reason);
            }
        }
    });

    commit_profile(app, &slug, custom, custom, profile, before);
}

fn launch_bar(app: &mut App, ui: &mut Ui, rect: Rect, idx: usize) {
    let tokens = t();
    ui.painter().rect_filled(rect, 0, tokens.panel);
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, tokens.border));

    let slug = app.games[idx].slug().to_owned();
    let platform = app.games[idx].manifest.platform;
    let is_demo = app.games[idx].demo;
    let running_this = app.running.as_ref().is_some_and(|r| r.is_running() && r.slug == slug);
    let running_any = app.running.as_ref().is_some_and(|r| r.is_running());
    let profile = app.settings.effective_profile(&slug);

    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(26.0, 14.0)))
            .layout(Layout::left_to_right(Align::Min))
            .id_salt("launch bar"),
    );
    let ui = &mut row;
    ui.spacing_mut().item_spacing.x = 18.0;

    let narrow = rect.width() < 760.0;
    let preset_w = if narrow { 150.0 } else { 190.0 };
    let btn_w = if narrow { 155.0 } else { 186.0 };

    // Left: Quick preset picker
    ui.vertical(|ui| {
        ui.set_width(preset_w);
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(egui::RichText::new("Preset").size(11.5).color(tokens.dim));
        let mut chosen: Option<QuickPreset> = None;
        egui::ComboBox::from_id_salt("quick preset bar")
            .width(preset_w)
            .selected_text(profile.upscaler.short())
            .show_ui(ui, |ui| {
                for p in QuickPreset::ALL {
                    let mut job = egui::text::LayoutJob::default();
                    job.append(p.label(), 0.0, egui::TextFormat::simple(theme::body(13.0), tokens.text));
                    job.append(&format!("\n{}", p.note()), 0.0, egui::TextFormat::simple(theme::body(11.0), tokens.dim));
                    if ui.selectable_label(false, job).clicked() {
                        chosen = Some(p);
                    }
                }
            });
        if let Some(p) = chosen {
            let meta = app.settings.meta_mut(&slug);
            meta.use_custom_profile = true;
            meta.profile.apply_preset(p);
            app.settings.save();
            app.toast(ToastLevel::Info, format!("Applied {} preset", p.label()));
        }
    });

    // Middle: Active graphics/upscaling summary
    let room = (ui.available_width() - btn_w - 18.0).max(120.0);
    ui.vertical(|ui| {
        ui.set_width(room);
        ui.spacing_mut().item_spacing.y = 4.0;
        let runtime_tag = if platform == GamePlatform::WindowsPc {
            #[cfg(windows)]
            {
                if profile.use_dgvoodoo && app.tools.dgvoodoo.is_some() {
                    "Windows Native + dgVoodoo 2"
                } else {
                    "Windows Native"
                }
            }
            #[cfg(not(windows))]
            {
                if profile.use_gamescope && app.tools.gamescope.is_some() {
                    "Wine + Gamescope"
                } else if app.tools.wine.is_some() {
                    "Wine"
                } else {
                    "Wine not installed"
                }
            }
        } else {
            platform.label()
        };
        ui.label(egui::RichText::new(format!("Profile  ·  {runtime_tag}")).size(11.5).color(tokens.dim));
        let sum = profile.summary();
        let galley = elide(ui, &sum, theme::medium(13.0), tokens.text, room);
        ui.add(egui::Label::new(galley));
        let sub = if app.settings.meta(&slug).use_custom_profile {
            "Per-game profile active"
        } else {
            "Using global default profile"
        };
        ui.label(egui::RichText::new(sub).size(11.5).color(tokens.dim));
    });

    // Right: Primary Play / Stop CTA button (mirroring Mr. Ripper's Rip button!)
    let top = rect.top() + 14.0;
    let place = Rect::from_min_size(pos2(rect.right() - 26.0 - btn_w, top), vec2(btn_w, 44.0));
    if running_this {
        if ui
            .put(place, |ui: &mut Ui| danger_button(ui, icons::STOP, "Stop game", place.size(), true))
            .clicked()
        {
            app.stop_running();
        }
    } else {
        let needs_install = platform == GamePlatform::WindowsPc
            && app.games[idx].installed_exe.is_none()
            && app.games[idx].manifest.installer.is_some()
            && profile.custom_exe.as_deref().is_none_or(|s| s.trim().is_empty());
        let label = if is_demo {
            "Demo game"
        } else if running_any {
            "Another running"
        } else if needs_install {
            "Install & Play"
        } else {
            "Play"
        };
        let enabled = !is_demo && !running_any;
        if ui
            .put(place, |ui: &mut Ui| primary_button(ui, icons::PLAY, label, place.size(), enabled))
            .clicked()
        {
            let ctx = ui.ctx().clone();
            app.launch_selected(LaunchMode::Play, ctx);
        }
    }

    // Secondary action link underneath (matching Mr. Ripper's "Back up disc" link)
    let under_rect = Rect::from_min_size(pos2(place.left(), place.bottom() + 4.0), vec2(btn_w, 24.0));
    let mut under = ui.new_child(
        UiBuilder::new()
            .max_rect(under_rect)
            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight))
            .id_salt("launch secondary"),
    );
    if running_this || !app.last_log.is_empty() {
        if kit::link(&mut under, "View launch log").clicked() {
            app.show_log = true;
        }
    } else if platform == GamePlatform::WindowsPc && !is_demo
        && kit::link(&mut under, "Run installer").clicked() {
            let ctx = under.ctx().clone();
            app.launch_selected(LaunchMode::Install, ctx);
        }
}

pub fn log_modal(app: &mut App, ctx: &egui::Context) {
    if !app.show_log {
        return;
    }
    let lines = if let Some(run) = &app.running {
        run.log_snapshot()
    } else {
        app.last_log.clone()
    };

    let modal = egui::Modal::new(egui::Id::unique("launch log modal")).show(ctx, |ui| {
        ui.set_width(700.0);
        let mut close = false;
        kit::heading(ui, "Launch log", 16.0, |ui| {
            close = kit::icon_button(ui, icons::X, "Close").clicked();
        });
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(t().field)
            .corner_radius(RADIUS)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .id_salt("launch log scroll")
                    .max_height(380.0)
                    .auto_shrink([false, true])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if lines.is_empty() {
                            dim(ui, "No launch output recorded yet.");
                        }
                        for line in &lines {
                            let color = match line.kind {
                                LogKind::Error => t().error,
                                LogKind::Warn => t().warning,
                                LogKind::Stderr => mix(t().text, t().warning, 0.35),
                                LogKind::Info => t().accent_ink,
                                LogKind::Stdout => t().text,
                            };
                            ui.add(egui::Label::new(egui::RichText::new(&line.text).font(theme::mono(11.5)).color(color)).wrap());
                        }
                    });
            });
        ui.add_space(8.0);
        if primary_button(ui, icons::COPY, "Copy log", vec2(130.0, 34.0), !lines.is_empty()).clicked() {
            let joined = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
            ui.ctx().copy_text(joined);
        }
        close
    });
    if modal.inner || modal.should_close() {
        app.show_log = false;
    }
}

pub fn lightbox_modal(app: &mut App, ctx: &egui::Context) {
    let Some(path) = app.lightbox.clone() else { return };
    let tex = app.screenshot_texture(ctx, &path);
    let modal = egui::Modal::new(egui::Id::unique("screenshot lightbox")).show(ctx, |ui| {
        ui.set_max_width(920.0);
        let mut close = false;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        kit::heading(ui, &name, 15.0, |ui| {
            close = kit::icon_button(ui, icons::X, "Close").clicked();
            if kit::icon_button(ui, icons::FOLDER_OPEN, "Open image").clicked() {
                let _ = open::that(&path);
            }
        });
        ui.add_space(6.0);
        if let Some(tex) = tex {
            let sz = tex.resolution_vec2();
            let scale = (880.0 / sz.x).min(560.0 / sz.y).min(1.0);
            ui.image((tex.id(), sz * scale));
        } else {
            dim(ui, "Could not load image.");
        }
        close
    });
    if modal.inner || modal.should_close() {
        app.lightbox = None;
    }
}

fn commit_profile(
    app: &mut App,
    slug: &str,
    custom: bool,
    before_custom: bool,
    profile: LaunchProfile,
    before: LaunchProfile,
) {
    if custom != before_custom || profile != before {
        if custom {
            let meta = app.settings.meta_mut(slug);
            meta.use_custom_profile = true;
            meta.profile = profile;
        } else {
            if before_custom {
                let meta = app.settings.meta_mut(slug);
                meta.use_custom_profile = false;
            }
            if profile != before {
                app.settings.defaults = profile;
            }
        }
        app.settings.save();
    }
}

fn selectable_pill(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let tokens = t();
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        if selected { theme::medium(12.0) } else { theme::body(12.0) },
        if selected { tokens.accent_ink } else { tokens.text },
    );
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(16.0, 10.0), Sense::click());
    ui.painter().rect(
        rect,
        RADIUS,
        if selected {
            tokens.accent_soft
        } else if resp.hovered() {
            tokens.hover
        } else {
            tokens.raised
        },
        Stroke::new(1.0, if selected { tokens.accent } else { tokens.field_border }),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5),
        galley,
        if selected { tokens.accent_ink } else { tokens.text },
    );
    resp.clicked()
}

fn detail(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(124.0, 18.0), |ui| {
            ui.label(egui::RichText::new(label).size(12.5).color(t().dim));
        });
        ui.add(egui::Label::new(egui::RichText::new(value).size(12.5)).wrap());
    });
}

fn format_clock(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}
