use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use eframe::egui;
use lyrics_core::chat::DEFAULT_REGIE_DISPLAY_NAME;
use lyrics_core::library::library_display_name;
use lyrics_core::plugin::DisplayTarget;
use lyrics_core::pptx::PptxFirstSlideMode;
use lyrics_server::ServerConfig;
use serde::{Deserialize, Serialize};

const ORGANIZATION: &str = "";
const APPLICATION: &str = "PerformCraft";
const SETTINGS_FILE: &str = "settings.json";
const USERS_FILE: &str = "users.json";
const MAX_RECENT_LIBRARIES: usize = 12;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct RecentLibraryEntry {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) last_opened: String,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UiFontSize {
    Small,
    #[default]
    Normal,
    Large,
    Larger,
}

impl UiFontSize {
    pub(crate) const ALL: [Self; 4] = [Self::Small, Self::Normal, Self::Large, Self::Larger];

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Self::Small => "settings-theming-font-size-small",
            Self::Normal => "settings-theming-font-size-normal",
            Self::Large => "settings-theming-font-size-large",
            Self::Larger => "settings-theming-font-size-larger",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum DisplayLayoutMode {
    #[default]
    FullPage,
    MultiLine,
}

impl DisplayLayoutMode {
    pub(crate) const ALL: [Self; 2] = [Self::FullPage, Self::MultiLine];

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Self::FullPage => "settings-display-layout-full-page",
            Self::MultiLine => "settings-display-layout-multi-line",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum DisplayScreenRole {
    Control,
    Beamer,
    Musician,
    Teleprompter,
    Stream,
    Audience,
}

impl DisplayScreenRole {
    pub(crate) const ADDABLE: [Self; 4] = [
        Self::Musician,
        Self::Teleprompter,
        Self::Stream,
        Self::Audience,
    ];

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Self::Control => "settings-display-role-control",
            Self::Beamer => "settings-display-role-beamer",
            Self::Musician => "settings-display-role-musician",
            Self::Teleprompter => "settings-display-role-teleprompter",
            Self::Stream => "settings-display-role-stream",
            Self::Audience => "settings-display-role-audience",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct PresentationStyle {
    pub(crate) dark_mode: bool,
    pub(crate) background: [u8; 3],
    pub(crate) lyrics_color: [u8; 3],
    pub(crate) chord_color: [u8; 3],
    pub(crate) highlight_color: [u8; 3],
    pub(crate) lyrics_font_size: f32,
    pub(crate) chord_font_size: f32,
    pub(crate) text_outline_enabled: bool,
    pub(crate) text_outline_color: [u8; 3],
    pub(crate) text_outline_width: f32,
    pub(crate) layout_mode: DisplayLayoutMode,
    /// Maximum lyric lines per slide (`0` = unlimited / full section).
    pub(crate) max_lines_per_slide: usize,
    /// Ordered ISO language codes to interleave per slide (empty = active song language only).
    pub(crate) display_languages: Vec<String>,
}

impl Default for PresentationStyle {
    fn default() -> Self {
        Self::dark_default()
    }
}

impl PresentationStyle {
    pub(crate) fn light_default() -> Self {
        Self {
            dark_mode: false,
            background: [253, 253, 254],
            lyrics_color: [32, 41, 55],
            chord_color: [38, 103, 177],
            highlight_color: [46, 189, 255],
            lyrics_font_size: 16.0,
            chord_font_size: 13.5,
            text_outline_enabled: false,
            text_outline_color: [255, 255, 255],
            text_outline_width: 2.0,
            layout_mode: DisplayLayoutMode::FullPage,
            max_lines_per_slide: 0,
            display_languages: Vec::new(),
        }
    }

    pub(crate) fn dark_default() -> Self {
        Self {
            dark_mode: true,
            background: [24, 28, 36],
            lyrics_color: [236, 240, 245],
            chord_color: [100, 163, 231],
            highlight_color: [46, 189, 255],
            lyrics_font_size: 16.0,
            chord_font_size: 13.5,
            text_outline_enabled: false,
            text_outline_color: [0, 0, 0],
            text_outline_width: 2.0,
            layout_mode: DisplayLayoutMode::FullPage,
            max_lines_per_slide: 0,
            display_languages: Vec::new(),
        }
    }

