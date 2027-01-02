//! Custom-painted showcase UI kit: GPU gradients, box-art posters, cinematic heroes, and sleek controls.
use crate::icons;
use crate::library::GamePlatform;
use crate::theme::{self, PANEL_RADIUS, RADIUS, mix, platform_color, platform_short, t, with_alpha};
use eframe::egui::{
    self, Align, Align2, Color32, Frame, Layout, Margin, Mesh, Pos2, Rect, Response, Role, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, epaint::Vertex, pos2, vec2,
};

/// Loaded artwork texture alongside metadata used by poster & hero painters.
#[derive(Clone)]
pub struct ArtAsset {
    pub texture: egui::TextureHandle,
    pub is_icon: bool,
    pub accent: Option<Color32>,
}

/// Paints an axis-aligned 4-corner GPU gradient quad.
pub fn paint_gradient_rect(
    painter: &egui::Painter,
    rect: Rect,
    top_left: Color32,
    top_right: Color32,
    bottom_right: Color32,
    bottom_left: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    let uv = Pos2::ZERO;
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color: top_left });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color: top_right });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color: bottom_right });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color: bottom_left });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Paints a smooth vertical gradient between two colors.
pub fn paint_vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    paint_gradient_rect(painter, rect, top, top, bottom, bottom);
}

/// Paints a rounded rectangle with smooth bilinear 4-corner GPU gradient shading.
pub fn paint_rounded_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    tl: Color32,
    tr: Color32,
    br: Color32,
    bl: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    if r <= 0.5 {
        paint_gradient_rect(painter, rect, tl, tr, br, bl);
        return;
    }
    let bilerp = |p: Pos2| -> Color32 {
        let u = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        let v = ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        let top = mix(tl, tr, u);
        let bot = mix(bl, br, u);
        mix(top, bot, v)
    };

    const SEGMENTS: usize = 6;
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -std::f32::consts::FRAC_PI_2, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, std::f32::consts::FRAC_PI_2),
        (pos2(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI, std::f32::consts::PI * 1.5),
    ];

    let mut mesh = Mesh::default();
    let center = rect.center();
    mesh.vertices.push(Vertex { pos: center, uv: Pos2::ZERO, color: bilerp(center) });

    for (cc, a0, a1) in corners {
        for s in 0..=SEGMENTS {
            let t = s as f32 / SEGMENTS as f32;
            let ang = a0 + (a1 - a0) * t;
            let p = pos2(cc.x + ang.cos() * r, cc.y + ang.sin() * r);
            mesh.vertices.push(Vertex { pos: p, uv: Pos2::ZERO, color: bilerp(p) });
        }
    }

    let ring = (mesh.vertices.len() - 1) as u32;
    for i in 0..ring {
        let next = if i + 1 == ring { 1 } else { i + 2 };
        mesh.indices.extend_from_slice(&[0, i + 1, next]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints an image texture cropped cleanly to fill `rect` (`object-fit: cover`).
pub fn paint_image_cover(
    ui: &Ui,
    rect: Rect,
    tex: &egui::TextureHandle,
    radius: u8,
    tint: Color32,
) {
    let sz = tex.resolution_vec2();
    if sz.x <= 0.0 || sz.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let tex_aspect = sz.x / sz.y;
    let dst_aspect = rect.width() / rect.height();
    let uv = if tex_aspect > dst_aspect {
        let keep = dst_aspect / tex_aspect;
        let margin = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(margin, 0.0), pos2(1.0 - margin, 1.0))
    } else {
        let keep = tex_aspect / dst_aspect;
        let margin = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(0.0, margin), pos2(1.0, 1.0 - margin))
    };
    egui::Image::new((tex.id(), rect.size()))
        .uv(uv)
        .corner_radius(radius)
        .tint(tint)
        .paint_at(ui, rect);
}

