//! L'application Kino : fenêtre egui sur la carte graphique de `kino-render`,
//! projet tenu par `kino-session`.

pub mod actions;
pub mod agent_server;
pub mod ai_ui;
pub mod app;
pub mod audio;
pub mod background_ui;
pub mod connect;
pub mod connect_ui;
pub mod curves;
pub mod effects_ui;
pub mod export_ui;
pub mod generate_ui;
pub mod history_ui;
pub mod i18n;
pub mod icons;
pub mod inspector;
pub mod library;
pub mod library_ui;
pub mod log;
pub mod palette;
pub mod photo_ui;
pub mod playback;
pub mod proxies;
pub mod reframe_ui;
pub mod scenes_ui;
pub mod scopes_ui;
pub mod settings;
pub mod shortcuts_ui;
pub mod silences_ui;
pub mod skills_ui;
pub mod terminal;
pub mod terminal_ui;
pub mod theme;
pub mod timeline;
pub mod timeline_edit;
pub mod timeline_ui;
pub mod track_ui;
pub mod transcript_ui;
pub mod viewer;
pub mod viewer_ui;
pub mod waveform;

pub use app::KinoApp;
