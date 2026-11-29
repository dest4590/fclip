use eframe::egui::{self, Align2, Color32, FontId, Margin, Rect, RichText, Stroke, Vec2};
use rfd::FileDialog;

use crate::config::Config;
use crate::gui::components::dropdown::{m3_dropdown, m3_dropdown_sized};
use crate::gui::components::motion::{
    ease_out, hover_t, lerp_color, m3_switch, pulse, FAST, MEDIUM,
};
use crate::hardware::audio::AudioDevice;
use crate::hardware::gpu::GpuDevice;
use crate::hardware::monitor::MonitorDevice;
use crate::hotkeys::HotkeyEvent;
use crate::ipc;

use crate::gui::components::button::{
    m3_filled_button_sized, m3_outlined_button, m3_small_button_colored, m3_tonal_button_sized,
};
use crate::gui::components::card::m3_section_card;
use crate::gui::components::chip::{m3_badge, m3_keycap};
use crate::gui::components::header::m3_page_header;
use crate::gui::components::icon::{m3_vector_icon, IconKind};
use crate::gui::components::input::{
    m3_bitrate_slider_input, m3_duration_slider_input, m3_fps_slider_input, m3_setting_row,
};
use crate::gui::components::text_field::{m3_text_field, TextFieldOpts};
use crate::gui::theme::{M3Shapes, M3Typography, MonetPaletteKind, MonetTheme};
use crate::gui::views::capture_settings_view as capture;
use crate::gui::views::hotkey_view::format_hotkey;
use crate::update::{check_for_updates, get_update_state, UpdateStatus};

