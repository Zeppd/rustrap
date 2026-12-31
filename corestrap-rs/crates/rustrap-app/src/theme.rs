use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

use crate::config::{AccentColor, ThemeMode};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: Color32,
    pub sidebar_bg: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub card_stroke: Color32,
    pub accent: Color32,
    pub primary: Color32,
    pub primary_hover: Color32,
    pub danger: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self::for_mode(true, AccentColor::RustOrange)
    }

    pub fn light() -> Self {
        Self::for_mode(false, AccentColor::RustOrange)
    }

    pub fn accent_swatch(accent: AccentColor, is_dark: bool) -> (Color32, Color32) {
        if is_dark {
            match accent {
                AccentColor::RustOrange => (
                    Color32::from_rgb(240, 90, 34),
                    Color32::from_rgb(252, 114, 62),
                ),
                AccentColor::OceanBlue => (
                    Color32::from_rgb(43, 149, 246),
                    Color32::from_rgb(76, 169, 255),
                ),
                AccentColor::Emerald => (
                    Color32::from_rgb(16, 185, 129),
                    Color32::from_rgb(52, 211, 153),
                ),
                AccentColor::Violet => (
                    Color32::from_rgb(139, 92, 246),
                    Color32::from_rgb(167, 139, 250),
                ),
                AccentColor::Rose => (
                    Color32::from_rgb(244, 63, 94),
                    Color32::from_rgb(251, 113, 133),
                ),
            }
        } else {
            match accent {
                AccentColor::RustOrange => (
                    Color32::from_rgb(214, 72, 20),
                    Color32::from_rgb(234, 88, 32),
                ),
                AccentColor::OceanBlue => (
                    Color32::from_rgb(15, 122, 229),
                    Color32::from_rgb(36, 138, 240),
                ),
                AccentColor::Emerald => (
                    Color32::from_rgb(5, 150, 105),
                    Color32::from_rgb(16, 168, 120),
                ),
                AccentColor::Violet => (
                    Color32::from_rgb(109, 40, 217),
                    Color32::from_rgb(124, 58, 237),
                ),
                AccentColor::Rose => (
                    Color32::from_rgb(225, 29, 72),
                    Color32::from_rgb(244, 63, 94),
                ),
            }
        }
    }

    pub fn for_mode(is_dark: bool, accent_color: AccentColor) -> Self {
        let (accent, accent_hover) = Self::accent_swatch(accent_color, is_dark);

        if is_dark {
            Self {
                is_dark: true,
                bg: Color32::from_rgb(22, 24, 29),
                sidebar_bg: Color32::from_rgb(28, 30, 36),
                card: Color32::from_rgb(33, 36, 43),
                card_hover: Color32::from_rgb(42, 46, 55),
                card_stroke: Color32::from_rgb(50, 54, 66),
                accent,
                primary: accent,
                primary_hover: accent_hover,
                danger: Color32::from_rgb(220, 68, 68),
                text: Color32::from_rgb(242, 244, 248),
                muted: Color32::from_rgb(156, 163, 175),
                ok: Color32::from_rgb(52, 211, 153),
                warn: Color32::from_rgb(251, 191, 36),
                err: Color32::from_rgb(248, 113, 113),
            }
        } else {
            Self {
                is_dark: false,
                bg: Color32::from_rgb(243, 245, 249),
                sidebar_bg: Color32::from_rgb(235, 238, 244),
                card: Color32::from_rgb(255, 255, 255),
                card_hover: Color32::from_rgb(247, 249, 252),
                card_stroke: Color32::from_rgb(218, 223, 231),
                accent,
                primary: accent,
                primary_hover: accent_hover,
                danger: Color32::from_rgb(200, 36, 36),
                text: Color32::from_rgb(24, 26, 31),
                muted: Color32::from_rgb(92, 100, 112),
                ok: Color32::from_rgb(5, 150, 105),
                warn: Color32::from_rgb(180, 83, 9),
                err: Color32::from_rgb(220, 38, 38),
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode, accent: AccentColor) -> Palette {
    let use_dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => !matches!(ctx.system_theme(), Some(egui::Theme::Light)),
    };

    let palette = Palette::for_mode(use_dark, accent);

    let mut visuals = if use_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.window_fill = palette.bg;
    visuals.panel_fill = palette.bg;
    visuals.override_text_color = Some(palette.text);
    visuals.hyperlink_color = palette.primary;
    visuals.selection.bg_fill = palette.primary;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.noninteractive.bg_fill = palette.card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.card_stroke);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.card_stroke);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.primary);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    ctx.set_style(style);

    palette
}
