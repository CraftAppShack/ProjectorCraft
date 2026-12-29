use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::model::CURRENT_SCHEMA_VERSION;
use crate::sbom::SbomComponent;

fn default_plugin_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

/// Unique stable identifier for a plugin, e.g. `"builtin.import.songbookpro"`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(transparent)]
pub struct PluginId(pub String);

impl PluginId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for PluginId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for PluginId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl AsRef<str> for PluginId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Logical display surface that plugins and live addons can target.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum DisplayTarget {
    Regie,
    Beamer,
    Stream,
    Musician,
    Audience,
    Teleprompter,
}

impl DisplayTarget {
    pub const ALL: [Self; 6] = [
        Self::Regie,
        Self::Beamer,
        Self::Stream,
        Self::Musician,
        Self::Audience,
        Self::Teleprompter,
    ];

    /// Output display surfaces configurable as default routing targets in Settings.
    pub const OUTPUT_TARGETS: [Self; 5] = [
        Self::Beamer,
        Self::Stream,
        Self::Musician,
        Self::Audience,
        Self::Teleprompter,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Regie => "plugin-target-regie",
            Self::Beamer => "plugin-target-beamer",
            Self::Stream => "plugin-target-stream",
            Self::Musician => "plugin-target-musician",
            Self::Audience => "plugin-target-audience",
            Self::Teleprompter => "plugin-target-teleprompter",
        }
    }
}

/// Functional category of a plugin. Theming is intentionally a native core feature, not a plugin kind.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    Import,
    Export,
    DisplayAddon,
    Content,
    DataSource,
    Trigger,
    Editor,
    Transition,
}

impl PluginKind {
    pub const ALL: [Self; 8] = [
        Self::Import,
        Self::Export,
        Self::DisplayAddon,
        Self::Content,
        Self::DataSource,
        Self::Trigger,
        Self::Editor,
        Self::Transition,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Import => "plugin-kind-import",
            Self::Export => "plugin-kind-export",
            Self::DisplayAddon => "plugin-kind-display-addon",
            Self::Content => "plugin-kind-content",
            Self::DataSource => "plugin-kind-data-source",
            Self::Trigger => "plugin-kind-trigger",
            Self::Editor => "plugin-kind-editor",
            Self::Transition => "plugin-kind-transition",
        }
    }
}

/// Declarative plugin manifest designed to work identically for Rust built-ins,
/// external CLI/subprocess plugins (JSON via stdin/stdout), and future WASM modules.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    #[serde(default = "default_plugin_schema_version")]
    pub schema_version: u32,
    pub id: PluginId,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub kind: PluginKind,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default)]
    pub default_targets: Vec<DisplayTarget>,
    #[serde(default)]
    pub supported_targets: Vec<DisplayTarget>,
    #[serde(default)]
    pub file_extensions: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
    /// Optional SBOM entries declared by third-party plugins for transparent license attribution.
    #[serde(default)]
    pub sbom: Vec<SbomComponent>,
}

#[derive(Debug, Error)]
pub enum PluginError {
    #[error("invalid plugin configuration: {0}")]
    InvalidConfig(String),
    #[error("plugin execution failed: {0}")]
    ExecutionFailed(String),
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
    #[error("plugin feature not implemented yet: {0}")]
    NotImplemented(String),
    #[error("plugin not found: {0}")]
    NotFound(String),
}

/// JSON-serializable payload produced by a `DisplayAddonPlugin` and consumed by both
/// the native Beamer renderer and browser clients over WebSockets.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AddonPayload {
    #[serde(default = "default_plugin_schema_version")]
    pub schema_version: u32,
    pub addon_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default)]
    pub data: Value,
}

/// Active display addon bound to a set of target display surfaces.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RoutedAddon {
    pub plugin_id: PluginId,
    pub payload: AddonPayload,
    #[serde(default)]
    pub targets: Vec<DisplayTarget>,
}

/// Validated non-song show item produced by a `ContentPlugin` (e.g. Video, Audio, Image, RichText).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ContentDescriptor {
    #[serde(default = "default_plugin_schema_version")]
    pub schema_version: u32,
    pub plugin_id: PluginId,
    pub content_type: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    #[serde(default)]
    pub metadata: Value,
    #[serde(default)]
    pub targets: Vec<DisplayTarget>,
}

/// Search match returned by a `DataSourcePlugin` (e.g. Bible verse or external song catalog).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DataSourceResult {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default)]
    pub metadata: Value,
}

/// Live lifecycle events broadcast to `TriggerPlugin` implementations (MIDI, OSC, Webhooks, OBS).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TriggerEvent {
    SongStarted {
        song_id: Option<String>,
        title: String,
    },
    SectionChanged {
        song_id: Option<String>,
        section_index: usize,
    },
    BlackoutToggled {
        enabled: bool,
    },
    AddonActivated {
        plugin_id: PluginId,
        targets: Vec<DisplayTarget>,
    },
}

/// Declarative transition effect kind shared between native `egui` rendering and browser CSS transitions.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TransitionEffect {
    Cut,
    Fade,
    SlideLeft,
    SlideUp,
    Dissolve,
}

/// Purely declarative transition specification evaluated independently by native and web displays.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransitionSpec {
    #[serde(default = "default_plugin_schema_version")]
    pub schema_version: u32,
    pub effect: TransitionEffect,
    pub duration_ms: u32,
    pub easing: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub css_hint: Option<String>,
}
