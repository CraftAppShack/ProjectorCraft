use std::collections::HashMap;
use std::sync::Arc;

use super::builtins::register_builtin_plugins;
use super::traits::{
    ContentPlugin, DataSourcePlugin, DisplayAddonPlugin, EditorPlugin, ExportPlugin, ImportPlugin,
    TransitionPlugin, TriggerPlugin,
};
use super::types::{DisplayTarget, PluginId, PluginKind, PluginManifest};
use crate::sbom::SbomComponent;

#[derive(Clone)]
enum PluginHandle {
    Import(Arc<dyn ImportPlugin>),
    Export(Arc<dyn ExportPlugin>),
    DisplayAddon(Arc<dyn DisplayAddonPlugin>),
    Content(Arc<dyn ContentPlugin>),
    DataSource(Arc<dyn DataSourcePlugin>),
    Trigger(Arc<dyn TriggerPlugin>),
    Editor(Arc<dyn EditorPlugin>),
    Transition(Arc<dyn TransitionPlugin>),
}

impl PluginHandle {
    fn manifest(&self) -> &PluginManifest {
        match self {
            Self::Import(plugin) => plugin.manifest(),
            Self::Export(plugin) => plugin.manifest(),
            Self::DisplayAddon(plugin) => plugin.manifest(),
            Self::Content(plugin) => plugin.manifest(),
            Self::DataSource(plugin) => plugin.manifest(),
            Self::Trigger(plugin) => plugin.manifest(),
            Self::Editor(plugin) => plugin.manifest(),
            Self::Transition(plugin) => plugin.manifest(),
        }
    }
}

struct RegisteredPlugin {
    handle: PluginHandle,
    enabled: bool,
    routing: Vec<DisplayTarget>,
}

/// Read-only view of a registered plugin for settings UIs and diagnostics.
#[derive(Clone, Copy)]
pub struct PluginEntryView<'a> {
    pub manifest: &'a PluginManifest,
    pub enabled: bool,
    pub routing: &'a [DisplayTarget],
}

