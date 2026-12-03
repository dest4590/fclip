use crate::gui::components::button::{m3_danger_button, m3_small_button, m3_small_button_colored};
use crate::gui::components::confirm::{request_delete, request_delete_many};
use crate::gui::components::logo::draw_fclip_logo;
use crate::gui::components::thumb::clip_thumbnail;
use eframe::egui::{self, Align2, FontId, Margin, Rect, RichText, Stroke, Vec2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::gui::components::button::{m3_filled_button_sized, m3_outlined_button};
use crate::gui::components::card::{m3_card, m3_game_capsule};
use crate::gui::components::chip::m3_badge;
use crate::gui::components::icon::{draw_vector_icon, m3_vector_icon, IconKind};
use crate::gui::components::motion::{ease_out, hover_t, lerp_color, live_pill, FAST};
use crate::gui::state::NavigationTab;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::gui::views::hotkey_view::format_hotkey;
use crate::gui::views::library_view::{refresh_clips, ClipMetadata};
use crate::gui::views::player_view::PlayerState;
use crate::hardware::gpu::GpuDevice;
use crate::ipc;
use crate::update::{get_update_state, UpdateStatus};

#[allow(clippy::too_many_arguments)]
pub fn render_home(
    config: &mut Config,
    clips: &mut Vec<ClipMetadata>,
    last_refresh: &mut Instant,
    active_tab: &mut NavigationTab,
    selected_game_filter: &mut Option<String>,
    mic_enabled: &mut bool,
    desktop_audio_enabled: &mut bool,
    player_state: &mut Option<PlayerState>,
    status: Option<&ipc::StatusResponse>,
    gpus: &[GpuDevice],
    theme: &MonetTheme,
    ui: &mut egui::Ui,
    on_command: impl Fn(ipc::Command),
) {
    refresh_clips(clips, last_refresh, &config.save_path);

    let session_recording = status
        .map(|s| s.session_recording || s.mode == "Continuous")
        .unwrap_or(false);
    let replay_ready = status.map(|s| s.replay_ready).unwrap_or(false);
    let replay_warming = status
        .map(|s| s.replay_state == "WarmingUp")
        .unwrap_or(false);
    let waiting_for_game = status.map(|s| s.waiting_for_game).unwrap_or(false);
    let is_replay = status
        .map(|s| s.mode == "Replay" || s.replay_ready || s.replay_state == "WarmingUp")
        .unwrap_or(false);
    let detected_game = status.and_then(|s| s.game.as_deref());
    let session_duration_secs = status.map(|s| s.session_duration_secs).unwrap_or(0);
    let pending_clips = status.map(|s| s.pending_clip_requests).unwrap_or(0);

    let hotkey_str = format_hotkey(config.hotkey_replay, config.hotkey_replay_mod);

    egui::ScrollArea::vertical()
        .scroll_source(egui::scroll_area::ScrollSource {
            drag: egui::scroll_area::DragScroll::Never,
            ..Default::default()
        })
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            let update_banner = {
                get_update_state().lock().ok().and_then(|g| match &*g {
                    UpdateStatus::Available { version, url } => {
                        Some((version.clone(), url.clone()))
                    }
                    _ => None,
                })
            };
            if let Some((version, url)) = update_banner {
                egui::Frame::NONE
                    .fill(theme.primary_container)
                    .corner_radius(M3Shapes::MEDIUM)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            m3_vector_icon(ui, IconKind::Update, 15.0, theme.on_primary_container);
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} ({})",
                                    "A new version of fclip is available", version
                                ))
                                .size(13.0)
                                .strong()
                                .color(theme.on_primary_container),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if m3_small_button_colored(
                                        ui,
                                        theme,
                                        "View Release ->",
                                        theme.primary,
                                    )
                                    .clicked()
                                    {
                                        let _ = open::that(url);
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(10.0);
            }

            if let Some(st) = status {
                if !st.is_installed {
                    ui.add_space(10.0);
                    notice_banner(
                        ui,
                        theme,
                        theme.error,
                        IconKind::Warning,
                        "GPU Screen Recorder is not installed or not found in PATH. Check Settings -> Capture.",
                        true,
                    );
                }
                if let Some(err) = &st.last_error {
                    ui.add_space(10.0);
                    egui::Frame::NONE
                        .fill(theme.error_container)
                        .corner_radius(M3Shapes::MEDIUM)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                m3_vector_icon(ui, IconKind::Warning, 16.0, theme.on_error_container);
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!("Capture issue: {}", err))
                                        .size(13.0)
                                        .color(theme.on_error_container),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if m3_small_button_colored(
                                            ui,
                                            theme,
                                            "Retry Capture",
                                            theme.error,
                                        )
                                        .clicked()
                                        {
                                            on_command(ipc::Command::StartReplay);
                                        }
                                    },
                                );
                            });
                        });
                }
                if let Some(cerr) = &st.last_clip_error {
                    ui.add_space(8.0);
                    notice_banner(
                        ui,
                        theme,
                        theme.error,
                        IconKind::Warning,
                        &format!("Last clip failed: {}", cerr),
                        true,
                    );
                }
                for w in &st.warnings {
                    ui.add_space(8.0);
                    notice_banner(
                        ui,
                        theme,
                        egui::Color32::from_rgb(240, 180, 60),
                        IconKind::Warning,
                        w,
                        false,
                    );
                }
            }

            if config.dual_gpu {
                ui.add_space(10.0);
                render_dual_gpu_strip(ui, theme, config, gpus, status);
            }

            ui.add_space(14.0);

            // Gaming-first Active Session & Instant Replay header strip
            egui::Frame::NONE
                .fill(theme.surface_container)
                .stroke(Stroke::new(1.0, theme.outline_variant))
                .corner_radius(M3Shapes::LARGE)
                .inner_margin(Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let game_label = match detected_game {
                            Some(g) => g.to_string(),
                            None if waiting_for_game => "Waiting for game...".to_string(),
                            None => "Desktop".to_string(),
                        };
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&game_label)
                                        .size(18.0)
                                        .strong()
                                        .color(theme.on_surface),
                                );
                                ui.add_space(8.0);
                                if session_recording {
                                    let dur = crate::clip_index::format_duration(
                                        session_duration_secs as f64,
                                    );
                                    m3_badge(
                                        ui,
                                        theme,
                                        &format!("REC {}", dur),
                                        Some(theme.error_container),
                                    );
                                }
                                if pending_clips > 0 {
                                    m3_badge(
                                        ui,
                                        theme,
                                        "SAVING CLIP...",
                                        Some(theme.primary_container),
                                    );
                                } else if replay_ready {
                                    m3_badge(
                                        ui,
                                        theme,
                                        &format!("REPLAY READY ({}s)", config.replay_seconds),
                                        Some(theme.surface_container_high),
                                    );
                                } else if replay_warming {
                                    m3_badge(
                                        ui,
                                        theme,
                                        "WARMING UP",
                                        Some(theme.surface_container_high),
                                    );
                                }
                            });
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!(
                                    "Clip hotkey: {} ({}s)  •  {}",
                                    hotkey_str,
                                    config.replay_seconds,
                                    if config.auto_record_sessions {
                                        "Auto-record sessions ON"
                                    } else {
                                        "Manual session recording"
                                    }
                                ))
                                .size(12.5)
                                .color(theme.on_surface_variant),
                            );
                        });
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if (replay_ready || is_replay)
                                    && m3_filled_button_sized(
                                        ui,
                                        theme,
                                        &format!("Save Clip ({})", hotkey_str),
                                        Vec2::new(150.0, 34.0),
                                    )
                                    .clicked()
                                {
                                    on_command(ipc::Command::SaveReplay);
                                }
                            },
                        );
                    });
                });

            ui.add_space(12.0);

            let available_w = ui.available_width();
            let card_spacing = 10.0;
            let card_width = ((available_w - (card_spacing * 3.0)) / 4.0).max(140.0);

            let mut toggle_mic = false;
            let mut toggle_desktop = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = card_spacing;

                let (rep_st, rep_active) = if replay_ready {
                    ("READY TO CLIP", true)
                } else if replay_warming {
                    ("WARMING UP", true)
                } else if waiting_for_game {
                    ("WAITING FOR GAME", false)
                } else {
                    ("OFF", false)
                };
                render_expressive_stat_card(
                    ui,
                    theme,
                    IconKind::Timer,
                    "Instant Replay",
                    rep_st,
                    rep_active,
                    card_width,
                    || {
                        if is_replay {
                            on_command(ipc::Command::Stop);
                        } else {
                            on_command(ipc::Command::StartReplay);
                        }
                    },
                );

                let rec_dur_label = if session_recording {
                    format!(
                        "REC {}",
                        crate::clip_index::format_duration(session_duration_secs as f64)
                    )
                } else {
                    "READY".to_string()
                };
                render_expressive_stat_card(
                    ui,
                    theme,
                    IconKind::RecordDot,
                    "Session Recording",
                    &rec_dur_label,
                    session_recording,
                    card_width,
                    || {
                        if session_recording {
                            on_command(ipc::Command::StopRecording);
                        } else {
                            on_command(ipc::Command::StartRecording);
                        }
                    },
                );

                let (mic_st, mic_active) = if *mic_enabled {
                    ("ACTIVE", true)
                } else {
                    ("MUTED", false)
                };
                render_expressive_stat_card(
                    ui,
                    theme,
                    IconKind::Mic,
                    "Microphone",
                    mic_st,
                    mic_active,
                    card_width,
                    || {
                        toggle_mic = true;
                    },
                );

                let (aud_st, aud_active) = if *desktop_audio_enabled {
                    ("ACTIVE", true)
                } else {
                    ("MUTED", false)
                };
                render_expressive_stat_card(
                    ui,
                    theme,
                    IconKind::Audio,
                    "Desktop Audio",
                    aud_st,
                    aud_active,
                    card_width,
                    || {
                        toggle_desktop = true;
                    },
                );
            });

            if toggle_mic {
                *mic_enabled = !*mic_enabled;
                toggle_audio_source(ui, config, true, *mic_enabled, &on_command);
            }
            if toggle_desktop {
                *desktop_audio_enabled = !*desktop_audio_enabled;
                toggle_audio_source(ui, config, false, *desktop_audio_enabled, &on_command);
            }

            ui.add_space(20.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Recent Clips")
                        .size(18.0)
                        .strong()
                        .color(theme.on_surface),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if m3_small_button_colored(ui, theme, "View Library ->", theme.primary)
                        .clicked()
                    {
                        *active_tab = NavigationTab::Library;
                    }
                });
            });

            ui.add_space(10.0);

            let sel_id = egui::Id::NULL.with("fclip_home_selected_clips");
            let mut selected_clips: HashSet<PathBuf> =
                ui.data(|d| d.get_temp(sel_id)).unwrap_or_default();

            if !selected_clips.is_empty() {
                egui::Frame::NONE
                    .fill(theme.surface_container_high)
                    .corner_radius(M3Shapes::MEDIUM)
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let count = selected_clips.len();
                            let label = if count == 1 {
                                "1 clip selected".to_string()
                            } else {
                                format!("{} clips selected", count)
                            };
                            ui.label(
                                RichText::new(label)
                                    .size(13.0)
                                    .strong()
                                    .color(theme.on_surface),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if m3_outlined_button(ui, theme, "Clear").clicked() {
                                        selected_clips.clear();
                                    }
                                    ui.add_space(8.0);
                                    if m3_danger_button(ui, theme, "Delete").clicked() {
                                        let to_delete: Vec<(PathBuf, PathBuf)> = clips
                                            .iter()
                                            .filter(|c| selected_clips.contains(&c.path))
                                            .map(|c| (c.path.clone(), c.thumb_path.clone()))
                                            .collect();
                                        request_delete_many(ui.ctx(), to_delete);
                                        selected_clips.clear();
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(10.0);
            }

            let card_outer_width = 256.0_f32;
            let grid_spacing = 14.0_f32;
            let avail_w = ui.available_width();
            let columns = ((avail_w + grid_spacing) / (card_outer_width + grid_spacing))
                .floor()
                .max(1.0) as usize;
            let max_recent = (columns * 2).max(6);

            let recent_clips: Vec<_> = clips.iter().take(max_recent).cloned().collect();

            if !ui.ctx().egui_wants_keyboard_input() {
                let (select_all, delete_pressed) = ui.input(|i| {
                    (
                        (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::A),
                        i.key_pressed(egui::Key::Delete),
                    )
                });
                if select_all {
                    for c in &recent_clips {
                        selected_clips.insert(c.path.clone());
                    }
                }
                if delete_pressed && !selected_clips.is_empty() {
                    let to_delete: Vec<(PathBuf, PathBuf)> = clips
                        .iter()
                        .filter(|c| selected_clips.contains(&c.path))
                        .map(|c| (c.path.clone(), c.thumb_path.clone()))
                        .collect();
                    request_delete_many(ui.ctx(), to_delete);
                    selected_clips.clear();
                }
            }

            if recent_clips.is_empty() {
                m3_card(ui, theme, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(28.0);
                        ui.label(
                            RichText::new("No gameplay clips recorded yet.")
                                .size(15.0)
                                .color(theme.on_surface_variant),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} {} {}",
                                "Press", hotkey_str, "while playing to save your first clip!"
                            ))
                            .size(13.0)
                            .color(theme.outline),
                        );
                        ui.add_space(28.0);
                    });
                });
            } else {
                let inner_w = card_outer_width - 20.0;
                let aspect_height = inner_w * 0.5625;

                egui::Grid::new("home_recent_grid_v3")
                    .spacing(Vec2::new(grid_spacing, grid_spacing))
                    .min_col_width(card_outer_width)
                    .max_col_width(card_outer_width)
                    .show(ui, |ui| {
                        for (i, clip) in recent_clips.iter().enumerate() {
                            if i > 0 && i % columns == 0 {
                                ui.end_row();
                            }

                            ui.allocate_ui(Vec2::new(card_outer_width, 255.0), |ui| {
                                let mut card_toggled = false;
                                let frame_resp = egui::Frame::NONE
                                    .fill(theme.surface_container_low)
                                    .stroke(Stroke::new(1.0_f32, theme.outline_variant))
                                    .corner_radius(M3Shapes::LARGE)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(inner_w);
                                        ui.vertical(|ui| {
                                            let thumb_rect = Rect::from_min_size(
                                                ui.cursor().min,
                                                Vec2::new(inner_w, aspect_height),
                                            );
                                            let clicked = clip_thumbnail(
                                                ui,
                                                theme,
                                                clip,
                                                Vec2::new(inner_w, aspect_height),
                                                &config.save_path,
                                            );

                                            let is_selected = selected_clips.contains(&clip.path);
                                            let is_hovered = ui.rect_contains_pointer(thumb_rect);
                                            let mut checkbox_clicked = false;
                                            if is_selected || is_hovered {
                                                let cb_rect = Rect::from_min_size(
                                                    thumb_rect.min + Vec2::splat(8.0),
                                                    Vec2::splat(22.0),
                                                );
                                                let cb_resp = ui
                                                    .interact(
                                                        cb_rect,
                                                        ui.scope_id()
                                                            .with(("home_clip_sel_cb", &clip.path)),
                                                        egui::Sense::click(),
                                                    )
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );
                                                checkbox_clicked = cb_resp.clicked();

                                                let painter = ui.painter();
                                                if is_selected {
                                                    painter.rect_filled(
                                                        cb_rect,
                                                        M3Shapes::SMALL,
                                                        theme.primary,
                                                    );
                                                    painter.rect_stroke(
                                                        cb_rect,
                                                        M3Shapes::SMALL,
                                                        Stroke::new(1.5_f32, theme.primary),
                                                        egui::StrokeKind::Inside,
                                                    );
                                                    let c = cb_rect.center();
                                                    let stroke =
                                                        Stroke::new(2.0_f32, theme.on_primary);
                                                    painter.line_segment(
                                                        [
                                                            c + Vec2::new(-5.0, 0.5),
                                                            c + Vec2::new(-1.5, 4.0),
                                                        ],
                                                        stroke,
                                                    );
                                                    painter.line_segment(
                                                        [
                                                            c + Vec2::new(-1.5, 4.0),
                                                            c + Vec2::new(5.5, -3.5),
                                                        ],
                                                        stroke,
                                                    );
                                                } else {
                                                    painter.rect_filled(
                                                        cb_rect,
                                                        M3Shapes::SMALL,
                                                        theme.surface.gamma_multiply(0.85),
                                                    );
                                                    painter.rect_stroke(
                                                        cb_rect,
                                                        M3Shapes::SMALL,
                                                        Stroke::new(
                                                            1.5_f32,
                                                            theme.on_surface.gamma_multiply(0.8),
                                                        ),
                                                        egui::StrokeKind::Inside,
                                                    );
                                                }
                                            }

                                            let ctrl_held = ui
                                                .input(|i| i.modifiers.ctrl || i.modifiers.command);
                                            if checkbox_clicked || (clicked && ctrl_held) {
                                                if is_selected {
                                                    selected_clips.remove(&clip.path);
                                                } else {
                                                    selected_clips.insert(clip.path.clone());
                                                }
                                                card_toggled = true;
                                            } else if clicked {
                                                *player_state = PlayerState::new(clip.path.clone());
                                            }

                                            ui.add_space(8.0);
                                            super::clip_card::clip_title(
                                                ui,
                                                theme,
                                                clip,
                                                &config.save_path,
                                            );

                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                m3_badge(
                                                    ui,
                                                    theme,
                                                    &clip.game_tag,
                                                    Some(theme.primary_container),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} MB",
                                                        clip.size_mb.max(0.0).round() as u64
                                                    ))
                                                    .size(11.0)
                                                    .color(theme.on_surface_variant),
                                                );
                                            });

                                            ui.add_space(8.0);
                                            super::clip_card::clip_card_actions(ui, theme, clip);
                                        });
                                    })
                                    .response;

                                let ctrl_held =
                                    ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
                                if !card_toggled
                                    && ctrl_held
                                    && ui.rect_contains_pointer(frame_resp.rect)
                                    && ui.input(|i| i.pointer.primary_clicked())
                                {
                                    if selected_clips.contains(&clip.path) {
                                        selected_clips.remove(&clip.path);
                                    } else {
                                        selected_clips.insert(clip.path.clone());
                                    }
                                }
                            });
                        }
                    });
            }

            ui.data_mut(|d| d.insert_temp(sel_id, selected_clips));

            ui.add_space(20.0);

            let mut game_list: Vec<String> = clips.iter().map(|c| c.game_tag.clone()).collect();
            game_list.sort();
            game_list.dedup();

            if !game_list.is_empty() {
                ui.label(
                    RichText::new("Game Playlists")
                        .size(16.0)
                        .strong()
                        .color(theme.on_surface),
                );
                ui.add_space(8.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                    for game in &game_list {
                        let count = clips.iter().filter(|c| c.game_tag == *game).count();
                        if m3_game_capsule(ui, theme, IconKind::Gamepad, game, count, false, None)
                            .clicked()
                        {
                            *selected_game_filter = Some(game.clone());
                            *active_tab = NavigationTab::Library;
                        }
                    }
                });
            }

            ui.add_space(20.0);
        });
}

