# FClip Phase 3 — Plan & Phase 2 Audit

## 1. Skills & Methodology
- **Available Builtin Skills**: `agy-customizations`, `antigravity-guide`, `conversations`, `run-workflow`, `swarm_monitor`, `swarm_pane`.
- **Dedicated UI/UX & Rust Skills**: None installed in `~/.gemini/antigravity-cli/skills/` or `.agents/skills/`.
- **Methodology**: Structured manual design audit referencing Medal.tv, SteelSeries GG Moments, DaVinci Resolve, and Linear; systematic root-cause analysis for reliability/lock issues; TDD/regression testing; real FClip daemon+GUI end-to-end verification; and visual verification via `spectacle` screenshots.

## 2. Audit of Phase 2 Requirements
| Requirement | Status | Notes |
| --- | --- | --- |
| Separation of replay capture dispatch from post-processing | Partial | `ClipRequest` queue exists, but `finalize_clip_request` still runs synchronously on the capture worker. |
| Accurate hotkey-to-capture timestamps | Implemented | `ClipRequest` captures `requested_at` at dispatch time. |
| Non-blocking GSR IPC | Partial | IPC calls have timeouts, but shared mutexes can still serialize control ops. |
| Legacy backend metadata race fixes | Partial | `pending_game`, `pending_trim`, `pending_label` still exist in `recorder.rs` for legacy signal-only fallback. |
| Legacy recording shutdown | Implemented | `stop_session_recording` / `finalize_active_session` handle IPC and legacy paths. |
| Active recording path persistence | Implemented | `sessions.db` stores active session state. |
| Orphaned recording recovery | Partial | `recover_orphaned_sessions` exists, needs explicit staging-file recovery & FFprobe classification. |
| Complete Undo/Redo | Implemented | `EditSnapshot` + `EditHistory` in `trimmer/engine.rs`. |
| Complete editing draft persistence | Implemented | Versioned `EditDraft` v2 with atomic `.tmp` -> rename persistence. |
| Cross-process file protection | Partial | `/tmp/fclip-active-locks` uses PID-backed files; needs UID/permission hardening, PID-reuse (`starttime`) check, and collision-safe hashing. |
| Time-based timeline viewport | Partial | Zoom limit raised to `4096.0`, but scaling is still duration-relative rather than pixels-per-second. |
| Real audio waveforms | Missing | `timeline.rs` does not yet extract or render real FFmpeg audio waveforms. |
| Lazy filmstrip generation | Partial | `Filmstrip` extracts frames in background, but not viewport-adaptive. |
| Library virtualization | Partial | `library_view.rs` caches metadata, but large-library rendering can be further optimized. |
| Actual visual GUI verification | Missing | Phase 2 did not capture/inspect real GUI screenshots. |
| Performance measurements | Missing | No CPU/RAM/latency measurements recorded yet. |

## 3. Phase 3 Milestones
1. **Milestone 1 — Reliability & Lock Hardening**: Harden `/tmp/fclip-active-locks` (per-user dir, `0700` permissions, PID+starttime `/proc/<pid>/stat` check, SHA-256/FNV-1a collision-free lock names) and add regression tests.
2. **Milestone 2 — Real FClip End-to-End Test**: Run real `fclip` daemon + `LiveGsrBackend` + `SessionStore` workflow, trigger replay saves, verify session finalization and FFprobe media validity, and measure clipping latency.
3. **Milestone 3 — Design System & Application Shell**: Create `docs/DESIGN_SYSTEM.md`, centralize tokens in `src/gui/theme.rs`, and polish sidebar, headers, and status bar.
4. **Milestone 4 — Home, Library & Settings UX**: Polish Home dashboard (active game, recording/replay status, recent clips/sessions), Library (grid, duration badges, context menus), and Settings (clear categories).
5. **Milestone 5 — Editor, Timeline, Waveforms & Filmstrip**: Implement pixels-per-second time-based timeline, real FFmpeg audio waveform extraction with persistent peak cache, and viewport-aware filmstrip.
6. **Milestone 6 — Visual Verification, Profiling & Final Report**: Capture `docs/screenshots/after_*.png`, profile CPU/RAM/latency, run `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, `cargo build --release`, and `gsr_live`, and write `docs/PHASE3_REPORT.md`.
