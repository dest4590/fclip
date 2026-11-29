use crate::gui::theme::{M3Shapes, MonetTheme};
use eframe::egui::{self, Response, RichText, Stroke, Vec2};

fn styled_button(
    ui: &mut egui::Ui,
    text: &str,
    font_size: f32,
    fg: egui::Color32,
    fill: egui::Color32,
    stroke: Option<Stroke>,
    size: Vec2,
) -> Response {
    let mut btn = egui::Button::new(RichText::new(text).size(font_size).strong().color(fg))
        .fill(fill)
        .corner_radius(M3Shapes::SMALL)
        .min_size(size);
    if let Some(s) = stroke {
        btn = btn.stroke(s);
    }
    ui.add(btn)
}

pub fn m3_filled_button(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) -> Response {
    m3_filled_button_sized(ui, theme, text, Vec2::new(120.0, 38.0))
}

pub fn m3_filled_button_sized(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    text: &str,
    size: Vec2,
) -> Response {
    styled_button(ui, text, 14.0, theme.on_primary, theme.primary, None, size)
}

pub fn m3_tonal_button(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) -> Response {
    m3_tonal_button_sized(ui, theme, text, Vec2::new(100.0, 36.0))
}

pub fn m3_tonal_button_sized(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    text: &str,
    size: Vec2,
) -> Response {
    styled_button(
        ui,
        text,
        13.0,
        theme.on_primary_container,
        theme.primary_container,
        None,
        size,
    )
}

pub fn m3_outlined_button(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) -> Response {
    styled_button(
        ui,
        text,
        13.0,
        theme.on_surface,
        egui::Color32::TRANSPARENT,
        Some(Stroke::new(1.0f32, theme.outline_variant)),
        Vec2::new(90.0, 34.0),
    )
}

pub fn m3_danger_button(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) -> Response {
    m3_danger_button_sized(ui, theme, text, Vec2::new(100.0, 36.0))
}

pub fn m3_danger_button_sized(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    text: &str,
    size: Vec2,
) -> Response {
    styled_button(ui, text, 13.0, theme.on_error, theme.error, None, size)
}

/// Small pill button for toolbars and rows (trimmer, library cards): quiet surface fill
/// that takes on the accent while hovered.
pub fn m3_small_button(ui: &mut egui::Ui, theme: &MonetTheme, text: &str) -> Response {
    m3_small_button_colored(ui, theme, text, theme.on_surface)
}

pub fn m3_small_button_colored(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    text: &str,
    color: egui::Color32,
) -> Response {
    use crate::gui::components::motion::{hover_t, lerp_color};
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let height = ui.spacing().interact_size.y.clamp(26.0, 30.0);
    let size = Vec2::new(galley.size().x + 24.0, height);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let h = if enabled { hover_t(ui, &resp) } else { 0.0 };
        let press = if resp.is_pointer_button_down_on() {
            1.0
        } else {
            0.0
        };
        let fill = lerp_color(
            theme.surface_container_highest,
            theme.primary_container,
            h * 0.45 + press * 0.3,
        );
        let border = lerp_color(theme.outline_variant, theme.primary, h);
        let p = ui.painter();
        p.rect_filled(rect, M3Shapes::FULL, fill);
        p.rect_stroke(
            rect,
            M3Shapes::FULL,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        let fg = if enabled {
            color
        } else {
            color.gamma_multiply(0.4)
        };
        p.galley(rect.center() - galley.size() / 2.0, galley, fg);
    }
    if ui.is_enabled() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Makes DragValues and text fields in `ui` match the pill buttons.
pub fn m3_field_style(ui: &mut egui::Ui, theme: &MonetTheme) {
    let v = &mut ui.style_mut().visuals;
    v.extreme_bg_color = theme.surface_container_highest;
    for (w, stroke) in [
        (&mut v.widgets.inactive, theme.outline_variant),
        (&mut v.widgets.hovered, theme.primary),
        (&mut v.widgets.active, theme.primary),
    ] {
        w.bg_fill = theme.surface_container_highest;
        w.weak_bg_fill = theme.surface_container_highest;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
        w.corner_radius = M3Shapes::FULL;
        w.fg_stroke = Stroke::new(1.0_f32, theme.on_surface);
        w.expansion = 0.0;
    }
    v.selection.stroke = Stroke::new(1.0_f32, theme.primary);
    ui.spacing_mut().button_padding = Vec2::new(10.0, 4.0);
}
