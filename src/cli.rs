use owo_colors::OwoColorize;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::config::Config;
use crate::hardware::audio::get_audio_devices;
use crate::hardware::gpu::get_gpus;
use crate::hardware::monitor::get_monitors;
use crate::init_system::sync_autostart;
use crate::ipc;

pub fn handle_cli(args: &[String]) -> anyhow::Result<bool> {
    if args.is_empty() {
        return Ok(false);
    }

    let cmd = args[0].to_lowercase();
    match cmd.as_str() {
        "start" | "daemon" => {
            let no_gui = args.iter().any(|a| a == "--no-gui" || a == "--no-open-ui");
            handle_start(!no_gui)
        }
        "stop" => handle_stop(),
        "clip" | "save" => handle_clip(),
        "save-last" => {
            let secs = match args.get(1).map(|a| a.trim_end_matches('s').parse::<u32>()) {
                None => Config::load().map(|c| c.short_save_seconds).unwrap_or(30),
                Some(Ok(s)) => s,
                Some(Err(_)) => {
                    eprintln!("Usage: fclip save-last [seconds]   (e.g. fclip save-last 30)");
                    return Ok(true);
                }
            };
            simple_command(
                ipc::Command::SaveLast(secs),
                &format!("Saved the last {} seconds.", secs),
            )
        }
        "screenshot" | "shot" => simple_command(
            ipc::Command::Screenshot,
            "Screenshot saved next to your clips.",
        ),
        "mark" | "marker" => simple_command(
            ipc::Command::Mark,
            "Marker added; it shows in the trimmer of the next saved clip.",
        ),
        "status" => handle_status(),
        "logs" | "log" => {
            let follow = args.iter().skip(1).any(|a| a == "-f" || a == "--follow");
            handle_logs(follow)
        }
        "reload" => handle_reload(),
        "gui" | "ui" => handle_gui(),
        "clips" | "list" => handle_clips(),
        "share" => {
            let target = args.get(1).map(|s| s.as_str());
            handle_share(target)
        }
        "config" => handle_config(),
        "open-config" => handle_open_config(),
        "list-keys" | "keys" => handle_list_keys(),
        "doctor" => handle_doctor(),
        "run" => handle_run(&args[1..]),
        "gpus" | "dual-gpu" => handle_gpus(),
        "uninstall" => handle_uninstall(),
        "help" | "--help" | "-h" => {
            print_help();
            Ok(true)
        }
        "version" | "--version" | "-v" | "-V" => {
            println!("fclip {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        // Flags fclip starts itself with (autostart, the tray, the desktop file).
        "--daemon" | "--gui" => Ok(false),
        // Anything else used to fall through and start a second daemon.
        _ => {
            eprintln!("{} Unknown command: {}", "[ERROR]".red().bold(), args[0]);
            print_help();
            Ok(true)
        }
    }
}

fn send_ipc(command: ipc::Command) -> Option<ipc::Response> {
    ipc::send(command)
}

/// `fclip run -- %command%`: launches a game on the configured game GPU so the
/// encoder GPU stays free for recording. Meant for Steam/Lutris launch options.
fn handle_run(rest: &[String]) -> anyhow::Result<bool> {
    let cmd_args: Vec<&String> = match rest.iter().position(|a| a == "--") {
        Some(i) => rest[i + 1..].iter().collect(),
        None => rest.iter().collect(),
    };
    if cmd_args.is_empty() {
        eprintln!("Usage: fclip run -- <command>   (Steam: fclip run -- %command%)");
        std::process::exit(2);
    }

    let mut command = Command::new(cmd_args[0]);
    command.args(&cmd_args[1..]);

    if let Ok(cfg) = Config::load() {
        if cfg.dual_gpu {
            let gpus = get_gpus();
            let report =
                crate::hardware::gpu::dual_gpu_report(&gpus, &cfg.game_gpu, &cfg.gpu, &cfg.monitor);
            if let Some(game_gpu) = report.game_gpu.as_ref().filter(|_| report.is_split()) {
                for (k, v) in crate::hardware::gpu::render_env_for(game_gpu) {
                    command.env(k, v);
                }
                eprintln!("fclip: rendering on {}", game_gpu.short_name());
            }
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = command.exec();
        eprintln!("fclip: failed to launch {}: {}", cmd_args[0], err);
        std::process::exit(127);
    }
    #[cfg(not(unix))]
    {
        match command.status() {
            Ok(status) => std::process::exit(status.code().unwrap_or(0)),
            Err(err) => {
                eprintln!("fclip: failed to launch {}: {}", cmd_args[0], err);
                std::process::exit(127);
            }
        }
    }
}

fn handle_gpus() -> anyhow::Result<bool> {
    let cfg = Config::load().unwrap_or_default();
    let gpus = get_gpus();
    println!("{}", "--- GPUs ---".magenta().bold());
    for g in &gpus {
        println!(
            "  {} [{}] {}  monitors: {}",
            g.card_name(),
            g.pci_id,
            g.short_name(),
            if g.connected_monitors.is_empty() {
                "-".to_string()
            } else {
                g.connected_monitors.join(", ")
            }
        );
    }
    let report =
        crate::hardware::gpu::dual_gpu_report(&gpus, &cfg.game_gpu, &cfg.gpu, &cfg.monitor);
    println!("\n{}", "--- Dual GPU ---".magenta().bold());
    println!(
        "  Enabled:       {}",
        if cfg.dual_gpu { "yes" } else { "no" }
    );
    println!(
        "  Game GPU:      {}",
        report
            .game_gpu
            .as_ref()
            .map(|g| g.short_name())
            .unwrap_or("-".into())
    );
    println!(
        "  Encoder GPU:   {}",
        report
            .encode_gpu
            .as_ref()
            .map(|g| g.short_name())
            .unwrap_or("-".into())
    );
    for p in &report.problems {
        println!("  {} {}", "[!]".yellow().bold(), p);
    }
    println!("\n  Steam launch option:  fclip run -- %command%");
    Ok(true)
}

fn handle_start(open_gui: bool) -> anyhow::Result<bool> {
    if ipc::daemon_alive() {
        println!(
            "{} fclip daemon is already active and capturing.",
            "[OK]".green().bold()
        );
        if open_gui {
            return crate::client::run_gui_client().map(|_| true);
        }
        return Ok(true);
    }

    println!(
        "{} Launching fclip background daemon...",
        "[INFO]".blue().bold()
    );
    let child = crate::utils::spawn_daemon();

    match child {
        Ok(_) => {
            println!(
                "{} fclip daemon started in background.",
                "[OK]".green().bold()
            );
            println!("Logs: fclip logs -f");
            std::thread::sleep(Duration::from_millis(600));
            if open_gui {
                return crate::client::run_gui_client().map(|_| true);
            }
            Ok(true)
        }
        Err(e) => {
            eprintln!("{} Failed to spawn daemon: {}", "[ERROR]".red().bold(), e);
            Ok(true)
        }
    }
}

fn handle_stop() -> anyhow::Result<bool> {
    match send_ipc(ipc::Command::Stop) {
        Some(ipc::Response::Ok) => {
            println!(
                "{} Background recording daemon stopped.",
                "[OK]".green().bold()
            );
        }
        Some(ipc::Response::Error(e)) => {
            eprintln!("{} Daemon returned error: {}", "[ERROR]".red().bold(), e);
        }
        _ => {
            println!(
                "{} No active fclip daemon found on {}.",
                "[WARN]".yellow().bold(),
                ipc::socket_path().display()
            );
        }
    }
    Ok(true)
}

fn handle_clip() -> anyhow::Result<bool> {
    println!(
        "{} Requesting instant replay save from daemon...",
        "[INFO]".blue().bold()
    );
    match ipc::send_detailed(ipc::Command::SaveReplay) {
        Ok(ipc::Response::Ok) => {
            println!(
                "{} Replay buffer saved successfully! Check your clips directory.",
                "[OK]".green().bold()
            );
        }
        Ok(ipc::Response::Error(e)) => {
            if e.contains("Timed out") {
                println!(
                    "{} Save is taking longer than expected. Check your clips directory shortly.",
                    "[WARN]".yellow().bold()
                );
            } else {
                eprintln!("{} Failed to save replay: {}", "[ERROR]".red().bold(), e);
            }
        }
        Err(ipc::IpcError::Timeout) => {
            println!(
                "{} Save is taking longer than expected. Check your clips directory shortly.",
                "[WARN]".yellow().bold()
            );
        }
        Err(ipc::IpcError::NotRunning) => {
            eprintln!(
                "{} fclip daemon is not currently running. Start it with fclip start.",
                "[ERROR]".red().bold()
            );
        }
        Err(ipc::IpcError::Other(e)) => {
            eprintln!(
                "{} Failed to communicate with daemon: {}",
                "[ERROR]".red().bold(),
                e
            );
        }
        _ => {
            eprintln!(
                "{} fclip daemon returned an unexpected response.",
                "[ERROR]".red().bold()
            );
        }
    }
    Ok(true)
}

/// Sends one command to the daemon and prints the outcome.
fn simple_command(command: ipc::Command, ok: &str) -> anyhow::Result<bool> {
    match ipc::send_detailed(command) {
        Ok(ipc::Response::Ok) => println!("{} {}", "[OK]".green().bold(), ok),
        Ok(ipc::Response::Error(e)) => {
            if e.contains("Timed out") {
                println!(
                    "{} Save is taking longer than expected.",
                    "[WARN]".yellow().bold()
                );
            } else {
                eprintln!("{} {}", "[ERROR]".red().bold(), e);
            }
        }
        Err(ipc::IpcError::Timeout) => {
            println!(
                "{} Save is taking longer than expected.",
                "[WARN]".yellow().bold()
            );
        }
        Err(ipc::IpcError::NotRunning) => {
            eprintln!(
                "{} fclip daemon is not currently running. Start it with fclip start.",
                "[ERROR]".red().bold()
            );
        }
        Err(ipc::IpcError::Other(e)) => {
            eprintln!("{} {}", "[ERROR]".red().bold(), e);
        }
        _ => eprintln!(
            "{} fclip daemon returned an unexpected response.",
            "[ERROR]".red().bold()
        ),
    }
    Ok(true)
}

fn handle_reload() -> anyhow::Result<bool> {
    match send_ipc(ipc::Command::ReloadConfig) {
        Some(ipc::Response::Ok) => println!(
            "{} Daemon reloaded the configuration.",
            "[OK]".green().bold()
        ),
        Some(ipc::Response::Error(e)) => {
            eprintln!("{} Reload failed: {}", "[ERROR]".red().bold(), e)
        }
        _ => eprintln!(
            "{} fclip daemon is not currently running. Start it with fclip start.",
            "[ERROR]".red().bold()
        ),
    }
    Ok(true)
}

/// Bitrate actually used by the newest saved replays (probes up to 3 files).
fn recent_clips_kbps(save_path: &std::path::Path) -> Option<f64> {
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let dirs = std::iter::once(save_path.to_path_buf()).chain(
        std::fs::read_dir(save_path)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir()),
    );
    for dir in dirs {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !crate::clip_index::is_recording(&name) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                files.push((
                    entry.path(),
                    meta.len(),
                    meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                ));
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.2));
    let samples: Vec<(f64, f64)> = files
        .iter()
        .take(3)
        .map(|(p, len, _)| (*len as f64, crate::clip_index::probe_duration(p)))
        .filter(|(_, secs)| *secs >= 30.0)
        .collect();
    crate::clip_index::average_kbps(samples.into_iter())
}

fn handle_status() -> anyhow::Result<bool> {
    println!("{}", "--- fclip Daemon Status ---".magenta().bold());

    let socket_active = ipc::daemon_alive();
    if !socket_active {
        println!("  Status:        {}", "Inactive (Stopped)".red().bold());
        println!(
            "  Socket:        {} [Not connected]",
            ipc::socket_path().display()
        );
    } else {
        println!("  Status:        {}", "Running (Active)".green().bold());
        println!(
            "  Socket:        {} [Connected]",
            ipc::socket_path().display()
        );

        if let Some(ipc::Response::Status(st)) = send_ipc(ipc::Command::GetStatus) {
            println!(
                "  Recording:     {}",
                if st.recording {
                    format!("{}", "YES".green().bold())
                } else {
                    format!("{}", "NO (Idle)".yellow().bold())
                }
            );
            println!("  Mode:          {}", st.mode);
        }
    }

    if let Ok(cfg) = Config::load() {
        let mb_min = (cfg.bitrate_kbps as f64) * 60.0 / 8.0 / 1024.0;
        println!("  Buffer:        {} seconds", cfg.replay_seconds);
        println!("  Framerate:     {} fps", cfg.fps);
        println!(
            "  Bitrate:       up to {:.1} Mbps (at most ~{:.0} MB/min)",
            cfg.bitrate_kbps as f64 / 1000.0,
            mb_min
        );
        if let Some(kbps) = recent_clips_kbps(&cfg.save_path) {
            println!(
                "  Real average:  {:.1} Mbps in your latest clips (~{:.0} MB/min)",
                kbps / 1000.0,
                kbps * 60.0 / 8.0 / 1024.0
            );
        }
        println!("  Quality:       {}", cfg.quality);
        println!("  Encoder:       {}", cfg.video_codec);
        println!("  GPU Target:    {}", cfg.gpu);
        println!(
            "  Monitor:       {}",
            if cfg.monitor.is_empty() {
                "Auto / Focused"
            } else {
                &cfg.monitor
            }
        );
        println!("  Save Path:     {}", cfg.save_path.display());
        println!(
            "  Autostart:     {}",
            if cfg.autostart { "Enabled" } else { "Disabled" }
        );
    }

    println!("{}", "---------------------------".magenta().bold());
    Ok(true)
}

fn handle_gui() -> anyhow::Result<bool> {
    crate::client::run_gui_client().map(|_| true)
}

fn handle_clips() -> anyhow::Result<bool> {
    let cfg = Config::load()?;
    let path = &cfg.save_path;

    if !path.exists() {
        println!("No clips directory found at {}", path.display());
        return Ok(true);
    }

    let mut entries: Vec<PathBuf> = std::fs::read_dir(path)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "mp4").unwrap_or(false))
        .collect();

    entries.sort_by_key(|p| {
        p.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    });
    entries.reverse();

    println!(
        "{} (Total: {})",
        format!("Saved Gameplay Clips in {}", path.display())
            .blue()
            .bold(),
        entries.len()
    );
    println!(
        "{:<4} {:<34} {:<12} {:<20}",
        "#", "File Name", "Size", "Modified"
    );
    println!("{:-<76}", "");

    for (i, p) in entries.iter().take(25).enumerate() {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let size_str = p
            .metadata()
            .map(|m| {
                let mb = m.len() as f64 / (1024.0 * 1024.0);
                format!("{:.1} MB", mb)
            })
            .unwrap_or_else(|_| "0 MB".into());

        let time_str = p
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .map(|t| {
                let dur = t.elapsed().unwrap_or_default();
                if dur.as_secs() < 3600 {
                    format!("{}m ago", dur.as_secs() / 60)
                } else if dur.as_secs() < 86400 {
                    format!("{}h ago", dur.as_secs() / 3600)
                } else {
                    format!("{}d ago", dur.as_secs() / 86400)
                }
            })
            .unwrap_or_else(|| "unknown".into());

        println!(
            "{:<4} {:<34} {:<12} {:<20}",
            i + 1,
            name,
            size_str,
            time_str
        );
    }

    Ok(true)
}

