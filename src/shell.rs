//! Showcase launcher chrome: collapsible nav rail, integrated top bar, Ctrl+K palette, Now-Playing dock, and toasts.
use crate::app::{App, Place, ToastLevel};
use crate::kit::{self, elide, format_clock, paint_mini_art};
use crate::launcher::LaunchMode;
use crate::pages::library::Filter;
use crate::theme::{self, PANEL_RADIUS, RADIUS, mix, platform_color, t, with_alpha};
use crate::icons;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, Key, Layout, Order, Rect, ResizeDirection, Role, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};

pub const RAIL_WIDE: f32 = 220.0;
pub const RAIL_SLIM: f32 = 66.0;
pub const TOP: f32 = 48.0;
pub const NOW_PLAYING_HEIGHT: f32 = 62.0;

pub fn sidebar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let tokens = t();
    let slim = app.looks.rail_collapsed;

    ui.painter().rect_filled(rect, 0, tokens.side);
    ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, tokens.border_subtle));
    move_window(ui, Rect::from_min_size(rect.min, vec2(rect.width(), 56.0)), "rail drag");

    // Brand emblem + collapse toggle
    let brand_y = rect.top() + 14.0;
    let badge_x = if slim {
        rect.center().x - 14.0
    } else if cfg!(target_os = "macos") {
        rect.left() + 82.0
    } else {
        rect.left() + 16.0
    };
    let badge = Rect::from_min_size(pos2(badge_x, brand_y), vec2(28.0, 28.0));
    let badge_resp = ui.interact(badge, ui.scope_id().with("brand home"), Sense::click());
    if badge_resp.clicked() {
        app.place = Place::Home;
        app.configure_open = false;
    }
    ui.painter().rect_filled(badge, 8, tokens.accent);
    ui.painter().circle_stroke(badge.center(), 9.0, Stroke::new(1.6, tokens.on_accent));
    ui.painter().text(
        pos2(badge.center().x + 1.0, badge.center().y),
        Align2::CENTER_CENTER,
        icons::PLAY,
        theme::icon_fill(10.5),
        tokens.on_accent,
    );

    if !slim {
        ui.painter().text(
            pos2(badge.right() + 10.0, badge.center().y - 1.0),
            Align2::LEFT_CENTER,
            "Mr. Player",
            theme::bold(15.0),
            tokens.text,
        );
        let tog_rect = Rect::from_center_size(pos2(rect.right() - 22.0, badge.center().y), vec2(28.0, 28.0));
        let tog = ui
            .interact(tog_rect, ui.scope_id().with("collapse rail"), Sense::click())
            .on_hover_text("Collapse sidebar");
        if tog.hovered() {
            ui.painter().rect_filled(tog_rect, RADIUS, tokens.hover);
        }
        kit::icon_text(ui, tog_rect.center(), icons::SIDEBAR, 16.0, tokens.dim);
        if tog.clicked() {
            app.looks.rail_collapsed = true;
        }
    }

    let pad_x = if slim { 9.0 } else { 10.0 };
    let top_y = rect.top() + 58.0;
    let footer_h = if slim { 118.0 } else { 166.0 };
    let inner = Rect::from_min_max(pos2(rect.left() + pad_x, top_y), pos2(rect.right() - pad_x, rect.bottom() - 10.0));
    let nav_rect = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - footer_h));
    let foot_rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - footer_h + 6.0), inner.max);

    // Primary navigation + quick-jump strip
    let mut nav_ui = ui.new_child(UiBuilder::new().max_rect(nav_rect).id_salt("rail nav"));
    nav_ui.spacing_mut().item_spacing.y = 3.0;

    let fav_count = app
        .games
        .iter()
        .filter(|g| app.settings.games.get(g.slug()).is_some_and(|m| m.favorite))
        .count();

    if nav_item(
        &mut nav_ui,
        icons::HOUSE,
        "Home",
        app.place == Place::Home,
        None,
        slim,
    )
    .clicked()
    {
        app.place = Place::Home;
        app.configure_open = false;
    }

    let lib_active = app.place == Place::Library && app.library_filter != Filter::Favorites;
    if nav_item(
        &mut nav_ui,
        icons::SQUARES_FOUR,
        "Library",
        lib_active,
        (!app.games.is_empty()).then_some(app.games.len()),
        slim,
    )
    .clicked()
    {
        if app.library_filter == Filter::Favorites {
            app.library_filter = Filter::All;
        }
        app.place = Place::Library;
        app.configure_open = false;
    }

    let fav_active = app.place == Place::Library && app.library_filter == Filter::Favorites;
    if nav_item(
        &mut nav_ui,
        icons::STAR,
        "Favorites",
        fav_active,
        (fav_count > 0).then_some(fav_count),
        slim,
    )
    .clicked()
    {
        app.open_favorites();
    }

    // Divider before Quick-Jump strip
    nav_ui.add_space(10.0);
    let div_y = nav_ui.cursor().top();
    nav_ui.painter().hline(
        nav_rect.left() + 6.0..=nav_rect.right() - 6.0,
        div_y,
        Stroke::new(1.0, tokens.border_subtle),
    );
    nav_ui.add_space(10.0);

    if !slim {
        nav_ui.horizontal(|ui| {
            ui.add_space(8.0);
            kit::eyebrow(ui, "Quick Jump", tokens.muted);
        });
        nav_ui.add_space(4.0);
    }

    // Quick-jump pinned & recent games (clean mini-cover list, up to 10 games)
    let scroll_avail = nav_ui.available_height().max(40.0);
    egui::ScrollArea::vertical()
        .id_salt("rail quick jump")
        .max_height(scroll_avail)
        .auto_shrink([false, false])
        .show(&mut nav_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let quick = quick_jump_indices(app);
            if quick.is_empty() && !slim {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    kit::dim(ui, if app.scanning().is_some() { "Looking for games…" } else { "No games yet" });
                });
            }
            let running_idx = app.running_index();
            let mut open_idx = None;
            for idx in quick {
                let art = app.game_cover(ui.ctx(), idx);
                let g = &app.games[idx];
                let selected = app.place == Place::Game && app.selected == Some(idx);
                let running = running_idx == Some(idx);
                let fav = app.settings.games.get(g.slug()).is_some_and(|m| m.favorite);
                if quick_game_row(ui, g.title(), g.manifest.platform, art.as_ref(), selected, running, fav, slim)
                    .clicked()
                {
                    open_idx = Some(idx);
                }
            }
            if let Some(idx) = open_idx {
                app.select_game(idx);
            }
        });

    // Bottom rail actions
    let mut foot_ui = ui.new_child(UiBuilder::new().max_rect(foot_rect).id_salt("rail footer"));
    foot_ui.spacing_mut().item_spacing.y = 3.0;
    let fdiv = foot_ui.cursor().top();
    foot_ui.painter().hline(
        foot_rect.left() + 6.0..=foot_rect.right() - 6.0,
        fdiv,
        Stroke::new(1.0, tokens.border_subtle),
    );
    foot_ui.add_space(8.0);

    if slim {
        if nav_item(&mut foot_ui, icons::SIDEBAR, "Expand sidebar", false, None, true).clicked() {
            app.looks.rail_collapsed = false;
        }
    } else {
        if nav_item(&mut foot_ui, icons::DISC, "Add raw ISO…", false, None, false).clicked() {
            app.pick_iso_files();
        }
        if nav_item(&mut foot_ui, icons::FOLDER_PLUS, "Add folder…", false, None, false).clicked() {
            app.pick_extra_folder();
        }
    }

    if nav_item(
        &mut foot_ui,
        icons::GEAR,
        "Settings",
        app.place == Place::Settings,
        None,
        slim,
    )
    .clicked()
    {
        app.place = Place::Settings;
        app.configure_open = false;
    }
}

