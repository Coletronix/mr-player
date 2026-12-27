//! Shared UI controls matching Mr. Ripper's exact kit.
use crate::icons;
use crate::library::GamePlatform;
use crate::theme::{self, PANEL_RADIUS, RADIUS, mix, t};
use eframe::egui::{
    self, Align, Align2, Color32, Frame, Layout, Margin, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let tokens = t();
    Frame::new()
        .fill(tokens.panel)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(PANEL_RADIUS)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn heading(ui: &mut Ui, text: &str, size: f32, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(text).font(theme::semibold(size)));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

pub fn link(ui: &mut Ui, text: &str) -> Response {
    let tokens = t();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::medium(12.5), tokens.accent_ink);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(12.0, 8.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, RADIUS, tokens.hover);
    }
    ui.painter().galley(rect.min + vec2(6.0, 4.0), galley, tokens.accent_ink);
    response
}

pub fn button(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let tokens = t();
    let ink = if ui.is_enabled() { tokens.text } else { tokens.dim };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::medium(13.0), ink);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 44.0, theme::CONTROL + 2.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let hot = response.hovered() || response.has_focus();
    ui.painter().rect(
        rect,
        RADIUS,
        if hot { tokens.hover } else { tokens.raised },
        Stroke::new(1.0, if response.has_focus() { tokens.accent } else { tokens.field_border }),
        StrokeKind::Inside,
    );
    icon_text(ui, pos2(rect.left() + 19.0, rect.center().y), icon, 16.0, ink);
    ui.painter().galley(pos2(rect.left() + 32.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    response
}

pub fn elide(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(8.0));
    ui.painter().layout_job(job)
}

pub fn icon_text(ui: &Ui, pos: Pos2, icon: &str, size: f32, color: Color32) {
    ui.painter().text(pos, Align2::CENTER_CENTER, icon, theme::icon(size), color);
}

pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    icon_button_colored(ui, icon, tip, t().text)
}

pub fn icon_button_colored(ui: &mut Ui, icon: &str, tip: &str, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), tip));
    let color = if ui.is_enabled() { color } else { color.gamma_multiply(0.4) };
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            RADIUS,
            if response.is_pointer_button_down_on() {
                t().accent_soft
            } else {
                color.gamma_multiply(0.13)
            },
        );
    }
    icon_text(ui, rect.center(), icon, 16.0, color);
    response.on_hover_text(tip)
}

pub fn primary_button(ui: &mut Ui, icon: &str, label: &str, size: Vec2, enabled: bool) -> Response {
    colored_action_button(ui, icon, label, size, enabled, t().accent, t().on_accent)
}

pub fn danger_button(ui: &mut Ui, icon: &str, label: &str, size: Vec2, enabled: bool) -> Response {
    colored_action_button(ui, icon, label, size, enabled, t().error, Color32::WHITE)
}

fn colored_action_button(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    size: Vec2,
    enabled: bool,
    base: Color32,
    on_base: Color32,
) -> Response {
    let tokens = t();
    let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let (fill, ink) = if !enabled {
        (mix(tokens.panel, tokens.dim, 0.18), tokens.dim)
    } else if response.is_pointer_button_down_on() {
        (mix(base, Color32::BLACK, 0.18), on_base)
    } else if response.hovered() {
        (mix(base, Color32::WHITE, 0.10), on_base)
    } else {
        (base, on_base)
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            RADIUS + 2,
            Stroke::new(1.5, tokens.accent_ink),
            StrokeKind::Outside,
        );
    }
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::semibold(14.0), ink);
    let width = galley.size().x + 24.0;
    let left = rect.center().x - width * 0.5;
    ui.painter().text(pos2(left + 8.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon_fill(17.0), ink);
    ui.painter().galley(pos2(left + 24.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    response
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, note: &str) -> Response {
    let tokens = t();
    let width = ui.available_width();
    let text_width = (width - 48.0).max(40.0);
    let title = ui.painter().layout(label.to_owned(), theme::body(13.0), tokens.text, text_width);
    let note = (!note.is_empty()).then(|| ui.painter().layout(note.to_owned(), theme::body(11.5), tokens.dim, text_width));
    let height = title.size().y + note.as_ref().map_or(0.0, |n| n.size().y + 1.0) + 6.0;
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height.max(26.0)), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    let mut y = rect.top() + 3.0;
    let title_height = title.size().y;
    ui.painter().galley(pos2(rect.left(), y), title, tokens.text);
    y += title_height + 1.0;
    if let Some(note) = note {
        ui.painter().galley(pos2(rect.left(), y), note, tokens.dim);
    }
    let track = Rect::from_center_size(
        pos2(rect.right() - 17.0, rect.top() + 3.0 + title_height * 0.5),
        vec2(32.0, 18.0),
    );
    let shift = ui.ctx().animate_bool_responsive(response.id, *on);
    let off = mix(tokens.panel, tokens.dim, 0.35);
    ui.painter().rect_filled(track, 9.0, mix(off, tokens.accent, shift));
    if response.has_focus() {
        ui.painter().rect_stroke(track.expand(2.0), 11.0, Stroke::new(1.5, tokens.accent_ink), StrokeKind::Outside);
    }
    let knob = pos2(egui::lerp(track.left() + 9.0..=track.right() - 9.0, shift), track.center().y);
    ui.painter().circle_filled(knob, 6.6, Color32::WHITE);
    response
}

pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let tokens = t();
    let (rect, group_resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::CONTROL + 2.0), Sense::hover());
    ui.painter().rect(rect, RADIUS, tokens.field, Stroke::new(1.0, tokens.field_border), StrokeKind::Inside);
    let width = rect.width() / options.len().max(1) as f32;
    let mut changed = false;
    for (index, (option, label)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(rect.min + vec2(width * index as f32, 0.0), vec2(width, rect.height()));
        let response = ui.interact(cell, group_resp.id.with(("segment", index, *label)), Sense::click());
        let selected = *value == *option;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, *label));
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
        if selected {
            ui.painter().rect_filled(cell.shrink(3.0), RADIUS - 2, tokens.accent_soft);
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(cell.shrink(3.0), RADIUS - 2, tokens.hover);
        }
        let ink = if selected { tokens.accent_ink } else { tokens.text };
        let font = if selected { theme::medium(12.5) } else { theme::body(12.5) };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, font, ink);
    }
    changed
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(title).font(theme::semibold(12.0)).color(t().dim));
    ui.add_space(2.0);
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).size(11.5).color(t().dim)).wrap())
}