fn handle_share(target: Option<&str>) -> anyhow::Result<bool> {
    let cfg = Config::load()?;
    let file_path = if let Some(t) = target {
        let p = PathBuf::from(t);
        if p.exists() {
            p
        } else {
            cfg.save_path.join(t)
        }
    } else {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&cfg.save_path)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "mp4").unwrap_or(false))
            .collect();
        entries.sort_by_key(|p| {
            p.metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        });
        match entries.pop() {
            Some(last) => last,
            None => {
                eprintln!(
                    "{} No MP4 clips found in {}",
                    "[ERROR]".red().bold(),
                    cfg.save_path.display()
                );
                return Ok(true);
            }
        }
    };

    if !file_path.exists() {
        eprintln!(
            "{} Clip file does not exist: {}",
            "[ERROR]".red().bold(),
            file_path.display()
        );
        return Ok(true);
    }

    println!(
        "{} Live sharing has been removed.",
        "[INFO]".yellow().bold()
    );

    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn handle_config() -> anyhow::Result<bool> {
    let path = Config::get_config_path()?;
    println!("{} {}", "Config path:".blue().bold(), path.display());
    if path.exists() {
        let content = std::fs::read_to_string(&path)?;
        println!("{}", content);
    } else {
        println!("Config file does not exist yet; default configuration is used.");
    }
    Ok(true)
}

