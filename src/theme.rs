//! Launcher visual design system: atmospheric showcase surfaces with optional Mr. Ripper palette sync.
use crate::library::GamePlatform;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, vec2,
};
use std::cell::Cell;
use std::sync::Arc;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub side: Color32,
    pub base: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub field: Color32,
    pub field_border: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub muted: Color32,
    pub glass: Color32,
    pub glass_stroke: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_ink: Color32,
    pub on_accent: Color32,
    pub good: Color32,
    pub warning: Color32,
    pub error: Color32,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub tokens: Tokens,
}

const DARK: Tokens = Tokens {
    dark: true,
    side: rgb(0x0f1116),
    base: rgb(0x14171e),
    panel: rgb(0x1c202a),
    raised: rgb(0x242936),
    border: rgb(0x2e3444),
    border_subtle: rgb(0x222733),
    field: rgb(0x10131a),
    field_border: rgb(0x373e51),
    hover: rgb(0x2a3040),
    text: rgb(0xf1f3f8),
    dim: rgb(0x98a1b5),
    muted: rgb(0x6b7488),
    glass: Color32::from_rgba_premultiplied(10, 12, 18, 198),
    glass_stroke: Color32::from_rgba_premultiplied(255, 255, 255, 32),
    accent: rgb(0xf26a21),
    accent_soft: rgb(0x422519),
    accent_ink: rgb(0xffb48a),
    on_accent: rgb(0x1a0b04),
    good: rgb(0x45c882),
    warning: rgb(0xf2b544),
    error: rgb(0xf26468),
};

const LIGHT: Tokens = Tokens {
    dark: false,
    side: rgb(0xeaeef5),
    base: rgb(0xf4f6fa),
    panel: Color32::WHITE,
    raised: rgb(0xedf0f6),
    border: rgb(0xd7dce7),
    border_subtle: rgb(0xe5e9f2),
    field: Color32::WHITE,
    field_border: rgb(0xc2c9d8),
    hover: rgb(0xe2e6f0),
    text: rgb(0x161923),
    dim: rgb(0x5d6577),
    muted: rgb(0x8891a4),
    glass: Color32::from_rgba_premultiplied(18, 22, 32, 190),
    glass_stroke: Color32::from_rgba_premultiplied(255, 255, 255, 42),
    accent: rgb(0xd9520b),
    accent_soft: rgb(0xfde5d8),
    accent_ink: rgb(0x9a3703),
    on_accent: Color32::WHITE,
    good: rgb(0x14844a),
    warning: rgb(0xa86400),
    error: rgb(0xcf2f35),
};

pub const THEMES: &[Theme] = &[
    Theme { id: "dark", name: "Obsidian", tokens: DARK },
    Theme { id: "light", name: "Daylight", tokens: LIGHT },
    Theme {
        id: "midnight",
        name: "Midnight",
        tokens: Tokens {
            side: rgb(0x050508),
            base: rgb(0x090a10),
            panel: rgb(0x12131d),
            raised: rgb(0x1a1c29),
            border: rgb(0x282b3e),
            border_subtle: rgb(0x1d1f2e),
            field: rgb(0x06070b),
            field_border: rgb(0x363a52),
            hover: rgb(0x222536),
            accent: rgb(0x9a7dfa),
            accent_soft: rgb(0x2a2150),
            accent_ink: rgb(0xcbbcff),
            on_accent: rgb(0x0e0724),
            ..DARK
        },
    },
    Theme {
        id: "vinyl",
        name: "Vinyl",
        tokens: Tokens {
            side: rgb(0x14100d),
            base: rgb(0x1b1613),
            panel: rgb(0x251e19),
            raised: rgb(0x302721),
            border: rgb(0x43372d),
            border_subtle: rgb(0x322922),
            field: rgb(0x15110e),
            field_border: rgb(0x55473b),
            hover: rgb(0x392f28),
            text: rgb(0xf4ebe0),
            dim: rgb(0xb4a493),
            muted: rgb(0x827365),
            accent: rgb(0xdba63c),
            accent_soft: rgb(0x473615),
            accent_ink: rgb(0xf5d48f),
            on_accent: rgb(0x1f1604),
            good: rgb(0x9dc264),
            ..DARK
        },
    },
    Theme {
        id: "fjord",
        name: "Fjord",
        tokens: Tokens {
            side: rgb(0x0b1820),
            base: rgb(0x10212b),
            panel: rgb(0x172d38),
            raised: rgb(0x1f3947),
            border: rgb(0x2c4d5d),
            border_subtle: rgb(0x203b48),
            field: rgb(0x0d1c25),
            field_border: rgb(0x3e6272),
            hover: rgb(0x264454),
            text: rgb(0xe6f2f5),
            dim: rgb(0x95b2be),
            muted: rgb(0x648391),
            accent: rgb(0x35c2b3),
            accent_soft: rgb(0x164a46),
            accent_ink: rgb(0x9cebe1),
            on_accent: rgb(0x04211e),
            ..DARK
        },
    },
    Theme {
        id: "blossom",
        name: "Blossom",
        tokens: Tokens {
            side: rgb(0xf2e1e8),
            base: rgb(0xfaf2f5),
            panel: Color32::WHITE,
            raised: rgb(0xf6e8ee),
            border: rgb(0xe6d1da),
            border_subtle: rgb(0xefe0e7),
            field_border: rgb(0xd2bac5),
            hover: rgb(0xedd7e0),
            text: rgb(0x35222c),
            dim: rgb(0x765c69),
            muted: rgb(0x9c828f),
            accent: rgb(0xc23b78),
            accent_soft: rgb(0xf9dbe7),
            accent_ink: rgb(0x8a2453),
            ..LIGHT
        },
    },
];