#[derive(Clone, Copy)]
pub struct SettingsHardwareContext<'a> {
    pub available_outputs: &'a [AudioDevice],
    pub available_inputs: &'a [AudioDevice],
    pub available_monitors: &'a [MonitorDevice],
    pub available_gpus: &'a [GpuDevice],
    pub status: Option<&'a ipc::StatusResponse>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
    palette_kind: &mut MonetPaletteKind,
    theme: &MonetTheme,
    status_banner: &mut Option<(String, std::time::Instant)>,
    ui: &mut egui::Ui,
    on_command: impl Fn(ipc::Command),
) {
    let initial_config = config.clone();

    let search_id = egui::Id::NULL.with("fclip_settings_search");
    let mut search_query: String = ui.data_mut(|d| d.get_temp(search_id).unwrap_or_default());

    m3_page_header(
        ui,
        theme,
        "Settings",
        "Changes are saved and applied automatically",
        |ui| {
            m3_text_field(
                ui,
                theme,
                &mut search_query,
                TextFieldOpts {
                    hint: "Search settings...",
                    width: Some(220.0),
                    ..Default::default()
                },
            );
        },
    );
    ui.data_mut(|d| d.insert_temp(search_id, search_query.clone()));

    if let Some((msg, time)) = status_banner {
        if time.elapsed().as_secs_f32() < 2.2 {
            egui::Area::new(egui::Id::NULL.with("settings_saved_toast"))
                .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -20.0))
                .order(egui::Order::Foreground)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::NONE
                        .fill(theme.surface_container_high)
                        .stroke(Stroke::new(1.0_f32, theme.outline_variant))
                        .corner_radius(M3Shapes::FULL)
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                m3_vector_icon(ui, IconKind::Check, 14.0, theme.primary);
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(msg.as_str())
                                        .size(12.5)
                                        .color(theme.on_surface),
                                );
                            });
                        });
                });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    let tab_id = egui::Id::NULL.with("m3_settings_tab_idx");
    let mut current_tab: usize = ui.data_mut(|d| d.get_temp(tab_id).unwrap_or(0));

    let tabs = [
        (IconKind::Video, "Recording"),
        (IconKind::Gamepad, "Games"),
        (IconKind::Audio, "Audio"),
        (IconKind::Keyboard, "Hotkeys"),
        (IconKind::Gear, "Services"),
        (IconKind::Palette, "Appearance"),
        (IconKind::Update, "Updates"),
        (IconKind::Chip, "Advanced"),
    ];

    let query = search_query.trim().to_lowercase();

    if query.is_empty() {
        egui::Frame::NONE
            .fill(theme.surface_container_low)
            .stroke(Stroke::new(1.0_f32, theme.outline_variant))
            .corner_radius(M3Shapes::LARGE)
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (idx, (icon_kind, title)) in tabs.iter().enumerate() {
                        let is_active = current_tab == idx;
                        let (bg, fg, border) = if is_active {
                            (
                                theme.primary_container,
                                theme.on_primary_container,
                                Stroke::new(1.0_f32, theme.primary),
                            )
                        } else {
                            (
                                theme.surface_container,
                                theme.on_surface_variant,
                                Stroke::NONE,
                            )
                        };

                        let resp = egui::Frame::NONE
                            .fill(bg)
                            .stroke(border)
                            .corner_radius(M3Shapes::FULL)
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    m3_vector_icon(ui, *icon_kind, 15.0, fg);
                                    ui.add_space(5.0);
                                    ui.label(RichText::new(*title).size(13.0).strong().color(fg));
                                });
                            });

                        if resp.response.interact(egui::Sense::click()).clicked() {
                            current_tab = idx;
                            ui.data_mut(|d| d.insert_temp(tab_id, idx));
                        }
                    }
                });
            });

        ui.add_space(16.0);
    }

    egui::ScrollArea::vertical()
        .scroll_source(
            egui::scroll_area::ScrollSource::MOUSE_WHEEL
                | egui::scroll_area::ScrollSource::SCROLL_BAR,
        )
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            if !query.is_empty() {
                let matches = |keywords: &str| keywords.contains(query.as_str());
                let mut any = false;

                if matches("quality bitrate fps resolution monitor display replay buffer duration")
                {
                    any = true;
                    capture::render_quality_and_buffer(
                        ui,
                        theme,
                        config,
                        hardware.available_monitors,
                    );
                    ui.add_space(14.0);
                }
                if !cfg!(windows) && matches("hdr tone mapping color") {
                    any = true;
                    capture::render_hdr(ui, theme, config);
                    ui.add_space(14.0);
                }
                if matches("recording encoder codec gpu output folder directory container") {
                    any = true;
                    render_recording_tab(ui, theme, config, hardware);
                    ui.add_space(14.0);
                }
                if matches("save behavior notification sound") {
                    any = true;
                    capture::render_save_behavior(ui, theme, config);
                    ui.add_space(14.0);
                }
                if matches("games auto-record session steam lutris process detection") {
                    any = true;
                    crate::gui::views::games_view::render_games_tab(
                        ui,
                        theme,
                        config,
                        hardware.status,
                    );
                    ui.add_space(14.0);
                }
                if matches("audio mic microphone desktop output input denoise rnnoise") {
                    any = true;
                    render_audio_tab(ui, theme, config, hardware);
                    ui.add_space(14.0);
                }
                if !cfg!(windows) && matches("audio tracks separate channels") {
                    any = true;
                    capture::render_audio_tracks(ui, theme, config);
                    ui.add_space(14.0);
                }
                if matches("audio sync offset delay") {
                    any = true;
                    crate::gui::views::sync_view::render_audio_sync(
                        ui,
                        theme,
                        config,
                        hardware.status,
                    );
                    ui.add_space(14.0);
                }
                if matches("hotkey shortcut keybind save record replay") {
                    any = true;
                    render_hotkeys_tab(ui, theme, config, &on_command);
                    ui.add_space(14.0);
                }
                if matches("services autostart tray") {
                    any = true;
                    render_services_tab(ui, theme, config);
                    ui.add_space(14.0);
                }
                if matches("storage limit cleanup disk") {
                    any = true;
                    capture::render_storage_limit(ui, theme, config);
                    ui.add_space(14.0);
                }
                if matches("appearance theme palette monet color") {
                    any = true;
                    render_appearance_tab(ui, theme, palette_kind);
                    ui.add_space(14.0);
                }
                if matches("updates version check") {
                    any = true;
                    render_updates_tab(ui, theme, config);
                    ui.add_space(14.0);
                }
                if matches("advanced vaapi nvenc debug args") {
                    any = true;
                    render_advanced_tab(ui, theme, config, hardware);
                    ui.add_space(14.0);
                }
                if !any {
                    ui.vertical_centered(|ui| {
                        ui.add_space(32.0);
                        ui.label(
                            RichText::new(format!("No settings match \"{search_query}\""))
                                .color(theme.on_surface_variant),
                        );
                    });
                }
            } else {
                match current_tab {
                    0 => {
                        capture::render_quality_and_buffer(
                            ui,
                            theme,
                            config,
                            hardware.available_monitors,
                        );
                        if !cfg!(windows) {
                            ui.add_space(14.0);
                            capture::render_hdr(ui, theme, config);
                        }
                        ui.add_space(14.0);
                        render_recording_tab(ui, theme, config, hardware);
                        ui.add_space(14.0);
                        capture::render_save_behavior(ui, theme, config);
                    }
                    1 => crate::gui::views::games_view::render_games_tab(
                        ui,
                        theme,
                        config,
                        hardware.status,
                    ),
                    2 => {
                        let status = hardware.status;
                        render_audio_tab(ui, theme, config, hardware);
                        if !cfg!(windows) {
                            ui.add_space(14.0);
                            capture::render_audio_tracks(ui, theme, config);
                        }
                        ui.add_space(14.0);
                        crate::gui::views::sync_view::render_audio_sync(ui, theme, config, status);
                    }
                    3 => {
                        render_hotkeys_tab(ui, theme, config, &on_command);
                    }
                    4 => {
                        render_services_tab(ui, theme, config);
                        ui.add_space(14.0);
                        capture::render_storage_limit(ui, theme, config);
                    }
                    5 => {
                        ui.add_space(14.0);
                        render_appearance_tab(ui, theme, palette_kind);
                    }
                    6 => render_updates_tab(ui, theme, config),
                    _ => render_advanced_tab(ui, theme, config, hardware),
                }
            }
            let palette_name = format!("{:?}", palette_kind);
            if config.theme_palette != palette_name {
                config.theme_palette = palette_name;
            }

            ui.add_space(16.0);
        });

    // Debounced autosave: applying a change restarts the recorder, so wait until the user
    // stops dragging/typing instead of restarting it on every slider tick.
    let pending_id = egui::Id::NULL.with("fclip_settings_pending_save");
    let now = ui.input(|i| i.time);
    if *config != initial_config {
        ui.data_mut(|d| d.insert_temp(pending_id, now));
    }
    if let Some(changed_at) = ui.data(|d| d.get_temp::<f64>(pending_id)) {
        let pointer_down = ui.input(|i| i.pointer.any_down());
        if now - changed_at > 0.8 && !pointer_down {
            ui.data_mut(|d| d.remove::<f64>(pending_id));
            let _ = config.save();
            Config::sync_autostart(config.autostart);
            on_command(ipc::Command::ReloadConfig);
            *status_banner = Some(("Settings saved & applied".into(), std::time::Instant::now()));
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn render_recording_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
) {
    let subtitle = if cfg!(windows) {
        "Hardware-accelerated video encoding via Media Foundation (H.264, H.265, AV1)"
    } else {
        "Select GPU encoder codec (AV1, H.265/HEVC, H.264) according to your graphics card"
    };
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Video),
        "Video Encoder & GPU Hardware Acceleration",
        Some(subtitle),
        |ui| {
            let active_gpu = if config.gpu.eq_ignore_ascii_case("auto") {
                hardware
                    .available_gpus
                    .iter()
                    .find(|g| g.is_primary)
                    .or_else(|| hardware.available_gpus.first())
            } else {
                hardware
                    .available_gpus
                    .iter()
                    .find(|g| g.matches(&config.gpu))
                    .or_else(|| hardware.available_gpus.first())
            };
            let gpu_name = active_gpu
                .map(|g| g.display_name())
                .unwrap_or_else(|| "Generic Linux GPU".into());
            let supports_av1 = active_gpu.map(|g| g.supports_av1()).unwrap_or(false);
            let supports_hevc = active_gpu.map(|g| g.supports_hevc()).unwrap_or(true);

            egui::Frame::NONE
                .fill(theme.surface_container_highest)
                .corner_radius(M3Shapes::MEDIUM)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        m3_badge(ui, theme, "GPU", Some(theme.primary));
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("{}: {}", "Active GPU", gpu_name))
                                    .size(13.0)
                                    .strong()
                                    .color(theme.on_surface),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                m3_badge(ui, theme, "H.264 HW Supported", Some(theme.success));
                                ui.add_space(4.0);
                                if supports_hevc {
                                    m3_badge(
                                        ui,
                                        theme,
                                        "HEVC / H.265 HW Supported",
                                        Some(theme.success),
                                    );
                                    ui.add_space(4.0);
                                }
                                if supports_av1 {
                                    m3_badge(
                                        ui,
                                        theme,
                                        "AV1 Next-Gen HW Supported",
                                        Some(Color32::from_rgb(0, 200, 255)),
                                    );
                                }
                            });
                        });
                    });
                });

            ui.add_space(10.0);

            if !config.dual_gpu {
                m3_setting_row(
                        ui,
                        theme,
                        "Target Graphics Card (GPU)",
                        "Select which graphics card handles hardware encoding and replay buffer capture",
                        |ui| {
                            let current_text = if config.gpu.eq_ignore_ascii_case("auto") {
                                if let Some(gpu) = active_gpu {
                                    format!("Auto (Active: {})", gpu.display_name())
                                } else {
                                    "Auto (Recommended)".to_string()
                                }
                            } else if let Some(gpu) = active_gpu {
                                gpu.display_name()
                            } else {
                                config.gpu.clone()
                            };

                            m3_dropdown(ui, theme, "gpu_selector", current_text, 320.0, |ui| {
                                ui.selectable_value(
                                    &mut config.gpu,
                                    "Auto".into(),
                                    "Auto (Recommended - Active Display GPU)",
                                );
                                for g in hardware.available_gpus {
                                    ui.selectable_value(
                                        &mut config.gpu,
                                        g.pci_id.clone(),
                                        g.display_name(),
                                    );
                                }
                            });
                        },
                    );

                ui.separator();
            }

            m3_setting_row(
                    ui,
                    theme,
                    "Video Encoder Codec",
                    "AV1 offers best quality at smaller size; HEVC is widely compatible; H.264 is legacy",
                    |ui| {
                        let codec_label = match config.video_codec.as_str() {
                            "auto" | "" => "Auto (Recommended)",
                            "av1" => "AV1",
                            "hevc" => "HEVC / H.265",
                            "h264" => "H.264",
                            "hevc_hdr" => "HEVC HDR",
                            "av1_hdr" => "AV1 HDR",
                            "hevc_10bit" => "HEVC 10-bit",
                            "av1_10bit" => "AV1 10-bit",
                            other => other,
                        }
                        .to_string();
                        m3_dropdown(ui, theme, "codec_selector", codec_label, 320.0, |ui| {
                            ui.selectable_value(&mut config.video_codec, "auto".into(), "Auto (Recommended)");
                            ui.selectable_value(&mut config.video_codec, "av1".into(), "AV1 (Next-Gen High Quality)");
                            ui.selectable_value(&mut config.video_codec, "hevc".into(), "HEVC / H.265 (Efficient)");
                            ui.selectable_value(&mut config.video_codec, "h264".into(), "H.264 (Standard Compatibility)");
                            ui.separator();
                            ui.selectable_value(&mut config.video_codec, "hevc_hdr".into(), "HEVC HDR (needs HDR monitor)");
                            ui.selectable_value(&mut config.video_codec, "av1_hdr".into(), "AV1 HDR (needs HDR monitor)");
                            ui.selectable_value(&mut config.video_codec, "hevc_10bit".into(), "HEVC 10-bit (less banding)");
                            ui.selectable_value(&mut config.video_codec, "av1_10bit".into(), "AV1 10-bit (less banding)");
                        });
                    },
                );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Encoding Quality & Bitrate Profile",
                "Select a standard bitrate profile or custom CBR / constant-quality (QP) mode",
                |ui| {
                    let preset_label = match config.quality.as_str() {
                        "lossless_80" => "Extreme 4K60 (80 Mbps - ~600 MB/min)",
                        "ultra" => "Ultra 4K/1440p (50 Mbps - ~375 MB/min)",
                        "high" => "High Default (25 Mbps - ~188 MB/min)",
                        "medium" => "Medium Balanced (15 Mbps - ~112 MB/min)",
                        "low" => "Compact Share (8 Mbps - ~60 MB/min)",
                        "qp_ultra" => "Variable Bitrate QP (Ultra Constant Quality)",
                        "qp_very_high" => "Variable Bitrate QP (Very High Constant Quality)",
                        _ => "Custom Bitrate (Manual Mbps / kbps)",
                    };

                    let prev_q = config.quality.clone();
                    m3_dropdown(ui, theme, "quality_selector", preset_label, 320.0, |ui| {
                        if ui
                            .selectable_value(
                                &mut config.quality,
                                "lossless_80".into(),
                                "Extreme 4K60 (80 Mbps - ~600 MB/min)",
                            )
                            .clicked()
                        {
                            config.bitrate_kbps = 80000;
                        }
                        if ui
                            .selectable_value(
                                &mut config.quality,
                                "ultra".into(),
                                "Ultra 4K/1440p (50 Mbps - ~375 MB/min)",
                            )
                            .clicked()
                        {
                            config.bitrate_kbps = 50000;
                        }
                        if ui
                            .selectable_value(
                                &mut config.quality,
                                "high".into(),
                                "High Default (25 Mbps - ~188 MB/min)",
                            )
                            .clicked()
                        {
                            config.bitrate_kbps = 25000;
                        }
                        if ui
                            .selectable_value(
                                &mut config.quality,
                                "medium".into(),
                                "Medium Balanced (15 Mbps - ~112 MB/min)",
                            )
                            .clicked()
                        {
                            config.bitrate_kbps = 15000;
                        }
                        if ui
                            .selectable_value(
                                &mut config.quality,
                                "low".into(),
                                "Compact Share (8 Mbps - ~60 MB/min)",
                            )
                            .clicked()
                        {
                            config.bitrate_kbps = 8000;
                        }
                        ui.separator();
                        ui.selectable_value(
                            &mut config.quality,
                            "custom".into(),
                            "Custom Bitrate (Manual Mbps / kbps)",
                        );
                        ui.selectable_value(
                            &mut config.quality,
                            "qp_ultra".into(),
                            "Variable Bitrate QP (Ultra Constant Quality)",
                        );
                        ui.selectable_value(
                            &mut config.quality,
                            "qp_very_high".into(),
                            "Variable Bitrate QP (Very High Constant Quality)",
                        );
                    });
                    let _ = prev_q;
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Maximum Video Bitrate",
                "The encoder never goes above this. Calm scenes use less, so clips are usually smaller.",
                |ui| {
                    if m3_bitrate_slider_input(
                        ui,
                        theme,
                        &mut config.bitrate_kbps,
                        config.replay_seconds,
                        crate::clip_index::index().recent_average_kbps(),
                    ) {
                        config.quality = match config.bitrate_kbps {
                            80000 => "lossless_80".into(),
                            50000 => "ultra".into(),
                            25000 => "high".into(),
                            15000 => "medium".into(),
                            8000 => "low".into(),
                            _ => "custom".into(),
                        };
                    }
                },
            );
        },
    );

    ui.add_space(16.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Timer),
        "Buffer Duration & Capture Fidelity",
        Some("Set custom duration in seconds, framerate, and target display"),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Buffer Duration",
                "Drag slider or type exact seconds (e.g. 600 for 10 min, 3600 for 1 hour)",
                |ui| {
                    m3_duration_slider_input(ui, theme, &mut config.replay_seconds);
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Frame Rate",
                "Drag slider or type custom FPS (up to 500 FPS)",
                |ui| {
                    m3_fps_slider_input(ui, theme, &mut config.fps);
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Target Display",
                "Screen to capture (Auto captures active screen from target GPU)",
                |ui| {
                    let current_text = if config.monitor.is_empty()
                        || config.monitor.to_lowercase() == "focused"
                        || config.monitor.to_lowercase() == "auto"
                        || config.monitor.to_lowercase() == "screen"
                    {
                        "Auto (Primary Active Display)".to_string()
                    } else if let Some(m) = hardware
                        .available_monitors
                        .iter()
                        .find(|m| m.name == config.monitor)
                    {
                        format!("{} ({}) - {}", m.name, m.card_name, m.resolution)
                    } else {
                        config.monitor.clone()
                    };

                    m3_dropdown(ui, theme, "monitor_selector", current_text, 320.0, |ui| {
                        ui.selectable_value(
                            &mut config.monitor,
                            "focused".into(),
                            "Auto (Primary Active Display)",
                        );
                        for m in hardware.available_monitors {
                            ui.selectable_value(
                                &mut config.monitor,
                                m.name.clone(),
                                format!("{} ({}) - {}", m.name, m.card_name, m.resolution),
                            );
                        }
                    });
                },
            );
        },
    );

    ui.add_space(14.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Folder),
        "Clip Storage",
        None,
        |ui| {
            let save_path_str = config.save_path.to_string_lossy().to_string();
            m3_setting_row(ui, theme, "Clips Storage Folder", &save_path_str, |ui| {
                let picking = crate::gui::file_pick::is_open("save_path");
                if ui
                    .add_enabled_ui(!picking, |ui| m3_outlined_button(ui, theme, "Browse..."))
                    .inner
                    .clicked()
                {
                    let start = config.save_path.clone();
                    crate::gui::file_pick::open(ui.ctx(), "save_path", move || {
                        FileDialog::new()
                            .set_title("Choose where clips are saved")
                            .set_directory(start)
                            .pick_folder()
                    });
                }
                if let Some(path) = crate::gui::file_pick::take("save_path") {
                    config.save_path = path;
                }
            });
        },
    );
}