pub fn chip(ui: &mut Ui, text: &str, ink: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::medium(11.0), ink);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(12.0, 5.0), Sense::hover());
    ui.painter().rect_filled(rect, 4, mix(t().panel, ink, if t().dark { 0.18 } else { 0.12 }));
    ui.painter().galley(rect.min + vec2(6.0, 2.5), galley, ink);
    response
}

pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str, &str)]) -> bool {
    let before = *value;
    let current = options.iter().find(|(option, ..)| option == value).map_or("", |(_, label, _)| label);
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .height(420.0)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (option, label, note) in options {
                let mut job = egui::text::LayoutJob::default();
                job.append(label, 0.0, egui::TextFormat::simple(theme::body(13.0), t().text));
                if !note.is_empty() {
                    job.append(&format!("\n{note}"), 0.0, egui::TextFormat::simple(theme::body(11.0), t().dim));
                }
                ui.selectable_value(value, *option, job);
            }
        });
    before != *value
}

pub fn notice(ui: &mut Ui, icon: &str, color: Color32, text: &str) {
    Frame::new()
        .fill(mix(t().panel, color, if t().dark { 0.14 } else { 0.10 }))
        .corner_radius(RADIUS)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(egui::RichText::new(icon).font(theme::icon(16.0)).color(color));
                ui.add(egui::Label::new(egui::RichText::new(text).size(12.0)).wrap());
            });
        });
}

/// Paints a game's cover/icon or a styled disc badge when the game has no custom icon.
pub fn paint_game_art(
    ui: &Ui,
    rect: Rect,
    texture: Option<&egui::TextureHandle>,
    platform: GamePlatform,
    title: &str,
    running: bool,
) {
    let tokens = t();
    let painter = ui.painter();
    painter.rect(
        rect,
        PANEL_RADIUS,
        tokens.raised,
        Stroke::new(1.0, if running { tokens.good } else { tokens.border }),
        StrokeKind::Inside,
    );
    if let Some(tex) = texture {
        let pad = (rect.width() * 0.12).clamp(4.0, 14.0);
        let inner = rect.shrink(pad);
        egui::Image::new((tex.id(), inner.size()))
            .corner_radius(RADIUS)
            .paint_at(ui, inner);
    } else {
        // Disc-inspired emblem matching Mr. Ripper's visual aesthetic
        let center = rect.center();
        let r = rect.width().min(rect.height()) * 0.34;
        painter.circle_filled(center, r, mix(tokens.panel, tokens.accent, if tokens.dark { 0.22 } else { 0.14 }));
        painter.circle_stroke(center, r, Stroke::new(2.0, tokens.accent));
        let glyph = if platform.is_console() {
            icons::GAME_CONTROLLER
        } else {
            icons::DISC
        };
        painter.text(center, Align2::CENTER_CENTER, glyph, theme::icon(r * 1.15), tokens.accent_ink);
        if rect.width() >= 96.0 {
            let initials: String = title
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .collect::<String>()
                .to_ascii_uppercase();
            if !initials.is_empty() {
                painter.text(
                    pos2(rect.right() - 10.0, rect.bottom() - 8.0),
                    Align2::RIGHT_BOTTOM,
                    initials,
                    theme::semibold(11.0),
                    tokens.dim,
                );
            }
        }
    }
}

pub fn bytes(value: u64) -> String {
    let value = value as f64;
    match value {
        v if v >= 1e12 => format!("{:.2} TB", v / 1e12),
        v if v >= 1e9 => format!("{:.1} GB", v / 1e9),
        v if v >= 1e6 => format!("{:.0} MB", v / 1e6),
        v if v >= 1e3 => format!("{:.0} kB", v / 1e3),
        v => format!("{v:.0} B"),
    }
}

pub fn playtime(secs: u64) -> String {
    match secs {
        0 => "Never played".into(),
        1..=59 => "< 1 min".into(),
        60..=3599 => format!("{} min", secs / 60),
        _ => {
            let h = secs / 3600;
            let m = (secs % 3600) / 60;
            if m == 0 {
                format!("{h} h")
            } else {
                format!("{h} h {m:02} m")
            }
        }
    }
}