/// Paints a vertical collector-grade box/poster cover for a game.
pub fn paint_poster_art(
    ui: &Ui,
    rect: Rect,
    art: Option<&ArtAsset>,
    platform: GamePlatform,
    title: &str,
    running: bool,
    hover_amount: f32,
) {
    let tokens = t();
    let painter = ui.painter();
    let plat_col = platform_color(platform);
    let seed_accent = art.and_then(|a| a.accent).unwrap_or(plat_col);
    let radius = PANEL_RADIUS as f32;

    if let Some(asset) = art.filter(|a| !a.is_icon) {
        paint_image_cover(ui, rect, &asset.texture, PANEL_RADIUS, Color32::WHITE);
        // Subtle bottom vignette for crisp overlays
        let vig = Rect::from_min_max(pos2(rect.left(), rect.top() + rect.height() * 0.58), rect.max);
        paint_vertical_gradient(
            painter,
            vig,
            Color32::TRANSPARENT,
            Color32::from_rgba_unmultiplied(8, 10, 15, 165),
        );
    } else {
        // Rich procedural collector's case (also wraps small square .ico game icons cleanly)
        let dark_base = if tokens.dark {
            mix(tokens.side, seed_accent, 0.16)
        } else {
            mix(Color32::from_rgb(24, 28, 40), seed_accent, 0.24)
        };
        let tl = mix(dark_base, seed_accent, 0.42);
        let tr = mix(dark_base, plat_col, 0.22);
        let br = mix(Color32::from_rgb(12, 14, 20), seed_accent, 0.14);
        let bl = mix(Color32::from_rgb(16, 19, 28), plat_col, 0.20);
        paint_rounded_gradient(painter, rect, radius, tl, tr, br, bl);

        // Subtle optical disc rings clipped cleanly to poster bounds
        let clipped = painter.with_clip_rect(rect);
        let disc_center = pos2(rect.right() - rect.width() * 0.16, rect.top() + rect.height() * 0.30);
        let r_outer = rect.width() * 0.54;
        clipped.circle_stroke(disc_center, r_outer, Stroke::new(1.2, with_alpha(Color32::WHITE, 0.08)));
        clipped.circle_stroke(disc_center, r_outer * 0.72, Stroke::new(1.0, with_alpha(Color32::WHITE, 0.06)));
        clipped.circle_stroke(disc_center, r_outer * 0.24, Stroke::new(1.5, with_alpha(seed_accent, 0.30)));

        // Jewel-case left spine accent inset cleanly inside corner radii
        let spine = Rect::from_min_max(
            pos2(rect.left() + 3.0, rect.top() + radius + 2.0),
            pos2(rect.left() + 6.0, rect.bottom() - radius - 2.0),
        );
        clipped.rect_filled(spine, 2, with_alpha(seed_accent, 0.72));

        if let Some(asset) = art {
            // Crisp square icon framed in a sleek glass tile
            let tile_s = (rect.width() * 0.44).clamp(44.0, 86.0);
            let tile = Rect::from_center_size(
                pos2(rect.center().x, rect.top() + rect.height() * 0.40),
                vec2(tile_s, tile_s),
            );
            clipped.rect(
                tile,
                12,
                Color32::from_rgba_unmultiplied(12, 14, 20, 145),
                Stroke::new(1.0, with_alpha(Color32::WHITE, 0.18)),
                StrokeKind::Inside,
            );
            let inner = tile.shrink(tile_s * 0.14);
            egui::Image::new((asset.texture.id(), inner.size()))
                .corner_radius(6)
                .paint_at(ui, inner);
        } else {
            // Emblem medallion in upper area
            let c = pos2(rect.center().x, rect.top() + rect.height() * 0.39);
            let mr = (rect.width() * 0.20).clamp(18.0, 34.0);
            clipped.circle_filled(c, mr, Color32::from_rgba_unmultiplied(12, 14, 20, 130));
            clipped.circle_stroke(c, mr, Stroke::new(1.5, with_alpha(seed_accent, 0.70)));
            let glyph = if platform.is_console() {
                icons::GAME_CONTROLLER
            } else {
                icons::DISC
            };
            clipped.text(c, Align2::CENTER_CENTER, glyph, theme::icon(mr * 1.1), Color32::from_rgb(240, 244, 252));
        }

        // Cover typography plate at bottom
        if rect.width() >= 92.0 {
            let pad = 12.0;
            let text_w = (rect.width() - pad * 2.0).max(40.0);
            let font_sz = (rect.width() * 0.088).clamp(12.0, 16.0);
            let galley = clipped.layout(
                title.to_owned(),
                theme::bold(font_sz),
                Color32::from_rgb(246, 248, 252),
                text_w,
            );
            let max_h = font_sz * 3.1;
            let draw_h = galley.size().y.min(max_h);
            let y = rect.bottom() - pad - draw_h;
            clipped.with_clip_rect(Rect::from_min_max(pos2(rect.left() + pad, y), pos2(rect.right() - pad, rect.bottom() - 8.0)))
                .galley(pos2(rect.left() + pad, y), galley, Color32::WHITE);
        }
    }

    // Crisp rim stroke (glows subtly on hover or emerald when running)
    let rim = if running {
        Stroke::new(2.0, tokens.good)
    } else if hover_amount > 0.01 {
        Stroke::new(1.5, mix(with_alpha(Color32::WHITE, 0.14), tokens.accent, hover_amount))
    } else {
        Stroke::new(1.0, if tokens.dark { with_alpha(Color32::WHITE, 0.09) } else { tokens.border })
    };
    painter.rect_stroke(rect, PANEL_RADIUS, rim, StrokeKind::Inside);
}

