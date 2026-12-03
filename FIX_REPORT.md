# FClip — Regression Fix Report

## 1. Invalid Visual Verification
- **Status**: **Blocked (user playing a game; do not steal focus)**.
- **Action Taken**: Removed `docs/screenshots/` from both git history (`a4b5bf9`) and the local filesystem. No desktop or game screenshots were captured.

## 2. SQLite Lost Updates (`src/session.rs`)
- **Fix**: Removed the destructive `DELETE FROM sessions WHERE id NOT IN (...)` loop from `SessionStore::try_save`. `try_save` now only upserts sessions present in `self.sessions`, preventing stale in-memory snapshots from deleting concurrently added sessions. Deletions go through `SessionStore::delete_session_tx`.

## 3. Timeline Viewport Rendering (`src/gui/views/trimmer/timeline.rs`)
- **Fix**: Updated both the filmstrip tile loop and the `AudioWaveform` rendering loop to use the same `view_start..view_end` viewport range and `x_of(...)` coordinate transformation as the time ruler.

## 4. Verification Results
- `cargo fmt --check`: Passed (0 diffs)
- `cargo clippy --all-targets`: Passed (0 warnings, 0 errors)
- `cargo test --quiet`: **136 passed, 0 failed, 11 ignored** (+ 1 ignored `gsr_live` test)
- `cargo build --release --quiet`: Passed (`target/release/fclip`)
