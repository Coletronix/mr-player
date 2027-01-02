//! Showcase Game Library: Poster Grid & Compact List views, platform filters, sorting, and hover quick-play.
use super::column;
use super::configure::ConfigTab;
use crate::app::App;
use crate::config::{LibrarySort, LibraryView, read_mr_ripper_games_dir};
use crate::icons;
use crate::kit::{
    self, card, chip, dim, disc_size, elide, paint_glass_badge, paint_mini_art, paint_platform_badge, paint_poster_art,
    paint_vertical_gradient, pill_button, playtime,
};
use crate::launcher::LaunchMode;
use crate::library::GamePlatform;
use crate::theme::{self, PANEL_RADIUS, RADIUS, mix, platform_color, t};
use eframe::egui::{self, Align, Align2, Color32, Layout, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Favorites,
    Windows,
    Dos,
    Console,
}

pub enum CardAction {
    None,
    Open,
    Play,
    Configure,
    ToggleFav(String),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    column(ui, "library page", 1200.0, |ui| {
        scan_notices(app, ui);
        if app.games.is_empty() {
            empty_state(app, ui);
            return;
        }

        let heading_text = if app.library_filter == Filter::Favorites {
            "Favorites"
        } else {
            "Game Library"
        };

        // Top header row: Title + view mode switcher + Add Folder
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(heading_text).font(theme::bold(24.0)));
            ui.add_space(6.0);
            chip(
                ui,
                &format!("{} total", app.games.len()),
                t().dim,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if kit::button(ui, icons::DISC, "Add ISO…").clicked() {
                    app.pick_iso_files();
                }
                if kit::button(ui, icons::FOLDER_PLUS, "Add folder").clicked() {
                    app.pick_extra_folder();
                }
                view_toggle(ui, &mut app.looks.library_view);
            });
        });
        ui.add_space(12.0);

        // Toolbar row: search input + platform filter pills + sort combo
        let count_all = app.games.len();
        let count_fav = app
            .games
            .iter()
            .filter(|g| app.settings.games.get(g.slug()).is_some_and(|m| m.favorite))
            .count();
        let count_win = app
            .games
            .iter()
            .filter(|g| matches!(g.manifest.platform, GamePlatform::WindowsPc | GamePlatform::Generic))
            .count();
        let count_dos = app
            .games
            .iter()
            .filter(|g| g.manifest.platform == GamePlatform::DosPc)
            .count();
        let count_con = app.games.iter().filter(|g| g.manifest.platform.is_console()).count();

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            // Inline search box matched in height to filter pills & sort combo
            let search_w = (ui.available_width() * 0.27).clamp(180.0, 260.0);
            egui::Frame::new()
                .fill(t().field)
                .stroke(Stroke::new(1.0, t().field_border))
                .corner_radius(99)
                .inner_margin(egui::Margin::symmetric(12, 0))
                .show(ui, |ui| {
                    ui.set_height(30.0);
                    ui.horizontal_centered(|ui| {
                        ui.label(egui::RichText::new(icons::SEARCH).font(theme::icon(14.0)).color(t().dim));
                        ui.add(
                            egui::TextEdit::singleline(&mut app.search_query)
                                .hint_text("Filter titles…")
                                .frame(egui::Frame::NONE)
                                .min_size(vec2((search_w - 52.0).max(96.0), 22.0))
                                .desired_width((search_w - 52.0).max(96.0)),
                        );
                        if !app.search_query.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(icons::X).font(theme::icon(12.0)).color(t().dim),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                        {
                            app.search_query.clear();
                        }
                    });
                });

            // Filter pills with live counts
            for (f, label, count) in [
                (Filter::All, "All", count_all),
                (Filter::Favorites, "Favorites", count_fav),
                (Filter::Windows, "Windows PC", count_win),
                (Filter::Dos, "DOS", count_dos),
                (Filter::Console, "Console", count_con),
            ] {
                if count == 0 && f != Filter::All && f != Filter::Favorites && app.library_filter != f {
                    continue;
                }
                let text = format!("{label} ({count})");
                if pill_button(ui, &text, app.library_filter == f).clicked() {
                    app.library_filter = f;
                }
            }

            // Sort dropdown pushed right
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("library sort")
                    .width(156.0)
                    .selected_text(app.looks.library_sort.label())
                    .show_ui(ui, |ui| {
                        for sort in LibrarySort::ALL {
                            ui.selectable_value(&mut app.looks.library_sort, sort, sort.label());
                        }
                    });
                ui.label(egui::RichText::new(icons::SORT).font(theme::icon(15.0)).color(t().dim));
            });
        });

        ui.add_space(16.0);

        let matching = filtered_and_sorted(app);
        if matching.is_empty() {
            card(ui, |ui| {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(icons::SEARCH).font(theme::icon(34.0)).color(t().muted));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("No games match this filter").font(theme::semibold(15.0)));
                    dim(ui, "Try clearing your search or switching platform filters.");
                    ui.add_space(10.0);
                    if kit::button(ui, icons::UNDO, "Reset filters").clicked() {
                        app.search_query.clear();
                        app.library_filter = Filter::All;
                    }
                });
                ui.add_space(20.0);
            });
            return;
        }

        let mut open_idx = None;
        let mut launch_idx = None;
        let mut config_idx = None;
        let mut toggle_fav: Option<String> = None;

        match app.looks.library_view {
            LibraryView::Grid => {
                let avail = ui.available_width();
                let gap = 16.0;
                let cols = ((avail + gap) / 194.0).floor().clamp(2.0, 6.0) as usize;
                let card_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;

                for chunk in matching.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &idx in chunk {
                            match poster_card(app, ui, idx, card_w, "lib") {
                                CardAction::Open => open_idx = Some(idx),
                                CardAction::Play => launch_idx = Some(idx),
                                CardAction::Configure => config_idx = Some(idx),
                                CardAction::ToggleFav(slug) => toggle_fav = Some(slug),
                                CardAction::None => {}
                            }
                        }
                    });
                    ui.add_space(18.0);
                }
            }
            LibraryView::List => {
                ui.spacing_mut().item_spacing.y = 6.0;
                for &idx in &matching {
                    match list_row(app, ui, idx) {
                        CardAction::Open => open_idx = Some(idx),
                        CardAction::Play => launch_idx = Some(idx),
                        CardAction::Configure => config_idx = Some(idx),
                        CardAction::ToggleFav(slug) => toggle_fav = Some(slug),
                        CardAction::None => {}
                    }
                }
            }
        }

        if let Some(slug) = toggle_fav {
            app.toggle_favorite(&slug);
        }
        if let Some(idx) = config_idx {
            app.open_configure(idx, ConfigTab::Display);
        } else if let Some(idx) = launch_idx {
            let ctx = ui.ctx().clone();
            app.launch_game(idx, LaunchMode::Play, ctx);
        } else if let Some(idx) = open_idx {
            app.select_game(idx);
        }
    });
}