fn quick_jump_indices(app: &App) -> Vec<usize> {
    let running_idx = app.running_index();
    let mut indices: Vec<usize> = (0..app.games.len()).collect();
    indices.sort_by(|&a, &b| {
        let ra = running_idx == Some(a);
        let rb = running_idx == Some(b);
        let ma = app.settings.games.get(app.games[a].slug());
        let mb = app.settings.games.get(app.games[b].slug());
        let fa = ma.is_some_and(|m| m.favorite);
        let fb = mb.is_some_and(|m| m.favorite);
        let la = ma.and_then(|m| m.last_played_unix).unwrap_or(0);
        let lb = mb.and_then(|m| m.last_played_unix).unwrap_or(0);
        rb.cmp(&ra)
            .then_with(|| fb.cmp(&fa))
            .then_with(|| lb.cmp(&la))
            .then_with(|| app.games[a].title().to_ascii_lowercase().cmp(&app.games[b].title().to_ascii_lowercase()))
    });
    indices.truncate(12);
    indices
}

fn nav_item(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    selected: bool,
    badge: Option<usize>,
    slim: bool,
) -> egui::Response {
    let tokens = t();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let response = response.on_hover_text(if slim { label } else { "" });
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));

    let hot = response.hovered() || response.has_focus();
    if selected {
        ui.painter().rect_filled(rect, 9, tokens.accent_soft);
        let bar = Rect::from_min_size(pos2(rect.left(), rect.top() + 8.0), vec2(3.0, rect.height() - 16.0));
        ui.painter().rect_filled(bar, 2, tokens.accent);
    } else if hot {
        ui.painter().rect_filled(rect, 9, tokens.hover);
    }

    let ink = if selected {
        tokens.accent_ink
    } else if hot {
        tokens.text
    } else {
        tokens.dim
    };

    if slim {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            if selected { theme::icon_fill(19.0) } else { theme::icon(19.0) },
            ink,
        );
    } else {
        ui.painter().text(
            pos2(rect.left() + 21.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            if selected { theme::icon_fill(18.0) } else { theme::icon(18.0) },
            ink,
        );
        let reserve = if badge.is_some() { 34.0 } else { 10.0 };
        let galley = elide(
            ui,
            label,
            if selected { theme::semibold(13.5) } else { theme::medium(13.5) },
            if selected { tokens.accent_ink } else { tokens.text },
            rect.width() - 42.0 - reserve,
        );
        ui.painter().galley(pos2(rect.left() + 40.0, rect.center().y - galley.size().y * 0.5), galley, ink);
        if let Some(count) = badge {
            let txt = count.to_string();
            let bg_gal = ui.painter().layout_no_wrap(txt, theme::semibold(11.0), ink);
            let pill = Rect::from_center_size(
                pos2(rect.right() - 18.0, rect.center().y),
                vec2((bg_gal.size().x + 12.0).max(22.0), 20.0),
            );
            ui.painter().rect_filled(
                pill,
                99,
                if selected {
                    with_alpha(tokens.accent, 0.25)
                } else {
                    tokens.raised
                },
            );
            ui.painter().galley(
                pos2(pill.center().x - bg_gal.size().x * 0.5, pill.center().y - bg_gal.size().y * 0.5),
                bg_gal,
                if selected { tokens.accent_ink } else { tokens.dim },
            );
        }
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn quick_game_row(
    ui: &mut Ui,
    title: &str,
    platform: crate::library::GamePlatform,
    art: Option<&kit::ArtAsset>,
    selected: bool,
    running: bool,
    favorite: bool,
    slim: bool,
) -> egui::Response {
    let tokens = t();
    let height = if slim { 42.0 } else { 40.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let response = if slim { response.on_hover_text(title) } else { response };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, title));

    let hot = response.hovered() || response.has_focus();
    if selected {
        ui.painter().rect_filled(rect, 9, tokens.accent_soft);
    } else if hot {
        ui.painter().rect_filled(rect, 9, tokens.hover);
    }

    let thumb_pos = if slim {
        pos2(rect.center().x - 14.0, rect.center().y - 14.0)
    } else {
        pos2(rect.left() + 8.0, rect.center().y - 13.0)
    };
    let thumb_size = if slim { 28.0 } else { 26.0 };
    let thumb = Rect::from_min_size(thumb_pos, Vec2::splat(thumb_size));
    paint_mini_art(ui, thumb, art, platform, running);

    if running {
        ui.painter().circle_filled(pos2(thumb.right() - 1.0, thumb.bottom() - 1.0), 4.5, tokens.side);
        ui.painter().circle_filled(pos2(thumb.right() - 1.0, thumb.bottom() - 1.0), 3.0, tokens.good);
    }

    if !slim {
        let ink = if selected { tokens.accent_ink } else { tokens.text };
        let reserve = if running || favorite { 22.0 } else { 8.0 };
        let room = (rect.right() - (thumb.right() + 10.0) - reserve).max(30.0);
        let galley = elide(
            ui,
            title,
            if selected { theme::semibold(12.5) } else { theme::medium(12.5) },
            ink,
            room,
        );
        ui.painter().galley(
            pos2(thumb.right() + 10.0, rect.center().y - galley.size().y * 0.5),
            galley,
            ink,
        );
        if running {
            ui.painter().circle_filled(pos2(rect.right() - 12.0, rect.center().y), 3.5, tokens.good);
        } else if favorite {
            ui.painter().text(
                pos2(rect.right() - 12.0, rect.center().y),
                Align2::CENTER_CENTER,
                icons::STAR,
                theme::icon_fill(11.0),
                tokens.warning,
            );
        }
    }
    response
}

use eframe::egui::Vec2;

pub fn top_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let tokens = t();
    ui.painter().rect_filled(rect, 0, tokens.base);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, tokens.border_subtle));
    move_window(ui, rect, "top bar drag");

    // Left: Back button or breadcrumb
    let left_rect = Rect::from_min_max(
        pos2(rect.left() + 16.0, rect.top()),
        pos2(rect.left() + 260.0, rect.bottom()),
    );
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center))
            .id_salt("top left"),
    );
    if app.place == Place::Game {
        let back_label = match app.return_place {
            Place::Library => "Library",
            _ => "Home",
        };
        if ghost_pill(&mut left, icons::ARROW_LEFT, back_label).clicked() {
            app.go_back();
        }
    } else {
        let crumb = match app.place {
            Place::Home => "Home",
            Place::Library => match app.library_filter {
                Filter::Favorites => "Favorites",
                _ => "Library",
            },
            Place::Settings => "Settings",
            Place::Game => "",
        };
        left.label(egui::RichText::new(crumb).font(theme::semibold(13.5)).color(tokens.dim));
    }

    // Center: Sleek Quick-Search / Command Palette trigger
    let search_w = (rect.width() * 0.34).clamp(210.0, 380.0);
    let search_rect = Rect::from_center_size(rect.center(), vec2(search_w, 30.0));
    let search_resp = ui
        .interact(search_rect, ui.scope_id().with("palette trigger"), Sense::click())
        .on_hover_text("Quick search & launch (Ctrl+K or /)");
    ui.painter().rect(
        search_rect,
        9,
        if search_resp.hovered() { tokens.hover } else { tokens.field },
        Stroke::new(
            1.0,
            if search_resp.hovered() {
                mix(tokens.border, tokens.accent, 0.5)
            } else {
                tokens.border
            },
        ),
        StrokeKind::Inside,
    );
    kit::icon_text(
        ui,
        pos2(search_rect.left() + 16.0, search_rect.center().y),
        icons::SEARCH,
        14.0,
        tokens.dim,
    );
    ui.painter().text(
        pos2(search_rect.left() + 30.0, search_rect.center().y),
        Align2::LEFT_CENTER,
        "Quick launch or search…",
        theme::body(12.5),
        tokens.muted,
    );
    // Keycap badge
    let keycap = Rect::from_center_size(pos2(search_rect.right() - 28.0, search_rect.center().y), vec2(42.0, 20.0));
    ui.painter().rect(
        keycap,
        5,
        tokens.raised,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    ui.painter().text(keycap.center(), Align2::CENTER_CENTER, "Ctrl+K", theme::mono(10.0), tokens.dim);

    if search_resp.clicked() {
        app.palette_open = true;
        app.palette_query.clear();
        app.palette_cursor = 0;
        app.palette_just_opened = true;
    }

    // Right: Rescan + Window Controls
    let right_rect = Rect::from_min_max(
        pos2(search_rect.right() + 12.0, rect.top()),
        pos2(rect.right() - 8.0, rect.bottom()),
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::right_to_left(Align::Center))
            .id_salt("window controls"),
    );
    row.spacing_mut().item_spacing.x = 3.0;

    if !cfg!(target_os = "macos") {
        let ctx = row.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut win_btn = |icon: &str, tip: &str, danger: bool, command: ViewportCommand| {
            let (r, resp) = row.allocate_exact_size(vec2(34.0, 28.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
            let hot = resp.hovered();
            if hot {
                row.painter().rect_filled(r, 6, if danger { tokens.error } else { tokens.hover });
            }
            kit::icon_text(&row, r.center(), icon, 14.0, if hot && danger { Color32::WHITE } else { tokens.dim });
            if resp.clicked() {
                ctx.send_viewport_cmd(command);
            }
        };
        win_btn(icons::X, "Close", true, ViewportCommand::Close);
        let (icon, tip) = if maximized { (icons::COPY, "Restore") } else { (icons::SQUARE, "Maximise") };
        win_btn(icon, tip, false, ViewportCommand::Maximized(!maximized));
        win_btn(icons::MINUS, "Minimise", false, ViewportCommand::Minimized(true));
        row.add_space(6.0);
    }

    if kit::icon_button(&mut row, icons::REFRESH, "Rescan game library").clicked() {
        app.rescan();
    }
    if !app.last_log.is_empty() && kit::icon_button(&mut row, icons::TERMINAL, "View last launch log").clicked() {
        app.show_log = true;
    }
}

fn ghost_pill(ui: &mut Ui, icon: &str, label: &str) -> egui::Response {
    let tokens = t();
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::medium(13.0), tokens.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 36.0, 30.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, RADIUS, tokens.hover);
    }
    kit::icon_text(
        ui,
        pos2(rect.left() + 14.0, rect.center().y),
        icon,
        15.0,
        if resp.hovered() { tokens.text } else { tokens.dim },
    );
    ui.painter().galley(
        pos2(rect.left() + 26.0, rect.center().y - galley.size().y * 0.5),
        galley,
        if resp.hovered() { tokens.text } else { tokens.dim },
    );
    resp
}

