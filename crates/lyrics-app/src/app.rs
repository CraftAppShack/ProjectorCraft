use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use eframe::{App, CreationContext, Frame, egui};
use lyrics_core::audio_tags::merge_audio_tags_into_song;
use lyrics_core::categories::{
    CategoryCatalog, affected_song_paths, remove_category_from_list, remove_category_in_song_files,
    rename_category_in_list, rename_category_in_song_files,
};
use lyrics_core::chat::{
    ChatClientSnapshot, ChatError, ChatRecipient, ChatRole, ChatState, REGIE_USER_ID,
};
use lyrics_core::chordpro::{
    SectionDetectionOptions, create_section, detect_ai_bracket_tags,
    parse_chordpro_sections_with_options, parse_explicit_sections, render_sections,
};
use lyrics_core::export::pdf::{
    PdfFontMode, PdfLayoutOptions, export_songs_with_options as export_pdf_with_options,
};
use lyrics_core::genres::GenreCatalog;
use lyrics_core::import_reconcile::{
    ImportConflict, load_existing_library_songs, prepare_overwrite_song, reconcile_imported_songs,
};
use lyrics_core::library::{
    LibraryCreateError, SongSummary, available_library_languages, create_library,
    library_display_name, load_library, summary_from_song,
};
use lyrics_core::live::{AudiencePayload, LiveState, ProjectorStylePayload, StageOverlay};
use lyrics_core::media::{
    SUPPORTED_AV_EXTENSIONS, SUPPORTED_IMAGE_EXTENSIONS, import_image_to_library_media,
    import_media_to_library, is_supported_audio_extension,
};
use lyrics_core::model::{
    CURRENT_SCHEMA_VERSION, LanguageLayer, Section, Song, deduplicate_categories, sanitize_slug,
};
use lyrics_core::module::{
    GroupTemplate, LoadedGroupTemplate, LoadedModule, ModulePreset, default_group_templates,
    default_module_presets, delete_group_template, delete_module, load_or_seed_group_templates,
    load_or_seed_modules, save_group_template, save_module,
};
use lyrics_core::plugin::{
    BUILTIN_ADDON_INFOBOX_ID, BUILTIN_ADDON_TEAM_CHAT_ID, BUILTIN_CONTENT_IMAGE_ID,
    BUILTIN_EXPORT_PDF_ID, BUILTIN_IMPORT_AUDIO_TAGS_ID, BUILTIN_IMPORT_PPTX_ID, DisplayTarget,
    PluginId, PluginKind, PluginRegistry,
};
use lyrics_core::pptx::{
    PptxFirstSlideMode, import_bytes_with_mode as import_pptx_bytes_with_mode,
    preview_first_slide as preview_pptx_first_slide,
};
use lyrics_core::session::{
    LoadedSession, SessionFile, SessionItem, delete_session, load_sessions,
    resolve_portable_song_path, save_session, to_portable_song_path,
};
use lyrics_core::users::{MasterSigningKey, UserError, UserRole, UserStore};
use lyrics_server::{LibrarySongSnapshot, LiveServerHandle, LocalNetworkInfo, ServerError};
use uuid::Uuid;

use crate::arrangement::{ArrangementComponent, ArrangementSection};
use crate::beamer_process::BeamerProcessController;
use crate::fonts::{FontApplyOutcome, SystemFontCatalog, apply_ui_font_size, apply_ui_typography};
use crate::i18n::{AppLocale, I18n};
use crate::native_dialog::{NativeDialogController, NativeDialogOutcome, NativeDialogRequest};
use crate::settings::{
    AppSettings, DisplayScreenConfig, DisplayScreenRole, PresentationStyle, UiFontSize,
    users_store_path,
};
use crate::theme::{RibbonMode, ThemeConfig};
use crate::time_format::{
    resolve_target_time_today, utc_now_rfc3339_secs, utc_rfc3339_secs,
};
use crate::ui::sidebar::SidebarLibraryCache;

