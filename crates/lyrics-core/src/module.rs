use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::live::ProjectorBackground;
use crate::media::is_supported_audio_extension;
use crate::model::{CURRENT_SCHEMA_VERSION, sanitize_slug};
use crate::plugin::{
    BUILTIN_ADDON_CLOCK_ID, BUILTIN_ADDON_INFOBOX_ID, BUILTIN_CONTENT_FREETEXT_ID,
    BUILTIN_CONTENT_IMAGE_ID, BUILTIN_CONTENT_MEDIA_ID, BUILTIN_CONTENT_SCHEDULE_ID,
    ContentDescriptor, DisplayTarget, PluginId, PluginKind, RoutedAddon, AddonPayload,
};

pub const MODULE_DATA_TYPE: &str = "module";
pub const GROUP_TEMPLATE_DATA_TYPE: &str = "group_template";

fn default_module_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_module_data_type() -> String {
    MODULE_DATA_TYPE.to_owned()
}

fn default_group_template_data_type() -> String {
    GROUP_TEMPLATE_DATA_TYPE.to_owned()
}

fn default_true() -> bool {
    true
}

fn default_scrim_opacity() -> f32 {
    0.45
}

fn default_header_color() -> String {
    "#3B82F6".to_owned()
}

fn default_group_targets() -> Vec<DisplayTarget> {
    vec![DisplayTarget::Beamer]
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
    /// Whether Content modules inherit the enclosing playlist Group Template's background
    /// instead of overriding it with their own solid background color.
    #[serde(default = "default_true")]
    pub inherit_group_background: bool,
}

impl Default for ModuleStyle {
    fn default() -> Self {
        Self {
            text_color: default_text_color(),
            background_color: default_background_color(),
            marquee: false,
            positions: HashMap::new(),
            inherit_group_background: true,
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
        let uri = self
            .config_json
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|uri| !uri.is_empty())
            .map(str::to_owned);
        let default_type = match self.plugin_id.as_str() {
            BUILTIN_CONTENT_SCHEDULE_ID => "schedule",
            BUILTIN_CONTENT_FREETEXT_ID => "freetext",
            BUILTIN_CONTENT_IMAGE_ID => "image",
            _ => {
                let is_audio = uri
                    .as_deref()
                    .and_then(|u| Path::new(u).extension())
                    .and_then(|ext| ext.to_str())
                    .is_some_and(is_supported_audio_extension);
                if is_audio { "audio" } else { "video" }
            }
        };
        let content_type = self
            .config_json
            .get("content_type")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(default_type)
            .to_owned();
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

    /// Returns `true` when this Content module brings its own full-screen viewport
    /// (e.g. a video or full-screen still image) and therefore must NOT inherit
    /// a parent group background. Pure audio clips do NOT own the visual viewport.
    pub fn has_own_viewport(&self) -> bool {
        if self.kind != PluginKind::Content {
            return false;
        }
        if self.plugin_id.as_str() == BUILTIN_CONTENT_IMAGE_ID {
            return true;
        }
        let configured_type = self
            .config_json
            .get("content_type")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase);
        if matches!(configured_type.as_deref(), Some("audio")) {
            return false;
        }
        if self.plugin_id.as_str() == BUILTIN_CONTENT_MEDIA_ID {
            let is_audio_uri = self
                .config_json
                .get("uri")
                .and_then(Value::as_str)
                .and_then(|u| Path::new(u).extension())
                .and_then(|ext| ext.to_str())
                .is_some_and(is_supported_audio_extension);
            return !is_audio_uri;
        }
        matches!(configured_type.as_deref(), Some("video" | "image" | "media"))
    }

    /// Resolves the Beamer/Projector background for a Content module given the enclosing
    /// Group Template's background (if any).
    ///
    /// Inheritance cascade (most specific wins):
    /// 1. Full-screen viewport module (video/image) -> `None` (owns the screen).
    /// 2. Explicit non-inheriting Content module (`inherit_group_background == false`) -> module's own colors.
    /// 3. Enclosing Group Template background (if present).
    /// 4. Display default (`None`).
    pub fn resolve_projector_background(
        &self,
        inherited_group_bg: Option<ProjectorBackground>,
    ) -> Option<ProjectorBackground> {
        if self.has_own_viewport() {
            return None;
        }
        if !self.style.inherit_group_background {
            let bg = parse_hex_rgb(&self.style.background_color, [24, 28, 36]);
            let fg = parse_hex_rgb(&self.style.text_color, [255, 255, 255]);
            return Some(ProjectorBackground {
                image_path: None,
                background_color: Some(bg),
                scrim_opacity: 0.0,
                text_color: Some(fg),
                highlight_color: None,
            });
        }
        inherited_group_bg
    }
}