/// Persistent live session dock pinned at the bottom of the main stage whenever a game is running.
pub fn now_playing_dock(app: &mut App, ui: &mut Ui, rect: Rect) {
    let Some((slug, title, elapsed)) = app
        .running
        .as_ref()
        .filter(|r| r.is_running())
        .map(|r| (r.slug.clone(), r.title.clone(), r.elapsed_secs()))
    else {
        return;
    };
    let tokens = t();
    let idx = app.games.iter().position(|g| g.slug() == slug);
    let art = idx.and_then(|i| app.game_cover(ui.ctx(), i));
    let platform = idx
        .map(|i| app.games[i].manifest.platform)
        .unwrap_or(crate::library::GamePlatform::Generic);

    // Subtle emerald glow top edge
    ui.painter().rect_filled(rect, 0, tokens.panel);
    ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.5, with_alpha(tokens.good, 0.70)));

    let inner = rect.shrink2(vec2(18.0, 9.0));
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center))
            .id_salt("now playing dock"),
    );

    // Clickable game thumb + live status
    let (info_rect, info_resp) = row.allocate_exact_size(vec2((inner.width() * 0.44).clamp(210.0, 380.0), 44.0), Sense::click());
    if info_resp.hovered() {
        row.painter().rect_filled(info_rect, RADIUS, with_alpha(tokens.hover, 0.6));
    }
    let thumb = Rect::from_min_size(pos2(info_rect.left() + 4.0, info_rect.center().y - 18.0), vec2(36.0, 36.0));
    paint_mini_art(&row, thumb, art.as_ref(), platform, true);

    let text_x = thumb.right() + 12.0;
    let text_room = (info_rect.right() - text_x - 8.0).max(60.0);
    let title_gal = elide(&row, &title, theme::semibold(13.5), tokens.text, text_room);
    row.painter().galley(pos2(text_x, info_rect.top() + 5.0), title_gal, tokens.text);

    // Pulsing emerald dot + clock
    let pulse = (0.55 + 0.45 * ((row.input(|i| i.time) * 3.0).sin() as f32)).clamp(0.2, 1.0);
    let dot_pos = pos2(text_x + 4.0, info_rect.bottom() - 11.0);
    row.painter().circle_filled(dot_pos, 5.5, with_alpha(tokens.good, 0.25 * pulse));
    row.painter().circle_filled(dot_pos, 3.2, tokens.good);

    let sub = format!("{}  ·  {}", app.doing_now(), format_clock(elapsed));
    let sub_gal = elide(&row, &sub, theme::mono(11.5), tokens.good, text_room - 14.0);
    row.painter().galley(pos2(text_x + 14.0, info_rect.bottom() - 17.5), sub_gal, tokens.good);

    if info_resp.clicked()
        && let Some(i) = idx
    {
        app.select_game(i);
    }

    // Right session action controls
    row.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if kit::danger_button(ui, icons::STOP, "Stop", vec2(96.0, 34.0), true).clicked() {
            app.stop_running();
        }
        if kit::button(ui, icons::TERMINAL, "Log").clicked() {
            app.show_log = true;
        }
        if let Some(i) = idx
            && kit::button(ui, icons::FLOPPY_DISK, "Quick Save").clicked()
        {
            app.create_snapshot(i, "Quick snapshot");
        }
        if kit::button(ui, icons::CAMERA, "Screenshot").clicked() {
            app.capture_screenshot(&slug);
        }
    });

    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
}

