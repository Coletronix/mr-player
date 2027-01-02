//! Modern Settings page: library folders, showcase theme previews with Mr. Ripper sync, global defaults, runtimes, and shortcuts.
use super::column;
use crate::app::{App, ToastLevel};
#[cfg(target_os = "linux")]
use crate::config::HudMode;
use crate::config::{
    Anisotropic, AntiAliasing, AspectRatio, Looks, QuickPreset, ResolutionScale, ShaderPreset, Upscaler, WindowMode,
    read_mr_ripper_games_dir,
};
use crate::icons;
use crate::kit::{
    self, card, chip, choice, dim, icon_button, section, segmented, switch, underline_tabs,
};
use crate::theme::{self, ACCENTS, PANEL_RADIUS, RADIUS, THEMES, mix, t, with_alpha};
use crate::tools;
use eframe::egui::{
    self, Align, Align2, Frame, Layout, Margin, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Defaults,
    Tools,
    About,
}

const PAGES: [(Page, &str, &str); 4] = [
    (Page::General, icons::PALETTE, "Appearance & Library"),
    (Page::Defaults, icons::SLIDERS_H, "Global Defaults"),
    (Page::Tools, icons::WRENCH, "Runtimes & Tools"),
    (Page::About, icons::INFO, "About & Shortcuts"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    column(ui, "settings page", 840.0, |ui| {
        ui.label(egui::RichText::new("Settings").font(theme::bold(24.0)));
        ui.add_space(8.0);
        underline_tabs(ui, &mut app.settings_page, &PAGES);
        ui.add_space(14.0);

        match app.settings_page {
            Page::General => general(app, ui),
            Page::Defaults => defaults(app, ui),
            Page::Tools => tools_page(app, ui),
            Page::About => about(ui),
        }
    });
}

fn general(app: &mut App, ui: &mut Ui) {
    // Library folders card
    card(ui, |ui| {
        kit::heading(ui, "Game Library & Raw ISOs", 15.5, |ui| {
            if kit::button(ui, icons::REFRESH, "Rescan").clicked() {
                app.rescan();
            }
            if kit::button(ui, icons::DISC, "Add ISO…").clicked() {
                app.pick_iso_files();
            }
            if kit::button(ui, icons::FOLDER_PLUS, "Add folder…").clicked() {
                app.pick_extra_folder();
            }
        });
        ui.add_space(8.0);

        let mrr_dir = read_mr_ripper_games_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Not set in Mr. Ripper (falls back to ~/Games)".into());
        if switch(
            ui,
            &mut app.settings.use_mr_ripper_dir,
            "Read games folder from Mr. Ripper",
            &format!("Currently: {mrr_dir}"),
        )
        .changed()
        {
            app.settings.save();
            app.rescan();
        }

        section(ui, "Extra game folders");
        if app.settings.extra_dirs.is_empty() {
            dim(ui, "No extra folders added. You can also drag and drop any game folder onto the window.");
        } else {
            let mut remove_idx = None;
            for (i, dir) in app.settings.extra_dirs.iter().enumerate() {
                Frame::new()
                    .fill(t().raised)
                    .corner_radius(RADIUS)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(icons::FOLDER_OPEN).font(theme::icon(15.0)).color(t().dim));
                            ui.label(egui::RichText::new(dir.display().to_string()).font(theme::mono(12.0)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, icons::X, "Remove folder").clicked() {
                                    remove_idx = Some(i);
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(i) = remove_idx {
                app.settings.extra_dirs.remove(i);
                app.settings.save();
                app.rescan();
            }
        }

        section(ui, "Standalone raw disc images (.iso)");
        if app.settings.iso_files.is_empty() {
            dim(ui, "No standalone ISO files added yet. Drag any .iso onto the window or click Add ISO… above.");
        } else {
            let mut remove_iso = None;
            for (i, iso) in app.settings.iso_files.iter().enumerate() {
                Frame::new()
                    .fill(t().raised)
                    .corner_radius(RADIUS)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(icons::DISC).font(theme::icon(15.0)).color(t().accent));
                            ui.label(egui::RichText::new(iso.display().to_string()).font(theme::mono(12.0)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, icons::X, "Remove ISO from library").clicked() {
                                    remove_iso = Some(i);
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(i) = remove_iso {
                app.settings.iso_files.remove(i);
                app.settings.save();
                app.rescan();
            }
        }
    });

    ui.add_space(14.0);

    // Appearance card
    card(ui, |ui| {
        appearance(app, ui);
    });
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let tokens = t();
    kit::heading(ui, "Appearance & Palette", 15.5, |ui| {
        if app.looks.follow_mr_ripper {
            chip(ui, "Synced with Mr. Ripper", tokens.accent_ink);
        } else {
            chip(ui, "Custom Launcher Look", tokens.dim);
        }
    });
    ui.add_space(8.0);

    if switch(
        ui,
        &mut app.looks.follow_mr_ripper,
        "Sync palette & zoom with Mr. Ripper",
        "Reads theme, accent colour, and zoom from Mr. Ripper's window settings on startup",
    )
    .changed()
        && app.looks.follow_mr_ripper
        && let Some(rip) = Looks::read_mr_ripper()
    {
        app.looks.theme = rip.theme;
        app.looks.accent = rip.accent;
        app.looks.zoom = rip.zoom;
    }

    let mut system = app.looks.theme == "system";
    if switch(
        ui,
        &mut system,
        "Follow OS light / dark mode",
        "Automatically switches between Daylight and Obsidian with your system theme",
    )
    .changed()
    {
        app.looks.follow_mr_ripper = false;
        app.looks.theme = if system {
            "system"
        } else if tokens.dark {
            "dark"
        } else {
            "light"
        }
        .into();
    }

    section(ui, "Theme");
    let width = (ui.available_width() - 24.0) / 3.0;
    egui::Grid::new("launcher themes").spacing(vec2(12.0, 12.0)).show(ui, |ui| {
        for (index, entry) in THEMES.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(width, 106.0), Sense::click());
            let on = app.looks.theme == entry.id;
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, entry.name));
            let look = theme::resolve(entry.id, app.looks.accent);
            let picture = Rect::from_min_size(rect.min, vec2(width, 82.0));
            let painter = ui.painter();

            // Canvas
            painter.rect_filled(picture, 9, look.base);
            // Slim navigation rail
            let rail = Rect::from_min_size(picture.min, vec2(width * 0.22, 82.0));
            painter.rect_filled(rail, egui::CornerRadius { nw: 9, sw: 9, ne: 0, se: 0 }, look.side);
            painter.rect_filled(
                Rect::from_min_size(rail.min + vec2(8.0, 9.0), vec2(10.0, 10.0)),
                3,
                look.accent,
            );
            for line in 0..3 {
                let y = rail.top() + 28.0 + line as f32 * 10.0;
                painter.hline(
                    rail.left() + 8.0..=rail.right() - 8.0,
                    y,
                    Stroke::new(2.5, if line == 0 { look.accent_ink } else { mix(look.dim, look.side, 0.45) }),
                );
            }
            // Mini spotlight hero banner
            let hero = Rect::from_min_max(
                pos2(rail.right() + 8.0, picture.top() + 8.0),
                pos2(picture.right() - 8.0, picture.top() + 42.0),
            );
            kit::paint_rounded_gradient(
                painter,
                hero,
                5.0,
                mix(look.panel, look.accent, 0.35),
                look.panel,
                look.panel,
                mix(look.panel, look.accent, 0.12),
            );
            // Mini CTA button in spotlight
            painter.rect_filled(
                Rect::from_min_size(pos2(hero.left() + 24.0, hero.bottom() - 12.0), vec2(26.0, 7.0)),
                2,
                look.accent,
            );
            // Mini poster shelf row (3 cards)
            let shelf_y = hero.bottom() + 6.0;
            let gap = 5.0;
            let card_w = (hero.width() - gap * 2.0) / 3.0;
            for c in 0..3 {
                let cx = hero.left() + c as f32 * (card_w + gap);
                let cr = Rect::from_min_max(pos2(cx, shelf_y), pos2(cx + card_w, picture.bottom() - 8.0));
                painter.rect(cr, 4, look.panel, Stroke::new(1.0, look.border), StrokeKind::Inside);
            }

            let edge = if on {
                Stroke::new(2.0, tokens.accent)
            } else {
                Stroke::new(1.0, if response.hovered() { tokens.dim } else { tokens.border })
            };
            painter.rect_stroke(picture, 9, edge, StrokeKind::Outside);
            painter.text(
                pos2(rect.left() + 2.0, rect.bottom() - 1.0),
                Align2::LEFT_BOTTOM,
                entry.name,
                if on { theme::semibold(12.5) } else { theme::body(12.5) },
                tokens.text,
            );
            if response.clicked() {
                app.looks.theme = entry.id.into();
                app.looks.follow_mr_ripper = false;
            }
            if index % 3 == 2 {
                ui.end_row();
            }
        }
    });

    section(ui, "Accent colour");
    ui.horizontal(|ui| {
        let mut swatch = |ui: &mut Ui, color: Option<u32>, name: &str| {
            let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
            let on = app.looks.accent == color;
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
            let fill = theme::resolve(&app.looks.theme, color).accent;
            ui.painter().circle_filled(rect.center(), 10.5, fill);
            if on {
                ui.painter().circle_stroke(rect.center(), 13.5, Stroke::new(2.0, tokens.text));
            }
            if response.on_hover_text(name).clicked() {
                app.looks.accent = color;
                app.looks.follow_mr_ripper = false;
            }
        };
        swatch(ui, None, "The theme's own");
        for (name, color) in ACCENTS {
            swatch(ui, Some(*color), name);
        }
    });

    section(ui, "Interface scale");
    if segmented(
        ui,
        &mut app.looks.zoom,
        &[(0.9, "Small"), (1.0, "Normal"), (1.15, "Large"), (1.35, "Larger")],
    ) {
        app.looks.follow_mr_ripper = false;
    }
}

fn defaults(app: &mut App, ui: &mut Ui) {
    let before = app.settings.defaults.clone();
    let p = &mut app.settings.defaults;

    card(ui, |ui| {
        kit::heading(ui, "Global Default Launch Profile", 15.5, |_| {});
        dim(
            ui,
            "Inherited by every game unless you customize that game in its Configure drawer.",
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            for preset in QuickPreset::ALL {
                if kit::button(ui, icons::SPARKLE, preset.label())
                    .on_hover_text(preset.note())
                    .clicked()
                {
                    p.apply_preset(preset);
                }
            }
        });

        #[cfg(windows)]
        {
            section(ui, "Windows 11 Upscaling");
            switch(
                ui,
                &mut p.use_dgvoodoo,
                "Use dgVoodoo 2 for DirectX 1–9 games when installed",
                "Enables forced 1080p/4K resolution, MSAA, and anisotropic filtering",
            );
            switch(
                ui,
                &mut p.win_high_dpi_aware,
                "Override high-DPI scaling by default",
                "Prevents Windows 11 display scaling from cropping classic games",
            );
        }

        #[cfg(target_os = "linux")]
        {
            section(ui, "Upscaling & Gamescope");
            switch(
                ui,
                &mut p.use_gamescope,
                "Use Gamescope when installed",
                "Enables FSR 1.0, NIS, and integer upscaling",
            );
        }

        section(ui, "Default upscaler");
        let up_opts = Upscaler::ALL.map(|u| (u, u.label(), u.note()));
        choice(ui, "def upscaler", &mut p.upscaler, &up_opts);

        section(ui, "Default render scale (emulators / DOS)");
        let scale_opts: Vec<(ResolutionScale, &str)> = ResolutionScale::ALL.iter().map(|&s| (s, s.short())).collect();
        segmented(ui, &mut p.resolution_scale, &scale_opts);

        section(ui, "Default window mode");
        let win_opts: Vec<(WindowMode, &str)> = WindowMode::ALL.iter().map(|&m| (m, m.label())).collect();
        segmented(ui, &mut p.window_mode, &win_opts);

        section(ui, "Default aspect ratio");
        let asp_opts: Vec<(AspectRatio, &str)> = AspectRatio::ALL.iter().map(|&a| (a, a.short())).collect();
        segmented(ui, &mut p.aspect_ratio, &asp_opts);

        section(ui, "Default shader / CRT filter");
        let sh_opts = ShaderPreset::ALL.map(|s| (s, s.label(), s.note()));
        choice(ui, "def shader", &mut p.shader, &sh_opts);

        section(ui, "Default anti-aliasing");
        let aa_opts: Vec<(AntiAliasing, &str, &str)> = AntiAliasing::ALL.iter().map(|&a| (a, a.label(), "")).collect();
        choice(ui, "def aa", &mut p.anti_aliasing, &aa_opts);

        section(ui, "Default anisotropic filtering");
        let af_opts: Vec<(Anisotropic, &str)> = Anisotropic::ALL.iter().map(|&a| (a, a.label())).collect();
        segmented(ui, &mut p.anisotropic, &af_opts);

        #[cfg(target_os = "linux")]
        {
            section(ui, "Default MangoHud overlay");
            let hud_opts: Vec<(HudMode, &str)> = HudMode::ALL.iter().map(|&h| (h, h.label())).collect();
            segmented(ui, &mut p.hud, &hud_opts);
        }

        ui.add_space(8.0);
        switch(ui, &mut p.vsync, "VSync enabled by default", "");
        #[cfg(target_os = "linux")]
        switch(ui, &mut p.gamemode, "Feral GameMode enabled by default", "");
    });

    if *p != before {
        app.settings.save();
    }
}