/// Reusable playlist Group Template defining an optional background image (stored portably
/// under `<library>/media/`), darkening scrim, and color theme inherited by songs and text
/// content modules placed beneath a Group Header in a session.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GroupTemplate {
    #[serde(default = "default_module_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_group_template_data_type")]
    pub data_type: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    pub name: String,
    /// Portable library-relative path inside `<library>/media/`, e.g. `"media/worship-bg.jpg"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_image: Option<String>,
    /// Optional solid background hex color (`#RRGGBB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<String>,
    /// Darkening scrim opacity (`0.0..=0.85`) drawn above `background_image` for legibility.
    #[serde(default = "default_scrim_opacity")]
    pub scrim_opacity: f32,
    /// Optional lyrics/text hex color override (`#RRGGBB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<String>,
    /// Optional heading/highlight hex color override (`#RRGGBB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight_color: Option<String>,
    /// Accent color used for the group header bar in the Regie playlist UI (`#RRGGBB`).
    #[serde(default = "default_header_color")]
    pub header_color: String,
    /// Output displays receiving this template background (defaults to `[Beamer]`).
    #[serde(default = "default_group_targets")]
    pub targets: Vec<DisplayTarget>,
}

impl Default for GroupTemplate {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data_type: default_group_template_data_type(),
            id: Uuid::new_v4().to_string(),
            slug: None,
            name: String::new(),
            background_image: None,
            background_color: None,
            scrim_opacity: default_scrim_opacity(),
            text_color: None,
            highlight_color: None,
            header_color: default_header_color(),
            targets: default_group_targets(),
        }
    }
}

