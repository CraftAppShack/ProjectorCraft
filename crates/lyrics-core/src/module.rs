use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::model::{CURRENT_SCHEMA_VERSION, sanitize_slug};
use crate::plugin::{
    AddonPayload, BUILTIN_ADDON_CLOCK_ID, BUILTIN_ADDON_INFOBOX_ID, ContentDescriptor,
    DisplayTarget, PluginId, PluginKind, RoutedAddon,
};

pub const MODULE_DATA_TYPE: &str = "module";

fn default_module_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_module_data_type() -> String {
    MODULE_DATA_TYPE.to_owned()
}

fn default_text_color() -> String {
    "#FFFFFF".to_owned()
}

fn default_background_color() -> String {
    "#1E293B".to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ModuleStyle {
    #[serde(default = "default_text_color")]
    pub text_color: String,
    #[serde(default = "default_background_color")]
    pub background_color: String,
    #[serde(default)]
    pub marquee: bool,
    #[serde(default)]
    pub positions: HashMap<DisplayTarget, String>,
}

impl Default for ModuleStyle {
    fn default() -> Self {
        Self {
            text_color: default_text_color(),
            background_color: default_background_color(),
            marquee: false,
            positions: HashMap::new(),
        }
    }
}

/// Reusable, pre-configured DisplayAddon or Content module preset stored in `<library>/modules/`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ModulePreset {
    #[serde(default = "default_module_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_module_data_type")]
    pub data_type: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    pub name: String,
    pub plugin_id: PluginId,
    pub kind: PluginKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_text: Option<String>,
    #[serde(default)]
    pub allow_live_text_override: bool,
    #[serde(default)]
    pub style: ModuleStyle,
    #[serde(default)]
    pub targets: Vec<DisplayTarget>,
    #[serde(default)]
    pub config_json: Value,
}

