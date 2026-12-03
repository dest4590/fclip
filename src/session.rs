//! Game Session Manager: tracks complete gaming sessions, markers, associated clips,
//! active file protection, and crash recovery.

use crate::capture_state::SessionLifecycle;
use crate::markers::MarkKind;
use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static ACTIVE_FILES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn active_set() -> &'static Mutex<HashSet<PathBuf>> {
    ACTIVE_FILES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn normalize_active_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn lock_dir() -> PathBuf {
    #[cfg(unix)]
    let uid = unsafe { libc::geteuid() };
    #[cfg(not(unix))]
    let uid = 0u32;
    std::env::temp_dir().join(format!("fclip-active-locks-{uid}"))
}

fn lock_file_for(path: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let norm = normalize_active_path(path);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    norm.hash(&mut hasher);
    let h1 = hasher.finish();
    let h2 = fnv1a_64(norm.to_string_lossy().as_bytes());
    lock_dir().join(format!("{h1:016x}{h2:016x}.lock"))
}

fn process_start_time(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rparen = stat.rfind(')')?;
    let after = stat.get(rparen + 2..)?;
    after.split_whitespace().nth(19)?.parse::<u64>().ok()
}

fn is_lock_alive(content: &str) -> bool {
    let trimmed = content.trim();
    let (pid_str, start_str) = match trimmed.split_once(':') {
        Some((p, s)) => (p, Some(s)),
        None => (trimmed, None),
    };
    let Ok(pid) = pid_str.parse::<u32>() else {
        return false;
    };
    if !Path::new(&format!("/proc/{pid}")).exists() {
        return false;
    }
    if let Some(expected) = start_str
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&v| v > 0)
    {
        if let Some(actual) = process_start_time(pid) {
            return actual == expected;
        }
    }
    true
}

pub fn register_active_file(path: &Path) {
    let norm = normalize_active_path(path);
    if let Ok(mut set) = active_set().lock() {
        set.insert(norm.clone());
    }
    let lock_path = lock_file_for(&norm);
    if let Some(parent) = lock_path.parent() {
        let _ = std::fs::create_dir_all(parent);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    let pid = std::process::id();
    let start = process_start_time(pid).unwrap_or(0);
    let _ = std::fs::write(&lock_path, format!("{pid}:{start}"));
}

pub fn unregister_active_file(path: &Path) {
    let norm = normalize_active_path(path);
    if let Ok(mut set) = active_set().lock() {
        set.remove(&norm);
        set.remove(path);
    }
    let _ = std::fs::remove_file(lock_file_for(&norm));
}

pub fn is_active_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with('.') || name.contains(".part.") || name.contains(".active.") {
        return true;
    }
    let norm = normalize_active_path(path);
    if active_set()
        .lock()
        .map(|set| set.contains(&norm) || set.contains(path))
        .unwrap_or(false)
    {
        return true;
    }
    let lock_path = lock_file_for(&norm);
    if let Ok(content) = std::fs::read_to_string(&lock_path) {
        if is_lock_alive(&content) {
            return true;
        }
        // Stale lock from a crashed or reused-PID process — clean it up.
        let _ = std::fs::remove_file(&lock_path);
    }
    false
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

fn system_time_to_ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64
}

fn ms_to_system_time(ms: i64) -> SystemTime {
    if ms <= 0 {
        UNIX_EPOCH
    } else {
        UNIX_EPOCH + Duration::from_millis(ms as u64)
    }
}

fn status_to_str(status: SessionLifecycle) -> &'static str {
    match status {
        SessionLifecycle::None => "None",
        SessionLifecycle::Starting => "Starting",
        SessionLifecycle::Recording => "Recording",
        SessionLifecycle::Finalizing => "Finalizing",
        SessionLifecycle::Completed => "Completed",
        SessionLifecycle::Failed => "Failed",
    }
}

