#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio_apps;

pub mod app_icons;
mod av_sync;
mod capture_state;
mod cleanup;
mod cli;
mod client;
mod clip_index;
mod config;
mod daemon;
mod denoise;

mod export;
mod favorites;
mod focus;
mod gsr_ipc;
mod gui;
mod hardware;

mod hotkeys;
mod http;
pub mod init_system;
mod ipc;
mod markers;
mod merge;
mod notes;
mod recorder;
mod rename;
mod session;
mod sound;
pub mod tracks;
mod tray;
pub mod update;
mod utils;

fn main() -> anyhow::Result<()> {
    if let Ok(cfg) = config::Config::load() {
        init_system::sync_autostart(cfg.autostart);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();

    if cli::handle_cli(&args)? {
        return Ok(());
    }

    if args.iter().any(|a| a == "--gui") {
        return client::run_gui_client();
    }

    daemon::run_daemon()
}