impl ModulePreset {
    pub fn new(name: impl Into<String>, plugin_id: impl Into<PluginId>, kind: PluginKind) -> Self {
        let name = name.into();
        let slug = sanitize_slug(&name);
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data_type: default_module_data_type(),
            id: Uuid::new_v4().to_string(),
            slug: Some(slug),
            name,
            plugin_id: plugin_id.into(),
            kind,
            default_text: None,
            allow_live_text_override: false,
            style: ModuleStyle::default(),
            targets: vec![DisplayTarget::Beamer, DisplayTarget::Audience],
            config_json: json!({}),
        }
    }

    pub fn effective_slug(&self) -> String {
        let raw = self
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|slug| !slug.is_empty())
            .unwrap_or(&self.name);
        sanitize_slug(raw)
    }

    pub fn file_name(&self) -> String {
        let slug = self.effective_slug();
        let short_id = self
            .id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect::<String>();
        let suffix = if short_id.is_empty() {
            "mod".to_owned()
        } else {
            short_id
        };
        format!("{slug}-{suffix}.json")
    }

    pub fn duplicated(&self, copy_suffix: &str) -> Self {
        let mut copy = self.clone();
        copy.id = Uuid::new_v4().to_string();
        copy.name = format!("{} ({copy_suffix})", self.name.trim());
        copy.slug = Some(sanitize_slug(&copy.name));
        copy
    }

    /// Converts a DisplayAddon preset (plus optional live text override) into a `RoutedAddon`.
    pub fn to_routed_addon(&self, live_text_override: Option<&str>) -> RoutedAddon {
        let effective_text = if self.allow_live_text_override {
            live_text_override
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .or_else(|| self.default_text.clone())
        } else {
            self.default_text.clone()
        };

        let addon_type = if self.config_json.get("mode").and_then(Value::as_str) == Some("countdown")
        {
            "countdown".to_owned()
        } else if self.plugin_id.as_str() == BUILTIN_ADDON_CLOCK_ID {
            "clock".to_owned()
        } else {
            "infobox".to_owned()
        };

        RoutedAddon {
            plugin_id: self.plugin_id.clone(),
            payload: AddonPayload {
                schema_version: CURRENT_SCHEMA_VERSION,
                addon_type,
                title: Some(self.name.clone()),
                text: effective_text,
                data: json!({
                    "module_id": self.id,
                    "style": self.style,
                    "config": self.config_json,
                }),
            },
            targets: self.targets.clone(),
        }
    }

    /// Converts a Content preset into a `ContentDescriptor` routed to its configured display targets.
    pub fn to_content_descriptor(&self) -> ContentDescriptor {
        let content_type = self
            .config_json
            .get("content_type")
            .and_then(Value::as_str)
            .unwrap_or("media")
            .to_owned();
        let uri = self
            .config_json
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|uri| !uri.is_empty())
            .map(str::to_owned);
        ContentDescriptor {
            schema_version: CURRENT_SCHEMA_VERSION,
            plugin_id: self.plugin_id.clone(),
            content_type,
            label: self.name.clone(),
            uri,
            metadata: json!({
                "module_id": self.id,
                "style": self.style,
                "config": self.config_json,
            }),
            targets: self.targets.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadedModule {
    pub path: Option<PathBuf>,
    pub preset: ModulePreset,
}

pub fn modules_dir(library_root: &Path) -> PathBuf {
    library_root.join("modules")
}

/// Returns the default starter module presets seeded into empty libraries.
pub fn default_module_presets() -> Vec<ModulePreset> {
    let mut alert = ModulePreset::new("Eilmeldung", BUILTIN_ADDON_INFOBOX_ID, PluginKind::DisplayAddon);
    alert.default_text = Some("Bitte das Fahrzeug mit Licht an umparken.".to_owned());
    alert.allow_live_text_override = true;
    alert.style = ModuleStyle {
        text_color: "#8B0000".to_owned(),
        background_color: "#FFEB3B".to_owned(),
        marquee: true,
        positions: HashMap::from([
            (DisplayTarget::Beamer, "top-10".to_owned()),
            (DisplayTarget::Audience, "top".to_owned()),
            (DisplayTarget::Musician, "top".to_owned()),
        ]),
    };
    alert.targets = vec![
        DisplayTarget::Beamer,
        DisplayTarget::Audience,
        DisplayTarget::Musician,
    ];

    let mut clock = ModulePreset::new("Uhr", BUILTIN_ADDON_CLOCK_ID, PluginKind::DisplayAddon);
    clock.default_text = None;
    clock.allow_live_text_override = false;
    clock.style = ModuleStyle {
        text_color: "#FFFFFF".to_owned(),
        background_color: "#111827".to_owned(),
        marquee: false,
        positions: HashMap::from([
            (DisplayTarget::Beamer, "top".to_owned()),
            (DisplayTarget::Musician, "top".to_owned()),
        ]),
    };
    clock.targets = vec![DisplayTarget::Beamer, DisplayTarget::Musician];
    clock.config_json = json!({ "format": "24h" });

    let mut countdown = ModulePreset::new(
        "Countdown 5 Min",
        BUILTIN_ADDON_CLOCK_ID,
        PluginKind::DisplayAddon,
    );
    countdown.default_text = Some("Wir starten in Kürze".to_owned());
    countdown.allow_live_text_override = true;
    countdown.style = ModuleStyle {
        text_color: "#FFFFFF".to_owned(),
        background_color: "#1E3A8A".to_owned(),
        marquee: false,
        positions: HashMap::from([
            (DisplayTarget::Beamer, "center".to_owned()),
            (DisplayTarget::Audience, "center".to_owned()),
            (DisplayTarget::Musician, "top".to_owned()),
        ]),
    };
    countdown.targets = vec![
        DisplayTarget::Beamer,
        DisplayTarget::Audience,
        DisplayTarget::Musician,
    ];
    countdown.config_json = json!({
        "mode": "countdown",
        "duration_seconds": 300
    });

    vec![alert, clock, countdown]
}

/// Loads all valid module presets (`data_type == "module"`) from `<library_root>/modules/`.
/// Foreign or invalid JSON files are silently ignored.
pub fn load_modules(library_root: &Path) -> Vec<LoadedModule> {
    let dir = modules_dir(library_root);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };

    let mut loaded = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Ok(json) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(preset) = serde_json::from_str::<ModulePreset>(&json) else {
            continue;
        };
        if preset.schema_version != CURRENT_SCHEMA_VERSION || preset.data_type != MODULE_DATA_TYPE {
            continue;
        }
        loaded.push(LoadedModule {
            path: Some(path),
            preset,
        });
    }

    loaded.sort_by(|left, right| {
        left.preset
            .name
            .to_lowercase()
            .cmp(&right.preset.name.to_lowercase())
            .then_with(|| left.preset.id.cmp(&right.preset.id))
    });
    loaded
}

/// Loads module presets from `<library_root>/modules/`, seeding default presets if empty.
pub fn load_or_seed_modules(library_root: &Path) -> Vec<LoadedModule> {
    let existing = load_modules(library_root);
    if !existing.is_empty() {
        return existing;
    }

    let mut seeded = Vec::new();
    for preset in default_module_presets() {
        let saved_path = save_module(library_root, &preset, None).ok();
        seeded.push(LoadedModule {
            path: saved_path,
            preset,
        });
    }
    seeded.sort_by(|left, right| {
        left.preset
            .name
            .to_lowercase()
            .cmp(&right.preset.name.to_lowercase())
    });
    seeded
}