/// Mutes/unmutes the microphone or desktop audio by editing the recorder's audio sources.
/// The previous device is remembered so unmuting restores it.
fn toggle_audio_source(
    ui: &egui::Ui,
    config: &mut Config,
    is_mic: bool,
    enable: bool,
    on_command: &impl Fn(ipc::Command),
) {
    let mem_id = egui::Id::NULL.with(if is_mic {
        "last_mic_device"
    } else {
        "last_output_device"
    });
    let field = if is_mic {
        &mut config.audio_input
    } else {
        &mut config.audio_output
    };
    if enable {
        let fallback = if is_mic {
            if cfg!(windows) {
                ""
            } else {
                "default_input"
            }
        } else {
            if cfg!(windows) {
                ""
            } else {
                "default_output"
            }
        };
        let restored: String = ui
            .data(|d| d.get_temp(mem_id))
            .unwrap_or_else(|| fallback.to_string());
        *field = restored;
    } else {
        if field.as_str() != "None" && !field.is_empty() {
            let prev = field.clone();
            ui.data_mut(|d| d.insert_temp(mem_id, prev));
        }
        *field = "None".into();
    }
    let _ = config.save();
    on_command(ipc::Command::ReloadConfig);
}

fn notice_banner(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    color: egui::Color32,
    icon: IconKind,
    text: &str,
    show_log: bool,
) {
    egui::Frame::NONE
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.5)))
        .corner_radius(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                m3_vector_icon(ui, icon, 16.0, color);
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.5).color(theme.on_surface)).wrap(),
                );
                if show_log {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if m3_small_button(ui, theme, "Open Log").clicked() {
                            let _ = open::that(crate::recorder::log_path());
                        }
                    });
                }
            });
        });
}