fn render_audio_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Audio),
        "Desktop Audio & Game Sound",
        Some("Capture system sound effects, Discord, and game audio"),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Desktop Output Sink",
                if cfg!(windows) {
                    "Target audio playback device"
                } else {
                    "Target audio playback device from PipeWire / PulseAudio"
                },
                |ui| {
                    if cfg!(windows) {
                        let is_default = ["", "default", "default_output"]
                            .contains(&config.audio_output.as_str());
                        let cur = if is_default {
                            "Default output".to_string()
                        } else {
                            config.audio_output.clone()
                        };
                        m3_dropdown(ui, theme, "audio_desktop_sink", cur, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_output,
                                "".into(),
                                "Default output",
                            );
                            for dev in hardware.available_outputs {
                                ui.selectable_value(
                                    &mut config.audio_output,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    } else {
                        let cur_desc = if config.audio_output.is_empty() {
                            "Default System Sink".to_string()
                        } else {
                            hardware
                                .available_outputs
                                .iter()
                                .find(|d| d.name == config.audio_output)
                                .map(|d| d.description.clone())
                                .unwrap_or_else(|| config.audio_output.clone())
                        };

                        m3_dropdown(ui, theme, "audio_desktop_sink", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_output,
                                "".into(),
                                "Default System Sink",
                            );
                            for dev in hardware.available_outputs {
                                ui.selectable_value(
                                    &mut config.audio_output,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    }
                },
            );
        },
    );

    ui.add_space(16.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Mic),
        "Microphone & Voice Input",
        Some("Mix microphone voice track into recorded gameplay clips"),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Microphone Source",
                if cfg!(windows) {
                    "Input microphone device"
                } else {
                    "Input microphone device from PipeWire / PulseAudio"
                },
                |ui| {
                    if cfg!(windows) {
                        let cur_desc = if config.audio_input.eq_ignore_ascii_case("none") {
                            "None".to_string()
                        } else if ["", "default", "default_input"]
                            .contains(&config.audio_input.as_str())
                        {
                            "Default microphone".to_string()
                        } else {
                            config.audio_input.clone()
                        };
                        m3_dropdown(ui, theme, "audio_mic_source", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_input,
                                "".into(),
                                "Default microphone",
                            );
                            ui.selectable_value(&mut config.audio_input, "None".into(), "None");
                            for dev in hardware.available_inputs {
                                ui.selectable_value(
                                    &mut config.audio_input,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    } else {
                        let cur_desc = if config.audio_input.is_empty() {
                            "Default System Microphone".to_string()
                        } else {
                            hardware
                                .available_inputs
                                .iter()
                                .find(|d| d.name == config.audio_input)
                                .map(|d| d.description.clone())
                                .unwrap_or_else(|| config.audio_input.clone())
                        };

                        m3_dropdown(ui, theme, "audio_mic_source", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.audio_input,
                                "".into(),
                                "Default System Microphone",
                            );
                            ui.selectable_value(
                                &mut config.audio_input,
                                "None".into(),
                                "Disabled (Mute Microphone)",
                            );
                            for dev in hardware.available_inputs {
                                ui.selectable_value(
                                    &mut config.audio_input,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    }
                },
            );

            if !cfg!(windows) {
                ui.separator();

                m3_setting_row(
                    ui,
                    theme,
                    "Noise suppression",
                    "Adds a microphone named “Virtual-Microphone”. Pick it in Discord, games or as fclip's mic.",
                    |ui| {
                        m3_switch(ui, theme, &mut config.noise_suppression);
                    },
                );

                if config.noise_suppression {
                    ui.separator();

                    m3_setting_row(
                        ui,
                        theme,
                        "Use as default microphone",
                        "Other apps like Discord will hear the cleaned-up microphone.",
                        |ui| {
                            m3_switch(ui, theme, &mut config.noise_as_default);
                        },
                    );

                    ui.separator();

                    m3_setting_row(ui, theme, "Source microphone", "", |ui| {
                        let cur_desc = if config.noise_source.is_empty()
                            || config.noise_source == "default_input"
                        {
                            "Default System Microphone".to_string()
                        } else {
                            hardware
                                .available_inputs
                                .iter()
                                .find(|d| d.name == config.noise_source)
                                .map(|d| d.description.clone())
                                .unwrap_or_else(|| config.noise_source.clone())
                        };

                        m3_dropdown(ui, theme, "audio_noise_source", cur_desc, 320.0, |ui| {
                            ui.selectable_value(
                                &mut config.noise_source,
                                "default_input".into(),
                                "Default System Microphone",
                            );
                            for dev in hardware
                                .available_inputs
                                .iter()
                                .filter(|d| d.name != "fclip_denoise")
                            {
                                ui.selectable_value(
                                    &mut config.noise_source,
                                    dev.name.clone(),
                                    &dev.description,
                                );
                            }
                        });
                    });
                }
            }

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Microphone boost",
                "Increase microphone recording volume with an automatic soft limiter to prevent clipping.",
                |ui| {
                    let mut pct = (config.mic_gain * 100.0).round() as f64;
                    let opts = crate::gui::components::slider::SliderOpts {
                        log: false,
                        step: 5.0,
                    };
                    ui.horizontal(|ui| {
                        if crate::gui::components::slider::m3_slider(
                            ui,
                            theme,
                            &mut pct,
                            100.0..=300.0,
                            170.0,
                            opts,
                        )
                        .changed()
                        {
                            config.mic_gain = ((pct / 100.0) as f32).clamp(1.0, 3.0);
                            let _ = config.save();
                            reload_daemon_config();
                        }
                        ui.label(
                            RichText::new(format!("{:.0}%", pct))
                                .size(12.5)
                                .monospace()
                                .color(theme.on_surface),
                        );
                    });
                },
            );
        },
    );

    ui.add_space(16.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Audio),
        "Separate app audio",
        Some("Pick the apps you want on their own audio track, so you can mute them or change their volume while editing. Applies to new clips."),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Record apps on their own tracks",
                "Each app below gets its own audio track, so you can mute it or change its volume when editing a clip. Applies to new clips.",
                |ui| {
                    m3_switch(ui, theme, &mut config.separate_app_audio);
                },
            );

            if config.separate_app_audio {
                {
                    ui.separator();
                    m3_setting_row(
                        ui,
                        theme,
                        "Find apps automatically",
                        "Every app that plays sound gets its own track. An app heard for the first time joins right after your next saved clip.",
                        |ui| {
                            m3_switch(ui, theme, &mut config.auto_detect_apps);
                        },
                    );
                    if config.auto_detect_apps {
                        render_heard_apps(ui, theme);
                    }
                }
                ui.separator();

                ui.vertical(|ui| {
                    ui.label(RichText::new("Apps on their own track").size(13.0).strong().color(theme.on_surface));
                    ui.add_space(4.0);

                    render_editable_chip_list(
                        ui,
                        theme,
                        &mut config.separate_apps,
                        "No apps separated yet.",
                    );

                    ui.add_space(6.0);
                    render_app_adder(
                        ui,
                        theme,
                        "pick_separate_app",
                        &mut config.separate_apps,
                    );
                });
            }

            ui.separator();

            ui.vertical(|ui| {
                ui.label(RichText::new("Never record").size(13.0).strong().color(theme.on_surface));
                ui.add_space(4.0);

                render_editable_chip_list(
                    ui,
                    theme,
                    &mut config.excluded_apps,
                    "No apps excluded.",
                );

                ui.add_space(6.0);
                render_app_adder(
                    ui,
                    theme,
                    "pick_excluded_app",
                    &mut config.excluded_apps,
                );
            });
        },
    );
}