fn handle_open_config() -> anyhow::Result<bool> {
    let path = Config::get_config_path()?;
    if !path.exists() {
        let cfg = Config::load()?;
        let _ = cfg.save();
    }

    let editor = std::env::var("EDITOR")
        .or_else(|_| std::env::var("VISUAL"))
        .unwrap_or_else(|_| "nano".into());

    println!("Opening config with: {} {}", editor, path.display());
    if Command::new(&editor).arg(&path).status().is_err() {
        let _ = open::that(&path);
    }
    Ok(true)
}

fn handle_list_keys() -> anyhow::Result<bool> {
    println!(
        "{}",
        "--- fclip Supported Hotkey Names ---".magenta().bold()
    );
    println!("  Function Keys:  F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12");
    println!("  Navigation:     Insert, Delete, Home, End, PageUp, PageDown");
    println!("  Control:        Pause, PrintScreen, ScrollLock, Space, Tab");
    println!("  Modifiers:      Ctrl, Alt, Shift, Super");
    println!();
    println!("  Examples in config.json:");
    println!("    \"replay_hotkey\": \"F10\"");
    println!("    \"replay_hotkey\": \"Ctrl+F9\"");
    println!("    \"replay_hotkey\": \"Alt+F10\"");
    println!(
        "{}",
        "-------------------------------------".magenta().bold()
    );
    Ok(true)
}

