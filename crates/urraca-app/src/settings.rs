//! Appearance settings, kept in `settings.json` next to the library.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorScheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub color_scheme: ColorScheme,
    pub glass: bool,
    pub light_theme: String,
    pub dark_theme: String,
    pub sidebar_visible: bool,
    /// Sidebar sections that show only their title.
    pub collapsed: BTreeSet<String>,
    /// Width of a card in the grid.
    pub card_width: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::System,
            glass: true,
            light_theme: "paper".into(),
            dark_theme: "charcoal".into(),
            sidebar_visible: true,
            collapsed: BTreeSet::new(),
            card_width: 260.0,
        }
    }
}

fn file() -> std::path::PathBuf {
    urraca_core::store::default_root().join("settings.json")
}

impl AppSettings {
    pub fn load() -> Self {
        std::fs::read(file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(file(), b);
        }
    }
}
