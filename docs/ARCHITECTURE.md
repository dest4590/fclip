# FClip Architecture

## 1. Unified Capture Engine (`src/capture/` + `src/recorder.rs`)
FClip uses a single `gpu-screen-recorder` process (v6.1.5+ / v5.10.2+ IPC protocol) with a single hardware encoder pipeline:
- Replay buffer: `-r <replay_seconds> -o <replay_dir>`
- Simultaneous full-session recording: `-ro <sessions_dir>`
- Control socket: `-ipc <XDG_RUNTIME_DIR/fclip-gsr.sock>`

### Independent State Model
- **CaptureLifecycle**: `Idle | Starting | Running | Stopping | Failed`
- **ReplayLifecycle**: `Disabled | WarmingUp | Ready | Failed`
- **SessionLifecycle**: `None | Starting | Recording | Finalizing | Completed | Failed`
- **ClipRequestLifecycle**: `Queued | Saving | Processing | Completed | Failed`

### GSR IPC Protocol
Newline-delimited JSON requests and replies over Unix domain socket:
- `{"id": N, "name": "save-replay", "data": {"seconds": S, "restart-replay": B}}` -> `{"id": N, "result": "ok", "data": "/path/to/Replay_....mp4"}`
- `{"id": N, "name": "start-replay-recording"}` -> `{"id": N, "result": "ok"}`
- `{"id": N, "name": "stop-replay-recording"}` -> `{"id": N, "result": "ok", "data": "/path/to/Recording_....mp4"}`
- `{"id": N, "name": "stop"}` -> `{"id": N, "result": "ok"}`

A `CaptureBackend` trait abstracts GSR IPC vs a `MockCaptureBackend` for deterministic unit and integration testing.

## 2. Reliable Clip Request Pipeline (`src/clip_requests.rs`)
Each clip hotkey press creates a `ClipRequest`:
- `id: u64` (unique monotonic ID)
- `session_id: Option<String>`
- `game: Option<String>`
- `requested_duration: u32`
- `requested_at: SystemTime`
- `label: Option<String>`
- `status: ClipRequestStatus` (`Queued | Saving | Processing | Completed | Failed`)
- `output_file: Option<PathBuf>`
- `error: Option<String>`

Requests are serialized through the GSR IPC worker so every `save-replay` response maps deterministically to the exact `ClipRequest` that triggered it. Post-processing (trimming if needed, audio offset, move to game folder, marker attachment, track metadata, thumbnail, library refresh, sound + notification) runs asynchronously without blocking capture or the daemon lock.

## 3. Game Session Manager (`src/session.rs`)
A `GameSession` represents a complete gaming period:
- `id: String` (UUID / timestamp-based unique ID)
- `game: String`
- `started_at: SystemTime`, `ended_at: Option<SystemTime>`
- `monotonic_start_ms: u64` (for accurate marker correlation)
- `duration_secs: f64`
- `recording_path: Option<PathBuf>` (hidden/staging `.active_*.mp4` while recording, finalized to `<Game>_Session_<timestamp>.mp4`)
- `clip_paths: Vec<PathBuf>`
- `markers: Vec<SessionMarker>` (never pruned while session is active)
- `status: SessionLifecycle`
- `favorite: bool`

Manual stops set a `manual_stop_game` guard so `auto_record_sessions` does not immediately restart recording for the same game until the game exits or the user manually starts again. Switching games finalizes the previous session and starts a new one.

## 4. Media Library & Storage (`src/clip_index.rs`, `src/cleanup.rs`, `src/session.rs`)
- Active recordings and exports are registered in an active-file protection set and written with `.active_` / `.part` staging or tracked paths so `ClipIndex` and `cleanup` never surface or delete in-progress media.
- Separate retention policies for full sessions vs independent clips.
- Favorites, notes, and tags remain protected.
