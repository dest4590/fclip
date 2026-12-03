//! GPU Screen Recorder IPC client, capability detection, and mockable CaptureBackend.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct GsrCapabilities {
    pub installed: bool,
    pub version: String,
    pub supports_ipc: bool,
    pub supports_replay_recording: bool,
}

impl GsrCapabilities {
    pub fn unified_supported(&self) -> bool {
        self.installed && self.supports_ipc && self.supports_replay_recording
    }
}

pub fn probe_capabilities(recorder_path: &str) -> GsrCapabilities {
    let help = std::process::Command::new(recorder_path)
        .arg("--help")
        .output();
    let Ok(out) = help else {
        return GsrCapabilities::default();
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let version = std::process::Command::new(recorder_path)
        .arg("--version")
        .output()
        .ok()
        .map(|v| String::from_utf8_lossy(&v.stdout).trim().to_string())
        .unwrap_or_default();

    GsrCapabilities {
        installed: true,
        version,
        supports_ipc: text.contains("-ipc"),
        supports_replay_recording: text.contains("-ro"),
    }
}

#[derive(Serialize, Debug)]
struct GsrRequest<'a, T: Serialize> {
    id: u64,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
}

#[derive(Serialize, Debug)]
struct SaveReplayData {
    #[serde(skip_serializing_if = "Option::is_none")]
    seconds: Option<u32>,
    #[serde(rename = "restart-replay", skip_serializing_if = "Option::is_none")]
    restart_replay: Option<bool>,
}

#[derive(Deserialize, Debug, PartialEq)]
pub struct GsrResponse {
    pub id: u64,
    pub result: String,
    #[serde(default)]
    pub data: Option<String>,
}

pub trait CaptureBackend: Send + Sync {
    fn save_replay(&self, seconds: Option<u32>, restart_replay: Option<bool>) -> Result<PathBuf>;
    fn start_replay_recording(&self) -> Result<()>;
    fn stop_replay_recording(&self) -> Result<PathBuf>;
    fn stop(&self) -> Result<Option<PathBuf>>;
    fn is_ready(&self) -> bool;
}

pub struct LiveGsrBackend {
    socket_path: PathBuf,
    next_id: AtomicU64,
    io_lock: Mutex<()>,
}

impl LiveGsrBackend {
    pub fn new(socket_path: PathBuf) -> Self {
        Self {
            socket_path,
            next_id: AtomicU64::new(1),
            io_lock: Mutex::new(()),
        }
    }

    fn send_request<T: Serialize>(
        &self,
        name: &str,
        data: Option<T>,
        timeout: Duration,
    ) -> Result<GsrResponse> {
        let _guard = self
            .io_lock
            .lock()
            .map_err(|_| anyhow::anyhow!("GSR IPC lock poisoned"))?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let req = GsrRequest { id, name, data };
        let mut payload = serde_json::to_string(&req)?;
        payload.push('\n');

        let mut stream = UnixStream::connect(&self.socket_path).with_context(|| {
            format!(
                "failed to connect to GSR IPC {}",
                self.socket_path.display()
            )
        })?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        stream
            .write_all(payload.as_bytes())
            .context("failed to write GSR IPC request")?;
        stream.flush()?;

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .context("failed to read GSR IPC reply")?;
        let resp: GsrResponse =
            serde_json::from_str(line.trim()).context("invalid GSR IPC JSON reply")?;
        if resp.id != id && resp.id != 0 {
            bail!(
                "mismatched GSR IPC reply id: expected {id}, got {}",
                resp.id
            );
        }
        if resp.result != "ok" {
            bail!(
                "{}",
                resp.data
                    .unwrap_or_else(|| format!("GSR IPC command '{name}' failed"))
            );
        }
        Ok(resp)
    }
}

impl CaptureBackend for LiveGsrBackend {
    fn save_replay(&self, seconds: Option<u32>, restart_replay: Option<bool>) -> Result<PathBuf> {
        let data = if seconds.is_some() || restart_replay.is_some() {
            Some(SaveReplayData {
                seconds: seconds.filter(|s| *s > 0),
                restart_replay,
            })
        } else {
            None
        };
        let resp = self.send_request("save-replay", data, Duration::from_secs(30))?;
        let path = resp
            .data
            .filter(|s| !s.is_empty())
            .context("GSR save-replay reply missing output path")?;
        Ok(PathBuf::from(path))
    }

    fn start_replay_recording(&self) -> Result<()> {
        self.send_request::<()>("start-replay-recording", None, Duration::from_secs(10))?;
        Ok(())
    }

    fn stop_replay_recording(&self) -> Result<PathBuf> {
        let resp =
            self.send_request::<()>("stop-replay-recording", None, Duration::from_secs(30))?;
        let path = resp
            .data
            .filter(|s| !s.is_empty())
            .context("GSR stop-replay-recording reply missing output path")?;
        Ok(PathBuf::from(path))
    }

