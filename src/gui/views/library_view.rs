use eframe::egui::{self, Margin, RichText, Vec2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use crate::gui::components::button::{m3_danger_button, m3_outlined_button, m3_tonal_button};
use crate::gui::components::card::m3_card;
use crate::gui::components::confirm::request_delete_many;
use crate::gui::components::dropdown::m3_dropdown;
use crate::gui::components::header::m3_page_header;
use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::components::input::m3_search_input;
use crate::gui::components::motion::m3_switch_labeled;
use crate::gui::components::thumb::clip_thumbnail;
use crate::gui::theme::{M3Shapes, M3Typography, MonetTheme};
use crate::gui::views::player_view::PlayerState;

pub use crate::clip_index::{ClipMetadata, MediaKind};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum MediaKindFilter {
    #[default]
    All,
    Clips,
    Recordings,
}

#[allow(clippy::too_many_arguments)]
pub fn render_library(
    clips: &mut Vec<ClipMetadata>,
    last_refresh: &mut Instant,
    save_path: &PathBuf,
    search_query: &mut String,
    selected_game_filter: &mut Option<String>,
    player_state: &mut Option<PlayerState>,
    _replay_hotkey_str: &str,
    theme: &MonetTheme,
    ui: &mut egui::Ui,
) {
    render_library_with_mode(
        clips,
        last_refresh,
        save_path,
        search_query,
        selected_game_filter,
        player_state,
        theme,
        ui,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_favorites(
    clips: &mut Vec<ClipMetadata>,
    last_refresh: &mut Instant,
    save_path: &PathBuf,
    search_query: &mut String,
    selected_game_filter: &mut Option<String>,
    player_state: &mut Option<PlayerState>,
    theme: &MonetTheme,
    ui: &mut egui::Ui,
) {
    render_library_with_mode(
        clips,
        last_refresh,
        save_path,
        search_query,
        selected_game_filter,
        player_state,
        theme,
        ui,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_library_with_mode(
    clips: &mut Vec<ClipMetadata>,
    last_refresh: &mut Instant,
    save_path: &PathBuf,
    search_query: &mut String,
    selected_game_filter: &mut Option<String>,
    player_state: &mut Option<PlayerState>,
    theme: &MonetTheme,
    ui: &mut egui::Ui,
    force_favorites: bool,
) {
    refresh_clips(clips, last_refresh, save_path);

    let title = if force_favorites {
        "Favorites"
    } else {
        "All Clips"
    };
    m3_page_header(ui, theme, title, "", |ui| {
        if m3_tonal_button(ui, theme, "Open Folder").clicked() {
            let _ = open::that(save_path);
        }
        ui.add_space(8.0);
        if m3_outlined_button(ui, theme, "Refresh").clicked() {
            *last_refresh = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
        }
    });

    let fav_id = egui::Id::NULL.with("fclip_library_favorites_only");
    let mut favorites_only: bool = if force_favorites {
        true
    } else {
        ui.data(|d| d.get_temp(fav_id)).unwrap_or(false)
    };

    let date_id = egui::Id::NULL.with("fclip_library_date_range");
    let mut date_range: DateRange = ui.data(|d| d.get_temp(date_id)).unwrap_or_default();

    let all_tags = crate::notes::all_tags(save_path);
    let tag_id = egui::Id::NULL.with("fclip_library_tag_filter");
    let mut selected_tag: Option<String> = ui.data(|d| d.get_temp(tag_id));

    let mut game_counts: Vec<(String, usize)> = Vec::new();
    for clip in clips.iter() {
        if let Some(entry) = game_counts.iter_mut().find(|(g, _)| g == &clip.game_tag) {
            entry.1 += 1;
        } else {
            game_counts.push((clip.game_tag.clone(), 1));
        }
    }
    game_counts.sort_by(|a, b| a.0.cmp(&b.0));

    let current_game_label = match selected_game_filter.as_ref() {
        Some(game) => match game_counts.iter().find(|(g, _)| g == game) {
            Some((_, count)) => format!("{} ({})", game, count),
            None => game.clone(),
        },
        None => "All games".to_string(),
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 36.0;

        ui.allocate_ui_with_layout(
            Vec2::new(260.0, 36.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                m3_search_input(ui, theme, search_query, "Search clips...");
            },
        );

        ui.add_space(12.0);

        ui.label(
            RichText::new("Game")
                .size(12.5)
                .color(theme.on_surface_variant),
        );
        m3_dropdown(
            ui,
            theme,
            "fclip_library_game_box",
            current_game_label,
            220.0,
            |ui| {
                ui.selectable_value(selected_game_filter, None, "All games");
                for (game, count) in &game_counts {
                    ui.selectable_value(
                        selected_game_filter,
                        Some(game.clone()),
                        format!("{} ({})", game, count),
                    );
                }
            },
        );

        ui.add_space(12.0);

        ui.label(
            RichText::new("Date")
                .size(12.5)
                .color(theme.on_surface_variant),
        );
        m3_dropdown(
            ui,
            theme,
            "fclip_library_date_box",
            date_range.label(),
            140.0,
            |ui| {
                for range in DateRange::ALL {
                    ui.selectable_value(&mut date_range, range, range.label());
                }
            },
        );

        if !all_tags.is_empty() {
            ui.add_space(12.0);
            let current_tag_label = match selected_tag.as_ref() {
                Some(tag) => format!("#{}", tag),
                None => "Any tag".to_string(),
            };
            ui.label(
                RichText::new("Tag")
                    .size(12.5)
                    .color(theme.on_surface_variant),
            );
            m3_dropdown(
                ui,
                theme,
                "fclip_library_tag_box",
                current_tag_label,
                140.0,
                |ui| {
                    ui.selectable_value(&mut selected_tag, None, "Any tag");
                    for tag in &all_tags {
                        ui.selectable_value(
                            &mut selected_tag,
                            Some(tag.clone()),
                            format!("#{}", tag),
                        );
                    }
                },
            );
        }

        ui.add_space(12.0);

        m3_switch_labeled(ui, theme, &mut favorites_only, "Favorites only");
    });

    ui.data_mut(|d| d.insert_temp(fav_id, favorites_only));
    ui.data_mut(|d| d.insert_temp(date_id, date_range));
    ui.data_mut(|d| d.insert_temp(tag_id, selected_tag.clone()));
    ui.add_space(10.0);

    let sort_id = egui::Id::NULL.with("fclip_library_sort");
    let mut sort: SortBy = ui.data(|d| d.get_temp(sort_id)).unwrap_or_default();

    let kind_id = egui::Id::NULL.with("fclip_library_kind_filter");
    let mut kind_filter: MediaKindFilter = ui.data(|d| d.get_temp(kind_id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.selectable_value(&mut kind_filter, MediaKindFilter::All, "All");
        ui.selectable_value(&mut kind_filter, MediaKindFilter::Clips, "Clips");
        ui.selectable_value(&mut kind_filter, MediaKindFilter::Recordings, "Recordings");
    });
    ui.data_mut(|d| d.insert_temp(kind_id, kind_filter));
    ui.add_space(6.0);

    let mut filtered_clips: Vec<&ClipMetadata> = clips
        .iter()
        .filter(|c| {
            match kind_filter {
                MediaKindFilter::All => {}
                MediaKindFilter::Clips => {
                    if c.kind != MediaKind::Clip {
                        return false;
                    }
                }
                MediaKindFilter::Recordings => {
                    if c.kind != MediaKind::Recording {
                        return false;
                    }
                }
            }
            if favorites_only && !crate::favorites::is_favorite(save_path, &c.path) {
                return false;
            }
            if let Some(ref sel_game) = selected_game_filter {
                if &c.game_tag != sel_game {
                    return false;
                }
            }
            if !date_range.contains(c.modified_time) {
                return false;
            }
            let notes = crate::notes::get(save_path, &c.path);
            if let Some(ref tag) = selected_tag {
                if !notes.tags.iter().any(|t| t == tag) {
                    return false;
                }
            }
            if !search_query.trim().is_empty() {
                let query = search_query.to_lowercase();
                let q_tag = query.trim_start_matches('#');
                let matches_name = c.name.to_lowercase().contains(&query);
                let matches_game = c.game_tag.to_lowercase().contains(&query);
                let matches_note = notes.note.to_lowercase().contains(&query);
                let matches_tags = notes.tags.iter().any(|t| {
                    t.to_lowercase().contains(&query)
                        || (!q_tag.is_empty() && t.to_lowercase().contains(q_tag))
                });
                if !matches_name && !matches_game && !matches_note && !matches_tags {
                    return false;
                }
            }
            true
        })
        .collect();
    sort.apply(&mut filtered_clips);

    ui.horizontal(|ui| {
        let selecting = super::merge_bar::is_selecting();
        super::merge_bar::render_bar(ui, theme, clips, &filtered_clips, save_path);
        if selecting {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            m3_dropdown(
                ui,
                theme,
                "fclip_library_sort_box",
                sort.label(),
                200.0,
                |ui| {
                    for option in SortBy::ALL {
                        ui.selectable_value(&mut sort, option, option.label());
                    }
                },
            );
            ui.label(
                RichText::new("Sort")
                    .size(12.5)
                    .color(theme.on_surface_variant),
            );
        });
    });
    ui.data_mut(|d| d.insert_temp(sort_id, sort));
    ui.add_space(10.0);

    let sel_id = egui::Id::NULL.with("fclip_library_selected_clips");
    let mut selected_clips: HashSet<PathBuf> = ui.data(|d| d.get_temp(sel_id)).unwrap_or_default();

    if !ui.ctx().egui_wants_keyboard_input() {
        let (select_all, delete_pressed) = ui.input(|i| {
            (
                (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::A),
                i.key_pressed(egui::Key::Delete),
            )
        });
        if select_all {
            for c in &filtered_clips {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                    });
                });
            });
        ui.add_space(10.0);
    }

    let mut to_play: Option<PathBuf> = None;

    if filtered_clips.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            ui.label(M3Typography::body_medium(
                if clips.is_empty() {
                    "No clips"
                } else {
                    "No matches"
                },
                theme.on_surface_variant,
            ));
        });
    } else {
        egui::ScrollArea::vertical()
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: egui::scroll_area::DragScroll::Never,
                ..Default::default()
            })
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let item_width = 250.0;
                let spacing = 16.0;
                let available_width = ui.available_width();
                let mut columns =
                    ((available_width + spacing) / (item_width + spacing)).floor() as usize;
                if columns == 0 {
                    columns = 1;
                }

                egui::Grid::new("clips_m3_grid")
                    .spacing(Vec2::splat(spacing))
                    .min_col_width(item_width)
                    .max_col_width(item_width)
                    .show(ui, |ui| {
                        for (idx, clip) in filtered_clips.iter().enumerate() {
                            if idx > 0 && idx % columns == 0 {
                                ui.end_row();
                            }

                            ui.allocate_ui(Vec2::new(item_width, 320.0), |ui| {
                                let mut card_toggled = false;
                                let card_resp = m3_card(ui, theme, |ui| {
                                    ui.set_width(item_width - 32.0);
                                    ui.vertical(|ui| {
                                        let thumb_w = item_width - 32.0;
                                        let thumb_height = thumb_w * 0.5625;
                                        let thumb_rect = egui::Rect::from_min_size(
                                            ui.cursor().min,
                                            Vec2::new(thumb_w, thumb_height),
                                        );
                                        let clicked = clip_thumbnail(
                                            ui,
                                            theme,
                                            clip,
                                            Vec2::new(thumb_w, thumb_height),
                                            save_path,
                                        );
                                        if super::merge_bar::is_selecting() {
                                            super::merge_bar::paint_selection(
                                                ui, theme, thumb_rect, &clip.path,
                                            );
                                            if clicked {
                                                super::merge_bar::toggle(&clip.path);
                                            }
                                        } else {
                                            let is_selected = selected_clips.contains(&clip.path);
                                            let is_hovered = ui.rect_contains_pointer(thumb_rect);
                                            let mut checkbox_clicked = false;
                                            if is_selected || is_hovered {
                                                let cb_rect = egui::Rect::from_min_size(
                                                    thumb_rect.min + Vec2::splat(8.0),
                                                    Vec2::splat(22.0),
                                                );
                                                let cb_resp = ui
                                                    .interact(
                                                        cb_rect,
                                                        ui.scope_id()
                                                            .with(("clip_sel_cb", &clip.path)),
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
                                                        egui::Stroke::new(1.5_f32, theme.primary),
                                                        egui::StrokeKind::Inside,
                                                    );
                                                    let c = cb_rect.center();
                                                    let stroke = egui::Stroke::new(
                                                        2.0_f32,
                                                        theme.on_primary,
                                                    );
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
                                                        egui::Stroke::new(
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
                                                to_play = Some(clip.path.clone());
                                            }
                                        }

                                        ui.add_space(8.0);

                                        super::clip_card::clip_title(ui, theme, clip, save_path);

                                        ui.add_space(2.0);

                                        super::clip_card::clip_notes(ui, theme, clip, save_path);

                                        ui.add_space(2.0);

                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&clip.created_str)
                                                    .size(11.0)
                                                    .color(theme.on_surface_variant),
                                            );
                                            ui.label(
                                                RichText::new("-")
                                                    .size(10.0)
                                                    .color(theme.outline_variant),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} MB",
                                                    clip.size_mb.max(0.0).round() as u64
                                                ))
                                                .size(11.0)
                                                .color(theme.on_surface_variant),
                                            );
                                        });

                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        super::clip_card::clip_card_actions(ui, theme, clip);
                                    });
                                })
                                .response;

                                let ctrl_held =
                                    ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
                                if !super::merge_bar::is_selecting()
                                    && !card_toggled
                                    && ctrl_held
                                    && ui.rect_contains_pointer(card_resp.rect)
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
            });

        if let Some(p) = to_play {
            *player_state = PlayerState::new(p);
        }
    }

    ui.data_mut(|d| d.insert_temp(sel_id, selected_clips));
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum DateRange {
    #[default]
    AnyTime,
    Today,
    Last7Days,
    Last30Days,
    ThisYear,
}

