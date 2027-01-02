//! Home showcase hub: Spotlight hero, library stats, Recently Played shelf, and Favorites.
use super::column;
use super::configure::ConfigTab;
use super::library::{self, CardAction, Filter};
use crate::app::{App, Place};
use crate::config::LibrarySort;
use crate::icons;
use crate::kit::{
    self, bytes, chip, danger_button, elide, eyebrow, hero_button, paint_hero_backdrop, paint_poster_art, playtime,
    primary_button,
};
use crate::launcher::LaunchMode;
use crate::library::GamePlatform;
use crate::saves;
use crate::theme::{self, PANEL_RADIUS, RADIUS, mix, platform_color, t, with_alpha};
use eframe::egui::{self, Align, Color32, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

pub fn show(app: &mut App, ui: &mut Ui) {
    column(ui, "home page", 1180.0, |ui| {
        library::scan_notices(app, ui);
        if app.games.is_empty() {
            library::empty_state(app, ui);
            return;
        }

        let spotlight = pick_spotlight(app);
        spotlight_hero(app, ui, spotlight);
        ui.add_space(18.0);

        stats_strip(app, ui);
        ui.add_space(22.0);

        // Recently played shelf
        let recent = recent_indices(app, 6);
        if !recent.is_empty() {
            shelf_section(app, ui, "Jump Back In", "View full library", &recent, |app| {
                app.library_filter = Filter::All;
                app.looks.library_sort = LibrarySort::Recent;
                app.place = Place::Library;
            });
            ui.add_space(22.0);
        }

        // Favorites shelf
        let favs: Vec<usize> = (0..app.games.len())
            .filter(|&i| app.settings.games.get(app.games[i].slug()).is_some_and(|m| m.favorite))
            .take(6)
            .collect();
        if !favs.is_empty() {
            shelf_section(app, ui, "Favorites", "All favorites", &favs, |app| {
                app.open_favorites();
            });
            ui.add_space(22.0);
        }

        // Quick browse by platform
        platform_row(app, ui);
    });
}

fn pick_spotlight(app: &App) -> usize {
    if let Some(run_idx) = app.running_index() {
        return run_idx;
    }
    let mut best = 0usize;
    let mut best_key = (0u64, false, 0u64);
    for (idx, g) in app.games.iter().enumerate() {
        let meta = app.settings.games.get(g.slug());
        let last = meta.and_then(|m| m.last_played_unix).unwrap_or(0);
        let fav = meta.is_some_and(|m| m.favorite);
        let pt = meta.map_or(0, |m| m.playtime_secs);
        let key = (last, fav, pt);
        if key > best_key {
            best_key = key;
            best = idx;
        }
    }
    best
}

fn recent_indices(app: &App, limit: usize) -> Vec<usize> {
    let mut list: Vec<usize> = (0..app.games.len()).collect();
    list.sort_by(|&a, &b| {
        let ma = app.settings.games.get(app.games[a].slug());
        let mb = app.settings.games.get(app.games[b].slug());
        let la = ma.and_then(|m| m.last_played_unix).unwrap_or(0);
        let lb = mb.and_then(|m| m.last_played_unix).unwrap_or(0);
        let pa = ma.map_or(0, |m| m.playtime_secs);
        let pb = mb.map_or(0, |m| m.playtime_secs);
        lb.cmp(&la)
            .then_with(|| pb.cmp(&pa))
            .then_with(|| app.games[a].title().to_ascii_lowercase().cmp(&app.games[b].title().to_ascii_lowercase()))
    });
    list.truncate(limit);
    list
}

fn spotlight_hero(app: &mut App, ui: &mut Ui, idx: usize) {
    let tokens = t();
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let is_demo = app.games[idx].demo;
    let meta = app.settings.meta(&slug);
    let profile = app.settings.effective_profile(&slug);
    let running_this = app.running_index() == Some(idx);
    let running_any = app.running.as_ref().is_some_and(|r| r.is_running());
    let needs_install = app.game_needs_install(idx);

    let cover = app.game_cover(ui.ctx(), idx);
    let hero = app.game_hero(ui.ctx(), idx);
    let accent_tint = hero
        .as_ref()
        .and_then(|a| a.accent)
        .or_else(|| cover.as_ref().and_then(|a| a.accent))
        .unwrap_or_else(|| platform_color(platform));

    let hero_h = 248.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, hero_h), Sense::hover());

    // Rounded spotlight banner with atmospheric backdrop
    paint_hero_backdrop(
        ui,
        rect,
        hero.as_ref().map(|a| &a.texture),
        accent_tint,
        platform,
        (PANEL_RADIUS + 4) as f32,
    );
    ui.painter().rect_stroke(
        rect,
        PANEL_RADIUS + 4,
        Stroke::new(1.0, if running_this { tokens.good } else { tokens.border }),
        StrokeKind::Inside,
    );

    // Poster on the left
    let poster_h = 192.0;
    let poster_w = 132.0;
    let poster_rect = Rect::from_min_size(
        pos2(rect.left() + 26.0, rect.center().y - poster_h * 0.5),
        vec2(poster_w, poster_h),
    );
    ui.painter().add(
        egui::Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(if tokens.dark { 130 } else { 60 }),
        }
        .as_shape(poster_rect, PANEL_RADIUS),
    );
    let poster_resp = ui.interact(poster_rect, ui.scope_id().with(("spot poster", idx)), Sense::click());
    let hover = ui.ctx().animate_bool_responsive(poster_resp.id, poster_resp.hovered());
    paint_poster_art(ui, poster_rect, cover.as_ref(), platform, &title, running_this, hover);
    if poster_resp.clicked() {
        app.select_game(idx);
    }

    // Content column to the right of poster
    let content_rect = Rect::from_min_max(
        pos2(poster_rect.right() + 26.0, rect.top() + 24.0),
        pos2(rect.right() - 26.0, rect.bottom() - 22.0),
    );
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(content_rect)
            .layout(Layout::top_down(Align::Min))
            .id_salt("spotlight content"),
    );

    col.horizontal(|ui| {
        if running_this {
            eyebrow(ui, &app.doing_now(), tokens.good);
        } else if meta.last_played_unix.is_some() {
            eyebrow(ui, "Jump Back In", tokens.accent_ink);
        } else {
            eyebrow(ui, "Featured in Library", tokens.accent_ink);
        }
        ui.add_space(8.0);
        chip(ui, platform.label(), platform_color(platform));
        if needs_install {
            chip(ui, "Installer ready", tokens.warning);
        }
        if meta.use_custom_profile {
            chip(ui, "Custom profile", tokens.accent_ink);
        }
    });

    col.add_space(6.0);
    let title_gal = elide(&col, &title, theme::bold(28.0), tokens.text, content_rect.width());
    col.add(egui::Label::new(title_gal));
    col.add_space(4.0);

    // Rich metadata & active profile summary
    let mut meta_parts = vec![playtime(meta.playtime_secs)];
    if meta.launch_count > 0 {
        meta_parts.push(format!(
            "{} session{}",
            meta.launch_count,
            if meta.launch_count == 1 { "" } else { "s" }
        ));
    }
    if let Some(ts) = meta.last_played_unix {
        meta_parts.push(format!("Last played {}", saves::format_timestamp(ts)));
    }
    let meta_line = meta_parts.join("   ·   ");
    col.label(egui::RichText::new(meta_line).size(12.5).color(tokens.dim));
    col.add_space(4.0);
    col.label(
        egui::RichText::new(profile.summary())
            .font(theme::mono(11.5))
            .color(tokens.muted),
    );

    // Push action buttons to the bottom of the hero area
    let rem = (col.available_height() - 48.0).max(12.0);
    col.add_space(rem);

    col.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if running_this {
            if danger_button(ui, icons::STOP, "Stop Game", vec2(154.0, 42.0), true).clicked() {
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
                "Play Now"
            };
            let enabled = !is_demo && !running_any;
            if primary_button(ui, icons::PLAY, label, vec2(154.0, 42.0), enabled).clicked() {
                let ctx = ui.ctx().clone();
                app.launch_game(idx, LaunchMode::Play, ctx);
            }
        }

        if hero_button(ui, icons::EYE, "Game Details", false).clicked() {
            app.select_game(idx);
        }
        if hero_button(ui, icons::SLIDERS_H, "Configure", meta.use_custom_profile).clicked() {
            app.open_configure(idx, ConfigTab::Display);
        }
    });
}

