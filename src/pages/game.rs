//! Cinematic Game Showcase page: full-bleed hero, upfront Play & Configure bar, Overview (screenshots, notes, saves), Saves & Media, and Disc & Files.
use super::configure::ConfigTab;
use crate::app::{App, ToastLevel};
use crate::artwork;
#[cfg(target_os = "linux")]
use crate::config::HudMode;
use crate::config::{LaunchProfile, QuickPreset, ShaderPreset};
#[cfg(windows)]
use crate::config::WindowMode;
use crate::icons;
use crate::kit::{
    self, bytes, disc_size, card, chip, danger_button, dim, elide, format_clock, hero_button, notice, paint_hero_backdrop,
    paint_image_cover, paint_poster_art, pill_button, playtime, primary_button, underline_tabs,
};
use crate::launcher::{LaunchMode, LogKind};
use crate::library::GamePlatform;
use crate::saves;
use crate::screenshots;
use crate::theme::{self, PANEL_RADIUS, RADIUS, mix, platform_color, t};
use eframe::egui::{
    self, Align, Align2, Color32, Layout, Margin, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameTab {
    #[default]
    Overview,
    Saves,
    Files,
}

const TABS: [(GameTab, &str, &str); 3] = [
    (GameTab::Overview, icons::SPARKLE, "Overview"),
    (GameTab::Saves, icons::FLOPPY_DISK, "Saves & Media"),
    (GameTab::Files, icons::HARD_DRIVE, "Disc & Files"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(idx) = app.selected.filter(|&i| i < app.games.len()) else {
        super::library::show(app, ui);
        return;
    };

    egui::ScrollArea::vertical()
        .id_salt("game showcase scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // 1. Full-bleed cinematic hero banner
            hero_header(app, ui, idx);

            // 2. Centered content stage beneath the hero
            let max_w = 1140.0;
            let side = ((ui.available_width() - max_w) * 0.5).clamp(24.0, 200.0) as i8;
            egui::Frame::new()
                .inner_margin(Margin { left: side, right: side, top: 8, bottom: 32 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    let slug = app.games[idx].slug().to_owned();
                    let eff_profile = app.settings.effective_profile(&slug);
                    let no_custom_exe = eff_profile.custom_exe.as_deref().is_none_or(|s| s.trim().is_empty());
                    if app.games[idx].copy_protected && no_custom_exe && !eff_profile.runtime_mode.is_vm() {
                        notice(ui, icons::WARNING, t().warning, crate::launcher::COPY_PROTECTED);
                        ui.add_space(12.0);
                    } else if cfg!(windows)
                        && app.games[idx].safedisc_on_disc
                        && app.games[idx].bad_sectors.is_none()
                        && no_custom_exe
                        && !eff_profile.runtime_mode.is_vm()
                    {
                        egui::Frame::new()
                            .fill(mix(t().panel, t().warning, if t().dark { 0.14 } else { 0.10 }))
                            .stroke(Stroke::new(1.0, mix(t().border, t().warning, 0.45)))
                            .corner_radius(RADIUS + 2)
                            .inner_margin(Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(icons::WARNING).font(theme::icon(18.0)).color(t().warning));
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new("SafeDisc copy protection detected on this ISO (secdrv.sys)")
                                                .font(theme::semibold(13.0)),
                                        );
                                        dim(
                                            ui,
                                            "Place bad-sectors.txt beside this ISO for Mr. Player's built-in Windows SafeDisc shim (no admin needed), or switch to a VirtualBox, DOSBox-X, 86Box, or QEMU retro VM.",
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if kit::button(ui, icons::SLIDERS_H, "Set VM Runtime…").clicked() {
                                            app.configure_tab = ConfigTab::Launch;
                                            app.configure_open = true;
                                        }
                                    });
                                });
                            });
                        ui.add_space(12.0);
                    }

                    if app.games[idx].manifest.has_audio_tracks && app.games[idx].manifest.platform == GamePlatform::WindowsPc {
                        notice(ui, icons::INFO, t().accent_ink, "This disc also has music tracks, which a disc image cannot hold. The game runs without that music.");
                        ui.add_space(12.0);
                    }

                    underline_tabs(ui, &mut app.game_tab, &TABS);
                    ui.add_space(14.0);

                    match app.game_tab {
                        GameTab::Overview => overview_tab(app, ui, idx),
                        GameTab::Saves => saves_media_tab(app, ui, idx),
                        GameTab::Files => files_tab(app, ui, idx),
                    }
                });
        });
}