/// Apps found automatically (audio_apps.json). Removing one only forgets it until it plays again.
fn render_heard_apps(ui: &mut egui::Ui, theme: &MonetTheme) {
    let id = egui::Id::NULL.with("heard_audio_apps");
    let now = ui.input(|i| i.time);
    let mut apps = match ui.data(|d| d.get_temp::<(f64, Vec<String>)>(id)) {
        Some((at, apps)) if now - at < 3.0 => apps,
        _ => {
            let apps = crate::audio_apps::load();
            ui.data_mut(|d| d.insert_temp(id, (now, apps.clone())));
            apps
        }
    };
    ui.vertical(|ui| {
        ui.label(
            RichText::new("Found so far")
                .size(13.0)
                .strong()
                .color(theme.on_surface),
        );
        ui.add_space(4.0);
        let before = apps.clone();
        render_editable_chip_list(
            ui,
            theme,
            &mut apps,
            "Nothing yet. Play something and it shows up here.",
        );
        if let Some(gone) = before.iter().find(|a| !apps.contains(a)) {
            crate::audio_apps::forget(gone);
            ui.data_mut(|d| d.insert_temp(id, (now, apps.clone())));
        }
    });
}

/// What to call an app in the lists: its real name when fclip learned one
/// ("Serein" rather than its audio name "cpal-pulseaudio-2").
fn app_label(app: &str) -> String {
    {
        crate::audio_apps::display_name(&crate::audio_apps::resolve_key(app))
    }
    #[cfg(not(target_os = "linux"))]
    {
        app.to_string()
    }
}