fn tools_page(app: &mut App, ui: &mut Ui) {
    let found = app.tools.clone();
    let mut changed = false;
    let mut copied_hint: Option<String> = None;

    card(ui, |ui| {
        kit::heading(ui, "Detected Runtimes & Emulators", 15.5, |ui| {
            if let Some((w, h)) = found.display_res {
                chip(ui, &format!("Display {w}×{h}"), t().accent_ink);
            }
            if kit::button(ui, icons::REFRESH, "Re-detect").clicked() {
                app.tools = tools::Tools::detect(&app.settings.tool_paths);
                app.toast(ToastLevel::Info, "Refreshed installed tools");
            }
        });
        dim(
            ui,
            "Mr. Player pairs ripped games with the upscalers, wrappers, and emulators available on this PC.",
        );
        ui.add_space(6.0);

        let mut tool_row = |ui: &mut Ui,
                            name: &str,
                            what: &str,
                            path: Option<&PathBuf>,
                            custom: Option<&mut Option<PathBuf>>,
                            pick_dir: bool,
                            copied: &mut Option<String>| {
            let ok = path.is_some();
            let hint = tools::install_hint(name);
        let hint = hint.as_str();
            tool_line(
                ui,
                name,
                what,
                ok,
                path.map(|p| p.display().to_string()).as_deref(),
                hint,
                copied,
            );
            if let Some(slot) = custom
                && !ok
            {
                ui.indent(name, |ui| {
                    ui.horizontal(|ui| {
                        let mut text = slot.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut text)
                                .font(theme::mono(11.5))
                                .hint_text(if pick_dir { "Custom folder path…" } else { "Custom binary path…" })
                                .desired_width((ui.available_width() - 96.0).max(160.0)),
                        );
                        if edit.changed() {
                            *slot = (!text.trim().is_empty()).then(|| PathBuf::from(text.trim()));
                            changed = true;
                        }
                        if kit::button(ui, icons::FOLDER_OPEN, "Browse").clicked() {
                            let picked = if pick_dir {
                                rfd::FileDialog::new().set_title(format!("Locate {name}")).pick_folder()
                            } else {
                                rfd::FileDialog::new().set_title(format!("Locate {name}")).pick_file()
                            };
                            if let Some(p) = picked {
                                *slot = Some(p);
                                changed = true;
                            }
                        }
                    });
                });
            }
        };

        #[cfg(windows)]
        {
            tool_row(
                ui,
                "dgVoodoo 2",
                "DirectX 1–9 wrapper for forced HD resolution, MSAA & anisotropic filtering on Windows 11",
                found.dgvoodoo.as_ref(),
                Some(&mut app.settings.tool_paths.dgvoodoo),
                true,
                &mut copied_hint,
            );
            tool_row(
                ui,
                "Magpie",
                "Windows 11 FSR / NIS / Integer / CRT automatic fullscreen window upscaler",
                found.magpie.as_ref(),
                Some(&mut app.settings.tool_paths.magpie),
                false,
                &mut copied_hint,
            );
        }

        #[cfg(not(windows))]
        {
            tool_row(
                ui,
                "Wine",
                "Runs ripped Windows PC games on Linux",
                found.wine.as_ref(),
                Some(&mut app.settings.tool_paths.wine),
                false,
                &mut copied_hint,
            );
            tool_row(
                ui,
                "Gamescope",
                "FSR 1.0, NIS, integer & nearest upscaling compositor",
                found.gamescope.as_ref(),
                Some(&mut app.settings.tool_paths.gamescope),
                false,
                &mut copied_hint,
            );
            tool_row(
                ui,
                "MangoHud",
                "FPS counter, frametime graph, and frame-rate limiter",
                found.mangohud.as_ref(),
                Some(&mut app.settings.tool_paths.mangohud),
                false,
                &mut copied_hint,
            );
            tool_line(
                ui,
                "vkBasalt",
                "Vulkan post-processing shaders (CAS sharpening, FXAA, SMAA, retro filters)",
                found.vkbasalt,
                found.vkbasalt.then_some("Vulkan implicit layer installed"),
                &tools::install_hint("vkBasalt"),
                &mut copied_hint,
            );
            tool_row(
                ui,
                "GameMode",
                "Optimizes CPU governor while a game is running",
                found.gamemoderun.as_ref(),
                None,
                false,
                &mut copied_hint,
            );
        }

        tool_row(
            ui,
            "VirtualBox",
            if found.vbox_vms.is_empty() {
                "Optional VM runtime for running raw Win98/XP & SafeDisc ISOs virtually".into()
            } else {
                format!(
                    "Optional VM runtime ({} VM{} detected: {})",
                    found.vbox_vms.len(),
                    if found.vbox_vms.len() == 1 { "" } else { "s" },
                    found.vbox_vms.join(", ")
                )
            }
            .as_str(),
            found.vboxmanage.as_ref(),
            Some(&mut app.settings.tool_paths.vboxmanage),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "DOSBox-X",
            "Retro PC emulator supporting raw ISOs and Windows 95/98 HDD images",
            found.dosbox_x.as_ref(),
            Some(&mut app.settings.tool_paths.dosbox_x),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "86Box",
            "Cycle-accurate retro x86 PC emulator for stubborn Windows 95/98 discs",
            found.box86.as_ref(),
            Some(&mut app.settings.tool_paths.box86),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "QEMU",
            "Lightweight VM runner for booting retro OS disk images with raw ISOs",
            found.qemu.as_ref(),
            Some(&mut app.settings.tool_paths.qemu),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "DOSBox",
            "Runs DOS PC games with CRT shaders & scaling (DOSBox-Staging / DOSBox-X / DOSBox)",
            found.dosbox.as_ref(),
            Some(&mut app.settings.tool_paths.dosbox),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "DuckStation",
            "PlayStation 1 emulator with HD upscaling",
            found.duckstation.as_ref(),
            Some(&mut app.settings.tool_paths.duckstation),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "PCSX2",
            "PlayStation 2 emulator with HD upscaling",
            found.pcsx2.as_ref(),
            Some(&mut app.settings.tool_paths.pcsx2),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "PPSSPP",
            "PlayStation Portable emulator",
            found.ppsspp.as_ref(),
            Some(&mut app.settings.tool_paths.ppsspp),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "Dolphin",
            "GameCube & Wii emulator with EFB upscaling, MSAA & AF",
            found.dolphin.as_ref(),
            Some(&mut app.settings.tool_paths.dolphin),
            false,
            &mut copied_hint,
        );
        tool_row(
            ui,
            "RetroArch",
            "Multi-system fallback emulator frontend",
            found.retroarch.as_ref(),
            Some(&mut app.settings.tool_paths.retroarch),
            false,
            &mut copied_hint,
        );

        if let Some((name, path)) = &found.screenshot_tool {
            tool_line(
                ui,
                &format!("Screenshots ({name})"),
                "Captures in-game screenshots to each game's gallery",
                true,
                Some(&path.display().to_string()),
                "",
                &mut copied_hint,
            );
        } else {
            tool_line(
                ui,
                "Screenshots",
                "Install grim, scrot, gnome-screenshot, spectacle, or imagemagick",
                false,
                None,
                &tools::install_hint("Screenshots"),
                &mut copied_hint,
            );
        }
    });

    if let Some(cmd) = copied_hint {
        ui.ctx().copy_text(cmd.clone());
        app.toast(ToastLevel::Info, format!("Copied: {cmd}"));
    }
    if changed {
        app.settings.save();
        app.tools = tools::Tools::detect(&app.settings.tool_paths);
    }
}

