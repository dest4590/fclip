# FClip Medal-like Experience Overhaul Plan

## Overview
Transform FClip from a GPU Screen Recorder GUI wrapper into a gaming-first, native Linux recording and clipping application with unified capture (simultaneous full-session recording + instant replay clipping), reliable clip requests, a proper Game Session Manager, relational/indexed media library, redesigned Dashboard & Library, Editor 2.0, reliable Export Pipeline, and comprehensive tests.

## Milestone 1 — Repository Audit (Completed)
Confirmed all 12 suspected issues in the codebase:
1. **Replay and continuous recording are mutually exclusive** (`Critical`) — `src/recorder.rs`: `RecordingMode::{None, Replay, Continuous}` kills the running process when switching modes.
2. **Starting continuous recording disables clipping** (`Critical`) — `src/recorder.rs`: `start_recording()` stops `Replay`; `save_with_signal()` rejects calls when `mode != Replay`.
3. **Clip requests use shared pending metadata that can be overwritten** (`High`) — `src/recorder.rs`: `Shared::{pending_game, pending_trim, pending_label}` are single `Mutex<Option<_>>` slots; rapid hotkeys overwrite metadata.
4. **Automatic cleanup may delete active recording files** (`High`) — `src/cleanup.rs`: `collect()` scans all video files in `save_path` without excluding active recordings or exports.
5. **Manual recording stops may trigger automatic restarts** (`Medium`) — `src/recorder.rs`: `on_game_tick()` restarts continuous recording if `auto_record_sessions` is true and a game is still open.
6. **Switching games may not create separate sessions** (`Medium`) — `src/recorder.rs`: `on_game_tick()` only checks `mode != Continuous`, ignoring game transitions while recording.
7. **Recording shutdown may block the daemon** (`Medium`) — `src/recorder.rs` & `src/ipc.rs`: `stop_process()` holds `Mutex<Recorder>` during up to 10s `kill_process()` wait.
8. **Incomplete recordings may appear in the library** (`Medium`) — `src/clip_index.rs`: scans all `.mp4`/`.mkv` files in `save_path`, including active/crashed recordings.
9. **GUI IPC errors may be ignored** (`Medium`) — `src/gui/app.rs`: `spawn_ipc_worker` discards `send_ipc_command(cmd)` results.
10. **Recording privacy behavior may differ between capture modes** (`Low`) — `src/recorder.rs`: `start_recording()` omits `start_card()`, unlike `start_replay()`.
11. **Long-running sessions may lose older markers** (`Medium`) — `src/recorder.rs`: `push_marks()` prunes markers older than 7200s (2 hours).
12. **Clip success notifications may be emitted before files are actually saved** (`Medium`) — `src/recorder.rs`: `save_with_signal()` plays the save sound immediately on signal send before GSR writes the file.

## Milestone Plan
- **Milestone 2 — Unified Capture Engine**: Single `gpu-screen-recorder` process using `-r`, `-o`, `-ro`, `-ipc` (`start-replay-recording`, `stop-replay-recording`, `save-replay`). Independent lifecycles (`CaptureLifecycle`, `SessionLifecycle`, `ReplayLifecycle`), mock backend + real GSR integration tests.
- **Milestone 3 — Reliable Clip Requests**: `ClipRequest` objects with unique IDs, serialized IPC correlation, distinct queued/saving/saved/failed states, sound & notification only on confirmed save.
- **Milestone 4 — Game Session Manager**: `GameSession` abstraction, session persistence (`sessions.json` / `.fclip-sessions`), automatic session creation/finalization, game switching, manual-stop suppression, monotonic marker correlation, active file protection, crash recovery.
- **Milestone 5 — Media Library and Storage**: Separate Games, Sessions, Clips, Markers, Drafts, Export jobs; active/incomplete exclusion; incremental indexing; separate session vs clip retention policies in `cleanup.rs`.
- **Milestone 6 — UI/UX Audit & Design System**: Visual audit, consistent egui design tokens, compact gaming-first hierarchy.
- **Milestone 7 — Dashboard Redesign**: Gaming-oriented dashboard showing detected game, session status/duration, instant replay readiness, hotkey, audio status, recent clips & sessions, actionable error states.
- **Milestone 8 — Library Redesign**: Home / Clips / Sessions / Favorites / Settings navigation, grouping by game/date, search, sort, multi-select, bulk actions, session view with markers & associated clips.
- **Milestone 9 — Editor 2.0**: Non-scrolling workspace (Top Bar, Center Preview + Collapsible Inspector, Bottom Resizable Timeline), zoomable/scrollable timeline, cursor-centered zoom, snapping, audio waveform, marker navigation + "clip before marker", undo/redo, persistent editing drafts, keyboard shortcuts.
- **Milestone 10 — Export Pipeline**: Quick Save vs Advanced Export, stream copy vs re-encode clarity, progress, cancellation, unique filenames, temp cleanup, auto-registration.
- **Milestone 11 — Notifications & In-Game Experience**: Distinct non-focus-stealing notifications, configurable sounds/visibility.
- **Milestone 12 — Performance & Reliability**: Profiling, async thumbnails/waveforms, NVIDIA Pascal / Wayland compatibility.
- **Milestone 13 — Comprehensive Testing & Final Review**: Full unit/integration/real GSR tests, `cargo fmt --check`, `cargo clippy`, `cargo test`, release build, `docs/OVERHAUL_REPORT.md`.