fn handle_doctor() -> anyhow::Result<bool> {
    println!(
        "{}",
        "=======================================".magenta().bold()
    );
    println!(
        "{}",
        "       FCLIP STARTUP DIAGNOSTICS       ".magenta().bold()
    );
    println!(
        "{}",
        "=======================================".magenta().bold()
    );

    println!("{}", "[1/6] Desktop Session:".blue().bold());
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into());
    println!("  Session:       {} ({})", session, desktop);

    println!("{}", "[2/6] GPU Acceleration & Codecs:".blue().bold());
    let gpus = get_gpus();
    if gpus.is_empty() {
        println!(
            "  {}",
            "Warning: No GPU detected. CPU fallback will be used."
                .yellow()
                .bold()
        );
    } else {
        for g in gpus {
            let primary_tag = if g.is_primary {
                " [Active Display]"
            } else {
                ""
            };
            println!(
                "  GPU Device:    {} ({}, {}){}",
                g.name, g.pci_id, g.card_path, primary_tag
            );
        }
    }

    println!("{}", "[3/6] Display Monitors & DRM:".blue().bold());
    let monitors = get_monitors();
    if monitors.is_empty() {
        println!("  Monitors:      Default primary display");
    } else {
        for m in monitors {
            println!("  Output:        {} ({})", m.name, m.resolution);
        }
    }

    println!("{}", "[4/6] Audio System (PipeWire/Pulse):".blue().bold());
    let (outputs, inputs) = get_audio_devices();
    println!("  Output Sinks:  {} detected", outputs.len());
    println!("  Input Sources: {} detected", inputs.len());

    println!("{}", "[5/6] Network Tunnel Tools:".blue().bold());
    let ssh_ok = Command::new("ssh").arg("-V").output().is_ok()
        || (crate::utils::is_inside_container()
            && Command::new("distrobox-host-exec")
                .args(["ssh", "-V"])
                .output()
                .is_ok());
    if ssh_ok {
        println!(
            "  OpenSSH:       {}",
            "Available (Ready for Live Stream Sharing)".green().bold()
        );
    } else {
        println!(
            "  OpenSSH:       {}",
            "Not found (Install openssh to enable live sharing)"
                .red()
                .bold()
        );
    }

    println!(
        "  Shortcuts:     {}",
        if crate::hotkeys::portal_available() {
            format!(
                "{}",
                "Wayland GlobalShortcuts portal available".green().bold()
            )
        } else {
            "X11 key grabs only (on Wayland they work while an XWayland window is focused)"
                .to_string()
        }
    );

    println!("{}", "[6/6] Autostart & Service Status:".blue().bold());
    if let Ok(cfg) = Config::load() {
        println!(
            "  Autostart:     {}",
            if cfg.autostart {
                format!("{}", "Enabled".green().bold())
            } else {
                "Disabled".to_string()
            }
        );
    }

    println!(
        "{}\n",
        "All diagnostic checks completed successfully."
            .green()
            .bold()
    );
    Ok(true)
}