fn stats_strip(app: &mut App, ui: &mut Ui) {
    let total_games = app.games.len();
    let total_size: u64 = app.games.iter().map(|g| g.size_bytes).sum();
    let total_play: u64 = app.settings.games.values().map(|m| m.playtime_secs).sum();
    let total_sessions: u32 = app.settings.games.values().map(|m| m.launch_count).sum();
    let fav_count = app
        .games
        .iter()
        .filter(|g| app.settings.games.get(g.slug()).is_some_and(|m| m.favorite))
        .count();
    let need_setup = (0..app.games.len()).filter(|&i| app.game_needs_install(i)).count();
    let ready = total_games.saturating_sub(need_setup);

    let gap = 12.0;
    let cols = if ui.available_width() >= 760.0 { 4 } else { 2 };
    let card_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;

    let tiles = [
        (
            icons::BOOKS,
            "Collection",
            format!("{total_games} Game{}", if total_games == 1 { "" } else { "s" }),
            bytes(total_size),
            t().accent,
            0usize,
        ),
        (
            icons::CLOCK,
            "Time Played",
            playtime(total_play),
            format!("{total_sessions} session{}", if total_sessions == 1 { "" } else { "s" }),
            t().good,
            1usize,
        ),
        (
            icons::STAR,
            "Favorites",
            format!("{fav_count} Starred"),
            if fav_count > 0 { "Quick access enabled".into() } else { "Star games to pin".into() },
            t().warning,
            2usize,
        ),
        (
            icons::CHECK_CIRCLE,
            "Install Status",
            format!("{ready} Ready"),
            if need_setup > 0 {
                format!("{need_setup} waiting for setup")
            } else {
                "All games ready to play".into()
            },
            platform_color(GamePlatform::WindowsPc),
            3usize,
        ),
    ];

    let mut clicked = None;
    for chunk in tiles.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (icon, label, value, sub, tint, action_id) in chunk {
                if stat_card(ui, card_w, icon, label, value, sub, *tint).clicked() {
                    clicked = Some(*action_id);
                }
            }
        });
        if cols == 2 {
            ui.add_space(gap);
        }
    }

    match clicked {
        Some(0) | Some(3) => {
            app.library_filter = Filter::All;
            app.place = Place::Library;
        }
        Some(1) => {
            app.library_filter = Filter::All;
            app.looks.library_sort = LibrarySort::Playtime;
            app.place = Place::Library;
        }
        Some(2) => app.open_favorites(),
        _ => {}
    }
}