/// Floating Ctrl+K Quick Launcher & Command Palette.
pub fn command_palette(app: &mut App, ctx: &egui::Context) {
    if !app.palette_open {
        return;
    }
    let tokens = t();

    #[derive(Clone)]
    enum PaletteEntry {
        Game(usize),
        Action(&'static str, &'static str, &'static str),
    }

    let q = app.palette_query.trim().to_ascii_lowercase();
    let mut entries: Vec<PaletteEntry> = Vec::new();
    for (idx, g) in app.games.iter().enumerate() {
        if q.is_empty()
            || g.title().to_ascii_lowercase().contains(&q)
            || g.manifest.platform.label().to_ascii_lowercase().contains(&q)
        {
            entries.push(PaletteEntry::Game(idx));
        }
    }
    for (id, icon, label) in [
        ("home", icons::HOUSE, "Go to Home"),
        ("library", icons::SQUARES_FOUR, "Go to Library"),
        ("add-iso", icons::DISC, "Add raw ISO file…"),
        ("rescan", icons::REFRESH, "Rescan game library"),
        ("add", icons::FOLDER_PLUS, "Add game folder…"),
        ("settings", icons::GEAR, "Open Settings"),
    ] {
        if q.is_empty() || label.to_ascii_lowercase().contains(&q) {
            entries.push(PaletteEntry::Action(id, icon, label));
        }
    }

    if !entries.is_empty() {
        app.palette_cursor = app.palette_cursor.min(entries.len() - 1);
    } else {
        app.palette_cursor = 0;
    }

    let key_down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
    let key_up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp));
    let key_enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
    let key_shift_enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::Enter));

    if key_down && !entries.is_empty() {
        app.palette_cursor = (app.palette_cursor + 1) % entries.len();
    }
    if key_up && !entries.is_empty() {
        app.palette_cursor = if app.palette_cursor == 0 {
            entries.len() - 1
        } else {
            app.palette_cursor - 1
        };
    }

    let mut chosen_open: Option<PaletteEntry> = None;
    let mut chosen_play: Option<usize> = None;

    if (key_enter || key_shift_enter) && !entries.is_empty() {
        match &entries[app.palette_cursor] {
            PaletteEntry::Game(idx) if key_shift_enter => chosen_play = Some(*idx),
            other => chosen_open = Some(other.clone()),
        }
    }

    let modal = egui::Modal::new(egui::Id::unique("command palette")).show(ctx, |ui| {
        ui.set_width(540.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(icons::SEARCH).font(theme::icon(18.0)).color(tokens.accent));
            let edit = ui.add(
                egui::TextEdit::singleline(&mut app.palette_query)
                    .hint_text("Jump to a game or action…")
                    .font(theme::body(14.5))
                    .frame(egui::Frame::NONE)
                    .desired_width(ui.available_width() - 36.0),
            );
            if app.palette_just_opened {
                edit.request_focus();
                app.palette_just_opened = false;
            }
            if kit::icon_button(ui, icons::X, "Close (Esc)").clicked() {
                app.palette_open = false;
            }
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        if entries.is_empty() {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| {
                kit::dim(ui, "No matching games or commands.");
            });
            ui.add_space(16.0);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("palette scroll")
                .max_height(340.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (row_idx, entry) in entries.iter().enumerate() {
                        let active = row_idx == app.palette_cursor;
                        match entry {
                            PaletteEntry::Game(idx) => {
                                let idx = *idx;
                                let art = app.game_cover(ui.ctx(), idx);
                                let title = app.games[idx].title().to_owned();
                                let platform = app.games[idx].manifest.platform;
                                let is_demo = app.games[idx].demo;
                                let running = app.running_index() == Some(idx);

                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                                if resp.hovered() {
                                    app.palette_cursor = row_idx;
                                }
                                if active || resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        RADIUS + 1,
                                        if active { tokens.accent_soft } else { tokens.hover },
                                    );
                                }
                                let thumb = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 14.0), vec2(28.0, 28.0));
                                paint_mini_art(ui, thumb, art.as_ref(), platform, running);

                                let tx = thumb.right() + 12.0;
                                let play_w = 72.0;
                                let room = (rect.right() - tx - play_w - 16.0).max(60.0);
                                let ink = if active { tokens.accent_ink } else { tokens.text };
                                let t_gal = elide(ui, &title, theme::semibold(13.5), ink, room);
                                ui.painter().galley(pos2(tx, rect.top() + 6.0), t_gal, ink);
                                let p_gal = elide(ui, platform.label(), theme::body(11.0), platform_color(platform), room);
                                ui.painter().galley(pos2(tx, rect.top() + 24.0), p_gal, tokens.dim);

                                // Quick Play button on right
                                let play_r = Rect::from_center_size(pos2(rect.right() - 42.0, rect.center().y), vec2(66.0, 26.0));
                                let play_resp = ui.interact(
                                    play_r,
                                    ui.scope_id().with(("pal play", idx)),
                                    if is_demo { Sense::hover() } else { Sense::click() },
                                );
                                ui.painter().rect_filled(
                                    play_r,
                                    6,
                                    if is_demo {
                                        tokens.raised
                                    } else if play_resp.hovered() {
                                        mix(tokens.accent, Color32::WHITE, 0.12)
                                    } else {
                                        tokens.accent
                                    },
                                );
                                ui.painter().text(
                                    play_r.center(),
                                    Align2::CENTER_CENTER,
                                    if running { "Running" } else { "Play" },
                                    theme::semibold(11.5),
                                    if is_demo { tokens.dim } else { tokens.on_accent },
                                );
                                if play_resp.clicked() && !is_demo {
                                    chosen_play = Some(idx);
                                } else if resp.clicked() {
                                    chosen_open = Some(PaletteEntry::Game(idx));
                                }
                            }
                            PaletteEntry::Action(id, icon, label) => {
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                                if resp.hovered() {
                                    app.palette_cursor = row_idx;
                                }
                                if active || resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        RADIUS,
                                        if active { tokens.accent_soft } else { tokens.hover },
                                    );
                                }
                                let ink = if active { tokens.accent_ink } else { tokens.text };
                                kit::icon_text(ui, pos2(rect.left() + 20.0, rect.center().y), icon, 16.0, ink);
                                ui.painter().text(
                                    pos2(rect.left() + 40.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    *label,
                                    theme::medium(13.0),
                                    ink,
                                );
                                if resp.clicked() {
                                    chosen_open = Some(PaletteEntry::Action(id, icon, label));
                                }
                            }
                        }
                    }
                });
        }

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            kit::dim(ui, "↑↓ Navigate   ·   Enter Open   ·   Shift+Enter Launch   ·   Esc Close");
        });
    });

    if modal.should_close() {
        app.palette_open = false;
    }

    if let Some(idx) = chosen_play {
        app.palette_open = false;
        app.select_game(idx);
        app.launch_game(idx, LaunchMode::Play, ctx.clone());
    } else if let Some(entry) = chosen_open {
        app.palette_open = false;
        match entry {
            PaletteEntry::Game(idx) => app.select_game(idx),
            PaletteEntry::Action("home", ..) => {
                app.place = Place::Home;
                app.configure_open = false;
            }
            PaletteEntry::Action("library", ..) => {
                app.place = Place::Library;
                app.configure_open = false;
            }
            PaletteEntry::Action("add-iso", ..) => app.pick_iso_files(),
            PaletteEntry::Action("rescan", ..) => app.rescan(),
            PaletteEntry::Action("add", ..) => app.pick_extra_folder(),
            PaletteEntry::Action("settings", ..) => {
                app.place = Place::Settings;
                app.configure_open = false;
            }
            _ => {}
        }
    }
}

