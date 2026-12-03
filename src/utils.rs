use std::process::Stdio;
use std::process::{Command, Output};

pub fn is_inside_container() -> bool {
    std::path::Path::new("/run/.containerenv").exists()
}

/// The desktop's notification service, through D-Bus.
async fn notifications() -> Option<zbus::Proxy<'static>> {
    let conn = zbus::Connection::session().await.ok()?;
    zbus::Proxy::new(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
    .ok()
}

pub fn has_notification_server() -> bool {
    static AVAILABLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let current = AVAILABLE.load(std::sync::atomic::Ordering::Relaxed);
    if current == 1 {
        return true;
    }
    if current == 2 {
        return false;
    }
    let has = zbus::block_on(async {
        let conn = zbus::Connection::session().await.ok()?;
        let dbus = zbus::fdo::DBusProxy::new(&conn).await.ok()?;
        dbus.name_has_owner("org.freedesktop.Notifications".try_into().ok()?)
            .await
            .ok()
    })
    .unwrap_or(false);
    AVAILABLE.store(
        if has { 1 } else { 2 },
        std::sync::atomic::Ordering::Relaxed,
    );
    has
}

#[cfg(not(target_os = "linux"))]
pub fn has_notification_server() -> bool {
    false
}

/// Shows a notification and returns its id.
async fn notify(
    proxy: &zbus::Proxy<'_>,
    summary: &str,
    body: &str,
    icon: &str,
    actions: &[&str],
    timeout_ms: i32,
) -> Option<u32> {
    let hints: std::collections::HashMap<&str, zbus::Variant> = std::collections::HashMap::new();
    proxy
        .call(
            "Notify",
            &(
                "fclip", 0u32, icon, summary, body, actions, hints, timeout_ms,
            ),
        )
        .await
        .ok()
}

pub fn send_notification(summary: &str, body: &str, icon: &str) {
    if cfg!(test) || !has_notification_server() {
        return;
    }
    let (s, b, ic) = (summary.to_string(), body.to_string(), icon.to_string());
    std::thread::spawn(move || {
        zbus::block_on(async {
            if let Some(proxy) = notifications().await {
                notify(&proxy, &s, &b, &ic, &[], 1500).await;
            }
        });
    });
}

#[cfg(not(target_os = "linux"))]
pub fn send_notification(summary: &str, body: &str, _icon: &str) {
    eprintln!("[notification] {summary}: {body}");
}

/// File the GUI watches: a clip path written here opens in the trimmer.
pub fn open_request_path() -> std::path::PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join("fclip-open-request")
}

/// Asks the GUI to open a clip in the trimmer, starting the GUI if it isn't running.
pub fn request_trim(clip: &std::path::Path) {
    let req = open_request_path();
    if std::fs::write(&req, clip.to_string_lossy().as_bytes()).is_err() {
        return;
    }
    // A running GUI picks it up within a second; otherwise start one, which reads it.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    if req.exists() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe)
                .arg("--gui")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}

/// "Clip saved" notification with Open and Trim buttons (when the desktop supports them).
pub fn send_clip_notification(summary: &str, body: &str, clip: std::path::PathBuf) {
    if !has_notification_server() {
        return;
    }
    let (s, b) = (summary.to_string(), body.to_string());
    std::thread::spawn(move || {
        zbus::block_on(async {
            let Some(proxy) = notifications().await else {
                return;
            };
            // Listen before showing it, so a quick click isn't missed.
            let Ok(signals) = proxy.receive_all_signals().await else {
                return;
            };
            let Some(id) = notify(
                &proxy,
                &s,
                &b,
                "media-record",
                &[
                    "keep15",
                    "Keep last 15 s",
                    "keep30",
                    "Keep last 30 s",
                    "open",
                    "Open",
                    "trim",
                    "Trim",
                    "delete",
                    "Delete",
                ],
                6000,
            )
            .await
            else {
                return;
            };

            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                zbus::block_on(async {
                    use zbus::export::futures_core::Stream;
                    let mut signals = std::pin::pin!(signals);
                    while let Some(msg) =
                        std::future::poll_fn(|cx| signals.as_mut().poll_next(cx)).await
                    {
                        let header = msg.header();
                        let result = match header.member().map(|m| m.as_str()) {
                            Some("ActionInvoked") => msg
                                .body()
                                .deserialize::<(u32, String)>()
                                .ok()
                                .map(|(nid, a)| (nid, Some(a))),
                            Some("NotificationClosed") => msg
                                .body()
                                .deserialize::<(u32, u32)>()
                                .ok()
                                .map(|(nid, _)| (nid, None)),
                            _ => None,
                        };
                        if let Some((nid, action)) = result {
                            if nid == id {
                                let is_action = action.is_some();
                                let _ = tx.send(action);
                                if is_action {
                                    return;
                                }
                            }
                        }
                    }
                });
            });
            // Some desktops keep notifications with buttons around; don't wait forever.
            // Also some notification daemons emit NotificationClosed slightly before ActionInvoked,
            // so if we get None (closed), wait briefly for a trailing ActionInvoked.
            let action = match rx.recv_timeout(std::time::Duration::from_secs(120)) {
                Ok(Some(a)) => Some(a),
                Ok(None) => rx
                    .recv_timeout(std::time::Duration::from_millis(500))
                    .ok()
                    .flatten(),
                Err(_) => {
                    // Closing it ends the listener above.
                    let _ = proxy.call::<_, _, ()>("CloseNotification", &(id,)).await;
                    None
                }
            };
            if let Some(action) = action {
                match action.as_str() {
                    "keep15" => {
                        crate::recorder::trim_to_last(&clip, 15);
                    }
                    "keep30" => {
                        crate::recorder::trim_to_last(&clip, 30);
                    }
                    "open" => {
                        if let Err(e) = open::that(&clip) {
                            eprintln!("fclip: failed to open {}: {e}", clip.display());
                        }
                    }
                    "trim" => request_trim(&clip),
                    "delete" => {
                        if trash::delete(&clip).is_ok() || std::fs::remove_file(&clip).is_ok() {
                            if let Some(save_path) = clip.parent() {
                                let thumb = crate::clip_index::thumb_path_for(save_path, &clip);
                                let _ = std::fs::remove_file(&thumb);
                                crate::favorites::forget(save_path, &clip);
                            }
                            crate::clip_index::index().refresh();
                        }
                    }
                    _ => {}
                }
            }
        });
    });
}