fn stat_card(
    ui: &mut Ui,
    width: f32,
    icon: &str,
    label: &str,
    value: &str,
    sub: &str,
    tint: Color32,
) -> egui::Response {
    let tokens = t();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 76.0), Sense::click());
    let hot = resp.hovered();
    ui.painter().rect(
        rect,
        PANEL_RADIUS,
        if hot { mix(tokens.panel, tokens.hover, 0.55) } else { tokens.panel },
        Stroke::new(1.0, if hot { mix(tokens.border, tint, 0.5) } else { tokens.border }),
        StrokeKind::Inside,
    );

    let icon_box = Rect::from_min_size(pos2(rect.left() + 14.0, rect.center().y - 19.0), vec2(38.0, 38.0));
    ui.painter().rect_filled(icon_box, 10, with_alpha(tint, if tokens.dark { 0.16 } else { 0.13 }));
    kit::icon_text(ui, icon_box.center(), icon, 18.0, tint);

    let tx = icon_box.right() + 12.0;
    let room = (rect.right() - tx - 12.0).max(40.0);
    let lbl = elide(ui, &label.to_ascii_uppercase(), theme::semibold(10.0), tokens.muted, room);
    ui.painter().galley(pos2(tx, rect.top() + 11.0), lbl, tokens.muted);

    let val = elide(ui, value, theme::bold(16.0), tokens.text, room);
    ui.painter().galley(pos2(tx, rect.top() + 26.0), val, tokens.text);

    let sub_g = elide(ui, sub, theme::body(11.5), tokens.dim, room);
    ui.painter().galley(pos2(tx, rect.top() + 49.0), sub_g, tokens.dim);

    resp
}