pub fn save_module(
    library_root: &Path,
    preset: &ModulePreset,
    previous_path: Option<&Path>,
) -> Result<PathBuf, io::Error> {
    let dir = modules_dir(library_root);
    fs::create_dir_all(&dir)?;

    let mut normalized = preset.clone();
    normalized.schema_version = CURRENT_SCHEMA_VERSION;
    normalized.data_type = default_module_data_type();
    if normalized.id.trim().is_empty() {
        normalized.id = Uuid::new_v4().to_string();
    }
    normalized.slug = Some(normalized.effective_slug());

    let target_path = dir.join(normalized.file_name());
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|error| io::Error::other(error.to_string()))?;
    fs::write(&target_path, json)?;

    if let Some(old_path) = previous_path {
        if old_path != target_path && old_path.exists() {
            let _ = fs::remove_file(old_path);
        }
    }

    Ok(target_path)
}

pub fn delete_module(path: &Path) -> Result<(), io::Error> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Parses a `#RRGGBB` hex string into `[u8; 3]`, falling back to `fallback` on invalid input.
pub fn parse_hex_rgb(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() != 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&trimmed[0..2], 16) else {
        return fallback;
    };
    let Ok(g) = u8::from_str_radix(&trimmed[2..4], 16) else {
        return fallback;
    };
    let Ok(b) = u8::from_str_radix(&trimmed[4..6], 16) else {
        return fallback;
    };
    [r, g, b]
}

pub fn format_hex_rgb(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_library_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "performcraft-modules-{tag}-{}-{unique}",
            std::process::id()
        ))
    }

    #[test]
    fn module_preset_serializes_and_deserializes_roundtrip() {
        let presets = default_module_presets();
        let alert = &presets[0];

        let json = serde_json::to_string_pretty(alert).expect("module preset should serialize");
        let decoded: ModulePreset =
            serde_json::from_str(&json).expect("module preset should deserialize");

        assert_eq!(decoded, *alert);
        assert_eq!(decoded.data_type, "module");
        assert_eq!(decoded.style.text_color, "#8B0000");
        assert_eq!(decoded.style.background_color, "#FFEB3B");
        assert!(decoded.style.marquee);
        assert!(decoded.allow_live_text_override);
        assert!(!decoded.targets.contains(&DisplayTarget::Teleprompter));
    }

    #[test]
    fn saves_loads_and_filters_only_module_data_type() {
        let root = temp_library_dir("filter");
        fs::create_dir_all(modules_dir(&root)).expect("modules dir should exist");

        let mut preset = ModulePreset::new("Pause 5 Min", BUILTIN_ADDON_CLOCK_ID, PluginKind::DisplayAddon);
        preset.slug = Some("pause-5-min".to_owned());
        let saved_path = save_module(&root, &preset, None).expect("module should save");
        assert!(saved_path.is_file());
        assert!(saved_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("pause-5-min-") && name.ends_with(".json")));

        // Write a foreign song JSON and broken JSON into modules/ -> both must be ignored silently.
        fs::write(
            modules_dir(&root).join("foreign-song.json"),
            r#"{"schema_version":1,"data_type":"song","id":"s1","name":"Not a module"}"#,
        )
        .expect("foreign file should write");
        fs::write(modules_dir(&root).join("broken.json"), "{ invalid")
            .expect("broken file should write");

        let loaded = load_modules(&root);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].preset.id, preset.id);
        assert_eq!(loaded[0].preset.name, "Pause 5 Min");

        // Renaming slug should clean up old file.
        preset.slug = Some("kaffeepause".to_owned());
        let renamed_path =
            save_module(&root, &preset, Some(&saved_path)).expect("renamed save should work");
        assert!(renamed_path.is_file());
        assert!(!saved_path.exists());

        fs::remove_dir_all(root).expect("temp dir should be removed");
    }

    #[test]
    fn seeds_default_presets_once_when_modules_folder_is_empty() {
        let root = temp_library_dir("seed");
        fs::create_dir_all(&root).expect("root dir should exist");

        let first = load_or_seed_modules(&root);
        assert_eq!(first.len(), 3);
        assert!(first.iter().any(|m| m.preset.name == "Eilmeldung"));
        assert!(first.iter().any(|m| m.preset.name == "Uhr"));
        assert!(first.iter().any(|m| m.preset.name == "Countdown 5 Min"));

        let second = load_or_seed_modules(&root);
        assert_eq!(second.len(), 3);

        fs::remove_dir_all(root).expect("temp dir should be removed");
    }

    #[test]
    fn parses_and_formats_hex_colors() {
        assert_eq!(parse_hex_rgb("#8B0000", [0, 0, 0]), [139, 0, 0]);
        assert_eq!(parse_hex_rgb("FFEB3B", [0, 0, 0]), [255, 235, 59]);
        assert_eq!(parse_hex_rgb("invalid", [1, 2, 3]), [1, 2, 3]);
        assert_eq!(format_hex_rgb([139, 0, 0]), "#8B0000");
    }
}