fn hero_header(app: &mut App, ui: &mut Ui, idx: usize) {
    let tokens = t();
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let size = app.games[idx].size_bytes;
    let game_dir = app.games[idx].dir.clone();
    let is_demo = app.games[idx].demo;
    let has_autorun = app.games[idx].manifest.autorun.is_some();
    let needs_install = app.game_needs_install(idx);
    let running_this = app.running_index() == Some(idx);
    let running_any = app.running.as_ref().is_some_and(|r| r.is_running());
    let elapsed = app
        .running
        .as_ref()
        .filter(|r| r.is_running() && r.slug == slug)
        .map(|r| r.elapsed_secs())
        .unwrap_or(0);

    let meta = app.settings.meta(&slug);
    let profile = app.settings.effective_profile(&slug);
    let cover = app.game_cover(ui.ctx(), idx);
    let hero = app.game_hero(ui.ctx(), idx);
    let accent_tint = hero
        .as_ref()
        .and_then(|a| a.accent)
        .or_else(|| cover.as_ref().and_then(|a| a.accent))
        .unwrap_or_else(|| platform_color(platform));

    let full_w = ui.available_width();
    let hero_h = 276.0;
    let (hero_rect, _) = ui.allocate_exact_size(vec2(full_w, hero_h), Sense::hover());

    paint_hero_backdrop(
        ui,
        hero_rect,
        hero.as_ref().map(|a| &a.texture),
        accent_tint,
        platform,
        0.0,
    );

    let inner_w = full_w.min(1140.0 + 48.0) - 48.0;
    let pad_x = ((full_w - inner_w) * 0.5).max(24.0);
    let inner = Rect::from_min_max(
        pos2(hero_rect.left() + pad_x, hero_rect.top() + 26.0),
        pos2(hero_rect.right() - pad_x, hero_rect.bottom() - 16.0),
    );

    // Poster on left (with hover "Change Cover" button)
    let poster_h = 218.0;
    let poster_w = 152.0;
    let poster_rect = Rect::from_min_size(pos2(inner.left(), inner.bottom() - poster_h), vec2(poster_w, poster_h));
    ui.painter().add(
        egui::Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if tokens.dark { 145 } else { 65 }),
        }
        .as_shape(poster_rect, PANEL_RADIUS),
    );
    let poster_resp = ui
        .interact(poster_rect, ui.scope_id().with(("hero poster", &slug)), Sense::click())
        .on_hover_text("Click to change cover artwork");
    let poster_hover = ui.ctx().animate_bool_responsive(poster_resp.id, poster_resp.hovered());
    paint_poster_art(ui, poster_rect, cover.as_ref(), platform, &title, running_this, poster_hover);

    if poster_hover > 0.05 {
        let pill = Rect::from_center_size(
            pos2(poster_rect.center().x, poster_rect.bottom() - 22.0),
            vec2(110.0, 26.0),
        );
        ui.painter().rect(
            pill,
            99,
            tokens.glass.gamma_multiply(poster_hover),
            Stroke::new(1.0, tokens.glass_stroke.gamma_multiply(poster_hover)),
            StrokeKind::Inside,
        );
        ui.painter().text(
            pill.center(),
            Align2::CENTER_CENTER,
            "Change Cover",
            theme::semibold(11.0),
            Color32::WHITE.gamma_multiply(poster_hover),
        );
    }
    if poster_resp.clicked() {
        app.pick_cover_for(&slug);
    }

    // Main hero metadata & action column
    let col_rect = Rect::from_min_max(
        pos2(poster_rect.right() + 28.0, inner.top()),
        inner.max,
    );
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(col_rect)
            .layout(Layout::top_down(Align::Min))
            .id_salt("game hero col"),
    );

    // Top row: platform + status chips on left, star + folder + overflow on right
    col.horizontal(|ui| {
        chip(ui, platform.label(), platform_color(platform));
        if running_this {
            chip(ui, &format!("{}  ·  {}", app.running.as_ref().map_or("Playing", |r| r.doing()), format_clock(elapsed)), tokens.good);
        } else if needs_install {
            chip(ui, "Setup required", tokens.warning);
        } else {
            chip(ui, "Ready to play", tokens.good);
        }
        if meta.use_custom_profile {
            chip(ui, "Custom profile", tokens.accent_ink);
        }
        if app.games[idx].standalone_iso {
            chip(ui, "Raw ISO", tokens.dim);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more = kit::icon_button(ui, icons::MORE, "More actions");
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(210.0);
                if ui.button("Change cover artwork…").clicked() {
                    app.pick_cover_for(&slug);
                    ui.close();
                }
                if ui.button("Change hero banner…").clicked() {
                    app.pick_hero_for(&slug);
                    ui.close();
                }
                if artwork::has_custom_cover(&slug) && ui.button("Reset custom cover").clicked() {
                    app.clear_cover_for(&slug);
                    ui.close();
                }
                if artwork::has_custom_hero(&slug) && ui.button("Reset custom hero").clicked() {
                    app.clear_hero_for(&slug);
                    ui.close();
                }
                ui.separator();
                if ui.button("Open game folder").clicked() {
                    let _ = open::that(&game_dir);
                    ui.close();
                }
                #[cfg(windows)]
                if app.games[idx].iso_path.is_some() {
                    if ui.button("Mount virtual CD & browse").clicked() {
                        app.mount_iso_now(idx);
                        ui.close();
                    }
                    if ui.button("Eject virtual CD").clicked() {
                        app.eject_iso_now(idx);
                        ui.close();
                    }
                }
                if app.games[idx].standalone_iso
                    && let Some(iso_p) = app.games[idx].iso_path.clone()
                    && ui.button("Remove ISO from library").clicked()
                {
                    app.remove_iso_file(&iso_p);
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
                if ui.button("View launch log").clicked() {
                    app.show_log = true;
                    ui.close();
                }
            });

            let star_color = if meta.favorite { tokens.warning } else { tokens.dim };
            let star_tip = if meta.favorite { "Remove from favorites" } else { "Add to favorites" };
            let star_resp = if meta.favorite {
                kit::icon_button_filled(ui, icons::STAR, star_tip, star_color)
            } else {
                kit::icon_button_colored(ui, icons::STAR, star_tip, star_color)
            };
            if star_resp.clicked() {
                app.toggle_favorite(&slug);
            }
            if kit::icon_button(ui, icons::FOLDER_OPEN, "Open game folder").clicked() {
                let _ = open::that(&game_dir);
            }
        });
    });

    col.add_space(6.0);
    let title_gal = elide(&col, &title, theme::bold(32.0), tokens.text, col_rect.width());
    col.add(egui::Label::new(title_gal));
    col.add_space(4.0);

    // Stats line
    let mut stats = vec![playtime(meta.playtime_secs), disc_size(size)];
    if meta.launch_count > 0 {
        stats.push(format!(
            "{} session{}",
            meta.launch_count,
            if meta.launch_count == 1 { "" } else { "s" }
        ));
    }
    if let Some(ts) = meta.last_played_unix {
        stats.push(format!("Last played {}", saves::format_timestamp(ts)));
    }
    col.label(egui::RichText::new(stats.join("   ·   ")).size(13.0).color(tokens.dim));

    col.add_space(16.0);

    // Upfront Primary Action Bar: Play + Configure + Quick Presets
    col.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
        if running_this {
            if danger_button(ui, icons::STOP, "Stop Game", vec2(168.0, 42.0), true).clicked() {
                app.stop_running();
            }
        } else {
            let label = if is_demo {
                "Demo Game"
            } else if running_any {
                "Another Running"
            } else if needs_install {
                "Install & Play"
            } else {
                "Play"
            };
            let enabled = !is_demo && !running_any;
            if primary_button(ui, icons::PLAY, label, vec2(168.0, 42.0), enabled).clicked() {
                let ctx = ui.ctx().clone();
                app.launch_selected(LaunchMode::Play, ctx);
            }
        }

        if hero_button(ui, icons::SLIDERS_H, "Configure", meta.use_custom_profile).clicked() {
            app.configure_open = !app.configure_open;
        }

        // Compact quick-preset menu button
        let preset_btn = hero_button(ui, icons::SPARKLE, &format!("Preset: {}", profile.upscaler.short()), false);
        egui::Popup::menu(&preset_btn).show(|ui| {
            ui.set_min_width(240.0);
            for preset in QuickPreset::ALL {
                let mut job = egui::text::LayoutJob::default();
                job.append(preset.label(), 0.0, egui::TextFormat::simple(theme::semibold(13.0), tokens.text));
                job.append(&format!("\n{}", preset.note()), 0.0, egui::TextFormat::simple(theme::body(11.0), tokens.dim));
                if ui.selectable_label(false, job).clicked() {
                    let m = app.settings.meta_mut(&slug);
                    m.use_custom_profile = true;
                    m.profile.apply_preset(preset);
                    app.settings.save();
                    app.toast(ToastLevel::Info, format!("Applied {} preset to {title}", preset.label()));
                    ui.close();
                }
            }
        });
    });

    col.add_space(14.0);

    // Live Runtime & Upscaler Status Chips
    col.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (label, tint) in runtime_badges(app, &app.games[idx], platform, &profile) {
            chip(ui, &label, tint);
        }
    });
}