impl DateRange {
    const ALL: [DateRange; 5] = [
        DateRange::AnyTime,
        DateRange::Today,
        DateRange::Last7Days,
        DateRange::Last30Days,
        DateRange::ThisYear,
    ];

    fn label(self) -> &'static str {
        match self {
            DateRange::AnyTime => "Any time",
            DateRange::Today => "Today",
            DateRange::Last7Days => "Last 7 days",
            DateRange::Last30Days => "Last 30 days",
            DateRange::ThisYear => "This year",
        }
    }

    fn contains(self, time: SystemTime) -> bool {
        use chrono::Datelike;
        let now = chrono::Local::now();
        let clip_dt: chrono::DateTime<chrono::Local> = time.into();
        match self {
            DateRange::AnyTime => true,
            DateRange::Today => clip_dt.date_naive() == now.date_naive(),
            DateRange::Last7Days => clip_dt >= now - chrono::Duration::days(7),
            DateRange::Last30Days => clip_dt >= now - chrono::Duration::days(30),
            DateRange::ThisYear => clip_dt.year() == now.year(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum SortBy {
    #[default]
    Newest,
    Oldest,
    Largest,
    Longest,
    Name,
}

impl SortBy {
    const ALL: [SortBy; 5] = [
        SortBy::Newest,
        SortBy::Oldest,
        SortBy::Largest,
        SortBy::Longest,
        SortBy::Name,
    ];

    fn label(self) -> &'static str {
        match self {
            SortBy::Newest => "Newest first",
            SortBy::Oldest => "Oldest first",
            SortBy::Largest => "Largest first",
            SortBy::Longest => "Longest first",
            SortBy::Name => "Name",
        }
    }

    fn apply(self, clips: &mut [&ClipMetadata]) {
        match self {
            SortBy::Newest => clips.sort_by_key(|c| std::cmp::Reverse(c.modified_time)),
            SortBy::Oldest => clips.sort_by_key(|a| a.modified_time),
            SortBy::Largest => clips.sort_by(|a, b| b.size_mb.total_cmp(&a.size_mb)),
            SortBy::Longest => clips.sort_by(|a, b| b.duration_secs.total_cmp(&a.duration_secs)),
            SortBy::Name => clips.sort_by_key(|c| c.name.to_lowercase()),
        }
    }
}

/// Copies the latest clip list from the background index (cheap; never touches the disk).
/// Setting `last_refresh` into the past asks the index to rescan right away.
pub fn refresh_clips(
    clips: &mut Vec<ClipMetadata>,
    last_refresh: &mut Instant,
    save_path: &std::path::Path,
) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEEN: AtomicU64 = AtomicU64::new(u64::MAX);

    let index = crate::clip_index::index();
    if last_refresh.elapsed() > Duration::from_secs(5) {
        *last_refresh = Instant::now();
        index.refresh();
    }
    if let Some((generation, list)) = index.poll(save_path, SEEN.load(Ordering::Relaxed)) {
        SEEN.store(generation, Ordering::Relaxed);
        *clips = list;
    }
}

pub fn render_sessions(
    save_path: &PathBuf,
    search_query: &mut String,
    selected_game_filter: &mut Option<String>,
    player_state: &mut Option<PlayerState>,
    theme: &MonetTheme,
    ui: &mut egui::Ui,
) {
    use crate::capture_state::SessionLifecycle;
    use crate::gui::components::chip::m3_badge;
    use crate::session::SessionStore;

    m3_page_header(ui, theme, "Gaming Sessions", "", |ui| {
        if m3_tonal_button(ui, theme, "Open Folder").clicked() {
            let _ = open::that(save_path);
        }
    });

    let mut store = SessionStore::load(save_path);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(260.0, 36.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                m3_search_input(ui, theme, search_query, "Search sessions...");
            },
        );
        ui.add_space(12.0);
        let mut games: Vec<String> = store.sessions.iter().map(|s| s.game.clone()).collect();
        games.sort();
        games.dedup();
        let label = selected_game_filter
            .clone()
            .unwrap_or_else(|| "All games".to_string());
        m3_dropdown(ui, theme, "fclip_sessions_game_box", label, 200.0, |ui| {
            ui.selectable_value(selected_game_filter, None, "All games");
            for g in &games {
                ui.selectable_value(selected_game_filter, Some(g.clone()), g);
            }
        });
    });

    ui.add_space(14.0);

    let q = search_query.trim().to_lowercase();
    let mut indices: Vec<usize> = store
        .sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            if let Some(gf) = selected_game_filter {
                if &s.game != gf {
                    return false;
                }
            }
            if !q.is_empty() && !s.game.to_lowercase().contains(&q) {
                return false;
            }
            true
        })
        .map(|(i, _)| i)
        .collect();
    indices.sort_by(|&a, &b| {
        store.sessions[b]
            .started_at
            .cmp(&store.sessions[a].started_at)
    });

    if indices.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(
                RichText::new("No gaming sessions recorded yet")
                    .size(16.0)
                    .strong()
                    .color(theme.on_surface),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Start a session recording or enable Auto-record sessions in Settings.",
                )
                .size(13.0)
                .color(theme.on_surface_variant),
            );
        });
        return;
    }

    let expanded_id = egui::Id::NULL.with("fclip_expanded_session_id");
    let mut expanded: Option<String> = ui.data(|d| d.get_temp(expanded_id));
    let mut open_path: Option<PathBuf> = None;
    let mut delete_id: Option<String> = None;
    let mut toggle_fav_id: Option<String> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            for idx in indices {
                let s = &store.sessions[idx];
                let sid = s.id.clone();
                let is_expanded = expanded.as_deref() == Some(sid.as_str());
                let dt: chrono::DateTime<chrono::Local> = s.started_at.into();
                let date_str = dt.format("%b %d, %Y  %H:%M").to_string();
                let dur_str = crate::clip_index::format_duration(s.duration_secs);
                let size_str = s
                    .recording_path
                    .as_ref()
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map(|m| format!("{:.1} MB", m.len() as f64 / 1024.0 / 1024.0))
                    .unwrap_or_else(|| "—".to_string());

                m3_card(ui, theme, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&s.game)
                                        .size(16.0)
                                        .strong()
                                        .color(theme.on_surface),
                                );
                                ui.add_space(8.0);
                                let (status_lbl, bg) = match s.status {
                                    SessionLifecycle::Recording => {
                                        ("RECORDING", theme.error_container)
                                    }
                                    SessionLifecycle::Completed => {
                                        ("Completed", theme.primary_container)
                                    }
                                    SessionLifecycle::Failed => ("Failed", theme.error_container),
                                    _ => (s.status.as_str(), theme.surface_container_high),
                                };
                                m3_badge(ui, theme, status_lbl, Some(bg));
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{}  •  {}  •  {}  •  {} clips  •  {} markers",
                                    date_str,
                                    dur_str,
                                    size_str,
                                    s.clip_paths.len(),
                                    s.markers.len()
                                ))
                                .size(12.5)
                                .color(theme.on_surface_variant),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if m3_danger_button(ui, theme, "Delete").clicked() {
                                delete_id = Some(sid.clone());
                            }
                            if let Some(ref rec_path) = s.recording_path {
                                if rec_path.is_file()
                                    && m3_tonal_button(ui, theme, "Open Editor").clicked()
                                {
                                    open_path = Some(rec_path.clone());
                                }
                            }
                            if m3_outlined_button(
                                ui,
                                theme,
                                if is_expanded {
                                    "Hide Details"
                                } else {
                                    "Highlights"
                                },
                            )
                            .clicked()
                            {
                                expanded = if is_expanded { None } else { Some(sid.clone()) };
                            }
                            let star_lbl = if s.favorite { "★" } else { "☆" };
                            if m3_outlined_button(ui, theme, star_lbl).clicked() {
                                toggle_fav_id = Some(sid.clone());
                            }
                        });
                    });

                    if is_expanded {
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(8.0);
                        if s.clip_paths.is_empty() && s.markers.is_empty() {
                            ui.label(
                                RichText::new("No clips or markers recorded in this session.")
                                    .size(12.5)
                                    .color(theme.on_surface_variant),
                            );
                        } else {
                            for clip_p in &s.clip_paths {
                                ui.horizontal(|ui| {
                                    let cname = clip_p
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string();
                                    ui.label(RichText::new(format!("Clip: {}", cname)).size(12.5));
                                    if clip_p.is_file()
                                        && m3_tonal_button(ui, theme, "Open").clicked()
                                    {
                                        open_path = Some(clip_p.clone());
                                    }
                                });
                            }
                            for m in &s.markers {
                                let ts = crate::clip_index::format_duration(m.t_secs);
                                ui.label(
                                    RichText::new(format!(
                                        "Marker at {}{}",
                                        ts,
                                        m.label
                                            .as_deref()
                                            .map(|l| format!(" — {}", l))
                                            .unwrap_or_default()
                                    ))
                                    .size(12.0)
                                    .color(theme.on_surface_variant),
                                );
                            }
                        }
                    }
                });
                ui.add_space(8.0);
            }
        });

    ui.data_mut(|d| d.insert_temp(expanded_id, expanded));

    if let Some(fid) = toggle_fav_id {
        if let Err(e) = SessionStore::toggle_favorite_tx(save_path, &fid) {
            eprintln!("fclip: failed to toggle favorite for {fid}: {e}");
        }
    }
    if let Some(did) = delete_id {
        // Deleting a session removes the session record and its session video,
        // NEVER destroying independently saved clips!
        if let Some(removed) = store.delete_session(&did) {
            if let Some(rec_p) = removed.recording_path {
                let _ = trash::delete(&rec_p);
            }
            if let Err(e) = SessionStore::delete_session_tx(save_path, &did) {
                eprintln!("fclip: failed to delete session {did}: {e}");
            }
        }
    }
    if let Some(p) = open_path {
        if let Some(mut old) = player_state.take() {
            old.stop();
        }
        *player_state = PlayerState::new(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_range_contains() {
        let now = SystemTime::now();
        assert!(DateRange::AnyTime.contains(now));
        assert!(DateRange::Today.contains(now));
        assert!(DateRange::Last7Days.contains(now));
        assert!(DateRange::Last30Days.contains(now));
        assert!(DateRange::ThisYear.contains(now));

        let now_dt = chrono::Local::now();

        let two_days_ago: SystemTime = (now_dt - chrono::Duration::days(2)).into();
        assert!(DateRange::AnyTime.contains(two_days_ago));
        assert!(!DateRange::Today.contains(two_days_ago));
        assert!(DateRange::Last7Days.contains(two_days_ago));
        assert!(DateRange::Last30Days.contains(two_days_ago));

        let ten_days_ago: SystemTime = (now_dt - chrono::Duration::days(10)).into();
        assert!(!DateRange::Last7Days.contains(ten_days_ago));
        assert!(DateRange::Last30Days.contains(ten_days_ago));

        let forty_five_days_ago: SystemTime = (now_dt - chrono::Duration::days(45)).into();
        assert!(!DateRange::Last30Days.contains(forty_five_days_ago));

        let last_year: SystemTime = (now_dt - chrono::Duration::days(400)).into();
        assert!(!DateRange::ThisYear.contains(last_year));
    }
}
