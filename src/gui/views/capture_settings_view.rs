//! Settings cards added in 2.1: quality presets, replay buffer storage, audio tracks,
//! storage limit, hotkey backend and sharing privacy.

use eframe::egui::{self, Margin, RichText, Stroke};

use crate::config::{estimated_buffer_mb, total_ram_mb, Config};
use crate::gui::components::button::{m3_small_button, m3_small_button_colored};
use crate::gui::components::card::m3_section_card;
use crate::gui::components::chip::m3_chip;
use crate::gui::components::dropdown::m3_dropdown;
use crate::gui::components::icon::{m3_vector_icon, IconKind};
use crate::gui::components::input::m3_setting_row;
use crate::gui::components::motion::m3_switch;
use crate::gui::components::number_field::{m3_number_field, m3_number_field_u32, NumberOpts};
use crate::gui::components::segmented::segmented;
use crate::gui::file_pick;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::hardware::monitor::MonitorDevice;

/// (id, label, quality, kbps, fps)
const PRESETS: &[(&str, &str, &str, u32, u32)] = &[
    ("light", "Light", "low", 8000, 30),
    ("balanced", "Balanced", "medium", 15000, 60),
    ("high", "High", "high", 25000, 60),
    ("ultra", "Ultra", "ultra", 50000, 60),
];

pub fn current_preset(config: &Config) -> &'static str {
    PRESETS
        .iter()
        .find(|p| p.2 == config.quality && p.3 == config.bitrate_kbps && p.4 == config.fps)
        .map(|p| p.0)
        .unwrap_or("custom")
}

pub fn apply_preset(config: &mut Config, id: &str) {
    if let Some(p) = PRESETS.iter().find(|p| p.0 == id) {
        config.quality = p.2.into();
        config.bitrate_kbps = p.3;
        config.fps = p.4;
    }
}

pub fn preset_picker(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config, id: &str) {
    let mut chosen = current_preset(config).to_string();
    let options: Vec<(String, &str)> = PRESETS
        .iter()
        .map(|p| (p.0.to_string(), p.1))
        .chain(std::iter::once(("custom".to_string(), "Custom")))
        .collect();
    if segmented(ui, theme, id, &mut chosen, &options, 86.0).is_some() {
        if chosen == "custom" {
            if current_preset(config) != "custom" {
                config.bitrate_kbps = config.bitrate_kbps.saturating_add(1);
            }
        } else {
            apply_preset(config, &chosen);
        }
    }
}

fn capture_resolution(config: &Config, monitors: &[MonitorDevice]) -> (u32, u32) {
    let parse = |s: &str| {
        let (w, h) = s.split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    };
    if config.resolution != "Native" {
        if let Some(r) = parse(&config.resolution) {
            return r;
        }
    }
    monitors
        .iter()
        .find(|m| m.name == config.monitor)
        .or_else(|| monitors.first())
        .and_then(|m| parse(&m.resolution))
        .unwrap_or((1920, 1080))
}

pub fn render_quality_and_buffer(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    monitors: &[MonitorDevice],
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Bolt),
        "Quick Quality",
        None,
        |ui| {
            preset_picker(ui, theme, config, "settings_preset");
            if current_preset(config) == "custom" {
                ui.add_space(14.0);
                let res_options = ["Native", "1280x720", "1920x1080", "2560x1440", "3840x2160"];
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Resolution")
                            .size(13.5)
                            .color(theme.on_surface),
                    );
                    ui.add_space(12.0);
                    let current_res = config.resolution.clone();
                    crate::gui::components::dropdown::m3_dropdown_sized(
                        ui,
                        theme,
                        "custom_res",
                        current_res,
                        140.0,
                        36.0,
                        |ui| {
                            for r in res_options {
                                if ui
                                    .add(egui::Button::selectable(config.resolution == r, r))
                                    .clicked()
                                {
                                    config.resolution = r.to_string();
                                    ui.close();
                                }
                            }
                        },
                    );
                });
                ui.add_space(6.0);
                crate::gui::components::input::m3_fps_slider_input(ui, theme, &mut config.fps);
                ui.add_space(6.0);
                crate::gui::components::input::m3_bitrate_slider_input(
                    ui,
                    theme,
                    &mut config.bitrate_kbps,
                    config.replay_seconds,
                    None,
                );
            }
            ui.add_space(14.0);

            let (w, h) = capture_resolution(config, monitors);
            let mb = estimated_buffer_mb(config, w, h);
            let ram = total_ram_mb();
            let is_ram = config.replay_storage == "ram";
            let heavy = is_ram && ram > 0.0 && mb > ram * 0.25;
            let (color, icon) = if heavy {
                (theme.error, IconKind::Warning)
            } else {
                (theme.primary, IconKind::Info)
            };
            let where_ = if is_ram { "of RAM" } else { "of disk space" };
            let size = if mb >= 1024.0 {
                format!("{:.1} GB", mb / 1024.0)
            } else {
                format!("{:.0} MB", mb)
            };
            let mut text = format!(
                "{} {} {} ({}x{}, {} fps, {} s)",
                "Replay buffer uses at most", size, where_, w, h, config.fps, config.replay_seconds
            );
            if heavy {
                text.push_str(&format!(
                    " — {} {:.0}%. {}",
                    "that is",
                    mb / ram * 100.0,
                    "Consider Disk storage or a shorter buffer."
                ));
            }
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
        },
    );
}