fn runtime_badges(
    app: &App,
    game: &crate::library::GameEntry,
    platform: GamePlatform,
    profile: &LaunchProfile,
) -> Vec<(String, Color32)> {
    #[cfg(not(windows))]
    let _ = game;
    let tokens = t();
    let mut badges = Vec::new();

    if profile.runtime_mode.is_vm() {
        let vm_tag = if profile.runtime_mode == crate::config::RuntimeMode::VirtualBox && !profile.vm_name.trim().is_empty() {
            format!("VirtualBox · {}", profile.vm_name.trim())
        } else {
            profile.runtime_mode.label().to_owned()
        };
        badges.push((vm_tag, tokens.accent_ink));
        badges.push(("Raw ISO → Virtual Drive".into(), tokens.good));
        return badges;
    }

    match platform {
        GamePlatform::WindowsPc | GamePlatform::Generic => {
            #[cfg(windows)]
            {
                badges.push(("Virtual CD · Windows".into(), platform_color(GamePlatform::WindowsPc)));
                if game.safedisc_on_disc {
                    badges.push((
                        if game.bad_sectors.is_some() {
                            "SafeDisc Shim Ready"
                        } else {
                            "SafeDisc Shim"
                        }
                        .into(),
                        tokens.good,
                    ));
                }
                if profile.use_dgvoodoo {
                    if app.tools.dgvoodoo.is_some() {
                        badges.push(("dgVoodoo 2 Ready".into(), tokens.good));
                    } else {
                        badges.push(("dgVoodoo 2 Not Installed".into(), tokens.dim));
                    }
                }
                if profile.window_mode != WindowMode::Windowed && app.tools.magpie.is_some() {
                    badges.push(("Magpie Fallback Armed".into(), tokens.accent_ink));
                }
                if profile.win_high_dpi_aware {
                    badges.push(("High-DPI".into(), tokens.dim));
                }
            }
            #[cfg(not(windows))]
            {
                if app.tools.wine.is_some() {
                    badges.push(("Wine".into(), platform_color(GamePlatform::WindowsPc)));
                } else {
                    badges.push(("Wine Missing".into(), tokens.warning));
                }
                if profile.use_gamescope {
                    if app.tools.gamescope.is_some() {
                        badges.push((format!("Gamescope · {}", profile.upscaler.short()), tokens.good));
                    } else {
                        badges.push(("Gamescope Missing".into(), tokens.warning));
                    }
                }
                if profile.shader != ShaderPreset::None && app.tools.vkbasalt {
                    badges.push((format!("vkBasalt · {}", profile.shader.short()), tokens.accent_ink));
                }
                #[cfg(target_os = "linux")]
                if profile.hud != HudMode::Off && app.tools.mangohud.is_some() {
                    badges.push(("MangoHud".into(), tokens.dim));
                }
                if profile.gamemode && app.tools.gamemoderun.is_some() {
                    badges.push(("GameMode".into(), tokens.dim));
                }
            }
        }
        GamePlatform::DosPc => {
            let emu = if app.tools.dosbox_is_staging {
                "DOSBox-Staging"
            } else if app.tools.dosbox.is_some() {
                "DOSBox"
            } else {
                "DOSBox Missing"
            };
            badges.push((emu.into(), if app.tools.dosbox.is_some() { tokens.good } else { tokens.warning }));
            badges.push((format!("Scale {}", profile.resolution_scale.short()), tokens.accent_ink));
        }
        GamePlatform::PlayStation => {
            let ok = app.tools.duckstation.is_some() || app.tools.retroarch.is_some();
            let name = if app.tools.duckstation.is_some() {
                "DuckStation"
            } else if app.tools.retroarch.is_some() {
                "RetroArch"
            } else {
                "Emulator Missing"
            };
            badges.push((name.into(), if ok { tokens.good } else { tokens.warning }));
            badges.push((format!("Scale {}", profile.resolution_scale.short()), tokens.accent_ink));
        }
        GamePlatform::PlayStation2 => {
            let ok = app.tools.pcsx2.is_some() || app.tools.retroarch.is_some();
            let name = if app.tools.pcsx2.is_some() {
                "PCSX2"
            } else if app.tools.retroarch.is_some() {
                "RetroArch"
            } else {
                "Emulator Missing"
            };
            badges.push((name.into(), if ok { tokens.good } else { tokens.warning }));
            badges.push((format!("Scale {}", profile.resolution_scale.short()), tokens.accent_ink));
        }
        GamePlatform::Psp => {
            let ok = app.tools.ppsspp.is_some() || app.tools.retroarch.is_some();
            let name = if app.tools.ppsspp.is_some() {
                "PPSSPP"
            } else if app.tools.retroarch.is_some() {
                "RetroArch"
            } else {
                "Emulator Missing"
            };
            badges.push((name.into(), if ok { tokens.good } else { tokens.warning }));
            badges.push((format!("Scale {}", profile.resolution_scale.short()), tokens.accent_ink));
        }
        GamePlatform::GameCube | GamePlatform::Wii => {
            let ok = app.tools.dolphin.is_some();
            badges.push((
                if ok { "Dolphin" } else { "Dolphin Missing" }.into(),
                if ok { tokens.good } else { tokens.warning },
            ));
            badges.push((format!("EFB {}", profile.resolution_scale.short()), tokens.accent_ink));
            if profile.console_widescreen {
                badges.push(("16:9 Hack".into(), tokens.dim));
            }
        }
    }

    badges.push((format!("{}×{}", profile.output_width, profile.output_height), tokens.dim));
    badges.push((profile.window_mode.label().into(), tokens.dim));
    if profile.shader != ShaderPreset::None {
        badges.push((profile.shader.short().into(), tokens.accent_ink));
    }
    badges
}

