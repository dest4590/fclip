use crate::gui::components::button::{
    m3_danger_button_sized, m3_filled_button_sized, m3_tonal_button_sized,
};
use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::components::motion::{ease_out, hover_t, lerp_color, live_pill, pulse, MEDIUM};
use crate::gui::state::NavigationTab;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::ipc;
use eframe::egui::{self, Align2, Color32, FontId, Margin, Rect, RichText, Stroke, Vec2};

/// Sidebar width while collapsed to icons.
pub const RAIL_COLLAPSED_WIDTH: f32 = 76.0;
/// Narrower than this, the sidebar draws only icons.
const COMPACT_BELOW: f32 = 180.0;

/// Draws the sidebar into whatever width it is given; below `COMPACT_BELOW` it shows only
/// icons. Returns true when the collapse/expand button was clicked.
#[allow(clippy::too_many_arguments)]
pub fn render_nav_rail(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    active_tab: &mut NavigationTab,
    _replay_hotkey_str: &str,
    is_recording: bool,
    is_installed: bool,
    waiting_for_game: bool,
    clip_count: usize,
    storage_used_gb: f32,
    storage_limit_gb: u32,
    _game_counts: &[(String, usize)],
    _selected_game_filter: &mut Option<String>,
    _collapsed: bool,
    mut on_command: impl FnMut(ipc::Command),
    mut on_navigate: impl FnMut(NavigationTab),
) -> bool {
    let compact = ui.available_width() < COMPACT_BELOW;
    let toggled = false;
    egui::Frame::NONE
        .fill(theme.surface_container_low)
        .inner_margin(if compact {
            Margin::symmetric(0, 14)
        } else {
            Margin::symmetric(10, 14)
        })
        .show(ui, |ui| {
            if !compact {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .fill(theme.surface_container)
                        .corner_radius(M3Shapes::FULL)
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                                status_dot(ui, theme, dot_rect.center(), is_recording);
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("FCLIP")
                                        .size(15.0)
                                        .strong()
                                        .color(theme.on_surface)
                                        .extra_letter_spacing(1.0),
                                );
                            });
                        });
                });
            }

            ui.add_space(14.0);

            let tabs = [
                (NavigationTab::Home, IconKind::Home, "Home", None),
                (
                    NavigationTab::Library,
                    IconKind::Library,
                    "Clips",
                    Some(clip_count),
                ),
                (NavigationTab::Sessions, IconKind::Video, "Sessions", None),
                (NavigationTab::Favorites, IconKind::Star, "Favorites", None),
                (NavigationTab::Settings, IconKind::Gear, "Settings", None),
                (NavigationTab::About, IconKind::Info, "About", None),
            ];

            // The selection pill is painted into a reserved slot behind the rows so it can
            // slide smoothly to the selected tab instead of jumping.
            let indicator_slot = ui.painter().add(egui::Shape::Noop);
            let mut selected_rect: Option<Rect> = None;

            for (tab, icon, label, badge_count) in tabs {
                let is_selected = *active_tab == tab;
                let row_width = if compact {
                    48.0
                } else {
                    ui.available_width() - 4.0
                };

                let (rect, resp) = if compact {
                    ui.vertical_centered(|ui| {
                        ui.allocate_exact_size(Vec2::new(row_width, 40.0), egui::Sense::click())
                    })
                    .inner
                } else {
                    ui.allocate_exact_size(Vec2::new(row_width, 40.0), egui::Sense::click())
                };
                let resp = if compact {
                    resp.on_hover_text(label)
                } else {
                    resp
                };
                let hover = hover_t(ui, &resp);
                let sel = ease_out(ui.ctx().animate_bool_with_time(
                    resp.id.with("sel"),
                    is_selected,
                    MEDIUM,
                ));

                if is_selected {
                    selected_rect = Some(rect);
                }
                if hover > 0.0 && !is_selected {
                    ui.painter().rect_filled(
                        rect,
                        M3Shapes::FULL,
                        theme.surface_container_high.gamma_multiply(hover),
                    );
                }

                let fg = lerp_color(
                    lerp_color(theme.on_surface_variant, theme.on_surface, hover),
                    theme.on_primary_container,
                    sel,
                );
                let icon_color = lerp_color(
                    lerp_color(theme.outline, theme.on_surface_variant, hover),
                    theme.primary,
                    sel,
                );

                if compact {
                    draw_vector_icon(ui.painter(), rect.center(), 16.0, icon, icon_color);
                    if let Some(count) = badge_count.filter(|c| *c > 0) {
                        let text = if count > 99 {
                            "99+".to_string()
                        } else {
                            count.to_string()
                        };
                        let galley = ui.painter().layout_no_wrap(
                            text,
                            FontId::proportional(9.0),
                            theme.on_primary,
                        );
                        let badge = Rect::from_center_size(
                            egui::pos2(rect.center().x + 11.0, rect.top() + 9.0),
                            Vec2::new((galley.size().x + 8.0).max(15.0), 14.0),
                        );
                        ui.painter()
                            .rect_filled(badge, egui::CornerRadius::same(7), theme.primary);
                        ui.painter().galley(
                            badge.center() - galley.size() / 2.0,
                            galley,
                            theme.on_primary,
                        );
                    }
                    if resp.clicked() {
                        *active_tab = tab;
                        on_navigate(tab);
                    }
                    ui.add_space(4.0);
                    continue;
                }

                draw_vector_icon(
                    ui.painter(),
                    egui::pos2(rect.left() + 20.0, rect.center().y),
                    16.0,
                    icon,
                    icon_color,
                );
                let label_galley =
                    ui.painter()
                        .layout_no_wrap(label.to_string(), FontId::proportional(14.0), fg);
                ui.painter().galley(
                    egui::pos2(
                        rect.left() + 40.0,
                        rect.center().y - label_galley.size().y / 2.0,
                    ),
                    label_galley,
                    fg,
                );
                if let Some(count) = badge_count.filter(|c| *c > 0) {
                    let text = if count > 99 {
                        "99+".to_string()
                    } else {
                        count.to_string()
                    };
                    let galley = ui.painter().layout_no_wrap(
                        text,
                        FontId::proportional(11.0),
                        theme.on_primary_container,
                    );
                    let badge = Rect::from_center_size(
                        egui::pos2(rect.right() - 16.0, rect.center().y),
                        Vec2::new((galley.size().x + 10.0).max(20.0), 18.0),
                    );
                    ui.painter()
                        .rect_filled(badge, M3Shapes::FULL, theme.primary_container);
                    ui.painter().galley(
                        badge.center() - galley.size() / 2.0,
                        galley,
                        theme.on_primary_container,
                    );
                }

                if resp.clicked() {
                    *active_tab = tab;
                    on_navigate(tab);
                }
                ui.add_space(4.0);
            }

            if let Some(rect) = selected_rect {
                ui.painter().set(
                    indicator_slot,
                    egui::Shape::rect_filled(rect, M3Shapes::FULL, theme.primary_container),
                );
            }

            if compact {
                render_compact_controls(
                    ui,
                    theme,
                    is_recording,
                    is_installed,
                    waiting_for_game,
                    storage_used_gb,
                    storage_limit_gb,
                    &mut on_command,
                );
            }
        });
    toggled
}