/// Cached `gpu-screen-recorder --list-application-audio` output.
fn app_audio_list(ui: &egui::Ui, refresh: bool) -> Vec<String> {
    if cfg!(windows) {
        return Vec::new();
    }
    let id = egui::Id::NULL.with("fclip_app_audio_list");
    if !refresh {
        if let Some(list) = ui.data(|d| d.get_temp::<Vec<String>>(id)) {
            return list;
        }
    }
    let list: Vec<String> = std::process::Command::new("gpu-screen-recorder")
        .arg("--list-application-audio")
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty() && !l.contains("[fclip]"))
                .collect()
        })
        .unwrap_or_default();
    ui.data_mut(|d| d.insert_temp(id, list.clone()));
    list
}

pub fn render_audio_tracks(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    if cfg!(windows) {
        return;
    }
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Audio),
        "Audio Tracks & Apps",
        None,
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Separate tracks",
                "Save desktop audio and mic as separate tracks.",
                |ui| {
                    m3_switch(ui, theme, &mut config.separate_audio_tracks);
                },
            );
            ui.separator();

            let mut refresh = false;
            m3_setting_row(
                ui,
                theme,
                "Record only these apps",
                "Empty = all desktop audio.",
                |ui| {
                    if m3_small_button(ui, theme, "Refresh").clicked() {
                        refresh = true;
                    }
                },
            );
            let apps = app_audio_list(ui, refresh);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                // Show running apps plus any configured app that isn't running right now.
                let mut all = apps.clone();
                for a in &config.audio_apps {
                    if !all.contains(a) {
                        all.push(a.clone());
                    }
                }
                if all.is_empty() {
                    ui.label(
                        RichText::new("No apps are playing audio right now.")
                            .size(12.0)
                            .color(theme.outline),
                    );
                }
                for app in all {
                    let mut on = config.audio_apps.contains(&app);
                    let resp = m3_chip(ui, theme, &app, on);
                    if resp.clicked() {
                        on = !on;
                        if on {
                            config.audio_apps.push(app.clone());
                        } else {
                            config.audio_apps.retain(|a| a != &app);
                        }
                    }
                }
            });
        },
    );
}

pub fn render_save_behavior(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Save),
        "When a clip is saved",
        None,
        |ui| {
            m3_setting_row(ui, theme, "Play a sound", "", |ui| {
                m3_switch(ui, theme, &mut config.save_sound);
            });
            if config.save_sound {
                render_sound_file(ui, theme, config);
            }
            ui.separator();
            m3_setting_row(ui, theme, "Show a notification", "", |ui| {
                m3_switch(ui, theme, &mut config.save_notification);
            });
        },
    );
}

pub fn render_hdr(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    if cfg!(windows) {
        return;
    }
    m3_section_card(ui, theme, Some(IconKind::Video), "HDR", None, |ui| {
        m3_setting_row(ui, theme, "Record in HDR", "10-bit HEVC or AV1.", |ui| {
            m3_switch(ui, theme, &mut config.hdr);
        });
    });
}

const SOUND_DIALOG: &str = "save_sound";