fn str_to_status(s: &str) -> SessionLifecycle {
    match s {
        "None" => SessionLifecycle::None,
        "Starting" => SessionLifecycle::Starting,
        "Recording" => SessionLifecycle::Recording,
        "Finalizing" => SessionLifecycle::Finalizing,
        "Completed" => SessionLifecycle::Completed,
        "Failed" => SessionLifecycle::Failed,
        _ => SessionLifecycle::Failed,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MediaIntegrity {
    Valid { duration_secs: f64 },
    Empty,
    Corrupted(String),
}

pub fn validate_media_file(path: &Path) -> MediaIntegrity {
    let Ok(meta) = std::fs::metadata(path) else {
        return MediaIntegrity::Empty;
    };
    if meta.len() == 0 {
        return MediaIntegrity::Empty;
    }
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type",
            "-of",
            "json",
        ])
        .arg(path)
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_default();
            let dur = v["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            let has_video = v["streams"]
                .as_array()
                .map(|arr| arr.iter().any(|s| s["codec_type"] == "video"))
                .unwrap_or(false);
            if has_video && dur > 0.0 {
                MediaIntegrity::Valid { duration_secs: dur }
            } else {
                MediaIntegrity::Corrupted("missing video stream or zero duration".into())
            }
        }
        Ok(o) => MediaIntegrity::Corrupted(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => MediaIntegrity::Corrupted(e.to_string()),
    }
}

impl SessionStore {
    pub fn db_path(save_path: &Path) -> PathBuf {
        crate::clip_index::thumb_dir(save_path).join("sessions.db")
    }

    pub fn store_path(save_path: &Path) -> PathBuf {
        crate::clip_index::thumb_dir(save_path).join("sessions.json")
    }

    pub fn open_db(save_path: &Path) -> Result<Connection> {
        let db_path = Self::db_path(save_path);
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create session db dir {}", parent.display()))?;
        }
        let conn = Connection::open(&db_path)
            .with_context(|| format!("open session db {}", db_path.display()))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
        .context("configure SQLite pragmas")?;

