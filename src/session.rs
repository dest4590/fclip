//! Game Session Manager: tracks complete gaming sessions, markers, associated clips,
//! active file protection, and crash recovery.

use crate::capture_state::SessionLifecycle;
use crate::markers::MarkKind;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

static ACTIVE_FILES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn active_set() -> &'static Mutex<HashSet<PathBuf>> {
    ACTIVE_FILES.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn register_active_file(path: &Path) {
    if let Ok(mut set) = active_set().lock() {
        set.insert(path.to_path_buf());
    }
}

pub fn unregister_active_file(path: &Path) {
    if let Ok(mut set) = active_set().lock() {
        set.remove(path);
    }
}

pub fn is_active_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with('.') || name.contains(".part.") || name.contains(".active.") {
        return true;
    }
    active_set()
        .lock()
        .map(|set| set.contains(path))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionMarker {
    pub t_secs: f64,
    pub wall_time: SystemTime,
    pub kind: MarkKind,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionCaptureConfig {
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub resolution: String,
    pub codec: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSession {
    pub id: String,
    pub game: String,
    pub started_at: SystemTime,
    pub ended_at: Option<SystemTime>,
    pub duration_secs: f64,
    pub recording_path: Option<PathBuf>,
    #[serde(default)]
    pub clip_paths: Vec<PathBuf>,
    #[serde(default)]
    pub markers: Vec<SessionMarker>,
    pub status: SessionLifecycle,
    #[serde(default)]
    pub favorite: bool,
    pub capture_config: SessionCaptureConfig,
}

impl GameSession {
    pub fn new(id: String, game: String, capture_config: SessionCaptureConfig) -> Self {
        Self {
            id,
            game,
            started_at: SystemTime::now(),
            ended_at: None,
            duration_secs: 0.0,
            recording_path: None,
            clip_paths: Vec::new(),
            markers: Vec::new(),
            status: SessionLifecycle::Starting,
            favorite: false,
            capture_config,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionStore {
    pub sessions: Vec<GameSession>,
}

impl SessionStore {
    pub fn store_path(save_path: &Path) -> PathBuf {
        crate::clip_index::thumb_dir(save_path).join("sessions.json")
    }

    pub fn load(save_path: &Path) -> Self {
        let path = Self::store_path(save_path);
        std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, save_path: &Path) {
        let path = Self::store_path(save_path);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("json.tmp");
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    pub fn upsert(&mut self, session: GameSession) {
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            self.sessions.push(session);
        }
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut GameSession> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        if let Some(s) = self.get_mut(id) {
            s.favorite = !s.favorite;
            return s.favorite;
        }
        false
    }

    pub fn delete_session(&mut self, id: &str) -> Option<GameSession> {
        let idx = self.sessions.iter().position(|s| s.id == id)?;
        Some(self.sessions.remove(idx))
    }

    /// Marks any session left in `Starting` or `Recording` from a previous crashed run as
    /// `Completed` (if its file exists and is non-empty) or `Failed` otherwise.
    pub fn recover_stale_sessions(&mut self) -> usize {
        let mut recovered = 0;
        for s in &mut self.sessions {
            if matches!(
                s.status,
                SessionLifecycle::Starting
                    | SessionLifecycle::Recording
                    | SessionLifecycle::Finalizing
            ) {
                let valid = s
                    .recording_path
                    .as_ref()
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map(|m| m.len() > 0)
                    .unwrap_or(false);
                s.status = if valid {
                    SessionLifecycle::Completed
                } else {
                    SessionLifecycle::Failed
                };
                if s.ended_at.is_none() {
                    s.ended_at = Some(SystemTime::now());
                }
                recovered += 1;
            }
        }
        recovered
    }
}

pub fn generate_session_id(game: &str) -> String {
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
    let slug: String = game
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    let slug = if slug.is_empty() { "session" } else { &slug };
    format!("{slug}_{ts}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn session_store_roundtrip_and_crash_recovery() {
        let dir = std::env::temp_dir().join(format!("fclip-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let video = dir.join("Game_session.mp4");
        std::fs::write(&video, b"valid-mp4-bytes").unwrap();

        let mut store = SessionStore::default();
        let mut s1 = GameSession::new(
            "s1".into(),
            "Counter-Strike 2".into(),
            SessionCaptureConfig {
                fps: 60,
                bitrate_kbps: 20000,
                resolution: "1920x1080".into(),
                codec: "h264".into(),
            },
        );
        s1.status = SessionLifecycle::Recording;
        s1.recording_path = Some(video.clone());
        // Add a marker > 3 hours in (must not be pruned).
        s1.markers.push(SessionMarker {
            t_secs: 10850.5,
            wall_time: SystemTime::now(),
            kind: MarkKind::Marker,
            label: Some("3h clutch".into()),
        });
        store.upsert(s1);

        let mut s2 = GameSession::new(
            "s2".into(),
            "Deadlock".into(),
            SessionCaptureConfig {
                fps: 60,
                bitrate_kbps: 20000,
                resolution: "Native".into(),
                codec: "auto".into(),
            },
        );
        s2.status = SessionLifecycle::Starting;
        store.upsert(s2);

        store.save(&dir);

        let mut loaded = SessionStore::load(&dir);
        assert_eq!(loaded.sessions.len(), 2);
        let recovered = loaded.recover_stale_sessions();
        assert_eq!(recovered, 2);
        assert_eq!(loaded.sessions[0].status, SessionLifecycle::Completed);
        assert_eq!(loaded.sessions[0].markers.len(), 1);
        assert_eq!(loaded.sessions[0].markers[0].t_secs, 10850.5);
        assert_eq!(loaded.sessions[1].status, SessionLifecycle::Failed);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_file_protection_tracks_paths() {
        let p = PathBuf::from("/tmp/fclip_active_test_123.mp4");
        assert!(!is_active_file(&p));
        register_active_file(&p);
        assert!(is_active_file(&p));
        unregister_active_file(&p);
        assert!(!is_active_file(&p));

        assert!(is_active_file(Path::new("/tmp/.hidden_temp.mp4")));
        assert!(is_active_file(Path::new("/tmp/foo.part.mp4")));
    }

    #[test]
    fn deleting_session_preserves_independent_clips() {
        let dir = std::env::temp_dir().join(format!("fclip-sess-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("clip1.mp4");
        std::fs::write(&clip, b"clip").unwrap();

        let mut store = SessionStore::default();
        let mut s = GameSession::new(
            "s1".into(),
            "Game".into(),
            SessionCaptureConfig {
                fps: 60,
                bitrate_kbps: 15000,
                resolution: "Native".into(),
                codec: "auto".into(),
            },
        );
        s.clip_paths.push(clip.clone());
        s.ended_at = Some(SystemTime::now() + Duration::from_secs(10));
        store.upsert(s);

        let removed = store.delete_session("s1");
        assert!(removed.is_some());
        assert!(clip.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
