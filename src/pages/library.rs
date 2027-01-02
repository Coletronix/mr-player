//! All Games overview grid with search, platform filters, and quick-play cards.
use super::column;
use crate::app::App;
use crate::config::read_mr_ripper_games_dir;
use crate::icons;
use crate::kit::{self, bytes, card, chip, dim, elide, paint_game_art, playtime, segmented};
use crate::launcher::LaunchMode;
use crate::library::GamePlatform;
use crate::theme::{self, PANEL_RADIUS, mix, t};
use eframe::egui::{self, Align2, Layout, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Favorites,
    Windows,
    Dos,
    Console,
}

const FILTERS: [(Filter, &str); 5] = [
    (Filter::All, "All"),
    (Filter::Favorites, "Favorites"),
    (Filter::Windows, "Windows PC"),
    (Filter::Dos, "DOS"),
    (Filter::Console, "Console"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    column(ui, "library", 960.0, |ui| {
        kit::heading(ui, "Game Library", 22.0, |ui| {
            if kit::button(ui, icons::FOLDER_PLUS, "Add folder").clicked() {
                app.pick_extra_folder(ui.ctx());
            }
            if kit::button(ui, icons::REFRESH, "Rescan").clicked() {
                app.rescan(ui.ctx());
            }
        });
        ui.add_space(6.0);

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
            if app.games.is_empty() {
                return;
            }
        }

        if app.games.is_empty() {
            empty_state(app, ui);
            return;
        }

        // Search + filter bar
        ui.horizontal(|ui| {
            let search_w = (ui.available_width() * 0.38).clamp(180.0, 320.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.search_query)
                    .hint_text("Search games…")
                    .desired_width(search_w),
            );
            ui.add_space(8.0);
            segmented(ui, &mut app.library_filter, &FILTERS);
        });
        ui.add_space(12.0);

        let query = app.search_query.trim().to_ascii_lowercase();
        let filter = app.library_filter;
        let matching: Vec<usize> = (0..app.games.len())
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

        if matching.is_empty() {
            card(ui, |ui| {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("No games match this filter").font(theme::medium(14.0)));
                    dim(ui, "Try clearing the search box or choosing another platform.");
                });
                ui.add_space(12.0);
            });
            return;
        }

        let avail = ui.available_width();
        let cols = if avail >= 860.0 {
            3
        } else if avail >= 520.0 {
            2
        } else {
            1
        };
        let gap = 12.0;
        let card_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
        let mut launch_idx = None;
        let mut open_idx = None;
        let mut toggle_fav: Option<String> = None;

        for chunk in matching.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &idx in chunk {
                    let action = game_card(app, ui, idx, card_w);
                    match action {
                        CardAction::Open => open_idx = Some(idx),
                        CardAction::Play => launch_idx = Some(idx),
                        CardAction::ToggleFav(slug) => toggle_fav = Some(slug),
                        CardAction::None => {}
                    }
                }
            });
            ui.add_space(gap);
        }

        if let Some(slug) = toggle_fav {
            let meta = app.settings.meta_mut(&slug);
            meta.favorite = !meta.favorite;
            app.settings.save();
        }
        if let Some(idx) = open_idx {
            app.select_game(idx);
        }
        if let Some(idx) = launch_idx {
            app.select_game(idx);
            let ctx = ui.ctx().clone();
            app.launch_selected(LaunchMode::Play, ctx);
        }
    });
}

enum CardAction {
    None,
    Open,
    Play,
    ToggleFav(String),
}

