//! The app's look: a dark, soft theme taken from the app icon. The
//! background is near-black with a faint violet tint (the hooded figure's
//! cloth), surfaces are plum-greys, and the one accent is the icon's
//! thread red, used for selection, focus and hover outlines. Rounded
//! corners and roomier spacing keep it soft rather than technical.
//!
//! `apply` installs it as the dark style and pins the app to dark mode,
//! so a light-mode OS doesn't swap in egui's stock light theme.

use eframe::egui::{
    self, style::Selection, Color32, FontFamily, FontId, Margin, Rounding, Shadow, Stroke,
    TextStyle, Vec2,
};

/// Window background: near-black, faintly violet.
pub const ABYSS: Color32 = Color32::from_rgb(0x11, 0x0E, 0x14);
/// Panels (menu bar, tabs, side panels).
pub const CLOTH: Color32 = Color32::from_rgb(0x19, 0x15, 0x1D);
/// Resting buttons, combo boxes, sliders.
pub const SURFACE: Color32 = Color32::from_rgb(0x26, 0x20, 0x2C);
/// Hovered controls.
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x32, 0x2A, 0x39);
/// Text-field and scroll backgrounds: darker than the panels.
pub const WELL: Color32 = Color32::from_rgb(0x0B, 0x09, 0x0D);
/// Hairlines and separators.
pub const SEAM: Color32 = Color32::from_rgb(0x3B, 0x33, 0x43);
/// Body text: warm off-white.
pub const BONE: Color32 = Color32::from_rgb(0xE9, 0xE1, 0xE7);
/// Secondary text.
pub const ASH: Color32 = Color32::from_rgb(0xA3, 0x96, 0xA6);
/// The icon's thread red: the accent.
pub const THREAD: Color32 = Color32::from_rgb(0xE0, 0x18, 0x28);
/// Brighter red for hover outlines and links, readable on `ABYSS`.
pub const THREAD_BRIGHT: Color32 = Color32::from_rgb(0xFF, 0x4A, 0x55);
/// Deep red fill for selected and pressed controls.
pub const THREAD_DEEP: Color32 = Color32::from_rgb(0x6E, 0x0D, 0x17);
/// Warnings: amber, distinct from the red accent.
pub const WARN: Color32 = Color32::from_rgb(0xE8, 0xA8, 0x4A);
/// Errors: a lighter red than the accent so it doesn't read as "selected".
pub const ERROR: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);

/// Installs the theme on `ctx`.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, style);
}

fn style(style: &mut egui::Style) {
    let v = &mut style.visuals;
    v.dark_mode = true;
    v.override_text_color = None;
    v.panel_fill = CLOTH;
    v.window_fill = CLOTH;
    v.window_stroke = Stroke::new(1.0_f32, SEAM);
    v.extreme_bg_color = WELL;
    v.faint_bg_color = Color32::from_rgb(0x1E, 0x19, 0x23);
    v.code_bg_color = WELL;
    v.hyperlink_color = THREAD_BRIGHT;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERROR;
    v.selection = Selection {
        bg_fill: THREAD_DEEP,
        stroke: Stroke::new(1.0_f32, BONE),
    };
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(8.0);
    v.window_shadow = Shadow {
        offset: Vec2::new(0.0, 8.0),
        blur: 28.0,
        spread: 0.0,
        color: Color32::from_black_alpha(150),
    };
    v.popup_shadow = Shadow {
        offset: Vec2::new(0.0, 4.0),
        blur: 14.0,
        spread: 0.0,
        color: Color32::from_black_alpha(130),
    };
    v.window_highlight_topmost = false;

    let r = Rounding::same(7.0);
    let w = &mut v.widgets;
    // Labels, separators, frames.
    w.noninteractive.bg_fill = CLOTH;
    w.noninteractive.weak_bg_fill = CLOTH;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, SEAM);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, BONE);
    w.noninteractive.rounding = r;
    // Resting controls.
    w.inactive.bg_fill = SURFACE;
    w.inactive.weak_bg_fill = SURFACE;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0_f32, BONE);
    w.inactive.rounding = r;
    // Hover: a thread-red outline, like a strand catching the light.
    w.hovered.bg_fill = SURFACE_HOVER;
    w.hovered.weak_bg_fill = SURFACE_HOVER;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, THREAD_BRIGHT);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    w.hovered.rounding = r;
    w.hovered.expansion = 1.0;
    // Pressed.
    w.active.bg_fill = THREAD_DEEP;
    w.active.weak_bg_fill = THREAD_DEEP;
    w.active.bg_stroke = Stroke::new(1.0_f32, THREAD);
    w.active.fg_stroke = Stroke::new(2.0_f32, Color32::WHITE);
    w.active.rounding = r;
    w.active.expansion = 1.0;
    // Open menus and combo boxes.
    w.open.bg_fill = SURFACE_HOVER;
    w.open.weak_bg_fill = SURFACE_HOVER;
    w.open.bg_stroke = Stroke::new(1.0_f32, THREAD);
    w.open.fg_stroke = Stroke::new(1.0_f32, BONE);
    w.open.rounding = r;

    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(8.0, 6.0);
    s.button_padding = Vec2::new(10.0, 5.0);
    s.window_margin = Margin::same(14.0);
    s.menu_margin = Margin::same(8.0);
    s.interact_size.y = 24.0;

    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(14.5, FontFamily::Proportional),
        ),
        (
            TextStyle::Heading,
            FontId::new(21.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.5, FontFamily::Monospace),
        ),
    ]
    .into();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance of an sRGB color.
    fn luminance(c: Color32) -> f64 {
        let ch = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// Body and secondary text must stay readable (WCAG AA, 4.5:1) on
    /// every background they're drawn on, so a palette tweak can't
    /// quietly make the app hard to read.
    #[test]
    fn text_meets_wcag_aa_on_every_background() {
        for bg in [ABYSS, CLOTH, SURFACE, SURFACE_HOVER, WELL, THREAD_DEEP] {
            assert!(contrast(BONE, bg) >= 4.5, "BONE on {bg:?}");
        }
        for bg in [ABYSS, CLOTH, SURFACE, WELL] {
            assert!(contrast(ASH, bg) >= 4.5, "ASH on {bg:?}");
        }
        for fg in [THREAD_BRIGHT, WARN, ERROR] {
            assert!(contrast(fg, CLOTH) >= 4.5, "{fg:?} on CLOTH");
        }
    }
}
