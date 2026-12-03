//! Trim timeline: a filmstrip of the clip with draggable In/Out handles and a playhead.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Vec2,
};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::engine::{PlayerState, TimelineDragTarget};
use super::format_time;
use super::overlays::OverlayKind;
use crate::gui::components::button::{m3_small_button, m3_small_button_colored};
use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::components::motion::{ease_out, lerp_color, FAST};
use crate::gui::theme::MonetTheme;

pub const WAVEFORM_BUCKETS: usize = 512;

/// Background-extracted, cached audio waveform peaks for a video.
pub struct AudioWaveform {
    peaks: Arc<Mutex<Vec<f32>>>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for AudioWaveform {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl AudioWaveform {
    pub fn start(video: &Path) -> Self {
        let peaks = Arc::new(Mutex::new(Vec::new()));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let out_peaks = peaks.clone();
        let cancel_flag = cancel.clone();
        let video = video.to_path_buf();

        std::thread::Builder::new()
            .name("fclip-waveform".into())
            .spawn(move || {
                use std::io::Read;
                let Some(cache_file) = waveform_cache_file(&video) else {
                    return;
                };
                if let Ok(bytes) = std::fs::read(&cache_file) {
                    if bytes.len() == WAVEFORM_BUCKETS * 4 {
                        let loaded: Vec<f32> = bytes
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| f32::from_le_bytes(*c))
                            .collect();
                        if let Ok(mut guard) = out_peaks.lock() {
                            *guard = loaded;
                        }
                        return;
                    }
                }

                let Ok(mut child) = std::process::Command::new("ffmpeg")
                    .args(["-v", "error", "-i"])
                    .arg(&video)
                    .args(["-vn", "-ac", "1", "-ar", "8000", "-f", "f32le", "-"])
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                else {
                    return;
                };

                let Some(mut stdout) = child.stdout.take() else {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                };

                // Stream stdout in bounded chunks so multi-hour recordings never OOM.
                let mut raw_peaks = Vec::with_capacity(4096);
                let mut buf = [0u8; 32768];
                let mut leftover = [0u8; 4];
                let mut leftover_len = 0usize;
                let mut chunk_max = 0.0_f32;
                let mut chunk_samples = 0usize;
                const SAMPLES_PER_SUBBUCKET: usize = 256;

                loop {
                    if cancel_flag.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return;
                    }
                    let Ok(n) = stdout.read(&mut buf) else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    let mut i = 0;
                    if leftover_len > 0 {
                        while leftover_len < 4 && i < n {
                            leftover[leftover_len] = buf[i];
                            leftover_len += 1;
                            i += 1;
                        }
                        if leftover_len == 4 {
                            let s = f32::from_le_bytes(leftover).abs();
                            if s.is_finite() && s > chunk_max {
                                chunk_max = s;
                            }
                            chunk_samples += 1;
                            if chunk_samples >= SAMPLES_PER_SUBBUCKET {
                                raw_peaks.push(chunk_max);
                                chunk_max = 0.0;
                                chunk_samples = 0;
                            }
                            leftover_len = 0;
                        }
                    }
                    while i + 4 <= n {
                        let s =
                            f32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]).abs();
                        if s.is_finite() && s > chunk_max {
                            chunk_max = s;
                        }
                        chunk_samples += 1;
                        if chunk_samples >= SAMPLES_PER_SUBBUCKET {
                            raw_peaks.push(chunk_max);
                            chunk_max = 0.0;
                            chunk_samples = 0;
                        }
                        i += 4;
                    }
                    while i < n {
                        leftover[leftover_len] = buf[i];
                        leftover_len += 1;
                        i += 1;
                    }
                }
                if chunk_samples > 0 {
                    raw_peaks.push(chunk_max);
                }

                let status = child.wait();
                if cancel_flag.load(std::sync::atomic::Ordering::Relaxed)
                    || !status.map(|s| s.success()).unwrap_or(false)
                    || raw_peaks.is_empty()
                {
                    return;
                }

                let mut buckets = Vec::with_capacity(WAVEFORM_BUCKETS);
                let mut max_peak = 0.001_f32;
                for b in 0..WAVEFORM_BUCKETS {
                    let start = (b * raw_peaks.len()) / WAVEFORM_BUCKETS;
                    let end = (((b + 1) * raw_peaks.len()) / WAVEFORM_BUCKETS).max(start + 1);
                    let peak = raw_peaks[start..end.min(raw_peaks.len())]
                        .iter()
                        .copied()
                        .fold(0.0_f32, f32::max);
                    if peak > max_peak {
                        max_peak = peak;
                    }
                    buckets.push(peak);
                }
                for p in &mut buckets {
                    *p = (*p / max_peak).clamp(0.0, 1.0);
                }

                if let Some(parent) = cache_file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let mut raw = Vec::with_capacity(buckets.len() * 4);
                for &p in &buckets {
                    raw.extend_from_slice(&p.to_le_bytes());
                }
                let _ = std::fs::write(&cache_file, raw);

                if let Ok(mut guard) = out_peaks.lock() {
                    *guard = buckets;
                }
            })
            .ok();

        Self { peaks, cancel }
    }

    pub fn peaks(&self) -> Vec<f32> {
        self.peaks.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

fn waveform_cache_file(video: &Path) -> Option<PathBuf> {
    Some(cache_dir(video).with_extension("peaks"))
}

pub const FRAMES: usize = 24;

/// What a mark on the timeline stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MarkSource {
    /// Set with the marker hotkey.
    Marker,
    /// A kill the game reported while recording.
    Kill,
}