/// Paints a small square mini-cover tile for sidebar quick-jump, list view, and Now-Playing bar.
pub fn paint_mini_art(
    ui: &Ui,
    rect: Rect,
    art: Option<&ArtAsset>,
    platform: GamePlatform,
    running: bool,
) {
    let tokens = t();
    let plat_col = platform_color(platform);
    let seed = art.and_then(|a| a.accent).unwrap_or(plat_col);
    if let Some(asset) = art {
        paint_image_cover(ui, rect, &asset.texture, 6, Color32::WHITE);
    } else {
        paint_rounded_gradient(
            ui.painter(),
            rect,
            6.0,
            mix(Color32::from_rgb(22, 26, 36), seed, 0.55),
            mix(Color32::from_rgb(16, 18, 26), plat_col, 0.30),
            Color32::from_rgb(12, 14, 20),
            mix(Color32::from_rgb(18, 20, 28), seed, 0.25),
        );
        let glyph = if platform.is_console() {
            icons::GAME_CONTROLLER
        } else {
            icons::DISC
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            theme::icon((rect.width() * 0.52).clamp(11.0, 20.0)),
            Color32::from_rgb(242, 246, 255),
        );
    }
    let rim = if running {
        Stroke::new(1.5, tokens.good)
    } else {
        Stroke::new(1.0, with_alpha(Color32::WHITE, if tokens.dark { 0.12 } else { 0.18 }))
    };
    ui.painter().rect_stroke(rect, 6, rim, StrokeKind::Inside);
}

