# FClip Phase 2 Plan

## Milestone 1 — Real Capture Verification
- Verify `gpu-screen-recorder 6.1.5` `-ipc` protocol, `-ro` simultaneous recording, `save-replay`, `start-replay-recording`, `stop-replay-recording`, `stop`.
- Add `tests/gsr_live.rs` (`#[ignore]` live integration test) and run on real desktop with FFprobe validation.

## Milestone 2 — Transactional Session Storage
- Replace `sessions.json` read-modify-write with SQLite (`rusqlite` with bundled SQLite, WAL mode, foreign keys, `busy_timeout`, schema migrations, transactions, indexed `sessions` and `clips` / `markers` tables).
- Idempotent migration from `sessions.json` with `.bak` backup.
- Concurrent tests for session finalization, clip association, and favorite updates.

## Milestone 3 — Crash Recovery and Media Integrity
- Validate media with `ffprobe` during crash recovery (distinguish valid, empty, truncated/corrupted).
- Never silently delete corrupted recordings; preserve/quarantine for manual recovery.
- Replace fake `b"valid-mp4-bytes"` test fixtures with real generated MP4s.

## Milestone 4 — Capture Control and Clip Request Reliability
- Preserve exact hotkey `requested_at` timestamp.
- Ensure slow/failed `LiveGsrBackend` calls have explicit timeouts and never freeze the daemon/GUI.
- Validate saved clip files (existence, non-empty, `ffprobe` check) before emitting success notifications.

## Milestone 5 — Active File Protection
- Cross-process active-file lock/registry (file-backed or SQLite-backed) so daemon, GUI, cleanup, and export jobs respect active recordings, pending replays, and export inputs/outputs, with stale PID recovery.

## Milestone 6 — Editor State and Non-Destructive Editing
- Expand `EditSnapshot` and `EditDraft` to include volume/mute, audio track selection, crop, text/media/sound overlays, and viewport.
- Versioned atomic draft persistence, debounced autosave, complete Undo/Redo with drag coalescing.

## Milestone 7 — Editor UX Polish
- Compact top bar with primary `Save Clip` action, contextual inspector (with drawer/modal fallback for narrow widths < 780px), playback controls below preview.
- Visually inspect live GUI screenshots.

## Milestone 8 — Professional Timeline
- Time-based viewport (pixels-per-second), cursor-centered zoom, fit selection/session, frame stepping, marker snapping.
- Asynchronous FFmpeg-based audio waveform extraction with multi-resolution peak cache.

## Milestone 9 — Library UX and Session Details
- Cached library state (no per-frame full DB reload), search/game filter, date grouping, session details with markers and associated clips.

## Milestone 10 — In-Game Workflow Polish
- Verify auto-record, hotkeys, manual-stop guard, game-switching boundaries, and clean user-facing settings.

## Milestone 11 & 12 — Testing, Performance & Final Review
- Run `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, `cargo build --release`.
- Complete `docs/PHASE2_REPORT.md` with honest verification status.