fn filtered_and_sorted(app: &App) -> Vec<usize> {
    let query = app.search_query.trim().to_ascii_lowercase();
    let filter = app.library_filter;
    let mut matching: Vec<usize> = (0..app.games.len())
        .filter(|&i| {
            let g = &app.games[i];
            let fav = app.settings.games.get(g.slug()).is_some_and(|m| m.favorite);
            let ok_filter = match filter {
                Filter::All => true,
                Filter::Favorites => fav,
                Filter::Windows => matches!(g.manifest.platform, GamePlatform::WindowsPc | GamePlatform::Generic),
                Filter::Dos => g.manifest.platform == GamePlatform::DosPc,
                Filter::Console => g.manifest.platform.is_console(),
            };
            if !ok_filter {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            g.title().to_ascii_lowercase().contains(&query)
                || g.manifest.platform.label().to_ascii_lowercase().contains(&query)
        })
        .collect();

    let sort = app.looks.library_sort;
    matching.sort_by(|&a, &b| {
        let ga = &app.games[a];
        let gb = &app.games[b];
        let ma = app.settings.games.get(ga.slug());
        let mb = app.settings.games.get(gb.slug());
        match sort {
            LibrarySort::Recent => {
                let la = ma.and_then(|m| m.last_played_unix).unwrap_or(0);
                let lb = mb.and_then(|m| m.last_played_unix).unwrap_or(0);
                lb.cmp(&la)
                    .then_with(|| ga.title().to_ascii_lowercase().cmp(&gb.title().to_ascii_lowercase()))
            }
            LibrarySort::Title => ga.title().to_ascii_lowercase().cmp(&gb.title().to_ascii_lowercase()),
            LibrarySort::Playtime => {
                let pa = ma.map_or(0, |m| m.playtime_secs);
                let pb = mb.map_or(0, |m| m.playtime_secs);
                pb.cmp(&pa)
                    .then_with(|| ga.title().to_ascii_lowercase().cmp(&gb.title().to_ascii_lowercase()))
            }
            LibrarySort::Size => gb
                .size_bytes
                .cmp(&ga.size_bytes)
                .then_with(|| ga.title().to_ascii_lowercase().cmp(&gb.title().to_ascii_lowercase())),
            LibrarySort::Platform => ga
                .manifest
                .platform
                .label()
                .cmp(gb.manifest.platform.label())
                .then_with(|| ga.title().to_ascii_lowercase().cmp(&gb.title().to_ascii_lowercase())),
        }
    });
    matching
}

fn view_toggle(ui: &mut Ui, view: &mut LibraryView) {
    let tokens = t();
    let (rect, resp) = ui.allocate_exact_size(vec2(72.0, theme::CONTROL), Sense::hover());
    ui.painter().rect(rect, RADIUS, tokens.field, Stroke::new(1.0, tokens.border), StrokeKind::Inside);

    for (idx, (v, icon, tip)) in [
        (LibraryView::Grid, icons::SQUARES_FOUR, "Poster grid view"),
        (LibraryView::List, icons::LIST_BULLETS, "Compact list view"),
    ]
    .into_iter()
    .enumerate()
    {
        let cell = Rect::from_min_size(pos2(rect.left() + idx as f32 * 36.0, rect.top()), vec2(36.0, rect.height()));
        let r = ui
            .interact(cell, resp.id.with(("view", idx)), Sense::click())
            .on_hover_text(tip);
        let active = *view == v;
        if active {
            ui.painter().rect_filled(cell.shrink(3.0), RADIUS - 2, tokens.accent_soft);
        } else if r.hovered() {
            ui.painter().rect_filled(cell.shrink(3.0), RADIUS - 2, tokens.hover);
        }
        kit::icon_text(
            ui,
            cell.center(),
            icon,
            16.0,
            if active { tokens.accent_ink } else { tokens.dim },
        );
        if r.clicked() {
            *view = v;
        }
    }
}

/// Shared 2:3 vertical showcase poster card used on both Home shelves and the Library grid.
pub fn poster_card(app: &mut App, ui: &mut Ui, idx: usize, width: f32, scope: &str) -> CardAction {
    let tokens = t();
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let size = app.games[idx].size_bytes;
    let is_demo = app.games[idx].demo;
    let copy_protected = app.games[idx].copy_protected;
    let needs_install = app.game_needs_install(idx);
    let running = app.running_index() == Some(idx);
    let meta = app.settings.meta(&slug);
    let cover = app.game_cover(ui.ctx(), idx);

    let art_h = (width * 1.38).round();
    let footer_h = 46.0;
    let total_h = art_h + footer_h;

    let (full_rect, card_resp) = ui.allocate_exact_size(vec2(width, total_h), Sense::click());
    let art_rect = Rect::from_min_size(full_rect.min, vec2(width, art_h));

    // Check pointer hover across entire card so hover overlays stay solid while moving to Play/Star buttons
    let pointer_in = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| full_rect.contains(p));
    let hovered = card_resp.hovered() || pointer_in;
    let hover_t = ui.ctx().animate_bool_responsive(card_resp.id.with("hover"), hovered);

    // Subtle elevation shadow on hover
    if hover_t > 0.02 {
        ui.painter().add(
            egui::Shadow {
                offset: [0, (6.0 * hover_t) as i8],
                blur: (20.0 * hover_t) as u8,
                spread: 0,
                color: Color32::from_black_alpha((90.0 * hover_t) as u8),
            }
            .as_shape(art_rect, PANEL_RADIUS),
        );
    }

    paint_poster_art(ui, art_rect, cover.as_ref(), platform, &title, running, hover_t);

    // Top-left platform badge
    paint_platform_badge(ui.painter(), art_rect.min + vec2(9.0, 9.0), platform);

    // Top-right favorite star + status pill
    let star_rect = Rect::from_min_size(pos2(art_rect.right() - 35.0, art_rect.top() + 8.0), vec2(27.0, 27.0));
    let star_resp = ui
        .interact(star_rect, ui.scope_id().with((scope, "fav", &slug)), Sense::click())
        .on_hover_text(if meta.favorite { "Remove from favorites" } else { "Add to favorites" });

    if meta.favorite || hover_t > 0.05 {
        let a = if meta.favorite { 1.0 } else { hover_t };
        ui.painter().rect(
            star_rect,
            99,
            tokens.glass.gamma_multiply(a),
            Stroke::new(1.0, tokens.glass_stroke.gamma_multiply(a)),
            StrokeKind::Inside,
        );
        ui.painter().text(
            star_rect.center(),
            Align2::CENTER_CENTER,
            icons::STAR,
            if meta.favorite { theme::icon_fill(13.5) } else { theme::icon(13.5) },
            if meta.favorite {
                tokens.warning
            } else {
                Color32::from_rgb(230, 234, 244).gamma_multiply(a)
            },
        );
    }
    if star_resp.clicked() {
        return CardAction::ToggleFav(slug);
    }

    // Status pill under top-left if running / VM / setup / protected
    let profile = app.settings.effective_profile(&slug);
    if running {
        paint_glass_badge(ui.painter(), art_rect.min + vec2(9.0, 34.0), "LIVE", Some(tokens.good));
    } else if profile.runtime_mode.is_vm() {
        paint_glass_badge(ui.painter(), art_rect.min + vec2(9.0, 34.0), profile.runtime_mode.short(), Some(tokens.accent));
    } else if copy_protected
        || (cfg!(windows) && app.games[idx].safedisc_on_disc && app.games[idx].bad_sectors.is_none())
    {
        paint_glass_badge(ui.painter(), art_rect.min + vec2(9.0, 34.0), "SAFEDISC", Some(tokens.warning));
    } else if needs_install {
        paint_glass_badge(ui.painter(), art_rect.min + vec2(9.0, 34.0), "SETUP", Some(tokens.warning));
    }

    // Hover action overlay bar at bottom of poster art
    let mut play_clicked = false;
    let mut config_clicked = false;
    if hover_t > 0.05 || running {
        let bar_alpha = if running { 1.0 } else { hover_t };
        let scrim = Rect::from_min_max(pos2(art_rect.left(), art_rect.bottom() - 62.0), art_rect.max);
        paint_vertical_gradient(
            ui.painter(),
            scrim,
            Color32::TRANSPARENT,
            Color32::from_rgba_unmultiplied(8, 10, 16, (215.0 * bar_alpha) as u8),
        );

        let cfg_rect = Rect::from_min_size(pos2(art_rect.right() - 40.0, art_rect.bottom() - 40.0), vec2(30.0, 30.0));
        let play_rect = Rect::from_min_max(
            pos2(art_rect.left() + 10.0, art_rect.bottom() - 40.0),
            pos2(cfg_rect.left() - 6.0, art_rect.bottom() - 10.0),
        );

        let play_resp = ui.interact(
            play_rect,
            ui.scope_id().with((scope, "play", &slug)),
            if is_demo { Sense::hover() } else { Sense::click() },
        );
        let cfg_resp = ui
            .interact(cfg_rect, ui.scope_id().with((scope, "cfg", &slug)), Sense::click())
            .on_hover_text("Configure display & graphics");

        let play_fill = if running {
            tokens.good
        } else if is_demo {
            Color32::from_rgba_unmultiplied(50, 56, 70, (220.0 * bar_alpha) as u8)
        } else if play_resp.hovered() {
            mix(tokens.accent, Color32::WHITE, 0.12)
        } else {
            tokens.accent
        }
        .gamma_multiply(bar_alpha);

        ui.painter().rect_filled(play_rect, RADIUS, play_fill);
        let play_ink = if is_demo {
            Color32::from_rgb(200, 206, 220)
        } else {
            tokens.on_accent
        }
        .gamma_multiply(bar_alpha);
        let play_label = if running {
            "Running"
        } else if is_demo {
            "Demo"
        } else if needs_install {
            "Install"
        } else {
            "Play"
        };
        let pgal = ui.painter().layout_no_wrap(play_label.to_owned(), theme::semibold(12.0), play_ink);
        let total_w = pgal.size().x + 17.0;
        let lx = play_rect.center().x - total_w * 0.5;
        ui.painter().text(
            pos2(lx + 6.0, play_rect.center().y),
            Align2::CENTER_CENTER,
            icons::PLAY,
            theme::icon_fill(12.5),
            play_ink,
        );
        ui.painter().galley(pos2(lx + 16.0, play_rect.center().y - pgal.size().y * 0.5), pgal, play_ink);

        // Configure icon button
        ui.painter().rect(
            cfg_rect,
            RADIUS,
            if cfg_resp.hovered() {
                Color32::from_rgba_unmultiplied(55, 62, 78, 235)
            } else {
                tokens.glass
            }
            .gamma_multiply(bar_alpha),
            Stroke::new(1.0, tokens.glass_stroke.gamma_multiply(bar_alpha)),
            StrokeKind::Inside,
        );
        kit::icon_text(
            ui,
            cfg_rect.center(),
            icons::SLIDERS_H,
            14.5,
            Color32::from_rgb(240, 244, 252).gamma_multiply(bar_alpha),
        );

        if play_resp.clicked() && !is_demo {
            play_clicked = true;
        }
        if cfg_resp.clicked() {
            config_clicked = true;
        }
    }

    // Clean title & quiet metadata footer below poster
    let title_y = art_rect.bottom() + 8.0;
    let title_gal = elide(ui, &title, theme::semibold(13.5), tokens.text, width - 2.0);
    ui.painter().galley(pos2(full_rect.left() + 1.0, title_y), title_gal, tokens.text);

    let sub_text = if running {
        app.doing_now()
    } else {
        format!("{}  ·  {}", playtime(meta.playtime_secs), disc_size(size))
    };
    let sub_col = if running { tokens.good } else { tokens.dim };
    let sub_gal = elide(ui, &sub_text, theme::body(11.5), sub_col, width - 2.0);
    ui.painter().galley(pos2(full_rect.left() + 1.0, title_y + 19.0), sub_gal, sub_col);

    if config_clicked {
        CardAction::Configure
    } else if play_clicked {
        CardAction::Play
    } else if card_resp.clicked() {
        CardAction::Open
    } else {
        CardAction::None
    }
}