/// Compact "Game GPU → Encoder GPU" strip shown on the home page when dual GPU is on.
fn render_dual_gpu_strip(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    config: &Config,
    gpus: &[GpuDevice],
    status: Option<&ipc::StatusResponse>,
) {
    let report =
        crate::hardware::gpu::dual_gpu_report(gpus, &config.game_gpu, &config.gpu, &config.monitor);
    let live_card = status.map(|s| s.encode_card.clone()).unwrap_or_default();
    let ok = report.problems.is_empty();
    let accent = if ok {
        theme.success
    } else {
        egui::Color32::from_rgb(240, 180, 60)
    };

    egui::Frame::NONE
        .fill(theme.surface_container)
        .stroke(Stroke::new(1.0_f32, theme.outline_variant))
        .corner_radius(M3Shapes::MEDIUM)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                m3_vector_icon(ui, IconKind::Chip, 18.0, theme.primary);
                ui.add_space(4.0);
                ui.label(
                    RichText::new("DUAL GPU")
                        .size(11.0)
                        .strong()
                        .color(theme.outline),
                );
                ui.add_space(8.0);
                let game = report
                    .game_gpu
                    .as_ref()
                    .map(|g| g.short_name())
                    .unwrap_or_else(|| "not set".into());
                let enc = report
                    .encode_gpu
                    .as_ref()
                    .map(|g| g.short_name())
                    .unwrap_or_else(|| "not set".into());
                ui.label(
                    RichText::new(format!("{}: {}", "Game", game))
                        .size(12.5)
                        .strong()
                        .color(theme.on_surface),
                );
                ui.label(RichText::new(">").size(14.0).strong().color(accent));
                ui.label(
                    RichText::new(format!("{}: {}", "Record", enc))
                        .size(12.5)
                        .strong()
                        .color(theme.on_surface),
                );
                if !live_card.is_empty() {
                    ui.label(
                        RichText::new(format!("({} {})", "encoding on", live_card))
                            .size(11.0)
                            .color(theme.outline),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if ok { "READY" } else { "CHECK SETTINGS" };
                    live_pill(ui, theme, label, accent, false);
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_expressive_stat_card(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    icon: IconKind,
    title: &str,
    status_text: &str,
    is_active: bool,
    width: f32,
    on_click: impl FnOnce(),
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 68.0), egui::Sense::click());
    let hover = hover_t(ui, &resp);
    let active = ease_out(ui.ctx().animate_bool_with_time(
        resp.id.with("active"),
        is_active,
        FAST * 2.0,
    ));
    let press = ui.ctx().animate_bool_with_time(
        resp.id.with("press"),
        resp.is_pointer_button_down_on(),
        0.08,
    );

    // Slight lift on hover, slight sink on press.
    let rect = rect
        .translate(Vec2::new(0.0, -2.0 * hover + 1.5 * press))
        .shrink(press * 1.5);

    let idle_bg = lerp_color(
        theme.surface_container_high,
        theme.surface_container_highest,
        hover,
    );
    let bg = lerp_color(idle_bg, theme.primary_container, active);
    let border_color = lerp_color(
        lerp_color(theme.outline_variant, theme.outline, hover),
        theme.primary,
        active,
    );

    if hover > 0.01 {
        ui.painter().rect_filled(
            rect.translate(Vec2::new(0.0, 3.0)),
            M3Shapes::MEDIUM,
            egui::Color32::from_black_alpha((40.0 * hover) as u8),
        );
    }
    ui.painter().rect_filled(rect, M3Shapes::MEDIUM, bg);
    ui.painter().rect_stroke(
        rect,
        M3Shapes::MEDIUM,
        Stroke::new(1.0_f32 + 0.5 * active, border_color),
        egui::StrokeKind::Inside,
    );

    let icon_fg = lerp_color(theme.primary, theme.on_primary_container, active);
    draw_vector_icon(
        ui.painter(),
        egui::pos2(rect.min.x + 26.0, rect.center().y),
        20.0 + 1.5 * hover,
        icon,
        icon_fg,
    );

    let fg_title = lerp_color(theme.on_surface, theme.on_primary_container, active);
    ui.painter().text(
        egui::pos2(rect.min.x + 52.0, rect.center().y - 10.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        fg_title,
    );

    let fg_status = lerp_color(theme.outline, theme.primary, active);
    ui.painter().text(
        egui::pos2(rect.min.x + 52.0, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        status_text,
        FontId::proportional(11.0),
        fg_status,
    );

    if resp.clicked() {
        on_click();
    }
}