fn render_editable_chip_list(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    apps: &mut Vec<String>,
    empty_msg: &str,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        if apps.is_empty() {
            ui.label(RichText::new(empty_msg).size(12.0).color(theme.outline));
            return;
        }
        let mut remove_idx = None;
        for (i, app) in apps.iter().enumerate() {
            let text = format!("{}  ×", app_label(app));
            let resp = ui
                .add(
                    egui::Button::new(
                        RichText::new(text)
                            .size(12.0)
                            .strong()
                            .color(theme.on_secondary_container),
                    )
                    .fill(theme.secondary_container)
                    .corner_radius(crate::gui::theme::M3Shapes::FULL),
                )
                .on_hover_text("Click to remove");
            if resp.clicked() {
                remove_idx = Some(i);
            }
        }
        if let Some(i) = remove_idx {
            apps.remove(i);
        }
    });
}

fn render_app_adder(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    id_str: &str,
    target_list: &mut Vec<String>,
) {
    let mut picked = None;
    ui.push_id(id_str, |ui| {
        ui.horizontal(|ui| {
            m3_dropdown_sized(
                ui,
                theme,
                id_str,
                format!("+  {}", "Add from playing apps"),
                260.0,
                40.0,
                |ui| {
                    let id = egui::Id::NULL.with(id_str).with("list");
                    let now = ui.input(|i| i.time);
                    // (label, value to store): apps playing sound now, then every open window.
                    type Lists = (Vec<(String, String)>, Vec<(String, String)>);
                    let cached: Option<(f64, Lists)> = ui.data(|d| d.get_temp(id));
                    let (playing, windows) = match cached {
                        Some((at, lists)) if now - at < 3.0 => lists,
                        _ => {
                            let playing: Vec<(String, String)> =
                                crate::recorder::list_running_audio_apps()
                                    .into_iter()
                                    .filter(|a| !crate::audio_apps::is_ignored(a))
                                    .map(|a| (app_label(&a), a))
                                    .collect();
                            #[cfg(not(any(target_os = "linux", windows)))]
                            let playing: Vec<(String, String)> = Vec::new();
                            let open = crate::hardware::game_detector::open_programs();
                            let windows: Vec<(String, String)> =
                                open.into_iter().map(|a| (a.name, a.matcher)).collect();
                            let lists = (playing, windows);
                            ui.data_mut(|d| d.insert_temp(id, (now, lists.clone())));
                            lists
                        }
                    };

                    let mut section = |ui: &mut egui::Ui,
                                       title: &str,
                                       items: &[(String, String)],
                                       empty: &str| {
                        ui.label(
                            RichText::new(title)
                                .size(11.0)
                                .strong()
                                .color(theme.on_surface_variant),
                        );
                        if items.is_empty() {
                            ui.label(RichText::new(empty).size(12.0).color(theme.outline));
                        }
                        for (label, value) in items {
                            let added = target_list
                                .iter()
                                .any(|e| e.eq_ignore_ascii_case(value) || app_label(e) == *label);
                            let text = if added {
                                format!("{}  ({})", label, "added")
                            } else {
                                label.clone()
                            };
                            if ui
                                .add_enabled(!added, egui::Button::selectable(false, text))
                                .clicked()
                            {
                                picked = Some(value.to_lowercase());
                            }
                        }
                    };
                    if cfg!(target_os = "linux") {
                        section(
                            ui,
                            "Playing audio right now",
                            &playing,
                            "No apps are playing audio right now.",
                        );
                        ui.add_space(6.0);
                    }
                    section(ui, "Open windows", &windows, "No other programs are open.");
                },
            );

            let text_id = egui::Id::NULL.with(id_str).with("type_input");
            let mut typed = ui
                .data(|d| d.get_temp::<String>(text_id))
                .unwrap_or_default();
            let resp = m3_text_field(
                ui,
                theme,
                &mut typed,
                TextFieldOpts::hint("or type app name...").with_width(200.0),
            );
            let add_btn = m3_tonal_button_sized(ui, theme, "Add", egui::vec2(90.0, 40.0)).clicked();
            if add_btn || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                let clean = typed.trim().to_lowercase();
                if !clean.is_empty() && !target_list.iter().any(|e| e.eq_ignore_ascii_case(&clean))
                {
                    picked = Some(clean);
                    typed.clear();
                }
            }
            ui.data_mut(|d| d.insert_temp(text_id, typed));
        });
    });

    if let Some(app) = picked {
        if !target_list.iter().any(|e| e.eq_ignore_ascii_case(&app)) {
            target_list.push(app);
        }
    }
}

