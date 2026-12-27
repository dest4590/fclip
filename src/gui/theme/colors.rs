use eframe::egui::Color32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MonetPaletteKind {
    Midnight,
    Charcoal,
}

impl MonetPaletteKind {
    pub const ALL: [MonetPaletteKind; 2] = [Self::Midnight, Self::Charcoal];

    pub fn from_config_name(name: &str) -> Self {
        if name.eq_ignore_ascii_case("Charcoal") {
            Self::Charcoal
        } else {
            Self::Midnight
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Midnight => "Default",
            Self::Charcoal => "Slate Charcoal",
        }
    }

    pub fn swatch_color(&self) -> Color32 {
        match self {
            Self::Midnight => Color32::from_rgb(226, 226, 230),
            Self::Charcoal => Color32::from_rgb(198, 202, 212),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonetTheme {
    pub kind: MonetPaletteKind,

    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,

    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,

    pub tertiary: Color32,
    pub on_tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,

    pub background: Color32,
    pub surface: Color32,
    pub surface_dim: Color32,
    pub surface_bright: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,

    pub on_surface: Color32,
    pub on_surface_variant: Color32,

    pub outline: Color32,
    pub outline_variant: Color32,

    pub error: Color32,
    pub error_container: Color32,
    pub on_error: Color32,
    pub on_error_container: Color32,

    pub success: Color32,
    pub success_container: Color32,
    pub on_success: Color32,
    pub on_success_container: Color32,

    pub warning: Color32,
    pub warning_container: Color32,
}

impl MonetTheme {
    pub fn from_kind(kind: MonetPaletteKind) -> Self {
        match kind {
            MonetPaletteKind::Midnight => Self {
                kind,
                primary: Color32::from_rgb(226, 226, 230),
                on_primary: Color32::from_rgb(24, 24, 26),
                primary_container: Color32::from_rgb(58, 58, 62),
                on_primary_container: Color32::from_rgb(238, 238, 242),

                secondary: Color32::from_rgb(196, 196, 202),
                on_secondary: Color32::from_rgb(28, 28, 30),
                secondary_container: Color32::from_rgb(66, 66, 70),
                on_secondary_container: Color32::from_rgb(226, 226, 230),

                tertiary: Color32::from_rgb(176, 176, 182),
                on_tertiary: Color32::from_rgb(24, 24, 26),
                tertiary_container: Color32::from_rgb(50, 50, 54),
                on_tertiary_container: Color32::from_rgb(218, 218, 222),

                background: Color32::from_rgb(14, 14, 15),
                surface: Color32::from_rgb(14, 14, 15),
                surface_dim: Color32::from_rgb(10, 10, 11),
                surface_bright: Color32::from_rgb(54, 54, 56),
                surface_container_lowest: Color32::from_rgb(10, 10, 10),
                surface_container_low: Color32::from_rgb(19, 19, 20),
                surface_container: Color32::from_rgb(28, 28, 30),
                surface_container_high: Color32::from_rgb(38, 38, 40),
                surface_container_highest: Color32::from_rgb(48, 48, 50),

                on_surface: Color32::from_rgb(242, 240, 247),
                on_surface_variant: Color32::from_rgb(190, 190, 196),

                outline: Color32::from_rgb(140, 140, 146),
                outline_variant: Color32::from_rgb(66, 66, 72),

                error: Color32::from_rgb(255, 180, 171),
                error_container: Color32::from_rgb(147, 0, 10),
                on_error: Color32::from_rgb(105, 0, 5),
                on_error_container: Color32::from_rgb(255, 218, 214),

                success: Color32::from_rgb(130, 217, 156),
                success_container: Color32::from_rgb(0, 83, 34),
                on_success: Color32::from_rgb(0, 57, 20),
                on_success_container: Color32::from_rgb(159, 246, 183),

                warning: Color32::from_rgb(255, 186, 40),
                warning_container: Color32::from_rgb(88, 63, 0),
            },

            MonetPaletteKind::Charcoal => Self {
                kind,
                primary: Color32::from_rgb(208, 212, 222),
                on_primary: Color32::from_rgb(42, 47, 56),
                primary_container: Color32::from_rgb(64, 70, 81),
                on_primary_container: Color32::from_rgb(230, 234, 244),

                secondary: Color32::from_rgb(194, 198, 208),
                on_secondary: Color32::from_rgb(44, 47, 54),
                secondary_container: Color32::from_rgb(66, 70, 78),
                on_secondary_container: Color32::from_rgb(222, 226, 236),

                tertiary: Color32::from_rgb(208, 194, 208),
                on_tertiary: Color32::from_rgb(54, 44, 54),
                tertiary_container: Color32::from_rgb(78, 66, 78),
                on_tertiary_container: Color32::from_rgb(236, 222, 236),

                background: Color32::from_rgb(18, 18, 20),
                surface: Color32::from_rgb(18, 18, 20),
                surface_dim: Color32::from_rgb(14, 14, 16),
                surface_bright: Color32::from_rgb(56, 56, 60),
                surface_container_lowest: Color32::from_rgb(12, 12, 14),
                surface_container_low: Color32::from_rgb(26, 26, 28),
                surface_container: Color32::from_rgb(30, 30, 33),
                surface_container_high: Color32::from_rgb(40, 40, 44),
                surface_container_highest: Color32::from_rgb(52, 52, 56),

                on_surface: Color32::from_rgb(226, 226, 230),
                on_surface_variant: Color32::from_rgb(196, 196, 202),

                outline: Color32::from_rgb(142, 142, 148),
                outline_variant: Color32::from_rgb(68, 68, 74),

                error: Color32::from_rgb(255, 180, 171),
                error_container: Color32::from_rgb(147, 0, 10),
                on_error: Color32::from_rgb(105, 0, 5),
                on_error_container: Color32::from_rgb(255, 218, 214),

                success: Color32::from_rgb(130, 217, 156),
                success_container: Color32::from_rgb(0, 83, 34),
                on_success: Color32::from_rgb(0, 57, 20),
                on_success_container: Color32::from_rgb(159, 246, 183),

                warning: Color32::from_rgb(255, 186, 40),
                warning_container: Color32::from_rgb(88, 63, 0),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast ratio between two colors.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
        x.max(y) / x.min(y)
    }

    #[test]
    fn new_installs_start_on_midnight() {
        assert_eq!(MonetPaletteKind::ALL[0], MonetPaletteKind::Midnight);
        assert_eq!(
            MonetPaletteKind::from_config_name(&crate::config::Config::default().theme_palette),
            MonetPaletteKind::Midnight
        );
        assert_eq!(
            MonetPaletteKind::from_config_name("charcoal"),
            MonetPaletteKind::Charcoal
        );
        assert_eq!(
            MonetPaletteKind::from_config_name("gone"),
            MonetPaletteKind::Midnight
        );
    }

    #[test]
    fn palettes_fill_the_picker_grid() {
        assert_eq!(MonetPaletteKind::ALL.len(), 2);
        let names: std::collections::HashSet<_> = MonetPaletteKind::ALL
            .iter()
            .map(|k| k.display_name())
            .collect();
        assert_eq!(names.len(), MonetPaletteKind::ALL.len());
    }

    #[test]
    fn every_palette_is_readable_and_layered() {
        for kind in MonetPaletteKind::ALL {
            let t = MonetTheme::from_kind(kind);
            assert_eq!(t.kind, kind);
            for (fg, bg, what) in [
                (t.on_surface, t.surface_container, "text"),
                (
                    t.on_surface_variant,
                    t.surface_container_high,
                    "secondary text",
                ),
                (t.on_primary, t.primary, "text on accent"),
                (t.on_primary_container, t.primary_container, "text on tonal"),
            ] {
                assert!(
                    contrast(fg, bg) >= 4.5,
                    "{:?}: {} contrast {:.1}",
                    kind,
                    what,
                    contrast(fg, bg)
                );
            }
            let layers = [
                t.surface_container_lowest,
                t.surface_container_low,
                t.surface_container,
                t.surface_container_high,
                t.surface_container_highest,
            ];
            for pair in layers.windows(2) {
                assert!(
                    contrast(pair[0], t.on_surface) > contrast(pair[1], t.on_surface),
                    "{:?}: surfaces don't step up",
                    kind
                );
            }
        }
    }
}