/// Paints a full-width atmospheric cinematic hero backdrop that fades seamlessly into `t().base`.
pub fn paint_hero_backdrop(
    ui: &Ui,
    rect: Rect,
    hero_tex: Option<&egui::TextureHandle>,
    accent_tint: Color32,
    platform: GamePlatform,
    radius: f32,
) {
    let tokens = t();
    let painter = ui.painter();
    let plat_col = platform_color(platform);

    if let Some(tex) = hero_tex {
        let tint = if tokens.dark {
            Color32::from_rgb(200, 205, 220)
        } else {
            Color32::from_rgb(225, 228, 238)
        };
        paint_image_cover(ui, rect, tex, radius as u8, tint);

        // Dark readability scrim across top-left and smooth fade to canvas at bottom
        let top_scrim = Color32::from_rgba_unmultiplied(10, 12, 18, if tokens.dark { 115 } else { 95 });
        let mid_scrim = Color32::from_rgba_unmultiplied(10, 12, 18, if tokens.dark { 165 } else { 130 });
        paint_gradient_rect(painter, rect, mid_scrim, top_scrim, top_scrim, mid_scrim);

        let fade_rect = Rect::from_min_max(pos2(rect.left(), rect.top() + rect.height() * 0.42), rect.max);
        paint_vertical_gradient(painter, fade_rect, Color32::TRANSPARENT, tokens.base);
    } else {
        let tl = mix(tokens.base, accent_tint, if tokens.dark { 0.34 } else { 0.22 });
        let tr = mix(tokens.base, plat_col, if tokens.dark { 0.20 } else { 0.14 });
        let br = tokens.base;
        let bl = mix(tokens.base, accent_tint, if tokens.dark { 0.08 } else { 0.04 });
        if radius > 0.5 {
            paint_rounded_gradient(painter, rect, radius, tl, tr, br, bl);
        } else {
            paint_gradient_rect(painter, rect, tl, tr, br, bl);
        }

        // Subtle atmospheric disc watermark on the right
        let clipped = painter.with_clip_rect(rect);
        let center = pos2(rect.right() - rect.height() * 0.45, rect.center().y - 10.0);
        let r = rect.height() * 0.62;
        let ring_col = if tokens.dark {
            with_alpha(accent_tint, 0.14)
        } else {
            with_alpha(accent_tint, 0.18)
        };
        clipped.circle_stroke(center, r, Stroke::new(1.5, ring_col));
        clipped.circle_stroke(center, r * 0.70, Stroke::new(1.0, with_alpha(plat_col, 0.10)));
        clipped.circle_stroke(center, r * 0.24, Stroke::new(2.0, with_alpha(accent_tint, 0.18)));
    }
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let tokens = t();
    Frame::new()
        .fill(tokens.panel)
        .stroke(Stroke::new(1.0, tokens.border))
        .corner_radius(PANEL_RADIUS)
        .inner_margin(Margin::symmetric(16, 14))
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

pub fn eyebrow(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(
        egui::RichText::new(text.to_ascii_uppercase())
            .font(theme::semibold(10.5))
            .color(color),
    );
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
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 44.0, theme::CONTROL), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let hot = response.hovered() || response.has_focus();
    ui.painter().rect(
        rect,
        RADIUS,
        if hot { tokens.hover } else { tokens.raised },
        Stroke::new(1.0, if response.has_focus() { tokens.accent } else { tokens.field_border }),
        StrokeKind::Inside,
    );
    icon_text(ui, pos2(rect.left() + 19.0, rect.center().y), icon, 15.5, ink);
    ui.painter().galley(pos2(rect.left() + 33.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    response
}

pub fn button_wide(ui: &mut Ui, icon: &str, label: &str) -> Response {
    let tokens = t();
    let ink = if ui.is_enabled() { tokens.text } else { tokens.dim };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::medium(13.0), ink);
    let width = ui.available_width().max(galley.size().x + 44.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, theme::CONTROL + 2.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let hot = response.hovered() || response.has_focus();
    ui.painter().rect(
        rect,
        RADIUS,
        if hot { tokens.hover } else { tokens.raised },
        Stroke::new(1.0, if response.has_focus() { tokens.accent } else { tokens.field_border }),
        StrokeKind::Inside,
    );
    let content_w = galley.size().x + 24.0;
    let left = rect.center().x - content_w * 0.5;
    icon_text(ui, pos2(left + 7.0, rect.center().y), icon, 15.5, ink);
    ui.painter().galley(pos2(left + 22.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    response
}

/// Elevated glass-style secondary button suited for floating over hero banners.
pub fn hero_button(ui: &mut Ui, icon: &str, label: &str, active_dot: bool) -> Response {
    let tokens = t();
    let ink = if tokens.dark { Color32::from_rgb(242, 244, 250) } else { tokens.text };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::medium(13.5), ink);
    let extra = if active_dot { 12.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 48.0 + extra, 42.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let hot = response.hovered() || response.has_focus();
    let bg = if tokens.dark {
        if hot {
            Color32::from_rgba_unmultiplied(46, 52, 68, 225)
        } else {
            Color32::from_rgba_unmultiplied(28, 33, 44, 200)
        }
    } else if hot {
        tokens.hover
    } else {
        mix(tokens.panel, tokens.raised, 0.45)
    };
    let border = if hot {
        mix(tokens.border, tokens.accent, 0.6)
    } else if tokens.dark {
        with_alpha(Color32::WHITE, 0.16)
    } else {
        tokens.field_border
    };
    ui.painter().rect(rect, RADIUS + 2, bg, Stroke::new(1.0, border), StrokeKind::Inside);
    icon_text(ui, pos2(rect.left() + 20.0, rect.center().y), icon, 16.5, ink);
    ui.painter().galley(pos2(rect.left() + 36.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    if active_dot {
        ui.painter().circle_filled(pos2(rect.right() - 14.0, rect.center().y), 3.8, tokens.accent);
    }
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
    icon_button_styled(ui, icon, tip, color, false)
}

pub fn icon_button_filled(ui: &mut Ui, icon: &str, tip: &str, color: Color32) -> Response {
    icon_button_styled(ui, icon, tip, color, true)
}

fn icon_button_styled(ui: &mut Ui, icon: &str, tip: &str, color: Color32, filled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), tip));
    let color = if ui.is_enabled() { color } else { color.gamma_multiply(0.4) };
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            RADIUS,
            if response.is_pointer_button_down_on() {
                t().accent_soft
            } else {
                color.gamma_multiply(0.14)
            },
        );
    }
    let font = if filled { theme::icon_fill(16.5) } else { theme::icon(16.5) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, font, color);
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
        (mix(base, Color32::WHITE, 0.11), on_base)
    } else {
        (base, on_base)
    };
    let radius = RADIUS + 2;
    if enabled && response.hovered() {
        ui.painter().add(
            egui::Shadow {
                offset: [0, 4],
                blur: 18,
                spread: 0,
                color: with_alpha(base, 0.38),
            }
            .as_shape(rect, radius),
        );
    }
    ui.painter().rect_filled(rect, radius, fill);
    if enabled {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, with_alpha(Color32::WHITE, 0.18)),
            StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2,
            Stroke::new(1.5, tokens.accent_ink),
            StrokeKind::Outside,
        );
    }
    let font_sz = if size.y >= 40.0 { 14.5 } else { 13.0 };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::semibold(font_sz), ink);
    let width = galley.size().x + 24.0;
    let left = rect.center().x - width * 0.5;
    ui.painter().text(
        pos2(left + 8.0, rect.center().y),
        Align2::CENTER_CENTER,
        icon,
        theme::icon_fill(font_sz + 2.5),
        ink,
    );
    ui.painter().galley(pos2(left + 24.0, rect.center().y - galley.size().y * 0.5), galley, ink);
    response
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, note: &str) -> Response {
    let tokens = t();
    let width = ui.available_width();
    let text_width = (width - 50.0).max(40.0);
    let title = ui.painter().layout(label.to_owned(), theme::body(13.0), tokens.text, text_width);
    let note = (!note.is_empty()).then(|| ui.painter().layout(note.to_owned(), theme::body(11.5), tokens.dim, text_width));
    let height = title.size().y + note.as_ref().map_or(0.0, |n| n.size().y + 2.0) + 6.0;
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height.max(28.0)), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    let mut y = rect.top() + 3.0;
    let title_height = title.size().y;
    ui.painter().galley(pos2(rect.left(), y), title, tokens.text);
    y += title_height + 2.0;
    if let Some(note) = note {
        ui.painter().galley(pos2(rect.left(), y), note, tokens.dim);
    }
    let track = Rect::from_center_size(
        pos2(rect.right() - 18.0, rect.top() + 3.0 + title_height * 0.5),
        vec2(34.0, 19.0),
    );
    let shift = ui.ctx().animate_bool_responsive(response.id, *on);
    let off = mix(tokens.panel, tokens.dim, 0.35);
    ui.painter().rect_filled(track, 9.5, mix(off, tokens.accent, shift));
    if response.has_focus() {
        ui.painter().rect_stroke(track.expand(2.0), 11.5, Stroke::new(1.5, tokens.accent_ink), StrokeKind::Outside);
    }
    let knob = pos2(egui::lerp(track.left() + 9.5..=track.right() - 9.5, shift), track.center().y);
    ui.painter().circle_filled(knob, 7.0, Color32::WHITE);
    response
}

pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let tokens = t();
    let (rect, group_resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::CONTROL), Sense::hover());
    ui.painter().rect(rect, RADIUS, tokens.field, Stroke::new(1.0, tokens.border), StrokeKind::Inside);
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
        let ink = if selected { tokens.accent_ink } else { tokens.dim };
        let font = if selected { theme::semibold(12.5) } else { theme::body(12.5) };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, font, ink);
    }
    changed
}

/// Modern underline tab strip for showcase views (Overview / Saves & Media / Disc & Files).
pub fn underline_tabs<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, tabs: &[(T, &str, &str)]) -> bool {
    let tokens = t();
    let mut changed = false;
    let start_pos = ui.cursor().min;
    let full_w = ui.available_width();
    let mut bottom_y = start_pos.y + 36.0;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for &(tab, icon, label) in tabs {
            let selected = *value == tab;
            let ink = if selected { tokens.text } else { tokens.dim };
            let galley = ui.painter().layout_no_wrap(
                label.to_owned(),
                if selected { theme::semibold(13.5) } else { theme::medium(13.5) },
                ink,
            );
            let w = galley.size().x + if icon.is_empty() { 20.0 } else { 40.0 };
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
            bottom_y = rect.bottom();
            if resp.clicked() && !selected {
                *value = tab;
                changed = true;
            }
            if !selected && resp.hovered() {
                ui.painter().rect_filled(rect.shrink2(vec2(0.0, 4.0)), RADIUS, with_alpha(tokens.hover, 0.7));
            }
            let text_x = if icon.is_empty() {
                rect.center().x - galley.size().x * 0.5
            } else {
                icon_text(
                    ui,
                    pos2(rect.left() + 14.0, rect.center().y - 1.0),
                    icon,
                    15.0,
                    if selected { tokens.accent } else { tokens.dim },
                );
                rect.left() + 28.0
            };
            ui.painter().galley(
                pos2(text_x, rect.center().y - galley.size().y * 0.5 - 1.0),
                galley,
                if resp.hovered() { tokens.text } else { ink },
            );
            if selected {
                let bar = Rect::from_min_max(pos2(rect.left() + 6.0, rect.bottom() - 2.5), pos2(rect.right() - 6.0, rect.bottom()));
                ui.painter().rect_filled(bar, 2, tokens.accent);
            }
        }
    });
    ui.painter().hline(start_pos.x..=start_pos.x + full_w, bottom_y, Stroke::new(1.0, tokens.border_subtle));
    changed
}