/// Central in-memory registry managing built-in and future external plugins,
/// their activation state, and their default display routing targets.
#[derive(Default)]
pub struct PluginRegistry {
    entries: Vec<RegisteredPlugin>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        register_builtin_plugins(&mut registry);
        registry
    }

    fn insert(&mut self, handle: PluginHandle) {
        let manifest = handle.manifest();
        let id = manifest.id.clone();
        let enabled = manifest.default_enabled;
        let routing = sanitize_targets(&manifest.default_targets, &manifest.supported_targets);

        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|entry| entry.handle.manifest().id == id)
        {
            existing.handle = handle;
            existing.routing = sanitize_targets(&existing.routing, &existing.handle.manifest().supported_targets);
        } else {
            self.entries.push(RegisteredPlugin {
                handle,
                enabled,
                routing,
            });
        }
    }

    pub fn register_importer(&mut self, plugin: Arc<dyn ImportPlugin>) {
        self.insert(PluginHandle::Import(plugin));
    }

    pub fn register_exporter(&mut self, plugin: Arc<dyn ExportPlugin>) {
        self.insert(PluginHandle::Export(plugin));
    }

    pub fn register_display_addon(&mut self, plugin: Arc<dyn DisplayAddonPlugin>) {
        self.insert(PluginHandle::DisplayAddon(plugin));
    }

    pub fn register_content(&mut self, plugin: Arc<dyn ContentPlugin>) {
        self.insert(PluginHandle::Content(plugin));
    }

    pub fn register_data_source(&mut self, plugin: Arc<dyn DataSourcePlugin>) {
        self.insert(PluginHandle::DataSource(plugin));
    }

    pub fn register_trigger(&mut self, plugin: Arc<dyn TriggerPlugin>) {
        self.insert(PluginHandle::Trigger(plugin));
    }

    pub fn register_editor(&mut self, plugin: Arc<dyn EditorPlugin>) {
        self.insert(PluginHandle::Editor(plugin));
    }

    pub fn register_transition(&mut self, plugin: Arc<dyn TransitionPlugin>) {
        self.insert(PluginHandle::Transition(plugin));
    }

    /// Applies persisted enable/disable and routing overrides from local application settings.
    pub fn apply_overrides(
        &mut self,
        states: &HashMap<String, bool>,
        routing: &HashMap<String, Vec<DisplayTarget>>,
    ) {
        for entry in &mut self.entries {
            let id = entry.handle.manifest().id.as_str();
            if let Some(&enabled) = states.get(id) {
                entry.enabled = enabled;
            }
            if let Some(targets) = routing.get(id) {
                entry.routing =
                    sanitize_targets(targets, &entry.handle.manifest().supported_targets);
            }
        }
    }

    pub fn set_enabled(&mut self, id: &PluginId, enabled: bool) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.handle.manifest().id == *id)
        else {
            return false;
        };
        entry.enabled = enabled;
        true
    }

    pub fn set_routing(&mut self, id: &PluginId, targets: Vec<DisplayTarget>) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.handle.manifest().id == *id)
        else {
            return false;
        };
        entry.routing = sanitize_targets(&targets, &entry.handle.manifest().supported_targets);
        true
    }

    pub fn is_enabled(&self, id: &PluginId) -> bool {
        self.entries
            .iter()
            .find(|entry| entry.handle.manifest().id == *id)
            .is_some_and(|entry| entry.enabled)
    }

    pub fn routing_for(&self, id: &PluginId) -> Option<&[DisplayTarget]> {
        self.entries
            .iter()
            .find(|entry| entry.handle.manifest().id == *id)
            .map(|entry| entry.routing.as_slice())
    }

    pub fn entries_by_kind(&self, kind: PluginKind) -> Vec<PluginEntryView<'_>> {
        self.entries
            .iter()
            .filter(|entry| entry.handle.manifest().kind == kind)
            .map(|entry| PluginEntryView {
                manifest: entry.handle.manifest(),
                enabled: entry.enabled,
                routing: &entry.routing,
            })
            .collect()
    }

    pub fn all_entries(&self) -> Vec<PluginEntryView<'_>> {
        self.entries
            .iter()
            .map(|entry| PluginEntryView {
                manifest: entry.handle.manifest(),
                enabled: entry.enabled,
                routing: &entry.routing,
            })
            .collect()
    }

    /// Aggregates SBOM components declared by registered plugins, tagging each entry with its plugin name.
    pub fn all_plugin_sbom_components(&self) -> Vec<SbomComponent> {
        let mut out = Vec::new();
        for entry in &self.entries {
            let manifest = entry.handle.manifest();
            for item in &manifest.sbom {
                let mut cloned = item.clone();
                if cloned.source.is_none() {
                    cloned.source = Some(manifest.name.clone());
                }
                out.push(cloned);
            }
        }
        out
    }

    pub fn enabled_importers(&self) -> Vec<Arc<dyn ImportPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled)
            .filter_map(|entry| match &entry.handle {
                PluginHandle::Import(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn importer_by_id(&self, id: &PluginId) -> Option<Arc<dyn ImportPlugin>> {
        self.entries
            .iter()
            .find(|entry| entry.enabled && entry.handle.manifest().id == *id)
            .and_then(|entry| match &entry.handle {
                PluginHandle::Import(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
    }

    pub fn enabled_exporters(&self) -> Vec<Arc<dyn ExportPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled)
            .filter_map(|entry| match &entry.handle {
                PluginHandle::Export(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn enabled_addons_for(&self, target: DisplayTarget) -> Vec<Arc<dyn DisplayAddonPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled && entry.routing.contains(&target))
            .filter_map(|entry| match &entry.handle {
                PluginHandle::DisplayAddon(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn enabled_content_for(&self, target: DisplayTarget) -> Vec<Arc<dyn ContentPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled && entry.routing.contains(&target))
            .filter_map(|entry| match &entry.handle {
                PluginHandle::Content(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn enabled_data_sources(&self) -> Vec<Arc<dyn DataSourcePlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled)
            .filter_map(|entry| match &entry.handle {
                PluginHandle::DataSource(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn enabled_triggers(&self) -> Vec<Arc<dyn TriggerPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled)
            .filter_map(|entry| match &entry.handle {
                PluginHandle::Trigger(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn enabled_editor_plugins(&self) -> Vec<Arc<dyn EditorPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled)
            .filter_map(|entry| match &entry.handle {
                PluginHandle::Editor(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }

    pub fn enabled_transitions(&self) -> Vec<Arc<dyn TransitionPlugin>> {
        self.entries
            .iter()
            .filter(|entry| entry.enabled)
            .filter_map(|entry| match &entry.handle {
                PluginHandle::Transition(plugin) => Some(Arc::clone(plugin)),
                _ => None,
            })
            .collect()
    }
}

fn sanitize_targets(
    requested: &[DisplayTarget],
    supported: &[DisplayTarget],
) -> Vec<DisplayTarget> {
    let mut result = Vec::new();
    for target in requested {
        if supported.contains(target) && !result.contains(target) {
            result.push(*target);
        }
    }
    result
}