fn render_hotkeys_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    on_command: &impl Fn(ipc::Command),
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Keyboard),
        "Global Shortcuts & Keybindings",
        Some("Configure global hotkeys through your desktop's Wayland GlobalShortcuts portal"),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "System Global Shortcuts",
                "Open your desktop's shortcut configuration dialog to bind or change hotkeys.",
                |ui| {
                    if m3_filled_button_sized(
                        ui,
                        theme,
                        "Configure Shortcuts",
                        Vec2::new(165.0, 36.0),
                    )
                    .clicked()
                    {
                        on_command(ipc::Command::ConfigureHotkeys);
                    }
                },
            );
            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "More shortcuts",
                "Save only the last seconds, take a screenshot, or mark a moment.",
                |ui| {
                    m3_switch(ui, theme, &mut config.extra_hotkeys);
                },
            );
            if config.extra_hotkeys {
                ui.separator();
                m3_setting_row(ui, theme, "Short save length", "", |ui| {
                    let options = [
                        (300u32, "5 min"),
                        (60u32, "60 s"),
                        (30u32, "30 s"),
                        (10u32, "10 s"),
                    ];
                    crate::gui::components::segmented::segmented(
                        ui,
                        theme,
                        "short_save_seconds",
                        &mut config.short_save_seconds,
                        &options,
                        62.0,
                    );
                });
            }

            ui.separator();
            render_gamepad_rows(ui, theme, config);
        },
    );
}