pub(crate) const APP_NAME: &str = "ProjectorCraft";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SongViewMode {
    SongView,
    ChordProEditor,
    ArrangementEditor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BackstageTab {
    Start,
    NewLibrary,
    Open,
    Import,
    Export,
    Options,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    General,
    Language,
    Appearance,
    DisplaySetup,
    Users,
    Plugins,
}

impl SettingsSection {
    pub(crate) const ALL: [Self; 6] = [
        Self::General,
        Self::Language,
        Self::Appearance,
        Self::DisplaySetup,
        Self::Users,
        Self::Plugins,
    ];

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Self::General => "settings-nav-general",
            Self::Language => "settings-nav-language",
            Self::Appearance => "settings-nav-appearance",
            Self::DisplaySetup => "settings-nav-displays",
            Self::Users => "settings-nav-users",
            Self::Plugins => "settings-nav-plugins",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PendingCategoryAction {
    Rename {
        old_name: String,
        new_name: String,
        affected_paths: Vec<PathBuf>,
    },
    Delete {
        name: String,
        affected_paths: Vec<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportConflictResolution {
    Overwrite,
    CreateNew,
    Skip,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingImportSession {
    pub(crate) songs_dir: PathBuf,
    pub(crate) conflicts: Vec<ImportConflict>,
    pub(crate) current_index: usize,
    pub(crate) imported_new: usize,
    pub(crate) overwritten: usize,
    pub(crate) skipped_unchanged: usize,
    pub(crate) skipped_conflicts: usize,
}

impl PendingImportSession {
    pub(crate) fn current_conflict(&self) -> Option<&ImportConflict> {
        self.conflicts.get(self.current_index)
    }

    pub(crate) fn remaining_conflicts(&self) -> usize {
        self.conflicts.len().saturating_sub(self.current_index)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SidebarDragPayload {
    Song {
        path: PathBuf,
        title: String,
        language: String,
    },
    Module {
        module_id: String,
        name: String,
        kind: PluginKind,
    },
    PlaylistReorder(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistItemKind {
    Song { path: PathBuf, language: String },
    ContentModule { module_id: String },
    GroupHeader { collapsed: bool, template_id: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModuleEditorSelection {
    Module(String),
    GroupTemplate(String),
}

impl PlaylistItemKind {
    pub(crate) fn is_playable(&self) -> bool {
        !matches!(self, Self::GroupHeader { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlaylistItem {
    pub(crate) id: usize,
    pub(crate) title: String,
    pub(crate) kind: PlaylistItemKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OverlayChannelItem {
    pub(crate) id: usize,
    pub(crate) module_id: String,
    pub(crate) active: bool,
    /// Currently published text shown on Beamer & web displays.
    pub(crate) live_text: String,
    /// Local technician draft text edited in the UI; only pushed to `live_text` when shown or updated.
    pub(crate) draft_text: String,
    /// Fixed UTC RFC3339 target timestamp captured when a countdown overlay is activated,
    /// so toggling other overlays or opening modal dialogs never resets the running timer.
    pub(crate) activated_target_iso: Option<String>,
}

pub(crate) fn beamer_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("projectorcraft_audience_beamer")
}

#[derive(Clone, Debug)]
pub(crate) struct BeamerViewportState {
    pub(crate) open: bool,
    pub(crate) closed_by_user: bool,
    pub(crate) fullscreen: bool,
    pub(crate) payload: AudiencePayload,
    pub(crate) style: PresentationStyle,
    pub(crate) hint_text: String,
    pub(crate) library_root: Option<PathBuf>,
}

impl Default for BeamerViewportState {
    fn default() -> Self {
        Self {
            open: false,
            closed_by_user: false,
            fullscreen: false,
            payload: LiveState::default().to_beamer_payload(),
            style: PresentationStyle::dark_default(),
            hint_text: String::new(),
            library_root: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PendingPptxImport {
    pub(crate) library_path: PathBuf,
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) first_slide_preview: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingAudioTagImport {
    pub(crate) library_path: PathBuf,
    pub(crate) filename: String,
    pub(crate) incoming: Song,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AudioTagImportAction {
    MergeIntoCurrent,
    CreateNew,
}

pub(crate) struct ProjectorCraftApp {
    pub(crate) active_mode: RibbonMode,
    pub(crate) backstage_open: bool,
    pub(crate) backstage_tab: BackstageTab,
    pub(crate) active_settings_section: SettingsSection,
    pub(crate) settings_search: String,
    pub(crate) info_sbom_search: String,
    pub(crate) new_library_parent: Option<PathBuf>,
    pub(crate) new_library_name: String,
    pub(crate) new_library_error: Option<String>,
    pub(crate) plugin_registry: PluginRegistry,
    pub(crate) selected_import_plugin: Option<PluginId>,
    pub(crate) import_paste_title: String,
    pub(crate) import_paste_text: String,
    pub(crate) last_import_feedback: Option<(bool, String)>,
    pub(crate) selected_export_plugin: Option<PluginId>,
    pub(crate) export_pdf_font_mode: PdfFontMode,
    pub(crate) export_pdf_show_chords: bool,
    pub(crate) last_export_feedback: Option<(bool, String)>,
    pub(crate) pending_import_session: Option<PendingImportSession>,
    pub(crate) theme: ThemeConfig,
    pub(crate) font_catalog: SystemFontCatalog,
    pub(crate) ui_font_outcome: FontApplyOutcome,
    pub(crate) i18n: I18n,
    pub(crate) settings: AppSettings,
    pub(crate) dark_mode: bool,
    pub(crate) search_text: String,
    pub(crate) selected_song: Option<PathBuf>,
    pub(crate) library_summaries: Vec<SongSummary>,
    pub(crate) library_revision: u64,
    pub(crate) sidebar_cache: SidebarLibraryCache,
    pub(crate) category_catalog: CategoryCatalog,
    pub(crate) genre_catalog: GenreCatalog,
    pub(crate) category_input: String,
    pub(crate) genre_input: String,
    pub(crate) category_filter: Option<String>,
    pub(crate) language_filter: Vec<String>,
    pub(crate) is_dirty: bool,
    pub(crate) properties_visible: bool,
    pub(crate) song_view_mode: SongViewMode,
    pub(crate) active_song_language: String,
    pub(crate) song_title: String,
    pub(crate) song_slug: String,
    pub(crate) song_key: String,
    pub(crate) artist: String,
    pub(crate) editor_text: String,
    pub(crate) create_section_label: String,
    pub(crate) arrangement_sections: Vec<ArrangementSection>,
    pub(crate) arrangement_components: Vec<ArrangementComponent>,
    pub(crate) next_arrangement_component_id: usize,
    pub(crate) pending_component_delete: Option<usize>,
    pub(crate) pending_song_delete: bool,
    pub(crate) pending_ai_format_detect: Option<Vec<String>>,
    pub(crate) pending_pptx_import: Option<PendingPptxImport>,
    pub(crate) pending_audio_tag_import: Option<PendingAudioTagImport>,
    pub(crate) category_manager_open: bool,
    pub(crate) category_manager_new_name: String,
    pub(crate) category_edit_drafts: Vec<(String, String)>,
    pub(crate) pending_category_action: Option<PendingCategoryAction>,
    pub(crate) display_screens: Vec<DisplayScreenConfig>,
    pub(crate) next_display_screen_id: usize,
    pub(crate) new_display_role: DisplayScreenRole,
    pub(crate) live_state: LiveState,
    pub(crate) live_song_source: Option<(PathBuf, Option<String>)>,
    pub(crate) live_server: Option<LiveServerHandle>,
    pub(crate) live_server_error: Option<String>,
    pub(crate) local_network: LocalNetworkInfo,
    pub(crate) server_port_input: String,
    pub(crate) server_public_host_input: String,
    pub(crate) server_audience_max_slots_input: String,
    pub(crate) server_cookie_notice_input: String,
    pub(crate) selected_qr_client: Option<(String, String)>,
    pub(crate) user_store: UserStore,
    pub(crate) signing_key: MasterSigningKey,
    pub(crate) new_user_username: String,
    pub(crate) new_user_display_name: String,
    pub(crate) new_user_pin: String,
    pub(crate) new_user_role: UserRole,
    pub(crate) new_user_max_slots: String,
    pub(crate) user_form_error: Option<String>,
    pub(crate) editing_pin_user_id: Option<String>,
    pub(crate) editing_pin_input: String,
    pub(crate) beamer_window_open: bool,
    pub(crate) beamer_state: Arc<Mutex<BeamerViewportState>>,
    pub(crate) beamer_process: BeamerProcessController,
    pub(crate) modules: Vec<LoadedModule>,
    pub(crate) group_templates: Vec<LoadedGroupTemplate>,
    pub(crate) module_editor_selection: Option<ModuleEditorSelection>,
    pub(crate) selected_module_id: Option<String>,
    pub(crate) module_editor_dirty: bool,
    pub(crate) sessions: Vec<LoadedSession>,
    pub(crate) active_session_id: Option<String>,
    pub(crate) session_name_input: String,
    pub(crate) session_date_input: String,
    pub(crate) session_notes_input: String,
    pub(crate) session_dirty: bool,
    pub(crate) pending_session_delete: Option<String>,
    pub(crate) playlist_items: Vec<PlaylistItem>,
    pub(crate) active_playlist_item_id: Option<usize>,
    pub(crate) next_playlist_item_id: usize,
    pub(crate) editing_playlist_group_id: Option<usize>,
    pub(crate) editing_playlist_group_text: String,
    pub(crate) overlay_channel: Vec<OverlayChannelItem>,
    pub(crate) next_overlay_item_id: usize,
    pub(crate) overlay_panel_collapsed: bool,
    pub(crate) right_panel_split_ratio: f32,
    pub(crate) chat_state: ChatState,
    pub(crate) chat_input: String,
    pub(crate) chat_recipient: ChatRecipient,
    pub(crate) chat_error: Option<String>,
    pub(crate) sidebar_split_ratio: f32,
    pub(crate) song: Song,
    pub(crate) current_song_path: Option<PathBuf>,
    pub(crate) status_message: String,
    saved_slug: String,
    native_dialogs: NativeDialogController,
}

impl ProjectorCraftApp {
    pub(crate) fn new(cc: &CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let settings = AppSettings::load();
        let library_summaries = settings
            .last_library_path
            .as_deref()
            .map(load_library)
            .unwrap_or_default();
        let mut category_catalog = settings
            .last_library_path
            .as_deref()
            .map(CategoryCatalog::load)
            .unwrap_or_default();
        let mut genre_catalog = settings
            .last_library_path
            .as_deref()
            .map(GenreCatalog::load)
            .unwrap_or_default();
        category_catalog.categories = deduplicate_categories(
            &[
                category_catalog.categories,
                library_summaries
                    .iter()
                    .flat_map(|summary| summary.categories.clone())
                    .collect(),
            ]
            .concat(),
        );
        genre_catalog.genres = deduplicate_categories(
            &[
                genre_catalog.genres,
                library_summaries
                    .iter()
                    .flat_map(|summary| summary.genres.clone())
                    .collect(),
            ]
            .concat(),
        );
        let dark_mode = settings.dark_mode;
        let theme = ThemeConfig::for_mode(dark_mode, settings.app_accent);
        let locale = settings
            .language
            .as_deref()
            .and_then(AppLocale::from_code)
            .unwrap_or_else(AppLocale::detect_system);
        let i18n = I18n::new(locale);
        let ready_status = i18n.t("status-ready");
        let control_screen_name = i18n.t("settings-display-role-control");
        let beamer_screen_name = i18n.t("settings-display-role-beamer");
        let mut display_screens = settings.display_screens.clone();
        if let Some(control) = display_screens
            .iter_mut()
            .find(|screen| screen.role == DisplayScreenRole::Control)
        {
            control.name = control_screen_name;
            control.removable = false;
        } else {
            display_screens.insert(
                0,
                DisplayScreenConfig {
                    id: 1,
                    role: DisplayScreenRole::Control,
                    name: control_screen_name,
                    removable: false,
                    inherit_default_style: true,
                    style: PresentationStyle::for_role(DisplayScreenRole::Control, dark_mode),
                },
            );
        }
        if let Some(beamer) = display_screens
            .iter_mut()
            .find(|screen| screen.role == DisplayScreenRole::Beamer)
        {
            beamer.name = beamer_screen_name;
            beamer.removable = false;
        } else {
            let beamer_id = display_screens
                .iter()
                .map(|screen| screen.id)
                .max()
                .unwrap_or(1)
                + 1;
            let insert_pos = display_screens
                .iter()
                .position(|screen| screen.role == DisplayScreenRole::Control)
                .map(|pos| pos + 1)
                .unwrap_or(0);
            display_screens.insert(
                insert_pos,
                DisplayScreenConfig {
                    id: beamer_id,
                    role: DisplayScreenRole::Beamer,
                    name: beamer_screen_name,
                    removable: false,
                    inherit_default_style: false,
                    style: PresentationStyle::for_role(DisplayScreenRole::Beamer, dark_mode),
                },
            );
        }
        let next_display_screen_id = display_screens
            .iter()
            .map(|screen| screen.id)
            .max()
            .unwrap_or(0)
            + 1;
        let modules = settings
            .last_library_path
            .as_deref()
            .map(load_or_seed_modules)
            .unwrap_or_else(|| {
                default_module_presets()
                    .into_iter()
                    .map(|preset| LoadedModule { path: None, preset })
                    .collect()
            });
        let group_templates = settings
            .last_library_path
            .as_deref()
            .map(load_or_seed_group_templates)
            .unwrap_or_else(|| {
                default_group_templates()
                    .into_iter()
                    .map(|template| LoadedGroupTemplate {
                        path: None,
                        template,
                    })
                    .collect()
            });
        let selected_module_id = modules.first().map(|m| m.preset.id.clone());
        let module_editor_selection = selected_module_id
            .clone()
            .map(ModuleEditorSelection::Module)
            .or_else(|| {
                group_templates
                    .first()
                    .map(|g| ModuleEditorSelection::GroupTemplate(g.template.id.clone()))
            });
        let last_song_path = settings.last_song_path.clone();
        let show_start_screen = settings.show_start_screen_on_launch;
        let server_port_input = settings.server_config.port.to_string();
        let server_public_host_input = settings
            .server_config
            .public_host
            .clone()
            .unwrap_or_default();
        let server_audience_max_slots_input = settings
            .server_config
            .audience_max_slots
            .map(|n| n.to_string())
            .unwrap_or_default();
        let server_cookie_notice_input = settings
            .server_config
            .cookie_notice_text
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| i18n.t("settings-users-cookie-notice-default"));
        let user_store = users_store_path()
            .as_deref()
            .map(UserStore::load_from_file)
            .unwrap_or_default();
        let signing_key = MasterSigningKey::load_or_create();
        let mut plugin_registry = PluginRegistry::with_builtins();
        plugin_registry.apply_overrides(&settings.plugin_states, &settings.plugin_routing);
        let team_chat_enabled =
            plugin_registry.is_enabled(&PluginId::from(BUILTIN_ADDON_TEAM_CHAT_ID));
        let chat_state = ChatState::new(team_chat_enabled, settings.regie_display_name.clone());
        let selected_import_plugin = plugin_registry
            .enabled_importers()
            .first()
            .map(|plugin| plugin.manifest().id.clone());
        let font_catalog = SystemFontCatalog::load();
        let ui_font_outcome = apply_ui_typography(
            &cc.egui_ctx,
            &font_catalog,
            settings.ui_font_family.as_deref(),
            settings.ui_font_size,
        );
        let initial_song_language = locale.code().to_owned();
        theme.apply(&cc.egui_ctx);
        let mut app = Self {
            active_mode: RibbonMode::Songs,
            backstage_open: show_start_screen,
            backstage_tab: BackstageTab::Start,
            active_settings_section: SettingsSection::General,
            settings_search: String::new(),
            info_sbom_search: String::new(),
            new_library_parent: None,
            new_library_name: String::new(),
            new_library_error: None,
            plugin_registry,
            selected_import_plugin,
            import_paste_title: String::new(),
            import_paste_text: String::new(),
            last_import_feedback: None,
            selected_export_plugin: None,
            export_pdf_font_mode: PdfFontMode::Proportional,
            export_pdf_show_chords: true,
            last_export_feedback: None,
            pending_import_session: None,
            theme,
            font_catalog,
            ui_font_outcome,
            i18n,
            settings,
            dark_mode,
            search_text: String::new(),
            selected_song: None,
            library_summaries,
            library_revision: 1,
            sidebar_cache: SidebarLibraryCache::default(),
            category_catalog,
            genre_catalog,
            category_input: String::new(),
            genre_input: String::new(),
            category_filter: None,
            language_filter: Vec::new(),
            is_dirty: false,
            properties_visible: true,
            song_view_mode: SongViewMode::SongView,
            active_song_language: initial_song_language,
            song_title: String::new(),
            song_slug: String::new(),
            song_key: "C".to_owned(),
            artist: String::new(),
            editor_text: String::new(),
            create_section_label: "Verse".to_owned(),
            arrangement_sections: Vec::new(),
            arrangement_components: Vec::new(),
            next_arrangement_component_id: 1,
            pending_component_delete: None,
            pending_song_delete: false,
            pending_ai_format_detect: None,
            pending_pptx_import: None,
            pending_audio_tag_import: None,
            category_manager_open: false,
            category_manager_new_name: String::new(),
            category_edit_drafts: Vec::new(),
            pending_category_action: None,
            display_screens,
            next_display_screen_id,
            new_display_role: DisplayScreenRole::Audience,
            live_state: LiveState::default(),
            live_song_source: None,
            live_server: None,
            live_server_error: None,
            local_network: LocalNetworkInfo::detect(),
            server_port_input,
            server_public_host_input,
            server_audience_max_slots_input,
            server_cookie_notice_input,
            selected_qr_client: None,
            user_store,
            signing_key,
            new_user_username: String::new(),
            new_user_display_name: String::new(),
            new_user_pin: String::new(),
            new_user_role: UserRole::Musician,
            new_user_max_slots: String::new(),
            user_form_error: None,
            editing_pin_user_id: None,
            editing_pin_input: String::new(),
            beamer_window_open: false,
            beamer_state: Arc::new(Mutex::new(BeamerViewportState::default())),
            beamer_process: BeamerProcessController::default(),
            modules,
            group_templates,
            module_editor_selection,
            selected_module_id,
            module_editor_dirty: false,
            sessions: Vec::new(),
            active_session_id: None,
            session_name_input: String::new(),
            session_date_input: String::new(),
            session_notes_input: String::new(),
            session_dirty: false,
            pending_session_delete: None,
            playlist_items: Vec::new(),
            active_playlist_item_id: None,
            next_playlist_item_id: 1,
            editing_playlist_group_id: None,
            editing_playlist_group_text: String::new(),
            overlay_channel: Vec::new(),
            next_overlay_item_id: 1,
            overlay_panel_collapsed: false,
            right_panel_split_ratio: 0.45,
            chat_state,
            chat_input: String::new(),
            chat_recipient: ChatRecipient::All,
            chat_error: None,
            sidebar_split_ratio: 0.62,
            song: Song::default(),
            current_song_path: None,
            status_message: ready_status,
            saved_slug: String::new(),
            native_dialogs: NativeDialogController::default(),
        };
        if let Some(path) = last_song_path.filter(|path| path.exists()) {
            app.load_song_file(&path);
        }
        app.refresh_sessions();
        app
    }

    pub(crate) fn set_language(&mut self, locale: AppLocale) {
        self.i18n.set_locale(locale);
        for screen in &mut self.display_screens {
            if screen.role == DisplayScreenRole::Control {
                screen.name = self.i18n.t("settings-display-role-control");
            } else if screen.role == DisplayScreenRole::Beamer {
                screen.name = self.i18n.t("settings-display-role-beamer");
            }
        }
        if self.settings.server_config.cookie_notice_text.is_none() {
            self.server_cookie_notice_input = self.i18n.t("settings-users-cookie-notice-default");
        }
        self.settings.language = Some(locale.code().to_owned());
        self.settings.display_screens = self.display_screens.clone();
        if let Err(error) = self.settings.save() {
            self.status_message =
                self.i18n
                    .t_one("status-settings-save-error", "error", error.to_string());
        } else {
            self.status_message =
                self.i18n
                    .t_one("status-language-changed", "language", locale.native_name());
        }
    }

    pub(crate) fn add_display_screen(&mut self, role: DisplayScreenRole) {
        let same_role_count = self
            .display_screens
            .iter()
            .filter(|screen| screen.role == role)
            .count();
        let id = self.next_display_screen_id;
        self.next_display_screen_id += 1;
        let role_label = self.i18n.t(role.label_key());
        let name = format!("{role_label} {}", same_role_count + 1);
        self.display_screens.push(DisplayScreenConfig {
            id,
            role,
            name: name.clone(),
            removable: true,
            inherit_default_style: false,
            style: PresentationStyle::for_role(role, self.dark_mode),
        });
        self.save_appearance_settings();
        self.status_message = self.i18n.t_one("status-display-added", "name", name);
    }

    pub(crate) fn remove_display_screen(&mut self, screen_id: usize) {
        let Some(index) = self
            .display_screens
            .iter()
            .position(|screen| screen.id == screen_id && screen.removable)
        else {
            return;
        };
        let removed = self.display_screens.remove(index);
        self.save_appearance_settings();
        self.status_message =
            self.i18n
                .t_one("status-display-removed", "name", removed.name);
    }

    pub(crate) fn set_dark_mode(&mut self, enabled: bool, ctx: &egui::Context) {
        self.dark_mode = enabled;
        self.settings.dark_mode = enabled;
        if !self.settings.presentation_style_customized {
            self.settings.presentation_style = PresentationStyle::for_dark_mode(enabled);
        }
        self.theme = ThemeConfig::for_mode(enabled, self.settings.app_accent);
        self.theme.apply(ctx);
        if let Err(error) = self.settings.save() {
            self.status_message =
                self.i18n
                    .t_one("status-settings-save-error", "error", error.to_string());
        }
    }

    pub(crate) fn set_app_accent(&mut self, accent: Option<[u8; 3]>, ctx: &egui::Context) {
        self.settings.app_accent = accent;
        self.theme = ThemeConfig::for_mode(self.dark_mode, accent);
        self.theme.apply(ctx);
        if let Err(error) = self.settings.save() {
            self.status_message =
                self.i18n
                    .t_one("status-settings-save-error", "error", error.to_string());
        }
    }

    pub(crate) fn set_ui_font_family(&mut self, family: Option<String>, ctx: &egui::Context) {
        let normalized = family
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        self.settings.ui_font_family = normalized;
        self.ui_font_outcome = apply_ui_typography(
            ctx,
            &self.font_catalog,
            self.settings.ui_font_family.as_deref(),
            self.settings.ui_font_size,
        );
        self.save_appearance_settings();
    }

    pub(crate) fn set_ui_font_size(&mut self, size: UiFontSize, ctx: &egui::Context) {
        if self.settings.ui_font_size == size {
            return;
        }
        self.settings.ui_font_size = size;
        apply_ui_font_size(ctx, size);
        self.save_appearance_settings();
    }

    pub(crate) fn active_presentation_style(&self) -> PresentationStyle {
        if let Some(control) = self
            .display_screens
            .iter()
            .find(|screen| screen.role == DisplayScreenRole::Control)
        {
            if !control.inherit_default_style {
                return control.style.clone();
            }
        }
        self.settings.presentation_style.clone()
    }

    pub(crate) fn reset_presentation_style(&mut self) {
        self.settings.presentation_style = PresentationStyle::for_dark_mode(self.dark_mode);
        self.settings.presentation_style_customized = false;
        self.save_appearance_settings();
    }

    pub(crate) fn save_appearance_settings(&mut self) {
        self.settings.display_screens = self.display_screens.clone();
        if let Err(error) = self.settings.save() {
            self.status_message =
                self.i18n
                    .t_one("status-settings-save-error", "error", error.to_string());
        }
        self.sync_live_state_to_server();
    }

    pub(crate) fn ensure_active_song_language(&mut self) -> String {
        if self.active_song_language.trim().is_empty() {
            self.active_song_language = if !self.song.default_language.trim().is_empty() {
                self.song.default_language.clone()
            } else if let Some(first) = self.song.languages.keys().next() {
                first.clone()
            } else {
                self.i18n.locale().code().to_owned()
            };
        }
        if self.song.default_language.trim().is_empty() {
            self.song.default_language = self.active_song_language.clone();
        }
        self.active_song_language.clone()
    }

    pub(crate) fn sync_active_language_layer(&mut self) {
        let language = self.ensure_active_song_language();
        let parsed = if self.song_view_mode == SongViewMode::ArrangementEditor {
            let sections = self
                .arrangement_sections
                .iter()
                .map(|section| Section {
                    id: section.id.clone(),
                    section_type: section.section_type.clone(),
                    label: section.label.clone(),
                    chordpro: section.chordpro.clone(),
                })
                .collect::<Vec<_>>();
            lyrics_core::chordpro::ParsedSections {
                arrangement: sections.iter().map(|section| section.id.clone()).collect(),
                sections,
            }
        } else {
            parse_explicit_sections(&self.editor_text)
        };

        let layer = self.song.languages.entry(language.clone()).or_default();
        layer.title = self.song_title.clone();
        layer.sections = parsed.sections;
        if language == self.song.default_language || self.song.musical.default_arrangement.is_empty()
        {
            self.song.musical.default_arrangement = parsed.arrangement;
        }
    }

    pub(crate) fn switch_song_language(&mut self, language_code: &str) {
        if self.active_song_language == language_code {
            return;
        }
        self.sync_active_language_layer();
        self.active_song_language = language_code.to_owned();
        self.load_active_language_layer_into_editor();
        self.status_message = self.i18n.t_one(
            "status-song-language-switched",
            "language",
            language_code.to_ascii_uppercase(),
        );
    }

    pub(crate) fn add_song_language(&mut self, language_code: &str) {
        let code = language_code.trim().to_ascii_lowercase();
        if code.is_empty() {
            return;
        }
        self.sync_active_language_layer();
        if !self.song.languages.contains_key(&code) {
            let template_sections = self
                .song
                .languages
                .get(&self.song.default_language)
                .map(|layer| {
                    layer
                        .sections
                        .iter()
                        .filter(|section| section.section_type != "raw")
                        .map(|section| Section {
                            id: section.id.clone(),
                            section_type: section.section_type.clone(),
                            label: section.label.clone(),
                            chordpro: String::new(),
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            self.song.languages.insert(
                code.clone(),
                LanguageLayer {
                    sections: template_sections,
                    ..LanguageLayer::default()
                },
            );
            self.is_dirty = true;
            self.status_message = self.i18n.t_one(
                "status-song-language-added",
                "language",
                code.to_ascii_uppercase(),
            );
        }
        self.active_song_language = code;
        self.load_active_language_layer_into_editor();
    }

    pub(crate) fn set_default_song_language(&mut self, language_code: &str) {
        if self.song.default_language == language_code {
            return;
        }
        self.song.default_language = language_code.to_owned();
        self.is_dirty = true;
        self.status_message = self.i18n.t_one(
            "status-song-default-language-set",
            "language",
            language_code.to_ascii_uppercase(),
        );
    }

    pub(crate) fn change_active_song_language_code(&mut self, new_code: &str) {
        let target = new_code.trim().to_ascii_lowercase();
        if target.is_empty() {
            return;
        }
        self.sync_active_language_layer();
        let old_code = self.ensure_active_song_language();
        if old_code == target {
            return;
        }
        if self.song.languages.contains_key(&target) {
            self.status_message = self.i18n.t_one(
                "status-song-language-exists",
                "language",
                target.to_ascii_uppercase(),
            );
            return;
        }

        let layer = self.song.languages.remove(&old_code).unwrap_or_default();
        self.song.languages.insert(target.clone(), layer);

        for credit in &mut self.song.metadata.credits {
            if credit
                .language
                .as_deref()
                .is_some_and(|lang| lang.eq_ignore_ascii_case(&old_code))
            {
                credit.language = Some(target.clone());
            }
        }
        if self.song.default_language.eq_ignore_ascii_case(&old_code) {
            self.song.default_language = target.clone();
        }
        self.active_song_language = target.clone();
        self.is_dirty = true;
        let old_upper = old_code.to_ascii_uppercase();
        let new_upper = target.to_ascii_uppercase();
        self.status_message = self.i18n.t_args(
            "status-song-language-changed",
            &[
                ("old", old_upper.as_str().into()),
                ("new", new_upper.as_str().into()),
            ],
        );
    }

    pub(crate) fn add_favorite_language(&mut self, code: &str) {
        let normalized = code.trim().to_ascii_lowercase();
        if normalized.is_empty()
            || self
                .settings
                .favorite_languages
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&normalized))
        {
            return;
        }
        self.settings.favorite_languages.push(normalized);
        self.save_appearance_settings();
    }

    pub(crate) fn remove_favorite_language(&mut self, code: &str) {
        let before = self.settings.favorite_languages.len();
        self.settings
            .favorite_languages
            .retain(|existing| !existing.eq_ignore_ascii_case(code));
        if self.settings.favorite_languages.len() != before {
            self.save_appearance_settings();
        }
    }

    fn load_active_language_layer_into_editor(&mut self) {
        let layer = self
            .song
            .languages
            .get(&self.active_song_language)
            .cloned()
            .unwrap_or_default();
        self.song_title = layer.title;
        self.editor_text = render_sections(&layer.sections);
        self.arrangement_sections = layer
            .sections
            .iter()
            .map(|section| ArrangementSection {
                id: section.id.clone(),
                section_type: section.section_type.clone(),
                label: section.label.clone(),
                chordpro: section.chordpro.clone(),
                component_id: None,
                locked: false,
            })
            .collect();
        self.initialize_arrangement_components();
    }

    pub(crate) fn window_title(&self) -> String {
        match &self.settings.last_library_path {
            Some(path) => format!("{} - {}", APP_NAME, path.display()),
            None => APP_NAME.to_owned(),
        }
    }

    pub(crate) fn set_song_view_mode(&mut self, next_mode: SongViewMode) {
        if self.song_view_mode == next_mode {
            return;
        }
        if self.song_view_mode == SongViewMode::ArrangementEditor {
            self.editor_text = render_sections(
                &self
                    .arrangement_sections
                    .iter()
                    .map(|section| Section {
                        id: section.id.clone(),
                        section_type: section.section_type.clone(),
                        label: section.label.clone(),
                        chordpro: section.chordpro.clone(),
                    })
                    .collect::<Vec<_>>(),
            );
        }
        if next_mode == SongViewMode::ArrangementEditor {
            self.apply_parsed_sections(&parse_explicit_sections(&self.editor_text));
        }
        self.song_view_mode = next_mode;
        self.status_message = match next_mode {
            SongViewMode::SongView => self.i18n.t("status-song-view-activated"),
            SongViewMode::ChordProEditor => self.i18n.t("status-classic-editor-activated"),
            SongViewMode::ArrangementEditor => self.i18n.t("status-arrangement-editor-activated"),
        };
    }

    pub(crate) fn auto_detect_sections(&mut self) {
        let ai_tags = detect_ai_bracket_tags(&self.editor_text);
        if !ai_tags.is_empty() {
            self.pending_ai_format_detect = Some(ai_tags);
            return;
        }
        self.apply_auto_detect_sections(false);
    }

    pub(crate) fn apply_auto_detect_sections(&mut self, allow_ai_bracket_headings: bool) {
        self.pending_ai_format_detect = None;
        let parsed = parse_chordpro_sections_with_options(
            &self.editor_text,
            SectionDetectionOptions {
                allow_ai_bracket_headings,
            },
        );
        self.apply_parsed_sections(&parsed);
        self.editor_text = render_sections(
            &self
                .arrangement_sections
                .iter()
                .map(|section| Section {
                    id: section.id.clone(),
                    section_type: section.section_type.clone(),
                    label: section.label.clone(),
                    chordpro: section.chordpro.clone(),
                })
                .collect::<Vec<_>>(),
        );
        self.is_dirty = true;
        self.status_message = self
            .i18n
            .t_count("status-auto-detected-sections", self.arrangement_sections.len());
    }

    pub(crate) fn create_section_from_selection(
        &mut self,
        range: std::ops::Range<usize>,
        section_type: &str,
        label: &str,
    ) {
        let selected_text = self
            .editor_text
            .chars()
            .skip(range.start)
            .take(range.end.saturating_sub(range.start))
            .collect::<String>();
        let existing = self
            .arrangement_sections
            .iter()
            .map(|section| Section {
                id: section.id.clone(),
                section_type: section.section_type.clone(),
                label: section.label.clone(),
                chordpro: section.chordpro.clone(),
            })
            .collect::<Vec<_>>();
        let created = create_section(section_type, label, &selected_text, &existing);

        let mut chars = self.editor_text.chars().collect::<Vec<_>>();
        if range.start <= chars.len() && range.end <= chars.len() && range.start < range.end {
            let mut replacement = String::new();
            if range.start > 0 && chars[range.start - 1] != '\n' {
                replacement.push('\n');
            }
            replacement.push_str(&created.chordpro);
            if range.end < chars.len() && chars[range.end] != '\n' {
                replacement.push('\n');
            }
            chars.splice(range.start..range.end, replacement.chars());
            self.editor_text = chars.into_iter().collect();
            let parsed = parse_explicit_sections(&self.editor_text);
            self.apply_parsed_sections(&parsed);
            self.is_dirty = true;
            self.status_message =
                self.i18n
                    .t_one("status-created-section", "label", &created.section.label);
        }
    }

    fn apply_parsed_sections(&mut self, parsed: &lyrics_core::chordpro::ParsedSections) {
        self.arrangement_sections = parsed
            .sections
            .iter()
            .map(|section| ArrangementSection {
                id: section.id.clone(),
                section_type: section.section_type.clone(),
                label: section.label.clone(),
                chordpro: section.chordpro.clone(),
                component_id: None,
                locked: false,
            })
            .collect();
        let language = self.ensure_active_song_language();
        if language == self.song.default_language || self.song.musical.default_arrangement.is_empty()
        {
            self.song.musical.default_arrangement = parsed.arrangement.clone();
        }
        self.song.languages.entry(language).or_default().sections = parsed.sections.clone();
        self.initialize_arrangement_components();
    }

    pub(crate) fn initialize_arrangement_components(&mut self) {
        self.arrangement_components =
            Self::build_arrangement_components(&mut self.arrangement_sections);
        self.next_arrangement_component_id = self.arrangement_components.len() + 1;
    }

    pub(crate) fn delete_component_data(
        components: &mut Vec<ArrangementComponent>,
        sections: &mut Vec<ArrangementSection>,
        component_id: usize,
    ) {
        components.retain(|component| component.id != component_id);
        sections.retain(|section| section.component_id != Some(component_id));
    }

    fn build_arrangement_components(
        sections: &mut [ArrangementSection],
    ) -> Vec<ArrangementComponent> {
        let mut components = Vec::new();
        let mut component_ids_by_section = HashMap::new();

        for section in sections {
            let section_key = (
                section.section_type.clone(),
                section.label.clone(),
                section.chordpro.clone(),
            );
            let component_id =
                if let Some(component_id) = component_ids_by_section.get(&section_key) {
                    *component_id
                } else {
                    let component_id = components.len() + 1;
                    component_ids_by_section.insert(section_key, component_id);
                    components.push(ArrangementComponent {
                        id: component_id,
                        section_type: section.section_type.clone(),
                        label: section.label.clone(),
                        chordpro: section.chordpro.clone(),
                        locked: false,
                    });
                    component_id
                };
            section.component_id = Some(component_id);
            section.locked = false;
        }
        components
    }

    pub(crate) fn new_song(&mut self) {
        let default_lang = self.i18n.locale().code().to_owned();
        self.song = Song::default();
        self.song.default_language = default_lang.clone();
        self.active_song_language = default_lang;
        self.current_song_path = None;
        self.song_title.clear();
        self.song_slug.clear();
        self.song_key = "C".to_owned();
        self.saved_slug.clear();
        self.artist.clear();
        self.editor_text.clear();
        self.arrangement_sections.clear();
        self.arrangement_components.clear();
        self.next_arrangement_component_id = 1;
        self.pending_component_delete = None;
        self.pending_song_delete = false;
        self.pending_ai_format_detect = None;
        self.selected_song = None;
        self.is_dirty = false;
        self.status_message = self.i18n.t("status-new-song-created");
    }

    pub(crate) fn open_backstage(&mut self, tab: BackstageTab) {
        self.backstage_open = true;
        self.backstage_tab = tab;
        if tab == BackstageTab::NewLibrary {
            self.new_library_error = None;
        }
    }

    pub(crate) fn close_backstage(&mut self) {
        self.backstage_open = false;
    }

    pub(crate) fn is_native_dialog_open(&self) -> bool {
        self.native_dialogs.is_open()
    }

    pub(crate) fn open_library_folder(&mut self) {
        self.native_dialogs
            .request(NativeDialogRequest::OpenLibraryFolder {
                title: self.i18n.t("file-dialog-open-library"),
            });
    }

    pub(crate) fn open_library_at_path(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.status_message = self.i18n.t_one(
                "status-library-not-found",
                "path",
                path.display().to_string(),
            );
            return;
        }

        let library_changed = self.settings.last_library_path.as_ref() != Some(&path);
        let display_name = library_display_name(&path);
        self.settings.last_library_path = Some(path.clone());
        self.settings
            .record_recent_library(path.clone(), display_name, utc_now_rfc3339_secs());
        let settings_error = self.settings.save().err();
        self.refresh_library();

        if library_changed {
            self.category_filter = None;
            self.language_filter.clear();
            self.search_text.clear();
            let current_in_library = self
                .current_song_path
                .as_ref()
                .is_some_and(|song_path| song_path.starts_with(&path));
            if !current_in_library {
                self.new_song();
                if let Some(first) = self.library_summaries.first().cloned() {
                    self.load_song_file(&first.file_path);
                }
            }
        }

        self.backstage_open = false;
        self.active_mode = RibbonMode::Songs;
        if let Some(error) = settings_error {
            self.status_message =
                self.i18n
                    .t_one("status-settings-save-error", "error", error.to_string());
        }
    }

    pub(crate) fn pick_new_library_parent(&mut self) {
        self.native_dialogs
            .request(NativeDialogRequest::PickNewLibraryParent {
                title: self.i18n.t("file-dialog-select-library-parent"),
            });
    }

    pub(crate) fn create_new_library(&mut self) {
        let Some(parent_dir) = self.new_library_parent.clone() else {
            self.new_library_error = Some(self.i18n.t("backstage-new-error-no-parent"));
            return;
        };
        let now = utc_now_rfc3339_secs();
        match create_library(&parent_dir, &self.new_library_name, &now) {
            Ok((library_path, meta)) => {
                self.new_library_name.clear();
                self.new_library_error = None;
                self.open_library_at_path(library_path);
                self.status_message =
                    self.i18n
                        .t_one("status-library-created", "name", meta.name);
            }
            Err(error) => {
                let message = match error {
                    LibraryCreateError::EmptyName => self.i18n.t("backstage-new-error-empty-name"),
                    LibraryCreateError::InvalidName(name) => {
                        self.i18n
                            .t_one("backstage-new-error-invalid-name", "name", name)
                    }
                    LibraryCreateError::ParentNotFound(path) => self.i18n.t_one(
                        "backstage-new-error-parent-missing",
                        "path",
                        path.display().to_string(),
                    ),
                    LibraryCreateError::AlreadyExists(path) => self.i18n.t_one(
                        "backstage-new-error-already-exists",
                        "path",
                        path.display().to_string(),
                    ),
                    LibraryCreateError::Io(io_err) => self.i18n.t_one(
                        "backstage-new-error-io",
                        "error",
                        io_err.to_string(),
                    ),
                };
                self.new_library_error = Some(message.clone());
                self.status_message = message;
            }
        }
    }

    pub(crate) fn remove_recent_library(&mut self, path: &Path) {
        self.settings.remove_recent_library(path);
        let _ = self.settings.save();
    }

    pub(crate) fn set_plugin_enabled(&mut self, id: &PluginId, enabled: bool) {
        if !self.plugin_registry.set_enabled(id, enabled) {
            return;
        }
        self.settings
            .plugin_states
            .insert(id.as_str().to_owned(), enabled);
        if id.as_str() == BUILTIN_ADDON_TEAM_CHAT_ID {
            self.chat_state.set_plugin_enabled(enabled);
            if let Some(server) = &self.live_server {
                server.set_chat_plugin_enabled(enabled);
            }
        }
        let enabled_importers = self.plugin_registry.enabled_importers();
        let selection_still_valid = self.selected_import_plugin.as_ref().is_some_and(|selected| {
            enabled_importers
                .iter()
                .any(|plugin| plugin.manifest().id == *selected)
        });
        if !selection_still_valid {
            self.selected_import_plugin = enabled_importers
                .first()
                .map(|plugin| plugin.manifest().id.clone());
        }
        self.save_appearance_settings();
    }

    pub(crate) fn set_plugin_routing(&mut self, id: &PluginId, targets: Vec<DisplayTarget>) {
        if !self.plugin_registry.set_routing(id, targets) {
            return;
        }
        if let Some(sanitized) = self.plugin_registry.routing_for(id) {
            self.settings
                .plugin_routing
                .insert(id.as_str().to_owned(), sanitized.to_vec());
        }
        self.save_appearance_settings();
    }

    pub(crate) fn run_selected_import(&mut self) {
        let Some(library_path) = self.settings.last_library_path.clone() else {
            let msg = self.i18n.t("backstage-import-no-library");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let Some(plugin_id) = self.selected_import_plugin.clone() else {
            let msg = self.i18n.t("backstage-import-no-plugins");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let Some(importer) = self.plugin_registry.importer_by_id(&plugin_id) else {
            let msg = self.i18n.t("backstage-import-format-unavailable");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let manifest = importer.manifest();
        let plugin_name = self.i18n.plugin_name(manifest);
        let extensions = manifest.file_extensions.clone();
        self.native_dialogs
            .request(NativeDialogRequest::ImportFiles {
                title: format!("Import: {plugin_name}"),
                filter_name: plugin_name,
                extensions,
                plugin_id,
                library_path,
            });
    }

    fn finish_import_from_paths(
        &mut self,
        plugin_id: &PluginId,
        library_path: &Path,
        paths: &[PathBuf],
    ) {
        if plugin_id.as_str() == BUILTIN_IMPORT_PPTX_ID {
            let mode = self.settings.pptx_first_slide_mode;
            if mode == PptxFirstSlideMode::Ask {
                let first_slide_preview = paths
                    .first()
                    .and_then(|path| fs::read(path).ok())
                    .and_then(|bytes| preview_pptx_first_slide(&bytes).ok().flatten());
                self.pending_pptx_import = Some(PendingPptxImport {
                    library_path: library_path.to_path_buf(),
                    paths: paths.to_vec(),
                    first_slide_preview,
                });
                return;
            }
            self.run_pptx_import_with_mode(library_path, paths, mode);
            return;
        }

        let Some(importer) = self.plugin_registry.importer_by_id(plugin_id) else {
            let msg = self.i18n.t("backstage-import-format-unavailable");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let mut incoming_songs = Vec::new();
        for path in paths {
            let bytes = match fs::read(path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    let msg = self.i18n.t_one(
                        "status-songbookpro-import-error",
                        "error",
                        error.to_string(),
                    );
                    self.last_import_feedback = Some((false, msg.clone()));
                    self.status_message = msg;
                    return;
                }
            };
            let filename = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            match importer.import(&bytes, filename) {
                Ok(mut songs) => incoming_songs.append(&mut songs),
                Err(error) => {
                    let msg = self.i18n.t_one(
                        "status-songbookpro-import-error",
                        "error",
                        error.to_string(),
                    );
                    self.last_import_feedback = Some((false, msg.clone()));
                    self.status_message = msg;
                    return;
                }
            }
        }

        // When importing a single audio/media file while a song is currently open, ask whether
        // to enrich the open song's metadata tags or create a new song in the library.
        if plugin_id.as_str() == BUILTIN_IMPORT_AUDIO_TAGS_ID
            && incoming_songs.len() == 1
            && self.has_open_song_for_tag_merge()
        {
            let filename = paths
                .first()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            self.pending_audio_tag_import = Some(PendingAudioTagImport {
                library_path: library_path.to_path_buf(),
                filename,
                incoming: incoming_songs.remove(0),
            });
            return;
        }

        self.begin_reconciled_import(library_path, incoming_songs);
    }

    pub(crate) fn has_open_song_for_tag_merge(&self) -> bool {
        self.current_song_path.is_some()
            || !self.song_title.trim().is_empty()
            || !self.editor_text.trim().is_empty()
    }

    pub(crate) fn resolve_pending_audio_tag_import(&mut self, action: AudioTagImportAction) {
        let Some(pending) = self.pending_audio_tag_import.take() else {
            return;
        };

        match action {
            AudioTagImportAction::CreateNew => {
                self.begin_reconciled_import(&pending.library_path, vec![pending.incoming]);
            }
            AudioTagImportAction::MergeIntoCurrent => {
                let key_was_empty = self.song.musical.original_key.trim().is_empty()
                    && self.song_key == "C";
                self.sync_editor_to_song();
                if key_was_empty {
                    self.song.musical.original_key.clear();
                }

                let active_lang = self.active_song_language.clone();
                let summary =
                    merge_audio_tags_into_song(&mut self.song, &active_lang, &pending.incoming);

                if self.artist.trim().is_empty() {
                    if let Some(artist_credit) = self
                        .song
                        .metadata
                        .credits
                        .iter()
                        .find(|c| c.role.eq_ignore_ascii_case("artist"))
                    {
                        self.artist = artist_credit.name.clone();
                    }
                }
                if !self.song.musical.original_key.trim().is_empty() {
                    self.song_key = self.song.musical.original_key.clone();
                }
                self.load_active_language_layer_into_editor();
                if self.song_slug.trim().is_empty() {
                    self.song_slug = self.song.slug.clone();
                }

                let song_label = if self.song_title.trim().is_empty() {
                    self.i18n.t("song-untitled")
                } else {
                    self.song_title.clone()
                };

                if summary.fields_updated > 0 {
                    self.is_dirty = true;
                    let msg = self.i18n.t_args(
                        "status-audio-tags-merged",
                        &[
                            ("count", summary.fields_updated.to_string().into()),
                            ("title", song_label.into()),
                        ],
                    );
                    self.last_import_feedback = Some((true, msg.clone()));
                    self.status_message = msg;
                } else {
                    let msg = self.i18n.t_one(
                        "status-audio-tags-no-new-fields",
                        "title",
                        song_label,
                    );
                    self.last_import_feedback = Some((true, msg.clone()));
                    self.status_message = msg;
                }

                self.properties_visible = true;
                self.backstage_open = false;
                self.active_mode = RibbonMode::Songs;
            }
        }
    }

    pub(crate) fn resolve_pending_pptx_import(
        &mut self,
        mode: PptxFirstSlideMode,
        remember: bool,
    ) {
        let Some(pending) = self.pending_pptx_import.take() else {
            return;
        };
        if remember {
            self.set_pptx_first_slide_mode(mode);
        }
        self.run_pptx_import_with_mode(&pending.library_path, &pending.paths, mode);
    }

    pub(crate) fn set_pptx_first_slide_mode(&mut self, mode: PptxFirstSlideMode) {
        self.settings.pptx_first_slide_mode = mode;
        if let Err(error) = self.settings.save() {
            self.status_message = self.i18n.t_one(
                "status-settings-save-error",
                "error",
                error.to_string(),
            );
        }
    }

    fn run_pptx_import_with_mode(
        &mut self,
        library_path: &Path,
        paths: &[PathBuf],
        mode: PptxFirstSlideMode,
    ) {
        let mut incoming_songs = Vec::new();
        for path in paths {
            let bytes = match fs::read(path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    let msg = self.i18n.t_one(
                        "status-songbookpro-import-error",
                        "error",
                        error.to_string(),
                    );
                    self.last_import_feedback = Some((false, msg.clone()));
                    self.status_message = msg;
                    return;
                }
            };
            let filename = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            match import_pptx_bytes_with_mode(&bytes, filename, mode) {
                Ok(mut songs) => incoming_songs.append(&mut songs),
                Err(error) => {
                    let msg = self.i18n.t_one(
                        "status-songbookpro-import-error",
                        "error",
                        error.to_string(),
                    );
                    self.last_import_feedback = Some((false, msg.clone()));
                    self.status_message = msg;
                    return;
                }
            }
        }

        self.begin_reconciled_import(library_path, incoming_songs);
    }

    pub(crate) fn run_pasted_import(&mut self) {
        let Some(library_path) = self.settings.last_library_path.clone() else {
            let msg = self.i18n.t("backstage-import-no-library");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let Some(plugin_id) = self.selected_import_plugin.clone() else {
            let msg = self.i18n.t("backstage-import-no-plugins");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let Some(importer) = self.plugin_registry.importer_by_id(&plugin_id) else {
            let msg = self.i18n.t("backstage-import-format-unavailable");
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        };

        let raw_text = self.import_paste_text.trim().to_owned();
        if raw_text.is_empty() {
            return;
        }

        let explicit_title = self.import_paste_title.trim().to_owned();
        let virtual_filename = if explicit_title.is_empty() {
            "pasted-song.txt".to_owned()
        } else {
            format!("{explicit_title}.txt")
        };

        match importer.import(raw_text.as_bytes(), &virtual_filename) {
            Ok(mut songs) => {
                if !explicit_title.is_empty() {
                    for song in &mut songs {
                        let lang = song.default_language.clone();
                        let layer = song.languages.entry(lang).or_default();
                        if layer.title.trim().is_empty()
                            || layer.title.eq_ignore_ascii_case("Untitled Song")
                            || layer.title.eq_ignore_ascii_case("pasted-song")
                        {
                            layer.title = explicit_title.clone();
                            song.slug = sanitize_slug(&explicit_title);
                        }
                    }
                }
                self.import_paste_title.clear();
                self.import_paste_text.clear();
                self.begin_reconciled_import(&library_path, songs);
            }
            Err(error) => {
                let msg =
                    self.i18n
                        .t_one("status-songbookpro-import-error", "error", error.to_string());
                self.last_import_feedback = Some((false, msg.clone()));
                self.status_message = msg;
            }
        }
    }

    pub(crate) fn mark_library_changed(&mut self) {
        self.library_revision = self.library_revision.wrapping_add(1).max(1);
    }

    pub(crate) fn refresh_library(&mut self) {
        self.library_summaries = self
            .settings
            .last_library_path
            .as_deref()
            .map(load_library)
            .unwrap_or_default();
        self.mark_library_changed();
        let mut category_catalog = self
            .settings
            .last_library_path
            .as_deref()
            .map(CategoryCatalog::load)
            .unwrap_or_default();
        let mut genre_catalog = self
            .settings
            .last_library_path
            .as_deref()
            .map(GenreCatalog::load)
            .unwrap_or_default();
        category_catalog.categories = deduplicate_categories(
            &[
                category_catalog.categories,
                self.library_summaries
                    .iter()
                    .flat_map(|summary| summary.categories.clone())
                    .collect(),
            ]
            .concat(),
        );
        genre_catalog.genres = deduplicate_categories(
            &[
                genre_catalog.genres,
                self.library_summaries
                    .iter()
                    .flat_map(|summary| summary.genres.clone())
                    .collect(),
            ]
            .concat(),
        );
        self.category_catalog = category_catalog;
        self.genre_catalog = genre_catalog;
        let available_langs = available_library_languages(&self.library_summaries);
        self.language_filter.retain(|selected| {
            available_langs
                .iter()
                .any(|available| available.eq_ignore_ascii_case(selected))
        });
        if self.library_summaries.is_empty() {
            self.status_message = self.i18n.t("status-library-empty");
        } else {
            self.status_message = self
                .i18n
                .t_count("status-library-loaded", self.library_summaries.len());
        }
        self.sync_library_to_server();
        if let Some(server) = &self.live_server {
            server.update_library_root(self.settings.last_library_path.clone());
        }
        self.refresh_modules();
        self.refresh_group_templates();
        self.refresh_sessions();
    }

    pub(crate) fn refresh_modules(&mut self) {
        self.modules = self
            .settings
            .last_library_path
            .as_deref()
            .map(load_or_seed_modules)
            .unwrap_or_else(|| {
                default_module_presets()
                    .into_iter()
                    .map(|preset| LoadedModule { path: None, preset })
                    .collect()
            });
        let valid = self
            .selected_module_id
            .as_ref()
            .is_some_and(|id| self.modules.iter().any(|m| m.preset.id == *id));
        if !valid {
            self.selected_module_id = self.modules.first().map(|m| m.preset.id.clone());
        }
        if let Some(ModuleEditorSelection::Module(id)) = &self.module_editor_selection {
            if !self.modules.iter().any(|m| m.preset.id == *id) {
                self.module_editor_selection = self
                    .selected_module_id
                    .clone()
                    .map(ModuleEditorSelection::Module);
            }
        }
        self.module_editor_dirty = false;
    }

    pub(crate) fn refresh_group_templates(&mut self) {
        self.group_templates = self
            .settings
            .last_library_path
            .as_deref()
            .map(load_or_seed_group_templates)
            .unwrap_or_else(|| {
                default_group_templates()
                    .into_iter()
                    .map(|template| LoadedGroupTemplate {
                        path: None,
                        template,
                    })
                    .collect()
            });
        if let Some(ModuleEditorSelection::GroupTemplate(id)) = &self.module_editor_selection {
            if !self.group_templates.iter().any(|g| g.template.id == *id) {
                self.module_editor_selection = self
                    .group_templates
                    .first()
                    .map(|g| ModuleEditorSelection::GroupTemplate(g.template.id.clone()))
                    .or_else(|| {
                        self.modules
                            .first()
                            .map(|m| ModuleEditorSelection::Module(m.preset.id.clone()))
                    });
            }
        }
    }

    pub(crate) fn group_template_by_id(&self, id: &str) -> Option<&GroupTemplate> {
        self.group_templates
            .iter()
            .find(|entry| entry.template.id == id)
            .map(|entry| &entry.template)
    }

    pub(crate) fn create_new_group_template(&mut self) {
        let name = self.i18n.t("group-template-new-default-name");
        let template = GroupTemplate::new(name);
        let id = template.id.clone();
        self.group_templates.push(LoadedGroupTemplate {
            path: None,
            template,
        });
        self.module_editor_selection = Some(ModuleEditorSelection::GroupTemplate(id));
        self.module_editor_dirty = true;
    }

    pub(crate) fn duplicate_selected_group_template(&mut self) {
        let Some(ModuleEditorSelection::GroupTemplate(selected_id)) =
            self.module_editor_selection.clone()
        else {
            return;
        };
        let Some(original) = self
            .group_templates
            .iter()
            .find(|g| g.template.id == selected_id)
            .map(|g| g.template.clone())
        else {
            return;
        };
        let copy_suffix = self.i18n.t("module-copy-suffix");
        let duplicated = original.duplicated(&copy_suffix);
        let new_id = duplicated.id.clone();
        let saved_path = self
            .settings
            .last_library_path
            .as_deref()
            .and_then(|root| save_group_template(root, &duplicated, None).ok());
        self.group_templates.push(LoadedGroupTemplate {
            path: saved_path,
            template: duplicated,
        });
        self.module_editor_selection = Some(ModuleEditorSelection::GroupTemplate(new_id));
        self.module_editor_dirty = false;
        self.status_message = self.i18n.t("status-group-template-duplicated");
    }

    pub(crate) fn save_selected_group_template(&mut self) {
        let Some(ModuleEditorSelection::GroupTemplate(selected_id)) =
            self.module_editor_selection.clone()
        else {
            return;
        };
        let Some(index) = self
            .group_templates
            .iter()
            .position(|g| g.template.id == selected_id)
        else {
            return;
        };
        let Some(library_root) = self.settings.last_library_path.clone() else {
            self.status_message = self.i18n.t("status-save-no-library");
            return;
        };
        let previous_path = self.group_templates[index].path.clone();
        let template = self.group_templates[index].template.clone();
        match save_group_template(&library_root, &template, previous_path.as_deref()) {
            Ok(saved_path) => {
                self.group_templates[index].path = Some(saved_path);
                self.group_templates[index].template.slug = Some(template.effective_slug());
                self.module_editor_dirty = false;
                self.refresh_active_item_background();
                self.status_message =
                    self.i18n
                        .t_one("status-group-template-saved", "name", &template.name);
            }
            Err(error) => {
                self.status_message = self.i18n.t_one(
                    "status-group-template-save-error",
                    "error",
                    error.to_string(),
                );
            }
        }
    }

    pub(crate) fn delete_selected_group_template(&mut self) {
        let Some(ModuleEditorSelection::GroupTemplate(selected_id)) =
            self.module_editor_selection.clone()
        else {
            return;
        };
        let Some(index) = self
            .group_templates
            .iter()
            .position(|g| g.template.id == selected_id)
        else {
            return;
        };
        let removed = self.group_templates.remove(index);
        if let Some(path) = removed.path.as_deref() {
            let _ = delete_group_template(path);
        }
        for item in &mut self.playlist_items {
            if let PlaylistItemKind::GroupHeader { template_id, .. } = &mut item.kind {
                if template_id.as_deref() == Some(selected_id.as_str()) {
                    *template_id = None;
                }
            }
        }
        self.module_editor_selection = self
            .group_templates
            .first()
            .map(|g| ModuleEditorSelection::GroupTemplate(g.template.id.clone()))
            .or_else(|| {
                self.modules
                    .first()
                    .map(|m| ModuleEditorSelection::Module(m.preset.id.clone()))
            });
        self.module_editor_dirty = false;
        self.refresh_active_item_background();
        self.status_message =
            self.i18n
                .t_one("status-group-template-deleted", "name", &removed.template.name);
    }

    pub(crate) fn pick_group_template_background_image(&mut self, template_id: String) {
        if self.settings.last_library_path.is_none() {
            self.status_message = self.i18n.t("status-save-no-library");
            return;
        }
        self.native_dialogs
            .request(NativeDialogRequest::PickBackgroundImage {
                title: self.i18n.t("file-dialog-pick-bg-image"),
                filter_name: self.i18n.t("file-dialog-filter-images"),
                template_id,
            });
    }

    pub(crate) fn pick_module_media_file(&mut self, module_id: String, is_image: bool) {
        if self.settings.last_library_path.is_none() {
            self.status_message = self.i18n.t("status-save-no-library");
            return;
        }
        let (title, filter_name, extensions) = if is_image {
            (
                self.i18n.t("file-dialog-pick-content-image"),
                self.i18n.t("file-dialog-filter-images"),
                SUPPORTED_IMAGE_EXTENSIONS
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            )
        } else {
            (
                self.i18n.t("file-dialog-pick-av-media"),
                self.i18n.t("file-dialog-filter-av"),
                SUPPORTED_AV_EXTENSIONS
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            )
        };
        self.native_dialogs
            .request(NativeDialogRequest::PickModuleMediaFile {
                title,
                filter_name,
                extensions,
                module_id,
            });
    }

    pub(crate) fn create_new_module(&mut self) {
        let name = self.i18n.t("module-new-default-name");
        let preset = ModulePreset::new(name, BUILTIN_ADDON_INFOBOX_ID, PluginKind::DisplayAddon);
        let id = preset.id.clone();
        self.modules.push(LoadedModule { path: None, preset });
        self.selected_module_id = Some(id.clone());
        self.module_editor_selection = Some(ModuleEditorSelection::Module(id));
        self.module_editor_dirty = true;
        self.status_message = self.i18n.t("status-module-created");
    }

    pub(crate) fn duplicate_selected_module(&mut self) {
        let Some(selected_id) = self.selected_module_id.clone() else {
            return;
        };
        let Some(original) = self
            .modules
            .iter()
            .find(|m| m.preset.id == selected_id)
            .map(|m| m.preset.clone())
        else {
            return;
        };
        let copy_suffix = self.i18n.t("module-copy-suffix");
        let duplicated = original.duplicated(&copy_suffix);
        let new_id = duplicated.id.clone();
        let saved_path = self
            .settings
            .last_library_path
            .as_deref()
            .and_then(|root| save_module(root, &duplicated, None).ok());
        self.modules.push(LoadedModule {
            path: saved_path,
            preset: duplicated,
        });
        self.selected_module_id = Some(new_id.clone());
        self.module_editor_selection = Some(ModuleEditorSelection::Module(new_id));
        self.module_editor_dirty = false;
        self.status_message = self.i18n.t("status-module-duplicated");
    }

    pub(crate) fn save_selected_module(&mut self) {
        let Some(selected_id) = self.selected_module_id.clone() else {
            return;
        };
        let Some(index) = self.modules.iter().position(|m| m.preset.id == selected_id) else {
            return;
        };
        let Some(library_root) = self.settings.last_library_path.clone() else {
            self.status_message = self.i18n.t("status-save-no-library");
            return;
        };
        let previous_path = self.modules[index].path.clone();
        let preset = self.modules[index].preset.clone();
        match save_module(&library_root, &preset, previous_path.as_deref()) {
            Ok(saved_path) => {
                self.modules[index].path = Some(saved_path);
                self.modules[index].preset.slug = Some(preset.effective_slug());
                self.module_editor_dirty = false;
                self.sync_active_overlays_to_live();
                self.status_message =
                    self.i18n
                        .t_one("status-module-saved", "name", &preset.name);
            }
            Err(error) => {
                self.status_message =
                    self.i18n
                        .t_one("status-module-save-error", "error", error.to_string());
            }
        }
    }

    pub(crate) fn delete_selected_module(&mut self) {
        let Some(selected_id) = self.selected_module_id.clone() else {
            return;
        };
        let Some(index) = self.modules.iter().position(|m| m.preset.id == selected_id) else {
            return;
        };
        let removed = self.modules.remove(index);
        if let Some(path) = removed.path.as_deref() {
            let _ = delete_module(path);
        }
        self.overlay_channel
            .retain(|item| item.module_id != selected_id);
        self.playlist_items.retain(|item| match &item.kind {
            PlaylistItemKind::ContentModule { module_id } => module_id != &selected_id,
            PlaylistItemKind::Song { .. } | PlaylistItemKind::GroupHeader { .. } => true,
        });
        self.selected_module_id = self.modules.first().map(|m| m.preset.id.clone());
        self.module_editor_selection = self
            .selected_module_id
            .clone()
            .map(ModuleEditorSelection::Module)
            .or_else(|| {
                self.group_templates
                    .first()
                    .map(|g| ModuleEditorSelection::GroupTemplate(g.template.id.clone()))
            });
        self.module_editor_dirty = false;
        self.sync_active_overlays_to_live();
        self.status_message =
            self.i18n
                .t_one("status-module-deleted", "name", &removed.preset.name);
    }

    fn playlist_items_to_session_items(&self) -> Vec<SessionItem> {
        let root = self.settings.last_library_path.as_deref();
        self.playlist_items
            .iter()
            .map(|item| match &item.kind {
                PlaylistItemKind::Song { path, language } => SessionItem::Song {
                    song_path: to_portable_song_path(root, path),
                    title: item.title.clone(),
                    language: language.clone(),
                },
                PlaylistItemKind::ContentModule { module_id } => SessionItem::ContentModule {
                    module_id: module_id.clone(),
                    title: item.title.clone(),
                },
                PlaylistItemKind::GroupHeader {
                    collapsed,
                    template_id,
                } => SessionItem::GroupHeader {
                    title: item.title.clone(),
                    template_id: template_id.clone(),
                    collapsed: *collapsed,
                },
            })
            .collect()
    }

    fn load_session_into_playlist(&mut self, session: &SessionFile) {
        let root = self.settings.last_library_path.as_deref();
        let mut items = Vec::with_capacity(session.items.len());
        for entry in &session.items {
            let id = self.next_playlist_item_id;
            self.next_playlist_item_id += 1;
            match entry {
                SessionItem::Song {
                    song_path,
                    title,
                    language,
                } => {
                    items.push(PlaylistItem {
                        id,
                        title: title.clone(),
                        kind: PlaylistItemKind::Song {
                            path: resolve_portable_song_path(root, song_path),
                            language: language.clone(),
                        },
                    });
                }
                SessionItem::ContentModule { module_id, title } => {
                    items.push(PlaylistItem {
                        id,
                        title: title.clone(),
                        kind: PlaylistItemKind::ContentModule {
                            module_id: module_id.clone(),
                        },
                    });
                }
                SessionItem::GroupHeader {
                    title,
                    template_id,
                    collapsed,
                } => {
                    items.push(PlaylistItem {
                        id,
                        title: title.clone(),
                        kind: PlaylistItemKind::GroupHeader {
                            collapsed: *collapsed,
                            template_id: template_id.clone(),
                        },
                    });
                }
            }
        }
        self.playlist_items = items;
        self.active_playlist_item_id = None;
        self.active_session_id = Some(session.id.clone());
        self.session_name_input = session.name.clone();
        self.session_date_input = session.date.clone();
        self.session_notes_input = session.notes.clone();
        self.session_dirty = false;
    }

    pub(crate) fn refresh_sessions(&mut self) {
        let loaded = self
            .settings
            .last_library_path
            .as_deref()
            .map(load_sessions)
            .unwrap_or_default();
        self.sessions = loaded;

        if self.sessions.is_empty() {
            let default_name = self.i18n.t("session-default-name");
            let now = utc_now_rfc3339_secs();
            let starter = SessionFile::new(default_name, &now);
            let saved_path = self
                .settings
                .last_library_path
                .as_deref()
                .and_then(|root| save_session(root, &starter, None).ok());
            self.sessions.push(LoadedSession {
                path: saved_path,
                session: starter.clone(),
            });
            self.load_session_into_playlist(&starter);
            return;
        }

        let target = self
            .active_session_id
            .as_deref()
            .or(self.settings.last_session_id.as_deref())
            .and_then(|id| self.sessions.iter().find(|s| s.session.id == id))
            .or_else(|| self.sessions.first())
            .map(|s| s.session.clone());

        if let Some(session) = target {
            self.load_session_into_playlist(&session);
        }
    }

    pub(crate) fn mark_session_dirty_and_sync(&mut self) {
        self.session_dirty = true;
        let items = self.playlist_items_to_session_items();
        let now = utc_now_rfc3339_secs();
        if let Some(active_id) = self.active_session_id.clone() {
            if let Some(entry) = self.sessions.iter_mut().find(|s| s.session.id == active_id) {
                let clean_name = self.session_name_input.trim();
                if !clean_name.is_empty() {
                    entry.session.name = clean_name.to_owned();
                }
                entry.session.date = self.session_date_input.trim().to_owned();
                entry.session.notes = self.session_notes_input.clone();
                entry.session.items = items;
                entry.session.updated_at = now;
                if let Some(root) = self.settings.last_library_path.clone() {
                    let prev = entry.path.clone();
                    if let Ok(saved) = save_session(&root, &entry.session, prev.as_deref()) {
                        entry.path = Some(saved);
                        self.session_dirty = false;
                    }
                }
            }
        }
    }

    pub(crate) fn save_active_session(&mut self) {
        let Some(active_id) = self.active_session_id.clone() else {
            return;
        };
        let Some(library_root) = self.settings.last_library_path.clone() else {
            self.status_message = self.i18n.t("status-save-no-library");
            return;
        };
        let items = self.playlist_items_to_session_items();
        let now = utc_now_rfc3339_secs();
        let Some(idx) = self.sessions.iter().position(|s| s.session.id == active_id) else {
            return;
        };
        let clean_name = self.session_name_input.trim();
        if !clean_name.is_empty() {
            self.sessions[idx].session.name = clean_name.to_owned();
        }
        self.sessions[idx].session.date = self.session_date_input.trim().to_owned();
        self.sessions[idx].session.notes = self.session_notes_input.clone();
        self.sessions[idx].session.items = items;
        self.sessions[idx].session.updated_at = now;

        let prev_path = self.sessions[idx].path.clone();
        let snapshot = self.sessions[idx].session.clone();
        match save_session(&library_root, &snapshot, prev_path.as_deref()) {
            Ok(saved_path) => {
                self.sessions[idx].path = Some(saved_path);
                self.sessions[idx].session.slug = Some(snapshot.effective_slug());
                self.session_dirty = false;
                self.sessions.sort_by(|a, b| {
                    a.session
                        .name
                        .to_lowercase()
                        .cmp(&b.session.name.to_lowercase())
                        .then_with(|| a.session.id.cmp(&b.session.id))
                });
                self.settings.last_session_id = Some(active_id);
                let _ = self.settings.save();
                self.status_message =
                    self.i18n
                        .t_one("status-session-saved", "name", &snapshot.name);
            }
            Err(error) => {
                self.status_message =
                    self.i18n
                        .t_one("status-session-save-error", "error", error.to_string());
            }
        }
    }

    /// Switches the active prepared session without interrupting the currently running `LiveState`.
    pub(crate) fn select_session(&mut self, session_id: &str) {
        if self.active_session_id.as_deref() == Some(session_id) {
            return;
        }
        if self.session_dirty {
            self.mark_session_dirty_and_sync();
        }
        let Some(target) = self
            .sessions
            .iter()
            .find(|s| s.session.id == session_id)
            .map(|s| s.session.clone())
        else {
            return;
        };
        self.load_session_into_playlist(&target);
        self.settings.last_session_id = Some(target.id.clone());
        let _ = self.settings.save();
        self.status_message = self
            .i18n
            .t_one("status-session-switched", "name", &target.name);
    }

    pub(crate) fn create_new_session(&mut self, name_override: Option<String>) {
        if self.session_dirty {
            self.mark_session_dirty_and_sync();
        }
        let base_name = name_override
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.i18n.t("session-new-default-name"));
        let now = utc_now_rfc3339_secs();
        let new_session = SessionFile::new(base_name, &now);
        let saved_path = self
            .settings
            .last_library_path
            .as_deref()
            .and_then(|root| save_session(root, &new_session, None).ok());
        let created_name = new_session.name.clone();
        self.sessions.push(LoadedSession {
            path: saved_path,
            session: new_session.clone(),
        });
        self.sessions.sort_by(|a, b| {
            a.session
                .name
                .to_lowercase()
                .cmp(&b.session.name.to_lowercase())
                .then_with(|| a.session.id.cmp(&b.session.id))
        });
        self.load_session_into_playlist(&new_session);
        self.settings.last_session_id = Some(new_session.id);
        let _ = self.settings.save();
        self.status_message =
            self.i18n
                .t_one("status-session-created", "name", &created_name);
    }

    pub(crate) fn duplicate_active_session(&mut self) {
        self.mark_session_dirty_and_sync();
        let Some(active_id) = self.active_session_id.clone() else {
            return;
        };
        let Some(original) = self
            .sessions
            .iter()
            .find(|s| s.session.id == active_id)
            .map(|s| s.session.clone())
        else {
            return;
        };
        let copy_suffix = self.i18n.t("module-copy-suffix");
        let now = utc_now_rfc3339_secs();
        let duplicated = original.duplicated(&copy_suffix, &now);
        let saved_path = self
            .settings
            .last_library_path
            .as_deref()
            .and_then(|root| save_session(root, &duplicated, None).ok());
        let dup_name = duplicated.name.clone();
        self.sessions.push(LoadedSession {
            path: saved_path,
            session: duplicated.clone(),
        });
        self.sessions.sort_by(|a, b| {
            a.session
                .name
                .to_lowercase()
                .cmp(&b.session.name.to_lowercase())
                .then_with(|| a.session.id.cmp(&b.session.id))
        });
        self.load_session_into_playlist(&duplicated);
        self.settings.last_session_id = Some(duplicated.id);
        let _ = self.settings.save();
        self.status_message =
            self.i18n
                .t_one("status-session-duplicated", "name", &dup_name);
    }

    pub(crate) fn request_delete_active_session(&mut self) {
        let Some(active_id) = self.active_session_id.clone() else {
            return;
        };
        if self.playlist_items.is_empty() {
            self.delete_session_by_id(&active_id);
        } else {
            self.pending_session_delete = Some(active_id);
        }
    }

    pub(crate) fn delete_session_by_id(&mut self, session_id: &str) {
        self.pending_session_delete = None;
        let Some(idx) = self.sessions.iter().position(|s| s.session.id == session_id) else {
            return;
        };
        let removed = self.sessions.remove(idx);
        if let Some(path) = removed.path.as_deref() {
            let _ = delete_session(path);
        }
        if self.sessions.is_empty() {
            let default_name = self.i18n.t("session-default-name");
            let now = utc_now_rfc3339_secs();
            let starter = SessionFile::new(default_name, &now);
            let saved_path = self
                .settings
                .last_library_path
                .as_deref()
                .and_then(|root| save_session(root, &starter, None).ok());
            self.sessions.push(LoadedSession {
                path: saved_path,
                session: starter.clone(),
            });
            self.load_session_into_playlist(&starter);
        } else if self.active_session_id.as_deref() == Some(session_id) {
            let next = self.sessions[0].session.clone();
            self.load_session_into_playlist(&next);
        }
        self.settings.last_session_id = self.active_session_id.clone();
        let _ = self.settings.save();
        self.status_message = self
            .i18n
            .t_one("status-session-deleted", "name", &removed.session.name);
    }

    pub(crate) fn add_song_to_playlist(&mut self, path: PathBuf, title: String, language: String) {
        let id = self.next_playlist_item_id;
        self.next_playlist_item_id += 1;
        self.playlist_items.push(PlaylistItem {
            id,
            title,
            kind: PlaylistItemKind::Song { path, language },
        });
        self.mark_session_dirty_and_sync();
    }

    pub(crate) fn add_content_module_to_playlist(&mut self, module_id: String) {
        let Some(preset) = self
            .modules
            .iter()
            .find(|m| m.preset.id == module_id && m.preset.kind == PluginKind::Content)
            .map(|m| m.preset.clone())
        else {
            return;
        };
        let id = self.next_playlist_item_id;
        self.next_playlist_item_id += 1;
        self.playlist_items.push(PlaylistItem {
            id,
            title: preset.name,
            kind: PlaylistItemKind::ContentModule { module_id },
        });
        self.mark_session_dirty_and_sync();
    }

    pub(crate) fn add_playlist_group_header(
        &mut self,
        title: impl Into<String>,
        template_id: Option<String>,
    ) -> usize {
        let id = self.next_playlist_item_id;
        self.next_playlist_item_id += 1;
        let label = title.into();
        let clean = if label.trim().is_empty() {
            self.i18n.t("playlist-group-default-name")
        } else {
            label.trim().to_owned()
        };
        self.playlist_items.push(PlaylistItem {
            id,
            title: clean,
            kind: PlaylistItemKind::GroupHeader {
                collapsed: false,
                template_id,
            },
        });
        self.mark_session_dirty_and_sync();
        id
    }

    pub(crate) fn toggle_playlist_group_collapsed(&mut self, group_id: usize) {
        if let Some(item) = self.playlist_items.iter_mut().find(|i| i.id == group_id) {
            if let PlaylistItemKind::GroupHeader { collapsed, .. } = &mut item.kind {
                *collapsed = !*collapsed;
            }
        }
        self.mark_session_dirty_and_sync();
    }

    pub(crate) fn rename_playlist_group_header(&mut self, group_id: usize, new_title: &str) {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(item) = self.playlist_items.iter_mut().find(|i| i.id == group_id) {
            if matches!(item.kind, PlaylistItemKind::GroupHeader { .. }) {
                item.title = trimmed.to_owned();
            }
        }
        self.mark_session_dirty_and_sync();
    }

    pub(crate) fn set_playlist_group_template(
        &mut self,
        group_id: usize,
        new_template_id: Option<String>,
    ) {
        if let Some(item) = self.playlist_items.iter_mut().find(|i| i.id == group_id) {
            if let PlaylistItemKind::GroupHeader { template_id, .. } = &mut item.kind {
                *template_id = new_template_id;
            }
        }
        self.mark_session_dirty_and_sync();
        self.refresh_active_item_background();
    }

    pub(crate) fn reorder_playlist_item(&mut self, from: usize, to: usize) {
        if from >= self.playlist_items.len() || to >= self.playlist_items.len() || from == to {
            return;
        }
        let item = self.playlist_items.remove(from);
        self.playlist_items.insert(to, item);
        self.mark_session_dirty_and_sync();
        self.refresh_active_item_background();
    }

    pub(crate) fn resolve_enclosing_group_template_id(&self, item_id: usize) -> Option<String> {
        enclosing_group_template_id(&self.playlist_items, item_id)
    }

    fn resolve_projector_background_for_playlist_item(
        &self,
        item_id: usize,
    ) -> Option<lyrics_core::live::ProjectorBackground> {
        let inherited = self
            .resolve_enclosing_group_template_id(item_id)
            .and_then(|tid| self.group_template_by_id(&tid))
            .and_then(GroupTemplate::to_projector_background);

        let item = self.playlist_items.iter().find(|i| i.id == item_id)?;
        match &item.kind {
            PlaylistItemKind::Song { .. } => inherited,
            PlaylistItemKind::ContentModule { module_id } => self
                .modules
                .iter()
                .find(|m| m.preset.id == *module_id)
                .and_then(|m| m.preset.resolve_projector_background(inherited)),
            PlaylistItemKind::GroupHeader { .. } => None,
        }
    }

    pub(crate) fn refresh_active_item_background(&mut self) {
        let Some(active_id) = self.active_playlist_item_id else {
            return;
        };
        let next_bg = self.resolve_projector_background_for_playlist_item(active_id);
        if self.live_state.projector_background != next_bg {
            self.live_state.projector_background = next_bg;
            self.sync_live_state_to_server();
        }
    }

    pub(crate) fn activate_playlist_item(&mut self, item_id: usize) {
        let Some(item) = self
            .playlist_items
            .iter()
            .find(|item| item.id == item_id)
            .cloned()
        else {
            return;
        };
        if !item.kind.is_playable() {
            return;
        }
        let resolved_bg = self.resolve_projector_background_for_playlist_item(item_id);
        self.active_playlist_item_id = Some(item_id);
        match item.kind {
            PlaylistItemKind::Song { path, language } => {
                self.live_state.active_content = None;
                self.live_state.projector_background = resolved_bg;
                let lang = (!language.is_empty()).then_some(language.as_str());
                self.push_library_song_to_live(&path, lang);
            }
            PlaylistItemKind::ContentModule { module_id } => {
                if let Some(preset) = self
                    .modules
                    .iter()
                    .find(|m| m.preset.id == module_id)
                    .map(|m| m.preset.clone())
                {
                    self.live_song_source = None;
                    self.live_state.active_song_id = None;
                    self.live_state.title = preset.name.clone();
                    self.live_state.lines.clear();
                    self.live_state.sections.clear();
                    self.live_state.current_section_index = None;
                    self.live_state.full_chordpro = None;
                    self.live_state.active_content = Some(preset.to_content_descriptor());
                    self.live_state.projector_background = resolved_bg;
                    self.live_state.clear_text = false;
                    self.sync_live_state_to_server();
                    self.status_message =
                        self.i18n
                            .t_one("status-live-song-pushed", "title", &preset.name);
                }
            }
            PlaylistItemKind::GroupHeader { .. } => {}
        }
    }

    pub(crate) fn add_addon_module_to_overlay_channel(&mut self, module_id: String) {
        let Some(preset) = self
            .modules
            .iter()
            .find(|m| m.preset.id == module_id && m.preset.kind == PluginKind::DisplayAddon)
            .map(|m| m.preset.clone())
        else {
            return;
        };
        let id = self.next_overlay_item_id;
        self.next_overlay_item_id += 1;
        let initial_text = preset.default_text.unwrap_or_default();
        self.overlay_channel.push(OverlayChannelItem {
            id,
            module_id,
            active: false,
            live_text: initial_text.clone(),
            draft_text: initial_text,
            activated_target_iso: None,
        });
        self.overlay_panel_collapsed = false;
    }

    fn compute_countdown_target_iso(&self, preset: &ModulePreset) -> Option<(String, bool)> {
        if preset
            .config_json
            .get("mode")
            .and_then(serde_json::Value::as_str)
            != Some("countdown")
        {
            return None;
        }
        let countdown_type = preset
            .config_json
            .get("countdown_type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("duration");
        if countdown_type == "target_time" {
            let target_str = preset
                .config_json
                .get("target_time")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("10:00:00");
            if let Some((target_utc, remaining_secs)) = resolve_target_time_today(target_str) {
                return Some((utc_rfc3339_secs(target_utc), remaining_secs <= 0));
            }
        }
        let secs = preset
            .config_json
            .get("duration_seconds")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(300)
            .clamp(5, 86_400);
        Some((utc_rfc3339_secs(Utc::now() + chrono::Duration::seconds(secs)), false))
    }

    fn preset_auto_advances_on_expire(&self, module_id: &str) -> bool {
        self.modules
            .iter()
            .find(|m| m.preset.id == module_id)
            .and_then(|m| m.preset.config_json.get("auto_advance_on_expire"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    fn activate_overlay_index_with_skip(&mut self, start_idx: usize) {
        let len = self.overlay_channel.len();
        let mut idx = start_idx;
        let mut hops = 0;
        while idx < len && hops < len {
            hops += 1;
            let module_id = self.overlay_channel[idx].module_id.clone();
            let preset = self
                .modules
                .iter()
                .find(|m| m.preset.id == module_id)
                .map(|m| m.preset.clone());
            let target_info = preset
                .as_ref()
                .and_then(|p| self.compute_countdown_target_iso(p));
            let auto_advance = self.preset_auto_advances_on_expire(&module_id);

            if let Some((target_iso, already_expired)) = target_info {
                if already_expired && auto_advance {
                    self.overlay_channel[idx].active = false;
                    self.overlay_channel[idx].activated_target_iso = None;
                    idx += 1;
                    continue;
                }
                self.overlay_channel[idx].active = true;
                self.overlay_channel[idx].live_text = self.overlay_channel[idx].draft_text.clone();
                self.overlay_channel[idx].activated_target_iso = Some(target_iso);
                return;
            } else {
                self.overlay_channel[idx].active = true;
                self.overlay_channel[idx].live_text = self.overlay_channel[idx].draft_text.clone();
                self.overlay_channel[idx].activated_target_iso = None;
                return;
            }
        }
        // Reached end of overlay channel after skipping expired target-time module(s):
        // advance to the next playlist item if one is available.
        self.advance_to_next_playlist_item();
    }

    fn advance_to_next_playlist_item(&mut self) {
        if self.playlist_items.is_empty() {
            return;
        }
        let next_id = next_playable_playlist_item_id(
            &self.playlist_items,
            self.active_playlist_item_id,
        );
        if let Some(id) = next_id {
            self.activate_playlist_item(id);
        }
    }

    pub(crate) fn check_expired_countdown_overlays(&mut self) {
        let now = Utc::now();
        let expired_idx = self
            .overlay_channel
            .iter()
            .enumerate()
            .find_map(|(idx, item)| {
                if !item.active {
                    return None;
                }
                let target_iso = item.activated_target_iso.as_deref()?;
                if !self.preset_auto_advances_on_expire(&item.module_id) {
                    return None;
                }
                let target = chrono::DateTime::parse_from_rfc3339(target_iso)
                    .ok()?
                    .with_timezone(&Utc);
                (now >= target).then_some(idx)
            });

        if let Some(idx) = expired_idx {
            self.overlay_channel[idx].active = false;
            self.overlay_channel[idx].activated_target_iso = None;
            if idx + 1 < self.overlay_channel.len() {
                self.activate_overlay_index_with_skip(idx + 1);
            } else {
                self.advance_to_next_playlist_item();
            }
            self.sync_active_overlays_to_live();
        }
    }

    pub(crate) fn toggle_overlay_item(&mut self, overlay_id: usize) {
        if let Some(idx) = self
            .overlay_channel
            .iter()
            .position(|item| item.id == overlay_id)
        {
            if self.overlay_channel[idx].active {
                self.overlay_channel[idx].active = false;
                self.overlay_channel[idx].activated_target_iso = None;
            } else {
                self.activate_overlay_index_with_skip(idx);
            }
        }
        self.sync_active_overlays_to_live();
    }

    pub(crate) fn commit_overlay_draft_text(&mut self, overlay_id: usize) {
        if let Some(item) = self
            .overlay_channel
            .iter_mut()
            .find(|item| item.id == overlay_id)
        {
            item.live_text = item.draft_text.clone();
        }
        self.sync_active_overlays_to_live();
    }

    pub(crate) fn remove_overlay_item(&mut self, overlay_id: usize) {
        self.overlay_channel.retain(|item| item.id != overlay_id);
        self.sync_active_overlays_to_live();
    }

    pub(crate) fn sync_active_overlays_to_live(&mut self) {
        let mut active_addons = Vec::new();
        let mut primary_stage_overlay: Option<StageOverlay> = None;

        for item in &mut self.overlay_channel {
            if !item.active {
                continue;
            }
            let Some(preset) = self
                .modules
                .iter()
                .find(|m| m.preset.id == item.module_id)
                .map(|m| &m.preset)
            else {
                continue;
            };
            let override_text = preset
                .allow_live_text_override
                .then_some(item.live_text.as_str());
            let mut routed = preset.to_routed_addon(override_text);

            let countdown_target_iso = if routed.payload.addon_type == "countdown" {
                let target_iso = item.activated_target_iso.get_or_insert_with(|| {
                    let countdown_type = preset
                        .config_json
                        .get("countdown_type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("duration");
                    if countdown_type == "target_time" {
                        if let Some(target_str) = preset
                            .config_json
                            .get("target_time")
                            .and_then(serde_json::Value::as_str)
                        {
                            if let Some((target_utc, _)) = resolve_target_time_today(target_str) {
                                return utc_rfc3339_secs(target_utc);
                            }
                        }
                    }
                    let secs = preset
                        .config_json
                        .get("duration_seconds")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(300)
                        .clamp(5, 86_400);
                    utc_rfc3339_secs(Utc::now() + chrono::Duration::seconds(secs))
                });
                if let Some(obj) = routed.payload.data.as_object_mut() {
                    obj.insert(
                        "target_iso".to_owned(),
                        serde_json::Value::String(target_iso.clone()),
                    );
                }
                Some(target_iso.clone())
            } else {
                None
            };

            if primary_stage_overlay.is_none() {
                primary_stage_overlay = match routed.payload.addon_type.as_str() {
                    "clock" => Some(StageOverlay::Clock),
                    "countdown" => {
                        let target_iso = countdown_target_iso.unwrap_or_else(|| {
                            utc_rfc3339_secs(Utc::now() + chrono::Duration::seconds(300))
                        });
                        let label = routed
                            .payload
                            .text
                            .clone()
                            .unwrap_or_else(|| preset.name.clone());
                        Some(StageOverlay::Countdown { target_iso, label })
                    }
                    _ => routed
                        .payload
                        .text
                        .clone()
                        .map(|text| StageOverlay::InfoText { text }),
                };
            }

            active_addons.push(routed);
        }

        self.live_state.active_addons = active_addons;
        self.live_state.stage_overlay = primary_stage_overlay;
        self.sync_live_state_to_server();
    }

    /// Drives background live-mode duties (live server polling, Beamer clock/countdown ticks)
    /// independently of Backstage or open modal dialogs in the Regie window.
    pub(crate) fn tick_background_services(&self, ctx: &egui::Context) {
        if self.live_server.is_some()
            || self.beamer_process.is_running()
            || self.has_time_based_live_overlay()
        {
            // Keep chat messages, presence, queue proposals, detached Beamer status,
            // and countdown auto-advance timers fresh even behind modal dialogs.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        if self.beamer_window_open
            && !self.beamer_process.is_running()
            && self.has_time_based_live_overlay()
        {
            ctx.request_repaint_after_for(
                std::time::Duration::from_millis(500),
                beamer_viewport_id(),
            );
        }
    }

    pub(crate) fn has_time_based_live_overlay(&self) -> bool {
        let addon_has_clock_or_countdown = self.live_state.active_addons.iter().any(|addon| {
            matches!(addon.payload.addon_type.as_str(), "clock" | "countdown")
        });
        let stage_has_clock_or_countdown = matches!(
            self.live_state.stage_overlay,
            Some(StageOverlay::Clock | StageOverlay::Countdown { .. })
        );
        addon_has_clock_or_countdown || stage_has_clock_or_countdown
    }

    pub(crate) fn audience_presentation_style(&self) -> PresentationStyle {
        if let Some(beamer) = self
            .display_screens
            .iter()
            .find(|screen| screen.role == DisplayScreenRole::Beamer)
        {
            if !beamer.inherit_default_style {
                return beamer.style.clone();
            }
        }
        if let Some(audience) = self
            .display_screens
            .iter()
            .find(|screen| screen.role == DisplayScreenRole::Audience)
        {
            if !audience.inherit_default_style {
                return audience.style.clone();
            }
        }
        self.settings.presentation_style.clone()
    }

    fn localize_user_error(&self, error: &UserError) -> String {
        match error {
            UserError::EmptyUsername => self.i18n.t("error-user-empty-username"),
            UserError::DuplicateUsername(name) => {
                self.i18n
                    .t_one("error-user-duplicate-username", "username", name)
            }
            UserError::PinTooShort { min } => {
                self.i18n
                    .t_one("error-user-pin-too-short", "min", min.to_string())
            }
            UserError::HashingFailed(detail) => {
                self.i18n
                    .t_one("error-user-hashing-failed", "error", detail)
            }
            UserError::NotFound => self.i18n.t("error-user-not-found"),
        }
    }

    fn localize_chat_error(&self, error: &ChatError) -> String {
        match error {
            ChatError::PluginDisabled => self.i18n.t("error-chat-plugin-disabled"),
            ChatError::ChatPaused => self.i18n.t("error-chat-paused"),
            ChatError::ReadOnlyRole => self.i18n.t("error-chat-read-only"),
            ChatError::SenderMuted => self.i18n.t("error-chat-muted"),
            ChatError::RecipientForbidden => self.i18n.t("error-chat-recipient-forbidden"),
            ChatError::EmptyMessage => self.i18n.t("error-chat-empty-message"),
            ChatError::MessageTooLong { max } => {
                self.i18n
                    .t_one("error-chat-message-too-long", "max", max.to_string())
            }
            ChatError::RateLimited { retry_after_secs } => self.i18n.t_one(
                "error-chat-rate-limited",
                "seconds",
                retry_after_secs.to_string(),
            ),
        }
    }

    fn localize_server_error(&self, error: &ServerError) -> String {
        match error {
            ServerError::EmptyBindHost => self.i18n.t("error-server-empty-bind-host"),
            ServerError::InvalidPort => self.i18n.t("settings-server-error-invalid-port"),
            ServerError::InvalidHost(host) => {
                self.i18n.t_one("error-server-invalid-host", "host", host)
            }
            ServerError::AddressInUse { addr } => {
                self.i18n.t_one("error-server-addr-in-use", "addr", addr)
            }
            ServerError::PermissionDenied { addr } => {
                self.i18n
                    .t_one("error-server-permission-denied", "addr", addr)
            }
            ServerError::ResolveFailed { host, detail } => self.i18n.t_args(
                "error-server-resolve-failed",
                &[("host", host.as_str().into()), ("error", detail.as_str().into())],
            ),
            ServerError::BindFailed { addr, detail } => self.i18n.t_args(
                "error-server-bind-failed",
                &[("addr", addr.as_str().into()), ("error", detail.as_str().into())],
            ),
            ServerError::RuntimeInit(detail) => {
                self.i18n
                    .t_one("error-server-runtime-init", "error", detail)
            }
        }
    }

    pub(crate) fn apply_server_config_inputs(&mut self) -> bool {
        let trimmed_port = self.server_port_input.trim();
        let Ok(port) = trimmed_port.parse::<u16>() else {
            self.live_server_error = Some(self.i18n.t("settings-server-error-invalid-port"));
            return false;
        };
        if port == 0 {
            self.live_server_error = Some(self.i18n.t("settings-server-error-invalid-port"));
            return false;
        }
        self.settings.server_config.port = port;
        let public = self.server_public_host_input.trim();
        self.settings.server_config.public_host = (!public.is_empty()).then(|| public.to_owned());
        if let Err(error) = self.settings.server_config.validate() {
            self.live_server_error = Some(self.localize_server_error(&error));
            return false;
        }
        self.live_server_error = None;
        self.save_appearance_settings();
        true
    }

    pub(crate) fn refresh_local_network(&mut self) {
        self.local_network = LocalNetworkInfo::detect();
    }

    pub(crate) fn sync_auth_policy_to_server(&mut self) {
        let trimmed = self.server_audience_max_slots_input.trim();
        self.settings.server_config.audience_max_slots = trimmed
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0);
        let default_notice = self.i18n.t("settings-users-cookie-notice-default");
        let custom_trimmed = self.server_cookie_notice_input.trim();
        self.settings.server_config.cookie_notice_text =
            if custom_trimmed.is_empty() || custom_trimmed == default_notice.trim() {
                None
            } else {
                Some(custom_trimmed.to_owned())
            };
        let effective_notice = Some(
            self.settings
                .server_config
                .cookie_notice_text
                .clone()
                .unwrap_or(default_notice),
        );
        self.save_appearance_settings();
        if let Some(server) = &self.live_server {
            server.update_auth_policy(
                self.settings.server_config.require_audience_pin,
                self.settings.server_config.require_projector_pin,
                self.settings.server_config.audience_max_slots,
                self.settings.server_config.show_cookie_notice,
                effective_notice,
            );
        }
    }

    pub(crate) fn reset_cookie_notice_text(&mut self) {
        self.server_cookie_notice_input = self.i18n.t("settings-users-cookie-notice-default");
        self.settings.server_config.cookie_notice_text = None;
        self.sync_auth_policy_to_server();
    }

    pub(crate) fn save_user_store(&mut self) {
        if let Some(path) = users_store_path() {
            if let Err(error) = self.user_store.save_to_file(&path) {
                self.user_form_error =
                    Some(self.i18n.t_one("error-user-save-failed", "error", error.to_string()));
            }
        }
        if let Some(server) = &self.live_server {
            server.update_users(self.user_store.clone());
        }
    }

    pub(crate) fn add_user_account(&mut self) {
        let max_slots = self
            .new_user_max_slots
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0);
        match self.user_store.add_user(
            &self.new_user_username,
            &self.new_user_display_name,
            &self.new_user_pin,
            self.new_user_role,
            max_slots,
        ) {
            Ok(account) => {
                let name = account.username.clone();
                self.new_user_username.clear();
                self.new_user_display_name.clear();
                self.new_user_pin.clear();
                self.new_user_max_slots.clear();
                self.user_form_error = None;
                self.save_user_store();
                self.status_message = self.i18n.t_one("status-user-added", "username", name);
            }
            Err(error) => {
                self.user_form_error = Some(self.localize_user_error(&error));
            }
        }
    }

    pub(crate) fn apply_user_pin_change(&mut self) {
        let Some(user_id) = self.editing_pin_user_id.clone() else {
            return;
        };
        match self.user_store.update_pin(&user_id, &self.editing_pin_input) {
            Ok(()) => {
                self.editing_pin_user_id = None;
                self.editing_pin_input.clear();
                self.user_form_error = None;
                self.save_user_store();
                self.status_message = self.i18n.t("status-user-pin-updated");
            }
            Err(error) => {
                self.user_form_error = Some(self.localize_user_error(&error));
            }
        }
    }

    pub(crate) fn toggle_user_enabled(&mut self, user_id: &str, enabled: bool) {
        if self.user_store.set_enabled(user_id, enabled) {
            self.save_user_store();
        }
    }

    pub(crate) fn remove_user_account(&mut self, user_id: &str) {
        if self.user_store.remove_user(user_id) {
            if self.editing_pin_user_id.as_deref() == Some(user_id) {
                self.editing_pin_user_id = None;
                self.editing_pin_input.clear();
            }
            self.save_user_store();
            self.status_message = self.i18n.t("status-user-removed");
        }
    }

    pub(crate) fn start_live_server(&mut self) {
        if self.live_server.is_some() {
            return;
        }
        if !self.apply_server_config_inputs() {
            return;
        }
        let mut config = self.settings.server_config.clone();
        if config
            .cookie_notice_text
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            config.cookie_notice_text = Some(self.i18n.t("settings-users-cookie-notice-default"));
        }
        let snapshots = self.build_server_library_snapshots();
        let initial_chat = self.chat_state.clone();
        let initial_users = self.user_store.clone();
        let signing_key = self.signing_key.clone();
        match LiveServerHandle::start(
            config,
            self.live_state_for_server(),
            snapshots,
            initial_chat,
            initial_users,
            signing_key,
            self.settings.last_library_path.clone(),
        ) {
            Ok(handle) => {
                let addr = handle.bound_addr().to_string();
                self.live_server = Some(handle);
                self.live_server_error = None;
                self.status_message = self.i18n.t_one("status-server-started", "addr", addr);
            }
            Err(error) => {
                let message = self.localize_server_error(&error);
                self.live_server_error = Some(message.clone());
                self.status_message =
                    self.i18n
                        .t_one("status-server-start-error", "error", message);
            }
        }
    }

    pub(crate) fn stop_live_server(&mut self) {
        if let Some(handle) = self.live_server.take() {
            handle.stop();
            self.status_message = self.i18n.t("status-server-stopped");
        }
    }

    pub(crate) fn restart_live_server(&mut self) {
        self.stop_live_server();
        self.start_live_server();
    }

    pub(crate) fn stream_presentation_style(&self) -> PresentationStyle {
        if let Some(stream) = self
            .display_screens
            .iter()
            .find(|screen| screen.role == DisplayScreenRole::Stream)
        {
            if !stream.inherit_default_style {
                return stream.style.clone();
            }
        }
        self.audience_presentation_style()
    }

    fn style_to_projector_payload(style: &PresentationStyle) -> ProjectorStylePayload {
        ProjectorStylePayload {
            background: style.background,
            lyrics_color: style.lyrics_color,
            highlight_color: style.highlight_color,
            lyrics_font_size: style.lyrics_font_size,
            text_outline_enabled: style.text_outline_enabled,
            text_outline_color: style.text_outline_color,
            text_outline_width: style.text_outline_width,
        }
    }

    pub(crate) fn live_state_for_server(&self) -> LiveState {
        let mut state = self.live_state.clone();
        let beamer_style = self.audience_presentation_style();
        let stream_style = self.stream_presentation_style();
        state.beamer_style = Some(Self::style_to_projector_payload(&beamer_style));
        state.stream_style = Some(Self::style_to_projector_payload(&stream_style));
        state
    }

    pub(crate) fn sync_live_state_to_server(&self) {
        if let Some(server) = &self.live_server {
            server.update_live_state(self.live_state_for_server());
        }
    }

    pub(crate) fn sync_library_to_server(&self) {
        if let Some(server) = &self.live_server {
            server.update_library(self.build_server_library_snapshots());
        }
    }

    fn build_server_library_snapshots(&self) -> Vec<LibrarySongSnapshot> {
        let paths: Vec<PathBuf> = self
            .library_summaries
            .iter()
            .map(|summary| summary.file_path.clone())
            .collect();
        load_existing_library_songs(&paths)
            .into_iter()
            .map(|entry| {
                let song = entry.song;
                let lang = if song.languages.contains_key(&song.default_language) {
                    song.default_language.clone()
                } else {
                    song.languages
                        .keys()
                        .next()
                        .cloned()
                        .unwrap_or_else(|| "de".to_owned())
                };
                let layer = song.languages.get(&lang);
                let artist = song
                    .metadata
                    .credits
                    .iter()
                    .find(|credit| credit.role == "artist")
                    .map(|credit| credit.name.clone())
                    .unwrap_or_default();
                LibrarySongSnapshot {
                    id: song.id,
                    title: layer.map(|l| l.title.clone()).unwrap_or_default(),
                    subtitle: layer.map(|l| l.subtitle.clone()).unwrap_or_default(),
                    artist,
                    key: song.musical.original_key,
                    language: lang,
                    chordpro: layer.map(|l| render_sections(&l.sections)).unwrap_or_default(),
                }
            })
            .collect()
    }

    pub(crate) fn push_library_song_to_live(&mut self, path: &Path, preferred_language: Option<&str>) {
        let Ok(json) = fs::read_to_string(path) else {
            return;
        };
        let Ok(song) = serde_json::from_str::<Song>(&json) else {
            return;
        };
        let lang = preferred_language
            .filter(|lang| song.languages.contains_key(*lang))
            .map(str::to_owned)
            .unwrap_or_else(|| song.default_language.clone());
        let style = self.audience_presentation_style();
        self.live_state.load_song_paginated(
            &song,
            &lang,
            &style.display_languages,
            style.max_lines_per_slide,
        );
        self.live_song_source = Some((path.to_path_buf(), preferred_language.map(str::to_owned)));
        self.live_state.clear_text = false;
        self.sync_live_state_to_server();
        self.status_message = self
            .i18n
            .t_one("status-live-song-pushed", "title", &self.live_state.title);
    }

    pub(crate) fn refresh_live_song_pagination(&mut self) {
        let Some((path, preferred_language)) = self.live_song_source.clone() else {
            return;
        };
        let Ok(json) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(song) = serde_json::from_str::<Song>(&json) else {
            return;
        };
        let prev_index = self.live_state.current_section_index.unwrap_or(0);
        let lang = preferred_language
            .as_deref()
            .filter(|lang| song.languages.contains_key(*lang))
            .map(str::to_owned)
            .unwrap_or_else(|| song.default_language.clone());
        let style = self.audience_presentation_style();
        self.live_state.load_song_paginated(
            &song,
            &lang,
            &style.display_languages,
            style.max_lines_per_slide,
        );
        if !self.live_state.sections.is_empty() {
            let clamped = prev_index.min(self.live_state.sections.len() - 1);
            self.live_state.select_section(clamped);
        }
        self.sync_live_state_to_server();
    }

    pub(crate) fn accept_queue_proposal(&mut self, proposal_id: &str, song_id: &str) {
        if let Some(summary) = self
            .library_summaries
            .iter()
            .find(|summary| summary.id == song_id)
            .cloned()
        {
            self.push_library_song_to_live(&summary.file_path, Some(&summary.default_language));
        }
        if let Some(server) = &self.live_server {
            server.remove_queue_proposal(proposal_id);
        }
    }

    pub(crate) fn dismiss_queue_proposal(&mut self, proposal_id: &str) {
        if let Some(server) = &self.live_server {
            server.remove_queue_proposal(proposal_id);
        }
    }

    pub(crate) fn is_team_chat_enabled(&self) -> bool {
        self.plugin_registry
            .is_enabled(&PluginId::from(BUILTIN_ADDON_TEAM_CHAT_ID))
    }

    pub(crate) fn set_regie_display_name(&mut self, name: String) {
        self.settings.regie_display_name = name;
        self.chat_state
            .set_regie_display_name(&self.settings.regie_display_name);
        if let Some(server) = &self.live_server {
            server.set_chat_regie_name(&self.settings.regie_display_name);
        }
        self.save_appearance_settings();
    }

    pub(crate) fn current_chat_snapshot(&self) -> ChatClientSnapshot {
        if let Some(server) = &self.live_server {
            server.chat_snapshot_for_regie()
        } else {
            self.chat_state
                .snapshot_for_client(ChatRole::Regie, REGIE_USER_ID)
        }
    }

    pub(crate) fn toggle_chat_paused(&mut self) {
        let currently_enabled = self.current_chat_snapshot().chat_enabled;
        let next = !currently_enabled;
        self.chat_state.set_enabled(next);
        if let Some(server) = &self.live_server {
            server.set_chat_enabled(next);
        }
    }

    pub(crate) fn set_chat_user_muted(&mut self, user_id: &str, muted: bool) {
        self.chat_state.set_user_muted(user_id, muted);
        if let Some(server) = &self.live_server {
            server.set_chat_user_muted(user_id, muted);
        }
    }

    pub(crate) fn send_regie_chat_message(&mut self) {
        let text = self.chat_input.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let recipient = self.chat_recipient.clone();
        let result = if let Some(server) = &self.live_server {
            server.send_regie_chat_message(recipient, &text)
        } else {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let regie_name = self.chat_state.regie_display_name.clone();
            self.chat_state.send_message(
                REGIE_USER_ID,
                &regie_name,
                ChatRole::Regie,
                recipient,
                &text,
                now_ms,
                None,
            )
        };
        match result {
            Ok(_) => {
                self.chat_input.clear();
                self.chat_error = None;
            }
            Err(error) => {
                self.chat_error = Some(self.localize_chat_error(&error));
            }
        }
    }

    pub(crate) fn toggle_live_blackout(&mut self) {
        self.live_state.blackout = !self.live_state.blackout;
        self.sync_live_state_to_server();
    }

    pub(crate) fn toggle_live_clear_text(&mut self) {
        self.live_state.clear_text = !self.live_state.clear_text;
        self.sync_live_state_to_server();
    }

    pub(crate) fn live_select_section(&mut self, index: usize) {
        if self.live_state.select_section(index) {
            self.live_state.clear_text = false;
            self.sync_live_state_to_server();
        }
    }

    pub(crate) fn live_next_section(&mut self) {
        if self.live_state.next_section() {
            self.live_state.clear_text = false;
            self.sync_live_state_to_server();
        }
    }

    pub(crate) fn live_previous_section(&mut self) {
        if self.live_state.previous_section() {
            self.live_state.clear_text = false;
            self.sync_live_state_to_server();
        }
    }

    pub(crate) fn load_library_song_in_language(&mut self, path: PathBuf, language: String) {
        if self.current_song_path.as_ref() == Some(&path) {
            if !language.is_empty() {
                self.switch_song_language(&language);
            }
            return;
        }
        let had_unsaved_changes = self.is_dirty;
        let preferred = (!language.is_empty()).then_some(language.as_str());
        self.load_song_file_in_language(&path, preferred);
        if had_unsaved_changes {
            self.status_message =
                self.i18n
                    .t_one("status-unsaved-before-load", "status", &self.status_message);
        }
    }

    pub(crate) fn open_category_manager(&mut self) {
        self.sync_category_edit_drafts();
        self.category_manager_new_name.clear();
        self.pending_category_action = None;
        self.category_manager_open = true;
    }

    pub(crate) fn sync_category_edit_drafts(&mut self) {
        self.category_edit_drafts = self
            .category_catalog
            .categories
            .iter()
            .map(|category| (category.clone(), category.clone()))
            .collect();
    }

    pub(crate) fn add_catalog_category(&mut self) {
        let trimmed = self.category_manager_new_name.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        if self
            .category_catalog
            .categories
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&trimmed))
        {
            self.status_message = self.i18n.t_one("status-category-exists", "name", &trimmed);
            return;
        }

        self.category_catalog.add(&trimmed);
        self.category_manager_new_name.clear();
        self.sync_category_edit_drafts();
        if let Err(error) = self.save_category_catalog() {
            self.status_message = self.i18n.t_one(
                "status-category-catalog-save-error",
                "error",
                error.to_string(),
            );
        } else {
            self.status_message = self.i18n.t_one("status-category-added", "name", &trimmed);
        }
    }

    pub(crate) fn request_category_rename(&mut self, old_name: String, new_name: String) {
        let trimmed_new = new_name.trim().to_owned();
        if trimmed_new.is_empty() || trimmed_new == old_name {
            self.sync_category_edit_drafts();
            return;
        }

        let affected_paths = affected_song_paths(&self.library_summaries, &old_name);
        if affected_paths.is_empty() {
            self.execute_category_rename(&old_name, &trimmed_new, &[]);
        } else {
            self.pending_category_action = Some(PendingCategoryAction::Rename {
                old_name,
                new_name: trimmed_new,
                affected_paths,
            });
        }
    }

    pub(crate) fn request_category_delete(&mut self, name: String) {
        let affected_paths = affected_song_paths(&self.library_summaries, &name);
        if affected_paths.is_empty() {
            self.execute_category_delete(&name, &[]);
        } else {
            self.pending_category_action = Some(PendingCategoryAction::Delete {
                name,
                affected_paths,
            });
        }
    }

    pub(crate) fn cancel_pending_category_action(&mut self) {
        self.pending_category_action = None;
        self.sync_category_edit_drafts();
        self.status_message = self.i18n.t("status-category-cancelled");
    }

    pub(crate) fn confirm_pending_category_action(&mut self) {
        let Some(action) = self.pending_category_action.take() else {
            return;
        };
        match action {
            PendingCategoryAction::Rename {
                old_name,
                new_name,
                affected_paths,
            } => self.execute_category_rename(&old_name, &new_name, &affected_paths),
            PendingCategoryAction::Delete {
                name,
                affected_paths,
            } => self.execute_category_delete(&name, &affected_paths),
        }
    }

    fn execute_category_rename(
        &mut self,
        old_name: &str,
        new_name: &str,
        affected_paths: &[PathBuf],
    ) {
        let updated_files = if affected_paths.is_empty() {
            0
        } else {
            let now = utc_now_rfc3339_secs();
            match rename_category_in_song_files(affected_paths, old_name, new_name, Some(&now)) {
                Ok(count) => count,
                Err(error) => {
                    self.sync_category_edit_drafts();
                    self.status_message = self.i18n.t_one(
                        "status-category-rename-error",
                        "error",
                        error.to_string(),
                    );
                    return;
                }
            }
        };

        self.category_catalog.rename(old_name, new_name);
        rename_category_in_list(&mut self.song.metadata.categories, old_name, new_name);
        if self
            .category_filter
            .as_deref()
            .is_some_and(|filter| filter.eq_ignore_ascii_case(old_name))
        {
            self.category_filter = Some(new_name.to_owned());
        }
        for summary in &mut self.library_summaries {
            rename_category_in_list(&mut summary.categories, old_name, new_name);
        }
        self.mark_library_changed();
        self.sync_category_edit_drafts();
        if let Err(error) = self.save_category_catalog() {
            self.status_message = self.i18n.t_one(
                "status-category-catalog-save-error",
                "error",
                error.to_string(),
            );
        } else if updated_files > 0 {
            self.status_message = self.i18n.t_args(
                "status-category-renamed-songs",
                &[
                    ("old", old_name.into()),
                    ("new", new_name.into()),
                    ("count", updated_files.into()),
                ],
            );
        } else {
            self.status_message = self.i18n.t_args(
                "status-category-renamed",
                &[("old", old_name.into()), ("new", new_name.into())],
            );
        }
    }

    fn execute_category_delete(&mut self, name: &str, affected_paths: &[PathBuf]) {
        let updated_files = if affected_paths.is_empty() {
            0
        } else {
            let now = utc_now_rfc3339_secs();
            match remove_category_in_song_files(affected_paths, name, Some(&now)) {
                Ok(count) => count,
                Err(error) => {
                    self.sync_category_edit_drafts();
                    self.status_message = self.i18n.t_one(
                        "status-category-delete-error",
                        "error",
                        error.to_string(),
                    );
                    return;
                }
            }
        };

        self.category_catalog.remove(name);
        remove_category_from_list(&mut self.song.metadata.categories, name);
        if self
            .category_filter
            .as_deref()
            .is_some_and(|filter| filter.eq_ignore_ascii_case(name))
        {
            self.category_filter = None;
        }
        for summary in &mut self.library_summaries {
            remove_category_from_list(&mut summary.categories, name);
        }
        self.mark_library_changed();
        self.sync_category_edit_drafts();
        if let Err(error) = self.save_category_catalog() {
            self.status_message = self.i18n.t_one(
                "status-category-catalog-save-error",
                "error",
                error.to_string(),
            );
        } else if updated_files > 0 {
            self.status_message = self.i18n.t_args(
                "status-category-deleted-songs",
                &[("name", name.into()), ("count", updated_files.into())],
            );
        } else {
            self.status_message = self.i18n.t_one("status-category-deleted", "name", name);
        }
    }

    pub(crate) fn add_category(&mut self) {
        let category = self.category_input.trim();
        if category.is_empty() {
            return;
        }

        let mut categories = self.song.metadata.categories.clone();
        categories.push(category.to_owned());
        self.song.metadata.categories = deduplicate_categories(&categories);
        self.category_catalog.add(category);
        self.category_input.clear();
        self.is_dirty = true;
        if let Err(error) = self.save_category_catalog() {
            self.status_message = self.i18n.t_one(
                "status-category-catalog-save-error",
                "error",
                error.to_string(),
            );
        }
    }

    pub(crate) fn add_genre(&mut self) {
        let genre = self.genre_input.trim();
        if genre.is_empty() {
            return;
        }
        let mut genres = self.song.metadata.genres.clone();
        genres.push(genre.to_owned());
        self.song.metadata.genres = deduplicate_categories(&genres);
        self.genre_catalog.add(genre);
        self.genre_input.clear();
        self.is_dirty = true;
        if let Err(error) = self.save_genre_catalog() {
            self.status_message =
                self.i18n
                    .t_one("status-genre-catalog-save-error", "error", error.to_string());
        }
    }

    fn save_category_catalog(&self) -> Result<(), std::io::Error> {
        let Some(root) = self.settings.last_library_path.as_deref() else {
            return Ok(());
        };
        self.category_catalog.save(root)
    }

    fn save_genre_catalog(&self) -> Result<(), std::io::Error> {
        let Some(root) = self.settings.last_library_path.as_deref() else {
            return Ok(());
        };
        self.genre_catalog.save(root)
    }

    pub(crate) fn open_song(&mut self) {
        self.native_dialogs.request(NativeDialogRequest::OpenSong {
            title: self.i18n.t("file-dialog-open-song"),
            filter_name: self.i18n.t("file-dialog-song-filter"),
        });
    }

    pub(crate) fn request_song_delete(&mut self) {
        self.pending_song_delete = true;
    }

    pub(crate) fn delete_current_song(&mut self) {
        let Some(path) = self.current_song_path.clone() else {
            self.pending_song_delete = false;
            self.status_message = self.i18n.t("status-no-song-to-delete");
            return;
        };

        match fs::remove_file(&path) {
            Ok(()) => {
                self.library_summaries
                    .retain(|summary| summary.file_path != path);
                self.mark_library_changed();
                self.new_song();
                self.selected_song = None;
                self.settings.last_song_path = None;
                let _ = self.settings.save();
                self.status_message =
                    self.i18n
                        .t_one("status-song-deleted", "path", path.display().to_string());
            }
            Err(error) => {
                self.status_message =
                    self.i18n
                        .t_one("status-song-delete-error", "error", error.to_string());
            }
        }
        self.pending_song_delete = false;
    }

    pub(crate) fn begin_reconciled_import(&mut self, library_path: &Path, incoming_songs: Vec<Song>) {
        let songs_dir = library_path.join("songs");
        if let Err(error) = fs::create_dir_all(&songs_dir) {
            let msg = self
                .i18n
                .t_one("status-songs-folder-error", "error", error.to_string());
            self.last_import_feedback = Some((false, msg.clone()));
            self.status_message = msg;
            return;
        }

        let existing_paths: Vec<PathBuf> = self
            .library_summaries
            .iter()
            .map(|summary| summary.file_path.clone())
            .collect();
        let existing_songs = load_existing_library_songs(&existing_paths);
        let reconciled = reconcile_imported_songs(&existing_songs, incoming_songs);

        let mut imported_new = 0;
        for song in reconciled.new_songs {
            if let Err(msg) = self.write_new_imported_song(&songs_dir, &song) {
                self.last_import_feedback = Some((false, msg.clone()));
                self.status_message = msg;
                return;
            }
            imported_new += 1;
        }

        let session = PendingImportSession {
            songs_dir,
            conflicts: reconciled.conflicts,
            current_index: 0,
            imported_new,
            overwritten: 0,
            skipped_unchanged: reconciled.unchanged_count,
            skipped_conflicts: 0,
        };

        if session.conflicts.is_empty() {
            self.finish_import_session(session);
        } else {
            self.pending_import_session = Some(session);
        }
    }

    pub(crate) fn resolve_current_import_conflict(
        &mut self,
        resolution: ImportConflictResolution,
    ) {
        let Some(mut session) = self.pending_import_session.take() else {
            return;
        };
        if let Some(conflict) = session.conflicts.get(session.current_index).cloned() {
            match resolution {
                ImportConflictResolution::Overwrite => {
                    let now = utc_now_rfc3339_secs();
                    let merged =
                        prepare_overwrite_song(&conflict.existing_song, &conflict.incoming_song, &now);
                    match self.write_song_to_path(&conflict.existing_path, &merged) {
                        Ok(()) => {
                            session.overwritten += 1;
                            if self.current_song_path.as_ref() == Some(&conflict.existing_path) {
                                self.load_song_file(&conflict.existing_path);
                            }
                        }
                        Err(msg) => {
                            self.last_import_feedback = Some((false, msg.clone()));
                            self.status_message = msg;
                            return;
                        }
                    }
                }
                ImportConflictResolution::CreateNew => {
                    match self.write_new_imported_song(&session.songs_dir, &conflict.incoming_song)
                    {
                        Ok(()) => {
                            session.imported_new += 1;
                        }
                        Err(msg) => {
                            self.last_import_feedback = Some((false, msg.clone()));
                            self.status_message = msg;
                            return;
                        }
                    }
                }
                ImportConflictResolution::Skip => {
                    session.skipped_conflicts += 1;
                }
            }
            session.current_index += 1;
        }

        if session.current_index < session.conflicts.len() {
            self.pending_import_session = Some(session);
        } else {
            self.finish_import_session(session);
        }
    }

    pub(crate) fn resolve_all_remaining_import_conflicts(
        &mut self,
        resolution: ImportConflictResolution,
    ) {
        while self.pending_import_session.is_some() {
            self.resolve_current_import_conflict(resolution);
        }
    }

    fn write_new_imported_song(&self, songs_dir: &Path, song: &Song) -> Result<(), String> {
        let Some(short_id) = song.id.get(..8) else {
            return Err(self.i18n.t("status-imported-filename-error"));
        };
        let target = songs_dir.join(format!("{}-{short_id}.json", song.slug));
        self.write_song_to_path(&target, song)
    }

    fn write_song_to_path(&self, target: &Path, song: &Song) -> Result<(), String> {
        let json = serde_json::to_string_pretty(song).map_err(|error| {
            self.i18n
                .t_one("status-imported-serialize-error", "error", error.to_string())
        })?;
        fs::write(target, json).map_err(|error| {
            let path_text = target.display().to_string();
            let error_text = error.to_string();
            self.i18n.t_args(
                "status-imported-write-error",
                &[
                    ("path", path_text.as_str().into()),
                    ("error", error_text.as_str().into()),
                ],
            )
        })
    }

    fn finish_import_session(&mut self, session: PendingImportSession) {
        self.refresh_library();
        let skipped = session.skipped_unchanged + session.skipped_conflicts;
        let msg = self.i18n.t_args(
            "status-import-summary",
            &[
                ("imported", session.imported_new.into()),
                ("overwritten", session.overwritten.into()),
                ("skipped", skipped.into()),
            ],
        );
        self.last_import_feedback = Some((true, msg.clone()));
        self.status_message = msg;
    }

    fn load_song_file(&mut self, path: &PathBuf) {
        self.load_song_file_in_language(path, None);
    }

    fn load_song_file_in_language(&mut self, path: &PathBuf, preferred_language: Option<&str>) {
        match fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Song>(&json) {
                Ok(song) if song.schema_version == CURRENT_SCHEMA_VERSION => {
                    self.load_song_in_language(song, path.clone(), preferred_language);
                }
                Ok(song) => {
                    self.status_message = self.i18n.t_one(
                        "status-unsupported-schema",
                        "version",
                        song.schema_version.to_string(),
                    );
                }
                Err(error) => {
                    self.status_message =
                        self.i18n
                            .t_one("status-parse-song-error", "error", error.to_string());
                }
            },
            Err(error) => {
                self.status_message =
                    self.i18n
                        .t_one("status-read-song-error", "error", error.to_string());
            }
        }
    }

    pub(crate) fn load_song_in_language(
        &mut self,
        song: Song,
        path: PathBuf,
        preferred_language: Option<&str>,
    ) {
        let active_lang = preferred_language
            .and_then(|preferred| {
                song.languages
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(preferred))
                    .cloned()
            })
            .unwrap_or_else(|| {
                if !song.default_language.trim().is_empty()
                    && song.languages.contains_key(&song.default_language)
                {
                    song.default_language.clone()
                } else if let Some(first) = song.languages.keys().next() {
                    first.clone()
                } else if !song.default_language.trim().is_empty() {
                    song.default_language.clone()
                } else {
                    self.i18n.locale().code().to_owned()
                }
            });
        self.artist = song
            .metadata
            .credits
            .iter()
            .find(|credit| credit.role == "artist")
            .map(|credit| credit.name.clone())
            .unwrap_or_default();
        let original_key = song.musical.original_key.clone();
        self.song = song;
        self.active_song_language = active_lang;
        self.load_active_language_layer_into_editor();
        self.song_slug = self.song.slug.clone();
        self.song_key = if original_key.is_empty() {
            "C".to_owned()
        } else {
            original_key
        };
        self.saved_slug = self.song.slug.clone();
        self.current_song_path = Some(path.clone());
        self.selected_song = self
            .library_summaries
            .iter()
            .any(|summary| summary.file_path == path)
            .then(|| path.clone());
        self.settings.last_song_path = Some(path.clone());
        let _ = self.settings.save();
        self.pending_ai_format_detect = None;
        self.is_dirty = false;
        self.status_message =
            self.i18n
                .t_one("status-opened-song", "path", path.display().to_string());
    }

    pub(crate) fn save_song(&mut self, save_as: bool) {
        let sanitized_slug = sanitize_slug(&self.song_slug);
        let slug_changed = sanitized_slug != self.saved_slug
            && !(self.song_slug.is_empty() && self.saved_slug.is_empty());
        self.sync_editor_to_song();

        if Uuid::parse_str(&self.song.id).is_err() {
            self.song.id = Uuid::new_v4().to_string();
        }

        if save_as {
            self.native_dialogs
                .request(NativeDialogRequest::SaveSongAs {
                    title: self.i18n.t("file-dialog-save-song"),
                    filter_name: self.i18n.t("file-dialog-song-filter"),
                    default_file_name: "song.json".to_owned(),
                });
            return;
        }

        let old_path = self.current_song_path.clone();
        let path = if slug_changed {
            self.automatic_save_path()
        } else {
            old_path.clone().or_else(|| self.automatic_save_path())
        };

        let Some(path) = path else {
            self.status_message = self.i18n.t("status-save-no-library");
            return;
        };

        self.persist_current_song_to_path(path, old_path, slug_changed, false);
    }

    fn persist_current_song_to_path(
        &mut self,
        path: PathBuf,
        old_path: Option<PathBuf>,
        slug_changed: bool,
        save_as: bool,
    ) {
        let now = utc_now_rfc3339_secs();
        if self.song.technical.created_at.is_empty() {
            self.song.technical.created_at = now.clone();
        }
        self.song.technical.updated_at = now;

        let json = match serde_json::to_string_pretty(&self.song) {
            Ok(json) => json,
            Err(error) => {
                self.status_message =
                    self.i18n
                        .t_one("status-serialize-song-error", "error", error.to_string());
                return;
            }
        };

        let save_result = if !save_as && slug_changed {
            self.rename_and_write_song(old_path.as_deref(), &path, &json)
        } else {
            let directory_result = path
                .parent()
                .map(fs::create_dir_all)
                .transpose()
                .map(|_| ());
            directory_result.and_then(|_| fs::write(&path, json))
        };

        match save_result {
            Ok(()) => {
                self.current_song_path = Some(path.clone());
                self.selected_song = self
                    .library_summaries
                    .iter()
                    .any(|summary| summary.file_path == path)
                    .then(|| path.clone())
                    .or_else(|| Some(path.clone()));
                self.update_library_summary(old_path.as_ref(), &path);
                self.saved_slug = self.song.slug.clone();
                self.settings.last_song_path = Some(path.clone());
                let _ = self.settings.save();
                self.is_dirty = false;
                self.status_message =
                    self.i18n
                        .t_one("status-saved-song", "path", path.display().to_string());
            }
            Err(error) => {
                self.status_message =
                    self.i18n
                        .t_one("status-save-song-error", "error", error.to_string());
            }
        }
    }

    fn handle_native_dialog_outcome(&mut self, outcome: NativeDialogOutcome) {
        match outcome {
            NativeDialogOutcome::OpenLibraryFolder(Some(path)) => {
                self.open_library_at_path(path);
            }
            NativeDialogOutcome::OpenLibraryFolder(None) => {
                self.status_message = self.i18n.t("status-library-selection-cancelled");
            }
            NativeDialogOutcome::PickNewLibraryParent(Some(path)) => {
                self.new_library_parent = Some(path);
                self.new_library_error = None;
            }
            NativeDialogOutcome::PickNewLibraryParent(None) => {}
            NativeDialogOutcome::ImportFiles {
                plugin_id,
                library_path,
                paths: Some(paths),
            } => {
                self.finish_import_from_paths(&plugin_id, &library_path, &paths);
            }
            NativeDialogOutcome::ImportFiles { paths: None, .. } => {
                self.status_message = self.i18n.t("status-songbookpro-cancelled");
            }
            NativeDialogOutcome::OpenSong(Some(path)) => {
                self.load_song_file(&path);
                self.backstage_open = false;
                self.active_mode = RibbonMode::Songs;
            }
            NativeDialogOutcome::OpenSong(None) => {
                self.status_message = self.i18n.t("status-open-cancelled");
            }
            NativeDialogOutcome::SaveSongAs(Some(path)) => {
                self.sync_editor_to_song();
                if Uuid::parse_str(&self.song.id).is_err() {
                    self.song.id = Uuid::new_v4().to_string();
                }
                let old_path = self.current_song_path.clone();
                self.persist_current_song_to_path(path, old_path, false, true);
            }
            NativeDialogOutcome::SaveSongAs(None) => {
                self.status_message = self.i18n.t("status-save-cancelled");
            }
            NativeDialogOutcome::ExportFile {
                plugin_id,
                path: Some(path),
            } => {
                self.finish_export_to_path(&plugin_id, &path);
            }
            NativeDialogOutcome::ExportFile { path: None, .. } => {
                self.status_message = self.i18n.t("status-export-cancelled");
            }
            NativeDialogOutcome::PickBackgroundImage {
                template_id,
                path: Some(source_path),
            } => {
                if let Some(library_root) = self.settings.last_library_path.clone() {
                    match import_image_to_library_media(&library_root, &source_path) {
                        Ok(rel_path) => {
                            if let Some(entry) = self
                                .group_templates
                                .iter_mut()
                                .find(|g| g.template.id == template_id)
                            {
                                entry.template.background_image = Some(rel_path.clone());
                                self.module_editor_selection =
                                    Some(ModuleEditorSelection::GroupTemplate(template_id));
                                self.save_selected_group_template();
                                self.status_message = self.i18n.t_one(
                                    "status-bg-image-imported",
                                    "path",
                                    &rel_path,
                                );
                            }
                        }
                        Err(error) => {
                            self.status_message = self.i18n.t_one(
                                "status-bg-image-import-error",
                                "error",
                                error.to_string(),
                            );
                        }
                    }
                }
            }
            NativeDialogOutcome::PickBackgroundImage { path: None, .. } => {}
            NativeDialogOutcome::PickModuleMediaFile {
                module_id,
                path: Some(source_path),
            } => {
                if let Some(library_root) = self.settings.last_library_path.clone() {
                    let is_image = self
                        .modules
                        .iter()
                        .find(|m| m.preset.id == module_id)
                        .is_some_and(|m| m.preset.plugin_id.as_str() == BUILTIN_CONTENT_IMAGE_ID);
                    let allowed = if is_image {
                        SUPPORTED_IMAGE_EXTENSIONS
                    } else {
                        SUPPORTED_AV_EXTENSIONS
                    };
                    match import_media_to_library(&library_root, &source_path, allowed) {
                        Ok(rel_path) => {
                            if let Some(entry) =
                                self.modules.iter_mut().find(|m| m.preset.id == module_id)
                            {
                                let content_type = if is_image {
                                    "image"
                                } else if Path::new(&rel_path)
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(is_supported_audio_extension)
                                {
                                    "audio"
                                } else {
                                    "video"
                                };
                                if !entry.preset.config_json.is_object() {
                                    entry.preset.config_json = serde_json::json!({});
                                }
                                if let Some(obj) = entry.preset.config_json.as_object_mut() {
                                    obj.insert(
                                        "content_type".to_owned(),
                                        serde_json::Value::String(content_type.to_owned()),
                                    );
                                    obj.insert(
                                        "uri".to_owned(),
                                        serde_json::Value::String(rel_path.clone()),
                                    );
                                }
                                self.selected_module_id = Some(module_id.clone());
                                self.module_editor_selection =
                                    Some(ModuleEditorSelection::Module(module_id));
                                self.save_selected_module();
                                self.status_message = self.i18n.t_one(
                                    "status-media-file-imported",
                                    "path",
                                    &rel_path,
                                );
                            }
                        }
                        Err(error) => {
                            self.status_message = self.i18n.t_one(
                                "status-media-file-import-error",
                                "error",
                                error.to_string(),
                            );
                        }
                    }
                }
            }
            NativeDialogOutcome::PickModuleMediaFile { path: None, .. } => {}
        }
    }

    pub(crate) fn run_selected_export(&mut self) {
        let Some(plugin_id) = self.selected_export_plugin.clone() else {
            return;
        };
        let Some(exporter) = self
            .plugin_registry
            .enabled_exporters()
            .into_iter()
            .find(|plugin| plugin.manifest().id == plugin_id)
        else {
            return;
        };
        let manifest = exporter.manifest().clone();
        let plugin_name = self.i18n.plugin_name(&manifest);
        self.request_export_dialog(plugin_id, plugin_name, manifest.file_extensions);
    }

    pub(crate) fn export_current_song_as_pdf(&mut self) {
        let plugin_id = PluginId::new(BUILTIN_EXPORT_PDF_ID);
        let title = self.i18n.t("plugin-builtin-export-pdf-name");
        self.request_export_dialog(plugin_id, title, vec!["pdf".to_owned()]);
    }

    fn request_export_dialog(
        &mut self,
        plugin_id: PluginId,
        filter_name: String,
        extensions: Vec<String>,
    ) {
        self.sync_editor_to_song();
        let ext = extensions
            .first()
            .map(String::as_str)
            .unwrap_or("txt");
        let base_slug = sanitize_slug(if self.song_slug.trim().is_empty() {
            &self.song_title
        } else {
            &self.song_slug
        });
        let default_file_name = format!("{base_slug}.{ext}");
        let dialog_title = format!("{}: {filter_name}", self.i18n.t("cmd-export"));
        self.native_dialogs.request(NativeDialogRequest::ExportFile {
            title: dialog_title,
            filter_name,
            extensions,
            default_file_name,
            plugin_id,
        });
    }

    pub(crate) fn copy_selected_export_to_clipboard(&mut self, ctx: &egui::Context) {
        let Some(plugin_id) = self.selected_export_plugin.clone() else {
            return;
        };
        self.sync_editor_to_song();
        let mut export_song = self.song.clone();
        if !self.active_song_language.trim().is_empty()
            && export_song.languages.contains_key(&self.active_song_language)
        {
            export_song.default_language = self.active_song_language.clone();
        }
        let result = match self
            .plugin_registry
            .enabled_exporters()
            .into_iter()
            .find(|plugin| plugin.manifest().id == plugin_id)
        {
            Some(exporter) => exporter
                .export(&[export_song])
                .map_err(|err| err.to_string())
                .and_then(|bytes| String::from_utf8(bytes).map_err(|err| err.to_string())),
            None => Err("Selected export plugin is not enabled".to_owned()),
        };

        match result {
            Ok(text) => {
                ctx.copy_text(text);
                let msg = self.i18n.t("status-export-copied");
                self.last_export_feedback = Some((true, msg.clone()));
                self.status_message = msg;
            }
            Err(error) => {
                let msg = self.i18n.t_one("status-export-error", "error", error);
                self.last_export_feedback = Some((false, msg.clone()));
                self.status_message = msg;
            }
        }
    }

    fn finish_export_to_path(&mut self, plugin_id: &PluginId, path: &Path) {
        self.sync_editor_to_song();
        let mut export_song = self.song.clone();
        if !self.active_song_language.trim().is_empty()
            && export_song.languages.contains_key(&self.active_song_language)
        {
            export_song.default_language = self.active_song_language.clone();
        }

        let bytes_result: Result<Vec<u8>, String> = if plugin_id.as_str() == BUILTIN_EXPORT_PDF_ID {
            let options = PdfLayoutOptions {
                font_mode: self.export_pdf_font_mode,
                show_chords: self.export_pdf_show_chords,
                ..PdfLayoutOptions::default()
            };
            export_pdf_with_options(&[export_song], &options).map_err(|err| err.to_string())
        } else {
            match self
                .plugin_registry
                .enabled_exporters()
                .into_iter()
                .find(|plugin| plugin.manifest().id == *plugin_id)
            {
                Some(exporter) => exporter
                    .export(&[export_song])
                    .map_err(|err| err.to_string()),
                None => Err("Selected export plugin is not enabled".to_owned()),
            }
        };

        match bytes_result.and_then(|bytes| fs::write(path, bytes).map_err(|err| err.to_string())) {
            Ok(()) => {
                let msg = self.i18n.t_one(
                    "status-export-success",
                    "path",
                    path.display().to_string(),
                );
                self.last_export_feedback = Some((true, msg.clone()));
                self.status_message = msg;
            }
            Err(error) => {
                let msg = self.i18n.t_one("status-export-error", "error", error);
                self.last_export_feedback = Some((false, msg.clone()));
                self.status_message = msg;
            }
        }
    }

    fn automatic_save_path(&self) -> Option<PathBuf> {
        let library_path = self.settings.last_library_path.as_ref()?;
        let short_id = self.song.id.get(..8)?;
        Some(
            library_path
                .join("songs")
                .join(format!("{}-{short_id}.json", self.song.slug)),
        )
    }

    fn rename_and_write_song(
        &self,
        old_path: Option<&std::path::Path>,
        target_path: &std::path::Path,
        json: &str,
    ) -> Result<(), std::io::Error> {
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if target_path.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("target song file already exists: {}", target_path.display()),
            ));
        }
        if let Some(old_path) = old_path {
            fs::rename(old_path, target_path)?;
        }
        fs::write(target_path, json)
    }

    fn update_library_summary(&mut self, old_path: Option<&PathBuf>, path: &PathBuf) {
        let updated = summary_from_song(self.song.clone(), path.clone());
        if let Some(summary) = old_path.and_then(|old_path| {
            self.library_summaries
                .iter_mut()
                .find(|summary| summary.file_path == *old_path)
        }) {
            *summary = updated;
        } else {
            self.library_summaries.push(updated);
        }
        self.mark_library_changed();
    }

    pub(crate) fn sync_editor_to_song(&mut self) {
        self.song.slug = sanitize_slug(&self.song_slug);
        self.song_slug = self.song.slug.clone();
        self.song.musical.original_key = self.song_key.clone();
        self.sync_active_language_layer();

        if let Some(credit) = self
            .song
            .metadata
            .credits
            .iter_mut()
            .find(|credit| credit.role == "artist")
        {
            credit.name = self.artist.clone();
        } else if !self.artist.is_empty() {
            self.song.metadata.credits.push(lyrics_core::model::Credit {
                role: "artist".to_owned(),
                name: self.artist.clone(),
                language: None,
            });
        }
    }
}

impl App for ProjectorCraftApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.check_expired_countdown_overlays();
        self.tick_background_services(ui.ctx());
        if let Some(outcome) = self.native_dialogs.step(ui.ctx(), frame) {
            self.handle_native_dialog_outcome(outcome);
        }
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Title(self.window_title()));
        crate::ui::draw(self, ui);
        if self.native_dialogs.has_queued() {
            if let Some(outcome) = self.native_dialogs.step(ui.ctx(), frame) {
                self.handle_native_dialog_outcome(outcome);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_used_component_removes_all_arrangement_instances() {
        let mut components = vec![ArrangementComponent {
            id: 7,
            section_type: "chorus".to_owned(),
            label: "Chorus".to_owned(),
            chordpro: "Repeated".to_owned(),
            locked: false,
        }];
        let mut sections = vec![
            ArrangementSection {
                id: "c1".to_owned(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: "Repeated".to_owned(),
                component_id: Some(7),
                locked: false,
            },
            ArrangementSection {
                id: "c2".to_owned(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: "Repeated".to_owned(),
                component_id: Some(7),
                locked: false,
            },
        ];

        ProjectorCraftApp::delete_component_data(&mut components, &mut sections, 7);

        assert!(components.is_empty());
        assert!(sections.is_empty());
    }

    #[test]
    fn arrangement_components_are_unique_by_content_when_ids_differ() {
        let mut sections = vec![
            ArrangementSection {
                id: "v1".to_owned(),
                section_type: "verse".to_owned(),
                label: "Verse 1".to_owned(),
                chordpro: "First".to_owned(),
                component_id: None,
                locked: false,
            },
            ArrangementSection {
                id: "c2".to_owned(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: "Repeated".to_owned(),
                component_id: None,
                locked: false,
            },
            ArrangementSection {
                id: "c1".to_owned(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: "Repeated".to_owned(),
                component_id: None,
                locked: false,
            },
        ];

        let components = ProjectorCraftApp::build_arrangement_components(&mut sections);

        assert_eq!(components.len(), 2);
        assert_eq!(sections[0].component_id, Some(1));
        assert_eq!(sections[1].component_id, Some(2));
        assert_eq!(sections[2].component_id, Some(2));
    }

    #[test]
    fn arrangement_components_are_unique_by_content_when_ids_are_missing() {
        let mut sections = vec![
            ArrangementSection {
                id: String::new(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: "Repeated".to_owned(),
                component_id: None,
                locked: false,
            },
            ArrangementSection {
                id: String::new(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: "Repeated".to_owned(),
                component_id: None,
                locked: false,
            },
            ArrangementSection {
                id: String::new(),
                section_type: "verse".to_owned(),
                label: "Verse".to_owned(),
                chordpro: "Different".to_owned(),
                component_id: None,
                locked: false,
            },
        ];

        let components = ProjectorCraftApp::build_arrangement_components(&mut sections);

        assert_eq!(components.len(), 2);
        assert_eq!(sections[0].component_id, Some(1));
        assert_eq!(sections[1].component_id, Some(1));
        assert_eq!(sections[2].component_id, Some(2));
    }

    #[test]
    fn component_sync_respects_locked_sections() {
        let component = ArrangementComponent {
            id: 7,
            section_type: "chorus".to_owned(),
            label: "Chorus".to_owned(),
            chordpro: "Updated component text".to_owned(),
            locked: false,
        };
        let mut sections = vec![
            ArrangementSection {
                id: "c1".to_owned(),
                section_type: "verse".to_owned(),
                label: "Old label".to_owned(),
                chordpro: "Old text".to_owned(),
                component_id: Some(7),
                locked: false,
            },
            ArrangementSection {
                id: "c2".to_owned(),
                section_type: "verse".to_owned(),
                label: "Locked label".to_owned(),
                chordpro: "Locked text".to_owned(),
                component_id: Some(7),
                locked: true,
            },
        ];

        ProjectorCraftApp::sync_component_data(&mut sections, &[component]);

        assert_eq!(sections[0].section_type, "chorus");
        assert_eq!(sections[0].label, "Chorus");
        assert_eq!(sections[0].chordpro, "Updated component text");
        assert_eq!(sections[1].section_type, "verse");
        assert_eq!(sections[1].label, "Locked label");
        assert_eq!(sections[1].chordpro, "Locked text");
    }

    #[test]
    fn arrangement_sections_can_be_reordered() {
        let mut sections = vec![
            ArrangementSection {
                id: "v1".to_owned(),
                section_type: "verse".to_owned(),
                label: "Verse 1".to_owned(),
                chordpro: String::new(),
                component_id: None,
                locked: false,
            },
            ArrangementSection {
                id: "c1".to_owned(),
                section_type: "chorus".to_owned(),
                label: "Chorus".to_owned(),
                chordpro: String::new(),
                component_id: None,
                locked: false,
            },
            ArrangementSection {
                id: "v2".to_owned(),
                section_type: "verse".to_owned(),
                label: "Verse 2".to_owned(),
                chordpro: String::new(),
                component_id: None,
                locked: false,
            },
        ];

        ProjectorCraftApp::move_arrangement_section(&mut sections, 0, 2);

        assert_eq!(sections[0].id, "c1");
        assert_eq!(sections[1].id, "v1");
        assert_eq!(sections[2].id, "v2");
    }

    #[test]
    fn component_drop_inserts_before_target_section() {
        let mut sections = vec![ArrangementSection {
            id: "v1".to_owned(),
            section_type: "verse".to_owned(),
            label: "Verse 1".to_owned(),
            chordpro: "First".to_owned(),
            component_id: None,
            locked: false,
        }];
        let components = vec![ArrangementComponent {
            id: 9,
            section_type: "chorus".to_owned(),
            label: "Chorus".to_owned(),
            chordpro: "New component".to_owned(),
            locked: false,
        }];

        ProjectorCraftApp::insert_component_section(&mut sections, &components, 0, 9);

        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].section_type, "chorus");
        assert_eq!(sections[0].chordpro, "New component");
        assert_eq!(sections[1].label, "Verse 1");
    }

    #[test]
    fn pointer_drop_targets_card_at_any_height() {
        let rects = [
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 50.0)),
            egui::Rect::from_min_max(egui::pos2(0.0, 60.0), egui::pos2(100.0, 110.0)),
        ];

        assert_eq!(
            ProjectorCraftApp::insertion_index_for_pointer(&rects, 25.0),
            0
        );
        assert_eq!(
            ProjectorCraftApp::insertion_index_for_pointer(&rects, 55.0),
            1
        );
        assert_eq!(
            ProjectorCraftApp::insertion_index_for_pointer(&rects, 80.0),
            1
        );
        assert_eq!(
            ProjectorCraftApp::insertion_index_for_pointer(&rects, 120.0),
            2
        );
    }

    #[test]
    fn syllable_counts_are_approximate_and_multilingual() {
        use lyrics_core::chordpro::count_syllables;

        assert_eq!(count_syllables("[C]Amazing [G]grace"), 5);
        assert_eq!(count_syllables("schau toi"), 2);
        assert_eq!(count_syllables("こんにちは"), 5);
        assert_eq!(count_syllables("안녕하세요"), 5);
        assert_eq!(count_syllables("Привет"), 2);
    }

    #[test]
    fn control_screen_is_non_removable_while_additional_screens_can_be_added() {
        let mut screens = vec![DisplayScreenConfig {
            id: 1,
            role: DisplayScreenRole::Control,
            name: "Control Screen".to_owned(),
            removable: false,
            inherit_default_style: true,
            style: PresentationStyle::light_default(),
        }];
        screens.push(DisplayScreenConfig {
            id: 2,
            role: DisplayScreenRole::Musician,
            name: "Musician Screen 1".to_owned(),
            removable: true,
            inherit_default_style: false,
            style: PresentationStyle::for_role(DisplayScreenRole::Musician, false),
        });
        screens.push(DisplayScreenConfig {
            id: 3,
            role: DisplayScreenRole::Audience,
            name: "Audience Screen 1".to_owned(),
            removable: true,
            inherit_default_style: false,
            style: PresentationStyle::for_role(DisplayScreenRole::Audience, false),
        });

        screens.retain(|screen| !(screen.id == 1 && screen.removable));
        assert_eq!(screens.len(), 3);
        assert_eq!(screens[0].role, DisplayScreenRole::Control);

        screens.retain(|screen| !(screen.id == 2 && screen.removable));
        assert_eq!(screens.len(), 2);
        assert_eq!(screens[1].role, DisplayScreenRole::Audience);
    }

    #[test]
    fn next_playable_playlist_item_skips_group_headers() {
        let items = vec![
            PlaylistItem {
                id: 1,
                title: "Intro".to_owned(),
                kind: PlaylistItemKind::GroupHeader {
                    collapsed: false,
                    template_id: Some("tpl-intro".to_owned()),
                },
            },
            PlaylistItem {
                id: 2,
                title: "Welcome".to_owned(),
                kind: PlaylistItemKind::ContentModule {
                    module_id: "m1".to_owned(),
                },
            },
            PlaylistItem {
                id: 3,
                title: "Worship".to_owned(),
                kind: PlaylistItemKind::GroupHeader {
                    collapsed: false,
                    template_id: Some("tpl-worship".to_owned()),
                },
            },
            PlaylistItem {
                id: 4,
                title: "Morning Light".to_owned(),
                kind: PlaylistItemKind::Song {
                    path: PathBuf::from("morning-light.json"),
                    language: "en".to_owned(),
                },
            },
        ];

        assert_eq!(next_playable_playlist_item_id(&items, None), Some(2));
        assert_eq!(next_playable_playlist_item_id(&items, Some(2)), Some(4));
        assert_eq!(next_playable_playlist_item_id(&items, Some(4)), None);

        assert_eq!(
            enclosing_group_template_id(&items, 2).as_deref(),
            Some("tpl-intro")
        );
        assert_eq!(
            enclosing_group_template_id(&items, 4).as_deref(),
            Some("tpl-worship")
        );
    }
}

pub(crate) fn enclosing_group_template_id(items: &[PlaylistItem], item_id: usize) -> Option<String> {
    let idx = items.iter().position(|item| item.id == item_id)?;
    for prev in items[..idx].iter().rev() {
        if let PlaylistItemKind::GroupHeader { template_id, .. } = &prev.kind {
            return template_id.clone();
        }
    }
    None
}

pub(crate) fn next_playable_playlist_item_id(
    items: &[PlaylistItem],
    current_id: Option<usize>,
) -> Option<usize> {
    let start_idx = match current_id {
        Some(id) => items.iter().position(|item| item.id == id).map(|pos| pos + 1)?,
        None => 0,
    };
    items[start_idx..]
        .iter()
        .find(|item| item.kind.is_playable())
        .map(|item| item.id)
}