fn tool_line(
    ui: &mut Ui,
    name: &str,
    what: &str,
    found: bool,
    place: Option<&str>,
    install_hint: &str,
    copied: &mut Option<String>,
) {
    let tokens = t();
    ui.add_space(6.0);
    Frame::new()
        .fill(tokens.raised)
        .stroke(Stroke::new(
            1.0,
            if found { with_alpha(tokens.good, 0.25) } else { tokens.border_subtle },
        ))
        .corner_radius(PANEL_RADIUS - 3)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (icon, color) = if found {
                    (icons::CHECK_CIRCLE, tokens.good)
                } else {
                    (icons::MINUS, tokens.muted)
                };
                ui.label(egui::RichText::new(icon).font(theme::icon_fill(18.0)).color(color));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name).font(theme::semibold(13.0)));
                        if found {
                            chip(ui, "Ready", tokens.good);
                        }
                    });
                    dim(ui, what);
                    if let Some(place) = place {
                        ui.label(egui::RichText::new(place).font(theme::mono(11.0)).color(tokens.dim));
                    } else if !install_hint.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(install_hint)
                                    .font(theme::mono(11.0))
                                    .color(tokens.accent_ink),
                            );
                            if icon_button(ui, icons::COPY, "Copy install command").clicked() {
                                *copied = Some(install_hint.to_owned());
                            }
                        });
                    }
                });
            });
        });
}