fn game_card(app: &mut App, ui: &mut Ui, idx: usize, width: f32) -> CardAction {
    let tokens = t();
    let slug = app.games[idx].slug().to_owned();
    let title = app.games[idx].title().to_owned();
    let platform = app.games[idx].manifest.platform;
    let size = app.games[idx].size_bytes;
    let running = app.running.as_ref().is_some_and(|r| r.is_running() && r.slug == slug);
    let meta = app.settings.meta(&slug);
    let tex = app.game_icon_texture(ui.ctx(), idx);

    let height = 132.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();

    ui.painter().rect(
        rect,
        PANEL_RADIUS,
        if hovered { mix(tokens.panel, tokens.hover, 0.5) } else { tokens.panel },
        Stroke::new(
            1.0,
            if running {
                tokens.good
            } else if hovered {
                mix(tokens.border, tokens.accent, 0.55)
            } else {
                tokens.border
            },
        ),
        StrokeKind::Inside,
    );

    // Game art thumbnail
    let art_rect = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(76.0, 76.0));
    paint_game_art(ui, art_rect, tex.as_ref(), platform, &title, running);

    // Title & metadata
    let text_left = art_rect.right() + 12.0;
    let text_room = (rect.right() - text_left - 34.0).max(40.0);
    let title_galley = elide(ui, &title, theme::semibold(14.5), tokens.text, text_room);
    ui.painter().galley(pos2(text_left, rect.top() + 14.0), title_galley, tokens.text);

    let sub = if size > 0 { format!("{}  ·  {}", platform.label(), bytes(size)) } else { platform.label().to_owned() };
    let sub_galley = elide(ui, &sub, theme::body(11.5), tokens.dim, text_room);
    ui.painter().galley(pos2(text_left, rect.top() + 36.0), sub_galley, tokens.dim);

    let play_str = if running {
        format!("{} now", app.running.as_ref().map_or("Playing", |r| r.doing()))
    } else {
        playtime(meta.playtime_secs)
    };
    let play_color = if running { tokens.good } else { tokens.dim };
    let play_galley = elide(ui, &play_str, theme::body(11.5), play_color, text_room);
    ui.painter().galley(pos2(text_left, rect.top() + 56.0), play_galley, play_color);

    // Favorite star top-right
    let star_rect = Rect::from_min_size(pos2(rect.right() - 34.0, rect.top() + 8.0), vec2(26.0, 26.0));
    let star_resp = ui
        .interact(star_rect, ui.scope_id().with(("fav", &slug)), Sense::click())
        .on_hover_text(if meta.favorite { "Remove favorite" } else { "Add to favorites" });
    if star_resp.hovered() {
        ui.painter().rect_filled(star_rect, 6, tokens.hover);
    }
    ui.painter().text(
        star_rect.center(),
        Align2::CENTER_CENTER,
        icons::STAR,
        if meta.favorite { theme::icon_fill(15.0) } else { theme::icon(15.0) },
        if meta.favorite { tokens.warning } else { tokens.dim },
    );
    if star_resp.clicked() {
        return CardAction::ToggleFav(slug);
    }

    // Bottom strip inside card: profile summary + Play pill
    let foot = Rect::from_min_max(pos2(rect.left() + 12.0, rect.bottom() - 34.0), pos2(rect.right() - 12.0, rect.bottom() - 10.0));
    let profile = app.settings.effective_profile(&slug);
    let summary = format!("{} · {}", profile.upscaler.short(), profile.window_mode.label());
    let sum_galley = elide(ui, &summary, theme::body(11.5), tokens.dim, foot.width() - 78.0);
    ui.painter().galley(pos2(foot.left(), foot.center().y - sum_galley.size().y * 0.5), sum_galley, tokens.dim);

    let play_rect = Rect::from_min_size(pos2(foot.right() - 68.0, foot.top()), vec2(68.0, 24.0));
    let play_resp = ui.interact(play_rect, ui.scope_id().with(("play", &slug)), Sense::click());
    let btn_fill = if running {
        tokens.good
    } else if play_resp.hovered() {
        mix(tokens.accent, egui::Color32::WHITE, 0.12)
    } else {
        tokens.accent
    };
    ui.painter().rect_filled(play_rect, 5, btn_fill);
    ui.painter().text(
        play_rect.center(),
        Align2::CENTER_CENTER,
        if running { "Running" } else { "Play" },
        theme::semibold(11.5),
        tokens.on_accent,
    );
    if play_resp.clicked() {
        return CardAction::Play;
    }

    if response.clicked() {
        return CardAction::Open;
    }
    CardAction::None
}

fn empty_state(app: &mut App, ui: &mut Ui) {
    ui.add_space(40.0);
    card(ui, |ui| {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(icons::DISC).font(theme::icon(48.0)).color(t().accent));
            ui.add_space(8.0);
            ui.label(egui::RichText::new("No Mr. Ripper games found yet").font(theme::semibold(18.0)));
            ui.add_space(4.0);
            let mrr_dir = read_mr_ripper_games_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "~/Games".into());
            dim(
                ui,
                format!("Rip a ROM game disc with Mr. Ripper (saving to {mrr_dir}) or add an existing games folder below."),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                    if kit::button(ui, icons::FOLDER_PLUS, "Add game folder…").clicked() {
                        app.pick_extra_folder(ui.ctx());
                    }
                });
            });
            ui.add_space(8.0);
            if !app.settings.library_dirs().is_empty() {
                ui.horizontal_wrapped(|ui| {
                    chip(ui, "Watching", t().accent_ink);
                    for d in app.settings.library_dirs() {
                        ui.label(egui::RichText::new(d.display().to_string()).font(theme::mono(11.5)).color(t().dim));
                    }
                });
            }
        });
        ui.add_space(16.0);
    });
}