fn handle_uninstall() -> anyhow::Result<bool> {
    println!("{}", "Removing fclip autostart...".yellow().bold());
    sync_autostart(false);
    let _ = std::fs::remove_file(ipc::socket_path());
    println!("{} Removed the autostart entry.", "[OK]".green().bold());
    println!("Note: Saved clips and configuration were preserved in ~/.config/fclip.");
    Ok(true)
}

fn print_log_tail(path: &std::path::Path, name: &str, count: usize) -> u64 {
    if !path.exists() {
        println!("{}: not found", name);
        return 0;
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            println!("{}: failed to read: {}", name, e);
            return 0;
        }
    };
    let offset = bytes.len() as u64;
    let content = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(count);
    for line in &lines[start..] {
        println!("{}", line);
    }
    offset
}

struct LogFollower {
    path: PathBuf,
    prefix: &'static str,
    offset: u64,
    leftover: Vec<u8>,
}

impl LogFollower {
    fn poll(&mut self) {
        let len = match std::fs::metadata(&self.path) {
            Ok(m) => m.len(),
            Err(_) => return,
        };
        if len < self.offset {
            self.offset = 0;
            self.leftover.clear();
        }
        if len > self.offset {
            use std::io::{Read, Seek, SeekFrom};
            let mut file = match std::fs::File::open(&self.path) {
                Ok(f) => f,
                Err(_) => return,
            };
            if file.seek(SeekFrom::Start(self.offset)).is_err() {
                return;
            }
            let mut buf = Vec::new();
            if file.read_to_end(&mut buf).is_err() {
                return;
            }
            self.offset += buf.len() as u64;
            self.leftover.extend_from_slice(&buf);

            while let Some(pos) = self.leftover.iter().position(|&b| b == b'\n') {
                let line_bytes: Vec<u8> = self.leftover.drain(..=pos).collect();
                let mut line = &line_bytes[..line_bytes.len().saturating_sub(1)];
                if line.ends_with(b"\r") {
                    line = &line[..line.len().saturating_sub(1)];
                }
                println!("{}{}", self.prefix, String::from_utf8_lossy(line));
            }
        }
    }
}

