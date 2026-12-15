//! Light / dark workshop themes aligned with the Stitch design tokens.

use egui::{Color32, Rounding, Stroke, Style, Visuals};

/// Semantic colors shared by both themes.
#[derive(Clone, Copy, Debug)]
pub struct WorkshopPalette {
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub surface: Color32,
    pub surface_low: Color32,
    pub surface_container: Color32,
    pub surface_high: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub success: Color32,
    pub success_container: Color32,
    pub on_success_container: Color32,
    pub warning: Color32,
    pub warning_container: Color32,
    pub on_warning_container: Color32,
    pub danger: Color32,
    pub danger_container: Color32,
    pub on_danger: Color32,
}

impl WorkshopPalette {
    /// Dark garage theme (default).
    pub fn dark() -> Self {
        Self {
            primary: Color32::from_rgb(0xE0, 0x4F, 0x40),
            on_primary: Color32::from_rgb(0x14, 0x05, 0x04),
            primary_container: Color32::from_rgb(0x4A, 0x18, 0x13),
            on_primary_container: Color32::from_rgb(0xFF, 0xDA, 0xD5),
            surface: Color32::from_rgb(0x14, 0x15, 0x18),
            surface_low: Color32::from_rgb(0x1B, 0x1D, 0x21),
            surface_container: Color32::from_rgb(0x22, 0x25, 0x2A),
            surface_high: Color32::from_rgb(0x2A, 0x2E, 0x35),
            on_surface: Color32::from_rgb(0xF0, 0xF2, 0xF5),
            on_surface_variant: Color32::from_rgb(0xA2, 0xA9, 0xB4),
            outline: Color32::from_rgb(0x6E, 0x76, 0x82),
            outline_variant: Color32::from_rgb(0x32, 0x37, 0x40),
            success: Color32::from_rgb(0x34, 0xA8, 0x6C),
            success_container: Color32::from_rgb(0x13, 0x33, 0x22),
            on_success_container: Color32::from_rgb(0xA7, 0xE8, 0xC3),
            warning: Color32::from_rgb(0xE5, 0x9A, 0x28),
            warning_container: Color32::from_rgb(0x38, 0x25, 0x07),
            on_warning_container: Color32::from_rgb(0xFA, 0xD6, 0x9B),
            danger: Color32::from_rgb(0xF0, 0x44, 0x38),
            danger_container: Color32::from_rgb(0x44, 0x12, 0x0E),
            on_danger: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        }
    }

    /// Light workshop theme.
    pub fn light() -> Self {
        Self {
            primary: Color32::from_rgb(0xB0, 0x2E, 0x22),
            on_primary: Color32::WHITE,
            primary_container: Color32::from_rgb(0xFD, 0xEC, 0xEB),
            on_primary_container: Color32::from_rgb(0x7A, 0x19, 0x10),
            surface: Color32::from_rgb(0xF3, 0xF4, 0xF6),
            surface_low: Color32::WHITE,
            surface_container: Color32::from_rgb(0xEB, 0xED, 0xF0),
            surface_high: Color32::from_rgb(0xE2, 0xE5, 0xEA),
            on_surface: Color32::from_rgb(0x15, 0x17, 0x1A),
            on_surface_variant: Color32::from_rgb(0x4B, 0x52, 0x5C),
            outline: Color32::from_rgb(0x7A, 0x82, 0x8E),
            outline_variant: Color32::from_rgb(0xC5, 0xCB, 0xD4),
            success: Color32::from_rgb(0x1F, 0x7A, 0x4C),
            success_container: Color32::from_rgb(0xE3, 0xF5, 0xEC),
            on_success_container: Color32::from_rgb(0x11, 0x4D, 0x2E),
            warning: Color32::from_rgb(0x9A, 0x5B, 0x00),
            warning_container: Color32::from_rgb(0xFE, 0xF3, 0xDC),
            on_warning_container: Color32::from_rgb(0x66, 0x3C, 0x00),
            danger: Color32::from_rgb(0xB4, 0x23, 0x18),
            danger_container: Color32::from_rgb(0xFE, 0xE4, 0xE2),
            on_danger: Color32::WHITE,
        }
    }
}

/// Apply workshop visuals to egui style.
pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = if dark {
        WorkshopPalette::dark()
    } else {
        WorkshopPalette::light()
    };

    let mut style = Style::default();
    style.visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    let v = &mut style.visuals;
    v.window_fill = p.surface_low;
    v.panel_fill = p.surface;
    v.extreme_bg_color = p.surface_low;
    v.faint_bg_color = p.surface_container;
    v.code_bg_color = p.surface_high;
    v.override_text_color = Some(p.on_surface);

    v.widgets.noninteractive.bg_fill = p.surface_container;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.on_surface_variant);
    v.widgets.inactive.bg_fill = p.surface_high;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.on_surface);
    v.widgets.hovered.bg_fill = p.surface_high;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.on_surface);
    v.widgets.active.bg_fill = p.primary;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.on_primary);
    v.selection.bg_fill = p.primary_container;
    v.selection.stroke = Stroke::new(1.0_f32, p.primary);

    v.window_stroke = Stroke::new(1.0_f32, p.outline_variant);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.outline_variant);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.outline_variant);

    v.window_rounding = Rounding::same(8.0_f32);
    v.menu_rounding = Rounding::same(6.0_f32);
    v.widgets.noninteractive.rounding = Rounding::same(6.0_f32);
    v.widgets.inactive.rounding = Rounding::same(6.0_f32);
    v.widgets.hovered.rounding = Rounding::same(6.0_f32);
    v.widgets.active.rounding = Rounding::same(6.0_f32);

    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.hyperlink_color = p.primary;

    ctx.set_style(style);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("workshop_palette"), p));
}

/// Read the active palette (falls back to dark).
pub fn palette(ctx: &egui::Context) -> WorkshopPalette {
    ctx.data(|d| {
        d.get_temp(egui::Id::new("workshop_palette"))
            .unwrap_or_else(WorkshopPalette::dark)
    })
}