fn overview_tab(app: &mut App, ui: &mut Ui, idx: usize) {
    let avail = ui.available_width();
    if avail >= 820.0 {
        let gap = 16.0;
        let left_w = ((avail - gap) * 0.60).floor();
        let right_w = avail - gap - left_w;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                overview_screenshots_card(app, ui, idx);
                ui.add_space(14.0);
                overview_notes_card(app, ui, idx);
            });
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                overview_profile_card(app, ui, idx);
                ui.add_space(14.0);
                overview_saves_card(app, ui, idx);
                ui.add_space(14.0);
                overview_bundle_card(app, ui, idx);
            });
        });
    } else {
        overview_profile_card(app, ui, idx);
        ui.add_space(14.0);
        overview_screenshots_card(app, ui, idx);
        ui.add_space(14.0);
        overview_saves_card(app, ui, idx);
        ui.add_space(14.0);
        overview_notes_card(app, ui, idx);
        ui.add_space(14.0);
        overview_bundle_card(app, ui, idx);
    }
}

fn overview_screenshots_card(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let shots = screenshots::list(&slug);

    card(ui, |ui| {
        kit::heading(ui, "Screenshots", 15.5, |ui| {
            if !shots.is_empty() && kit::link(ui, "All media →").clicked() {
                app.game_tab = GameTab::Saves;
            }
            if kit::button(ui, icons::IMAGE, "Import").clicked() {
                app.import_screenshot(&slug);
            }
            if kit::button(ui, icons::CAMERA, "Capture").clicked() {
                app.capture_screenshot(&slug);
            }
        });
        ui.add_space(10.0);

        if shots.is_empty() {
            egui::Frame::new()
                .fill(t().raised)
                .stroke(Stroke::new(1.0, t().border_subtle))
                .corner_radius(RADIUS + 2)
                .inner_margin(Margin::symmetric(16, 22))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(icons::IMAGES).font(theme::icon(28.0)).color(t().muted));
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("No screenshots captured yet").font(theme::medium(13.0)));
                        dim(ui, "Snap gameplay shots anytime — any screenshot can also be set as this game's hero banner.");
                    });
                });
        } else {
            let preview = &shots[..shots.len().min(3)];
            let gap = 10.0;
            let cols = preview.len().max(1);
            let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).max(120.0);
            let tile_h = (tile_w * 0.58).clamp(88.0, 148.0);
            let mut set_hero_path = None;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for item in preview {
                    let tex = app.screenshot_texture(ui.ctx(), &item.path);
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                    ui.painter().rect(
                        rect,
                        RADIUS + 1,
                        t().field,
                        Stroke::new(1.0, if resp.hovered() { t().accent } else { t().border }),
                        StrokeKind::Inside,
                    );
                    if let Some(tex) = tex {
                        paint_image_cover(ui, rect.shrink(1.0), &tex, RADIUS, Color32::WHITE);
                    }
                    let hero_r = Rect::from_min_size(pos2(rect.right() - 28.0, rect.top() + 6.0), vec2(22.0, 22.0));
                    let hero_resp = ui
                        .interact(hero_r, ui.scope_id().with(("ov hero", &item.path)), Sense::click())
                        .on_hover_text("Use as Hero Banner");
                    if resp.hovered() || hero_resp.hovered() {
                        ui.painter().rect_filled(hero_r, 6, t().glass);
                        kit::icon_text(ui, hero_r.center(), icons::SPARKLE, 12.0, t().accent_ink);
                    }
                    if hero_resp.clicked() {
                        set_hero_path = Some(item.path.clone());
                    } else if resp.clicked() {
                        app.lightbox = Some(item.path.clone());
                    }
                }
            });
            if let Some(p) = set_hero_path {
                app.set_hero_from_path(&slug, &p);
            }
        }
    });
}