/// Gamepad: save a replay with a button combination.
fn render_gamepad_rows(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_setting_row(
        ui,
        theme,
        "Gamepad",
        "Save a replay by holding a button combination on your controller.",
        |ui| {
            m3_switch(ui, theme, &mut config.gamepad_hotkey);
        },
    );
    if !config.gamepad_hotkey {
        return;
    }
    const COMBOS: [(&str, &[u16]); 4] = [
        ("Select + R3", &[314, 318]),
        ("Select + L3", &[314, 317]),
        ("L3 + R3", &[317, 318]),
        ("Select + Start", &[314, 315]),
    ];
    m3_setting_row(
        ui,
        theme,
        "Buttons",
        "Select is Back / View / Share, R3 is pressing the right stick.",
        |ui| {
            let current = COMBOS
                .iter()
                .find(|(_, b)| *b == config.gamepad_buttons.as_slice())
                .map(|(n, _)| *n)
                .unwrap_or("Custom");
            m3_dropdown(ui, theme, "fclip_gamepad_combo", current, 200.0, |ui| {
                for (name, buttons) in COMBOS {
                    if ui.selectable_label(current == name, name).clicked() {
                        config.gamepad_buttons = buttons.to_vec();
                    }
                }
            });
        },
    );
    // Scanning /proc is cheap, but not every frame.
    let id = egui::Id::NULL.with("fclip_gamepads_seen");
    let now = ui.input(|i| i.time);
    let cached: Option<(f64, Vec<String>)> = ui.data(|d| d.get_temp(id));
    let names = match cached {
        Some((at, names)) if now - at < 3.0 => names,
        _ => {
            let names = crate::hotkeys::connected_gamepads();
            ui.data_mut(|d| d.insert_temp(id, (now, names.clone())));
            names
        }
    };
    let text = if names.is_empty() {
        "No controller with buttons found. Plug it in (or start Steam for Steam Input pads); you need to be in the \"input\" group.".to_string()
    } else {
        format!("{} {}", "Found:", names.join(", "))
    };
    ui.label(
        RichText::new(text)
            .size(12.0)
            .color(theme.on_surface_variant),
    );
}

fn render_services_tab(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    let (title, desc) = if cfg!(windows) {
        (
            "Start fclip when Windows starts",
            "Starts the replay buffer when Windows starts",
        )
    } else {
        (
            "Launch on Login",
            "Starts the replay buffer when your desktop session starts",
        )
    };

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Gear),
        "Autostart",
        if cfg!(windows) {
            Some("Run fclip in the background when Windows starts")
        } else {
            Some("Run fclip in the background when you log in")
        },
        |ui| {
            m3_setting_row(ui, theme, title, desc, |ui| {
                let mut autostart = config.autostart;
                if m3_switch(ui, theme, &mut autostart).changed() {
                    config.autostart = autostart;
                    Config::sync_autostart(autostart);
                    crate::gui::platform::sync_autostart_windows(autostart);
                }
            });
        },
    );
}

fn render_appearance_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    palette_kind: &mut MonetPaletteKind,
) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Palette),
        "Material You Monet Aesthetics",
        Some("Harmonious color schemes generated using Material 3 color algorithms"),
        |ui| {
            ui.label(M3Typography::title_medium(
                "Color Palette Swatches",
                theme.on_surface,
            ));
            ui.add_space(4.0);
            ui.label(M3Typography::body_medium(
                "Choose your preferred dynamic Monet accent tone",
                theme.on_surface_variant,
            ));
            ui.add_space(12.0);

            // As many columns as fit; each card's outer width (inner width + margins +
            // border) stays inside the section, so the right edge keeps its rounding.
            let spacing = 10.0;
            let avail = ui.available_width() - 4.0;
            let columns = (((avail + spacing) / (160.0 + spacing)).floor() as usize).clamp(1, 4);
            let outer_w = (avail - spacing * (columns as f32 - 1.0)) / columns as f32;
            let card_w = (outer_w - 24.0 - 4.0).max(60.0);

            egui::Grid::new("monet_palette_grid")
                .spacing(Vec2::new(spacing, spacing))
                .show(ui, |ui| {
                    for (i, kind) in MonetPaletteKind::ALL.iter().enumerate() {
                        let is_sel = *palette_kind == *kind;
                        let swatch = kind.swatch_color();

                        let (bg, border) = if is_sel {
                            (theme.primary_container, Stroke::new(2.0_f32, theme.primary))
                        } else {
                            (
                                theme.surface_container_high,
                                Stroke::new(1.0_f32, theme.outline_variant),
                            )
                        };

                        let resp = egui::Frame::NONE
                            .fill(bg)
                            .stroke(border)
                            .corner_radius(M3Shapes::MEDIUM)
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(card_w);
                                ui.horizontal(|ui| {
                                    let (circle_rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(18.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter()
                                        .circle_filled(circle_rect.center(), 9.0, swatch);
                                    ui.painter().circle_stroke(
                                        circle_rect.center(),
                                        9.0,
                                        Stroke::new(1.0_f32, Color32::from_black_alpha(80)),
                                    );
                                    ui.add_space(6.0);
                                    let fg = if is_sel {
                                        theme.on_primary_container
                                    } else {
                                        theme.on_surface
                                    };
                                    ui.label(
                                        RichText::new(kind.display_name())
                                            .size(12.0)
                                            .strong()
                                            .color(fg),
                                    );
                                });
                            });

                        if resp.response.interact(egui::Sense::click()).clicked() {
                            *palette_kind = *kind;
                        }

                        if (i + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
        },
    );
}

fn render_updates_tab(ui: &mut egui::Ui, theme: &MonetTheme, config: &mut Config) {
    m3_section_card(
        ui,
        theme,
        Some(IconKind::Update),
        "Software Updates & Maintenance",
        Some("GitHub release tracking and automatic version check"),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Check for Updates",
                "Periodically check GitHub releases for new features and bugfixes",
                |ui| {
                    m3_switch(ui, theme, &mut config.check_updates);
                },
            );

            ui.separator();

            m3_setting_row(
                ui,
                theme,
                "Current Release",
                &format!("Installed build: v{}", env!("CARGO_PKG_VERSION")),
                |ui| {
                    ui.horizontal(|ui| {
                        if m3_outlined_button(ui, theme, "Check Now").clicked() {
                            check_for_updates();
                        }

                        ui.add_space(8.0);

                        let st_opt = get_update_state().lock().ok().map(|g| (*g).clone());
                        if let Some(st) = st_opt {
                            match st {
                                UpdateStatus::Idle => {
                                    ui.label(RichText::new("Idle").size(12.0).color(theme.outline));
                                }
                                UpdateStatus::Checking => {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Checking...")
                                            .size(12.0)
                                            .color(theme.primary),
                                    );
                                }
                                UpdateStatus::UpToDate => {
                                    m3_badge(ui, theme, "Up to date", Some(theme.success));
                                }
                                UpdateStatus::Available { version, url } => {
                                    m3_badge(
                                        ui,
                                        theme,
                                        &format!("v{} Available", version),
                                        Some(theme.error),
                                    );
                                    if ui
                                        .button(
                                            RichText::new("Download")
                                                .size(11.0)
                                                .color(theme.primary),
                                        )
                                        .clicked()
                                    {
                                        let _ = open::that(url);
                                    }
                                }
                                UpdateStatus::Error(e) => {
                                    ui.label(
                                        RichText::new(e.as_str()).size(11.0).color(theme.outline),
                                    );
                                }
                            }
                        }
                    });
                },
            );
        },
    );
}

