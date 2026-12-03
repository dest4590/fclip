use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Margin, RichText, Stroke, Vec2};

use crate::config::Config;
use crate::hardware::audio::{get_audio_devices, AudioDevice};
use crate::hardware::gpu::{get_gpus, GpuDevice};
use crate::hardware::monitor::{get_monitors, MonitorDevice};
use crate::ipc;

use super::components::motion::{ToastKind, Toasts};
use super::components::{render_nav_rail, RAIL_COLLAPSED_WIDTH};
use super::state::{GuiState, NavigationTab};
use super::theme::{apply_theme, M3Shapes, MonetPaletteKind, MonetTheme};
use super::views::about_view::render_about;
use super::views::home_view::render_home;
use super::views::library_view::{render_favorites, render_library, render_sessions, ClipMetadata};
use super::views::player_view::{render_fullscreen, render_player, PlayerState};
use super::views::settings_view::{render_settings, SettingsHardwareContext};

/// ~144 frames a second at most.
const MIN_FRAME_TIME: Duration = Duration::from_micros(6900);

pub struct FclipApp {
    pub config: Config,
    pub theme: MonetTheme,
    pub palette_kind: MonetPaletteKind,
    pub state: GuiState,

    pub available_outputs: Vec<AudioDevice>,
    pub available_inputs: Vec<AudioDevice>,
    pub available_monitors: Vec<MonitorDevice>,
    pub available_gpus: Vec<GpuDevice>,

    pub cached_clips: Vec<ClipMetadata>,
    pub last_clip_refresh: Instant,
    pub last_status: Option<ipc::StatusResponse>,
    pub last_status_poll: Instant,
    pub player_state: Option<PlayerState>,
    last_open_request_check: Instant,
    last_frame: Instant,
    /// Whether we put the window in fullscreen for the player.
    window_fullscreen: bool,
    /// Set when another launch asked this window to come to the front.
    requests: Arc<crate::gui::single_instance::Requests>,
    pub shared_status: Arc<Mutex<Option<ipc::StatusResponse>>>,
    pub toasts: Toasts,
    pub daemon_seen: bool,
}

static IPC_SENDER: std::sync::OnceLock<Mutex<Sender<ipc::Command>>> = std::sync::OnceLock::new();
static IPC_ERRORS: std::sync::OnceLock<Mutex<Vec<String>>> = std::sync::OnceLock::new();

fn push_ipc_error(msg: String) {
    let list = IPC_ERRORS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = list.lock() {
        g.push(msg);
    }
}

