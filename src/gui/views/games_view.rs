//! Settings > Games: what to record (desktop or only games), games added by hand with
//! their own clip folder and recording profile, and (in its own sub-tab) automatic clips.

use eframe::egui::{self, Margin, RichText, Stroke};
use std::time::Duration;

use crate::config::{Config, GameEntry};
use crate::gui::components::button::m3_tonal_button;
use crate::gui::components::button::{m3_small_button, m3_small_button_colored};
use crate::gui::components::card::m3_section_card;
use crate::gui::components::dropdown::{m3_dropdown, m3_dropdown_sized};
use crate::gui::components::icon::{m3_vector_icon, IconKind};
use crate::gui::components::input::m3_setting_row;
use crate::gui::components::motion::{m3_switch, m3_switch_labeled};
use crate::gui::components::number_field::{
    m3_number_field, m3_number_field_u32, m3_text_field, NumberOpts,
};
use crate::gui::components::segmented::segmented;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::hardware::game_detector::{running_apps, RunningApp};

use crate::ipc::StatusResponse;

pub fn render_games_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    status: Option<&StatusResponse>,
) {
    // Sub-tab: 0 = your games and what to record, 1 = automatic clips.
    let id = egui::Id::NULL.with("fclip_games_subtab");
    let mut tab: u8 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let options = [(0u8, "Games"), (1u8, "Auto clips")];
    segmented(ui, theme, "games_subtab", &mut tab, &options, 130.0);
    ui.data_mut(|d| d.insert_temp(id, tab));
    ui.add_space(14.0);

    if tab == 0 {
        render_capture_mode(ui, theme, config, status);
        ui.add_space(14.0);
        render_game_list(ui, theme, config);
    }
}

fn note(ui: &mut egui::Ui, theme: &MonetTheme, icon: IconKind, color: egui::Color32, text: &str) {
    egui::Frame::NONE
        .fill(color.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.4)))
        .corner_radius(M3Shapes::SMALL)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                m3_vector_icon(ui, icon, 15.0, color);
                ui.label(RichText::new(text).size(12.5).color(theme.on_surface));
            });
        });
}

fn render_capture_mode(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    status: Option<&StatusResponse>,
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Video),
        "What to record",
        None,
        |ui| {
            let options = [
                ("desktop".to_string(), "Desktop"),
                ("game".to_string(), "Games only"),
            ];
            segmented(
                ui,
                theme,
                "capture_mode",
                &mut config.capture_mode,
                &options,
                130.0,
            );
            ui.add_space(8.0);
            m3_switch_labeled(
                ui,
                theme,
                &mut config.auto_record_sessions,
                "Auto-record full sessions",
            );
            ui.add_space(8.0);

            let (icon, color, line) = match status {
                Some(s) if s.waiting_for_game => (
                    IconKind::Timer,
                    theme.outline,
                    "Waiting for a game. The buffer is off.".to_string(),
                ),
                Some(s) => match &s.game {
                    Some(g) => (
                        IconKind::Gamepad,
                        theme.success,
                        format!("{} {}", "Game detected:", g),
                    ),
                    None => (
                        IconKind::Info,
                        theme.primary,
                        "No game detected right now.".to_string(),
                    ),
                },
                None => (
                    IconKind::Warning,
                    theme.outline,
                    "The fclip service is not running.".to_string(),
                ),
            };
            note(ui, theme, icon, color, &line);
        },
    );
}

/// Running-state of each game in the list, refreshed every few seconds (it scans /proc).
fn running_flags(ui: &egui::Ui, games: &[GameEntry]) -> Vec<bool> {
    let id = egui::Id::NULL.with("fclip_games_running");
    let now = ui.input(|i| i.time);
    let cached: Option<(f64, Vec<String>, Vec<bool>)> = ui.data(|d| d.get_temp(id));
    let keys: Vec<String> = games.iter().map(|g| g.detect_word().to_string()).collect();
    if let Some((at, k, flags)) = cached {
        if now - at < 3.0 && k == keys {
            ui.ctx().request_repaint_after(Duration::from_secs(3));
            return flags;
        }
    }
    let flags: Vec<bool> = games
        .iter()
        .map(crate::hardware::game_detector::is_running)
        .collect();
    ui.data_mut(|d| d.insert_temp(id, (now, keys, flags.clone())));
    ui.ctx().request_repaint_after(Duration::from_secs(3));
    flags
}