    pub(crate) fn for_dark_mode(dark_mode: bool) -> Self {
        if dark_mode {
            Self::dark_default()
        } else {
            Self::light_default()
        }
    }

    pub(crate) fn for_role(role: DisplayScreenRole, app_dark_mode: bool) -> Self {
        match role {
            DisplayScreenRole::Control => Self::for_dark_mode(app_dark_mode),
            DisplayScreenRole::Musician => Self {
                lyrics_font_size: 16.0,
                chord_font_size: 14.0,
                layout_mode: DisplayLayoutMode::FullPage,
                max_lines_per_slide: 0,
                ..Self::for_dark_mode(app_dark_mode)
            },
            DisplayScreenRole::Teleprompter => Self {
                lyrics_font_size: 32.0,
                chord_font_size: 22.0,
                layout_mode: DisplayLayoutMode::MultiLine,
                max_lines_per_slide: 4,
                ..Self::dark_default()
            },
            DisplayScreenRole::Stream => Self {
                lyrics_font_size: 28.0,
                chord_font_size: 20.0,
                layout_mode: DisplayLayoutMode::MultiLine,
                max_lines_per_slide: 4,
                ..Self::dark_default()
            },
            DisplayScreenRole::Audience | DisplayScreenRole::Beamer => Self {
                lyrics_font_size: 36.0,
                chord_font_size: 22.0,
                layout_mode: DisplayLayoutMode::MultiLine,
                max_lines_per_slide: 4,
                ..Self::dark_default()
            },
        }
    }

    pub(crate) fn apply_dark_mode_preset(&mut self, dark_mode: bool) {
        let preset = Self::for_dark_mode(dark_mode);
        self.dark_mode = dark_mode;
        self.background = preset.background;
        self.lyrics_color = preset.lyrics_color;
        self.chord_color = preset.chord_color;
        self.highlight_color = preset.highlight_color;
        self.text_outline_color = preset.text_outline_color;
    }

    pub(crate) fn color32(rgb: [u8; 3]) -> egui::Color32 {
        egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct DisplayScreenConfig {
    pub(crate) id: usize,
    pub(crate) role: DisplayScreenRole,
    pub(crate) name: String,
    pub(crate) removable: bool,
    #[serde(default)]
    pub(crate) inherit_default_style: bool,
    #[serde(default)]
    pub(crate) style: PresentationStyle,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AppSettings {
    pub(crate) last_library_path: Option<PathBuf>,
    pub(crate) recent_libraries: Vec<RecentLibraryEntry>,
    pub(crate) show_start_screen_on_launch: bool,
    pub(crate) last_song_path: Option<PathBuf>,
    pub(crate) dark_mode: bool,
    pub(crate) language: Option<String>,
    pub(crate) favorite_languages: Vec<String>,
    pub(crate) app_accent: Option<[u8; 3]>,
    pub(crate) ui_font_family: Option<String>,
    pub(crate) ui_font_size: UiFontSize,
    pub(crate) presentation_style: PresentationStyle,
    pub(crate) presentation_style_customized: bool,
    pub(crate) display_screens: Vec<DisplayScreenConfig>,
    pub(crate) server_config: ServerConfig,
    pub(crate) regie_display_name: String,
    pub(crate) plugin_states: HashMap<String, bool>,
    pub(crate) plugin_routing: HashMap<String, Vec<DisplayTarget>>,
    pub(crate) pptx_first_slide_mode: PptxFirstSlideMode,
    pub(crate) last_session_id: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            last_library_path: None,
            recent_libraries: Vec::new(),
            show_start_screen_on_launch: true,
            last_song_path: None,
            dark_mode: true,
            language: None,
            favorite_languages: Vec::new(),
            app_accent: None,
            ui_font_family: None,
            ui_font_size: UiFontSize::Normal,
            presentation_style: PresentationStyle::dark_default(),
            presentation_style_customized: false,
            display_screens: Vec::new(),
            server_config: ServerConfig::default(),
            regie_display_name: DEFAULT_REGIE_DISPLAY_NAME.to_owned(),
            plugin_states: HashMap::new(),
            plugin_routing: HashMap::new(),
            pptx_first_slide_mode: PptxFirstSlideMode::Ask,
            last_session_id: None,
        }
    }
}

impl AppSettings {
    pub(crate) fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };

        let mut settings = fs::read_to_string(path)
            .ok()
            .and_then(|json| serde_json::from_str::<Self>(&json).ok())
            .unwrap_or_default();
        if !settings.presentation_style_customized {
            settings.presentation_style = PresentationStyle::for_dark_mode(settings.dark_mode);
        }
        if settings.recent_libraries.is_empty() {
            if let Some(last_path) = settings.last_library_path.clone() {
                let name = library_display_name(&last_path);
                settings.recent_libraries.push(RecentLibraryEntry {
                    path: last_path,
                    name,
                    last_opened: String::new(),
                });
            }
        }
        settings
    }

    pub(crate) fn record_recent_library(
        &mut self,
        path: PathBuf,
        name: String,
        timestamp: String,
    ) {
        self.recent_libraries.retain(|entry| entry.path != path);
        self.recent_libraries.insert(
            0,
            RecentLibraryEntry {
                path,
                name,
                last_opened: timestamp,
            },
        );
        self.recent_libraries.truncate(MAX_RECENT_LIBRARIES);
    }

    pub(crate) fn remove_recent_library(&mut self, path: &Path) {
        self.recent_libraries.retain(|entry| entry.path != path);
    }

    pub(crate) fn save(&self) -> Result<(), SettingsError> {
        let path = settings_path().ok_or(SettingsError::ConfigDirUnavailable)?;
        let config_dir = path.parent().ok_or(SettingsError::ConfigDirUnavailable)?;
        fs::create_dir_all(config_dir)?;

        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }
}

fn settings_path() -> Option<PathBuf> {
    ProjectDirs::from(ORGANIZATION, "", APPLICATION)
        .map(|dirs| dirs.config_dir().join(SETTINGS_FILE))
}

pub(crate) fn users_store_path() -> Option<PathBuf> {
    ProjectDirs::from(ORGANIZATION, "", APPLICATION)
        .map(|dirs| dirs.config_dir().join(USERS_FILE))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SettingsError {
    #[error("could not determine the application config directory")]
    ConfigDirUnavailable,
    #[error("could not access the application config directory")]
    Io(#[from] io::Error),
    #[error("could not serialize application settings")]
    Serialize(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn settings_serialize_deserialize_roundtrip() {
        let settings = AppSettings {
            last_library_path: Some(Path::new("/music/library").to_owned()),
            recent_libraries: vec![RecentLibraryEntry {
                path: Path::new("/music/library").to_owned(),
                name: "Church Library".to_owned(),
                last_opened: "2026-12-26T17:00:00Z".to_owned(),
            }],
            show_start_screen_on_launch: true,
            last_song_path: Some(Path::new("/music/library/songs/grace.json").to_owned()),
            dark_mode: false,
            language: Some("de".to_owned()),
            favorite_languages: vec!["de".to_owned(), "en".to_owned()],
            app_accent: Some([20, 140, 90]),
            ui_font_family: Some("Inter".to_owned()),
            ui_font_size: UiFontSize::Large,
            presentation_style: PresentationStyle::light_default(),
            presentation_style_customized: true,
            display_screens: vec![DisplayScreenConfig {
                id: 2,
                role: DisplayScreenRole::Stream,
                name: "Stream 1".to_owned(),
                removable: true,
                inherit_default_style: false,
                style: PresentationStyle {
                    max_lines_per_slide: 3,
                    display_languages: vec!["de".to_owned(), "en".to_owned(), "fr".to_owned()],
                    ..PresentationStyle::for_role(DisplayScreenRole::Stream, false)
                },
            }],
            server_config: ServerConfig {
                bind_host: "::1".to_owned(),
                port: 9090,
                public_host: Some("regie.local".to_owned()),
                require_audience_pin: true,
                require_projector_pin: true,
                audience_max_slots: Some(80),
                show_cookie_notice: true,
                cookie_notice_text: Some("Custom cookie notice".to_owned()),
            },
            regie_display_name: "Ton-Horst".to_owned(),
            plugin_states: HashMap::from([(
                "builtin.import.songbookpro".to_owned(),
                true,
            )]),
            plugin_routing: HashMap::from([(
                "builtin.addon.infobox".to_owned(),
                vec![DisplayTarget::Beamer, DisplayTarget::Stream],
            )]),
            pptx_first_slide_mode: PptxFirstSlideMode::UseAsTitle,
            last_session_id: Some("session-sunday".to_owned()),
        };

        let json = serde_json::to_string(&settings).expect("settings should serialize");
        let decoded: AppSettings =
            serde_json::from_str(&json).expect("settings should deserialize");

        assert_eq!(decoded.last_library_path, settings.last_library_path);
        assert_eq!(decoded.recent_libraries, settings.recent_libraries);
        assert!(decoded.show_start_screen_on_launch);
        assert_eq!(decoded.last_song_path, settings.last_song_path);
        assert_eq!(decoded.dark_mode, settings.dark_mode);
        assert_eq!(decoded.language, settings.language);
        assert_eq!(decoded.favorite_languages, ["de", "en"]);
        assert_eq!(decoded.app_accent, settings.app_accent);
        assert_eq!(decoded.ui_font_family.as_deref(), Some("Inter"));
        assert_eq!(decoded.ui_font_size, UiFontSize::Large);
        assert_eq!(decoded.display_screens.len(), 1);
        assert_eq!(
            decoded.display_screens[0].style.layout_mode,
            DisplayLayoutMode::MultiLine
        );
        assert_eq!(decoded.display_screens[0].style.max_lines_per_slide, 3);
        assert_eq!(
            decoded.display_screens[0].style.display_languages,
            ["de", "en", "fr"]
        );
        assert!(decoded.display_screens[0].style.dark_mode);
        assert_eq!(decoded.server_config, settings.server_config);
        assert_eq!(decoded.regie_display_name, "Ton-Horst");
        assert_eq!(decoded.plugin_states, settings.plugin_states);
        assert_eq!(decoded.plugin_routing, settings.plugin_routing);
    }

    #[test]
    fn missing_optional_fields_use_defaults() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"dark_mode": false}"#).expect("settings should deserialize");

        assert_eq!(settings.last_library_path, None);
        assert!(settings.recent_libraries.is_empty());
        assert!(settings.show_start_screen_on_launch);
        assert_eq!(settings.last_song_path, None);
        assert!(!settings.dark_mode);
        assert!(settings.display_screens.is_empty());
    }

    #[test]
    fn record_recent_library_deduplicates_and_moves_to_front() {
        let mut settings = AppSettings::default();
        settings.record_recent_library(
            PathBuf::from("/a"),
            "Lib A".to_owned(),
            "2026-12-25T10:00:00Z".to_owned(),
        );
        settings.record_recent_library(
            PathBuf::from("/b"),
            "Lib B".to_owned(),
            "2026-12-26T10:00:00Z".to_owned(),
        );
        settings.record_recent_library(
            PathBuf::from("/a"),
            "Lib A Renamed".to_owned(),
            "2026-12-26T17:00:00Z".to_owned(),
        );

        assert_eq!(settings.recent_libraries.len(), 2);
        assert_eq!(settings.recent_libraries[0].path, PathBuf::from("/a"));
        assert_eq!(settings.recent_libraries[0].name, "Lib A Renamed");
        assert_eq!(settings.recent_libraries[1].path, PathBuf::from("/b"));
    }
}
