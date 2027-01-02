//! Settings page matching Mr. Ripper's exact layout, theme picker, defaults, and tools inspection.
use super::column;
use crate::app::{App, ToastLevel};
use crate::config::{
    Anisotropic, AntiAliasing, AspectRatio, Looks, QuickPreset, ResolutionScale, ShaderPreset, Upscaler,
    WindowMode, read_mr_ripper_games_dir,
};
#[cfg(target_os = "linux")]
use crate::config::HudMode;
use crate::icons;
use crate::kit::{self, card, choice, dim, icon_button, section, segmented, switch};
use crate::theme::{self, ACCENTS, THEMES, mix, t};
use crate::tools;
use eframe::egui::{self, Align, Align2, Layout, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Defaults,
    Tools,
    About,
}

const PAGES: [(Page, &str); 4] = [
    (Page::General, "General"),
    (Page::Defaults, "Defaults"),
    (Page::Tools, "Tools"),
    (Page::About, "About"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    column(ui, "settings", 700.0, |ui| {
        kit::heading(ui, "Settings", 22.0, |_| {});
        ui.add_space(4.0);
        segmented(ui, &mut app.settings_page, &PAGES);
        ui.add_space(8.0);
        card(ui, |ui| match app.settings_page {
            Page::General => general(app, ui),
            Page::Defaults => defaults(app, ui),
            Page::Tools => tools_page(app, ui),
            Page::About => about(ui),
        });
    });
}

fn general(app: &mut App, ui: &mut Ui) {
    section(ui, "Game library");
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
        app.rescan(ui.ctx());
    }

    section(ui, "Extra game folders");
    if app.settings.extra_dirs.is_empty() {
        dim(ui, "No extra folders added.");
    } else {
        let mut remove_idx = None;
        for (i, dir) in app.settings.extra_dirs.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(dir.display().to_string()).font(theme::mono(12.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, icons::X, "Remove folder").clicked() {
                        remove_idx = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove_idx {
            app.settings.extra_dirs.remove(i);
            app.settings.save();
            app.rescan(ui.ctx());
        }
    }
    ui.add_space(4.0);
    if kit::button(ui, icons::FOLDER_PLUS, "Add folder…").clicked() {
        app.pick_extra_folder(ui.ctx());
    }

    appearance(app, ui);
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let tokens = t();
    section(ui, "Appearance");
    if switch(
        ui,
        &mut app.looks.follow_mr_ripper,
        "Match Mr. Ripper's theme and accent",
        "Reads theme, accent colour, and zoom from Mr. Ripper's window settings on startup",
    )
    .changed()
        && app.looks.follow_mr_ripper
        && let Some(rip) = Looks::read_mr_ripper() {
            app.looks.theme = rip.theme;
            app.looks.accent = rip.accent;
            app.looks.zoom = rip.zoom;
        }

    let mut system = app.looks.theme == "system";
    if switch(
        ui,
        &mut system,
        "Follow the system",
        "Light by day and dark by night, if your desktop does that",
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
    ui.add_space(4.0);

    let width = (ui.available_width() - 20.0) / 3.0;
    egui::Grid::new("themes").spacing(vec2(10.0, 10.0)).show(ui, |ui| {
        for (index, entry) in THEMES.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(width, 96.0), Sense::click());
            let on = app.looks.theme == entry.id;
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, entry.name));
            let look = theme::resolve(entry.id, app.looks.accent);
            let picture = Rect::from_min_size(rect.min, vec2(width, 72.0));
            let painter = ui.painter();
            painter.rect_filled(picture, 7, look.base);
            let side = Rect::from_min_size(picture.min, vec2(width * 0.28, 72.0));
            painter.rect_filled(side, egui::CornerRadius { nw: 7, sw: 7, ne: 0, se: 0 }, look.side);
            for line in 0..3 {
                let y = side.top() + 16.0 + line as f32 * 11.0;
                painter.hline(
                    side.left() + 8.0..=side.right() - 8.0,
                    y,
                    Stroke::new(3.0, if line == 0 { look.accent } else { mix(look.dim, look.side, 0.5) }),
                );
            }
            let pane = Rect::from_min_max(pos2(side.right() + 9.0, picture.top() + 11.0), picture.max - vec2(9.0, 26.0));
            painter.rect(pane, 4, look.panel, Stroke::new(1.0, look.border), StrokeKind::Inside);
            painter.hline(pane.left() + 8.0..=pane.right() - 22.0, pane.top() + 12.0, Stroke::new(3.0, look.text));
            painter.hline(pane.left() + 8.0..=pane.right() - 40.0, pane.top() + 22.0, Stroke::new(3.0, look.dim));
            painter.rect_filled(
                Rect::from_min_max(pos2(pane.right() - 34.0, pane.bottom() + 7.0), pos2(pane.right(), pane.bottom() + 18.0)),
                3,
                look.accent,
            );
            let edge = if on {
                Stroke::new(2.0, tokens.accent)
            } else {
                Stroke::new(1.0, if response.hovered() { tokens.dim } else { tokens.border })
            };
            painter.rect_stroke(picture, 7, edge, StrokeKind::Outside);
            painter.text(
                pos2(rect.left() + 2.0, rect.bottom() - 2.0),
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

    section(ui, "Accent");
    ui.horizontal(|ui| {
        let mut swatch = |ui: &mut Ui, color: Option<u32>, name: &str| {
            let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            let on = app.looks.accent == color;
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
            let fill = theme::resolve(&app.looks.theme, color).accent;
            ui.painter().circle_filled(rect.center(), 10.0, fill);
            if on {
                ui.painter().circle_stroke(rect.center(), 13.0, Stroke::new(2.0, tokens.text));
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

    section(ui, "Size");
    if segmented(ui, &mut app.looks.zoom, &[(0.9, "Small"), (1.0, "Normal"), (1.15, "Large"), (1.35, "Larger")]) {
        app.looks.follow_mr_ripper = false;
    }
}

fn defaults(app: &mut App, ui: &mut Ui) {
    dim(ui, "Default upscaling, filter, and overlay settings used by every game unless customized per game.");
    ui.add_space(6.0);
    let before = app.settings.defaults.clone();
    let p = &mut app.settings.defaults;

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
        switch(ui, &mut p.use_gamescope, "Use Gamescope when installed", "Enables FSR 1.0, NIS, and integer upscaling");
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

    ui.add_space(6.0);
    switch(ui, &mut p.vsync, "VSync enabled by default", "");
    #[cfg(target_os = "linux")]
    switch(ui, &mut p.gamemode, "Feral GameMode enabled by default", "");

    if *p != before {
        app.settings.save();
    }
}

fn tools_page(app: &mut App, ui: &mut Ui) {
    dim(ui, "Mr. Player pairs Mr. Ripper's ripped games with the runtimes, upscalers, shaders, and emulators installed on your PC.");
    let found = app.tools.clone();
    let mut changed = false;

    let mut copied_hint: Option<String> = None;

    let mut tool_row = |ui: &mut Ui,
                        name: &str,
                        what: &str,
                        path: Option<&PathBuf>,
                        custom: Option<&mut Option<PathBuf>>,
                        copied: &mut Option<String>| {
        let ok = path.is_some();
        let hint = tools::install_hint(name);
        let hint = hint.as_str();
        tool_line(ui, name, what, ok, path.map(|p| p.display().to_string()).as_deref(), hint, copied);
        if let Some(slot) = custom
            && !ok {
                ui.indent(name, |ui| {
                    let mut text = slot.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .font(theme::mono(11.5))
                            .hint_text("Optional custom binary path")
                            .desired_width(ui.available_width()),
                    );
                    if edit.changed() {
                        *slot = (!text.trim().is_empty()).then(|| PathBuf::from(text.trim()));
                        changed = true;
                    }
                });
            }
    };

    #[cfg(windows)]
    {
        tool_row(ui, "dgVoodoo 2", "DirectX 1–9 wrapper for forced HD resolution, MSAA & anisotropic filtering on Windows 11", found.dgvoodoo.as_ref(), Some(&mut app.settings.tool_paths.dgvoodoo), &mut copied_hint);
        tool_row(ui, "Magpie", "Windows 11 FSR / NIS / Integer / CRT window upscaler", found.magpie.as_ref(), Some(&mut app.settings.tool_paths.magpie), &mut copied_hint);
    }

    #[cfg(not(windows))]
    {
        tool_row(ui, "Wine", "Runs ripped Windows PC games on Linux", found.wine.as_ref(), Some(&mut app.settings.tool_paths.wine), &mut copied_hint);
        tool_row(ui, "Gamescope", "FSR 1.0, NIS, integer & nearest upscaling compositor", found.gamescope.as_ref(), Some(&mut app.settings.tool_paths.gamescope), &mut copied_hint);
        tool_row(ui, "MangoHud", "FPS counter, frametime graph, and frame-rate limiter", found.mangohud.as_ref(), Some(&mut app.settings.tool_paths.mangohud), &mut copied_hint);
        tool_line(
            ui,
            "vkBasalt",
            "Vulkan post-processing shaders (CAS sharpening, FXAA, SMAA, retro filters)",
            found.vkbasalt,
            found.vkbasalt.then_some("Vulkan implicit layer installed"),
            &tools::install_hint("vkBasalt"),
            &mut copied_hint,
        );
        tool_row(ui, "GameMode", "Optimizes CPU governor while a game is running", found.gamemoderun.as_ref(), None, &mut copied_hint);
    }

    tool_row(ui, "DOSBox", "Runs DOS PC games with CRT shaders & scaling (DOSBox-Staging / DOSBox-X / DOSBox)", found.dosbox.as_ref(), Some(&mut app.settings.tool_paths.dosbox), &mut copied_hint);
    tool_row(ui, "DuckStation", "PlayStation 1 emulator with HD upscaling", found.duckstation.as_ref(), Some(&mut app.settings.tool_paths.duckstation), &mut copied_hint);
    tool_row(ui, "PCSX2", "PlayStation 2 emulator with HD upscaling", found.pcsx2.as_ref(), Some(&mut app.settings.tool_paths.pcsx2), &mut copied_hint);
    tool_row(ui, "PPSSPP", "PlayStation Portable emulator", found.ppsspp.as_ref(), Some(&mut app.settings.tool_paths.ppsspp), &mut copied_hint);
    tool_row(ui, "Dolphin", "GameCube & Wii emulator with EFB upscaling, MSAA & AF", found.dolphin.as_ref(), Some(&mut app.settings.tool_paths.dolphin), &mut copied_hint);
    tool_row(ui, "RetroArch", "Multi-system fallback emulator frontend", found.retroarch.as_ref(), Some(&mut app.settings.tool_paths.retroarch), &mut copied_hint);

    if let Some((name, path)) = &found.screenshot_tool {
        tool_line(ui, &format!("Screenshots ({name})"), "Captures in-game screenshots to each game's gallery", true, Some(&path.display().to_string()), "", &mut copied_hint);
    } else {
        tool_line(ui, "Screenshots", "Install grim, scrot, gnome-screenshot, spectacle, or imagemagick", false, None, &tools::install_hint("Screenshots"), &mut copied_hint);
    }

    if let Some(cmd) = copied_hint {
        ui.ctx().copy_text(cmd.clone());
        app.toast(ToastLevel::Info, format!("Copied: {cmd}"));
    }

    ui.add_space(10.0);
    if kit::button(ui, icons::REFRESH, "Look again").clicked() || changed {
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
    ui.add_space(8.0);
    ui.horizontal_top(|ui| {
        let (icon, color) = if found {
            (icons::CHECK_CIRCLE, tokens.good)
        } else {
            (icons::MINUS, tokens.dim)
        };
        ui.label(egui::RichText::new(icon).font(theme::icon_fill(19.0)).color(color));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(egui::RichText::new(name).font(theme::medium(13.0)));
            dim(ui, what);
            if let Some(place) = place {
                ui.label(egui::RichText::new(place).font(theme::mono(11.0)).color(tokens.dim));
            } else if !install_hint.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(install_hint).font(theme::mono(11.0)).color(tokens.accent_ink));
                    if icon_button(ui, icons::COPY, "Copy install command").clicked() {
                        *copied = Some(install_hint.to_owned());
                    }
                });
            }
        });
    });
}

fn about(ui: &mut Ui) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(format!("Mr. Player {}", env!("CARGO_PKG_VERSION"))).font(theme::semibold(15.0)));
    ui.label("Companion game launcher for games ripped with Mr. Ripper — with emulator-style upscaling, shaders, overlays, save snapshots, and screenshots.");
    section(ui, "Built with");
    for (what, whose) in [
        ("egui & eframe", "MIT or Apache-2.0"),
        ("IBM Plex", "SIL Open Font License 1.1"),
        ("Phosphor Icons", "MIT"),
        ("Gamescope, MangoHud, vkBasalt & GameMode", "optional Linux enhancement layers"),
        ("Wine, DOSBox, DuckStation, PCSX2, PPSSPP, Dolphin & RetroArch", "external runtimes & emulators"),
    ] {
        ui.horizontal(|ui| {
            ui.label(what);
            dim(ui, whose);
        });
    }
}
