//! Window chrome matching Mr. Ripper: sidebar, frameless top strip, resize edges, and toasts.
use crate::app::{App, Place, ToastLevel};
use crate::kit::elide;
use crate::theme::{self, mix, t};
use crate::{icons, kit};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, Layout, Rect, ResizeDirection, Role, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};

pub const SIDEBAR: f32 = 244.0;
pub const TOP: f32 = 40.0;

struct Item<'a> {
    icon: &'a str,
    title: &'a str,
    note: &'a str,
    selected: bool,
    running: bool,
    favorite: bool,
    badge: Option<usize>,
}

fn item(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, item: &Item<'_>) -> egui::Response {
    let tokens = t();
    let height = if item.note.is_empty() { 38.0 } else { 50.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, item.selected, item.title));
    let hot = response.hovered() || response.has_focus();
    if item.selected || hot {
        ui.painter().rect_filled(rect, 8, if item.selected { tokens.accent_soft } else { tokens.hover });
    }
    let ink = if item.selected { tokens.accent_ink } else { tokens.text };
    let spot = pos2(rect.left() + 23.0, rect.center().y);
    if item.running {
        ui.painter().circle_stroke(spot, 11.5, Stroke::new(2.2, tokens.good));
        kit::icon_text(ui, spot, icons::PLAY, 12.0, tokens.good);
    } else {
        kit::icon_text(ui, spot, item.icon, 19.0, ink);
    }
    let reserve = if item.favorite || item.badge.is_some() { 26.0 } else { 8.0 };
    let room = rect.width() - 48.0 - reserve;
    let title = elide(ui, item.title, theme::medium(13.5), ink, room);
    if item.note.is_empty() {
        ui.painter().galley(pos2(rect.left() + 44.0, rect.center().y - title.size().y * 0.5), title, ink);
    } else {
        ui.painter().galley(pos2(rect.left() + 44.0, rect.top() + 7.0), title, ink);
        let quiet = if item.running {
            tokens.good
        } else if item.selected {
            mix(ink, tokens.accent_soft, 0.3)
        } else {
            tokens.dim
        };
        let note = elide(ui, item.note, theme::body(11.5), quiet, room);
        ui.painter().galley(pos2(rect.left() + 44.0, rect.top() + 26.0), note, quiet);
    }
    if item.favorite {
        let star_pos = pos2(rect.right() - 16.0, rect.center().y);
        ui.painter().text(star_pos, Align2::CENTER_CENTER, icons::STAR, theme::icon_fill(13.0), tokens.warning);
    } else if let Some(count) = item.badge {
        let spot = pos2(rect.right() - 20.0, rect.center().y);
        ui.painter().circle_filled(spot, 10.0, tokens.accent);
        ui.painter().text(spot, Align2::CENTER_CENTER, count.to_string(), theme::semibold(11.5), tokens.on_accent);
    }
    response
}

fn label(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(egui::RichText::new(text).font(theme::semibold(11.5)).color(t().dim));
    });
    ui.add_space(2.0);
}

pub fn sidebar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let tokens = t();
    ui.painter().rect_filled(rect, 0, tokens.side);
    ui.painter().vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, tokens.border));
    move_window(ui, Rect::from_min_size(rect.min, vec2(rect.width(), 54.0)), "side top");

    // Brand badge — mirrors Mr. Ripper's disc badge with a play glyph inside!
    let left = rect.left() + if cfg!(target_os = "macos") { 84.0 } else { 18.0 };
    let badge = Rect::from_min_size(pos2(left, rect.top() + 15.0), vec2(26.0, 26.0));
    ui.painter().rect_filled(badge, 7, tokens.accent);
    ui.painter().circle_stroke(badge.center(), 8.4, Stroke::new(1.6, tokens.on_accent));
    ui.painter().text(
        pos2(badge.center().x + 1.0, badge.center().y),
        Align2::CENTER_CENTER,
        icons::PLAY,
        theme::icon_fill(10.5),
        tokens.on_accent,
    );
    ui.painter().text(
        pos2(badge.right() + 10.0, badge.center().y),
        Align2::LEFT_CENTER,
        "Mr. Player",
        theme::semibold(15.0),
        tokens.text,
    );

    let inner = Rect::from_min_max(rect.min + vec2(10.0, 52.0), rect.max - vec2(11.0, 10.0));
    let bottom = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 84.0), inner.max);
    let lists = Rect::from_min_max(inner.min, pos2(inner.right(), bottom.top() - 6.0));

    let mut ui_lists = ui.new_child(UiBuilder::new().max_rect(lists).id_salt("games list"));
    egui::ScrollArea::vertical()
        .id_salt("games scroll")
        .auto_shrink([false, false])
        .show(&mut ui_lists, |ui| game_list(app, ui));

    let mut ui = ui.new_child(UiBuilder::new().max_rect(bottom).id_salt("places"));
    ui.spacing_mut().item_spacing.y = 2.0;
    let lib = Item {
        icon: icons::STACK,
        title: "Library",
        note: "",
        selected: app.place == Place::Library,
        running: false,
        favorite: false,
        badge: (!app.games.is_empty()).then_some(app.games.len()),
    };
    if item(&mut ui, "library", &lib).clicked() {
        app.place = Place::Library;
    }
    let settings = Item {
        icon: icons::GEAR,
        title: "Settings",
        note: "",
        selected: app.place == Place::Settings,
        running: false,
        favorite: false,
        badge: None,
    };
    if item(&mut ui, "settings", &settings).clicked() {
        app.place = Place::Settings;
    }
}