/// Interactive pill toggle (used for filter chips, preset chips, resolution presets).
pub fn pill_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let tokens = t();
    let ink = if selected { tokens.accent_ink } else { tokens.text };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        if selected { theme::semibold(12.0) } else { theme::body(12.0) },
        ink,
    );
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 30.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, label));
    ui.painter().rect(
        rect,
        99,
        if selected {
            tokens.accent_soft
        } else if resp.hovered() {
            tokens.hover
        } else {
            tokens.raised
        },
        Stroke::new(1.0, if selected { tokens.accent } else { tokens.border }),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.center().x - galley.size().x * 0.5, rect.center().y - galley.size().y * 0.5),
        galley,
        ink,
    );
    resp
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(title.to_ascii_uppercase())
            .font(theme::semibold(10.5))
            .color(t().dim),
    );
    ui.add_space(3.0);
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(t().dim)).wrap())
}

pub fn chip(ui: &mut Ui, text: &str, ink: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::semibold(11.0), ink);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(14.0, 6.0), Sense::hover());
    ui.painter().rect(
        rect,
        99,
        mix(t().panel, ink, if t().dark { 0.20 } else { 0.13 }),
        Stroke::new(1.0, with_alpha(ink, if t().dark { 0.30 } else { 0.24 })),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + vec2(7.0, 3.0), galley, ink);
    response
}

/// Paints a frosted dark pill badge directly at `pos` (ideal for top corners of poster art).
pub fn paint_glass_badge(painter: &egui::Painter, pos: Pos2, text: &str, dot: Option<Color32>) -> Rect {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::semibold(10.5), Color32::from_rgb(244, 246, 252));
    let dot_w = if dot.is_some() { 11.0 } else { 0.0 };
    let size = vec2(galley.size().x + 14.0 + dot_w, galley.size().y + 7.0);
    let rect = Rect::from_min_size(pos, size);
    painter.rect(
        rect,
        99,
        t().glass,
        Stroke::new(1.0, t().glass_stroke),
        StrokeKind::Inside,
    );
    if let Some(c) = dot {
        painter.circle_filled(pos2(rect.left() + 9.5, rect.center().y), 3.3, c);
    }
    painter.galley(
        pos2(rect.left() + 7.0 + dot_w, rect.center().y - galley.size().y * 0.5),
        galley,
        Color32::WHITE,
    );
    rect
}

pub fn paint_platform_badge(painter: &egui::Painter, pos: Pos2, platform: GamePlatform) -> Rect {
    paint_glass_badge(painter, pos, platform_short(platform), Some(platform_color(platform)))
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
        .stroke(Stroke::new(1.0, with_alpha(color, 0.30)))
        .corner_radius(RADIUS + 1)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(egui::RichText::new(icon).font(theme::icon(16.0)).color(color));
                ui.add(egui::Label::new(egui::RichText::new(text).size(12.0)).wrap());
            });
        });
}

/// The size of a game, which is 0 until it has been added up.
pub fn disc_size(value: u64) -> String {
    if value == 0 { "…".into() } else { bytes(value) }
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
        0 => "Unplayed".into(),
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

pub fn format_clock(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}
