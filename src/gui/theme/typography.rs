use eframe::egui::{Color32, RichText};

pub struct M3Typography;

impl M3Typography {
    pub fn headline_large(text: impl Into<String>, color: Color32) -> RichText {
        RichText::new(text).size(24.0).strong().color(color)
    }

    pub fn title_medium(text: impl Into<String>, color: Color32) -> RichText {
        RichText::new(text).size(15.0).strong().color(color)
    }

    pub fn body_medium(text: impl Into<String>, color: Color32) -> RichText {
        RichText::new(text).size(13.0).color(color)
    }
}
