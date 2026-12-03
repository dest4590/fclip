//! Live GPU Screen Recorder integration test.
//!
//! Run with:
//!   cargo test --test gsr_live -- --ignored --nocapture

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn ffprobe_validate(path: &Path) -> (bool, f64, String) {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration,format_name:stream=codec_type,codec_name,width,height",
            "-of",
            "json",
        ])
        .arg(path)
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let dur = v["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            let has_video = v["streams"]
                .as_array()
                .map(|arr| arr.iter().any(|s| s["codec_type"] == "video"))
                .unwrap_or(false);
            (has_video && dur > 0.0, dur, text)
        }
        Ok(o) => (false, 0.0, String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => (false, 0.0, e.to_string()),
    }
}

fn send_ipc(
    sock: &Path,
    id: u64,
    name: &str,
    data: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut stream = UnixStream::connect(sock).expect("connect to GSR IPC socket");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let mut req = serde_json::json!({ "id": id, "name": name });
    if let Some(d) = data {
        req["data"] = d;
    }
    let mut payload = serde_json::to_string(&req).unwrap();
    payload.push('\n');
    stream.write_all(payload.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read GSR IPC reply");
    println!("IPC [{name}] -> {}", line.trim());
    serde_json::from_str(line.trim()).expect("valid JSON reply")
}

#[test]
#[ignore = "Requires live desktop with gpu-screen-recorder and display"]
fn live_gsr_unified_capture_and_ffprobe_verification() {
    let tmp = std::env::temp_dir().join(format!("fclip-gsr-live-{}", std::process::id()));
    let replay_dir = tmp.join("replays");
    let session_dir = tmp.join("sessions");
    std::fs::create_dir_all(&replay_dir).unwrap();
    std::fs::create_dir_all(&session_dir).unwrap();
    let sock = tmp.join("gsr.sock");

    // Pick first available monitor from --list-capture-options
    let opts = Command::new("gpu-screen-recorder")
        .arg("--list-capture-options")
        .output()
        .expect("run gpu-screen-recorder --list-capture-options");
    let opts_str = String::from_utf8_lossy(&opts.stdout);
    let target = opts_str
        .lines()
        .filter_map(|l| l.split('|').next())
        .find(|s| !s.is_empty() && *s != "region" && *s != "portal")
        .unwrap_or("screen")
        .to_string();
    println!("Using capture target: {target}");

    let mut child = Command::new("gpu-screen-recorder")
        .args([
            "-w",
            &target,
            "-f",
            "30",
            "-r",
            "10",
            "-c",
            "mp4",
            "-o",
            replay_dir.to_str().unwrap(),
            "-ro",
            session_dir.to_str().unwrap(),
            "-ipc",
            sock.to_str().unwrap(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gpu-screen-recorder");

    // Wait for socket to appear
    let start = Instant::now();
    while !sock.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "GSR IPC socket did not appear within 10s"
        );
        if let Some(status) = child.try_wait().unwrap() {
            panic!("GSR exited early with {status}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    // 1. Start full-session recording
    let r1 = send_ipc(&sock, 1, "start-replay-recording", None);
    assert_eq!(r1["result"], "ok", "start-replay-recording failed: {r1}");

    // 2. Wait for replay buffer to accumulate a few seconds
    std::thread::sleep(Duration::from_secs(4));

    // 3. Save two replay clips while session recording continues
    let r2 = send_ipc(
        &sock,
        2,
        "save-replay",
        Some(serde_json::json!({ "seconds": 3, "restart-replay": false })),
    );
    assert_eq!(r2["result"], "ok", "save-replay #1 failed: {r2}");
    let clip1 = PathBuf::from(r2["data"].as_str().expect("clip1 path"));

    std::thread::sleep(Duration::from_secs(2));

    let r3 = send_ipc(
        &sock,
        3,
        "save-replay",
        Some(serde_json::json!({ "seconds": 4, "restart-replay": false })),
    );
    assert_eq!(r3["result"], "ok", "save-replay #2 failed: {r3}");
    let clip2 = PathBuf::from(r3["data"].as_str().expect("clip2 path"));

    // 4. Confirm GSR process is still alive
    assert!(
        child.try_wait().unwrap().is_none(),
        "GSR exited unexpectedly during replay saves"
    );

    // 5. Stop full-session recording
    let r4 = send_ipc(&sock, 4, "stop-replay-recording", None);
    assert_eq!(r4["result"], "ok", "stop-replay-recording failed: {r4}");
    let session_file = PathBuf::from(r4["data"].as_str().expect("session path"));

    // 6. Stop GSR process
    let r5 = send_ipc(&sock, 5, "stop", None);
    assert_eq!(r5["result"], "ok", "stop failed: {r5}");

    let status = child.wait().expect("wait for GSR");
    assert!(
        status.success(),
        "GSR exited with non-zero status: {status}"
    );

    // 7. Validate all resulting media files with ffprobe
    for (label, path) in [
        ("clip1", &clip1),
        ("clip2", &clip2),
        ("session", &session_file),
    ] {
        assert!(path.exists(), "{label} does not exist: {}", path.display());
        let (ok, dur, info) = ffprobe_validate(path);
        println!("{label}: ok={ok}, dur={dur:.2}s, path={}", path.display());
        assert!(ok, "{label} failed ffprobe validation: {info}");
    }

    let (_, dur_session, _) = ffprobe_validate(&session_file);
    assert!(
        dur_session >= 5.0,
        "session duration {dur_session:.2}s too short to cover clipping events"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