fn move_window(ui: &mut Ui, rect: Rect, id: &str) {
    let drag = ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag());
    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    if drag.double_clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

pub fn resize_edges(ui: &mut Ui, full: Rect) {
    if cfg!(target_os = "macos")
        || ui.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false))
    {
        return;
    }
    ui.painter().rect_stroke(full, 0, Stroke::new(1.0, t().border), StrokeKind::Inside);
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 14.0;
    let (l, r, top, b) = (full.left(), full.right(), full.top(), full.bottom());
    let edges = [
        (Rect::from_min_max(pos2(l + CORNER, top), pos2(r - CORNER, top + EDGE)), ResizeDirection::North, CursorIcon::ResizeNorth),
        (Rect::from_min_max(pos2(l + CORNER, b - EDGE), pos2(r - CORNER, b)), ResizeDirection::South, CursorIcon::ResizeSouth),
        (Rect::from_min_max(pos2(l, top + CORNER), pos2(l + EDGE, b - CORNER)), ResizeDirection::West, CursorIcon::ResizeWest),
        (Rect::from_min_max(pos2(r - EDGE, top + CORNER), pos2(r, b - CORNER)), ResizeDirection::East, CursorIcon::ResizeEast),
        (Rect::from_min_max(pos2(l, top), pos2(l + CORNER, top + EDGE)), ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (Rect::from_min_max(pos2(r - CORNER, top), pos2(r, top + EDGE)), ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (Rect::from_min_max(pos2(l, b - EDGE), pos2(l + CORNER, b)), ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (Rect::from_min_max(pos2(r - CORNER, b - EDGE), pos2(r, b)), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
    ];
    for (index, (rect, direction, cursor)) in edges.into_iter().enumerate() {
        let response = ui
            .interact(rect, ui.scope_id().with(("edge", index)), Sense::drag())
            .on_hover_cursor(cursor);
        if response.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

pub fn toasts(app: &mut App, ui: &mut Ui, area: Rect) {
    let now = ui.input(|i| i.time);
    app.toasts.retain(|toast| toast.until > now);
    let mut bottom = area.bottom() - 20.0;
    let tokens = t();
    for toast in app.toasts.iter().rev() {
        let (icon, color) = match toast.level {
            ToastLevel::Error => (icons::WARNING_CIRCLE, tokens.error),
            ToastLevel::Warning => (icons::WARNING, tokens.warning),
            ToastLevel::Info => (icons::CHECK_CIRCLE, tokens.good),
        };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, egui::Id::unique("toasts")));
        let galley = painter.layout(toast.text.clone(), theme::body(13.0), tokens.text, 440.0);
        let size = galley.size() + vec2(52.0, 22.0);
        let fade = ((toast.until - now) as f32 / 0.4).clamp(0.0, 1.0);
        let rect = Rect::from_min_size(pos2(area.right() - size.x - 22.0, bottom - size.y), size);
        painter.add(
            egui::Shadow {
                offset: [0, 6],
                blur: 20,
                spread: 0,
                color: Color32::from_black_alpha((110.0 * fade) as u8),
            }
            .as_shape(rect, PANEL_RADIUS),
        );
        painter.rect(
            rect,
            PANEL_RADIUS,
            tokens.raised.gamma_multiply(fade),
            Stroke::new(1.0, mix(tokens.border, color, 0.5).gamma_multiply(fade)),
            StrokeKind::Inside,
        );
        painter.text(
            pos2(rect.left() + 23.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            theme::icon_fill(17.5),
            color.gamma_multiply(fade),
        );
        painter.galley(rect.min + vec2(42.0, 11.0), galley, tokens.text);
        bottom = rect.top() - 8.0;
    }
    if !app.toasts.is_empty() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
}
