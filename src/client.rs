use crate::config::Config;
use crate::gui;
use crate::utils::load_icon;
use eframe::egui;
use std::sync::Arc;

pub fn run_gui_client() -> anyhow::Result<()> {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".into());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "unknown panic"
        };
        let log = crate::daemon::log_path().with_file_name("gui.log");
        if let Some(parent) = log.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
        {
            use std::io::Write;
            let _ = writeln!(
                f,
                "{} GUI panic at {}: {}",
                chrono::Local::now().format("%F %T"),
                location,
                msg
            );
        }
        prev_hook(info);
    }));

    if crate::gui::single_instance::raise_existing() {
        println!("fclip is already open; brought its window to the front.");
        return Ok(());
    }
    if !crate::ipc::daemon_alive() && crate::utils::spawn_daemon().is_ok() {
        // Wait for the daemon socket instead of a fixed sleep.
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if crate::ipc::daemon_alive() {
                break;
            }
        }
    }

    let config = Config::load()?;
    let icon_data = {
        let (rgba, width, height) = load_icon();
        Arc::new(eframe::egui::IconData {
            rgba,
            width,
            height,
        })
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("fclip")
            // Wayland app id and X11 WM_CLASS: docks and task bars find the desktop file
            // by it (fclip.desktop, or io.github.dest4590.fclip.desktop in the Flatpak).
            .with_app_id(std::env::var("FLATPAK_ID").unwrap_or_else(|_| "fclip".into()))
            .with_icon(icon_data)
            .with_inner_size([1260.0, 720.0])
            .with_min_inner_size([860.0, 560.0])
            .with_transparent(false),
        ..Default::default()
    };

    eframe::run_native(
        "fclip",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(gui::FclipApp::new(cc, config)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Eframe error: {}", e))
}