        let version: i32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap_or(0);
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                    id TEXT PRIMARY KEY,
                    game TEXT NOT NULL,
                    started_at_ms INTEGER NOT NULL,
                    ended_at_ms INTEGER,
                    duration_secs REAL NOT NULL,
                    recording_path TEXT,
                    status TEXT NOT NULL,
                    favorite INTEGER NOT NULL DEFAULT 0,
                    capture_config_json TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS session_clips (
                    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                    clip_path TEXT NOT NULL,
                    PRIMARY KEY (session_id, clip_path)
                );
                CREATE TABLE IF NOT EXISTS session_markers (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                    t_secs REAL NOT NULL,
                    wall_time_ms INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    label TEXT
                );
                CREATE INDEX IF NOT EXISTS idx_sessions_started ON sessions(started_at_ms);
                CREATE INDEX IF NOT EXISTS idx_clips_session ON session_clips(session_id);
                CREATE INDEX IF NOT EXISTS idx_markers_session ON session_markers(session_id);
                PRAGMA user_version = 1;",
            )
            .context("initialize sessions.db schema v1")?;
        }

        Self::migrate_legacy_json(&conn, save_path)?;
        Ok(conn)
    }

    fn migrate_legacy_json(conn: &Connection, save_path: &Path) -> Result<()> {
        let json_path = Self::store_path(save_path);
        if !json_path.exists() {
            return Ok(());
        }
        let bak_path = json_path.with_extension("json.migrated.bak");
        let bytes = match std::fs::read(&json_path) {
            Ok(b) => b,
            Err(_) => return Ok(()),
        };
        let legacy: SessionStore = match serde_json::from_slice(&bytes) {
            Ok(s) => s,
            Err(_) => return Ok(()),
        };

        let tx = conn.unchecked_transaction()?;
        for s in &legacy.sessions {
            Self::upsert_session_tx(&tx, s)?;
        }
        tx.commit()?;

        if !bak_path.exists() {
            let _ = std::fs::rename(&json_path, &bak_path);
        }
        Ok(())
    }

    fn upsert_session_tx(conn: &Connection, s: &GameSession) -> Result<()> {
        let cfg_json = serde_json::to_string(&s.capture_config)?;
        conn.execute(
            "INSERT INTO sessions (
                id, game, started_at_ms, ended_at_ms, duration_secs,
                recording_path, status, favorite, capture_config_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(id) DO UPDATE SET
                game = excluded.game,
                started_at_ms = excluded.started_at_ms,
                ended_at_ms = excluded.ended_at_ms,
                duration_secs = excluded.duration_secs,
                recording_path = excluded.recording_path,
                status = excluded.status,
                favorite = excluded.favorite,
                capture_config_json = excluded.capture_config_json",
            params![
                s.id,
                s.game,
                system_time_to_ms(s.started_at),
                s.ended_at.map(system_time_to_ms),
                s.duration_secs,
                s.recording_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string()),
                status_to_str(s.status),
                if s.favorite { 1 } else { 0 },
                cfg_json,
            ],
        )?;
        for cp in &s.clip_paths {
            conn.execute(
                "INSERT OR IGNORE INTO session_clips (session_id, clip_path) VALUES (?1, ?2)",
                params![s.id, cp.to_string_lossy().to_string()],
            )?;
        }
        conn.execute(
            "DELETE FROM session_markers WHERE session_id = ?1",
            params![s.id],
        )?;
        for m in &s.markers {
            let kind_json = serde_json::to_string(&m.kind)?;
            conn.execute(
                "INSERT INTO session_markers (session_id, t_secs, wall_time_ms, kind, label)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    s.id,
                    m.t_secs,
                    system_time_to_ms(m.wall_time),
                    kind_json,
                    m.label,
                ],
            )?;
        }
        Ok(())
    }

    pub fn try_load(save_path: &Path) -> Result<Self> {
        let conn = Self::open_db(save_path)?;
        let mut stmt = conn.prepare(
            "SELECT id, game, started_at_ms, ended_at_ms, duration_secs,
                    recording_path, status, favorite, capture_config_json
             FROM sessions
             ORDER BY started_at_ms ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let game: String = row.get(1)?;
            let started_ms: i64 = row.get(2)?;
            let ended_ms: Option<i64> = row.get(3)?;
            let duration_secs: f64 = row.get(4)?;
            let rec_path: Option<String> = row.get(5)?;
            let status_str: String = row.get(6)?;
            let fav: i64 = row.get(7)?;
            let cfg_json: String = row.get(8)?;
            let capture_config: SessionCaptureConfig =
                serde_json::from_str(&cfg_json).unwrap_or(SessionCaptureConfig {
                    fps: 60,
                    bitrate_kbps: 0,
                    resolution: "native".into(),
                    codec: "h264".into(),
                });
            Ok(GameSession {
                id,
                game,
                started_at: ms_to_system_time(started_ms),
                ended_at: ended_ms.map(ms_to_system_time),
                duration_secs,
                recording_path: rec_path.map(PathBuf::from),
                clip_paths: Vec::new(),
                markers: Vec::new(),
                status: str_to_status(&status_str),
                favorite: fav != 0,
                capture_config,
            })
        })?;

        let mut sessions = Vec::new();
        for s in rows {
            let mut s = s?;
            let mut clip_stmt =
                conn.prepare("SELECT clip_path FROM session_clips WHERE session_id = ?1")?;
            let clips = clip_stmt.query_map(params![s.id], |r| r.get::<_, String>(0))?;
            for c in clips {
                s.clip_paths.push(PathBuf::from(c?));
            }
            let mut mark_stmt = conn.prepare(
                "SELECT t_secs, wall_time_ms, kind, label FROM session_markers WHERE session_id = ?1 ORDER BY t_secs ASC",
            )?;
            let marks = mark_stmt.query_map(params![s.id], |r| {
                let t_secs: f64 = r.get(0)?;
                let wall_ms: i64 = r.get(1)?;
                let kind_json: String = r.get(2)?;
                let label: Option<String> = r.get(3)?;
                let kind: MarkKind = serde_json::from_str(&kind_json).unwrap_or(MarkKind::Marker);
                Ok(SessionMarker {
                    t_secs,
                    wall_time: ms_to_system_time(wall_ms),
                    kind,
                    label,
                })
            })?;
            for m in marks {
                s.markers.push(m?);
            }
            sessions.push(s);
        }

        Ok(Self { sessions })
    }

    pub fn load(save_path: &Path) -> Self {
        match Self::try_load(save_path) {
            Ok(store) => store,
            Err(e) => {
                eprintln!("fclip: failed to load session store: {e}");
                Self::default()
            }
        }
    }

    pub fn try_save(&self, save_path: &Path) -> Result<()> {
        let mut conn = Self::open_db(save_path)?;
        let tx = conn.transaction()?;
        for s in &self.sessions {
            Self::upsert_session_tx(&tx, s)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save(&self, save_path: &Path) {
        if let Err(e) = self.try_save(save_path) {
            eprintln!("fclip: failed to save session store: {e}");
        }
    }

    #[allow(dead_code)]
    pub fn upsert_session(save_path: &Path, session: &GameSession) -> Result<()> {
        let mut conn = Self::open_db(save_path)?;
        let tx = conn.transaction()?;
        Self::upsert_session_tx(&tx, session)?;
        tx.commit()?;
        Ok(())
    }

    pub fn attach_clip(save_path: &Path, session_id: &str, clip_path: &Path) -> Result<()> {
        let mut conn = Self::open_db(save_path)?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO session_clips (session_id, clip_path) VALUES (?1, ?2)",
            params![session_id, clip_path.to_string_lossy().to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn toggle_favorite_tx(save_path: &Path, session_id: &str) -> Result<bool> {
        let mut conn = Self::open_db(save_path)?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE sessions SET favorite = CASE WHEN favorite = 0 THEN 1 ELSE 0 END WHERE id = ?1",
            params![session_id],
        )?;
        let fav: i64 = tx.query_row(
            "SELECT favorite FROM sessions WHERE id = ?1",
            params![session_id],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(fav != 0)
    }

    pub fn delete_session_tx(save_path: &Path, session_id: &str) -> Result<()> {
        let mut conn = Self::open_db(save_path)?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn upsert(&mut self, session: GameSession) {
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == session.id) {
            *existing = session;
        } else {
            self.sessions.push(session);
        }
    }

    #[allow(dead_code)]
    pub fn get_mut(&mut self, id: &str) -> Option<&mut GameSession> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    #[allow(dead_code)]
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
                let integrity = s
                    .recording_path
                    .as_ref()
                    .map(|p| validate_media_file(p))
                    .unwrap_or(MediaIntegrity::Empty);
                match integrity {
                    MediaIntegrity::Valid { duration_secs } => {
                        s.status = SessionLifecycle::Completed;
                        if s.duration_secs <= 0.0 {
                            s.duration_secs = duration_secs;
                        }
                    }
                    MediaIntegrity::Empty | MediaIntegrity::Corrupted(_) => {
                        // Preserve corrupted/incomplete file for manual recovery; never delete.
                        s.status = SessionLifecycle::Failed;
                    }
                }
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
        let status = std::process::Command::new("ffmpeg")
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
            .arg(&video)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("ffmpeg must be installed for media integrity tests");
        assert!(status.success());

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

    #[test]
    fn sqlite_migration_is_idempotent_and_creates_backup() {
        let dir = std::env::temp_dir().join(format!("fclip-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut legacy = SessionStore::default();
        legacy.upsert(GameSession::new(
            "legacy_1".into(),
            "LegacyGame".into(),
            SessionCaptureConfig {
                fps: 60,
                bitrate_kbps: 10000,
                resolution: "1080p".into(),
                codec: "h264".into(),
            },
        ));
        let json_path = SessionStore::store_path(&dir);
        std::fs::create_dir_all(json_path.parent().unwrap()).unwrap();
        std::fs::write(&json_path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();

        let loaded1 = SessionStore::load(&dir);
        assert_eq!(loaded1.sessions.len(), 1);
        assert_eq!(loaded1.sessions[0].id, "legacy_1");
        assert!(json_path.with_extension("json.migrated.bak").exists());

        // Second load must be idempotent
        let loaded2 = SessionStore::load(&dir);
        assert_eq!(loaded2.sessions.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_session_updates_do_not_lose_data() {
        let dir =
            std::env::temp_dir().join(format!("fclip-concurrent-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let s = GameSession::new(
            "conc_1".into(),
            "TestGame".into(),
            SessionCaptureConfig {
                fps: 60,
                bitrate_kbps: 15000,
                resolution: "Native".into(),
                codec: "auto".into(),
            },
        );
        SessionStore::upsert_session(&dir, &s).unwrap();

        let mut handles = Vec::new();
        for i in 0..8 {
            let d = dir.clone();
            handles.push(std::thread::spawn(move || {
                let clip = d.join(format!("clip_{i}.mp4"));
                SessionStore::attach_clip(&d, "conc_1", &clip).unwrap();
            }));
        }
        let d_fav = dir.clone();
        handles.push(std::thread::spawn(move || {
            let _ = SessionStore::toggle_favorite_tx(&d_fav, "conc_1").unwrap();
        }));

        for h in handles {
            h.join().unwrap();
        }

        let loaded = SessionStore::load(&dir);
        assert_eq!(loaded.sessions.len(), 1);
        assert_eq!(loaded.sessions[0].clip_paths.len(), 8);
        assert!(loaded.sessions[0].favorite);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_integrity_distinguishes_empty_and_corrupted_without_deleting() {
        let dir = std::env::temp_dir().join(format!("fclip-integrity-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let empty = dir.join("empty.mp4");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(validate_media_file(&empty), MediaIntegrity::Empty);

        let corrupt = dir.join("corrupt.mp4");
        std::fs::write(&corrupt, b"not-a-valid-mp4-container").unwrap();
        assert!(matches!(
            validate_media_file(&corrupt),
            MediaIntegrity::Corrupted(_)
        ));
        assert!(corrupt.exists(), "corrupted file must be preserved");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
