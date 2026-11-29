use crate::gui::theme::{M3Typography, MonetTheme};
use eframe::egui::{self, Margin};

pub fn m3_page_header<R>(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 4,
            right: 4,
            top: 6,
            bottom: 16,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(M3Typography::headline_large(title, theme.on_surface));
                    ui.add_space(2.0);
                    ui.label(M3Typography::body_medium(
                        subtitle,
                        theme.on_surface_variant,
                    ));
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    actions(ui)
                })
                .inner
            })
            .inner
        })
}
