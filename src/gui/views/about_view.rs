use crate::gui::components::button::m3_outlined_button;
use crate::gui::components::button::m3_small_button_colored;
use crate::gui::components::card::m3_card;
use crate::gui::components::header::m3_page_header;
use crate::gui::components::logo::draw_fclip_logo;
use crate::gui::theme::{M3Typography, MonetTheme};
use eframe::egui::{self, RichText, Vec2};

const REPO_URL: &str = "https://github.com/dest4590/fclip";

pub fn render_about(theme: &MonetTheme, ui: &mut egui::Ui) {
    m3_page_header(ui, theme, "About", "", |_| {});

    egui::ScrollArea::vertical()
        .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            m3_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), egui::Sense::hover());
                    draw_fclip_logo(
                        ui.painter(),
                        rect,
                        theme.surface_container_highest,
                        theme.on_surface,
                    );

                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("fclip")
                                .size(18.0)
                                .strong()
                                .color(theme.on_surface),
                        );
                        ui.label(
                            RichText::new(format!("v{} · GPL-3.0", env!("CARGO_PKG_VERSION")))
                                .size(12.5)
                                .color(theme.on_surface_variant),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if m3_outlined_button(ui, theme, "GitHub").clicked() {
                            let _ = open::that(REPO_URL);
                        }
                    });
                });
            });
        });
}