fn list_row(app: &mut App, ui: &mut Ui, idx: usize) -> CardAction {
    let tokens = t();
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let size = app.games[idx].size_bytes;
    let is_demo = app.games[idx].demo;
    let needs_install = app.game_needs_install(idx);
    let running = app.running_index() == Some(idx);
    let meta = app.settings.meta(&slug);
    let profile = app.settings.effective_profile(&slug);
    let cover = app.game_cover(ui.ctx(), idx);

    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 62.0), Sense::click());
    let hovered = resp.hovered();

    ui.painter().rect(
        rect,
        PANEL_RADIUS - 2,
        if hovered { mix(tokens.panel, tokens.hover, 0.55) } else { tokens.panel },
        Stroke::new(
            1.0,
            if running {
                tokens.good
            } else if hovered {
                mix(tokens.border, tokens.accent, 0.45)
            } else {
                tokens.border
            },
        ),
        StrokeKind::Inside,
    );

    let thumb = Rect::from_min_size(pos2(rect.left() + 11.0, rect.center().y - 20.0), vec2(40.0, 40.0));
    paint_mini_art(ui, thumb, cover.as_ref(), platform, running);

    // Right action controls area (reserve ~178px)
    let play_rect = Rect::from_center_size(pos2(rect.right() - 50.0, rect.center().y), vec2(74.0, 30.0));
    let cfg_rect = Rect::from_center_size(pos2(play_rect.left() - 24.0, rect.center().y), vec2(30.0, 30.0));
    let fav_rect = Rect::from_center_size(pos2(cfg_rect.left() - 24.0, rect.center().y), vec2(30.0, 30.0));

    let play_resp = ui.interact(
        play_rect,
        ui.scope_id().with(("list play", &slug)),
        if is_demo { Sense::hover() } else { Sense::click() },
    );
    let cfg_resp = ui
        .interact(cfg_rect, ui.scope_id().with(("list cfg", &slug)), Sense::click())
        .on_hover_text("Configure game");
    let fav_resp = ui
        .interact(fav_rect, ui.scope_id().with(("list fav", &slug)), Sense::click())
        .on_hover_text(if meta.favorite { "Remove favorite" } else { "Add favorite" });

    // Favorite icon
    if fav_resp.hovered() {
        ui.painter().rect_filled(fav_rect, RADIUS, tokens.hover);
    }
    ui.painter().text(
        fav_rect.center(),
        Align2::CENTER_CENTER,
        icons::STAR,
        if meta.favorite { theme::icon_fill(15.0) } else { theme::icon(15.0) },
        if meta.favorite { tokens.warning } else { tokens.dim },
    );

    // Configure icon
    if cfg_resp.hovered() {
        ui.painter().rect_filled(cfg_rect, RADIUS, tokens.hover);
    }
    kit::icon_text(
        ui,
        cfg_rect.center(),
        icons::SLIDERS_H,
        15.5,
        if meta.use_custom_profile { tokens.accent_ink } else { tokens.dim },
    );

    // Play pill
    ui.painter().rect_filled(
        play_rect,
        RADIUS,
        if running {
            tokens.good
        } else if is_demo {
            tokens.raised
        } else if play_resp.hovered() {
            mix(tokens.accent, Color32::WHITE, 0.12)
        } else {
            tokens.accent
        },
    );
    ui.painter().text(
        play_rect.center(),
        Align2::CENTER_CENTER,
        if running {
            "Running"
        } else if is_demo {
            "Demo"
        } else if needs_install {
            "Install"
        } else {
            "Play"
        },
        theme::semibold(12.0),
        if is_demo { tokens.dim } else { tokens.on_accent },
    );

    // Title & platform/profile/stats columns
    let tx = thumb.right() + 14.0;
    let right_limit = fav_rect.left() - 16.0;
    let mid_space = (right_limit - tx).max(120.0);
    let title_w = if mid_space > 440.0 { mid_space * 0.48 } else { mid_space };

    let t_gal = elide(ui, &title, theme::semibold(14.0), tokens.text, title_w);
    ui.painter().galley(pos2(tx, rect.top() + 12.0), t_gal, tokens.text);

    let plat_str = if needs_install {
        format!("{}  ·  Installer needed", platform.label())
    } else {
        platform.label().to_owned()
    };
    let p_gal = elide(ui, &plat_str, theme::body(11.5), platform_color(platform), title_w);
    ui.painter().galley(pos2(tx, rect.top() + 34.0), p_gal, tokens.dim);

    if mid_space > 440.0 {
        let meta_x = tx + title_w + 14.0;
        let meta_room = (right_limit - meta_x).max(80.0);
        let prof_str = format!("{}  ·  {}×{}", profile.upscaler.short(), profile.output_width, profile.output_height);
        let pr_gal = elide(ui, &prof_str, theme::mono(11.5), tokens.dim, meta_room);
        ui.painter().galley(pos2(meta_x, rect.top() + 14.0), pr_gal, tokens.dim);

        let stat_str = if running {
            app.doing_now()
        } else {
            format!("{}  ·  {}", playtime(meta.playtime_secs), disc_size(size))
        };
        let stat_col = if running { tokens.good } else { tokens.muted };
        let st_gal = elide(ui, &stat_str, theme::body(11.5), stat_col, meta_room);
        ui.painter().galley(pos2(meta_x, rect.top() + 34.0), st_gal, stat_col);
    }

    if fav_resp.clicked() {
        CardAction::ToggleFav(slug)
    } else if cfg_resp.clicked() {
        CardAction::Configure
    } else if play_resp.clicked() && !is_demo {
        CardAction::Play
    } else if resp.clicked() {
        CardAction::Open
    } else {
        CardAction::None
    }
}