/// Which sound plays: the shutter or a file the user picked (Reset goes back).
fn render_sound_file(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    let error_id = egui::Id::NULL.with("fclip_sound_error");
    let custom = !config.save_sound_path.trim().is_empty();
    let name = if custom {
        std::path::Path::new(&config.save_sound_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    } else {
        "Built-in shutter".to_string()
    };
    m3_setting_row(ui, theme, "Sound", &name, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if custom
            && m3_small_button_colored(ui, theme, "Reset", theme.primary)
                .on_hover_text("Back to the built-in shutter")
                .clicked()
        {
            config.save_sound_path.clear();
            ui.data_mut(|d| d.remove::<String>(error_id));
        }
        if m3_small_button(ui, theme, "Test").clicked() {
            crate::sound::play_save_sound(&config.save_sound_path);
        }
        let picking = file_pick::is_open(SOUND_DIALOG);
        if ui
            .add_enabled_ui(!picking, |ui| m3_small_button(ui, theme, "Choose file..."))
            .inner
            .clicked()
        {
            let current = config.save_sound_path.clone();
            file_pick::open(ui.ctx(), SOUND_DIALOG, move || pick_sound_file(&current));
        }
        if let Some(path) = file_pick::take(SOUND_DIALOG) {
            match crate::sound::check(&path) {
                Ok(()) => {
                    config.save_sound_path = path.to_string_lossy().to_string();
                    ui.data_mut(|d| d.remove::<String>(error_id));
                    crate::sound::play_save_sound(&config.save_sound_path);
                }
                Err(e) => ui.data_mut(|d| {
                    d.insert_temp(error_id, e);
                }),
            }
        }
    });
    if let Some(err) = ui.data(|d| d.get_temp::<String>(error_id)) {
        ui.label(
            RichText::new(format!("{} {}", "Can't play this file:", err))
                .size(12.0)
                .color(theme.error),
        );
    }
    if custom {
        ui.label(
            RichText::new("Long files are cut after 4 seconds.")
                .size(11.5)
                .color(theme.on_surface_variant),
        );
    }
}

/// File dialog for audio only, titled for the job, opening next to the current
/// sound, else in Music, else in the system sounds.
fn pick_sound_file(current: &str) -> Option<std::path::PathBuf> {
    let current = std::path::Path::new(current);
    let start = current
        .parent()
        .filter(|p| !current.as_os_str().is_empty() && p.is_dir())
        .map(|p| p.to_path_buf())
        .or_else(|| {
            directories::UserDirs::new().and_then(|u| u.audio_dir().map(|d| d.to_path_buf()))
        })
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| {
            if cfg!(windows) {
                std::env::var_os("SystemRoot")
                    .map(std::path::PathBuf::from)
                    .map(|p| p.join("Media"))
                    .filter(|p| p.is_dir())
                    .unwrap_or_else(std::env::temp_dir)
            } else {
                std::path::PathBuf::from("/usr/share/sounds")
            }
        });
    // Globs are case-sensitive in some pickers: list both cases.
    let exts: Vec<String> = crate::sound::EXTENSIONS
        .iter()
        .flat_map(|e| [e.to_string(), e.to_uppercase()])
        .collect();
    rfd::FileDialog::new()
        .set_title("Choose a sound for saved clips")
        .set_directory(start)
        .add_filter(format!("{} (ogg, wav, mp3, flac)", "Audio"), &exts)
        .pick_file()
}

pub fn render_storage_limit(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Trash),
        "Storage Limit",
        None,
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Enable storage limit",
                "Starred clips are never deleted.",
                |ui| {
                    m3_switch(ui, theme, &mut config.cleanup_enabled);
                },
            );
            if config.cleanup_enabled {
                m3_setting_row(ui, theme, "Maximum size", "", |ui| {
                    let opts = NumberOpts {
                        suffix: " GB",
                        speed: 1.0,
                        width: 84.0,
                        ..Default::default()
                    };
                    m3_number_field_u32(
                        ui,
                        theme,
                        "cleanup_max_gb",
                        &mut config.cleanup_max_gb,
                        1..=10000,
                        opts,
                    );
                });
                let would_delete = crate::cleanup::plan(
                    &config.save_path,
                    config.cleanup_max_gb as u64 * 1024 * 1024 * 1024,
                );
                let text = if would_delete.is_empty() {
                    "Your clips are under the limit; nothing would be deleted.".to_string()
                } else {
                    format!(
                        "{} {} {}",
                        "With this limit,",
                        would_delete.len(),
                        "oldest clip(s) would be deleted."
                    )
                };
                let color = if would_delete.is_empty() {
                    theme.on_surface_variant
                } else {
                    theme.error
                };
                ui.label(RichText::new(text).size(12.5).color(color));
            }
            ui.separator();
            m3_setting_row(
                ui,
                theme,
                "Delete old clips",
                "Favorites and clips with a note or tag are always kept.",
                |ui| {
                    m3_switch(ui, theme, &mut config.cleanup_old_enabled);
                    if config.cleanup_old_enabled {
                        let opts = NumberOpts {
                            suffix: " days",
                            speed: 1.0,
                            width: 84.0,
                            ..Default::default()
                        };
                        m3_number_field_u32(
                            ui,
                            theme,
                            "cleanup_old_days",
                            &mut config.cleanup_old_days,
                            1..=365,
                            opts,
                        );
                    }
                },
            );
        },
    );
}
