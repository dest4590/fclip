use crate::capture_state::{
    CaptureLifecycle, ClipRequest, ClipRequestStatus, ReplayLifecycle, SessionLifecycle,
};
use crate::config::{Config, GameProfile};
use crate::gsr_ipc::{CaptureBackend, GsrCapabilities, LiveGsrBackend};
use crate::ipc::StatusResponse;
use crate::session::{
    generate_session_id, register_active_file, unregister_active_file, GameSession,
    SessionCaptureConfig, SessionMarker, SessionStore,
};
use anyhow::Context;
use anyhow::Result;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum RecordingMode {
    None,
    Replay,
    Continuous,
}

/// Parses a resolution string like "1920x1080" into (width, height).
pub fn parse_resolution(res: &str) -> Option<(u32, u32)> {
    let (w, h) = res.split_once('x')?;
    let w = w.trim().parse::<u32>().ok()?;
    let h = h.trim().parse::<u32>().ok()?;
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

mod linux {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant, SystemTime};

    /// State written by the stdout/stderr reader threads of the running recorder and clip worker.
    #[derive(Default)]
    struct Shared {
        /// Most recent error-looking line from gpu-screen-recorder's stderr.
        last_stderr_error: Mutex<Option<String>>,
        encode_card: Mutex<String>,
        last_saved: Mutex<Option<String>>,
        save_counter: AtomicU64,
        /// Legacy fallback only (when GSR < 5.10.2 without -ipc).
        pending_game: Mutex<Option<String>>,
        pending_trim: Mutex<Option<u32>>,
        pending_label: Mutex<Option<String>>,
        /// Moments marked with the marker hotkey (for replay clips).
        markers: Mutex<Vec<(SystemTime, crate::markers::MarkKind)>>,
        /// Shifts the audio of saved clips by this many ms (positive = later).
        audio_offset_ms: std::sync::atomic::AtomicI32,
        /// Show a desktop notification for each saved clip.
        notify: AtomicBool,
        /// Play the save sound when a clip is confirmed saved.
        sound_enabled: AtomicBool,
        sound_path: Mutex<String>,
        /// Track names for the saved clip (e.g. ["game", "chat", "mic"]).
        track_names: Mutex<Vec<String>>,
        /// Number of clip requests currently queued or saving.
        pending_clip_requests: AtomicU64,
        /// Most recent clip request error.
        last_clip_error: Mutex<Option<String>>,
        /// Files already claimed by a finalizer. GSR reports a saved file on stdout
        /// while the IPC/session path may finalize the same file concurrently;
        /// whoever claims it first owns it, the other must back off silently.
        handled_files: Mutex<std::collections::HashSet<PathBuf>>,
        /// Active session ID + monotonic start for associating saved clips & markers.
        active_session_id: Mutex<Option<String>>,
        active_session_markers: Mutex<Vec<SessionMarker>>,
    }

    struct ClipJob {
        request: ClipRequest,
        backend: Arc<dyn CaptureBackend>,
        base_save_path: PathBuf,
        restart_replay: bool,
        use_exact_seconds: bool,
    }

    pub struct Recorder {
        config: Config,
        process: Option<Child>,
        /// Legacy process mode (used only when GSR lacks -ro/-ipc).
        mode: RecordingMode,
        /// What the user asked for. The watchdog brings `mode` back to this after a crash.
        desired: RecordingMode,
        installed: bool,
        gsr_caps: GsrCapabilities,
        capture_state: CaptureLifecycle,
        replay_state: ReplayLifecycle,
        session_state: SessionLifecycle,
        backend: Option<Arc<dyn CaptureBackend>>,
        clip_tx: Sender<ClipJob>,
        next_clip_id: u64,
        active_session: Option<GameSession>,
        session_monotonic_start: Option<Instant>,
        auto_record_blocked_game: Option<String>,
        shared: Arc<Shared>,
        started_at: Instant,
        restarts: u32,
        consecutive_failures: u32,
        next_restart: Option<Instant>,
        last_error: Option<String>,
        capture_target: String,
        warnings: Vec<String>,
        current_record_path: Option<PathBuf>,
        record_started: Option<SystemTime>,
        /// Game seen by the last `on_game_tick`.
        current_game: Option<String>,
        /// Per-game (fps, kbps, resolution) overrides in effect for the running replay buffer.
        profile: Option<GameProfile>,
        /// Game mode with no game open: the buffer is off until one starts.
        waiting_for_game: bool,
        no_game_ticks: u32,
        denoise_available: bool,
        last_monitor_check: Instant,
        /// The config asks for a RAM buffer, but memory was too low: it is kept on disk for now.
        memory_fallback: bool,
        last_memory_check: Instant,
        last_app_check: Instant,
        /// An app without its own track started playing: restart the buffer once the next clip
        /// has been saved (the save counter passes this value), so nothing buffered is lost.
        restart_after_save: Option<u64>,
        replay_restart_pending: bool,
        /// Shown instead of the picture while the player is out of the game (Games only mode).
        card: Option<crate::focus::Card>,
        /// How often in a row the game was seen on another monitor than the recorded one.
        moved_ticks: u32,
        /// Since when the recorded monitor is gone.
        monitor_gone: Option<Instant>,
    }

    /// Free memory (% of total) below which a running RAM buffer moves to disk.
    const LOW_MEMORY_PCT: f64 = 15.0;
    /// Free memory (% of total) needed before a fallen-back buffer may use RAM again.
    const RECOVERED_PCT: f64 = 30.0;

    /// Whether the replay buffer should be kept on disk. `fallback`: it already moved there
    /// because memory ran low; it stays until memory has clearly recovered, so it doesn't
    /// bounce between RAM and disk (each switch restarts the buffer).
    fn buffer_on_disk(
        config: &Config,
        fallback: bool,
        buffer_mb: f64,
        avail_mb: f64,
        total_mb: f64,
    ) -> bool {
        if config.replay_storage == "disk" {
            return true;
        }
        if !config.low_memory_guard || avail_mb <= 0.0 || total_mb <= 0.0 {
            return false;
        }
        if fallback && avail_mb / total_mb * 100.0 < RECOVERED_PCT {
            return true;
        }
        buffer_mb > 0.5 * avail_mb
    }

    /// Monitor capture in the Flatpak needs gpu-screen-recorder's host helper, which only
    /// runs from a system-wide install; otherwise fclip records through the portal.
    fn kms_capture_available() -> bool {
        if !crate::hardware::procs::in_flatpak() {
            return true;
        }
        let Ok(info) = std::fs::read_to_string("/.flatpak-info") else {
            return false;
        };
        for line in info.lines() {
            if let Some(path) = line.strip_prefix("app-path=") {
                return path.starts_with("/var/lib/flatpak/");
            }
        }
        false
    }

    /// True unless the monitor list is readable and lacks `name`.
    fn monitor_connected(name: &str) -> bool {
        let monitors = crate::hardware::monitor::get_monitors();
        monitors.is_empty() || monitors.iter().any(|m| m.name == name)
    }

    const MAX_CONSECUTIVE_FAILURES: u32 = 6;

    fn notify_async(summary: &str, body: &str) {
        crate::utils::send_notification(summary, body, "media-record");
    }

    fn resolve_app_name(configured: &str, running_apps: &[String]) -> String {
        for running in running_apps {
            if running.eq_ignore_ascii_case(configured) {
                return running.clone();
            }
        }
        configured.to_string()
    }

    pub fn is_pipewire_running() -> bool {
        let output = std::process::Command::new("pactl").arg("info").output();
        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                stdout.to_lowercase().contains("pipewire")
            }
            Err(_) => false,
        }
    }

    pub fn list_running_audio_apps() -> Vec<String> {
        let output = std::process::Command::new("gpu-screen-recorder")
            .arg("--list-application-audio")
            .output();
        match output {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty() && !l.contains("[fclip]"))
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Apps that get a track of their own: the ones the user listed, plus (with automatic
    /// detection) the ones heard before, minus "Never record". First spelling wins.
    fn separated_apps(config: &Config, heard_apps: &[String]) -> Vec<String> {
        let auto: &[String] = if config.auto_detect_apps {
            heard_apps
        } else {
            &[]
        };
        let mut apps: Vec<String> = Vec::new();
        for app in config.separate_apps.iter().chain(auto) {
            let excluded = config
                .excluded_apps
                .iter()
                .any(|e| e.eq_ignore_ascii_case(app));
            if !excluded && !apps.iter().any(|a| a.eq_ignore_ascii_case(app)) {
                apps.push(app.clone());
            }
        }
        apps
    }

    pub fn build_gsr_audio_args(
        config: &Config,
        denoise_available: bool,
        running_audio_apps: &[String],
        heard_apps: &[String],
        is_pipewire: bool,
    ) -> (Vec<String>, Vec<String>) {
        let separate_apps = separated_apps(config, heard_apps);
        let enabled = |v: &str| !v.is_empty() && v != "None";
        let mic_enabled = enabled(&config.audio_input);
        let mic_source = if mic_enabled {
            let use_pipe = (config.noise_suppression || (config.mic_gain - 1.0).abs() >= 0.01)
                && denoise_available;
            if use_pipe {
                Some("fclip_denoise".to_string())
            } else {
                Some(config.audio_input.clone())
            }
        } else {
            None
        };

        if config.separate_app_audio {
            if !is_pipewire {
                eprintln!("PipeWire is not running (checked via pactl info); falling back to default output for separate app audio");
                let desktop = if enabled(&config.audio_output) {
                    config.audio_output.clone()
                } else {
                    "default_output".to_string()
                };
                if let Some(m) = mic_source {
                    if config.separate_audio_tracks {
                        (
                            vec![desktop, m],
                            vec!["game".to_string(), "mic".to_string()],
                        )
                    } else {
                        (vec![format!("{}|{}", desktop, m)], vec!["game".to_string()])
                    }
                } else {
                    (vec![desktop], vec!["game".to_string()])
                }
            } else {
                let mut combined = Vec::new();
                for app in separate_apps.iter().chain(config.excluded_apps.iter()) {
                    let resolved = resolve_app_name(app, running_audio_apps);
                    if !combined
                        .iter()
                        .any(|e: &String| e.eq_ignore_ascii_case(&resolved))
                    {
                        combined.push(resolved);
                    }
                }

                let mut args = Vec::new();
                let mut tracks = Vec::new();

                // Track A: Game & desktop
                let track_a = if !combined.is_empty() {
                    combined
                        .iter()
                        .map(|a| format!("app-inverse:{}", a))
                        .collect::<Vec<_>>()
                        .join("|")
                } else if enabled(&config.audio_output) {
                    config.audio_output.clone()
                } else {
                    "default_output".to_string()
                };
                args.push(track_a);
                tracks.push("game".to_string());

                // Track B: Each chosen app on its own track
                let mut seen_apps = Vec::new();
                for app in &separate_apps {
                    let resolved = resolve_app_name(app, running_audio_apps);
                    if !seen_apps
                        .iter()
                        .any(|e: &String| e.eq_ignore_ascii_case(&resolved))
                    {
                        seen_apps.push(resolved.clone());
                        args.push(format!("app:{}", resolved));
                        tracks.push(format!("app:{}", app));
                    }
                }

                // Track C: Microphone
                if let Some(m) = mic_source {
                    args.push(m);
                    tracks.push("mic".to_string());
                }

                (args, tracks)
            }
        } else if !config.excluded_apps.is_empty() {
            if !is_pipewire {
                eprintln!("PipeWire is not running (checked via pactl info); falling back to default output for excluded apps");
                let desktop = if enabled(&config.audio_output) {
                    config.audio_output.clone()
                } else {
                    "default_output".to_string()
                };
                if let Some(m) = mic_source {
                    if config.separate_audio_tracks {
                        (
                            vec![desktop, m],
                            vec!["game".to_string(), "mic".to_string()],
                        )
                    } else {
                        (vec![format!("{}|{}", desktop, m)], vec!["game".to_string()])
                    }
                } else {
                    (vec![desktop], vec!["game".to_string()])
                }
            } else {
                let mut excluded = Vec::new();
                for app in &config.excluded_apps {
                    let resolved = resolve_app_name(app, running_audio_apps);
                    if !excluded
                        .iter()
                        .any(|e: &String| e.eq_ignore_ascii_case(&resolved))
                    {
                        excluded.push(resolved);
                    }
                }
                let track_a = excluded
                    .iter()
                    .map(|a| format!("app-inverse:{}", a))
                    .collect::<Vec<_>>()
                    .join("|");

                let mut args = vec![track_a];
                let mut tracks = vec!["game".to_string()];

                if let Some(m) = mic_source {
                    if config.separate_audio_tracks {
                        args.push(m);
                        tracks.push("mic".to_string());
                    } else {
                        args[0] = format!("{}|{}", args[0], m);
                    }
                }

                (args, tracks)
            }
        } else {
            let desktop = if !config.audio_apps.is_empty() {
                Some(
                    config
                        .audio_apps
                        .iter()
                        .map(|a| format!("app:{}", a))
                        .collect::<Vec<_>>()
                        .join("|"),
                )
            } else {
                enabled(&config.audio_output).then(|| config.audio_output.clone())
            };

            let mut sources = Vec::new();
            let mut tracks = Vec::new();
            if let Some(d) = desktop {
                sources.push(d);
                tracks.push("game".to_string());
            }
            if let Some(m) = mic_source {
                sources.push(m);
                tracks.push("mic".to_string());
            }

            if config.separate_audio_tracks || sources.len() < 2 {
                (sources, tracks)
            } else {
                (vec![sources.join("|")], vec!["game".to_string()])
            }
        }
    }

    fn detect_installed(config: &Config) -> bool {
        std::path::Path::new("/usr/local/bin/gpu-screen-recorder").exists()
            || std::path::Path::new("/usr/bin/gpu-screen-recorder").exists()
            || crate::utils::find_in_path(&config.recorder_path).is_some()
    }

    fn state_dir() -> PathBuf {
        directories::ProjectDirs::from("com", "fclip", "fclip")
            .and_then(|d| d.state_dir().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::env::temp_dir().join("fclip"))
    }

    pub fn log_path() -> PathBuf {
        state_dir().join("recorder.log")
    }

    fn pid_file() -> PathBuf {
        crate::ipc::socket_path().with_extension("gsr.pid")
    }

    fn send_signal(pid: u32, sig: libc::c_int) -> bool {
        unsafe { libc::kill(pid as libc::pid_t, sig) == 0 }
    }

    /// Kills a gpu-screen-recorder left behind by a previous daemon that died without cleaning up
    /// (otherwise it keeps the encoder busy and the new one fails to start).
    pub fn cleanup_orphan() {
        let path = pid_file();
        if let Ok(pid_str) = std::fs::read_to_string(&path) {
            if let Ok(pid) = pid_str.trim().parse::<u32>() {
                let comm =
                    std::fs::read_to_string(format!("/proc/{}/comm", pid)).unwrap_or_default();
                if comm.trim().starts_with("gpu-screen-reco") {
                    send_signal(pid, libc::SIGINT);
                    let deadline = Instant::now() + Duration::from_secs(3);
                    while Instant::now() < deadline && Path::new(&format!("/proc/{}", pid)).exists()
                    {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    if Path::new(&format!("/proc/{}", pid)).exists() {
                        send_signal(pid, libc::SIGKILL);
                    }
                }
            }
            let _ = std::fs::remove_file(path);
        }
    }

    fn generate_thumbnail(base_save_path: &Path, video: &Path) {
        let out = crate::clip_index::thumb_path_for(base_save_path, video);
        crate::clip_index::generate_thumbnail(video, &out);
    }

    fn gsr_socket_path() -> PathBuf {
        crate::ipc::socket_path().with_extension("gsr.sock")
    }

    fn sessions_staging_dir(base_save_path: &Path) -> PathBuf {
        crate::clip_index::thumb_dir(base_save_path).join("active_sessions")
    }

    /// Serialized clip worker: executes `save-replay` IPC calls one at a time so each
    /// response correlates deterministically to its `ClipRequest`.
    fn spawn_clip_worker(shared: Arc<Shared>) -> Sender<ClipJob> {
        let (tx, rx) = mpsc::channel::<ClipJob>();
        std::thread::Builder::new()
            .name("fclip-clip-worker".into())
            .spawn(move || {
                while let Ok(mut job) = rx.recv() {
                    job.request.status = ClipRequestStatus::Saving;
                    let secs = if job.use_exact_seconds && job.request.requested_duration > 0 {
                        Some(job.request.requested_duration)
                    } else {
                        None
                    };
                    let res = job.backend.save_replay(secs, Some(job.restart_replay));
                    match res {
                        Ok(raw_path) => {
                            job.request.status = ClipRequestStatus::Processing;
                            finalize_clip_request(&shared, &mut job, raw_path);
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            job.request.status = ClipRequestStatus::Failed;
                            job.request.error = Some(msg.clone());
                            if let Ok(mut err) = shared.last_clip_error.lock() {
                                *err = Some(msg.clone());
                            }
                            if shared.notify.load(Ordering::Relaxed) {
                                notify_async("fclip - Clip Failed", &msg);
                            }
                        }
                    }
                    shared.pending_clip_requests.fetch_sub(1, Ordering::SeqCst);
                }
            })
            .ok();
        tx
    }

    /// Returns true if this caller is the first to claim `path` for finalization.
    /// Losers must return without touching the file or reporting an error:
    /// e.g. the session-recording path (`-ro` into active_sessions/) renames the
    /// file to <Game>/<Game>_Session_*.mp4, after which the stdout handler would
    /// otherwise validate the now-missing staging path and falsely report
    /// "Saved clip is empty or missing" for a clip that did save fine.
    fn claim_file(shared: &Shared, path: &Path) -> bool {
        match shared.handled_files.lock() {
            Ok(mut set) => set.insert(path.to_path_buf()),
            Err(_) => true,
        }
    }

    fn finalize_clip_request(shared: &Shared, job: &mut ClipJob, raw_path: PathBuf) {
        let saved_at = job.request.requested_at;
        let base_save_path = &job.base_save_path;
        // Same race as handle_saved_replay: if the stdout handler (or the session
        // path, for staging files) already claimed this file, don't re-process or
        // report it missing after the winner renamed it.
        if !claim_file(shared, &raw_path) {
            job.request.status = ClipRequestStatus::Completed;
            return;
        }
        if job.use_exact_seconds && job.request.requested_duration > 0 {
            trim_to_last(&raw_path, job.request.requested_duration);
        }
        let offset = shared.audio_offset_ms.load(Ordering::Relaxed);
        if offset != 0 {
            shift_audio(&raw_path, offset);
        }
        let saved = match job
            .request
            .label
            .as_deref()
            .map(|l| labelled_name(&raw_path, l))
        {
            Some(named) if std::fs::rename(&raw_path, &named).is_ok() => named,
            _ => raw_path,
        };
        let filename = saved
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        let (final_path, shown) = match &job.request.game {
            Some(game_name) => {
                let target_dir = base_save_path.join(game_name);
                let _ = std::fs::create_dir_all(&target_dir);
                let rest = filename.strip_prefix("Replay_").unwrap_or(&filename);
                let name = crate::clip_index::game_file_name(game_name, rest);
                let target = crate::clip_index::free_path(target_dir.join(name));
                if std::fs::rename(&saved, &target).is_ok() {
                    let shown_name = target
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    (target, format!("{}/{}", game_name, shown_name))
                } else {
                    (saved, filename)
                }
            }
            None => (saved, filename),
        };

        if let Ok(marks) = shared.markers.lock() {
            let duration = crate::clip_index::probe_duration(&final_path);
            let offsets = crate::markers::offsets_in_clip(&marks, saved_at, duration);
            crate::markers::save(base_save_path, &final_path, &offsets);
        }
        if let Ok(tracks) = shared.track_names.lock() {
            if !tracks.is_empty() {
                crate::tracks::save(base_save_path, &final_path, &tracks);
            }
        }
        // Validate that the final clip file exists and is valid media before confirming success.
        match crate::session::validate_media_file(&final_path) {
            crate::session::MediaIntegrity::Valid { .. } => {}
            crate::session::MediaIntegrity::Empty => {
                let msg = format!("Saved clip is empty or missing: {}", final_path.display());
                if let Ok(mut err) = shared.last_clip_error.lock() {
                    *err = Some(msg);
                }
                return;
            }
            crate::session::MediaIntegrity::Corrupted(reason) => {
                let msg = format!("Saved clip failed media validation: {reason}");
                if let Ok(mut err) = shared.last_clip_error.lock() {
                    *err = Some(msg);
                }
                return;
            }
        }

        generate_thumbnail(base_save_path, &final_path);

        // Associate clip with the active session if one was running when requested.
        if let Some(sid) = &job.request.session_id {
            if let Err(e) = SessionStore::attach_clip(base_save_path, sid, &final_path) {
                eprintln!("fclip: failed to attach clip to session {sid}: {e}");
            }
        }

        crate::clip_index::index().refresh();
        if let Ok(mut err) = shared.last_clip_error.lock() {
            *err = None;
        }
        if let Ok(mut last) = shared.last_saved.lock() {
            *last = Some(final_path.to_string_lossy().to_string());
        }
        shared.save_counter.fetch_add(1, Ordering::SeqCst);
        job.request.output_file = Some(final_path.clone());
        job.request.status = ClipRequestStatus::Completed;

        // Emit sound and notification ONLY after confirmed save & indexing.
        if shared.sound_enabled.load(Ordering::Relaxed) {
            let sp = shared
                .sound_path
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            crate::sound::play_save_sound(&sp);
        }
        if shared.notify.load(Ordering::Relaxed) {
            crate::utils::send_clip_notification(
                "fclip - Replay Saved",
                &format!("Saved to {}", shown),
                final_path,
            );
        }
    }

    /// Called from the stdout reader thread when legacy signal-only gpu-screen-recorder reports a saved replay.
    fn handle_saved_replay(shared: &Shared, base_save_path: &Path, saved: PathBuf) {
        // Session files under active_sessions/ are owned by finalize_active_session
        // (renamed to <Game>_Session_*.mp4 there); never treat them as replay clips.
        if saved.starts_with(sessions_staging_dir(base_save_path)) {
            return;
        }
        if !claim_file(shared, &saved) {
            return;
        }
        // The clip ends now; the steps below take a moment.
        let saved_at = SystemTime::now();
        let notify = shared.notify.load(Ordering::Relaxed);
        let game = shared.pending_game.lock().ok().and_then(|mut g| g.take());
        if let Some(secs) = shared.pending_trim.lock().ok().and_then(|mut t| t.take()) {
            trim_to_last(&saved, secs);
        }
        let offset = shared.audio_offset_ms.load(Ordering::Relaxed);
        if offset != 0 {
            shift_audio(&saved, offset);
        }
        let label = shared.pending_label.lock().ok().and_then(|mut l| l.take());
        let saved = match label.map(|l| labelled_name(&saved, &l)) {
            Some(named) if std::fs::rename(&saved, &named).is_ok() => named,
            _ => saved,
        };
        let filename = saved
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        let (final_path, shown) = match game {
            Some(game_name) => {
                let target_dir = base_save_path.join(&game_name);
                let _ = std::fs::create_dir_all(&target_dir);
                let rest = filename.strip_prefix("Replay_").unwrap_or(&filename);
                let name = crate::clip_index::game_file_name(&game_name, rest);
                let target = crate::clip_index::free_path(target_dir.join(name));
                if std::fs::rename(&saved, &target).is_ok() {
                    let shown_name = target
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    (target, format!("{}/{}", game_name, shown_name))
                } else {
                    (saved, filename)
                }
            }
            None => (saved, filename),
        };
        if notify {
            crate::utils::send_clip_notification(
                "fclip - Replay Saved",
                &format!("Saved to {}", shown),
                final_path.clone(),
            );
        }

        if let Ok(marks) = shared.markers.lock() {
            let duration = crate::clip_index::probe_duration(&final_path);
            let offsets = crate::markers::offsets_in_clip(&marks, saved_at, duration);
            crate::markers::save(base_save_path, &final_path, &offsets);
        }
        if let Ok(tracks) = shared.track_names.lock() {
            if !tracks.is_empty() {
                crate::tracks::save(base_save_path, &final_path, &tracks);
            }
        }
        // Validate that the final clip file exists and is valid media before confirming success.
        match crate::session::validate_media_file(&final_path) {
            crate::session::MediaIntegrity::Valid { .. } => {}
            crate::session::MediaIntegrity::Empty => {
                let msg = format!("Saved clip is empty or missing: {}", final_path.display());
                if let Ok(mut err) = shared.last_clip_error.lock() {
                    *err = Some(msg);
                }
                return;
            }
            crate::session::MediaIntegrity::Corrupted(reason) => {
                let msg = format!("Saved clip failed media validation: {reason}");
                if let Ok(mut err) = shared.last_clip_error.lock() {
                    *err = Some(msg);
                }
                return;
            }
        }

        generate_thumbnail(base_save_path, &final_path);
        if let Ok(mut last) = shared.last_saved.lock() {
            *last = Some(final_path.to_string_lossy().to_string());
        }
        shared.save_counter.fetch_add(1, Ordering::SeqCst);
    }

    /// ".Replay_x.mp4.trim.mp4" next to the clip: hidden, so the library ignores it.
    fn hidden_temp(path: &Path, tag: &str) -> PathBuf {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        path.with_file_name(format!(".{}.{}.mp4", name, tag))
    }

    /// "Replay_2026-11-16_00-47-30.mp4" + "dust2_3K" -> "Replay_2026-11-16_00-47-30_dust2_3K.mp4".
    fn labelled_name(path: &Path, label: &str) -> PathBuf {
        let clean: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        path.with_file_name(format!("{}_{}.mp4", stem, clean.trim_matches('_')))
    }

    /// Moves every audio track by `ms` to fix audio that runs ahead (positive: play later)
    /// or behind. The picture is copied; only the sound is encoded again, which is quick.
    /// (A plain `-itsoffset` stream copy doesn't survive in MP4.)
    fn shift_audio(path: &Path, ms: i32) {
        let filter = if ms > 0 {
            format!("adelay={}:all=1", ms)
        } else {
            format!(
                "atrim=start={:.3},asetpts=PTS-STARTPTS",
                -ms as f64 / 1000.0
            )
        };
        let tmp = hidden_temp(path, "sync");
        let ok = crate::utils::ffmpeg_cmd()
            .args(["-y", "-loglevel", "error", "-i"])
            .arg(path)
            .args([
                "-map", "0:v", "-map", "0:a?", "-c:v", "copy", "-af", &filter, "-c:a", "libopus",
                "-b:a", "160k",
            ])
            .arg(&tmp)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !(ok && std::fs::rename(&tmp, path).is_ok()) {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Keeps only the last `secs` seconds (stream copy, so it starts at the keyframe before).
    pub(crate) fn trim_to_last(path: &Path, secs: u32) {
        let duration = crate::clip_index::probe_duration(path);
        if duration <= secs as f64 + 0.05 {
            return;
        }
        let tmp = hidden_temp(path, "trim");
        // Stream copy starts at the keyframe before the cut; the mp4 edit list ffmpeg writes hides
        // the frames before it, so the clip is exactly `secs` long. make_zero would undo that.
        let ok = crate::utils::ffmpeg_cmd()
            .args(["-y", "-loglevel", "error", "-sseof"])
            .arg(format!("-{}", secs))
            .arg("-i")
            .arg(path)
            .args(["-map", "0", "-c", "copy"])
            .arg(&tmp)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && std::fs::rename(&tmp, path).is_ok() {
            return;
        }
        let _ = std::fs::remove_file(&tmp);
    }

    fn is_error_line(line: &str) -> bool {
        let l = line.to_ascii_lowercase();
        if l.contains("trying ") || l.contains("ignoring") || l.starts_with("gsr info") {
            return false;
        }
        l.starts_with("gsr error") || l.contains("error:") || l.contains(" failed")
    }

    impl Recorder {
        pub fn new(config: Config) -> Self {
            let gsr_caps = crate::gsr_ipc::probe_capabilities(&config.recorder_path);
            let installed = gsr_caps.installed || detect_installed(&config);
            let shared = Arc::new(Shared::default());
            let clip_tx = spawn_clip_worker(Arc::clone(&shared));
            Self {
                config,
                process: None,
                mode: RecordingMode::None,
                desired: RecordingMode::None,
                installed,
                gsr_caps,
                capture_state: CaptureLifecycle::Idle,
                replay_state: ReplayLifecycle::Disabled,
                session_state: SessionLifecycle::None,
                backend: None,
                clip_tx,
                next_clip_id: 1,
                active_session: None,
                session_monotonic_start: None,
                auto_record_blocked_game: None,
                shared,
                started_at: Instant::now(),
                restarts: 0,
                consecutive_failures: 0,
                next_restart: None,
                last_error: None,
                capture_target: String::new(),
                warnings: Vec::new(),
                current_record_path: None,
                record_started: None,
                current_game: None,
                profile: None,
                waiting_for_game: false,
                no_game_ticks: 0,
                denoise_available: false,
                last_monitor_check: Instant::now(),
                memory_fallback: false,
                last_memory_check: Instant::now(),
                last_app_check: Instant::now(),
                restart_after_save: None,
                replay_restart_pending: false,
                card: None,
                moved_ticks: 0,
                monitor_gone: None,
            }
            .with_flags()
        }

        #[cfg(test)]
        pub fn with_mock_backend(config: Config, backend: Arc<dyn CaptureBackend>) -> Self {
            let mut rec = Self::new(config);
            rec.installed = true;
            rec.gsr_caps = GsrCapabilities {
                installed: true,
                version: "mock".into(),
                supports_ipc: true,
                supports_replay_recording: true,
            };
            rec.backend = Some(backend);
            rec.capture_state = CaptureLifecycle::Running;
            rec.replay_state = ReplayLifecycle::Ready;
            rec.mode = RecordingMode::Replay;
            rec.desired = RecordingMode::Replay;
            rec
        }

        fn with_flags(self) -> Self {
            self.shared
                .notify
                .store(self.config.save_notification, Ordering::Relaxed);
            self.shared
                .sound_enabled
                .store(self.config.save_sound, Ordering::Relaxed);
            if let Ok(mut sp) = self.shared.sound_path.lock() {
                *sp = self.config.save_sound_path.clone();
            }
            self.shared
                .audio_offset_ms
                .store(self.config.audio_offset_ms, Ordering::Relaxed);
            self
        }

        pub fn config(&self) -> &Config {
            &self.config
        }

        pub fn update_config(&mut self, config: Config) -> Result<()> {
            // Only settings that change the gpu-screen-recorder command line require a restart;
            // theme, hotkeys, autostart etc. must not wipe the replay buffer.
            let recording_view = |c: &Config| {
                let mut c = c.clone();
                let d = Config::default();
                c.theme_palette = d.theme_palette;
                c.autostart = d.autostart;
                c.check_updates = d.check_updates;
                c.sidebar_width = d.sidebar_width;
                c.hotkey_replay = d.hotkey_replay;
                c.hotkey_replay_mod = d.hotkey_replay_mod;
                c.hotkey_record = d.hotkey_record;
                c.hotkey_record_mod = d.hotkey_record_mod;
                c.game_gpu = d.game_gpu;
                c.cleanup_enabled = d.cleanup_enabled;
                c.cleanup_max_gb = d.cleanup_max_gb;
                c.cleanup_old_enabled = d.cleanup_old_enabled;
                c.cleanup_old_days = d.cleanup_old_days;
                c.cleanup_sessions_max_gb = d.cleanup_sessions_max_gb;
                c.cleanup_sessions_old_days = d.cleanup_sessions_old_days;
                c.hotkey_backend = d.hotkey_backend;
                c.share_allow_ssh_fallback = d.share_allow_ssh_fallback;
                c.first_run_done = d.first_run_done;
                c.save_sound = d.save_sound;
                c.save_sound_path = d.save_sound_path.clone();
                c.save_notification = d.save_notification;
                c.capture_mode = d.capture_mode;
                // Per-game settings are applied through `profile` below.
                c.games = d.games;
                c.auto_game_profiles = d.auto_game_profiles;
                // Read when the buffer next starts; switching it alone must not drop the buffer.
                c.low_memory_guard = d.low_memory_guard;
                c.hotkey_short = d.hotkey_short;
                c.hotkey_short_mod = d.hotkey_short_mod;
                c.short_save_seconds = d.short_save_seconds;
                c.hotkey_screenshot = d.hotkey_screenshot;
                c.hotkey_screenshot_mod = d.hotkey_screenshot_mod;
                c.hotkey_marker = d.hotkey_marker;
                c.hotkey_marker_mod = d.hotkey_marker_mod;
                c.extra_hotkeys = d.extra_hotkeys;
                // The gain is applied live in the mic pipe; only whether the pipe is used matters.
                c.mic_gain = if !c.noise_suppression && (c.mic_gain - 1.0).abs() >= 0.01 {
                    2.0
                } else {
                    1.0
                };
                c.audio_offset_ms = d.audio_offset_ms;
                c.gamepad_hotkey = d.gamepad_hotkey;
                c.gamepad_buttons = d.gamepad_buttons.clone();
                c.noise_source = d.noise_source.clone();
                c
            };
            let needs_restart = recording_view(&self.config) != recording_view(&config);
            let mode_changed = self.config.capture_mode != config.capture_mode;

            self.config = config;
            self.shared
                .notify
                .store(self.config.save_notification, Ordering::Relaxed);
            self.shared
                .sound_enabled
                .store(self.config.save_sound, Ordering::Relaxed);
            if let Ok(mut sp) = self.shared.sound_path.lock() {
                *sp = self.config.save_sound_path.clone();
            }
            self.shared
                .audio_offset_ms
                .store(self.config.audio_offset_ms, Ordering::Relaxed);
            self.installed = detect_installed(&self.config);

            // The running game's profile was edited, or automatic profiles were switched on/off:
            // apply it now instead of when the game next opens or closes.
            let profile = self
                .current_game
                .as_deref()
                .and_then(|g| self.config.profile_for(g));
            let profile_changed = profile != self.profile && self.mode == RecordingMode::Replay;
            self.profile = profile;

            if mode_changed && self.mode != RecordingMode::Continuous {
                if self.config.is_game_mode() && self.current_game.is_none() {
                    // Switched to game mode on the desktop: turn the buffer off until a game opens.
                    self.enter_game_wait();
                    return Ok(());
                }
                if !self.config.is_game_mode() && self.waiting_for_game {
                    self.waiting_for_game = false;
                    return self.start_replay();
                }
            }

            // The card comes with the buffer's start; leaving game mode only takes it away.
            let needs_card = mode_changed && self.config.is_game_mode();
            if mode_changed {
                self.card = None;
            }
            if needs_restart || profile_changed || needs_card {
                self.restart()?;
            }
            Ok(())
        }

        pub fn set_denoise_available(&mut self, ok: bool) {
            if self.denoise_available != ok {
                self.denoise_available = ok;
                if self.is_running() {
                    let _ = self.restart();
                }
            }
        }

        /// Restarts the running replay buffer so new settings take effect.
        pub fn restart(&mut self) -> Result<()> {
            if self.is_session_recording() {
                self.replay_restart_pending = self.mode == RecordingMode::Replay;
                return Ok(());
            }
            self.replay_restart_pending = false;
            if self.process.is_some() {
                let desired = self.desired;
                self.kill_process(Duration::from_secs(3));
                self.mode = RecordingMode::None;
                self.desired = desired;
                if desired == RecordingMode::Replay {
                    self.start_replay()?;
                }
            }
            Ok(())
        }

        fn base_command(&self) -> Command {
            let mut cmd = Command::new(&self.config.recorder_path);

            // Inside Flatpak the sandbox already sets up Wayland and the libraries.
            if !Path::new("/.flatpak-info").exists() {
                // Some distros ship an ffmpeg6 compat dir; add it without clobbering the user's path.
                let mut paths: Vec<String> = ["/usr/lib64/ffmpeg6", "/usr/lib/ffmpeg6"]
                    .iter()
                    .filter(|p| Path::new(p).is_dir())
                    .map(|p| p.to_string())
                    .collect();
                if !paths.is_empty() {
                    if let Ok(existing) = std::env::var("LD_LIBRARY_PATH") {
                        if !existing.is_empty() {
                            paths.push(existing);
                        }
                    }
                    cmd.env("LD_LIBRARY_PATH", paths.join(":"));
                }
            }
            // gpu-screen-recorder refuses prime-run style variables; make sure a game launch
            // environment inherited by the daemon can't leak into it.
            cmd.env_remove("DRI_PRIME");
            cmd.env_remove("MESA_VK_DEVICE_SELECT");
            cmd
        }

        fn apply_quality_and_bitrate_args(&self, cmd: &mut Command) {
            let profile_kbps = self
                .profile
                .as_ref()
                .map(|p| p.bitrate_kbps)
                .filter(|k| *k > 0);
            let kbps = profile_kbps
                .unwrap_or(self.config.bitrate_kbps)
                .clamp(1000, 250000);
            // A game profile with its own bitrate always uses that bitrate as the limit.
            let quality = if profile_kbps.is_some() {
                "custom"
            } else {
                self.config.quality.as_str()
            };
            match quality {
                "qp_ultra" => {
                    cmd.arg("-bm").arg("qp").arg("-q").arg("ultra");
                }
                "qp_very_high" => {
                    cmd.arg("-bm").arg("qp").arg("-q").arg("very_high");
                }
                "qp_high" => {
                    cmd.arg("-bm").arg("qp").arg("-q").arg("high");
                }
                "qp_medium" => {
                    cmd.arg("-bm").arg("qp").arg("-q").arg("medium");
                }
                _ => {
                    cmd.arg("-bm").arg("cbr").arg("-q").arg(kbps.to_string());
                }
            }
        }

        /// gpu-screen-recorder `-a` values. Sources joined with `|` are mixed into one track;
        /// each separate `-a` becomes its own audio track.
        fn audio_args(&self) -> Vec<String> {
            let running_apps = list_running_audio_apps();
            let is_pw = is_pipewire_running();
            let heard = if self.config.separate_app_audio && self.config.auto_detect_apps {
                crate::audio_apps::remember(&running_apps);
                crate::audio_apps::load()
            } else {
                Vec::new()
            };
            // Apps picked from open windows are stored by program name; record their audio name.
            let mut cfg = self.config.clone();
            for list in [&mut cfg.separate_apps, &mut cfg.excluded_apps] {
                for app in list.iter_mut() {
                    *app = crate::audio_apps::resolve_key(app);
                }
            }
            let (args, tracks) =
                build_gsr_audio_args(&cfg, self.denoise_available, &running_apps, &heard, is_pw);
            if let Ok(mut t) = self.shared.track_names.lock() {
                *t = tracks;
            }
            args
        }

        pub fn is_running(&mut self) -> bool {
            self.process
                .as_mut()
                .map(|p| p.try_wait().map(|s| s.is_none()).unwrap_or(false))
                .unwrap_or(false)
        }

        fn resolve_target_monitor(&self) -> String {
            if !kms_capture_available() {
                return "portal".to_string();
            }
            if let Some(m) = self.game_monitor() {
                return m;
            }
            let is_auto = self.config.monitor.is_empty()
                || self.config.monitor.eq_ignore_ascii_case("auto")
                || self.config.monitor.eq_ignore_ascii_case("screen")
                || self.config.monitor.eq_ignore_ascii_case("focused");

            if !is_auto {
                // A switched-off monitor is gone for gpu-screen-recorder too: record
                // another one until it is back (`tick` then switches back).
                if self.config.monitor == "portal" || monitor_connected(&self.config.monitor) {
                    return self.config.monitor.clone();
                }
            }

            // Auto: record a monitor that is plugged into the encoder GPU, because
            // gpu-screen-recorder encodes on whichever GPU the monitor is connected to.
            let gpus = crate::hardware::gpu::get_gpus();
            let target_gpu = if !self.config.gpu.eq_ignore_ascii_case("auto") {
                gpus.iter()
                    .find(|g| g.matches(&self.config.gpu) && !g.connected_monitors.is_empty())
                    .or_else(|| gpus.iter().find(|g| g.is_primary))
                    .or_else(|| gpus.first())
            } else {
                gpus.iter().find(|g| g.is_primary).or_else(|| gpus.first())
            };

            if let Some(gpu) = target_gpu {
                if let Some(first_mon) = gpu.connected_monitors.first() {
                    return first_mon.clone();
                }
            }

            let monitors = crate::hardware::monitor::get_monitors();
            if let Some(mon) = monitors.first() {
                return mon.name.clone();
            }

            "focused".to_string()
        }

        /// The monitor the game is on, if that is the one to record.
        fn game_monitor(&self) -> Option<String> {
            if !self.follows_game() || self.config.monitor == "portal" {
                return None;
            }
            let names: Vec<String> = crate::hardware::monitor::get_monitors()
                .into_iter()
                .map(|m| m.name)
                .collect();
            crate::focus::game_monitor(&names)
        }

        /// Starts the card that replaces the picture while the player is out of the game.
        fn start_card(&mut self, cmd: &mut Command, monitor: &str) {
            self.card = None;
            if !self.config.is_game_mode()
                || matches!(monitor, "portal" | "focused")
                || !crate::focus::plugin_supported(&self.config.recorder_path)
            {
                return;
            }
            let title = "Not on the game screen";
            match crate::focus::Card::start(&state_dir(), monitor.to_string(), title.to_string()) {
                Ok(card) => {
                    cmd.arg("-p")
                        .arg(&card.plugin)
                        .env(crate::focus::CARD_ENV, &card.file);
                    self.card = Some(card);
                }
                Err(e) => eprintln!("fclip: focus card: {e}"),
            }
        }

        /// Record the monitor the game is on (game mode or the "record only game" option).
        pub fn follows_game(&self) -> bool {
            self.config.record_only_game || self.config.is_game_mode()
        }

        /// Roughly how big the replay buffer for `target` gets, with the game profile applied.
        fn estimated_buffer_mb(&self, target: &str) -> f64 {
            let mut cfg = self.config.clone();
            let profile = self.profile.clone().unwrap_or_default();
            if profile.fps > 0 {
                cfg.fps = profile.fps;
            }
            if profile.bitrate_kbps > 0 {
                cfg.bitrate_kbps = profile.bitrate_kbps;
                cfg.quality = "custom".into();
            }
            let size = parse_resolution(&profile.resolution)
                .or_else(|| parse_resolution(&self.config.resolution))
                .or_else(|| {
                    crate::hardware::monitor::get_monitors()
                        .iter()
                        .find(|m| m.name == target)
                        .and_then(|m| parse_resolution(&m.resolution))
                })
                .unwrap_or((1920, 1080));
            crate::config::estimated_buffer_mb(&cfg, size.0, size.1)
        }

        fn compute_warnings(&self, target: &str) -> Vec<String> {
            let mut warnings = Vec::new();
            let gpus = crate::hardware::gpu::get_gpus();
            if self.config.dual_gpu {
                let report = crate::hardware::gpu::dual_gpu_report(
                    &gpus,
                    &self.config.game_gpu,
                    &self.config.gpu,
                    target,
                );
                warnings.extend(report.problems);
            } else if let Some(enc) = crate::hardware::gpu::find_gpu(&gpus, &self.config.gpu) {
                if let Some(mon_gpu) = crate::hardware::gpu::gpu_for_monitor(&gpus, target) {
                    if mon_gpu.pci_id != enc.pci_id {
                        warnings.push(format!(
                            "{} is connected to {}, so encoding happens there instead of {}.",
                            target,
                            mon_gpu.short_name(),
                            enc.short_name()
                        ));
                    }
                }
            }
            warnings
        }

        fn build_command(&self, target_monitor: &str) -> Command {
            let mut cmd = self.base_command();
            cmd.arg("-w").arg(target_monitor).arg("-f").arg(
                self.profile
                    .as_ref()
                    .map(|p| p.fps)
                    .filter(|f| *f > 0)
                    .unwrap_or(self.config.fps)
                    .to_string(),
            );

            if target_monitor == "portal" {
                // Restore portal session so the desktop remembers permission and only asks once.
                cmd.arg("-restore-portal-session").arg("yes");
            }

            if let Some(res) = self
                .profile
                .as_ref()
                .map(|p| p.resolution.as_str())
                .filter(|s| !s.is_empty())
            {
                cmd.arg("-s").arg(res);
            } else if self.config.resolution != "Native" {
                cmd.arg("-s").arg(&self.config.resolution);
            }

            let codec = self.config.video_codec.as_str();
            // HDR needs a 10-bit codec and monitor (KMS) capture; the portal only gives SDR.
            let hdr = self.config.hdr && target_monitor != "portal";
            match (hdr, codec) {
                (true, "av1") => {
                    cmd.arg("-k").arg("av1_hdr");
                }
                (true, _) => {
                    cmd.arg("-k").arg("hevc_hdr");
                }
                (false, c) if !c.is_empty() && c != "auto" => {
                    cmd.arg("-k").arg(c);
                }
                _ => {}
            }

            self.apply_quality_and_bitrate_args(&mut cmd);
            cmd.arg("-c").arg("mp4");
            for audio in self.audio_args() {
                cmd.arg("-a").arg(audio);
            }
            cmd
        }

        /// Spawns gpu-screen-recorder with piped output and the reader threads that watch it.
        fn spawn(&mut self, mut cmd: Command, mode: RecordingMode) -> Result<()> {
            let _ = std::fs::create_dir_all(&self.config.save_path);
            let _ = std::fs::create_dir_all(state_dir());

            cmd.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            if let Ok(mut guard) = self.shared.last_stderr_error.lock() {
                *guard = None;
            }

            let mut child = cmd
                .spawn()
                .with_context(|| format!("failed to launch {}", self.config.recorder_path))?;

            let _ = std::fs::write(pid_file(), child.id().to_string());

            if let Some(stdout) = child.stdout.take() {
                let shared = Arc::clone(&self.shared);
                let base = self.config.save_path.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
                        let p = PathBuf::from(line.trim());
                        let is_video = matches!(
                            p.extension().and_then(|e| e.to_str()),
                            Some("mp4") | Some("mkv")
                        );
                        if is_video && p.is_file() {
                            handle_saved_replay(&shared, &base, p);
                        }
                    }
                });
            }

            if let Some(stderr) = child.stderr.take() {
                let shared = Arc::clone(&self.shared);
                let log = log_path();
                std::thread::spawn(move || {
                    // Start a fresh log when it grows too large.
                    let too_big = std::fs::metadata(&log)
                        .map(|m| m.len() > 2 * 1024 * 1024)
                        .unwrap_or(false);
                    let mut file = std::fs::OpenOptions::new()
                        .create(true)
                        .append(!too_big)
                        .write(true)
                        .truncate(too_big)
                        .open(&log)
                        .ok();
                    if let Some(f) = file.as_mut() {
                        let _ = writeln!(
                            f,
                            "--- {} gpu-screen-recorder started ---",
                            chrono::Local::now().format("%F %T")
                        );
                    }
                    for line in BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                        if line.contains("update fps:") {
                            continue;
                        }
                        if let Some(f) = file.as_mut() {
                            let _ = writeln!(f, "{}", line);
                        }
                        // "the monitor "DP-1" is connected to /dev/dri/card1, capturing and encoding on that gpu"
                        if let Some(idx) = line.find("connected to /dev/dri/") {
                            let rest = &line[idx + "connected to /dev/dri/".len()..];
                            let card: String = rest
                                .chars()
                                .take_while(|c| c.is_ascii_alphanumeric())
                                .collect();
                            if let Ok(mut c) = shared.encode_card.lock() {
                                *c = card;
                            }
                        }
                        if is_error_line(&line) {
                            if let Ok(mut e) = shared.last_stderr_error.lock() {
                                *e = Some(line.trim().to_string());
                            }
                        }
                    }
                });
            }

            self.process = Some(child);
            self.mode = mode;
            self.started_at = Instant::now();
            self.next_restart = None;
            Ok(())
        }

        pub fn start_replay(&mut self) -> Result<()> {
            if self.capture_state == CaptureLifecycle::Running && self.is_running() {
                return Ok(());
            }
            if self.process.is_some() {
                self.stop_process()?;
            }

            self.desired = RecordingMode::Replay;
            self.capture_state = CaptureLifecycle::Starting;
            self.replay_state = ReplayLifecycle::WarmingUp;
            self.waiting_for_game = false;
            self.last_error = None;
            self.restart_after_save = None;
            self.replay_restart_pending = false;

            let target_monitor = self.resolve_target_monitor();
            self.warnings = self.compute_warnings(&target_monitor);
            if !self.gsr_caps.unified_supported() && self.gsr_caps.installed {
                self.warnings.push(
                    "GPU Screen Recorder does not support -ro/-ipc; simultaneous session recording and clipping is unavailable."
                        .into(),
                );
            }
            self.capture_target = target_monitor.clone();

            let mut cmd = self.build_command(&target_monitor);
            self.start_card(&mut cmd, &target_monitor);
            cmd.arg("-r").arg(self.config.replay_seconds.to_string());
            let on_disk = buffer_on_disk(
                &self.config,
                self.memory_fallback,
                self.estimated_buffer_mb(&target_monitor),
                crate::config::available_ram_mb(),
                crate::config::total_ram_mb(),
            );
            self.memory_fallback =
                on_disk && !self.is_session_recording() && self.config.replay_storage != "disk";
            if self.memory_fallback {
                eprintln!(
                    "fclip: not enough free memory for a RAM replay buffer, keeping it on disk"
                );
                self.warnings
                    .push("Low memory: the replay buffer is kept on disk for now.".into());
            }
            if on_disk {
                cmd.arg("-replay-storage").arg("disk");
            }
            let restart = if self.config.restart_replay_on_save {
                "yes"
            } else {
                "no"
            };
            cmd.arg("-restart-replay-on-save").arg(restart);
            cmd.arg("-o").arg(&self.config.save_path);

            if self.gsr_caps.unified_supported() {
                let staging = sessions_staging_dir(&self.config.save_path);
                let _ = std::fs::create_dir_all(&staging);
                let sock = gsr_socket_path();
                let _ = std::fs::remove_file(&sock);
                cmd.arg("-ro").arg(&staging);
                cmd.arg("-ipc").arg(&sock);
                self.backend = Some(Arc::new(LiveGsrBackend::new(sock)));
            } else {
                self.backend = None;
            }

            let res = self.spawn(cmd, RecordingMode::Replay);
            match &res {
                Ok(()) => {
                    self.capture_state = CaptureLifecycle::Running;
                }
                Err(e) => {
                    self.capture_state = CaptureLifecycle::Failed;
                    self.replay_state = ReplayLifecycle::Failed;
                    self.last_error = Some(e.to_string());
                    self.schedule_restart();
                }
            }
            res
        }

        pub fn is_session_recording(&self) -> bool {
            self.session_state == SessionLifecycle::Recording
                || self.mode == RecordingMode::Continuous
        }

        pub fn start_recording(&mut self) -> Result<()> {
            self.auto_record_blocked_game = None;
            if self.session_state == SessionLifecycle::Recording {
                return Ok(());
            }

            // Unified Capture Engine path: start replay+IPC if needed, then start-replay-recording
            // on the SAME encoder process so instant replay stays active!
            if self.gsr_caps.unified_supported() || self.backend.is_some() {
                if self.backend.is_none()
                    || (self.process.is_none() && self.gsr_caps.version != "mock")
                {
                    self.start_replay()?;
                }
                if let Some(backend) = self.backend.clone() {
                    if !backend.is_ready() {
                        let deadline = Instant::now() + Duration::from_secs(3);
                        while Instant::now() < deadline && !backend.is_ready() {
                            std::thread::sleep(Duration::from_millis(25));
                        }
                    }
                    self.session_state = SessionLifecycle::Starting;
                    if let Err(e) = backend.start_replay_recording() {
                        self.session_state = SessionLifecycle::Failed;
                        self.last_error = Some(format!("Failed to start session recording: {e}"));
                        return Err(e);
                    }
                    let game_name = self
                        .current_game
                        .clone()
                        .or_else(|| {
                            crate::hardware::game_detector::detect_current_game(&self.config.games)
                                .map(|g| g.name)
                        })
                        .unwrap_or_else(|| "Desktop".to_string());
                    let sid = generate_session_id(&game_name);
                    let mut sess = GameSession::new(
                        sid.clone(),
                        game_name.clone(),
                        SessionCaptureConfig {
                            fps: self
                                .profile
                                .as_ref()
                                .map(|p| p.fps)
                                .filter(|&f| f > 0)
                                .unwrap_or(self.config.fps),
                            bitrate_kbps: self
                                .profile
                                .as_ref()
                                .map(|p| p.bitrate_kbps)
                                .filter(|&k| k > 0)
                                .unwrap_or(self.config.bitrate_kbps),
                            resolution: self
                                .profile
                                .as_ref()
                                .map(|p| p.resolution.clone())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| self.config.resolution.clone()),
                            codec: self.config.video_codec.clone(),
                        },
                    );
                    sess.status = SessionLifecycle::Recording;
                    let mut store = SessionStore::load(&self.config.save_path);
                    store.upsert(sess.clone());
                    store.save(&self.config.save_path);

                    if let Ok(mut guard) = self.shared.active_session_id.lock() {
                        *guard = Some(sid);
                    }
                    if let Ok(mut marks) = self.shared.active_session_markers.lock() {
                        marks.clear();
                    }
                    self.active_session = Some(sess);
                    self.session_monotonic_start = Some(Instant::now());
                    self.session_state = SessionLifecycle::Recording;
                    self.last_error = None;
                    if self.config.save_notification {
                        notify_async(
                            "fclip - Recording Started",
                            &format!(
                                "Recording session for {} (instant replay active)",
                                game_name
                            ),
                        );
                    }
                    return Ok(());
                }
            }

            // Legacy fallback when GSR lacks -ro/-ipc.
            if self.process.is_some() {
                self.stop_process()?;
            }

            self.desired = RecordingMode::Continuous;
            self.capture_state = CaptureLifecycle::Starting;
            self.session_state = SessionLifecycle::Recording;
            self.last_error = None;

            let target_monitor = self.resolve_target_monitor();
            self.warnings = self.compute_warnings(&target_monitor);
            self.capture_target = target_monitor.clone();

            let mut cmd = self.build_command(&target_monitor);
            self.start_card(&mut cmd, &target_monitor);

            let _ = std::fs::create_dir_all(&self.config.save_path);
            let detected = crate::hardware::game_detector::detect_current_game(&self.config.games);
            let save_target = if let Some(game) = detected {
                let game_dir = self.config.save_path.join(&game.name);
                let _ = std::fs::create_dir_all(&game_dir);
                let rest = chrono::Local::now()
                    .format("%Y-%m-%d_%H-%M-%S.mp4")
                    .to_string();
                let name = crate::clip_index::game_file_name(&game.name, &rest);
                crate::clip_index::free_path(game_dir.join(name))
            } else {
                let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
                self.config
                    .save_path
                    .join(format!("record_{}.mp4", timestamp))
            };
            register_active_file(&save_target);
            cmd.arg("-o").arg(&save_target);
            self.current_record_path = Some(save_target);
            self.record_started = Some(SystemTime::now());

            let res = self.spawn(cmd, RecordingMode::Continuous);
            match &res {
                Ok(()) => {
                    self.capture_state = CaptureLifecycle::Running;
                }
                Err(e) => {
                    self.capture_state = CaptureLifecycle::Failed;
                    self.session_state = SessionLifecycle::Failed;
                    self.last_error = Some(e.to_string());
                    // Fall back to the replay buffer instead of leaving nothing running.
                    self.desired = RecordingMode::Replay;
                    self.schedule_restart();
                }
            }
            res
        }

        /// Stops only the active full-session recording, leaving the replay buffer running.
        pub fn stop_session_recording(&mut self) -> Result<()> {
            self.auto_record_blocked_game = self.current_game.clone();
            if self.mode != RecordingMode::Continuous
                && self.session_state == SessionLifecycle::Recording
            {
                return self.finalize_active_session(true);
            }
            if self.mode == RecordingMode::Continuous {
                self.stop_process()?;
                self.session_state = SessionLifecycle::None;
                if !self.config.is_game_mode() || self.current_game.is_some() {
                    let _ = self.start_replay();
                }
            }
            Ok(())
        }

        fn finalize_active_session(&mut self, _notify: bool) -> Result<()> {
            if self.session_state != SessionLifecycle::Recording {
                return Ok(());
            }
            self.session_state = SessionLifecycle::Finalizing;
            let raw_path = match self.backend.as_ref() {
                Some(b) => b.stop_replay_recording(),
                None => Err(anyhow::anyhow!(
                    "No capture backend for session finalization"
                )),
            };
            let mut sess = self.active_session.take();
            let mono_start = self.session_monotonic_start.take();
            let markers = self
                .shared
                .active_session_markers
                .lock()
                .map(|mut m| std::mem::take(&mut *m))
                .unwrap_or_default();
            if let Ok(mut sid) = self.shared.active_session_id.lock() {
                *sid = None;
            }

            let base = self.config.save_path.clone();
            let tracks = self
                .shared
                .track_names
                .lock()
                .map(|t| t.clone())
                .unwrap_or_default();

            match raw_path {
                Ok(raw) => {
                    // Claim it so the stdout handler doesn't also finalize (and then
                    // fail validation on) the staging path once we rename it away.
                    let _ = claim_file(&self.shared, &raw);
                    let game_name = sess
                        .as_ref()
                        .map(|s| s.game.clone())
                        .unwrap_or_else(|| "Desktop".into());
                    let target_dir = if game_name == "Desktop" {
                        base.clone()
                    } else {
                        base.join(&game_name)
                    };
                    let _ = std::fs::create_dir_all(&target_dir);
                    let ts = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
                    let name = if game_name == "Desktop" {
                        format!("Session_{ts}.mp4")
                    } else {
                        crate::clip_index::game_file_name(&game_name, &format!("Session_{ts}.mp4"))
                    };
                    let final_path = crate::clip_index::free_path(target_dir.join(name));
                    register_active_file(&final_path);
                    let moved = if std::fs::rename(&raw, &final_path).is_ok() {
                        final_path
                    } else {
                        raw
                    };

                    if let Some(ref mut s) = sess {
                        s.ended_at = Some(SystemTime::now());
                        s.duration_secs = mono_start
                            .map(|st| st.elapsed().as_secs_f64())
                            .unwrap_or_else(|| crate::clip_index::probe_duration(&moved));
                        s.recording_path = Some(moved.clone());
                        s.markers = markers.clone();
                        s.status = SessionLifecycle::Completed;

                        let mut store = SessionStore::load(&base);
                        // Preserve any clips added by the background clip worker during the session.
                        if let Some(existing) = store.sessions.iter().find(|ex| ex.id == s.id) {
                            for c in &existing.clip_paths {
                                if !s.clip_paths.contains(c) {
                                    s.clip_paths.push(c.clone());
                                }
                            }
                        }
                        store.upsert(s.clone());
                        store.save(&base);
                    }

                    let moved_bg = moved.clone();
                    let shared = Arc::clone(&self.shared);
                    std::thread::spawn(move || {
                        let legacy_marks: Vec<crate::markers::Mark> = markers
                            .iter()
                            .map(|m| crate::markers::Mark {
                                t: m.t_secs,
                                kind: m.kind,
                            })
                            .collect();
                        crate::markers::save(&base, &moved_bg, &legacy_marks);
                        if !tracks.is_empty() {
                            crate::tracks::save(&base, &moved_bg, &tracks);
                        }
                        generate_thumbnail(&base, &moved_bg);
                        unregister_active_file(&moved_bg);
                        crate::clip_index::index().refresh();
                        if let Ok(mut last) = shared.last_saved.lock() {
                            *last = Some(moved_bg.to_string_lossy().to_string());
                        }
                        shared.save_counter.fetch_add(1, Ordering::SeqCst);
                        // if notify {
                        //     notify_async(
                        //         "fclip - Session Saved",
                        //         &format!(
                        //             "Saved session: {}",
                        //             moved_bg.file_name().unwrap_or_default().to_string_lossy()
                        //         ),
                        //     );
                        // }
                    });
                    self.session_state = SessionLifecycle::Completed;
                    Ok(())
                }
                Err(e) => {
                    if let Some(ref mut s) = sess {
                        s.ended_at = Some(SystemTime::now());
                        s.status = SessionLifecycle::Failed;
                        let mut store = SessionStore::load(&base);
                        store.upsert(s.clone());
                        store.save(&base);
                    }
                    self.session_state = SessionLifecycle::Failed;
                    self.last_error = Some(e.to_string());
                    Err(e)
                }
            }
        }

        /// Sends SIGINT, waits for a clean exit and escalates to SIGKILL after `grace`.
        fn kill_process(&mut self, grace: Duration) -> bool {
            let Some(mut child) = self.process.take() else {
                return false;
            };
            let graceful = send_signal(child.id(), libc::SIGINT);
            let start = Instant::now();
            let mut exited_cleanly = false;
            while start.elapsed() < grace {
                if let Ok(Some(status)) = child.try_wait() {
                    exited_cleanly = status.success() || status.code().is_none();
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
                exited_cleanly = false;
            }
            let _ = child.wait();
            self.card = None;
            let _ = std::fs::remove_file(pid_file());
            graceful && exited_cleanly
        }

        /// Stops whatever is running without changing what the user asked for.
        fn stop_process(&mut self) -> Result<()> {
            if self.mode == RecordingMode::Continuous {
                self.session_state = SessionLifecycle::None;
            } else if self.session_state == SessionLifecycle::Recording {
                let _ = self.finalize_active_session(false);
            }
            let was = self.mode;
            self.capture_state = CaptureLifecycle::Stopping;
            // Finalizing a long mp4 can take a while; don't cut it off early.
            let grace = if was == RecordingMode::Continuous {
                Duration::from_secs(10)
            } else {
                Duration::from_secs(3)
            };
            let clean = self.kill_process(grace);
            self.mode = RecordingMode::None;
            self.capture_state = CaptureLifecycle::Idle;
            self.replay_state = ReplayLifecycle::Disabled;
            if self.gsr_caps.version != "mock" {
                self.backend = None;
            }
            let _ = std::fs::remove_file(gsr_socket_path());

            if was == RecordingMode::Continuous {
                if let Some(path) = self.current_record_path.take() {
                    if clean && path.is_file() {
                        notify_async(
                            "fclip",
                            &format!(
                                "Recording saved: {}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ),
                        );
                        let base = self.config.save_path.clone();
                        let shared = Arc::clone(&self.shared);
                        let started = self.record_started.take();
                        std::thread::spawn(move || {
                            if let (Some(start), Ok(marks)) = (started, shared.markers.lock()) {
                                let duration = crate::clip_index::probe_duration(&path);
                                let offsets =
                                    crate::markers::offsets_since(&marks, start, duration);
                                crate::markers::save(&base, &path, &offsets);
                            }
                            if let Ok(tracks) = shared.track_names.lock() {
                                if !tracks.is_empty() {
                                    crate::tracks::save(&base, &path, &tracks);
                                }
                            }
                            generate_thumbnail(&base, &path);
                            unregister_active_file(&path);
                            crate::clip_index::index().refresh();
                            if let Ok(mut last) = shared.last_saved.lock() {
                                *last = Some(path.to_string_lossy().to_string());
                            }
                            shared.save_counter.fetch_add(1, Ordering::SeqCst);
                        });
                    } else if !clean {
                        unregister_active_file(&path);
                        notify_async(
                            "fclip",
                            "Recording was interrupted; the file may be incomplete.",
                        );
                    } else {
                        unregister_active_file(&path);
                    }
                }
            }
            Ok(())
        }

        pub fn stop(&mut self) -> Result<()> {
            self.desired = RecordingMode::None;
            self.next_restart = None;
            if self.gsr_caps.version == "mock" {
                if self.session_state == SessionLifecycle::Recording {
                    let _ = self.finalize_active_session(false);
                }
                if let Some(b) = &self.backend {
                    let _ = b.stop();
                }
                self.capture_state = CaptureLifecycle::Idle;
                self.replay_state = ReplayLifecycle::Disabled;
                self.mode = RecordingMode::None;
                return Ok(());
            }
            self.stop_process()
        }

        fn schedule_restart(&mut self) {
            self.consecutive_failures += 1;
            if self.consecutive_failures > MAX_CONSECUTIVE_FAILURES {
                self.desired = RecordingMode::None;
                self.next_restart = None;
                notify_async(
                    "fclip - Recorder stopped",
                    &format!(
                        "gpu-screen-recorder keeps crashing. {}",
                        self.last_error.clone().unwrap_or_default()
                    ),
                );
                return;
            }
            // 1s, 2s, 4s, 8s ... capped at 30s.
            let delay =
                Duration::from_secs((1u64 << (self.consecutive_failures - 1).min(5)).min(30));
            self.next_restart = Some(Instant::now() + delay);
        }

        /// Watchdog step, called periodically by the daemon. Detects a crashed
        /// recorder and restarts it with exponential backoff.
        pub fn tick(&mut self) {
            if let Some(child) = self.process.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    self.process = None;
                    self.card = None;
                    let was = self.mode;
                    self.mode = RecordingMode::None;
                    let _ = std::fs::remove_file(pid_file());

                    // A long healthy run resets the failure streak.
                    if self.started_at.elapsed() > Duration::from_secs(60) {
                        self.consecutive_failures = 0;
                    }
                    let stderr_err = self
                        .shared
                        .last_stderr_error
                        .lock()
                        .ok()
                        .and_then(|e| e.clone());
                    let reason = stderr_err
                        .unwrap_or_else(|| format!("gpu-screen-recorder exited ({})", status));
                    self.last_error = Some(reason.clone());
                    eprintln!("fclip: recorder exited unexpectedly: {}", reason);

                    if was == RecordingMode::Continuous {
                        notify_async("fclip - Recording stopped", &reason);
                        if let Some(p) = self.current_record_path.take() {
                            unregister_active_file(&p);
                        }
                        // Don't silently start a new continuous file; go back to the replay buffer.
                        self.desired = RecordingMode::Replay;
                    }
                    self.capture_state = CaptureLifecycle::Failed;
                    self.replay_state = ReplayLifecycle::Failed;
                    if self.session_state == SessionLifecycle::Recording {
                        self.auto_record_blocked_game = self.current_game.clone();
                        self.session_monotonic_start = None;
                        if let Ok(mut id) = self.shared.active_session_id.lock() {
                            *id = None;
                        }
                        if let Some(mut sess) = self.active_session.take() {
                            sess.ended_at = Some(SystemTime::now());
                            sess.status = SessionLifecycle::Failed;
                            let mut store = SessionStore::load(&self.config.save_path);
                            store.upsert(sess);
                            store.save(&self.config.save_path);
                        }
                        self.session_state = SessionLifecycle::Failed;
                    }
                    if self.desired != RecordingMode::None {
                        self.restarts += 1;
                        self.schedule_restart();
                    }
                }
            }

            if self.capture_state == CaptureLifecycle::Running
                && self.replay_state == ReplayLifecycle::WarmingUp
                && (self.started_at.elapsed() >= Duration::from_secs(2)
                    || self.backend.as_ref().is_some_and(|b| b.is_ready()))
            {
                self.replay_state = ReplayLifecycle::Ready;
            }

            if self.process.is_none() && self.desired != RecordingMode::None {
                if let Some(at) = self.next_restart {
                    if Instant::now() >= at {
                        self.next_restart = None;
                        let _ = match self.desired {
                            RecordingMode::Replay => self.start_replay(),
                            RecordingMode::Continuous => self.start_recording(),
                            RecordingMode::None => Ok(()),
                        };
                    }
                }
            }

            if self.replay_restart_pending && !self.is_session_recording() {
                let _ = self.restart();
            }

            // Automatic app tracks: notice apps that started playing without a track of their own.
            if self.mode == RecordingMode::Replay
                && self.process.is_some()
                && self.config.separate_app_audio
                && self.config.auto_detect_apps
                && self.last_app_check.elapsed() >= Duration::from_secs(10)
            {
                self.last_app_check = Instant::now();
                let running = list_running_audio_apps();
                crate::audio_apps::remember(&running);
                let tracks = self
                    .shared
                    .track_names
                    .lock()
                    .map(|t| t.clone())
                    .unwrap_or_default();
                let has_track = |app: &str| {
                    tracks.iter().any(|t| {
                        t.strip_prefix("app:")
                            .is_some_and(|n| n.eq_ignore_ascii_case(app))
                    })
                };
                let excluded = |app: &str| {
                    self.config
                        .excluded_apps
                        .iter()
                        .any(|e| crate::audio_apps::resolve_key(e).eq_ignore_ascii_case(app))
                };
                let new_app = running
                    .iter()
                    .any(|a| !crate::audio_apps::is_ignored(a) && !excluded(a) && !has_track(a));
                if new_app && self.restart_after_save.is_none() {
                    self.restart_after_save = Some(self.shared.save_counter.load(Ordering::SeqCst));
                }
            }
            if let Some(at) = self.restart_after_save {
                if !self.is_session_recording()
                    && self.shared.save_counter.load(Ordering::SeqCst) > at
                {
                    eprintln!("fclip: restarting the replay buffer to give newly heard apps their own track");
                    let _ = self.restart();
                }
            }

            // Memory running low with the buffer in RAM: move it to disk before the system
            // starts killing programs (likely the game). Going back to RAM waits for the next
            // buffer start, since every switch drops the buffered seconds.
            if self.mode == RecordingMode::Replay
                && self.process.is_some()
                && self.config.replay_storage != "disk"
                && self.config.low_memory_guard
                && !self.memory_fallback
                && self.last_memory_check.elapsed() >= Duration::from_secs(5)
            {
                self.last_memory_check = Instant::now();
                let (avail, total) = (
                    crate::config::available_ram_mb(),
                    crate::config::total_ram_mb(),
                );
                if total > 0.0 && avail > 0.0 && avail / total * 100.0 < LOW_MEMORY_PCT {
                    self.memory_fallback = true;
                    let _ = self.stop_process();
                    let _ = self.start_replay();
                    crate::utils::send_notification(
                    "fclip",
                    "Memory is running low, so the replay buffer moved to disk. Clips are still saved normally.",
                    "dialog-warning",
                );
                }
            }

            self.check_monitor_gone();

            // Recording a stand-in monitor: go back to the chosen one once it is on again.
            if self.mode == RecordingMode::Replay
                && self.process.is_some()
                && !self.is_session_recording()
                && !self.follows_game()
                && self.capture_target != self.config.monitor
                && self.last_monitor_check.elapsed() >= Duration::from_secs(5)
            {
                self.last_monitor_check = Instant::now();
                if self.resolve_target_monitor() == self.config.monitor {
                    let _ = self.stop_process();
                    let _ = self.start_replay();
                }
            }
        }

        /// The recorded monitor was switched off or unplugged: gpu-screen-recorder keeps
        /// running without a picture, so another monitor is recorded until it is back.
        fn check_monitor_gone(&mut self) {
            let watched = self.mode == RecordingMode::Replay
                && self.process.is_some()
                && !self.is_session_recording();
            if !watched || crate::hardware::monitor::connector_connected(&self.capture_target) {
                self.monitor_gone = None;
                return;
            }
            // Monitors drop out for a moment when they change their mode or wake up.
            if self.monitor_gone.get_or_insert_with(Instant::now).elapsed()
                < Duration::from_secs(10)
            {
                return;
            }
            self.monitor_gone = None;
            let next = self.resolve_target_monitor();
            if next == self.capture_target || !crate::hardware::monitor::connector_connected(&next)
            {
                return;
            }
            let body = format!(
                "{} is off or unplugged, so {} is recorded for now.",
                self.capture_target, next
            );
            eprintln!("fclip: {body}");
            let _ = self.stop_process();
            let _ = self.start_replay();
            notify_async("fclip", &body);
        }

        pub fn status(&mut self) -> StatusResponse {
            let running = if self.gsr_caps.version == "mock" {
                self.capture_state == CaptureLifecycle::Running
            } else {
                self.is_running()
            };
            let effective_mode = if self.session_state == SessionLifecycle::Recording {
                RecordingMode::Continuous
            } else if running {
                self.mode
            } else {
                RecordingMode::None
            };
            let session_duration_secs = self
                .session_monotonic_start
                .map(|s| s.elapsed().as_secs())
                .unwrap_or(0);
            StatusResponse {
                recording: running && effective_mode != RecordingMode::None,
                mode: format!("{:?}", effective_mode),
                is_installed: self.installed,
                last_error: self.last_error.clone(),
                warnings: self.warnings.clone(),
                encode_card: self
                    .shared
                    .encode_card
                    .lock()
                    .map(|c| c.clone())
                    .unwrap_or_default(),
                capture_target: self.capture_target.clone(),
                restarts: self.restarts,
                last_saved: self.shared.last_saved.lock().ok().and_then(|l| l.clone()),
                save_counter: self.shared.save_counter.load(Ordering::SeqCst),
                game: self.current_game.clone(),
                waiting_for_game: self.waiting_for_game,
                captured_hotkey: None,
                captured_hotkey_seq: 0,
                capture_state: self.capture_state.as_str().to_string(),
                replay_state: self.replay_state.as_str().to_string(),
                session_state: self.session_state.as_str().to_string(),
                active_session_id: self.active_session.as_ref().map(|s| s.id.clone()),
                session_duration_secs,
                replay_ready: running && self.replay_state == ReplayLifecycle::Ready,
                session_recording: self.is_session_recording(),
                pending_clip_requests: self.shared.pending_clip_requests.load(Ordering::SeqCst)
                    as usize,
                last_clip_error: self
                    .shared
                    .last_clip_error
                    .lock()
                    .ok()
                    .and_then(|e| e.clone()),
                gsr_unified_supported: self.gsr_caps.unified_supported(),
            }
        }

        pub fn save_replay(&mut self) -> Result<()> {
            if let Some(backend) = self.backend.clone() {
                return self.enqueue_clip_request(
                    backend,
                    self.config.replay_seconds,
                    None,
                    None,
                    self.config.restart_replay_on_save,
                    false,
                );
            }
            // Legacy fallback (GSR < 5.10.2 without -ipc).
            if let Ok(mut t) = self.shared.pending_trim.lock() {
                *t = Some(self.config.replay_seconds);
            }
            if let Ok(mut l) = self.shared.pending_label.lock() {
                *l = None;
            }
            self.save_with_signal(libc::SIGUSR1, None)
        }

        /// Saves only the last `seconds` of the buffer (rounded up to 10, 30, 60 or 300 s, the
        /// lengths gpu-screen-recorder offers). Never clears the buffer. Used by auto clips.
        pub fn save_last(&mut self, seconds: u32, game: Option<String>) -> Result<()> {
            self.save_last_named(seconds, game, None)
        }

        /// Like `save_last`, and the clip's file name ends with `label` (e.g. "dust2_3K").
        pub fn save_last_named(
            &mut self,
            seconds: u32,
            game: Option<String>,
            label: Option<String>,
        ) -> Result<()> {
            if let Some(backend) = self.backend.clone() {
                return self.enqueue_clip_request(
                    backend,
                    seconds.min(300),
                    game,
                    label,
                    false,
                    true,
                );
            }
            if let Ok(mut l) = self.shared.pending_label.lock() {
                *l = label;
            }
            let offset = match seconds {
                0..=10 => 1,
                11..=30 => 2,
                31..=60 => 3,
                _ => 4,
            };
            if let Ok(mut t) = self.shared.pending_trim.lock() {
                *t = Some(seconds.min(300));
            }
            self.save_with_signal(libc::SIGRTMIN() + offset, game)
        }

        fn enqueue_clip_request(
            &mut self,
            backend: Arc<dyn CaptureBackend>,
            seconds: u32,
            game: Option<String>,
            label: Option<String>,
            restart_replay: bool,
            use_exact_seconds: bool,
        ) -> Result<()> {
            if self.waiting_for_game {
                anyhow::bail!(
                    "No game is running. In Game mode the replay buffer starts when a game opens."
                );
            }
            if self.capture_state != CaptureLifecycle::Running
                || (self.gsr_caps.version != "mock" && !self.is_running())
            {
                anyhow::bail!("Replay buffer is not running");
            }
            let game = game.or_else(|| {
                self.current_game.clone().or_else(|| {
                    crate::hardware::game_detector::detect_current_game(&self.config.games)
                        .map(|g| g.name)
                })
            });
            let id = self.next_clip_id;
            self.next_clip_id += 1;
            let session_id = self.active_session.as_ref().map(|s| s.id.clone());
            let req = ClipRequest::new(id, session_id, game, seconds, label);
            self.shared
                .pending_clip_requests
                .fetch_add(1, Ordering::SeqCst);
            if self
                .clip_tx
                .send(ClipJob {
                    request: req,
                    backend,
                    base_save_path: self.config.save_path.clone(),
                    restart_replay,
                    use_exact_seconds,
                })
                .is_err()
            {
                self.shared
                    .pending_clip_requests
                    .fetch_sub(1, Ordering::SeqCst);
                anyhow::bail!("Clip worker thread is not running");
            }
            Ok(())
        }

        fn save_with_signal(&mut self, signal: libc::c_int, game: Option<String>) -> Result<()> {
            if self.waiting_for_game {
                anyhow::bail!(
                    "No game is running. In Game mode the replay buffer starts when a game opens."
                );
            }
            if self.mode != RecordingMode::Replay || !self.is_running() {
                anyhow::bail!("Replay buffer is not running");
            }
            let pid = self.process.as_ref().map(|c| c.id()).unwrap_or(0);

            let game = game.or_else(|| {
                crate::hardware::game_detector::detect_current_game(&self.config.games)
                    .map(|g| g.name)
            });
            if let Ok(mut g) = self.shared.pending_game.lock() {
                *g = game;
            }

            if !send_signal(pid, signal) {
                anyhow::bail!("Failed to signal gpu-screen-recorder");
            }
            Ok(())
        }

        /// Remembers this moment; it shows as a marker in clips and sessions that contain it.
        pub fn add_marker(&mut self) -> Result<()> {
            let running = self.capture_state == CaptureLifecycle::Running || self.is_running();
            if !running {
                anyhow::bail!("Nothing is being recorded");
            }
            self.push_marks(crate::markers::MarkKind::Marker, 1);
            if self.config.save_notification {
                notify_async("fclip", "Marker added");
            }
            Ok(())
        }

        fn push_marks(&mut self, kind: crate::markers::MarkKind, count: u32) {
            let now = SystemTime::now();
            if let Ok(mut marks) = self.shared.markers.lock() {
                // Keep replay marks for up to 2 hours, but active session markers are
                // stored separately and never pruned during a session.
                marks.retain(|(m, _)| {
                    now.duration_since(*m)
                        .map(|d| d.as_secs() < 7200)
                        .unwrap_or(false)
                });
                marks.extend(std::iter::repeat_n((now, kind), count as usize));
            }
            if let Some(mono) = self.session_monotonic_start {
                let t_secs = mono.elapsed().as_secs_f64();
                if let Ok(mut smarks) = self.shared.active_session_markers.lock() {
                    for _ in 0..count {
                        smarks.push(SessionMarker {
                            t_secs,
                            wall_time: now,
                            kind,
                            label: None,
                        });
                    }
                }
            }
        }

        /// Saves a PNG of the recorded monitor into the clip folder (in the background).
        pub fn take_screenshot(&mut self) -> Result<()> {
            let target = if self.capture_target.is_empty() {
                self.resolve_target_monitor()
            } else {
                self.capture_target.clone()
            };
            if target == "portal" || target.is_empty() {
                anyhow::bail!(
                    "Screenshots need a monitor to capture; choose one in Settings > Recording."
                );
            }
            let game = self.current_game.clone().or_else(|| {
                crate::hardware::game_detector::detect_current_game(&self.config.games)
                    .map(|g| g.name)
            });
            let dir = match &game {
                Some(g) => self.config.save_path.join(g),
                None => self.config.save_path.clone(),
            };
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!(
                "Screenshot_{}.png",
                chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")
            ));
            let mut cmd = self.base_command();
            cmd.arg("-w")
                .arg(&target)
                .arg("-o")
                .arg(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let (sound, notify) = (self.config.save_sound, self.config.save_notification);
            let sound_file = self.config.save_sound_path.clone();
            std::thread::spawn(move || {
                let ok = cmd.status().map(|s| s.success()).unwrap_or(false) && path.is_file();
                if ok {
                    if sound {
                        crate::sound::play_save_sound(&sound_file);
                    }
                    if notify {
                        let name = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string();
                        notify_async("fclip - Screenshot", &format!("Saved {}", name));
                    }
                } else {
                    notify_async("fclip", "Screenshot failed");
                }
            });
            Ok(())
        }

        /// Game mode with nothing to record: stop the buffer and wait for a game.
        pub fn enter_game_wait(&mut self) {
            if self.mode == RecordingMode::Continuous {
                return;
            }
            let _ = self.stop_process();
            self.desired = RecordingMode::None;
            self.next_restart = None;
            self.waiting_for_game = true;
            self.capture_target.clear();
        }

        /// Called every few seconds by the daemon with the game that is running (if any).
        /// Starts/stops the buffer in game mode, manages gaming sessions, and applies per-game profiles.
        pub fn on_game_tick(&mut self, game: Option<String>) {
            if game.is_some() {
                self.no_game_ticks = 0;
            } else {
                self.no_game_ticks += 1;
            }
            // Ignore a single missed detection (e.g. while the game is loading).
            let game = if game.is_none() && self.no_game_ticks < 2 {
                self.current_game.clone()
            } else {
                game
            };
            let prev_game = self.current_game.clone();
            let changed = game != prev_game;
            self.current_game = game.clone();

            // Clear manual-stop suppression once the game exits or switches to another game.
            if changed {
                self.auto_record_blocked_game = None;
            }

            // Switching between games while a session is recording: finalize the old session first.
            if changed && self.is_session_recording() {
                if let Some(ref active) = self.active_session {
                    if game.as_deref() != Some(active.game.as_str()) {
                        let _ = self.finalize_active_session(true);
                    }
                } else if self.mode == RecordingMode::Continuous {
                    let _ = self.stop_process();
                    if game.is_none() && self.config.is_game_mode() {
                        self.enter_game_wait();
                    } else {
                        let _ = self.start_replay();
                    }
                }
            }

            if self.config.auto_record_sessions {
                if let Some(ref g) = game {
                    let blocked = self.auto_record_blocked_game.as_deref() == Some(g.as_str());
                    if !self.is_session_recording() && !blocked && self.next_restart.is_none() {
                        self.profile = self.config.profile_for(g);
                        let _ = self.start_recording();
                        return;
                    }
                }
            }

            if self.mode == RecordingMode::Continuous {
                return;
            }

            if self.config.is_game_mode() {
                match (&game, self.waiting_for_game) {
                    (Some(_), true) => {
                        self.profile = game.as_deref().and_then(|g| self.config.profile_for(g));
                        let _ = self.start_replay();
                        return;
                    }
                    (None, false) if self.desired == RecordingMode::Replay => {
                        self.enter_game_wait();
                        return;
                    }
                    _ => {}
                }
            }

            let profile = game.as_deref().and_then(|g| self.config.profile_for(g));
            if changed
                && profile != self.profile
                && self.mode == RecordingMode::Replay
                && !self.is_session_recording()
            {
                // Different fps/bitrate for this game: restart the buffer with them.
                self.profile = profile;
                self.kill_process(Duration::from_secs(3));
                self.mode = RecordingMode::None;
                let _ = self.start_replay();
                return;
            }

            // The game moved to another monitor, or was first focused after the buffer started.
            let moved = !self.is_session_recording()
                && self.mode == RecordingMode::Replay
                && self.process.is_some()
                && self
                    .game_monitor()
                    .is_some_and(|m| m != self.capture_target);
            self.moved_ticks = if moved { self.moved_ticks + 1 } else { 0 };
            if self.moved_ticks >= 2 {
                self.moved_ticks = 0;
                let _ = self.restart();
            }
        }
    }

    #[cfg(test)]
    #[allow(clippy::field_reassign_with_default)]
    mod tests {
        use super::*;

        #[test]
        fn saved_replay_is_named_after_the_game() {
            let dir = std::env::temp_dir().join(format!("fclip_named_{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let save = |game: Option<&str>, label: Option<&str>| {
                let file = dir.join("Replay_2026-11-25_00-12-01.mp4");
                let _ = std::process::Command::new("ffmpeg")
                    .args([
                        "-y",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=c=black:s=64x64:d=1",
                        "-c:v",
                        "libx264",
                        "-t",
                        "1",
                    ])
                    .arg(&file)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                let shared = Shared::default();
                *shared.pending_game.lock().unwrap() = game.map(String::from);
                *shared.pending_label.lock().unwrap() = label.map(String::from);
                handle_saved_replay(&shared, &dir, file);
                let last = shared.last_saved.lock().unwrap().clone().unwrap();
                assert!(Path::new(&last).exists());
                PathBuf::from(last)
                    .strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            };
            assert_eq!(
                save(Some("Roblox"), None),
                "Roblox/Roblox_2026-11-25_00-12-01.mp4"
            );
            // Never over an older clip.
            assert_eq!(
                save(Some("Roblox"), None),
                "Roblox/Roblox_2026-11-25_00-12-01_2.mp4"
            );
            assert_eq!(
                save(Some("Deadlock"), Some("3K")),
                "Deadlock/Deadlock_2026-11-25_00-12-01_3K.mp4"
            );
            assert_eq!(save(None, None), "Replay_2026-11-25_00-12-01.mp4");
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn test_audio_args_noise_suppression() {
            let mut cfg = Config::default();
            cfg.audio_input = "default_input".to_string();
            cfg.audio_output = "".to_string();
            cfg.separate_audio_tracks = true;

            // Suppression off: uses raw mic.
            cfg.noise_suppression = false;
            let rec = Recorder::new(cfg.clone());
            assert_eq!(rec.audio_args(), vec!["default_input"]);

            // Suppression on, but denoise unavailable: falls back to raw mic.
            cfg.noise_suppression = true;
            let mut rec = Recorder::new(cfg.clone());
            assert_eq!(rec.audio_args(), vec!["default_input"]);

            // Suppression on and denoise available: uses fclip_denoise.
            rec.set_denoise_available(true);
            assert_eq!(rec.audio_args(), vec!["fclip_denoise"]);

            // Denoise available set back to false: falls back to raw mic.
            rec.set_denoise_available(false);
            assert_eq!(rec.audio_args(), vec!["default_input"]);

            // Mic disabled ("" or "None"): no mic included even when suppression is on and denoise available.
            cfg.audio_input = "".to_string();
            let mut rec = Recorder::new(cfg.clone());
            rec.set_denoise_available(true);
            assert!(rec.audio_args().is_empty());

            cfg.audio_input = "None".to_string();
            let mut rec = Recorder::new(cfg.clone());
            rec.set_denoise_available(true);
            assert!(rec.audio_args().is_empty());
        }

        #[test]
        fn test_update_config_noise_suppression_triggers_restart() {
            let mut cfg = Config::default();
            cfg.noise_suppression = false;
            cfg.noise_source = "source_1".to_string();

            let mut rec = Recorder::new(cfg.clone());

            // Changing only noise_source does not trigger restart.
            let mut cfg_src = cfg.clone();
            cfg_src.noise_source = "source_2".to_string();
            assert!(rec.update_config(cfg_src).is_ok());

            // Toggling noise_suppression does trigger restart logic.
            let mut cfg_supp = cfg.clone();
            cfg_supp.noise_suppression = true;
            assert!(rec.update_config(cfg_supp).is_ok());
        }

        #[test]
        fn test_build_gsr_audio_args_default() {
            let mut cfg = Config::default();
            // In default Config, audio_input is "None", so only game track is captured:
            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &[], true);
            assert_eq!(args, vec!["default_output"]);
            assert_eq!(tracks, vec!["game"]);

            // When mic is enabled:
            cfg.audio_input = "default_input".into();
            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &[], true);
            assert_eq!(args, vec!["default_output", "default_input"]);
            assert_eq!(tracks, vec!["game", "mic"]);
        }

        #[test]
        fn test_separated_apps_auto() {
            let mut cfg = Config::default();
            cfg.separate_app_audio = true;
            cfg.separate_apps = vec!["Discord".into()];
            cfg.excluded_apps = vec!["spotify".into()];
            let heard = vec![
                "discord".to_string(),
                "Helium".to_string(),
                "Spotify".to_string(),
            ];
            assert_eq!(separated_apps(&cfg, &heard), vec!["Discord", "Helium"]);
            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &heard, true);
            assert_eq!(
                args[0],
                "app-inverse:Discord|app-inverse:Helium|app-inverse:spotify"
            );
            assert_eq!(&args[1..3], &["app:Discord", "app:Helium"]);
            assert_eq!(&tracks[..3], &["game", "app:Discord", "app:Helium"]);
            cfg.auto_detect_apps = false;
            assert_eq!(separated_apps(&cfg, &heard), vec!["Discord"]);
        }

        #[test]
        fn test_buffer_on_disk() {
            let mut cfg = Config::default();
            cfg.replay_storage = "ram".into();
            // 32 GB machine, 16 GB free: a 7 GB buffer fits, a 9 GB one doesn't.
            assert!(!buffer_on_disk(&cfg, false, 7000.0, 16000.0, 32000.0));
            assert!(buffer_on_disk(&cfg, false, 9000.0, 16000.0, 32000.0));
            // After a low-memory switch it stays on disk until 30 % is free again.
            assert!(buffer_on_disk(&cfg, true, 1000.0, 6400.0, 32000.0));
            assert!(!buffer_on_disk(&cfg, true, 1000.0, 11200.0, 32000.0));
            // Unknown memory or guard off: what the config says.
            assert!(!buffer_on_disk(&cfg, true, 9000.0, 0.0, 0.0));
            cfg.low_memory_guard = false;
            assert!(!buffer_on_disk(&cfg, true, 9000.0, 1000.0, 32000.0));
            cfg.replay_storage = "disk".into();
            assert!(buffer_on_disk(&cfg, false, 0.0, 16000.0, 32000.0));
        }

        #[test]
        fn test_build_gsr_audio_args_separate_app_audio() {
            let mut cfg = Config::default();
            cfg.separate_app_audio = true;
            cfg.separate_apps = vec!["discord".into(), "spotify".into()];
            cfg.excluded_apps = vec!["obs".into()];
            cfg.audio_input = "default_input".into();

            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &[], true);
            assert_eq!(
                args,
                vec![
                    "app-inverse:discord|app-inverse:spotify|app-inverse:obs",
                    "app:discord",
                    "app:spotify",
                    "default_input",
                ]
            );
            assert_eq!(tracks, vec!["game", "app:discord", "app:spotify", "mic"]);
        }

        #[test]
        fn test_build_gsr_audio_args_case_matching() {
            let mut cfg = Config::default();
            cfg.separate_app_audio = true;
            cfg.separate_apps = vec!["discord".into(), "spotify".into()];
            cfg.audio_input = "default_input".into();
            let running = vec![
                "Discord".to_string(),
                "Spotify".to_string(),
                "firefox".to_string(),
            ];

            let (args, tracks) = build_gsr_audio_args(&cfg, true, &running, &[], true);
            assert_eq!(
                args,
                vec![
                    "app-inverse:Discord|app-inverse:Spotify",
                    "app:Discord",
                    "app:Spotify",
                    "default_input",
                ]
            );
            assert_eq!(tracks, vec!["game", "app:discord", "app:spotify", "mic"]);
        }

        #[test]
        fn test_build_gsr_audio_args_no_pipewire_fallback() {
            let mut cfg = Config::default();
            cfg.separate_app_audio = true;
            cfg.audio_output = "my_sink".into();
            cfg.audio_input = "default_input".into();

            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &[], false);
            assert_eq!(args, vec!["my_sink", "default_input"]);
            assert_eq!(tracks, vec!["game", "mic"]);
        }

        #[test]
        fn unified_capture_simultaneous_session_and_clips() {
            let dir =
                std::env::temp_dir().join(format!("fclip-unified-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();

            let mut cfg = Config::default();
            cfg.save_path = dir.clone();
            cfg.save_sound = false;
            cfg.save_notification = false;
            cfg.replay_seconds = 30;

            let mock = Arc::new(crate::gsr_ipc::MockCaptureBackend::new(dir.clone()));
            let mut rec = Recorder::with_mock_backend(cfg, mock.clone());
            rec.on_game_tick(Some("Counter-Strike 2".into()));

            rec.start_recording().unwrap();
            assert!(rec.is_session_recording());
            assert!(mock.recording_active.load(Ordering::SeqCst));

            // Rapid consecutive clip requests with different durations & labels.
            rec.save_replay().unwrap();
            rec.save_last_named(15, Some("Counter-Strike 2".into()), Some("3K".into()))
                .unwrap();
            rec.save_last_named(10, Some("Counter-Strike 2".into()), Some("clutch".into()))
                .unwrap();
            rec.add_marker().unwrap();

            // Wait for background clip worker to finish all 3 requests.
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline && rec.status().save_counter < 3 {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(rec.status().save_counter, 3);
            assert!(rec.is_session_recording());
            assert!(mock.recording_active.load(Ordering::SeqCst));

            // Stop session recording: replay remains running, session is finalized.
            rec.stop_session_recording().unwrap();
            assert!(!rec.is_session_recording());
            assert!(!mock.recording_active.load(Ordering::SeqCst));

            let store = SessionStore::load(&dir);
            assert_eq!(store.sessions.len(), 1);
            assert_eq!(store.sessions[0].game, "Counter-Strike 2");
            assert_eq!(store.sessions[0].status, SessionLifecycle::Completed);
            assert_eq!(store.sessions[0].clip_paths.len(), 3);
            assert_eq!(store.sessions[0].markers.len(), 1);

            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn manual_stop_prevents_auto_restart_and_game_switch_creates_new_session() {
            let dir =
                std::env::temp_dir().join(format!("fclip-switch-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();

            let mut cfg = Config::default();
            cfg.save_path = dir.clone();
            cfg.save_sound = false;
            cfg.save_notification = false;
            cfg.auto_record_sessions = true;

            let mock = Arc::new(crate::gsr_ipc::MockCaptureBackend::new(dir.clone()));
            let mut rec = Recorder::with_mock_backend(cfg, mock.clone());

            // Launch Game A -> auto starts session A.
            rec.on_game_tick(Some("GameA".into()));
            assert!(rec.is_session_recording());
            assert_eq!(rec.active_session.as_ref().unwrap().game, "GameA");

            let session_id = rec.active_session.as_ref().unwrap().id.clone();
            rec.on_game_tick(None);
            rec.on_game_tick(Some("GameA".into()));
            assert_eq!(rec.active_session.as_ref().unwrap().id, session_id);
            assert!(mock.recording_active.load(Ordering::SeqCst));

            // Manual stop while Game A is still open -> must NOT auto-restart on next tick.
            rec.stop_session_recording().unwrap();
            assert!(!rec.is_session_recording());
            rec.on_game_tick(Some("GameA".into()));
            assert!(!rec.is_session_recording());

            // Switch to Game B -> starts new session B!
            rec.on_game_tick(Some("GameB".into()));
            assert!(rec.is_session_recording());
            assert_eq!(rec.active_session.as_ref().unwrap().game, "GameB");

            // Switch to Game C -> finalizes Game B and starts Game C!
            rec.on_game_tick(Some("GameC".into()));
            assert!(rec.is_session_recording());
            assert_eq!(rec.active_session.as_ref().unwrap().game, "GameC");

            let store = SessionStore::load(&dir);
            assert_eq!(store.sessions.len(), 3);
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn test_build_gsr_audio_args_excluded_apps_only() {
            let mut cfg = Config::default();
            cfg.separate_app_audio = false;
            cfg.excluded_apps = vec!["discord".into()];
            cfg.audio_input = "default_input".into();

            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &[], true);
            assert_eq!(args, vec!["app-inverse:discord", "default_input"]);
            assert_eq!(tracks, vec!["game", "mic"]);
        }

        #[test]
        fn test_build_gsr_audio_args_mic_gain() {
            let mut cfg = Config::default();
            cfg.audio_input = "default_input".into();
            cfg.mic_gain = 2.0;

            let (args, tracks) = build_gsr_audio_args(&cfg, true, &[], &[], true);
            assert_eq!(args, vec!["default_output", "fclip_denoise"]);
            assert_eq!(tracks, vec!["game", "mic"]);
        }

        #[test]
        fn test_parse_resolution() {
            assert_eq!(parse_resolution("1920x1080"), Some((1920, 1080)));
            assert_eq!(parse_resolution(" 2560 x 1440 "), Some((2560, 1440)));
            assert_eq!(parse_resolution(""), None);
            assert_eq!(parse_resolution("invalid"), None);
            assert_eq!(parse_resolution("0x1080"), None);
            assert_eq!(parse_resolution("1920x0"), None);
        }
    }
}
pub use linux::*;