impl GroupTemplate {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let slug = sanitize_slug(&name);
        Self {
            slug: Some(slug),
            name,
            ..Self::default()
        }
    }

    pub fn effective_slug(&self) -> String {
        let raw = self
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name);
        sanitize_slug(raw)
    }

    pub fn file_name(&self) -> String {
        let slug = self.effective_slug();
        let short_id: String = self
            .id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect();
        let suffix = if short_id.is_empty() {
            "grp".to_owned()
        } else {
            short_id
        };
        format!("group-{slug}-{suffix}.json")
    }

    pub fn duplicated(&self, copy_suffix: &str) -> Self {
        let mut copy = self.clone();
        copy.id = Uuid::new_v4().to_string();
        copy.name = format!("{} ({copy_suffix})", self.name.trim());
        copy.slug = Some(sanitize_slug(&copy.name));
        copy
    }

    /// Converts this template into a `ProjectorBackground` for Beamer / `/projector` displays,
    /// returning `None` if `DisplayTarget::Beamer` is disabled or no visual override is configured.
    pub fn to_projector_background(&self) -> Option<ProjectorBackground> {
        if !self.targets.contains(&DisplayTarget::Beamer) {
            return None;
        }
        let image_path = self
            .background_image
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let background_color = self
            .background_color
            .as_deref()
            .and_then(parse_optional_hex_rgb);
        let text_color = self.text_color.as_deref().and_then(parse_optional_hex_rgb);
        let highlight_color = self
            .highlight_color
            .as_deref()
            .and_then(parse_optional_hex_rgb);

        if image_path.is_none()
            && background_color.is_none()
            && text_color.is_none()
            && highlight_color.is_none()
        {
            return None;
        }

        Some(ProjectorBackground {
            image_path,
            background_color,
            scrim_opacity: self.scrim_opacity.clamp(0.0, 0.85),
            text_color,
            highlight_color,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadedGroupTemplate {
    pub path: Option<PathBuf>,
    pub template: GroupTemplate,
}

/// Starter group templates seeded once when a library has no saved group templates yet.
pub fn default_group_templates() -> Vec<GroupTemplate> {
    let mut worship = GroupTemplate::new("Lobpreis");
    worship.background_color = Some("#10223A".to_owned());
    worship.text_color = Some("#F8FAFC".to_owned());
    worship.highlight_color = Some("#60A5FA".to_owned());
    worship.header_color = "#3B82F6".to_owned();
    worship.scrim_opacity = 0.45;

    let mut message = GroupTemplate::new("Predigt");
    message.background_color = Some("#1E1B2E".to_owned());
    message.text_color = Some("#F5F3FF".to_owned());
    message.highlight_color = Some("#C084FC".to_owned());
    message.header_color = "#8B5CF6".to_owned();
    message.scrim_opacity = 0.5;

    let mut announcements = GroupTemplate::new("Ankündigungen");
    announcements.background_color = Some("#112A28".to_owned());
    announcements.text_color = Some("#F0FDFA".to_owned());
    announcements.highlight_color = Some("#2DD4BF".to_owned());
    announcements.header_color = "#14B8A6".to_owned();
    announcements.scrim_opacity = 0.4;

    vec![worship, message, announcements]
}

/// Loads all valid group templates (`data_type == "group_template"`) from `<library_root>/modules/`.
pub fn load_group_templates(library_root: &Path) -> Vec<LoadedGroupTemplate> {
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
        let Ok(template) = serde_json::from_str::<GroupTemplate>(&json) else {
            continue;
        };
        if template.schema_version != CURRENT_SCHEMA_VERSION
            || template.data_type != GROUP_TEMPLATE_DATA_TYPE
        {
            continue;
        }
        loaded.push(LoadedGroupTemplate {
            path: Some(path),
            template,
        });
    }

    loaded.sort_by(|left, right| {
        left.template
            .name
            .to_lowercase()
            .cmp(&right.template.name.to_lowercase())
            .then_with(|| left.template.id.cmp(&right.template.id))
    });
    loaded
}

/// Loads group templates from `<library_root>/modules/`, seeding starter templates when none exist.
pub fn load_or_seed_group_templates(library_root: &Path) -> Vec<LoadedGroupTemplate> {
    let existing = load_group_templates(library_root);
    if !existing.is_empty() {
        return existing;
    }

    let mut seeded = Vec::new();
    for template in default_group_templates() {
        let saved_path = save_group_template(library_root, &template, None).ok();
        seeded.push(LoadedGroupTemplate {
            path: saved_path,
            template,
        });
    }
    seeded.sort_by(|left, right| {
        left.template
            .name
            .to_lowercase()
            .cmp(&right.template.name.to_lowercase())
    });
    seeded
}

pub fn save_group_template(
    library_root: &Path,
    template: &GroupTemplate,
    previous_path: Option<&Path>,
) -> Result<PathBuf, io::Error> {
    let dir = modules_dir(library_root);
    fs::create_dir_all(&dir)?;

    let mut normalized = template.clone();
    normalized.schema_version = CURRENT_SCHEMA_VERSION;
    normalized.data_type = default_group_template_data_type();
    normalized.scrim_opacity = normalized.scrim_opacity.clamp(0.0, 0.85);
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

pub fn delete_group_template(path: &Path) -> Result<(), io::Error> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn parse_optional_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some([r, g, b])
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
        inherit_group_background: true,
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
        inherit_group_background: true,
    };
    clock.targets = vec![DisplayTarget::Beamer, DisplayTarget::Musician];
    clock.config_json = json!({ "format": "24h" });

    let mut countdown = ModulePreset::new(
        "Countdown 5 Min",
        BUILTIN_ADDON_CLOCK_ID,
        PluginKind::DisplayAddon,
    );
    countdown.default_text = Some("Wir starten in {mm:ss}".to_owned());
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
        inherit_group_background: true,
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

/// Local calendar/wall-clock components used to render Stage Clock templates cleanly without
/// pulling date/time crates into `lyrics-core`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockWallTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Parses a local target wall-clock time string (`HH:MM`, `H:MM`, `HH:MM:SS`, or `H:MM:SS`).
pub fn parse_target_clock_time(input: &str) -> Option<(u32, u32, u32)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if !(parts.len() == 2 || parts.len() == 3) {
        return None;
    }
    if parts.iter().any(|p| p.is_empty() || p.len() > 2 || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let hour = parts[0].parse::<u32>().ok()?;
    let minute = parts[1].parse::<u32>().ok()?;
    let second = if parts.len() == 3 {
        parts[2].parse::<u32>().ok()?
    } else {
        0
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

/// Formats a Stage Clock display string using standard date/time placeholders inside `{...}` or `[...]`.
///
/// Supported tokens: `yyyy`, `yy`, `MM`, `dd`, `HH`, `H`, `hh`, `h`, `mm`, `m`, `ss`, `s`, `a`.
/// When `hh`/`h` is used without `a` (AM/PM), 24-hour time is used so inputs like `[hh:mm:ss]`
/// behave intuitively in European locales.
/// If `template` contains no recognized placeholder, falls back to appending `HH:mm:ss`.
pub fn format_clock_template(template: &str, now: ClockWallTime) -> String {
    let (rendered, replaced_any) = replace_time_placeholders(template, |spec| {
        render_clock_spec(spec, now)
    });
    if replaced_any {
        return rendered;
    }
    let default_time = format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second);
    let trimmed = template.trim();
    if trimmed.is_empty() {
        default_time
    } else {
        format!("{trimmed}  {default_time}")
    }
}

/// Formats a Stage Countdown display string using placeholders inside `{...}` or `[...]`.
///
/// Supported tokens: `{HH:mm:ss}`, `{H:mm:ss}`, `{mm:ss}`, `{m:ss}`, `{ss}`, `{time}` / `{remaining}`
/// (and `[...]` equivalents). When no hours token is present in a placeholder, `mm`/`m` expands to
/// total remaining minutes (e.g. `75:00`), and when only `ss`/`s` is present it expands to total seconds.
/// If `template` contains no recognized placeholder, falls back to appending auto-formatted `H:mm:ss` / `mm:ss`.
pub fn format_countdown_template(template: &str, remaining_secs: i64) -> String {
    let total = remaining_secs.max(0) as u64;
    let (rendered, replaced_any) = replace_time_placeholders(template, |spec| {
        render_countdown_spec(spec, total)
    });
    if replaced_any {
        return rendered;
    }
    let default_remaining = format_auto_remaining(total);
    let trimmed = template.trim();
    if trimmed.is_empty() {
        default_remaining
    } else {
        format!("{trimmed}  {default_remaining}")
    }
}

fn format_auto_remaining(total_secs: u64) -> String {
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn replace_time_placeholders<F>(template: &str, mut eval: F) -> (String, bool)
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::with_capacity(template.len() + 16);
    let mut replaced_any = false;
    let bytes = template.as_bytes();
    let mut idx = 0;

    while idx < bytes.len() {
        let open = bytes[idx];
        if open == b'{' || open == b'[' {
            let close = if open == b'{' { b'}' } else { b']' };
            if let Some(rel_end) = bytes[idx + 1..].iter().position(|&b| b == close) {
                let inner = &template[idx + 1..idx + 1 + rel_end];
                if let Some(value) = eval(inner) {
                    out.push_str(&value);
                    replaced_any = true;
                    idx += rel_end + 2;
                    continue;
                }
            }
        }
        let ch = template[idx..].chars().next().unwrap();
        out.push(ch);
        idx += ch.len_utf8();
    }

    (out, replaced_any)
}

fn render_clock_spec(spec: &str, now: ClockWallTime) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("time") {
        return Some(format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second));
    }
    if trimmed.eq_ignore_ascii_case("date") {
        return Some(format!("{:02}.{:02}.{:04}", now.day, now.month, now.year));
    }

    let has_ampm = has_standalone_ampm(trimmed);
    let hour_12 = match now.hour % 12 {
        0 => 12,
        other => other,
    };
    let ampm = if now.hour < 12 { "AM" } else { "PM" };

    let mut out = String::new();
    let mut token_count = 0usize;
    let bytes = trimmed.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let rest = &trimmed[i..];
        if rest.starts_with("yyyy") {
            out.push_str(&format!("{:04}", now.year));
            i += 4;
            token_count += 1;
        } else if rest.starts_with("yy") {
            out.push_str(&format!("{:02}", now.year.rem_euclid(100)));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("MM") {
            out.push_str(&format!("{:02}", now.month));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("dd") {
            out.push_str(&format!("{:02}", now.day));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("HH") {
            out.push_str(&format!("{:02}", now.hour));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("hh") {
            let val = if has_ampm { hour_12 } else { now.hour };
            out.push_str(&format!("{val:02}"));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("mm") {
            out.push_str(&format!("{:02}", now.minute));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("ss") {
            out.push_str(&format!("{:02}", now.second));
            i += 2;
            token_count += 1;
        } else if rest.starts_with('H') {
            out.push_str(&now.hour.to_string());
            i += 1;
            token_count += 1;
        } else if rest.starts_with('h') {
            let val = if has_ampm { hour_12 } else { now.hour };
            out.push_str(&val.to_string());
            i += 1;
            token_count += 1;
        } else if rest.starts_with('m') {
            out.push_str(&now.minute.to_string());
            i += 1;
            token_count += 1;
        } else if rest.starts_with('s') {
            out.push_str(&now.second.to_string());
            i += 1;
            token_count += 1;
        } else if rest.starts_with('a') || rest.starts_with('A') {
            out.push_str(ampm);
            i += 1;
            token_count += 1;
        } else if matches!(bytes[i], b':' | b'.' | b'-' | b'/' | b' ' | b',') {
            out.push(bytes[i] as char);
            i += 1;
        } else {
            // Contains non-format letters (e.g. "[Hinweis]") -> leave untouched.
            return None;
        }
    }

    (token_count > 0).then_some(out)
}

fn has_standalone_ampm(spec: &str) -> bool {
    spec.chars().any(|c| c == 'a' || c == 'A')
}

fn render_countdown_spec(spec: &str, total_secs: u64) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("time") || trimmed.eq_ignore_ascii_case("remaining") {
        return Some(format_auto_remaining(total_secs));
    }

    let has_hours = trimmed.contains('H') || trimmed.contains('h');
    let has_mins = trimmed.contains('m') || trimmed.contains('M');
    let hours = total_secs / 3600;
    let mins = if has_hours {
        (total_secs % 3600) / 60
    } else {
        total_secs / 60
    };
    let secs = if has_hours || has_mins {
        total_secs % 60
    } else {
        total_secs
    };

    let mut out = String::new();
    let mut token_count = 0usize;
    let bytes = trimmed.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let rest = &trimmed[i..];
        if rest.starts_with("HH") || rest.starts_with("hh") {
            out.push_str(&format!("{hours:02}"));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("mm") || rest.starts_with("MM") {
            out.push_str(&format!("{mins:02}"));
            i += 2;
            token_count += 1;
        } else if rest.starts_with("ss") || rest.starts_with("SS") {
            out.push_str(&format!("{secs:02}"));
            i += 2;
            token_count += 1;
        } else if rest.starts_with('H') || rest.starts_with('h') {
            out.push_str(&hours.to_string());
            i += 1;
            token_count += 1;
        } else if rest.starts_with('m') || rest.starts_with('M') {
            out.push_str(&mins.to_string());
            i += 1;
            token_count += 1;
        } else if rest.starts_with('s') || rest.starts_with('S') {
            out.push_str(&secs.to_string());
            i += 1;
            token_count += 1;
        } else if matches!(bytes[i], b':' | b'.' | b'-' | b' ' | b',') {
            out.push(bytes[i] as char);
            i += 1;
        } else {
            return None;
        }
    }

    (token_count > 0).then_some(out)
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

    #[test]
    fn formats_clock_and_countdown_templates_with_placeholders() {
        let wall = ClockWallTime {
            year: 2026,
            month: 12,
            day: 31,
            hour: 14,
            minute: 5,
            second: 9,
        };
        assert_eq!(
            format_clock_template("Es ist {HH:mm:ss} Uhr", wall),
            "Es ist 14:05:09 Uhr"
        );
        assert_eq!(
            format_clock_template("Zeit: [hh:mm:ss] am {dd.MM.yyyy}", wall),
            "Zeit: 14:05:09 am 31.12.2026"
        );
        assert_eq!(
            format_clock_template("US: {hh:mm a}", wall),
            "US: 02:05 PM"
        );
        assert_eq!(
            format_clock_template("[Hinweis] ohne Zeit", wall),
            "[Hinweis] ohne Zeit  14:05:09"
        );
        assert_eq!(format_clock_template("", wall), "14:05:09");

        // Countdown: 1h 05m 09s = 3909s
        assert_eq!(
            format_countdown_template("Start in {HH:mm:ss}", 3909),
            "Start in 01:05:09"
        );
        assert_eq!(
            format_countdown_template("Noch [mm:ss] Min", 3909),
            "Noch 65:09 Min"
        );
        assert_eq!(
            format_countdown_template("Noch {ss}s", 95),
            "Noch 95s"
        );
        assert_eq!(
            format_countdown_template("Start in {time}", 185),
            "Start in 03:05"
        );
        assert_eq!(
            format_countdown_template("Wir beginnen bald", 125),
            "Wir beginnen bald  02:05"
        );
        assert_eq!(format_countdown_template("Noch {mm:ss}", -20), "Noch 00:00");
    }

    #[test]
    fn parses_valid_and_rejects_invalid_target_clock_times() {
        assert_eq!(parse_target_clock_time("10:00"), Some((10, 0, 0)));
        assert_eq!(parse_target_clock_time("10:00:00"), Some((10, 0, 0)));
        assert_eq!(parse_target_clock_time("9:05:30"), Some((9, 5, 30)));
        assert_eq!(parse_target_clock_time("23:59:59"), Some((23, 59, 59)));
        assert_eq!(parse_target_clock_time("24:00"), None);
        assert_eq!(parse_target_clock_time("10:60"), None);
        assert_eq!(parse_target_clock_time("abc"), None);
        assert_eq!(parse_target_clock_time(""), None);
    }

    #[test]
    fn group_templates_persist_coexist_with_modules_and_resolve_inheritance() {
        let root = temp_library_dir("group-templates");
        fs::create_dir_all(&root).expect("root dir should exist");

        // Coexist cleanly with regular modules in the same modules/ directory.
        let modules = load_or_seed_modules(&root);
        let templates = load_or_seed_group_templates(&root);
        assert_eq!(modules.len(), 3);
        assert_eq!(templates.len(), 3);
        assert_eq!(load_modules(&root).len(), 3);
        assert_eq!(load_group_templates(&root).len(), 3);

        // Save custom template with portable media background.
        let mut custom = GroupTemplate::new("Evening Worship");
        custom.background_image = Some("media/evening-sky.jpg".to_owned());
        custom.background_color = Some("#102030".to_owned());
        custom.scrim_opacity = 0.55;
        let saved = save_group_template(&root, &custom, None).expect("save should work");
        assert!(saved.is_file());

        let bg = custom
            .to_projector_background()
            .expect("beamer-targeted template should produce ProjectorBackground");
        assert_eq!(bg.image_path.as_deref(), Some("media/evening-sky.jpg"));
        assert_eq!(bg.background_color, Some([16, 32, 48]));
        assert!((bg.scrim_opacity - 0.55).abs() < 0.001);

        // Content module inheritance cascade:
        // 1. Text/schedule module with inherit_group_background=true inherits group background.
        let freetext = ModulePreset::new("Welcome", BUILTIN_CONTENT_FREETEXT_ID, PluginKind::Content);
        assert_eq!(freetext.resolve_projector_background(Some(bg.clone())), Some(bg.clone()));

        // 2. Text/schedule module with inherit_group_background=false uses its own colors.
        let mut own_color_text = freetext.clone();
        own_color_text.style.inherit_group_background = false;
        own_color_text.style.background_color = "#223344".to_owned();
        let own_bg = own_color_text
            .resolve_projector_background(Some(bg.clone()))
            .expect("explicit non-inheriting module should return its own colors");
        assert!(own_bg.image_path.is_none());
        assert_eq!(own_bg.background_color, Some([34, 51, 68]));

        // 3. Full-screen Media module owns its viewport -> never inherits group background.
        let media_mod = ModulePreset::new("Intro Video", BUILTIN_CONTENT_MEDIA_ID, PluginKind::Content);
        assert!(media_mod.has_own_viewport());
        assert!(media_mod.resolve_projector_background(Some(bg)).is_none());

        fs::remove_dir_all(root).expect("temp dir should be removed");
    }
}