pub const ACCENTS: &[(&str, u32)] = &[
    ("Orange", 0xf26a21),
    ("Amber", 0xdba63c),
    ("Green", 0x3fae6a),
    ("Teal", 0x2bb6a8),
    ("Blue", 0x4a8df0),
    ("Violet", 0x9a7dfa),
    ("Rose", 0xe0527f),
];

thread_local! { static CURRENT: Cell<Tokens> = const { Cell::new(DARK) }; }

pub fn t() -> Tokens {
    CURRENT.get()
}

pub fn mix(a: Color32, b: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * amount).round() as u8;
    Color32::from_rgba_premultiplied(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()), lerp(a.a(), b.a()))
}

pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn luminance(c: Color32) -> f32 {
    let linear = |v: u8| (f32::from(v) / 255.0).powf(2.2);
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

pub fn resolve(id: &str, accent: Option<u32>) -> Tokens {
    let mut tokens = THEMES.iter().find(|theme| theme.id == id).unwrap_or(&THEMES[0]).tokens;
    if let Some(accent) = accent {
        tokens.accent = rgb(accent);
        tokens.accent_soft = mix(tokens.panel, tokens.accent, if tokens.dark { 0.30 } else { 0.16 });
        tokens.accent_ink = mix(tokens.accent, if tokens.dark { Color32::WHITE } else { Color32::BLACK }, 0.42);
        tokens.on_accent = if luminance(tokens.accent) > 0.29 { rgb(0x101418) } else { Color32::WHITE };
    }
    tokens
}

/// Distinct platform color signature for badges, procedural box covers, and atmospheric hero tints.
pub fn platform_color(platform: GamePlatform) -> Color32 {
    match platform {
        GamePlatform::WindowsPc => rgb(0x4b8bf5),
        GamePlatform::DosPc => rgb(0xe89f38),
        GamePlatform::PlayStation => rgb(0x5b7cfa),
        GamePlatform::PlayStation2 => rgb(0x3b6ef0),
        GamePlatform::Psp => rgb(0x9b6ef3),
        GamePlatform::GameCube => rgb(0x7c5cff),
        GamePlatform::Wii => rgb(0x32b5e5),
        GamePlatform::Generic => t().accent,
    }
}

pub fn platform_short(platform: GamePlatform) -> &'static str {
    match platform {
        GamePlatform::WindowsPc => "PC",
        GamePlatform::DosPc => "DOS",
        GamePlatform::PlayStation => "PS1",
        GamePlatform::PlayStation2 => "PS2",
        GamePlatform::Psp => "PSP",
        GamePlatform::GameCube => "GC",
        GamePlatform::Wii => "WII",
        GamePlatform::Generic => "DISC",
    }
}

pub const RADIUS: u8 = 7;
pub const PANEL_RADIUS: u8 = 12;
pub const CONTROL: f32 = 32.0;

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, family("medium"))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, family("semibold"))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, family("bold"))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, family("icons"))
}
pub fn icon_fill(size: f32) -> FontId {
    FontId::new(size, family("icons-fill"))
}