fn status_dot(ui: &egui::Ui, theme: &MonetTheme, center: egui::Pos2, is_recording: bool) {
    let color = if is_recording {
        theme.success
    } else {
        theme.primary
    };
    if is_recording {
        let k = pulse(ui, 1.6);
        ui.painter()
            .circle_filled(center, 4.0 + 3.0 * k, color.gamma_multiply(0.3 * (1.0 - k)));
    }
    ui.painter().circle_filled(center, 4.0, color);
}

fn status_text(is_recording: bool, is_installed: bool, waiting_for_game: bool) -> &'static str {
    if !cfg!(windows) && !is_installed {
        "Missing gpu-screen-recorder"
    } else if waiting_for_game {
        "WAITING FOR GAME"
    } else if is_recording {
        "BUFFER LIVE"
    } else {
        "STANDBY"
    }
}

/// Round icon button for the collapsed sidebar.
fn round_icon_button(
    ui: &mut egui::Ui,
    icon: Option<IconKind>,
    fill: Color32,
    fg: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::click());
    let hover = hover_t(ui, &resp);
    ui.painter()
        .circle_filled(rect.center(), 20.0, lerp_color(fill, fg, 0.12 * hover));
    match icon {
        Some(icon) => draw_vector_icon(ui.painter(), rect.center(), 16.0, icon, fg),
        // Stop: a filled square.
        None => {
            ui.painter().rect_filled(
                Rect::from_center_size(rect.center(), Vec2::splat(11.0)),
                egui::CornerRadius::same(2),
                fg,
            );
        }
    }
    resp
}