fn about(ui: &mut Ui) {
    let tokens = t();
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let (badge, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            ui.painter().rect_filled(badge, 12, tokens.accent);
            ui.painter().circle_stroke(badge.center(), 13.5, Stroke::new(2.2, tokens.on_accent));
            ui.painter().text(
                pos2(badge.center().x + 1.5, badge.center().y),
                Align2::CENTER_CENTER,
                icons::PLAY,
                theme::icon_fill(15.0),
                tokens.on_accent,
            );
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(format!("Mr. Player {}", env!("CARGO_PKG_VERSION")))
                        .font(theme::bold(17.0)),
                );
                dim(ui, "Showcase game launcher & upscaling hub for discs ripped with Mr. Ripper.");
            });
        });

        section(ui, "Keyboard shortcuts");
        for (keys, desc) in [
            ("Ctrl + K  or  /", "Open Quick Launcher & Command Palette"),
            ("Enter  /  Shift + Enter", "Open highlighted game / launch immediately in Command Palette"),
            ("Esc", "Close drawer, modal, or return from Game page"),
        ] {
            ui.horizontal(|ui| {
                Frame::new()
                    .fill(tokens.raised)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .corner_radius(5)
                    .inner_margin(Margin::symmetric(7, 2))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(keys).font(theme::mono(11.0)).color(tokens.text));
                    });
                ui.add_space(4.0);
                dim(ui, desc);
            });
            ui.add_space(3.0);
        }

        section(ui, "Built with");
        for (what, whose) in [
            ("egui & eframe", "MIT or Apache-2.0"),
            ("IBM Plex", "SIL Open Font License 1.1"),
            ("Phosphor Icons", "MIT"),
            ("dgVoodoo 2 & Magpie", "optional Windows 11 upscaling layers"),
            ("Gamescope, MangoHud, vkBasalt & GameMode", "optional Linux enhancement layers"),
            ("Wine, DOSBox, DuckStation, PCSX2, PPSSPP, Dolphin & RetroArch", "external runtimes & emulators"),
        ] {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(what).font(theme::medium(12.5)));
                dim(ui, format!("— {whose}"));
            });
        }
    });
}
