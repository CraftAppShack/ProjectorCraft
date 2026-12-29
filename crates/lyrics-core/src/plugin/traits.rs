use serde_json::Value;

use crate::model::Song;

use super::types::{
    AddonPayload, ContentDescriptor, DataSourceResult, PluginError, PluginManifest,
    TransitionSpec, TriggerEvent,
};

/// Base trait implemented by every ProjectorCraft plugin.
pub trait Plugin: Send + Sync {
    fn manifest(&self) -> &PluginManifest;
}

/// Converts foreign song formats into ProjectorCraft's canonical `Song` model.
pub trait ImportPlugin: Plugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError>;
}

/// Serializes ProjectorCraft `Song` models into an external file format.
pub trait ExportPlugin: Plugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError>;
}

/// Produces JSON-serializable overlay/addon payloads (clock, timer, infobox, marquee, QR code).
pub trait DisplayAddonPlugin: Plugin {
    fn render_payload(&self, config_json: &Value) -> Result<AddonPayload, PluginError>;
}

/// Validates and describes non-song show elements (video, audio, image, rich text).
pub trait ContentPlugin: Plugin {
    fn validate_item(&self, config_json: &Value) -> Result<ContentDescriptor, PluginError>;
}

/// Queries searchable external datasets (e.g. offline Bible translations or song catalogs).
pub trait DataSourcePlugin: Plugin {
    fn search(&self, query: &str) -> Result<Vec<DataSourceResult>, PluginError>;
}

/// Reacts to live control events for external hardware/software integrations (MIDI, OSC, Webhooks, OBS).
pub trait TriggerPlugin: Plugin {
    fn on_event(&self, event: &TriggerEvent, config_json: &Value) -> Result<(), PluginError>;
}

/// Transforms ChordPro lyrics or sections inside the editor (e.g. dummy syllables, chord simplifier).
pub trait EditorPlugin: Plugin {
    fn transform(&self, input: &str, config_json: &Value) -> Result<String, PluginError>;
}

/// Supplies a declarative transition specification usable by both native and web displays.
pub trait TransitionPlugin: Plugin {
    fn describe(&self, config_json: &Value) -> Result<TransitionSpec, PluginError>;
}