    fn stop(&self) -> Result<Option<PathBuf>> {
        let resp = self.send_request::<()>("stop", None, Duration::from_secs(15))?;
        Ok(resp.data.filter(|s| !s.is_empty()).map(PathBuf::from))
    }

    fn is_ready(&self) -> bool {
        UnixStream::connect(&self.socket_path).is_ok()
    }
}

/// Deterministic mock backend for testing unified capture, simultaneous recording + clipping,
/// and failure/timeout paths without requiring a GPU or display server.
#[cfg(test)]
use std::sync::atomic::AtomicBool;
#[cfg(test)]
#[derive(Default)]
pub struct MockCaptureBackend {
    pub dir: PathBuf,
    pub recording_active: AtomicBool,
    pub replay_calls: AtomicU64,
    pub fail_next_replay: AtomicBool,
    pub fail_next_start_recording: AtomicBool,
    pub ready: AtomicBool,
    pub saved_files: Mutex<Vec<PathBuf>>,
}

#[cfg(test)]
impl MockCaptureBackend {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self {
            dir,
            recording_active: AtomicBool::new(false),
            replay_calls: AtomicU64::new(0),
            fail_next_replay: AtomicBool::new(false),
            fail_next_start_recording: AtomicBool::new(false),
            ready: AtomicBool::new(true),
            saved_files: Mutex::new(Vec::new()),
        }
    }
}

#[cfg(test)]
impl CaptureBackend for MockCaptureBackend {
    fn save_replay(&self, seconds: Option<u32>, _restart_replay: Option<bool>) -> Result<PathBuf> {
        if self.fail_next_replay.swap(false, Ordering::SeqCst) {
            bail!("mock save-replay failure");
        }
        let n = self.replay_calls.fetch_add(1, Ordering::SeqCst) + 1;
        let secs = seconds.unwrap_or(30);
        let path = self.dir.join(format!("Replay_mock_{n}_{secs}s.mp4"));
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
            .arg(&path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if let Ok(mut list) = self.saved_files.lock() {
            list.push(path.clone());
        }
        Ok(path)
    }

    fn start_replay_recording(&self) -> Result<()> {
        if self.fail_next_start_recording.swap(false, Ordering::SeqCst) {
            bail!("mock start-replay-recording failure");
        }
        self.recording_active.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stop_replay_recording(&self) -> Result<PathBuf> {
        if !self.recording_active.swap(false, Ordering::SeqCst) {
            bail!("no replay recording is running");
        }
        let path = self.dir.join("Recording_mock_session.mp4");
        std::fs::write(&path, b"mock-session-video")?;
        Ok(path)
    }

    fn stop(&self) -> Result<Option<PathBuf>> {
        self.ready.store(false, Ordering::SeqCst);
        if self.recording_active.swap(false, Ordering::SeqCst) {
            let path = self.dir.join("Recording_mock_session.mp4");
            std::fs::write(&path, b"mock-session-video")?;
            return Ok(Some(path));
        }
        Ok(None)
    }

    fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gsr_ipc_replies() {
        let ok: GsrResponse = serde_json::from_str(
            r#"{"id":1,"result":"ok","data":"/home/user/Videos/Replay_2026-08-05_14-04-22.mp4"}"#,
        )
        .unwrap();
        assert_eq!(ok.id, 1);
        assert_eq!(ok.result, "ok");
        assert_eq!(
            ok.data.as_deref(),
            Some("/home/user/Videos/Replay_2026-08-05_14-04-22.mp4")
        );

        let err: GsrResponse =
            serde_json::from_str(r#"{"id":2,"result":"error","data":"No recording running"}"#)
                .unwrap();
        assert_eq!(err.result, "error");
        assert_eq!(err.data.as_deref(), Some("No recording running"));
    }

    #[test]
    fn mock_backend_supports_simultaneous_recording_and_replay() {
        let dir = std::env::temp_dir().join(format!("fclip-mock-gsr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mock = MockCaptureBackend::new(dir.clone());

        mock.start_replay_recording().unwrap();
        assert!(mock.recording_active.load(Ordering::SeqCst));

        let c1 = mock.save_replay(Some(15), Some(false)).unwrap();
        let c2 = mock.save_replay(Some(30), Some(false)).unwrap();
        assert!(c1.is_file());
        assert!(c2.is_file());
        assert_ne!(c1, c2);
        // Full recording must still be active after saving replays.
        assert!(mock.recording_active.load(Ordering::SeqCst));

        let rec = mock.stop_replay_recording().unwrap();
        assert!(rec.is_file());
        assert!(!mock.recording_active.load(Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