fn overview_notes_card(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let mut notes = app.settings.meta(&slug).notes;
    let before = notes.clone();

    card(ui, |ui| {
        kit::heading(ui, "Game Notes", 15.5, |ui| {
            ui.label(
                egui::RichText::new(if notes.trim().is_empty() { "Auto-saved" } else { "Saved" })
                    .size(11.5)
                    .color(t().muted),
            );
        });
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::multiline(&mut notes)
                .hint_text("Jot down CD keys, cheat codes, controller tweaks, or where you left off…")
                .desired_rows(5)
                .desired_width(ui.available_width()),
        );
    });

    if notes != before {
        app.settings.meta_mut(&slug).notes = notes;
        app.settings.save();
    }
}

fn overview_profile_card(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let platform = app.games[idx].manifest.platform;
    let meta = app.settings.meta(&slug);
    let profile = app.settings.effective_profile(&slug);

    card(ui, |ui| {
        kit::heading(ui, "Display & Graphics", 15.5, |ui| {
            if meta.use_custom_profile {
                chip(ui, "Custom", t().accent_ink);
            } else {
                chip(ui, "Global Default", t().dim);
            }
        });
        ui.add_space(8.0);

        kv_row(ui, "Runtime", profile.runtime_mode.label());
        kv_row(ui, "Upscaler", profile.upscaler.label());
        if platform.is_console() || platform == GamePlatform::DosPc {
            kv_row(ui, "Render scale", profile.resolution_scale.label());
        }
        kv_row(ui, "Output", &format!("{}×{} ({})", profile.output_width, profile.output_height, profile.window_mode.label()));
        kv_row(ui, "Aspect", profile.aspect_ratio.short());
        kv_row(ui, "Shader", profile.shader.label());
        kv_row(
            ui,
            "Quality",
            &format!(
                "AA {}  ·  AF {}  ·  {}",
                profile.anti_aliasing.label(),
                profile.anisotropic.label(),
                if profile.fps_limit == 0 {
                    "Uncapped".into()
                } else {
                    format!("{} fps", profile.fps_limit)
                }
            ),
        );

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for preset in QuickPreset::ALL {
                if pill_button(ui, preset.label(), false)
                    .on_hover_text(preset.note())
                    .clicked()
                {
                    let m = app.settings.meta_mut(&slug);
                    m.use_custom_profile = true;
                    m.profile.apply_preset(preset);
                    app.settings.save();
                    app.toast(ToastLevel::Info, format!("Applied {} preset", preset.label()));
                }
            }
        });

        ui.add_space(10.0);
        if kit::button_wide(ui, icons::SLIDERS_H, "Customize Display & Graphics…").clicked() {
            app.configure_tab = ConfigTab::Display;
            app.configure_open = true;
        }
    });
}