#[cfg(not(target_os = "linux"))]
pub fn send_clip_notification(summary: &str, body: &str, _clip: std::path::PathBuf) {
    eprintln!("[notification] {summary}: {body}");
}

/// Helper to set `CREATE_NO_WINDOW` on Windows commands.
pub fn no_window(cmd: &mut Command) -> &mut Command {
    cmd
}

/// Creates a `Command` for ffmpeg.
pub fn ffmpeg_cmd() -> Command {
    {
        Command::new("ffmpeg")
    }
}

/// Creates a `Command` for ffprobe.
pub fn ffprobe_cmd() -> Command {
    {
        Command::new("ffprobe")
    }
}

/// Where `program` would run from: itself when it is a path, else the first match in PATH.
pub fn find_in_path(program: &str) -> Option<std::path::PathBuf> {
    #[cfg(unix)]
    let runnable = |p: &std::path::Path| {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    };
    #[cfg(not(unix))]
    let runnable = |p: &std::path::Path| p.is_file();

    if program.contains('/') || program.contains('\\') {
        let p = std::path::PathBuf::from(program);
        return runnable(&p).then_some(p);
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .flat_map(|dir| {
            let base = dir.join(program);
            {
                vec![base]
            }
        })
        .find(|p| runnable(p))
}

pub fn run_system_cmd(bin: &str, args: &[&str]) -> Option<Output> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    no_window(&mut cmd);
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            return Some(out);
        }
    }
    if is_inside_container() {
        let mut cmd = Command::new("distrobox-host-exec");
        cmd.arg(bin).args(args);
        no_window(&mut cmd);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Some(out);
            }
        }
    }
    None
}

pub fn load_icon() -> (Vec<u8>, u32, u32) {
    let mut image = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .unwrap()
        .into_rgba8();
    let (width, height) = image.dimensions();

    let size = width.min(height);
    let x = (width - size) / 2;
    let y = (height - size) / 2;

    let cropped = image::imageops::crop(&mut image, x, y, size, size).to_image();
    (cropped.into_raw(), size, size)
}

/// Starts `fclip --daemon` in its own session, so closing the terminal or the window
/// that launched it (SIGHUP) never stops the recorder.
#[cfg(unix)]
pub fn spawn_daemon() -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.arg("--daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::collections::HashMap;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::Mutex;

    struct FakeNotifications {
        shown: Mutex<Sender<(String, Vec<String>)>>,
    }

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl FakeNotifications {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _app: String,
            _replaces: u32,
            _icon: String,
            summary: String,
            _body: String,
            actions: Vec<String>,
            _hints: HashMap<String, zbus::OwnedVariant>,
            _timeout: i32,
        ) -> u32 {
            let _ = self.shown.lock().unwrap().send((summary, actions));
            7
        }

        fn close_notification(&self, _id: u32) {}
    }

    /// Clicking "Trim" on a clip notification opens the clip in the trimmer. Runs on its
    /// own session bus with a fake notification server:
    /// `dbus-run-session -- cargo test clip_notification -- --ignored`.
    #[test]
    #[ignore]
    fn clip_notification_trim_button() {
        let runtime =
            std::env::temp_dir().join(format!("fclip-notify-test-{}", std::process::id()));
        std::fs::create_dir_all(&runtime).unwrap();
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);

        let (tx, rx) = channel();
        let server = zbus::block_on(async {
            zbus::connection::Builder::session()
                .name("org.freedesktop.Notifications")
                .serve_at(
                    "/org/freedesktop/Notifications",
                    FakeNotifications {
                        shown: Mutex::new(tx),
                    },
                )
                .build()
                .await
                .unwrap()
        });

        assert!(super::has_notification_server());
        let clip = std::path::PathBuf::from("/clips/round.mp4");
        super::send_clip_notification("fclip - Replay Saved", "Saved", clip.clone());

        let (summary, actions) = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(summary, "fclip - Replay Saved");
        assert_eq!(
            actions,
            [
                "keep15",
                "Keep last 15 s",
                "keep30",
                "Keep last 30 s",
                "open",
                "Open",
                "trim",
                "Trim"
            ]
        );

        zbus::block_on(server.emit_signal(
            None::<()>,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "ActionInvoked",
            &(7u32, "trim"),
        ))
        .unwrap();
        // The request file appears; remove it before fclip would start a window for it.
        let request = super::open_request_path();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !request.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let asked = std::fs::read_to_string(&request).unwrap();
        let _ = std::fs::remove_file(&request);
        let _ = std::fs::remove_dir_all(&runtime);
        assert_eq!(asked, "/clips/round.mp4");
    }
}