impl MarkSource {
    pub fn color(self, theme: &MonetTheme) -> Color32 {
        match self {
            MarkSource::Marker => theme.tertiary,
            MarkSource::Kill => theme.error,
        }
    }
}

/// Every mark of the clip, in seconds, in time order.
pub fn all_marks(state: &PlayerState) -> Vec<(f64, MarkSource)> {
    use crate::markers::MarkKind;
    let mut v: Vec<(f64, MarkSource)> = state
        .markers
        .iter()
        .map(|m| {
            (
                m.t,
                if m.kind == MarkKind::Kill {
                    MarkSource::Kill
                } else {
                    MarkSource::Marker
                },
            )
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// Chip for a kill: crosshair and time.
fn kill_chip(ui: &mut egui::Ui, theme: &MonetTheme, time: &str) -> egui::Response {
    use crate::gui::components::motion::hover_t;
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(time.to_string(), font, theme.error);
    let size = Vec2::new(
        galley.size().x + 40.0,
        ui.spacing().interact_size.y.clamp(26.0, 30.0),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let h = hover_t(ui, &resp);
    let p = ui.painter();
    p.rect_filled(
        rect,
        rect.height() / 2.0,
        lerp_color(
            theme.surface_container_highest,
            theme.error_container,
            0.35 + h * 0.4,
        ),
    );
    p.rect_stroke(
        rect,
        rect.height() / 2.0,
        Stroke::new(
            1.0_f32,
            lerp_color(theme.outline_variant, theme.error, 0.5 + h * 0.5),
        ),
        egui::StrokeKind::Middle,
    );
    draw_vector_icon(
        p,
        Pos2::new(rect.left() + 16.0, rect.center().y),
        15.0,
        IconKind::Crosshair,
        theme.error,
    );
    p.galley(
        Pos2::new(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme.error,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Row under the timeline: a chip per marker (click to jump).
pub fn render_marker_bar(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    state: &mut PlayerState,
) -> Option<Duration> {
    let mut seek = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_space(10.0);
        for (m, source) in all_marks(state) {
            let time = format_time(Duration::from_secs_f64(m));
            let resp = match source {
                MarkSource::Kill => kill_chip(ui, theme, &time).on_hover_text("Kill"),
                MarkSource::Marker => {
                    m3_small_button_colored(ui, theme, &time, source.color(theme))
                        .on_hover_text("Your marker")
                }
            };
            if resp.clicked() {
                seek = Some(Duration::from_secs_f64(m));
            }
        }
    });
    seek
}

/// Builds ffmpeg arguments for extracting one filmstrip preview frame.
pub fn build_filmstrip_args(
    seek_seconds: f64,
    video: &Path,
    out: &Path,
    vaapi_device: Option<&str>,
    keyframes_only: bool,
) -> Vec<String> {
    let mut args = vec!["-nostdin".into(), "-loglevel".into(), "error".into()];
    if let Some(device) = vaapi_device {
        args.extend([
            "-hwaccel".into(),
            "vaapi".into(),
            "-hwaccel_device".into(),
            device.into(),
        ]);
    }
    if keyframes_only {
        args.extend(["-skip_frame".into(), "nokey".into()]);
    }
    args.extend([
        "-threads".into(),
        "2".into(),
        "-ss".into(),
        format!("{:.2}", seek_seconds),
        "-i".into(),
        video.to_string_lossy().to_string(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        "scale=-2:120".into(),
        "-y".into(),
        out.to_string_lossy().to_string(),
    ]);
    args
}

/// Small preview frames along the clip, extracted in the background.
pub struct Filmstrip {
    frames: Arc<Mutex<Vec<Option<PathBuf>>>>,
}

impl Filmstrip {
    pub fn start(video: &Path, duration: f64) -> Self {
        let frames = Arc::new(Mutex::new(vec![None; FRAMES]));
        let dir = cache_dir(video);
        let slots = Arc::clone(&frames);
        let video = video.to_path_buf();
        std::thread::spawn(move || {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                eprintln!(
                    "fclip: failed to create filmstrip cache directory {}: {e}",
                    dir.display()
                );
            }
            let mut vaapi = super::engine::preferred_vaapi_node();
            for i in 0..FRAMES {
                if !video.exists() {
                    break;
                }
                let out = dir.join(format!("{:02}.jpg", i));
                if !out.exists() {
                    let t = (i as f64 + 0.5) * duration / FRAMES as f64;
                    let mut success = false;
                    if let Some(node) = vaapi.as_deref() {
                        let args = build_filmstrip_args(t, &video, &out, Some(node), true);
                        let mut cmd = crate::utils::ffmpeg_cmd();
                        cmd.args(&args)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::piped());
                        #[cfg(unix)]
                        {
                            use std::os::unix::process::CommandExt;
                            unsafe {
                                cmd.pre_exec(|| {
                                    libc::nice(10);
                                    Ok(())
                                });
                            }
                        }
                        if let Ok(output) = cmd.output() {
                            if output.status.success() && out.exists() {
                                success = true;
                            } else {
                                vaapi = None;
                            }
                        } else {
                            vaapi = None;
                        }
                    }
                    if !success && !out.exists() {
                        // Past the last keyframe a keyframes-only decode yields
                        // nothing, so retry that frame with a full decode.
                        for keyframes_only in [true, false] {
                            let args = build_filmstrip_args(t, &video, &out, None, keyframes_only);
                            let mut cmd = crate::utils::ffmpeg_cmd();
                            cmd.args(&args)
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::piped());
                            #[cfg(unix)]
                            {
                                use std::os::unix::process::CommandExt;
                                unsafe {
                                    cmd.pre_exec(|| {
                                        libc::nice(10);
                                        Ok(())
                                    });
                                }
                            }
                            match cmd.output() {
                                Ok(output) if output.status.success() && out.exists() => break,
                                Ok(output) => {
                                    let err = String::from_utf8_lossy(&output.stderr);
                                    if !keyframes_only && !err.trim().is_empty() {
                                        eprintln!("fclip: ffmpeg filmstrip frame {i} failed for {}: {err}", video.display());
                                    }
                                }
                                Err(e) => {
                                    eprintln!("fclip: failed to execute ffmpeg for filmstrip frame {i} ({}): {e}", video.display());
                                    break;
                                }
                            }
                        }
                    }
                }
                if out.exists() {
                    if let Ok(mut f) = slots.lock() {
                        f[i] = Some(out);
                    }
                }
            }
        });
        Self { frames }
    }

    pub fn frames(&self) -> Vec<Option<PathBuf>> {
        self.frames.lock().map(|f| f.clone()).unwrap_or_default()
    }
}

/// ~/.cache/fclip/filmstrip/<hash of path, size and mtime>
fn cache_dir(video: &Path) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    video.hash(&mut h);
    if let Ok(m) = std::fs::metadata(video) {
        m.len().hash(&mut h);
        m.modified().ok().hash(&mut h);
    }
    let base = directories::BaseDirs::new()
        .map(|d| d.cache_dir().to_path_buf())
        .unwrap_or_else(std::env::temp_dir);
    // v2: 24 frames at 120 px (older caches had 12 at 72 px).
    base.join("fclip")
        .join("filmstrip-v2")
        .join(format!("{:016x}", h.finish()))
}

/// Picks a clean ruler tick interval (in seconds) for the visible span.
pub fn adaptive_tick_interval(view_span_secs: f32) -> f32 {
    let candidates = [
        0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0,
    ];
    let target = (view_span_secs / 8.0).max(0.25);
    *candidates.iter().find(|&&c| c >= target).unwrap_or(&600.0)
}

/// Converts a timestamp in seconds to an X coordinate in `[strip.left(), strip.right()]`
/// given `dur`, `zoom`, and `scroll` (0.0..=1.0).
pub fn time_to_x(secs: f32, dur: f32, zoom: f32, scroll: f32, left: f32, width: f32) -> f32 {
    let span = (dur / zoom.max(1.0)).max(0.05);
    let view_start = scroll * dur;
    left + ((secs - view_start) / span) * width
}

/// Converts an X coordinate in `strip` back to seconds in `[0.0, dur]`.
pub fn x_to_time(x: f32, dur: f32, zoom: f32, scroll: f32, left: f32, width: f32) -> f32 {
    let span = (dur / zoom.max(1.0)).max(0.05);
    let view_start = scroll * dur;
    (view_start + ((x - left) / width.max(1.0)) * span).clamp(0.0, dur)
}

/// Draws the timeline and returns a seek target when the user scrubs or drags a handle.
pub fn render_timeline(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    state: &mut PlayerState,
) -> Option<Duration> {
    let mut seek = None;
    let width = ui.available_width().min(ui.clip_rect().width()).max(200.0);
    let strip_h = state.timeline_height.clamp(64.0, 220.0);
    let ruler_h = 18.0;

    let num_overlays = state.export.overlays.len();
    let lane_h = 16.0;
    let lane_gap = 4.0;
    let lanes_total_h = if num_overlays > 0 {
        num_overlays as f32 * (lane_h + lane_gap) + 4.0
    } else {
        0.0
    };

    let (outer, _) = ui.allocate_exact_size(
        Vec2::new(width, ruler_h + strip_h + 24.0 + lanes_total_h),
        Sense::hover(),
    );
    let ruler_rect = Rect::from_min_size(
        outer.min + Vec2::new(10.0, 0.0),
        Vec2::new(width - 20.0, ruler_h),
    );
    let strip = Rect::from_min_size(
        outer.min + Vec2::new(10.0, ruler_h + 4.0),
        Vec2::new(width - 20.0, strip_h - 8.0),
    );
    let resp = ui.interact(
        strip.expand2(Vec2::new(10.0, 6.0)),
        ui.scope_id().with("trim_timeline"),
        Sense::click_and_drag(),
    );

    let dur = state.duration.as_secs_f32().max(0.1);
    // Handle cursor-centered zoom (scroll wheel over timeline).
    if resp.hovered() {
        let scroll_delta = ui.input(|i| i.smooth_scroll_delta);
        if scroll_delta.y.abs() > 1.0 {
            let factor = (1.0 + scroll_delta.y * 0.0025).clamp(0.85, 1.15);
            let cursor_frac = ui
                .input(|i| i.pointer.hover_pos())
                .map(|p| ((p.x - strip.left()) / strip.width().max(1.0)).clamp(0.0, 1.0))
                .unwrap_or(0.5);
            state.zoom_timeline_at(factor, cursor_frac);
        }
    }

    let zoom = state.timeline_zoom.max(1.0);
    let scroll = state.timeline_scroll;
    let x_of = |secs: f32| time_to_x(secs, dur, zoom, scroll, strip.left(), strip.width());
    let secs_of = |x: f32| x_to_time(x, dur, zoom, scroll, strip.left(), strip.width());

    // Adaptive time ruler
    let view_span = dur / zoom;
    let view_start = scroll * dur;
    let view_end = (view_start + view_span).min(dur);
    let tick_step = adaptive_tick_interval(view_span);
    let first_tick = (view_start / tick_step).floor() * tick_step;
    let ruler_painter = ui.painter();
    let mut t_tick = first_tick;
    while t_tick <= view_end + 0.001 {
        if t_tick >= view_start - 0.001 {
            let tx = x_of(t_tick);
            if tx >= ruler_rect.left() - 2.0 && tx <= ruler_rect.right() + 2.0 {
                ruler_painter.line_segment(
                    [
                        Pos2::new(tx, ruler_rect.bottom() - 5.0),
                        Pos2::new(tx, ruler_rect.bottom()),
                    ],
                    Stroke::new(1.0, theme.outline_variant),
                );
                let label = format_time(Duration::from_secs_f32(t_tick.max(0.0)));
                ruler_painter.text(
                    Pos2::new(tx + 3.0, ruler_rect.top() + 2.0),
                    Align2::LEFT_TOP,
                    label,
                    FontId::proportional(10.5),
                    theme.on_surface_variant,
                );
            }
        }
        t_tick += tick_step;
    }

    let painter = ui.painter();

    // Filmstrip, or a plain track while frames are still being extracted.
    let rounding = CornerRadius::same(8);
    painter.rect_filled(strip, rounding, theme.surface_container_highest);
    // As many tiles as fit at the video's own aspect, each showing the frame nearest
    // to its place in the clip, so wide windows get more tiles instead of stretched ones.
    let frames = state.filmstrip.frames();
    let aspect = (state.orig_width as f32 / state.orig_height.max(1) as f32).clamp(0.5, 3.0);
    let tiles = ((strip.width() / (strip.height() * aspect)).ceil() as usize).max(1);
    let tile_w = strip.width() / tiles as f32;
    for i in 0..tiles {
        let t_tile = view_start + ((i as f32 + 0.5) / tiles as f32) * view_span;
        let index = ((t_tile / dur) * FRAMES as f32).clamp(0.0, (FRAMES - 1) as f32) as usize;
        if let Some(Some(path)) = frames.get(index.min(FRAMES - 1)) {
            let tile = Rect::from_min_size(
                strip.min + Vec2::new(i as f32 * tile_w, 0.0),
                Vec2::new(tile_w + 0.5, strip.height()),
            );
            // Crop to the tile's aspect so it fills without stretching.
            let frac = (tile.width() / tile.height() / aspect).min(1.0);
            let uv = Rect::from_min_max(
                Pos2::new(0.5 - frac / 2.0, 0.0),
                Pos2::new(0.5 + frac / 2.0, 1.0),
            );
            egui::Image::new(format!("file://{}", path.display()))
                .uv(uv)
                .paint_at(ui, tile);
        }
    }

    // Real audio waveform overlay along the bottom of the filmstrip (viewport-aware).
    let peaks = state.waveform.peaks();
    if !peaks.is_empty() {
        let wave_h = (strip.height() * 0.42).max(12.0);
        let wave_bottom = strip.bottom() - 2.0;
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(strip.left(), wave_bottom - wave_h - 2.0),
                Pos2::new(strip.right(), strip.bottom()),
            ),
            0.0,
            Color32::from_black_alpha(95),
        );
        let bars = peaks.len();
        let start_idx = ((view_start / dur) * bars as f32).floor().max(0.0) as usize;
        let end_idx = (((view_end / dur) * bars as f32).ceil() as usize).min(bars);
        let visible_bars = end_idx.saturating_sub(start_idx).max(1);
        let bar_w = (strip.width() / visible_bars as f32).max(1.5);
        let wave_color = theme.primary.linear_multiply(0.88);
        for (idx, &peak) in peaks[start_idx..end_idx].iter().enumerate() {
            let bucket = start_idx + idx;
            let t_bucket = (bucket as f32 / bars as f32) * dur;
            let x = x_of(t_bucket);
            if x < strip.left() - bar_w || x > strip.right() {
                continue;
            }
            let h = (peak * wave_h).max(1.5);
            let bar_rect = Rect::from_min_max(
                Pos2::new(x.max(strip.left()), wave_bottom - h),
                Pos2::new((x + bar_w * 0.85).min(strip.right()), wave_bottom),
            );
            painter.rect_filled(bar_rect, 1.0, wave_color);
        }
    }

    let x_in = x_of(state.trim_start.as_secs_f32());
    let x_out = x_of(state.trim_end.as_secs_f32());

    // Dim everything outside the selection.
    let dim = Color32::from_black_alpha(150);
    if x_in > strip.left() {
        painter.rect_filled(
            Rect::from_min_max(strip.min, Pos2::new(x_in, strip.bottom())),
            CornerRadius {
                nw: 8,
                sw: 8,
                ne: 0,
                se: 0,
            },
            dim,
        );
    }
    if x_out < strip.right() {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x_out, strip.top()), strip.max),
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 8,
                se: 8,
            },
            dim,
        );
    }

    // Decide what a press grabs: the nearest handle within reach, otherwise the playhead.
    let pointer = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
    let near = |x: f32| {
        pointer
            .map(|p| {
                (p.x - x).abs() < 12.0 && p.y > strip.top() - 8.0 && p.y < strip.bottom() + 8.0
            })
            .unwrap_or(false)
    };
    if resp.drag_started() || (resp.clicked() && state.active_drag.is_none()) {
        let target = if near(x_in)
            && (!near(x_out) || pointer.map(|p| p.x < (x_in + x_out) / 2.0).unwrap_or(true))
        {
            state.push_undo();
            TimelineDragTarget::MarkIn
        } else if near(x_out) {
            state.push_undo();
            TimelineDragTarget::MarkOut
        } else if resp.drag_started()
            && pointer
                .map(|p| {
                    p.x > x_in + 12.0
                        && p.x < x_out - 12.0
                        && p.y > strip.top() - 8.0
                        && p.y < strip.bottom() + 8.0
                })
                .unwrap_or(false)
        {
            state.push_undo();
            let anchor_secs = pointer.map(|p| secs_of(p.x)).unwrap_or(0.0);
            TimelineDragTarget::Selection {
                anchor_secs,
                orig_start: state.trim_start.as_secs_f32(),
                orig_end: state.trim_end.as_secs_f32(),
            }
        } else {
            TimelineDragTarget::Playhead
        };
        state.active_drag = Some(target);
    }
    if let (Some(target), Some(p)) = (state.active_drag, pointer) {
        if resp.dragged() || resp.clicked() || resp.drag_started() {
            let mut t = secs_of(p.x);
            if state.snap_enabled && !matches!(target, TimelineDragTarget::Playhead) {
                let mut snap_candidates: Vec<f32> = all_marks(state)
                    .into_iter()
                    .map(|(m, _)| m as f32)
                    .collect();
                snap_candidates.push(state.current_time.as_secs_f32());
                if let Some(snapped) = snap_candidates
                    .into_iter()
                    .find(|&c| (x_of(c) - p.x).abs() < 8.0)
                {
                    t = snapped;
                }
            }
            let min_len = 0.1;
            match target {
                TimelineDragTarget::MarkIn => {
                    let t = t.min(state.trim_end.as_secs_f32() - min_len).max(0.0);
                    state.trim_start = Duration::from_secs_f32(t);
                    seek = Some(state.trim_start);
                }
                TimelineDragTarget::MarkOut => {
                    let t = t.max(state.trim_start.as_secs_f32() + min_len).min(dur);
                    state.trim_end = Duration::from_secs_f32(t);
                    seek = Some(state.trim_end);
                }
                TimelineDragTarget::Playhead => {
                    // A click right on a marker jumps exactly to it.
                    let snap = all_marks(state)
                        .into_iter()
                        .map(|(m, _)| m as f32)
                        .find(|m| (x_of(*m) - p.x).abs() < 6.0);
                    seek = Some(Duration::from_secs_f32(snap.unwrap_or(t)));
                }
                TimelineDragTarget::Selection {
                    anchor_secs,
                    orig_start,
                    orig_end,
                } => {
                    let delta = t - anchor_secs;
                    let len = orig_end - orig_start;
                    let new_start = (orig_start + delta).clamp(0.0, (dur - len).max(0.0));
                    state.trim_start = Duration::from_secs_f32(new_start);
                    state.trim_end = Duration::from_secs_f32((new_start + len).min(dur));
                }
            }
        }
    }
    if !resp.dragged() && !resp.drag_started() {
        state.active_drag = None;
    }

    // Selection frame.
    let sel = Rect::from_min_max(
        Pos2::new(x_in, strip.top()),
        Pos2::new(x_out, strip.bottom()),
    );
    painter.rect_stroke(
        sel,
        CornerRadius::same(6),
        Stroke::new(2.5_f32, theme.primary),
        egui::StrokeKind::Middle,
    );

    // Handles grow a bit when hovered or dragged.
    for (x, target) in [
        (x_in, TimelineDragTarget::MarkIn),
        (x_out, TimelineDragTarget::MarkOut),
    ] {
        let active = state.active_drag == Some(target) || near(x);
        let t = ease_out(
            ui.ctx().animate_bool_with_time(
                ui.scope_id()
                    .with(("handle", matches!(target, TimelineDragTarget::MarkIn) as u8)),
                active,
                FAST,
            ),
        );
        let w = 8.0 + 4.0 * t;
        let handle = Rect::from_center_size(
            Pos2::new(x, strip.center().y),
            Vec2::new(w, strip.height() + 10.0 + 4.0 * t),
        );
        painter.rect_filled(
            handle,
            CornerRadius::same(4),
            lerp_color(theme.primary, theme.on_primary_container, t * 0.3),
        );
        for dy in [-5.0, 0.0, 5.0] {
            painter.line_segment(
                [
                    Pos2::new(x - 2.0, strip.center().y + dy),
                    Pos2::new(x + 2.0, strip.center().y + dy),
                ],
                Stroke::new(1.2_f32, theme.on_primary),
            );
        }
        if active {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }

    // Markers: your own (hotkey) as solid pins,
    // kills as a crosshair badge at the top of the strip.
    for (m, source) in all_marks(state) {
        let x = x_of(m as f32);
        let color = source.color(theme);
        painter.line_segment(
            [Pos2::new(x, strip.top()), Pos2::new(x, strip.bottom())],
            Stroke::new(1.5_f32, color.gamma_multiply(0.8)),
        );
        if source == MarkSource::Kill {
            let c = Pos2::new(x, strip.top() + 11.0);
            painter.circle_filled(c, 9.0, theme.error);
            draw_vector_icon(painter, c, 14.0, IconKind::Crosshair, theme.on_error);
            continue;
        }
        let own = source == MarkSource::Marker;
        let c = Pos2::new(x, strip.bottom() + 5.0);
        let diamond = vec![
            c + Vec2::new(0.0, -4.5),
            c + Vec2::new(4.5, 0.0),
            c + Vec2::new(0.0, 4.5),
            c + Vec2::new(-4.5, 0.0),
        ];
        if own {
            painter.add(egui::Shape::convex_polygon(diamond, color, Stroke::NONE));
        } else {
            painter.add(egui::Shape::closed_line(
                diamond,
                Stroke::new(1.5_f32, color),
            ));
        }
    }

    // Playhead.
    let x_now = x_of(state.current_time.as_secs_f32());
    let playhead_bottom = if num_overlays > 0 {
        strip.bottom() + 24.0 + num_overlays as f32 * (lane_h + lane_gap)
    } else {
        strip.bottom() + 4.0
    };
    painter.line_segment(
        [
            Pos2::new(x_now, strip.top() - 4.0),
            Pos2::new(x_now, playhead_bottom),
        ],
        Stroke::new(2.0_f32, Color32::WHITE),
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(x_now - 6.0, strip.top() - 8.0),
            Pos2::new(x_now + 6.0, strip.top() - 8.0),
            Pos2::new(x_now, strip.top() - 1.0),
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));

    // Hover guide with the time under the cursor.
    if let Some(p) = resp.hover_pos() {
        if state.active_drag.is_none() {
            painter.line_segment(
                [Pos2::new(p.x, strip.top()), Pos2::new(p.x, strip.bottom())],
                Stroke::new(1.0_f32, Color32::from_white_alpha(120)),
            );
        }
        let label = format_time(Duration::from_secs_f32(secs_of(p.x)));
        let galley = painter.layout_no_wrap(label, FontId::monospace(11.0), theme.on_surface);
        let bubble = Rect::from_center_size(
            Pos2::new(
                p.x.clamp(strip.left() + 30.0, strip.right() - 30.0),
                strip.top() - 14.0,
            ),
            galley.size() + Vec2::new(10.0, 4.0),
        );
        painter.rect_filled(
            bubble,
            CornerRadius::same(4),
            theme.surface_container_highest,
        );
        painter.galley(
            bubble.center() - galley.size() / 2.0,
            galley,
            theme.on_surface,
        );
    }

    // Second ruler.
    let step = [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0]
        .into_iter()
        .find(|s| strip.width() / (dur / s) >= 60.0)
        .unwrap_or(600.0);
    let mut ruler_t = 0.0;
    while ruler_t <= dur + 0.001 {
        let x = x_of(ruler_t);
        painter.line_segment(
            [
                Pos2::new(x, strip.bottom() + 5.0),
                Pos2::new(x, strip.bottom() + 9.0),
            ],
            Stroke::new(1.0_f32, theme.outline),
        );
        painter.text(
            Pos2::new(x, strip.bottom() + 11.0),
            Align2::CENTER_TOP,
            format!("{}:{:02}", (ruler_t as u32) / 60, (ruler_t as u32) % 60),
            FontId::proportional(10.0),
            theme.outline,
        );
        ruler_t += step;
    }

    // Overlay lanes under the filmstrip and ruler
    if num_overlays > 0 {
        let lanes_start_y = strip.bottom() + 24.0;
        let dur_f64 = dur as f64;
        for (i, overlay) in state.export.overlays.iter_mut().enumerate() {
            let lane_y = lanes_start_y + i as f32 * (lane_h + lane_gap);
            let lane_rect = Rect::from_min_size(
                Pos2::new(strip.left(), lane_y),
                Vec2::new(strip.width(), lane_h),
            );

            // Background track
            painter.rect_filled(
                lane_rect,
                CornerRadius::same(4),
                theme.surface_container_highest.gamma_multiply(0.35),
            );
            painter.rect_stroke(
                lane_rect,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, theme.outline_variant.gamma_multiply(0.4)),
                egui::StrokeKind::Middle,
            );

            let is_sel = state.export.selected == Some(i);

            // Clamp overlay timings to clip
            overlay.start = overlay.start.clamp(0.0, dur_f64);
            overlay.end = overlay.end.clamp(overlay.start + 0.05, dur_f64);

            let x_start = x_of(overlay.start as f32);
            let x_end = x_of(overlay.end as f32).max(x_start + 8.0);

            let band_rect = Rect::from_min_max(
                Pos2::new(x_start, lane_rect.top() + 1.0),
                Pos2::new(x_end, lane_rect.bottom() - 1.0),
            );

            let band_fill = if is_sel {
                theme.primary
            } else {
                lerp_color(theme.surface_container_highest, theme.primary, 0.35)
            };
            let band_stroke = if is_sel {
                Stroke::new(1.5_f32, theme.on_primary_container)
            } else {
                Stroke::new(1.0_f32, theme.outline_variant)
            };
            painter.rect_filled(band_rect, CornerRadius::same(3), band_fill);
            painter.rect_stroke(
                band_rect,
                CornerRadius::same(3),
                band_stroke,
                egui::StrokeKind::Middle,
            );

            // Preview label inside band
            let fg = if is_sel {
                theme.on_primary
            } else {
                theme.on_surface
            };
            let label_text = match &overlay.kind {
                OverlayKind::Text { text, .. } => {
                    let t_sub: String = text.chars().take(18).collect();
                    if t_sub.is_empty() {
                        "Text".to_string()
                    } else {
                        t_sub
                    }
                }
                OverlayKind::Image { path, .. }
                | OverlayKind::Video { path, .. }
                | OverlayKind::Audio { path, .. } => path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("media")
                    .to_string(),
            };
            if band_rect.width() > 32.0 {
                let galley = painter.layout_no_wrap(label_text, FontId::proportional(10.0), fg);
                if galley.size().x + 16.0 <= band_rect.width() {
                    painter.galley(
                        Pos2::new(
                            band_rect.left() + 8.0,
                            band_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        fg,
                    );
                }
            }

            // Handles on the ends of the band
            let handle_w = 6.0;
            let left_handle_rect = Rect::from_min_max(
                Pos2::new(x_start, lane_rect.top() + 1.0),
                Pos2::new(x_start + handle_w, lane_rect.bottom() - 1.0),
            );
            let right_handle_rect = Rect::from_min_max(
                Pos2::new(x_end - handle_w, lane_rect.top() + 1.0),
                Pos2::new(x_end, lane_rect.bottom() - 1.0),
            );

            let handle_fill = if is_sel {
                theme.on_primary
            } else {
                theme.primary
            };
            painter.rect_filled(
                left_handle_rect,
                CornerRadius {
                    nw: 3,
                    sw: 3,
                    ne: 0,
                    se: 0,
                },
                handle_fill,
            );
            painter.rect_filled(
                right_handle_rect,
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 3,
                    se: 3,
                },
                handle_fill,
            );

            // Interactions:
            // 1. Empty lane track click -> select
            let lane_resp = ui.interact(
                lane_rect,
                ui.scope_id().with("lane_track").with(i),
                Sense::click(),
            );
            if lane_resp.clicked() {
                state.export.selected = Some(i);
            }

            // 2. Band body click and drag -> moves both start and end, keeping length
            let body_resp = ui.interact(
                band_rect,
                ui.scope_id().with("lane_body").with(i),
                Sense::click_and_drag(),
            );
            if body_resp.drag_started() || body_resp.clicked() {
                state.export.selected = Some(i);
            }
            if body_resp.dragged() {
                let dt = (body_resp.drag_delta().x / strip.width()) as f64 * dur_f64;
                let len = overlay.end - overlay.start;
                overlay.start = (overlay.start + dt).clamp(0.0, (dur_f64 - len).max(0.0));
                overlay.end = overlay.start + len;
                state.export.selected = Some(i);
                seek = Some(Duration::from_secs_f64(overlay.start));
                ui.ctx().set_cursor_icon(CursorIcon::Move);
            } else if body_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Move);
            }

            // 3. Left handle drag -> moves start
            let left_hit = Rect::from_center_size(
                Pos2::new(x_start, lane_rect.center().y),
                Vec2::new(10.0, lane_rect.height()),
            );
            let left_resp = ui.interact(
                left_hit,
                ui.scope_id().with("lane_lh").with(i),
                Sense::click_and_drag(),
            );
            if left_resp.drag_started() || left_resp.clicked() {
                state.export.selected = Some(i);
            }
            if left_resp.dragged() {
                let dt = (left_resp.drag_delta().x / strip.width()) as f64 * dur_f64;
                overlay.start = (overlay.start + dt).clamp(0.0, overlay.end - 0.05);
                state.export.selected = Some(i);
                seek = Some(Duration::from_secs_f64(overlay.start));
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            } else if left_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }

            // 4. Right handle drag -> moves end
            let right_hit = Rect::from_center_size(
                Pos2::new(x_end, lane_rect.center().y),
                Vec2::new(10.0, lane_rect.height()),
            );
            let right_resp = ui.interact(
                right_hit,
                ui.scope_id().with("lane_rh").with(i),
                Sense::click_and_drag(),
            );
            if right_resp.drag_started() || right_resp.clicked() {
                state.export.selected = Some(i);
            }
            if right_resp.dragged() {
                let dt = (right_resp.drag_delta().x / strip.width()) as f64 * dur_f64;
                overlay.end = (overlay.end + dt).clamp(overlay.start + 0.05, dur_f64);
                state.export.selected = Some(i);
                seek = Some(Duration::from_secs_f64(overlay.end));
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            } else if right_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
        }
    }

    seek
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_filmstrip_args() {
        let video = Path::new("C:\\Videos\\clip.mp4");
        let out = Path::new("C:\\Cache\\00.jpg");
        let args = build_filmstrip_args(12.34, video, out, None, true);
        assert!(args.contains(&"-skip_frame".to_string()));
        assert!(args.contains(&"nokey".to_string()));
        assert!(args.contains(&"12.34".to_string()));
        assert!(args.contains(&"scale=-2:120".to_string()));
        assert_eq!(args.last().unwrap(), &out.to_string_lossy().to_string());

        let vaapi_args = build_filmstrip_args(12.34, video, out, Some("/dev/dri/renderD128"), true);
        assert!(vaapi_args.contains(&"-hwaccel".to_string()));
        assert!(vaapi_args.contains(&"vaapi".to_string()));
        assert!(vaapi_args.contains(&"-hwaccel_device".to_string()));
        assert!(vaapi_args.contains(&"/dev/dri/renderD128".to_string()));
        assert!(vaapi_args.contains(&"scale=-2:120".to_string()));
    }

    #[test]
    fn timeline_zoom_and_coordinate_roundtrip() {
        let dur = 3600.0; // 1 hour session
        let left = 100.0;
        let width = 1000.0;
        let zoom = 4.0;
        let scroll = 0.25; // visible window: 900s .. 1800s

        let x = time_to_x(1350.0, dur, zoom, scroll, left, width);
        assert!((x - 600.0).abs() < 0.01);

        let t = x_to_time(x, dur, zoom, scroll, left, width);
        assert!((t - 1350.0).abs() < 0.01);

        assert_eq!(adaptive_tick_interval(4.0), 0.5);
        assert_eq!(adaptive_tick_interval(120.0), 15.0);
        assert_eq!(adaptive_tick_interval(3600.0), 600.0);
    }
}