fn overview_saves_card(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let snapshots = saves::list(&slug);

    card(ui, |ui| {
        kit::heading(ui, "Save Snapshots", 15.5, |ui| {
            if kit::link(ui, "Manage all →").clicked() {
                app.game_tab = GameTab::Saves;
            }
        });
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 122.0).max(110.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.snapshot_label)
                    .hint_text("Snapshot label…")
                    .desired_width(edit_w),
            );
            if kit::button(ui, icons::FLOPPY_DISK, "Save").clicked() {
                let label = app.snapshot_label.clone();
                app.create_snapshot(idx, &label);
                app.snapshot_label.clear();
            }
        });

        ui.add_space(8.0);
        if snapshots.is_empty() {
            dim(ui, "No snapshots yet. Back up saves before big milestones.");
        } else {
            let mut restore_snap = None;
            for snap in snapshots.iter().take(3) {
                egui::Frame::new()
                    .fill(t().raised)
                    .corner_radius(RADIUS)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let g = elide(ui, &snap.label, theme::medium(12.5), t().text, ui.available_width() - 80.0);
                                ui.add(egui::Label::new(g));
                                dim(ui, format!("{} · {}", saves::format_timestamp(snap.created_unix), bytes(snap.bytes)));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if kit::link(ui, "Restore").clicked() {
                                    restore_snap = Some(snap.clone());
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(snap) = restore_snap {
                match saves::restore(&app.games[idx], &snap) {
                    Ok(()) => app.toast(ToastLevel::Info, format!("Restored \"{}\"", snap.label)),
                    Err(e) => app.toast(ToastLevel::Error, e),
                }
            }
        }
    });
}

fn overview_bundle_card(app: &mut App, ui: &mut Ui, idx: usize) {
    let g = &app.games[idx];
    let dir = g.dir.clone();
    let needs_install = app.game_needs_install(idx);

    card(ui, |ui| {
        kit::heading(ui, "Disc Bundle", 15.5, |ui| {
            if kit::link(ui, "Details →").clicked() {
                app.game_tab = GameTab::Files;
            }
        });
        ui.add_space(6.0);
        kv_row(ui, "Disc size", &disc_size(g.size_bytes));
        kv_row(
            ui,
            "Layout",
            if g.has_disc_dir { "Mount-free disc/ folder" } else { "ISO disc image" },
        );
        if !g.manifest.volume_label.is_empty() {
            kv_row(ui, "Volume", &g.manifest.volume_label);
        }
        kv_row(
            ui,
            "Status",
            if needs_install {
                "Installer ready"
            } else {
                "Ready to launch"
            },
        );
        ui.add_space(6.0);
        if kit::link(ui, "Open folder on disk").clicked() {
            let _ = open::that(&dir);
        }
    });
}

