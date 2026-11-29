use eframe::egui::CornerRadius;

pub struct M3Shapes;

impl M3Shapes {
    pub const SMALL: CornerRadius = CornerRadius::same(4);
    pub const MEDIUM: CornerRadius = CornerRadius::same(6);
    pub const LARGE: CornerRadius = CornerRadius::same(8);
    pub const EXTRA_LARGE: CornerRadius = CornerRadius::same(10);
    pub const FULL: CornerRadius = CornerRadius::same(5);
}
