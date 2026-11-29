#![allow(unused_imports)]

pub mod app;
pub mod components;
pub mod file_pick;
pub mod library;
pub mod platform;
pub mod player;
pub mod settings;
pub mod sidebar;
pub mod single_instance;
pub mod state;
pub mod theme;
pub mod views;

pub use app::FclipApp;
pub use state::NavigationTab as ActiveTab;
pub use theme::{MonetPaletteKind, MonetTheme};
pub use views::library_view::ClipMetadata;
pub use views::player_view::PlayerState;
