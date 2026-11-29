use eframe::egui;
use global_hotkey::hotkey::Code;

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
