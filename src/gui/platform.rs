//! Platform-specific GUI helpers and Windows/Linux feature toggles.

/// Returns true when running on Windows.
#[inline]
#[allow(dead_code)]
pub fn is_windows() -> bool {
    cfg!(windows)
}

/// Returns true when running on Linux.
#[inline]
#[allow(dead_code)]
pub fn is_linux() -> bool {
    !cfg!(windows)
}

/// Sync autostart on Windows via HKCU Run registry key.
/// No-op on non-Windows platforms.
pub fn sync_autostart_windows(_enable: bool) {}