/// Start/stop and save buttons at the bottom of the collapsed sidebar.
#[allow(clippy::too_many_arguments)]
fn render_compact_controls(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    is_recording: bool,
    is_installed: bool,
    waiting_for_game: bool,
    storage_used_gb: f32,
    storage_limit_gb: u32,
    on_command: &mut impl FnMut(ipc::Command),
) {
    let deck =
        (if is_recording { 128.0 } else { 60.0 }) + if storage_limit_gb > 0 { 44.0 } else { 0.0 };
    let flex_space = ui.available_height() - deck - 14.0;
    if flex_space > 0.0 {
        ui.add_space(flex_space);
    }
    ui.vertical_centered(|ui| {
        if is_recording {
            let (dot_rect, dot_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), egui::Sense::hover());
            status_dot(ui, theme, dot_rect.center(), true);
            dot_resp.on_hover_text(status_text(is_recording, is_installed, waiting_for_game));
            ui.add_space(8.0);
        }
        if storage_limit_gb > 0 {
            draw_storage_ring(ui, theme, storage_used_gb, storage_limit_gb);
            ui.add_space(8.0);
        }
        if !cfg!(windows) && !is_installed {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
            draw_vector_icon(
                ui.painter(),
                rect.center(),
                18.0,
                IconKind::Warning,
                theme.error,
            );
            resp.on_hover_text("Missing gpu-screen-recorder");
        } else if waiting_for_game {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
            draw_vector_icon(
                ui.painter(),
                rect.center(),
                18.0,
                IconKind::Gamepad,
                theme.outline,
            );
            resp.on_hover_text("WAITING FOR GAME");
        } else if !is_recording {
            if round_icon_button(ui, Some(IconKind::Play), theme.primary, theme.on_primary)
                .on_hover_text("Start Engine")
                .clicked()
            {
                on_command(ipc::Command::StartReplay);
            }
        } else {
            if round_icon_button(ui, None, theme.error, theme.on_error)
                .on_hover_text("Stop Engine")
                .clicked()
            {
                on_command(ipc::Command::Stop);
            }
            ui.add_space(8.0);
            if round_icon_button(
                ui,
                Some(IconKind::Save),
                theme.primary_container,
                theme.on_primary_container,
            )
            .on_hover_text("Save Replay")
            .clicked()
            {
                on_command(ipc::Command::SaveReplay);
            }
        }
    });
    ui.add_space(14.0);
}

fn draw_storage_ring(ui: &mut egui::Ui, theme: &MonetTheme, used_gb: f32, limit_gb: u32) {
    let used_gb = used_gb.max(0.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(46.0), egui::Sense::hover());
    let ratio = (used_gb / limit_gb as f32).clamp(0.0, 1.0);
    let radius = 19.0_f32;
    let stroke_width = 3.0_f32;
    let center = rect.center();

    ui.painter().circle_stroke(
        center,
        radius,
        Stroke::new(stroke_width, theme.surface_container_highest),
    );

    if ratio > 0.0 {
        let fg_color = if ratio >= 0.9 {
            theme.error
        } else {
            theme.primary
        };
        if ratio >= 1.0 {
            ui.painter()
                .circle_stroke(center, radius, Stroke::new(stroke_width, fg_color));
        } else {
            let start = -std::f32::consts::FRAC_PI_2;
            let sweep = ratio * std::f32::consts::TAU;
            let steps = (32.0 * ratio).ceil().max(2.0) as usize;
            let points: Vec<egui::Pos2> = (0..=steps)
                .map(|i| {
                    let angle = start + sweep * (i as f32 / steps as f32);
                    egui::pos2(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    )
                })
                .collect();
            ui.painter().add(egui::Shape::line(
                points,
                Stroke::new(stroke_width, fg_color),
            ));
        }
    }

    let used_rounded = used_gb.round() as u64;
    let label = format!("{used_rounded}/{limit_gb}");
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.5),
        theme.on_surface_variant,
    );

    resp.on_hover_text(format!("Storage: {used_rounded} / {limit_gb} GB"));
}