fn render_game_list(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Gamepad),
        "Your games",
        None,
        |ui| {
            m3_switch_labeled(
                ui,
                theme,
                &mut config.auto_game_profiles,
                "Use each game's own settings automatically",
            );
            ui.add_space(10.0);

            let running = running_flags(ui, &config.games);
            let mut remove = None;

            if config.games.is_empty() {
                ui.label(
                    RichText::new("No games added yet. Open the game, then pick it below.")
                        .size(12.5)
                        .color(theme.outline),
                );
            } else {
                egui::Grid::new("games_grid")
                    .num_columns(6)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for h in ["Name", "FPS", "Resolution", "Bitrate", "", ""] {
                            ui.label(
                                RichText::new(h)
                                    .size(11.5)
                                    .strong()
                                    .color(theme.on_surface_variant),
                            );
                        }
                        ui.end_row();
                        for (i, game) in config.games.iter_mut().enumerate() {
                            let name = m3_text_field(ui, theme, &mut game.name, "Game name", 240.0);
                            if !game.matcher.trim().is_empty() {
                                name.on_hover_text(format!("{} {}", "Found by:", game.matcher));
                            }

                            ui.add_enabled_ui(config.auto_game_profiles, |ui| {
                                let fps_opts = NumberOpts {
                                    suffix: " FPS",
                                    speed: 0.5,
                                    width: 90.0,
                                    zero_text: Some("Default"),
                                    ..Default::default()
                                };
                                m3_number_field_u32(
                                    ui,
                                    theme,
                                    ("game_fps", i),
                                    &mut game.fps,
                                    0..=500,
                                    fps_opts,
                                );
                            });

                            ui.add_enabled_ui(config.auto_game_profiles, |ui| {
                                let res_label = if game.resolution.is_empty() {
                                    "Default".to_string()
                                } else {
                                    game.resolution.clone()
                                };
                                m3_dropdown_sized(
                                    ui,
                                    theme,
                                    ("game_res", i),
                                    res_label,
                                    120.0,
                                    28.0,
                                    |ui| {
                                        ui.selectable_value(
                                            &mut game.resolution,
                                            String::new(),
                                            "Default",
                                        );
                                        for res in [
                                            "3840x2160",
                                            "2560x1440",
                                            "1920x1080",
                                            "1600x900",
                                            "1280x720",
                                        ] {
                                            ui.selectable_value(
                                                &mut game.resolution,
                                                res.to_string(),
                                                res,
                                            );
                                        }
                                    },
                                );
                            });

                            ui.add_enabled_ui(config.auto_game_profiles, |ui| {
                                let mut mbps = game.bitrate_kbps as f64 / 1000.0;
                                let rate_opts = NumberOpts {
                                    suffix: " Mbps",
                                    speed: 0.1,
                                    width: 100.0,
                                    zero_text: Some("Default"),
                                    ..Default::default()
                                };
                                if m3_number_field(
                                    ui,
                                    theme,
                                    ("game_mbps", i),
                                    &mut mbps,
                                    0.0..=250.0,
                                    rate_opts,
                                ) {
                                    game.bitrate_kbps = (mbps * 1000.0).round() as u32;
                                }
                            });

                            let (color, label) = match (
                                game.detect_word().is_empty(),
                                running.get(i).copied().unwrap_or(false),
                            ) {
                                (true, _) => (theme.outline, "No name"),
                                (false, true) => (theme.success, "Running"),
                                (false, false) => (theme.outline, "Not running"),
                            };
                            ui.label(RichText::new(label).size(11.5).color(color));
                            if m3_small_button_colored(ui, theme, "Remove", theme.error).clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
            }
            if let Some(i) = remove {
                config.games.remove(i);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if let Some(pick) = pick_running_app(ui, theme, &config.games) {
                    let entry = match pick {
                        Some(app) => GameEntry {
                            name: app.name,
                            matcher: app.matcher,
                            ..Default::default()
                        },
                        None => GameEntry::default(),
                    };
                    config.games.push(entry);
                }
            });
        },
    );
}

/// Menu of programs running right now (anything drawing with the GPU): open the game,
/// pick it here. `Some(None)` = add a row to type a name.
fn pick_running_app(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    games: &[GameEntry],
) -> Option<Option<RunningApp>> {
    let known = |a: &RunningApp| games.iter().any(|g| g.name.eq_ignore_ascii_case(&a.name));
    let mut picked = None;
    m3_dropdown(
        ui,
        theme,
        "pick_running_game",
        format!("+  {}", "Add game"),
        260.0,
        |ui| {
            // Only while the menu is open, and again every 3 seconds.
            let id = egui::Id::NULL.with("running_apps_list");
            let now = ui.input(|i| i.time);
            let cached: Option<(f64, Vec<RunningApp>)> = ui.data(|d| d.get_temp(id));
            let apps = match cached {
                Some((at, apps)) if now - at < 3.0 => apps,
                _ => {
                    let apps = running_apps();
                    ui.data_mut(|d| d.insert_temp(id, (now, apps.clone())));
                    apps
                }
            };
            ui.label(
                RichText::new("Open right now")
                    .size(11.0)
                    .strong()
                    .color(theme.on_surface_variant),
            );
            if apps.is_empty() {
                ui.label(
                    RichText::new("Nothing is running. Open the game, then come back here.")
                        .size(12.0)
                        .color(theme.outline),
                );
            }
            for app in &apps {
                let label = if known(app) {
                    format!("{}  ({})", app.name, "added")
                } else {
                    app.name.clone()
                };
                if ui
                    .add_enabled(!known(app), egui::Button::selectable(false, label))
                    .clicked()
                {
                    picked = Some(Some(app.clone()));
                }
            }
            ui.separator();
            if ui
                .selectable_label(
                    false,
                    RichText::new("Type a name instead").color(theme.primary),
                )
                .clicked()
            {
                picked = Some(None);
            }
        },
    );
    picked
}
