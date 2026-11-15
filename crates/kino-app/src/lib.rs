//! L'application Kino : fenêtre egui sur la carte graphique de `kino-render`,
//! projet tenu par `kino-session`.

pub mod app;
pub mod i18n;
pub mod icons;
pub mod library;
pub mod library_ui;
pub mod log;
pub mod theme;
pub mod viewer;
pub mod viewer_ui;

pub use app::KinoApp;