pub fn install_fonts(ctx: &egui::Context) {
    const SANS: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Variable.ttf");
    const MONO: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
    const ICONS: &[u8] = include_bytes!("../assets/fonts/Phosphor.ttf");
    const ICONS_FILL: &[u8] = include_bytes!("../assets/fonts/Phosphor-Fill.ttf");
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_fallback = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    for (name, weight) in [
        ("regular", 400.0),
        ("medium", 500.0),
        ("semibold", 600.0),
        ("bold", 700.0),
    ] {
        let mut data = FontData::from_static(SANS);
        data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
        fonts.font_data.insert(name.into(), Arc::new(data));
        let mut list = vec![name.to_owned(), "icons".to_owned()];
        list.extend(fallback.iter().cloned());
        let target = if name == "regular" { FontFamily::Proportional } else { family(name) };
        fonts.families.insert(target, list);
    }
    fonts.font_data.insert("plex-mono".into(), Arc::new(FontData::from_static(MONO)));
    fonts.families.insert(
        FontFamily::Monospace,
        std::iter::once("plex-mono".to_owned()).chain(mono_fallback).collect(),
    );
    fonts.font_data.insert("icons".into(), Arc::new(FontData::from_static(ICONS)));
    fonts.font_data.insert("icons-fill".into(), Arc::new(FontData::from_static(ICONS_FILL)));
    fonts.families.insert(family("icons"), vec!["icons".into()]);
    fonts.families.insert(family("icons-fill"), vec!["icons-fill".into(), "icons".into()]);
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, tokens: Tokens) {
    CURRENT.set(tokens);
    ctx.set_theme(if tokens.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|style| {
        let t = tokens;
        style.text_styles = [
            (egui::TextStyle::Heading, semibold(17.0)),
            (egui::TextStyle::Body, body(13.0)),
            (egui::TextStyle::Button, body(13.0)),
            (egui::TextStyle::Small, body(11.5)),
            (egui::TextStyle::Monospace, mono(12.0)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = vec2(8.0, 6.0);
        s.button_padding = vec2(12.0, 6.0);
        s.interact_size.y = CONTROL;
        s.icon_width = 16.0;
        s.icon_width_inner = 9.0;
        s.combo_width = 130.0;
        s.menu_margin = Margin::same(6);
        let radius = CornerRadius::same(RADIUS);
        let v = &mut style.visuals;
        v.dark_mode = t.dark;
        v.override_text_color = None;
        v.weak_text_color = Some(t.dim);
        v.panel_fill = t.panel;
        v.window_fill = t.panel;
        v.window_stroke = Stroke::new(1.0, t.border);
        v.window_corner_radius = CornerRadius::same(PANEL_RADIUS + 2);
        v.menu_corner_radius = CornerRadius::same(PANEL_RADIUS);
        let shade = if t.dark { 130 } else { 42 };
        v.window_shadow = Shadow { offset: [0, 14], blur: 36, spread: 0, color: Color32::from_black_alpha(shade) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(shade) };
        v.extreme_bg_color = t.field;
        v.text_edit_bg_color = Some(t.field);
        v.faint_bg_color = mix(t.panel, t.raised, 0.5);
        v.hyperlink_color = t.accent_ink;
        v.warn_fg_color = t.warning;
        v.error_fg_color = t.error;
        v.selection.bg_fill = if t.dark { t.accent_soft } else { mix(t.accent_soft, t.accent, 0.12) };
        v.selection.stroke = Stroke::new(1.0, t.accent_ink);
        let set = |w: &mut egui::style::WidgetVisuals, fill: Color32, border: Color32, ink: Color32| {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, border);
            w.fg_stroke = Stroke::new(1.2, ink);
            w.corner_radius = radius;
            w.expansion = 0.0;
        };
        set(&mut v.widgets.noninteractive, t.panel, t.border, t.text);
        set(&mut v.widgets.inactive, if t.dark { t.raised } else { t.field }, t.field_border, t.text);
        set(&mut v.widgets.hovered, t.hover, mix(t.field_border, t.accent, 0.55), t.text);
        set(&mut v.widgets.active, t.accent_soft, t.accent, t.accent_ink);
        set(&mut v.widgets.open, t.hover, t.accent, t.text);
    });
}
