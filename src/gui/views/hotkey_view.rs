use crate::config::Config;
use eframe::egui;
use global_hotkey::hotkey::Code;

/// Reads the user's active KDE global shortcut from `~/.config/kglobalshortcutsrc`
/// (e.g. `save-replay=Ctrl+Shift+X,F10,Save instant replay`), if present.
pub fn effective_portal_shortcut(action: &str) -> Option<String> {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    let path = config_dir.join("kglobalshortcutsrc");
    let content = std::fs::read_to_string(path).ok()?;
    let mut in_fclip = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_fclip = trimmed == "[fclip]" || trimmed == "[services][fclip.desktop]";
            continue;
        }
        if !in_fclip {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == action {
                let active = v.split(',').next().unwrap_or("").trim();
                if !active.is_empty() && active != "none" {
                    return Some(active.replace('+', " + "));
                }
            }
        }
    }
    None
}

/// Returns the effective replay hotkey string, preferring the active portal/KDE
/// shortcut over the fallback config value.
pub fn effective_replay_hotkey(config: &Config) -> String {
    effective_portal_shortcut("save-replay")
        .unwrap_or_else(|| format_hotkey(config.hotkey_replay, config.hotkey_replay_mod))
}

pub fn format_hotkey(code: Code, modifier_bits: u32) -> String {
    if code == Code::Unidentified {
        return "Not set".to_string();
    }
    let mut s = String::new();
    if modifier_bits & (1 << 1) != 0 {
        s.push_str("Ctrl + ");
    }
    if modifier_bits & (1 << 0) != 0 {
        s.push_str("Alt + ");
    }
    if modifier_bits & (1 << 2) != 0 {
        s.push_str("Shift + ");
    }
    if modifier_bits & (1 << 3) != 0 {
        s.push_str(if cfg!(windows) { "Win + " } else { "Super + " });
    }
    let key_name = match code {
        Code::Minus => "-".into(),
        Code::Equal => "=".into(),
        Code::BracketLeft => "[".into(),
        Code::BracketRight => "]".into(),
        Code::Backslash => "\\".into(),
        Code::Semicolon => ";".into(),
        Code::Quote => "'".into(),
        Code::Comma => ",".into(),
        Code::Period => ".".into(),
        Code::Slash => "/".into(),
        Code::Backquote => "`".into(),
        _ => format!("{:?}", code).replace("Key", ""),
    };
    s.push_str(&key_name);
    s
}