/// What is wrong in the library folders, and which have not answered yet.
pub fn scan_notices(app: &App, ui: &mut Ui) {
    for (_, text) in &app.problems {
        kit::notice(ui, icons::WARNING, t().warning, text);
        ui.add_space(6.0);
    }
    if let Some((folders, seconds)) = app.scanning()
        && (seconds >= 4 || app.games.is_empty())
    {
        let names: Vec<_> = folders.iter().map(|f| f.display().to_string()).collect();
        let hint = if seconds >= 4 { " A network drive can take a while to answer; the rest of Mr. Player works meanwhile." } else { "" };
        kit::notice(ui, icons::REFRESH, t().accent_ink, &format!("Looking for games in {}…{hint}", names.join(", ")));
        ui.add_space(6.0);
    }
}

pub fn empty_state(app: &mut App, ui: &mut Ui) {
    if app.scanning().is_some() {
        return;
    }
    ui.add_space(48.0);
    card(ui, |ui| {
        ui.add_space(26.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(icons::DISC).font(theme::icon(54.0)).color(t().accent));
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Your game shelf is ready").font(theme::bold(21.0)));
            ui.add_space(6.0);
            let mrr_dir = read_mr_ripper_games_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "~/Games".into());
            dim(
                ui,
                format!(
                    "Drop any raw .iso game disc anywhere on this window, add an .iso file directly, or point Mr. Player at a games folder (Mr. Ripper default: {mrr_dir})."
                ),
            );
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if kit::primary_button(ui, icons::DISC, "Add raw ISO…", vec2(184.0, 42.0), true).clicked() {
                    app.pick_iso_files();
                }
                if kit::button(ui, icons::FOLDER_PLUS, "Add folder…").clicked() {
                    app.pick_extra_folder();
                }
            });
            ui.add_space(14.0);
            if !app.settings.library_dirs().is_empty() {
                ui.horizontal_wrapped(|ui| {
                    chip(ui, "Watching", t().accent_ink);
                    for d in app.settings.library_dirs() {
                        ui.label(egui::RichText::new(d.display().to_string()).font(theme::mono(11.5)).color(t().dim));
                    }
                });
            }
        });
        ui.add_space(24.0);
    });
}