/// Tells the daemon to re-read the config without blocking the frame (it may take
/// a moment to restart the voice listener).
fn reload_daemon_config() {
    std::thread::spawn(|| {
        let _ = crate::ipc::send(crate::ipc::Command::ReloadConfig);
    });
}

fn render_advanced_tab(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &mut Config,
    hardware: SettingsHardwareContext<'_>,
) {
    if !cfg!(windows) {
        crate::gui::views::dual_gpu_view::render_advanced(
            ui,
            theme,
            config,
            hardware.available_gpus,
            hardware.status,
        );
        ui.add_space(14.0);
    }

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Play),
        "Trimmer Video Preview",
        Some("Hardware-accelerated video playback in the trimmer"),
        |ui| {
            let mpv_avail = crate::gui::views::trimmer::mpv::mpv_available();
            let status_desc = if mpv_avail {
                "mpv found: 4K preview on the GPU".to_string()
            } else if cfg!(windows) {
                let dir = crate::gui::views::trimmer::mpv::mpv_plugin_dir();
                format!("{} {}", "Put libmpv-2.dll in", dir.display())
            } else {
                "Install mpv with your package manager".to_string()
            };

            m3_setting_row(ui, theme, "GPU preview (mpv)", &status_desc, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                m3_switch(ui, theme, &mut config.mpv_preview);
                if !mpv_avail
                    && cfg!(windows)
                    && crate::gui::components::button::m3_small_button(ui, theme, "Open folder")
                        .clicked()
                {
                    let dir = crate::gui::views::trimmer::mpv::mpv_plugin_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that(&dir);
                }
            });
        },
    );
    ui.add_space(14.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Chip),
        "Replay Buffer Internals",
        None,
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Replay buffer storage",
                "RAM is fastest. Disk saves memory for long or 4K buffers.",
                |ui| {
                    let options = [("ram".to_string(), "RAM"), ("disk".to_string(), "Disk")];
                    crate::gui::components::segmented::segmented(
                        ui,
                        theme,
                        "replay_storage_advanced",
                        &mut config.replay_storage,
                        &options,
                        80.0,
                    );
                },
            );
            if config.replay_storage == "ram" {
                ui.separator();
                m3_setting_row(
                    ui,
                    theme,
                    "Protect against low memory",
                    "When free memory gets low during a game, the RAM buffer moves to disk instead of risking a crash.",
                    |ui| {
                        m3_switch(ui, theme, &mut config.low_memory_guard);
                    },
                );
            }
            ui.separator();
            m3_setting_row(
                ui,
                theme,
                "Clear the buffer after saving",
                "Off: two saves close together share footage, nothing is lost. On: each clip only has what happened since the last save.",
                |ui| {
                    m3_switch(ui, theme, &mut config.restart_replay_on_save);
                },
            );
        },
    );
    ui.add_space(14.0);

    m3_section_card(
        ui,
        theme,
        Some(IconKind::Info),
        "Diagnostics & Logs",
        Some("Log files for troubleshooting and error reporting"),
        |ui| {
            m3_setting_row(
                ui,
                theme,
                "Daemon Log",
                &crate::daemon::log_path().display().to_string(),
                |ui| {
                    if crate::gui::components::button::m3_outlined_button(ui, theme, "Open Log")
                        .clicked()
                    {
                        let _ = open::that(crate::daemon::log_path());
                    }
                },
            );
            ui.separator();
            m3_setting_row(
                ui,
                theme,
                "Recorder Log",
                &crate::recorder::log_path().display().to_string(),
                |ui| {
                    if crate::gui::components::button::m3_outlined_button(ui, theme, "Open Log")
                        .clicked()
                    {
                        let _ = open::that(crate::recorder::log_path());
                    }
                },
            );
            ui.separator();
            let gui_log_path = crate::daemon::log_path().with_file_name("gui.log");
            m3_setting_row(
                ui,
                theme,
                "Window Log",
                &gui_log_path.display().to_string(),
                |ui| {
                    if crate::gui::components::button::m3_outlined_button(ui, theme, "Open Log")
                        .clicked()
                    {
                        let _ = open::that(&gui_log_path);
                    }
                },
            );
        },
    );
}