fn game_list(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let running_slug = app.running.as_ref().filter(|r| r.is_running()).map(|r| r.slug.clone());

    let fav_indices: Vec<usize> = (0..app.games.len())
        .filter(|&i| app.settings.games.get(app.games[i].slug()).is_some_and(|m| m.favorite))
        .collect();
    let other_indices: Vec<usize> = (0..app.games.len())
        .filter(|i| !fav_indices.contains(i))
        .collect();

    if app.games.is_empty() {
        label(ui, "Games");
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            kit::dim(ui, if app.scanning().is_some() { "Looking for games…" } else { "No ripped games found yet" });
        });
    } else {
        if !fav_indices.is_empty() {
            label(ui, "Favorites");
            for idx in fav_indices {
                game_row(app, ui, idx, running_slug.as_deref(), true);
            }
        }
        if !other_indices.is_empty() {
            label(ui, if !app.games.is_empty() { "Games" } else { "All games" });
            for idx in other_indices {
                game_row(app, ui, idx, running_slug.as_deref(), false);
            }
        }
    }

    ui.add_space(8.0);
    let add = Item {
        icon: icons::FOLDER_PLUS,
        title: "Add game folder…",
        note: "",
        selected: false,
        running: false,
        favorite: false,
        badge: None,
    };
    if item(ui, "add folder", &add).clicked() {
        app.pick_extra_folder(ui.ctx());
    }
    let refresh = Item {
        icon: icons::REFRESH,
        title: "Rescan library",
        note: "",
        selected: false,
        running: false,
        favorite: false,
        badge: None,
    };
    if item(ui, "rescan", &refresh).clicked() {
        app.rescan(ui.ctx());
    }
}

fn game_row(app: &mut App, ui: &mut Ui, idx: usize, running_slug: Option<&str>, favorite: bool) {
    let game = &app.games[idx];
    let is_running = running_slug == Some(game.slug());
    let icon = if game.manifest.platform.is_console() {
        icons::GAME_CONTROLLER
    } else {
        icons::DISC
    };
    let note = if is_running {
        format!("{} now", app.running.as_ref().map_or("Playing", |r| r.doing()))
    } else {
        game.manifest.platform.label().to_owned()
    };
    let row = Item {
        icon,
        title: game.title(),
        note: &note,
        selected: app.place == Place::Game && app.selected == Some(idx),
        running: is_running,
        favorite,
        badge: None,
    };
    if item(ui, ("game", idx, game.slug()), &row).clicked() {
        app.select_game(idx);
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

pub fn top_strip(ui: &mut Ui, rect: Rect) {
    move_window(ui, rect, "top");
    if cfg!(target_os = "macos") {
        return;
    }
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(8.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center))
            .id_salt("window buttons"),
    );
    row.spacing_mut().item_spacing.x = 2.0;
    let mut button = |icon: &str, tip: &str, danger: bool, command: ViewportCommand| {
        let (rect, response) = row.allocate_exact_size(vec2(36.0, 28.0), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        let hot = response.hovered();
        if hot {
            row.painter().rect_filled(rect, 6, if danger { t().error } else { t().hover });
        }
        kit::icon_text(&row, rect.center(), icon, 14.0, if hot && danger { Color32::WHITE } else { t().dim });
        if response.clicked() {
            ctx.send_viewport_cmd(command);
        }
    };
    button(icons::X, "Close", true, ViewportCommand::Close);
    let (icon, tip) = if maximized { (icons::COPY, "Restore") } else { (icons::SQUARE, "Maximise") };
    button(icon, tip, false, ViewportCommand::Maximized(!maximized));
    button(icons::MINUS, "Minimise", false, ViewportCommand::Minimized(true));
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
    let mut bottom = area.bottom() - 108.0;
    let tokens = t();
    for toast in app.toasts.iter().rev() {
        let (icon, color) = match toast.level {
            ToastLevel::Error => (icons::WARNING_CIRCLE, tokens.error),
            ToastLevel::Warning => (icons::WARNING, tokens.warning),
            ToastLevel::Info => (icons::CHECK_CIRCLE, tokens.good),
        };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("toasts")));
        let galley = painter.layout(toast.text.clone(), theme::body(13.0), tokens.text, 460.0);
        let size = galley.size() + vec2(50.0, 20.0);
        let fade = ((toast.until - now) as f32 / 0.4).clamp(0.0, 1.0);
        let rect = Rect::from_min_size(pos2(area.center().x - size.x * 0.5, bottom - size.y), size);
        painter.add(
            egui::Shadow {
                offset: [0, 4],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha((90.0 * fade) as u8),
            }
            .as_shape(rect, 8),
        );
        painter.rect(
            rect,
            8,
            tokens.raised.gamma_multiply(fade),
            Stroke::new(1.0, mix(tokens.border, color, 0.5).gamma_multiply(fade)),
            StrokeKind::Inside,
        );
        painter.text(
            pos2(rect.left() + 22.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            theme::icon_fill(17.0),
            color.gamma_multiply(fade),
        );
        painter.galley(rect.min + vec2(40.0, 10.0), galley, tokens.text);
        bottom = rect.top() - 8.0;
    }
    if !app.toasts.is_empty() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    }
}