fn shelf_section(
    app: &mut App,
    ui: &mut Ui,
    title: &str,
    action_text: &str,
    indices: &[usize],
    on_view_all: impl FnOnce(&mut App),
) {
    let mut go_all = false;
    kit::heading(ui, title, 17.0, |ui| {
        if kit::link(ui, action_text).clicked() {
            go_all = true;
        }
    });
    ui.add_space(10.0);

    let avail = ui.available_width();
    let gap = 14.0;
    let cols = ((avail + gap) / 192.0).floor().clamp(2.0, 6.0) as usize;
    let card_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
    let visible = &indices[..indices.len().min(cols)];

    let mut open_idx = None;
    let mut launch_idx = None;
    let mut config_idx = None;
    let mut toggle_fav = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for &idx in visible {
            match library::poster_card(app, ui, idx, card_w, "home") {
                CardAction::Open => open_idx = Some(idx),
                CardAction::Play => launch_idx = Some(idx),
                CardAction::Configure => config_idx = Some(idx),
                CardAction::ToggleFav(slug) => toggle_fav = Some(slug),
                CardAction::None => {}
            }
        }
    });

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
    } else if go_all {
        on_view_all(app);
    }
}

fn platform_row(app: &mut App, ui: &mut Ui) {
    let win_n = app
        .games
        .iter()
        .filter(|g| matches!(g.manifest.platform, GamePlatform::WindowsPc | GamePlatform::Generic))
        .count();
    let dos_n = app
        .games
        .iter()
        .filter(|g| g.manifest.platform == GamePlatform::DosPc)
        .count();
    let con_n = app.games.iter().filter(|g| g.manifest.platform.is_console()).count();

    let buckets = [
        (Filter::Windows, "Windows PC", win_n, platform_color(GamePlatform::WindowsPc), icons::DESKTOP),
        (Filter::Dos, "DOS PC", dos_n, platform_color(GamePlatform::DosPc), icons::TERMINAL),
        (Filter::Console, "Console Discs", con_n, platform_color(GamePlatform::GameCube), icons::GAME_CONTROLLER),
    ];

    let active_buckets: Vec<_> = buckets.into_iter().filter(|b| b.2 > 0).collect();
    if active_buckets.len() < 2 {
        return;
    }

    kit::heading(ui, "Browse by Platform", 17.0, |_| {});
    ui.add_space(8.0);
    let tokens = t();
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
        for (filter, label, count, tint, icon) in active_buckets {
            let (rect, resp) = ui.allocate_exact_size(vec2(204.0, 50.0), Sense::click());
            let hot = resp.hovered();
            ui.painter().rect(
                rect,
                RADIUS + 3,
                if hot { tokens.hover } else { tokens.panel },
                Stroke::new(1.0, if hot { mix(tokens.border, tint, 0.55) } else { tokens.border }),
                StrokeKind::Inside,
            );
            let dot = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(28.0, 28.0));
            ui.painter().rect_filled(dot, 8, with_alpha(tint, 0.18));
            kit::icon_text(ui, dot.center(), icon, 15.5, tint);
            ui.painter().text(
                pos2(dot.right() + 10.0, rect.center().y - 7.0),
                egui::Align2::LEFT_CENTER,
                label,
                theme::semibold(13.0),
                tokens.text,
            );
            ui.painter().text(
                pos2(dot.right() + 10.0, rect.center().y + 9.0),
                egui::Align2::LEFT_CENTER,
                format!("{count} game{}", if count == 1 { "" } else { "s" }),
                theme::body(11.5),
                tokens.dim,
            );
            if resp.clicked() {
                pick = Some(filter);
            }
        }
    });
    if let Some(f) = pick {
        app.library_filter = f;
        app.place = Place::Library;
    }
}
