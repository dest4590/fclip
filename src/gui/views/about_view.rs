use crate::gui::components::button::m3_outlined_button;
use crate::gui::components::button::m3_small_button_colored;
use crate::gui::components::card::m3_card;
use crate::gui::components::header::m3_page_header;
use crate::gui::components::logo::draw_fclip_logo;
use crate::gui::theme::{M3Typography, MonetTheme};
use crate::update::{check_for_updates, get_update_state, UpdateStatus};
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

            ui.add_space(12.0);

            m3_card(ui, theme, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(M3Typography::title_medium("Updates", theme.on_surface));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if m3_outlined_button(ui, theme, "Check").clicked() {
                                check_for_updates();
                            }
                        });
                    });
                    ui.add_space(6.0);

                    let st_opt = get_update_state().lock().ok().map(|g| (*g).clone());
                    if let Some(st) = st_opt {
                        match st {
                            UpdateStatus::Idle => {
                                ui.label(
                                    RichText::new("Up to date check runs on startup.")
                                        .size(12.5)
                                        .color(theme.on_surface_variant),
                                );
                            }
                            UpdateStatus::Checking => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Checking...")
                                            .size(12.5)
                                            .color(theme.primary),
                                    );
                                });
                            }
                            UpdateStatus::UpToDate => {
                                ui.label(
                                    RichText::new(format!(
                                        "Up to date (v{})",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .size(12.5)
                                    .color(theme.success),
                                );
                            }
                            UpdateStatus::Available { version, url } => {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{} available", version))
                                            .size(13.0)
                                            .strong()
                                            .color(theme.on_surface),
                                    );
                                    if m3_small_button_colored(
                                        ui,
                                        theme,
                                        "Open Release",
                                        theme.primary,
                                    )
                                    .clicked()
                                    {
                                        let _ = open::that(url);
                                    }
                                });
                            }
                            UpdateStatus::Error(err) => {
                                ui.label(RichText::new(err).size(12.0).color(theme.outline));
                            }
                        }
                    }
                });
            });
        });
}