fn drain_ipc_errors() -> Vec<String> {
    let Some(list) = IPC_ERRORS.get() else {
        return Vec::new();
    };
    list.lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

fn spawn_ipc_worker(
    shared: Arc<Mutex<Option<ipc::StatusResponse>>>,
    ctx: egui::Context,
) -> Sender<ipc::Command> {
    let (tx, rx) = mpsc::channel::<ipc::Command>();
    std::thread::spawn(move || loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(cmd) => {
                match ipc::send_detailed(cmd) {
                    Ok(ipc::Response::Error(err)) => {
                        push_ipc_error(err);
                        ctx.request_repaint();
                    }
                    Err(ipc::IpcError::NotRunning) => {
                        push_ipc_error("fclip daemon is not running".into());
                        ctx.request_repaint();
                    }
                    Err(ipc::IpcError::Timeout) => {
                        push_ipc_error("Daemon request timed out".into());
                        ctx.request_repaint();
                    }
                    Err(ipc::IpcError::Other(err)) => {
                        push_ipc_error(format!("IPC error: {err}"));
                        ctx.request_repaint();
                    }
                    Ok(_) => {}
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if let Some(ipc::Response::Status(s)) = FclipApp::send_ipc_command(ipc::Command::GetStatus)
        {
            let changed = {
                let mut guard = match shared.lock() {
                    Ok(g) => g,
                    Err(_) => continue,
                };
                let changed = guard
                    .as_ref()
                    .map(|o| {
                        o.recording != s.recording
                            || o.mode != s.mode
                            || o.captured_hotkey_seq != s.captured_hotkey_seq
                    })
                    .unwrap_or(true);
                *guard = Some(s);
                changed
            };
            if changed {
                ctx.request_repaint();
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    });
    tx
}

pub fn dispatch_ipc(cmd: ipc::Command) {
    if let Some(sender) = IPC_SENDER.get() {
        if let Ok(s) = sender.lock() {
            let _ = s.send(cmd);
        }
    }
}

impl FclipApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config: Config) -> Self {
        {
            use raw_window_handle::HasDisplayHandle;
            if let Ok(dh) = cc.display_handle() {
                match dh.as_raw() {
                    raw_window_handle::RawDisplayHandle::Wayland(w) => {
                        crate::gui::views::trimmer::mpv::set_native_display(
                            crate::gui::views::trimmer::mpv::NativeDisplay::Wayland(
                                w.display.as_ptr() as usize,
                            ),
                        );
                    }
                    raw_window_handle::RawDisplayHandle::Xlib(x) => {
                        if let Some(p) = x.display {
                            crate::gui::views::trimmer::mpv::set_native_display(
                                crate::gui::views::trimmer::mpv::NativeDisplay::X11(
                                    p.as_ptr() as usize
                                ),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        egui_extras::install_image_loaders(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        if config.check_updates {
            crate::update::check_for_updates();
        }

        let palette_kind = MonetPaletteKind::from_config_name(&config.theme_palette);
        let theme = MonetTheme::from_kind(palette_kind);
        apply_theme(&cc.egui_ctx, &theme);

        let (outputs, inputs) = get_audio_devices();
        let monitors = get_monitors();
        let gpus = get_gpus();

        let shared_status = Arc::new(Mutex::new(None));
        let sender = spawn_ipc_worker(Arc::clone(&shared_status), cc.egui_ctx.clone());
        let _ = IPC_SENDER.set(Mutex::new(sender));

        let state = GuiState {
            mic_enabled: config.audio_input != "None" && !config.audio_input.is_empty(),
            desktop_audio_enabled: config.audio_output != "None" && !config.audio_output.is_empty(),
            ..Default::default()
        };

        Self {
            config,
            theme,
            palette_kind,
            state,
            available_outputs: outputs,
            available_inputs: inputs,
            available_monitors: monitors,
            available_gpus: gpus,
            cached_clips: Vec::new(),
            last_clip_refresh: Instant::now().checked_sub(Duration::from_secs(10)).unwrap(),
            last_status: None,
            last_status_poll: Instant::now().checked_sub(Duration::from_secs(10)).unwrap(),
            player_state: None,
            last_open_request_check: Instant::now(),
            last_frame: Instant::now(),
            window_fullscreen: false,
            requests: crate::gui::single_instance::listen(cc.egui_ctx.clone()),
            shared_status,
            toasts: Toasts::default(),
            daemon_seen: false,
        }
    }

    pub fn send_ipc_command(cmd: ipc::Command) -> Option<ipc::Response> {
        ipc::send(cmd)
    }
}

impl FclipApp {
    /// "Trim" in a clip notification: open that clip in the trimmer.
    fn take_open_request(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if now.duration_since(self.last_open_request_check) < Duration::from_millis(700) {
            ctx.request_repaint_after(Duration::from_millis(1000));
            return;
        }
        self.last_open_request_check = now;
        let req = crate::utils::open_request_path();
        let Ok(text) = std::fs::read_to_string(&req) else {
            return;
        };
        let _ = std::fs::remove_file(&req);
        let path = PathBuf::from(text.trim());
        if path.is_file() {
            if let Some(mut old) = self.player_state.take() {
                old.stop();
            }
            self.player_state = PlayerState::new(path);
            self.state.active_tab = NavigationTab::Library;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}

impl eframe::App for FclipApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::gui::single_instance::cleanup();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        // vsync is off, so every input event repaints at once: a 1000 Hz mouse while
        // scrolling or resizing meant ~1000 frames a second. Cap the frame rate instead.
        let since = self.last_frame.elapsed();
        if since < MIN_FRAME_TIME {
            std::thread::sleep(MIN_FRAME_TIME - since);
        }
        self.last_frame = Instant::now();

        if matches!(
            crate::gui::views::trimmer::mpv::get_native_display(),
            crate::gui::views::trimmer::mpv::NativeDisplay::None
        ) {
            use raw_window_handle::HasDisplayHandle;
            if let Ok(dh) = _frame.display_handle() {
                match dh.as_raw() {
                    raw_window_handle::RawDisplayHandle::Wayland(w) => {
                        crate::gui::views::trimmer::mpv::set_native_display(
                            crate::gui::views::trimmer::mpv::NativeDisplay::Wayland(
                                w.display.as_ptr() as usize,
                            ),
                        );
                    }
                    raw_window_handle::RawDisplayHandle::Xlib(x) => {
                        if let Some(p) = x.display {
                            crate::gui::views::trimmer::mpv::set_native_display(
                                crate::gui::views::trimmer::mpv::NativeDisplay::X11(
                                    p.as_ptr() as usize
                                ),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let target_theme = MonetTheme::from_kind(self.palette_kind);
        if self.theme != target_theme {
            self.theme = target_theme;
            apply_theme(ctx, &self.theme);
        }

        if self.requests.quit.load(std::sync::atomic::Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self
            .requests
            .raise
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            // Wayland may refuse to move focus; then at least flag the window.
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        self.take_open_request(ctx);
        // Keep the clip list (and the nav counters) current on every page.
        crate::gui::views::library_view::refresh_clips(
            &mut self.cached_clips,
            &mut self.last_clip_refresh,
            &self.config.save_path,
        );

        if self.last_status_poll.elapsed().as_millis() > 100 {
            self.last_status_poll = Instant::now();
            let latest = self
                .shared_status
                .try_lock()
                .ok()
                .and_then(|g| g.as_ref().cloned());
            if let Some(s) = latest {
                self.announce_status_change(&s);
                self.last_status = Some(s);
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        let mut game_counts: Vec<(String, usize)> = Vec::new();
        for clip in &self.cached_clips {
            if let Some(entry) = game_counts.iter_mut().find(|(g, _)| *g == clip.game_tag) {
                entry.1 += 1;
            } else {
                game_counts.push((clip.game_tag.clone(), 1));
            }
        }

        let previous_tab = self.state.active_tab;

        let replay_hk_str = crate::gui::views::hotkey_view::format_hotkey(
            self.config.hotkey_replay,
            self.config.hotkey_replay_mod,
        );

        // Fullscreen viewing: only the video, and the window follows the player's state.
        let fullscreen = self.player_state.as_ref().is_some_and(|p| p.fullscreen);
        if fullscreen != self.window_fullscreen {
            self.window_fullscreen = fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
        }
        if fullscreen {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
                .show(ui, |ui| {
                    render_fullscreen(&mut self.player_state, &self.theme, ui, ctx)
                });
            return;
        }

        egui::Panel::left("m3_nav_rail")
            .resizable(false)
            .exact_size(RAIL_COLLAPSED_WIDTH)
            .frame(
                egui::Frame::default()
                    .fill(self.theme.surface_container_low)
                    .stroke(Stroke::new(1.0_f32, self.theme.outline_variant))
                    .inner_margin(Margin::symmetric(0, 12)),
            )
            .show(ui, |ui| {
                let theme = self.theme;
                let status = self.last_status.as_ref();
                let is_recording = status.map(|s| s.recording).unwrap_or(false);
                let is_installed = if cfg!(windows) {
                    true
                } else {
                    status.map(|s| s.is_installed).unwrap_or(true)
                };
                let waiting_for_game = status.map(|s| s.waiting_for_game).unwrap_or(false);
                let storage_used_gb =
                    (self.cached_clips.iter().map(|c| c.size_mb).sum::<f64>() as f32 / 1024.0)
                        .max(0.0);
                render_nav_rail(
                    ui,
                    &theme,
                    &mut self.state.active_tab,
                    &replay_hk_str,
                    is_recording,
                    is_installed,
                    waiting_for_game,
                    self.cached_clips.len(),
                    storage_used_gb,
                    self.config.cleanup_max_gb,
                    &game_counts,
                    &mut self.state.selected_game_filter,
                    false,
                    |cmd| {
                        dispatch_ipc(cmd);
                    },
                    |_new_tab| {
                        if let Some(mut player) = self.player_state.take() {
                            player.stop();
                        }
                    },
                );
            });

        if self.state.active_tab != previous_tab {
            if previous_tab == NavigationTab::Settings {
                let _ = self.config.save();
                Config::sync_autostart(self.config.autostart);
                crate::gui::platform::sync_autostart_windows(self.config.autostart);
                dispatch_ipc(ipc::Command::ReloadConfig);
            }
            if let Some(mut player) = self.player_state.take() {
                player.stop();
            }
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(self.theme.background)
                    .inner_margin(Margin::same(20)),
            )
            .show(ui, |ui| {
                if self.player_state.is_some() {
                    render_player(
                        &mut self.player_state,
                        &self.theme,
                        &self.config.save_path,
                        ui,
                        ctx,
                    );
                } else {
                    match self.state.active_tab {
                        NavigationTab::Home => {
                            let status = self.last_status.as_ref();
                            render_home(
                                &mut self.config,
                                &mut self.cached_clips,
                                &mut self.last_clip_refresh,
                                &mut self.state.active_tab,
                                &mut self.state.selected_game_filter,
                                &mut self.state.mic_enabled,
                                &mut self.state.desktop_audio_enabled,
                                &mut self.player_state,
                                status,
                                &self.available_gpus,
                                &self.theme,
                                ui,
                                |cmd| {
                                    dispatch_ipc(cmd);
                                },
                            );
                        }
                        NavigationTab::Library => {
                            render_library(
                                &mut self.cached_clips,
                                &mut self.last_clip_refresh,
                                &self.config.save_path,
                                &mut self.state.search_query,
                                &mut self.state.selected_game_filter,
                                &mut self.player_state,
                                &replay_hk_str,
                                &self.theme,
                                ui,
                            );
                        }
                        NavigationTab::Sessions => {
                            render_sessions(
                                &self.config.save_path,
                                &mut self.state.search_query,
                                &mut self.state.selected_game_filter,
                                &mut self.player_state,
                                &self.theme,
                                ui,
                            );
                        }
                        NavigationTab::Favorites => {
                            render_favorites(
                                &mut self.cached_clips,
                                &mut self.last_clip_refresh,
                                &self.config.save_path,
                                &mut self.state.search_query,
                                &mut self.state.selected_game_filter,
                                &mut self.player_state,
                                &self.theme,
                                ui,
                            );
                        }
                        NavigationTab::Settings => {
                            if self.available_monitors.is_empty() {
                                self.available_monitors = get_monitors();
                            }
                            let hardware = SettingsHardwareContext {
                                available_outputs: &self.available_outputs,
                                available_inputs: &self.available_inputs,
                                available_monitors: &self.available_monitors,
                                available_gpus: &self.available_gpus,
                                status: self.last_status.as_ref(),
                            };

                            let theme = self.theme;
                            render_settings(
                                &mut self.config,
                                hardware,
                                &mut self.palette_kind,
                                &theme,
                                &mut self.state.status_banner,
                                ui,
                                |cmd| {
                                    dispatch_ipc(cmd);
                                },
                            );
                        }
                        NavigationTab::About => {
                            render_about(&self.theme, ui);
                        }
                    }
                }
            });

        use crate::gui::components::confirm::{render_delete_dialog, DeleteOutcome};
        match render_delete_dialog(ctx, &self.theme, &self.config.save_path) {
            Some(DeleteOutcome::Removed(name)) => {
                self.toasts
                    .push(ToastKind::Info, format!("{} {}", "Deleted", name));
            }
            Some(DeleteOutcome::Failed(name)) => {
                self.toasts
                    .push(ToastKind::Error, format!("{} {}", "Could not delete", name));
            }
            None => {}
        }

        for err in drain_ipc_errors() {
            self.toasts.push(ToastKind::Error, err);
        }
        self.toasts.show(ctx, &self.theme);

        if crate::gui::views::welcome_view::render_welcome(
            ctx,
            &self.theme,
            &mut self.config,
            &self.available_gpus,
        ) {
            let _ = self.config.save();
            dispatch_ipc(ipc::Command::ReloadConfig);
        }
    }
}

impl FclipApp {
    /// Turns daemon status transitions into short toast notifications.
    fn announce_status_change(&mut self, new: &ipc::StatusResponse) {
        let Some(old) = self.last_status.as_ref() else {
            self.daemon_seen = true;
            if let Some(err) = &new.last_error {
                self.toasts
                    .push(ToastKind::Error, format!("{}: {}", "Recorder error", err));
            }
            return;
        };

        if new.save_counter > old.save_counter {
            let name = new
                .last_saved
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| "clip".into());
            self.toasts
                .push(ToastKind::Success, format!("{} {}", "Saved", name));
            // Show the new clip right away.
            self.last_clip_refresh = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
        }
        if new.last_error.is_some() && new.last_error != old.last_error {
            self.toasts.push(
                ToastKind::Error,
                format!(
                    "{}: {}",
                    "Recorder error",
                    new.last_error.as_deref().unwrap_or_default()
                ),
            );
        }
        if new.restarts > old.restarts && new.recording {
            self.toasts
                .push(ToastKind::Info, "Recorder recovered automatically");
        }
        if new.mode != old.mode {
            match new.mode.as_str() {
                "Replay" if old.mode == "None" => {
                    self.toasts.push(ToastKind::Info, "Replay buffer started")
                }
                "Continuous" => self.toasts.push(ToastKind::Info, "Recording started"),
                "None" if new.last_error.is_none() => {
                    self.toasts.push(ToastKind::Info, "Recorder stopped")
                }
                _ => {}
            }
        }
    }
}