fn saves_media_tab(app: &mut App, ui: &mut Ui, idx: usize) {
    let slug = app.games[idx].slug().to_owned();
    let save_root = app.games[idx].save_root();
    let snapshots = saves::list(&slug);
    let shots = screenshots::list(&slug);

    // Artwork Manager Card
    card(ui, |ui| {
        kit::heading(ui, "Cover & Hero Artwork", 15.5, |ui| {
            if kit::button(ui, icons::IMAGES, "Set Hero Banner…").clicked() {
                app.pick_hero_for(&slug);
            }
            if kit::button(ui, icons::IMAGE, "Set Cover Art…").clicked() {
                app.pick_cover_for(&slug);
            }
        });
        ui.add_space(4.0);
        dim(ui, "Custom covers and hero banners are stored in Mr. Player's data folder and override disc icons cleanly.");
        if artwork::has_custom_cover(&slug) || artwork::has_custom_hero(&slug) {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if artwork::has_custom_cover(&slug) && kit::link(ui, "Reset custom cover").clicked() {
                    app.clear_cover_for(&slug);
                }
                if artwork::has_custom_hero(&slug) && kit::link(ui, "Reset custom hero").clicked() {
                    app.clear_hero_for(&slug);
                }
            });
        }
    });

    ui.add_space(14.0);

    // Save Snapshots Card
    card(ui, |ui| {
        kit::heading(ui, "Save Snapshots", 15.5, |ui| {
            if let Some(root) = &save_root
                && kit::link(ui, "Open save folder").clicked()
            {
                let _ = open::that(root);
            }
        });
        dim(
            ui,
            "Capture emulator-style save slots anytime. Restoring automatically backs up your current save files first.",
        );
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 180.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.snapshot_label)
                    .hint_text("Label (e.g. Before final boss, Chapter 3…)")
                    .desired_width(edit_w),
            );
            if kit::button(ui, icons::FLOPPY_DISK, "Save snapshot").clicked() {
                let label = app.snapshot_label.clone();
                app.create_snapshot(idx, &label);
                app.snapshot_label.clear();
            }
        });

        ui.add_space(12.0);
        if snapshots.is_empty() {
            dim(ui, "No snapshots taken for this game yet.");
        } else {
            let mut do_restore = None;
            let mut do_delete = None;
            for snap in &snapshots {
                egui::Frame::new()
                    .fill(t().raised)
                    .corner_radius(RADIUS + 1)
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(egui::RichText::new(&snap.label).font(theme::semibold(13.0)));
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
                ui.add_space(5.0);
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

    ui.add_space(14.0);

    // Screenshots Gallery Card
    card(ui, |ui| {
        kit::heading(ui, "Screenshots Gallery", 15.5, |ui| {
            if kit::link(ui, "Open folder").clicked() {
                let dir = screenshots::screenshots_dir(&slug);
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that(&dir);
            }
            if kit::button(ui, icons::IMAGE, "Import…").clicked() {
                app.import_screenshot(&slug);
            }
            if kit::button(ui, icons::CAMERA, "Capture").clicked() {
                app.capture_screenshot(&slug);
            }
        });
        ui.add_space(10.0);

        if shots.is_empty() {
            dim(ui, "No screenshots yet. Capture one while playing or import an image.");
        } else {
            let cols = if ui.available_width() >= 760.0 { 3 } else { 2 };
            let gap = 12.0;
            let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).max(140.0);
            let tile_h = tile_w * 0.58;
            let mut del_path = None;
            let mut hero_path = None;

            for chunk in shots.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for item in chunk {
                        let tex = app.screenshot_texture(ui.ctx(), &item.path);
                        let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                        ui.painter().rect(
                            rect,
                            RADIUS + 1,
                            t().field,
                            Stroke::new(1.0, if resp.hovered() { t().accent } else { t().border }),
                            StrokeKind::Inside,
                        );
                        if let Some(tex) = tex {
                            paint_image_cover(ui, rect.shrink(1.0), &tex, RADIUS, Color32::WHITE);
                        }
                        let del_rect = Rect::from_min_size(pos2(rect.right() - 30.0, rect.top() + 6.0), vec2(24.0, 24.0));
                        let hero_rect = Rect::from_min_size(pos2(del_rect.left() - 30.0, rect.top() + 6.0), vec2(24.0, 24.0));
                        let del_resp = ui
                            .interact(del_rect, ui.scope_id().with(("del shot", &item.path)), Sense::click())
                            .on_hover_text("Delete screenshot");
                        let hero_resp = ui
                            .interact(hero_rect, ui.scope_id().with(("hero shot", &item.path)), Sense::click())
                            .on_hover_text("Set as Hero Banner");

                        if resp.hovered() || del_resp.hovered() || hero_resp.hovered() {
                            ui.painter().rect_filled(hero_rect, 6, t().glass);
                            kit::icon_text(ui, hero_rect.center(), icons::SPARKLE, 13.0, t().accent_ink);
                            ui.painter().rect_filled(del_rect, 6, t().glass);
                            kit::icon_text(ui, del_rect.center(), icons::TRASH, 13.0, t().error);
                        }
                        if del_resp.clicked() {
                            del_path = Some(item.path.clone());
                        } else if hero_resp.clicked() {
                            hero_path = Some(item.path.clone());
                        } else if resp.clicked() {
                            app.lightbox = Some(item.path.clone());
                        }
                    }
                });
                ui.add_space(gap);
            }
            if let Some(p) = hero_path {
                app.set_hero_from_path(&slug, &p);
            }
            if let Some(p) = del_path {
                match screenshots::delete(&p) {
                    Ok(()) => {
                        app.shot_textures.remove(&p);
                        app.hero_cache_invalidate(&slug);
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
    let profile = app.settings.effective_profile(&slug);

    card(ui, |ui| {
        kit::heading(ui, "Mr. Ripper Bundle", 15.5, |ui| {
            if kit::button(ui, icons::SLIDERS_H, "Edit Launch Overrides…").clicked() {
                app.configure_tab = ConfigTab::Launch;
                app.configure_open = true;
            }
            if kit::link(ui, "Open folder").clicked() {
                let _ = open::that(&g.dir);
            }
        });
        ui.add_space(8.0);
        detail(ui, "Folder", &g.dir.display().to_string());
        detail(ui, "Platform", g.manifest.platform.label());
        detail(ui, "Runtime", g.manifest.platform.emulator_hint());
        detail(ui, "Size on disk", &disc_size(g.size_bytes));
        if !g.manifest.volume_label.is_empty() {
            detail(ui, "Volume label", &g.manifest.volume_label);
        }
        if let Some(iso) = &g.iso_path {
            detail(ui, "Disc image", &iso.file_name().unwrap_or_default().to_string_lossy());
        }
        for disc in &g.more_discs {
            detail(ui, &format!("Disc {}", disc.number), &disc.iso.file_name().unwrap_or_default().to_string_lossy());
        }
        detail(
            ui,
            "Extracted disc/",
            if g.has_disc_dir {
                "Present (mount-free)"
            } else if cfg!(windows) {
                "Not extracted (uses ISO)"
            } else {
                "Not extracted (copied from the image when needed)"
            },
        );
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
        if let Some(custom_exe) = profile.custom_exe.as_deref().filter(|s| !s.trim().is_empty()) {
            detail(ui, "Custom exe", custom_exe);
        }
        if !profile.extra_args.trim().is_empty() {
            detail(ui, "Extra args", &profile.extra_args);
        }
        if !profile.extra_env.trim().is_empty() {
            detail(ui, "Extra env", &profile.extra_env);
        }

        if g.manifest.platform == GamePlatform::WindowsPc && !g.demo {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                #[cfg(windows)]
                if g.iso_path.is_some() {
                    if kit::button(ui, icons::DISC, "Mount Virtual CD").clicked() {
                        app.mount_iso_now(idx);
                    }
                    if kit::button(ui, icons::X, "Eject CD").clicked() {
                        app.eject_iso_now(idx);
                    }
                }
                if kit::button(ui, icons::WRENCH, "Run Disc Installer").clicked() {
                    let ctx = ui.ctx().clone();
                    app.launch_selected(LaunchMode::Install, ctx);
                }
                if g.manifest.autorun.is_some() && kit::button(ui, icons::DISC, "Autorun Menu").clicked() {
                    let ctx = ui.ctx().clone();
                    app.launch_selected(LaunchMode::AutorunMenu, ctx);
                }
                #[cfg(not(windows))]
                if kit::button(ui, icons::GEAR, "Winecfg").clicked() {
                    let ctx = ui.ctx().clone();
                    app.launch_selected(LaunchMode::Winecfg, ctx);
                }
                if kit::button(ui, icons::UNDO, "Reset Prefix").clicked() {
                    let ctx = ui.ctx().clone();
                    app.launch_selected(LaunchMode::ResetPrefix, ctx);
                }
            });
        }
    });

    ui.add_space(14.0);

    // Live command preview card
    card(ui, |ui| {
        let plan_res = crate::launcher::build_plan(&g, &profile, &app.tools, LaunchMode::Play);
        let copy_str = plan_res
            .as_ref()
            .ok()
            .map(|p| format!("{} {}", p.program.display(), p.args.join(" ")));

        kit::heading(ui, "Effective Launch Command", 15.5, |ui| {
            if kit::link(ui, "Show launch log").clicked() {
                app.show_log = true;
            }
            if let Some(cmd) = &copy_str
                && kit::button(ui, icons::COPY, "Copy").clicked()
            {
                ui.ctx().copy_text(cmd.clone());
                app.toast(ToastLevel::Info, "Copied launch command");
            }
        });
        ui.add_space(6.0);
        match plan_res {
            Ok(plan) => {
                let cmd_line = format!("{} {}", plan.program.display(), plan.args.join(" "));
                egui::Frame::new()
                    .fill(t().field)
                    .stroke(Stroke::new(1.0, t().border_subtle))
                    .corner_radius(RADIUS)
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(egui::RichText::new(cmd_line).font(theme::mono(11.5))).wrap());
                    });
                if !plan.notes.is_empty() {
                    ui.add_space(6.0);
                    for note in &plan.notes {
                        dim(ui, format!("• {note}"));
                    }
                }
            }
            Err(reason) => {
                dim(ui, reason);
            }
        }
    });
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
        ui.set_width(720.0);
        let mut close = false;
        kit::heading(ui, "Launch Log", 16.0, |ui| {
            close = kit::icon_button(ui, icons::X, "Close").clicked();
        });
        ui.add_space(8.0);
        egui::Frame::new()
            .fill(t().field)
            .stroke(Stroke::new(1.0, t().border))
            .corner_radius(RADIUS)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .id_salt("launch log scroll")
                    .max_height(400.0)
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
                            ui.add(
                                egui::Label::new(egui::RichText::new(&line.text).font(theme::mono(11.5)).color(color))
                                    .wrap(),
                            );
                        }
                    });
            });
        ui.add_space(10.0);
        if primary_button(ui, icons::COPY, "Copy log", vec2(130.0, 36.0), !lines.is_empty()).clicked() {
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
    let selected_slug = app.selected.and_then(|i| app.games.get(i)).map(|g| g.slug().to_owned());
    let mut set_as_hero = false;

    let modal = egui::Modal::new(egui::Id::unique("screenshot lightbox")).show(ctx, |ui| {
        ui.set_max_width(940.0);
        let mut close = false;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        kit::heading(ui, &name, 15.0, |ui| {
            close = kit::icon_button(ui, icons::X, "Close").clicked();
            if kit::icon_button(ui, icons::FOLDER_OPEN, "Open image").clicked() {
                let _ = open::that(&path);
            }
            if selected_slug.is_some() && kit::button(ui, icons::SPARKLE, "Set as Hero Banner").clicked() {
                set_as_hero = true;
            }
        });
        ui.add_space(8.0);
        if let Some(tex) = tex {
            let sz = tex.resolution_vec2();
            let scale = (900.0 / sz.x).min(580.0 / sz.y).min(1.0);
            ui.image((tex.id(), sz * scale));
        } else {
            dim(ui, "Could not load image.");
        }
        close
    });
    if set_as_hero && let Some(slug) = selected_slug {
        app.set_hero_from_path(&slug, &path);
    }
    if modal.inner || modal.should_close() {
        app.lightbox = None;
    }
}

fn kv_row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(88.0, 18.0), |ui| {
            ui.label(egui::RichText::new(label).size(12.0).color(t().dim));
        });
        let gal = elide(ui, value, theme::medium(12.5), t().text, ui.available_width());
        ui.add(egui::Label::new(gal));
    });
    ui.add_space(2.0);
}

fn detail(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui(vec2(132.0, 18.0), |ui| {
            ui.label(egui::RichText::new(label).size(12.5).color(t().dim));
        });
        ui.add(egui::Label::new(egui::RichText::new(value).size(12.5)).wrap());
    });
    ui.add_space(2.0);
}