fn handle_logs(follow: bool) -> anyhow::Result<bool> {
    let daemon_log = crate::daemon::log_path();
    let recorder_log = crate::recorder::log_path();

    let daemon_offset = print_log_tail(&daemon_log, "daemon.log", 40);
    println!("---");
    let recorder_offset = print_log_tail(&recorder_log, "recorder.log", 40);

    if follow {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let mut daemon_follower = LogFollower {
            path: daemon_log,
            prefix: "[daemon] ",
            offset: daemon_offset,
            leftover: Vec::new(),
        };
        let mut recorder_follower = LogFollower {
            path: recorder_log,
            prefix: "[recorder] ",
            offset: recorder_offset,
            leftover: Vec::new(),
        };
        loop {
            daemon_follower.poll();
            recorder_follower.poll();
            let _ = std::io::stdout().flush();
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    Ok(true)
}
fn print_help() {
    println!(
        "{} - Lightweight Wayland & X11 Replay Buffer Studio (v{})",
        "fclip".magenta().bold(),
        env!("CARGO_PKG_VERSION")
    );
    println!("Usage: fclip <command> [options]\n");
    println!("Commands:");
    println!(
        "  {} [--no-gui]      Start the background recording daemon",
        "start".cyan().bold()
    );
    println!(
        "  {}                  Stop the background daemon",
        "stop".cyan().bold()
    );
    println!(
        "  {}, {}            Save rolling gameplay replay buffer immediately",
        "clip".cyan().bold(),
        "save".cyan().bold()
    );
    println!(
        "  {} [seconds]   Save only the last seconds (default from settings), keep the buffer",
        "save-last".cyan().bold()
    );
    println!(
        "  {}            Save a PNG of the recorded monitor",
        "screenshot".cyan().bold()
    );
    println!(
        "  {}                  Mark this moment (shows on the trimmer timeline)",
        "mark".cyan().bold()
    );
    println!(
        "  {}                Show daemon status, buffer info, and live share link",
        "status".cyan().bold()
    );
    println!(
        "  {} [-f]             Show daemon and recorder logs",
        "logs".cyan().bold()
    );
    println!(
        "  {}, {}                Open the Material 3 desktop application",
        "gui".cyan().bold(),
        "ui".cyan().bold()
    );
    println!(
        "  {}, {}           List saved gameplay MP4 clips",
        "clips".cyan().bold(),
        "list".cyan().bold()
    );
    println!(
        "  {} [clip]          Start live P2P stream proxy and get public HTTPS link",
        "share".cyan().bold()
    );
    println!(
        "  {}                Make the daemon re-read the config file",
        "reload".cyan().bold()
    );
    println!(
        "  {}                Print current JSON configuration",
        "config".cyan().bold()
    );
    println!(
        "  {}           Open config in $EDITOR",
        "open-config".cyan().bold()
    );
    println!(
        "  {}             List valid hotkey names for configuration",
        "list-keys".cyan().bold()
    );
    println!(
        "  {}                Run startup diagnostics (GPU, Audio, Init, SSH)",
        "doctor".cyan().bold()
    );
    println!(
        "  {}                  Show GPUs and the dual GPU (game / encoder) setup",
        "gpus".cyan().bold()
    );
    println!(
        "  {} -- <cmd>          Launch a game on the game GPU (Steam: fclip run -- %command%)",
        "run".cyan().bold()
    );
    println!(
        "  {}             Remove autostart services and background unit files",
        "uninstall".cyan().bold()
    );
    println!(
        "  {}                  Print this command help menu",
        "help".cyan().bold()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_print_log_tail_missing() {
        let path = std::env::temp_dir().join("fclip_test_missing_log.log");
        let _ = std::fs::remove_file(&path);
        let offset = print_log_tail(&path, "test.log", 40);
        assert_eq!(offset, 0);
    }

    #[test]
    fn test_print_log_tail_existing() {
        let path = std::env::temp_dir().join(format!("fclip_test_log_{}.log", std::process::id()));
        let mut content = String::new();
        for i in 0..60 {
            content.push_str(&format!("Line {}\n", i));
        }
        std::fs::write(&path, &content).unwrap();

        let offset = print_log_tail(&path, "test.log", 40);
        assert_eq!(offset, content.len() as u64);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_log_follower_poll_and_truncate() {
        let path =
            std::env::temp_dir().join(format!("fclip_test_follower_{}.log", std::process::id()));
        std::fs::write(&path, "initial line 1\n").unwrap();

        let mut follower = LogFollower {
            path: path.clone(),
            prefix: "[test] ",
            offset: 0,
            leftover: Vec::new(),
        };

        follower.poll();
        assert_eq!(follower.offset, 15);
        assert!(follower.leftover.is_empty());

        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(b"partial").unwrap();
        drop(file);

        follower.poll();
        assert_eq!(follower.offset, 15 + 7);
        assert_eq!(follower.leftover, b"partial");

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(b" completed\n").unwrap();
        drop(file);

        follower.poll();
        assert_eq!(follower.offset, 15 + 7 + 11);
        assert!(follower.leftover.is_empty());

        std::fs::write(&path, "fresh\n").unwrap();
        follower.poll();
        assert_eq!(follower.offset, 6);
        assert!(follower.leftover.is_empty());

        let _ = std::fs::remove_file(&path);
    }
}
