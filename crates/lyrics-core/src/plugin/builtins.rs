use std::sync::Arc;

use serde_json::{Value, json};

use crate::model::{CURRENT_SCHEMA_VERSION, Song};
use crate::{
    ai_lyrics, audio_tags, export, guitarpro, karaoke_midi, lilypond, lrc, lyricsfile, musicxml,
    onsong, openlp, openlyrics, opensong, powerpraise, pptx, propresenter, quelea, rtf, songbeamer,
    songbookpro, songselect, subtitles, ultrastar,
};

use super::registry::PluginRegistry;
use super::traits::{
    ContentPlugin, DataSourcePlugin, DisplayAddonPlugin, EditorPlugin, ExportPlugin, ImportPlugin,
    Plugin, TransitionPlugin, TriggerPlugin,
};
use super::types::{
    AddonPayload, ContentDescriptor, DataSourceResult, DisplayTarget, PluginError, PluginId,
    PluginKind, PluginManifest, TransitionEffect, TransitionSpec, TriggerEvent,
};

pub const BUILTIN_IMPORT_SONGBOOKPRO_ID: &str = "builtin.import.songbookpro";
pub const BUILTIN_IMPORT_OPENLYRICS_ID: &str = "builtin.import.openlyrics";
pub const BUILTIN_IMPORT_OPENSONG_ID: &str = "builtin.import.opensong";
pub const BUILTIN_IMPORT_OPENLP_ID: &str = "builtin.import.openlp";
pub const BUILTIN_IMPORT_QUELEA_ID: &str = "builtin.import.quelea";
pub const BUILTIN_IMPORT_PROPRESENTER_ID: &str = "builtin.import.propresenter";
pub const BUILTIN_IMPORT_POWERPRAISE_ID: &str = "builtin.import.powerpraise";
pub const BUILTIN_IMPORT_PPTX_ID: &str = "builtin.import.pptx";
pub const BUILTIN_IMPORT_RTF_ID: &str = "builtin.import.rtf";
pub const BUILTIN_IMPORT_LRC_ID: &str = "builtin.import.lrc";
pub const BUILTIN_IMPORT_LYRICSFILE_ID: &str = "builtin.import.lyricsfile";
pub const BUILTIN_IMPORT_SUBTITLES_ID: &str = "builtin.import.subtitles";
pub const BUILTIN_IMPORT_ULTRASTAR_ID: &str = "builtin.import.ultrastar";
pub const BUILTIN_IMPORT_AUDIO_TAGS_ID: &str = "builtin.import.audio_tags";
pub const BUILTIN_IMPORT_KARAOKE_MIDI_ID: &str = "builtin.import.karaoke_midi";
pub const BUILTIN_IMPORT_MUSICXML_ID: &str = "builtin.import.musicxml";
pub const BUILTIN_IMPORT_LILYPOND_ID: &str = "builtin.import.lilypond";
pub const BUILTIN_IMPORT_GUITARPRO_ID: &str = "builtin.import.guitarpro";
pub const BUILTIN_IMPORT_SONGSELECT_CHORDPRO_ID: &str = "builtin.import.songselect_chordpro";
pub const BUILTIN_IMPORT_SONGBEAMER_ID: &str = "builtin.import.songbeamer";
pub const BUILTIN_IMPORT_ONSONG_ID: &str = "builtin.import.onsong";
pub const BUILTIN_IMPORT_CHORDS_OVER_LYRICS_ID: &str = "builtin.import.chords_over_lyrics";
pub const BUILTIN_IMPORT_AI_LYRICS_ID: &str = "builtin.import.ai_lyrics";
pub const BUILTIN_EXPORT_SONGBOOKPRO_ID: &str = "builtin.export.songbookpro";
pub const BUILTIN_EXPORT_AI_LYRICS_ID: &str = "builtin.export.ai_lyrics";
pub const BUILTIN_EXPORT_CHORDPRO_ID: &str = "builtin.export.chordpro";
pub const BUILTIN_EXPORT_CHORDS_OVER_LYRICS_ID: &str = "builtin.export.chords_over_lyrics";
pub const BUILTIN_EXPORT_SONGBEAMER_ID: &str = "builtin.export.songbeamer";
pub const BUILTIN_EXPORT_OPENLYRICS_ID: &str = "builtin.export.openlyrics";
pub const BUILTIN_EXPORT_OPENSONG_ID: &str = "builtin.export.opensong";
pub const BUILTIN_EXPORT_MUSICXML_ID: &str = "builtin.export.musicxml";
pub const BUILTIN_EXPORT_PDF_ID: &str = "builtin.export.pdf";
pub const BUILTIN_ADDON_INFOBOX_ID: &str = "builtin.addon.infobox";
pub const BUILTIN_ADDON_CLOCK_ID: &str = "builtin.addon.clock";
pub const BUILTIN_ADDON_TEAM_CHAT_ID: &str = "builtin.addon.team_chat";
pub const BUILTIN_CONTENT_IMAGE_ID: &str = "builtin.content.image";
pub const BUILTIN_CONTENT_MEDIA_ID: &str = "builtin.content.media";
pub const BUILTIN_CONTENT_SCHEDULE_ID: &str = "builtin.content.schedule";
pub const BUILTIN_CONTENT_FREETEXT_ID: &str = "builtin.content.freetext";
pub const BUILTIN_DATASOURCE_BIBLE_ID: &str = "builtin.datasource.bible";
pub const BUILTIN_TRIGGER_WEBHOOK_ID: &str = "builtin.trigger.webhook";
pub const BUILTIN_EDITOR_DUMMY_LYRICS_ID: &str = "builtin.editor.dummy_lyrics";
pub const BUILTIN_TRANSITION_FADE_ID: &str = "builtin.transition.fade";

const BUILTIN_AUTHOR: &str = "ProjectorCraft";
const BUILTIN_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn register_builtin_plugins(registry: &mut PluginRegistry) {
    registry.register_importer(Arc::new(SongbookProImportPlugin::new()));
    registry.register_importer(Arc::new(OpenLyricsImportPlugin::new()));
    registry.register_importer(Arc::new(OpenSongImportPlugin::new()));
    registry.register_importer(Arc::new(OpenLpImportPlugin::new()));
    registry.register_importer(Arc::new(QueleaImportPlugin::new()));
    registry.register_importer(Arc::new(ProPresenterImportPlugin::new()));
    registry.register_importer(Arc::new(PowerPraiseImportPlugin::new()));
    registry.register_importer(Arc::new(PptxImportPlugin::new()));
    registry.register_importer(Arc::new(RtfImportPlugin::new()));
    registry.register_importer(Arc::new(LrcImportPlugin::new()));
    registry.register_importer(Arc::new(LyricsFileImportPlugin::new()));
    registry.register_importer(Arc::new(SubtitlesImportPlugin::new()));
    registry.register_importer(Arc::new(UltraStarImportPlugin::new()));
    registry.register_importer(Arc::new(AudioTagsImportPlugin::new()));
    registry.register_importer(Arc::new(KaraokeMidiImportPlugin::new()));
    registry.register_importer(Arc::new(MusicXmlImportPlugin::new()));
    registry.register_importer(Arc::new(LilyPondImportPlugin::new()));
    registry.register_importer(Arc::new(GuitarProImportPlugin::new()));
    registry.register_importer(Arc::new(SongSelectChordProImportPlugin::new()));
    registry.register_importer(Arc::new(SongBeamerImportPlugin::new()));
    registry.register_importer(Arc::new(OnSongImportPlugin::new()));
    registry.register_importer(Arc::new(ChordsOverLyricsImportPlugin::new()));
    registry.register_importer(Arc::new(AiLyricsImportPlugin::new()));
    registry.register_exporter(Arc::new(SongbookProExportPlugin::new()));
    registry.register_exporter(Arc::new(AiLyricsExportPlugin::new()));
    registry.register_exporter(Arc::new(ChordProExportPlugin::new()));
    registry.register_exporter(Arc::new(ChordsOverLyricsExportPlugin::new()));
    registry.register_exporter(Arc::new(SongBeamerExportPlugin::new()));
    registry.register_exporter(Arc::new(OpenLyricsExportPlugin::new()));
    registry.register_exporter(Arc::new(OpenSongExportPlugin::new()));
    registry.register_exporter(Arc::new(MusicXmlExportPlugin::new()));
    registry.register_exporter(Arc::new(PdfExportPlugin::new()));
    registry.register_display_addon(Arc::new(InfoBoxAddonPlugin::new()));
    registry.register_display_addon(Arc::new(ClockAddonPlugin::new()));
    registry.register_display_addon(Arc::new(TeamChatAddonPlugin::new()));
    registry.register_content(Arc::new(ImageContentPlugin::new()));
    registry.register_content(Arc::new(MediaContentPlugin::new()));
    registry.register_content(Arc::new(ScheduleContentPlugin::new()));
    registry.register_content(Arc::new(FreeTextContentPlugin::new()));
    registry.register_data_source(Arc::new(BibleDataSourcePlugin::new()));
    registry.register_trigger(Arc::new(WebhookTriggerPlugin::new()));
    registry.register_editor(Arc::new(DummyLyricsEditorPlugin::new()));
    registry.register_transition(Arc::new(FadeTransitionPlugin::new()));
}

/// Built-in SongbookPro v1 importer wrapping `lyrics_core::songbookpro`.
pub struct SongbookProImportPlugin {
    manifest: PluginManifest,
}

impl SongbookProImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_SONGBOOKPRO_ID),
                name: "SongbookPro v1".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs and chords from SongbookPro archives (.sync, .sbpbackup) or single JSON song files (.json)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec![
                    "sync".to_owned(),
                    "sbpbackup".to_owned(),
                    "json".to_owned(),
                ],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for SongbookProImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SongbookProImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for SongbookProImportPlugin {
    fn import(&self, input: &[u8], _filename: &str) -> Result<Vec<Song>, PluginError> {
        songbookpro::import_bytes(input)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in OpenLyrics XML (v0.7 / v0.8 / v0.9) importer wrapping `lyrics_core::openlyrics`.
pub struct OpenLyricsImportPlugin {
    manifest: PluginManifest,
}

impl OpenLyricsImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_OPENLYRICS_ID),
                name: "OpenLyrics XML".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, multilingual verses, and chords from OpenLyrics XML files (.xml, v0.8/v0.9)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for OpenLyricsImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OpenLyricsImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for OpenLyricsImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        openlyrics::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in CCLI SongSelect ChordPro importer wrapping `lyrics_core::songselect`.
pub struct SongSelectChordProImportPlugin {
    manifest: PluginManifest,
}

impl SongSelectChordProImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_SONGSELECT_CHORDPRO_ID),
                name: "CCLI SongSelect (ChordPro)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, CCLI metadata, sections, and chords from CCLI SongSelect ChordPro files (.txt, .cho, .chopro, .chordpro, .pro)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec![
                    "txt".to_owned(),
                    "cho".to_owned(),
                    "chopro".to_owned(),
                    "chordpro".to_owned(),
                    "pro".to_owned(),
                ],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for SongSelectChordProImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SongSelectChordProImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for SongSelectChordProImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        songselect::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in SongBeamer (`.sng`) importer wrapping `lyrics_core::songbeamer`.
pub struct SongBeamerImportPlugin {
    manifest: PluginManifest,
}

impl SongBeamerImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_SONGBEAMER_ID),
                name: "SongBeamer (.sng)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, multilingual tracks, Base64 chords, and notes from SongBeamer files (.sng)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["sng".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for SongBeamerImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SongBeamerImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for SongBeamerImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        songbeamer::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in OnSong (`.onsong`, `.txt`) importer wrapping `lyrics_core::onsong`.
pub struct OnSongImportPlugin {
    manifest: PluginManifest,
}

impl OnSongImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_ONSONG_ID),
                name: "OnSong (.onsong)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, metadata headers, Flow arrangements, and chords-over-lyrics from OnSong files (.onsong, .txt)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["onsong".to_owned(), "txt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for OnSongImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OnSongImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for OnSongImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        onsong::import_onsong_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in generic Chords-over-Lyrics importer (plain-text copy & paste or `.txt` files).
pub struct ChordsOverLyricsImportPlugin {
    manifest: PluginManifest,
}

impl ChordsOverLyricsImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_CHORDS_OVER_LYRICS_ID),
                name: "Chords-over-Lyrics (Text)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import generic chords-over-lyrics text charts (via copy & paste or .txt files) without requiring metadata headers."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["txt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ChordsOverLyricsImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ChordsOverLyricsImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for ChordsOverLyricsImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        onsong::import_chords_over_lyrics_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in OpenSong XML & OpenSongApp `.osb` backup archive importer wrapping
/// `lyrics_core::opensong`.
pub struct OpenSongImportPlugin {
    manifest: PluginManifest,
}

impl OpenSongImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_OPENSONG_ID),
                name: "OpenSong".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import single OpenSong XML files (no extension, .xml, .ons) or complete OpenSongApp library backups (.osb)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["osb".to_owned(), "xml".to_owned(), "ons".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for OpenSongImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OpenSongImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for OpenSongImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        opensong::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in OpenLP v2/v3 SQLite database importer wrapping `lyrics_core::openlp`.
pub struct OpenLpImportPlugin {
    manifest: PluginManifest,
}

impl OpenLpImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_OPENLP_ID),
                name: "OpenLP (v2 / v3)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import song libraries from OpenLP v2 and v3 SQLite databases (.sqlite, .sqlite3, .db), including authors, songbooks, topics, verse order, and chords."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["sqlite".to_owned(), "sqlite3".to_owned(), "db".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for OpenLpImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OpenLpImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for OpenLpImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        openlp::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in Quelea Song Pack (`.qsp`) and Quelea XML importer wrapping `lyrics_core::quelea`.
pub struct QueleaImportPlugin {
    manifest: PluginManifest,
}

impl QueleaImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_QUELEA_ID),
                name: "Quelea (.qsp / .xml)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, chords, and multilingual translations from Quelea Song Packs (.qsp) or Quelea XML files (.xml)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["qsp".to_owned(), "xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for QueleaImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for QueleaImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for QueleaImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        quelea::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in AI music lyrics importer (Suno, Udio, etc. `.txt` or copy & paste).
pub struct AiLyricsImportPlugin {
    manifest: PluginManifest,
}

impl AiLyricsImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_AI_LYRICS_ID),
                name: "AI Lyrics (Suno / Udio / Text)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import AI-style lyric sheets (Suno, Udio, etc. via .txt or copy & paste) with descriptive [section] tags and automatic deduplication."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["txt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for AiLyricsImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for AiLyricsImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for AiLyricsImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        ai_lyrics::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in ProPresenter 5 / 6 (`.pro5`, `.pro6`, `.pro5x`, `.pro6x`) importer wrapping
/// `lyrics_core::propresenter`.
pub struct ProPresenterImportPlugin {
    manifest: PluginManifest,
}

impl ProPresenterImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_PROPRESENTER_ID),
                name: "ProPresenter 5 / 6 (.pro5, .pro6)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, CCLI metadata, slide groups, and arrangements from ProPresenter 5/6 files (.pro5, .pro6) and bundles (.pro5x, .pro6x)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec![
                    "pro5".to_owned(),
                    "pro6".to_owned(),
                    "pro5x".to_owned(),
                    "pro6x".to_owned(),
                ],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ProPresenterImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ProPresenterImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for ProPresenterImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        propresenter::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in PowerPraise 3 (`.ppl`) XML song importer wrapping `lyrics_core::powerpraise`.
pub struct PowerPraiseImportPlugin {
    manifest: PluginManifest,
}

impl PowerPraiseImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_POWERPRAISE_ID),
                name: "PowerPraise 3 (.ppl)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import songs, sections, presentation order, copyright/source info, and optional translations from PowerPraise 3 XML files (.ppl)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["ppl".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for PowerPraiseImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for PowerPraiseImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for PowerPraiseImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        powerpraise::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in Rich Text Format (`.rtf`) song importer wrapping `lyrics_core::rtf`.
pub struct RtfImportPlugin {
    manifest: PluginManifest,
}

impl RtfImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_RTF_ID),
                name: "Rich Text Format (.rtf)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import lyrics, optional chords-over-lyrics, and document metadata from Rich Text Format files (.rtf)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["rtf".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for RtfImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for RtfImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for RtfImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        rtf::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in PowerPoint / DeckCraft (`.pptx`) text-only importer wrapping `lyrics_core::pptx`.
pub struct PptxImportPlugin {
    manifest: PluginManifest,
}

impl PptxImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_PPTX_ID),
                name: "PowerPoint / DeckCraft (.pptx)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import plain text slides from PowerPoint or DeckCraft presentations (.pptx) with automatic Chorus deduplication (ignores images, styling, and animations)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["pptx".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for PptxImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for PptxImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for PptxImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        pptx::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in LyRiCs (`.lrc`) synchronized lyrics importer wrapping `lyrics_core::lrc`.
pub struct LrcImportPlugin {
    manifest: PluginManifest,
}

impl LrcImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_LRC_ID),
                name: "LyRiCs (.lrc)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import synchronized lyrics, ID metadata (title, artist, album, duration), and Enhanced LRC files (.lrc) with automatic Chorus deduplication."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["lrc".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for LrcImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for LrcImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for LrcImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        lrc::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in Lyricsfile / LRCLIB YAML (`.lyricsfile.yaml`, `.yaml`, `.yml`) importer wrapping
/// `lyrics_core::lyricsfile`.
pub struct LyricsFileImportPlugin {
    manifest: PluginManifest,
}

impl LyricsFileImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_LYRICSFILE_ID),
                name: "Lyricsfile / LRCLIB (.lyricsfile.yaml, .yaml)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import plain, line-synced, and word-synced lyrics plus metadata from Lyricsfile / LRCLIB YAML files (.lyricsfile.yaml, .yaml, .yml)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["yaml".to_owned(), "yml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for LyricsFileImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for LyricsFileImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for LyricsFileImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        lyricsfile::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in YouTube / Subtitle (`.vtt`, `.srt`) importer wrapping `lyrics_core::subtitles`.
pub struct SubtitlesImportPlugin {
    manifest: PluginManifest,
}

impl SubtitlesImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_SUBTITLES_ID),
                name: "YouTube Subtitles (.vtt, .srt)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import lyrics from WebVTT (.vtt) and SubRip (.srt) subtitle files (including YouTube auto-captions with roll-up deduplication and automatic Chorus detection)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["vtt".to_owned(), "srt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for SubtitlesImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SubtitlesImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for SubtitlesImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        subtitles::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in UltraStar Deluxe / Karedi (`.txt`) importer wrapping `lyrics_core::ultrastar`.
pub struct UltraStarImportPlugin {
    manifest: PluginManifest,
}

impl UltraStarImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_ULTRASTAR_ID),
                name: "UltraStar Deluxe / Karedi (.txt)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import lyrics, metadata, BPM, duets (P1/P2), and sections from UltraStar Deluxe / Karedi karaoke text files (.txt) or copy & paste."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["txt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for UltraStarImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for UltraStarImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for UltraStarImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        ultrastar::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in audio / media file tag importer powered by `lofty` (`lyrics_core::audio_tags`).
pub struct AudioTagsImportPlugin {
    manifest: PluginManifest,
}

impl AudioTagsImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_AUDIO_TAGS_ID),
                name: "Audio / Media Tags (.mp3, .flac, .ogg, .opus, .wav, .m4a)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import metadata tags (title, artist, album, year, BPM, key, duration, ISRC, and optional embedded lyrics) from audio files to create a new song or enrich the currently open song."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec![
                    "mp3".to_owned(),
                    "flac".to_owned(),
                    "ogg".to_owned(),
                    "opus".to_owned(),
                    "wav".to_owned(),
                    "m4a".to_owned(),
                    "mp4".to_owned(),
                    "aac".to_owned(),
                    "aiff".to_owned(),
                    "aif".to_owned(),
                    "wv".to_owned(),
                    "ape".to_owned(),
                    "mpc".to_owned(),
                    "spx".to_owned(),
                    "dsf".to_owned(),
                    "dff".to_owned(),
                ],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for AudioTagsImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for AudioTagsImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for AudioTagsImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        audio_tags::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in MIDI Karaoke (`.kar`, `.mid`, `.midi`) importer wrapping `lyrics_core::karaoke_midi`.
pub struct KaraokeMidiImportPlugin {
    manifest: PluginManifest,
}

impl KaraokeMidiImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_KARAOKE_MIDI_ID),
                name: "MIDI Karaoke (.kar, .mid)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import embedded lyrics, tempo, key, time signature, and Yamaha XF chords from Karaoke MIDI files (.kar, .mid, .midi)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["kar".to_owned(), "mid".to_owned(), "midi".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for KaraokeMidiImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for KaraokeMidiImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for KaraokeMidiImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        karaoke_midi::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in MusicXML (`.musicxml`, `.xml`) score importer wrapping `lyrics_core::musicxml`.
pub struct MusicXmlImportPlugin {
    manifest: PluginManifest,
}

impl MusicXmlImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_MUSICXML_ID),
                name: "MusicXML (.musicxml, .xml)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import lyrics, harmony chords, key, tempo, time signature, and rehearsal sections from MusicXML scores (.musicxml, .xml)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["musicxml".to_owned(), "xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for MusicXmlImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MusicXmlImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for MusicXmlImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        musicxml::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in LilyPond (`.ly`) score importer wrapping `lyrics_core::lilypond`.
pub struct LilyPondImportPlugin {
    manifest: PluginManifest,
}

impl LilyPondImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_LILYPOND_ID),
                name: "LilyPond (.ly)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import lyrics, chordmode chords, key, tempo, time signature, and stanzas from LilyPond notation files (.ly)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["ly".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for LilyPondImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for LilyPondImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for LilyPondImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        lilypond::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in Guitar Pro (`.gp`, `.gpx`, `.gp5`) importer wrapping `lyrics_core::guitarpro`.
pub struct GuitarProImportPlugin {
    manifest: PluginManifest,
}

impl GuitarProImportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_IMPORT_GUITARPRO_ID),
                name: "Guitar Pro (.gp, .gpx, .gp5)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Import lyrics, metadata, key, tempo, time signature, and chords from Guitar Pro 5/6/7/8 files (.gp, .gpx, .gp5; not GPS .gpx tracks)."
                        .to_owned(),
                kind: PluginKind::Import,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["gp".to_owned(), "gpx".to_owned(), "gp5".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for GuitarProImportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for GuitarProImportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ImportPlugin for GuitarProImportPlugin {
    fn import(&self, input: &[u8], filename: &str) -> Result<Vec<Song>, PluginError> {
        guitarpro::import_bytes(input, filename)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in stub exporter for SongbookPro format (disabled by default until export is implemented).
pub struct SongbookProExportPlugin {
    manifest: PluginManifest,
}

impl SongbookProExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_SONGBOOKPRO_ID),
                name: "SongbookPro Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export ProjectorCraft songs into SongbookPro-compatible JSON."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["json".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for SongbookProExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SongbookProExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for SongbookProExportPlugin {
    fn export(&self, _songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        Err(PluginError::NotImplemented(
            "SongbookPro export is not implemented yet".to_owned(),
        ))
    }
}

/// Built-in AI Lyrics exporter for Suno / Udio (`.txt`), disabled by default.
pub struct AiLyricsExportPlugin {
    manifest: PluginManifest,
}

impl AiLyricsExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_AI_LYRICS_ID),
                name: "AI Lyrics Export (Suno / Udio)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export chord-free lyrics with [section] tags in full arrangement order for AI music tools like Suno or Udio (.txt)."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["txt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for AiLyricsExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for AiLyricsExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for AiLyricsExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::ai_lyrics::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in ChordPro exporter (`.cho`, `.chopro`, `.chordpro`), disabled by default.
pub struct ChordProExportPlugin {
    manifest: PluginManifest,
}

impl ChordProExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_CHORDPRO_ID),
                name: "ChordPro Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs into standard ChordPro text files (.cho, .chopro, .chordpro) with metadata directives and sections."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["cho".to_owned(), "chopro".to_owned(), "chordpro".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ChordProExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ChordProExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for ChordProExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::chordpro::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in Chords-over-Lyrics plain-text exporter (`.txt`), disabled by default.
pub struct ChordsOverLyricsExportPlugin {
    manifest: PluginManifest,
}

impl ChordsOverLyricsExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_CHORDS_OVER_LYRICS_ID),
                name: "Chords-over-Lyrics Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs as monospaced Chords-over-Lyrics plain text (.txt) for editors and lead sheets."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["txt".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ChordsOverLyricsExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ChordsOverLyricsExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for ChordsOverLyricsExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::chords_over_lyrics::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in SongBeamer exporter (`.sng`), disabled by default.
pub struct SongBeamerExportPlugin {
    manifest: PluginManifest,
}

impl SongBeamerExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_SONGBEAMER_ID),
                name: "SongBeamer Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs into SongBeamer (.sng) format including Base64 chords, comments, verse order, and multilingual tracks."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["sng".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for SongBeamerExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for SongBeamerExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for SongBeamerExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::songbeamer::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in OpenLyrics XML exporter (`.xml`), disabled by default.
pub struct OpenLyricsExportPlugin {
    manifest: PluginManifest,
}

impl OpenLyricsExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_OPENLYRICS_ID),
                name: "OpenLyrics XML Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs into OpenLyrics v0.9 XML (.xml) with chords, metadata, verse order, and multilingual verses."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for OpenLyricsExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OpenLyricsExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for OpenLyricsExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::openlyrics::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in OpenSong XML exporter (`.xml`), disabled by default.
pub struct OpenSongExportPlugin {
    manifest: PluginManifest,
}

impl OpenSongExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_OPENSONG_ID),
                name: "OpenSong Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs into OpenSong XML (.xml) with aligned chord lines, presentation order, and metadata."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for OpenSongExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OpenSongExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for OpenSongExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::opensong::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in MusicXML 4.0 exporter (`.musicxml`, `.xml`), disabled by default.
pub struct MusicXmlExportPlugin {
    manifest: PluginManifest,
}

impl MusicXmlExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_MUSICXML_ID),
                name: "MusicXML Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs into MusicXML 4.0 (.musicxml) with harmony chords, lyrics, key, tempo, and rehearsal marks for notation software."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["musicxml".to_owned(), "xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for MusicXmlExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MusicXmlExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for MusicXmlExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::musicxml::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in printable PDF sheet layout exporter (`.pdf`), disabled by default.
pub struct PdfExportPlugin {
    manifest: PluginManifest,
}

impl PdfExportPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EXPORT_PDF_ID),
                name: "PDF / Print Sheet Export".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Export songs as clean printable A4 PDF lead sheets (proportional sans-serif or monospaced font) using ProjectorCraft's print layout."
                    .to_owned(),
                kind: PluginKind::Export,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: vec!["pdf".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for PdfExportPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for PdfExportPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ExportPlugin for PdfExportPlugin {
    fn export(&self, songs: &[Song]) -> Result<Vec<u8>, PluginError> {
        export::pdf::export_songs(songs)
            .map_err(|error| PluginError::ExecutionFailed(error.to_string()))
    }
}

/// Built-in Infobox display addon (defaults to Beamer + Audience).
pub struct InfoBoxAddonPlugin {
    manifest: PluginManifest,
}

impl InfoBoxAddonPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_ADDON_INFOBOX_ID),
                name: "Info Box".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Display announcement banners or info boxes on selected screens."
                    .to_owned(),
                kind: PluginKind::DisplayAddon,
                default_enabled: true,
                default_targets: vec![DisplayTarget::Beamer, DisplayTarget::Audience],
                supported_targets: DisplayTarget::OUTPUT_TARGETS.to_vec(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for InfoBoxAddonPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for InfoBoxAddonPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl DisplayAddonPlugin for InfoBoxAddonPlugin {
    fn render_payload(&self, config_json: &Value) -> Result<AddonPayload, PluginError> {
        let text = config_json
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| PluginError::InvalidConfig("infobox requires non-empty 'text'".to_owned()))?;
        let title = config_json
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned);

        Ok(AddonPayload {
            schema_version: CURRENT_SCHEMA_VERSION,
            addon_type: "infobox".to_owned(),
            title,
            text: Some(text.to_owned()),
            data: config_json.clone(),
        })
    }
}

/// Built-in Clock display addon (defaults to Beamer + Musician).
pub struct ClockAddonPlugin {
    manifest: PluginManifest,
}

impl ClockAddonPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_ADDON_CLOCK_ID),
                name: "Stage Clock".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Render a clean local clock overlay on stage and projection displays."
                    .to_owned(),
                kind: PluginKind::DisplayAddon,
                default_enabled: true,
                default_targets: vec![DisplayTarget::Beamer, DisplayTarget::Musician],
                supported_targets: DisplayTarget::OUTPUT_TARGETS.to_vec(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ClockAddonPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ClockAddonPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl DisplayAddonPlugin for ClockAddonPlugin {
    fn render_payload(&self, config_json: &Value) -> Result<AddonPayload, PluginError> {
        let format = config_json
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or("24h");
        Ok(AddonPayload {
            schema_version: CURRENT_SCHEMA_VERSION,
            addon_type: "clock".to_owned(),
            title: None,
            text: None,
            data: json!({ "format": format }),
        })
    }
}

/// Built-in optional moderatable Team Chat plugin (`default_enabled: false`).
/// Supports Regie, Musician, and read-only Teleprompter displays — never Audience or Stream.
pub struct TeamChatAddonPlugin {
    manifest: PluginManifest,
}

impl TeamChatAddonPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_ADDON_TEAM_CHAT_ID),
                name: "Team Chat".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Optional moderatable backstage team chat between Control, Musicians, and read-only Teleprompter."
                        .to_owned(),
                kind: PluginKind::DisplayAddon,
                default_enabled: false,
                default_targets: vec![
                    DisplayTarget::Regie,
                    DisplayTarget::Musician,
                    DisplayTarget::Teleprompter,
                ],
                supported_targets: vec![
                    DisplayTarget::Regie,
                    DisplayTarget::Musician,
                    DisplayTarget::Teleprompter,
                ],
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for TeamChatAddonPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for TeamChatAddonPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl DisplayAddonPlugin for TeamChatAddonPlugin {
    fn render_payload(&self, config_json: &Value) -> Result<AddonPayload, PluginError> {
        Ok(AddonPayload {
            schema_version: CURRENT_SCHEMA_VERSION,
            addon_type: "team_chat".to_owned(),
            title: Some(self.manifest.name.clone()),
            text: None,
            data: config_json.clone(),
        })
    }
}

/// Built-in Image content plugin (full-screen still images without transport controls).
/// Defaults to Beamer + Stream, excluding Audience smartphones to save LAN bandwidth.
pub struct ImageContentPlugin {
    manifest: PluginManifest,
}

impl ImageContentPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_CONTENT_IMAGE_ID),
                name: "Image".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Display full-screen images (.png, .jpg, .jpeg, .webp) with cover/contain scaling (defaults to Beamer and Stream, not Audience)."
                        .to_owned(),
                kind: PluginKind::Content,
                default_enabled: true,
                default_targets: vec![DisplayTarget::Beamer, DisplayTarget::Stream],
                supported_targets: vec![
                    DisplayTarget::Beamer,
                    DisplayTarget::Stream,
                    DisplayTarget::Audience,
                ],
                file_extensions: vec![
                    "png".to_owned(),
                    "jpg".to_owned(),
                    "jpeg".to_owned(),
                    "webp".to_owned(),
                ],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ImageContentPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ImageContentPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ContentPlugin for ImageContentPlugin {
    fn validate_item(&self, config_json: &Value) -> Result<ContentDescriptor, PluginError> {
        let uri = config_json
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|uri| !uri.is_empty())
            .ok_or_else(|| PluginError::InvalidConfig("image content requires 'uri'".to_owned()))?
            .to_owned();
        let label = config_json
            .get("label")
            .or_else(|| config_json.get("caption"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .unwrap_or(&uri)
            .to_owned();

        Ok(ContentDescriptor {
            schema_version: CURRENT_SCHEMA_VERSION,
            plugin_id: self.manifest.id.clone(),
            content_type: "image".to_owned(),
            label,
            uri: Some(uri),
            metadata: config_json.clone(),
            targets: self.manifest.default_targets.clone(),
        })
    }
}

/// Built-in Audio / Video content plugin with optional start/stop timecodes, loop, and volume.
/// Defaults to Beamer + Stream, intentionally excluding Audience smartphones to save bandwidth.
pub struct MediaContentPlugin {
    manifest: PluginManifest,
}

impl MediaContentPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_CONTENT_MEDIA_ID),
                name: "Audio / Video".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Play audio or video clips (.mp4, .webm, .mov, .mp3, .wav, .ogg, .flac, .m4a) with optional start/stop times, loop, and volume."
                        .to_owned(),
                kind: PluginKind::Content,
                default_enabled: true,
                default_targets: vec![DisplayTarget::Beamer, DisplayTarget::Stream],
                supported_targets: vec![
                    DisplayTarget::Beamer,
                    DisplayTarget::Stream,
                    DisplayTarget::Audience,
                ],
                file_extensions: vec![
                    "mp4".to_owned(),
                    "webm".to_owned(),
                    "mov".to_owned(),
                    "mp3".to_owned(),
                    "wav".to_owned(),
                    "ogg".to_owned(),
                    "flac".to_owned(),
                    "m4a".to_owned(),
                ],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for MediaContentPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MediaContentPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ContentPlugin for MediaContentPlugin {
    fn validate_item(&self, config_json: &Value) -> Result<ContentDescriptor, PluginError> {
        let content_type = config_json
            .get("content_type")
            .and_then(Value::as_str)
            .unwrap_or("video")
            .to_owned();
        let uri = config_json
            .get("uri")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|uri| !uri.is_empty())
            .ok_or_else(|| PluginError::InvalidConfig("media content requires 'uri'".to_owned()))?
            .to_owned();
        let label = config_json
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .unwrap_or(&uri)
            .to_owned();

        Ok(ContentDescriptor {
            schema_version: CURRENT_SCHEMA_VERSION,
            plugin_id: self.manifest.id.clone(),
            content_type,
            label,
            uri: Some(uri),
            metadata: config_json.clone(),
            targets: self.manifest.default_targets.clone(),
        })
    }
}

/// Built-in Announcements / Schedule content plugin (two-column date/time + free-text table).
pub struct ScheduleContentPlugin {
    manifest: PluginManifest,
}

impl ScheduleContentPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_CONTENT_SCHEDULE_ID),
                name: "Announcements / Schedule".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Display a two-column schedule or announcement table with date/time and free-text entries."
                        .to_owned(),
                kind: PluginKind::Content,
                default_enabled: true,
                default_targets: vec![
                    DisplayTarget::Beamer,
                    DisplayTarget::Stream,
                    DisplayTarget::Audience,
                ],
                supported_targets: DisplayTarget::OUTPUT_TARGETS.to_vec(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for ScheduleContentPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ScheduleContentPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ContentPlugin for ScheduleContentPlugin {
    fn validate_item(&self, config_json: &Value) -> Result<ContentDescriptor, PluginError> {
        let label = config_json
            .get("heading")
            .or_else(|| config_json.get("label"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Announcements / Schedule")
            .to_owned();
        if let Some(rows) = config_json.get("rows") {
            if !rows.is_array() {
                return Err(PluginError::InvalidConfig(
                    "'rows' must be an array of { when, text } objects".to_owned(),
                ));
            }
        }
        Ok(ContentDescriptor {
            schema_version: CURRENT_SCHEMA_VERSION,
            plugin_id: self.manifest.id.clone(),
            content_type: "schedule".to_owned(),
            label,
            uri: None,
            metadata: config_json.clone(),
            targets: self.manifest.default_targets.clone(),
        })
    }
}

/// Built-in Free Text content plugin (standalone arbitrary multi-line text slide).
pub struct FreeTextContentPlugin {
    manifest: PluginManifest,
}

impl FreeTextContentPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_CONTENT_FREETEXT_ID),
                name: "Free Text".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Display standalone multi-line free text slides (e.g. welcome notes, readings, or notices)."
                        .to_owned(),
                kind: PluginKind::Content,
                default_enabled: true,
                default_targets: vec![
                    DisplayTarget::Beamer,
                    DisplayTarget::Stream,
                    DisplayTarget::Audience,
                ],
                supported_targets: DisplayTarget::OUTPUT_TARGETS.to_vec(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for FreeTextContentPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for FreeTextContentPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl ContentPlugin for FreeTextContentPlugin {
    fn validate_item(&self, config_json: &Value) -> Result<ContentDescriptor, PluginError> {
        let label = config_json
            .get("heading")
            .or_else(|| config_json.get("label"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Free Text")
            .to_owned();
        Ok(ContentDescriptor {
            schema_version: CURRENT_SCHEMA_VERSION,
            plugin_id: self.manifest.id.clone(),
            content_type: "freetext".to_owned(),
            label,
            uri: None,
            metadata: config_json.clone(),
            targets: self.manifest.default_targets.clone(),
        })
    }
}

/// Built-in stub data source for offline Bible lookup (disabled by default).
pub struct BibleDataSourcePlugin {
    manifest: PluginManifest,
}

impl BibleDataSourcePlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_DATASOURCE_BIBLE_ID),
                name: "Offline Bible (Zefania XML)".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Search local Zefania XML Bible modules and send passages live."
                    .to_owned(),
                kind: PluginKind::DataSource,
                default_enabled: false,
                default_targets: vec![
                    DisplayTarget::Beamer,
                    DisplayTarget::Stream,
                    DisplayTarget::Audience,
                ],
                supported_targets: DisplayTarget::OUTPUT_TARGETS.to_vec(),
                file_extensions: vec!["xml".to_owned()],
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for BibleDataSourcePlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for BibleDataSourcePlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl DataSourcePlugin for BibleDataSourcePlugin {
    fn search(&self, _query: &str) -> Result<Vec<DataSourceResult>, PluginError> {
        Err(PluginError::NotImplemented(
            "Bible data source is prepared as a stub".to_owned(),
        ))
    }
}

/// Built-in stub trigger plugin for HTTP Webhooks on live events (disabled by default).
pub struct WebhookTriggerPlugin {
    manifest: PluginManifest,
}

impl WebhookTriggerPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_TRIGGER_WEBHOOK_ID),
                name: "HTTP Webhook Trigger".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Send opt-in HTTP webhook notifications when songs, sections, or blackout change."
                        .to_owned(),
                kind: PluginKind::Trigger,
                default_enabled: false,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for WebhookTriggerPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WebhookTriggerPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl TriggerPlugin for WebhookTriggerPlugin {
    fn on_event(&self, _event: &TriggerEvent, _config_json: &Value) -> Result<(), PluginError> {
        Err(PluginError::NotImplemented(
            "Webhook trigger is prepared as a stub".to_owned(),
        ))
    }
}

/// Built-in stub editor plugin for the configurable syllable dummy-lyrics generator.
pub struct DummyLyricsEditorPlugin {
    manifest: PluginManifest,
}

impl DummyLyricsEditorPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_EDITOR_DUMMY_LYRICS_ID),
                name: "Syllable Dummy Lyrics Generator".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description:
                    "Generate rhythmic placeholder lyrics matching a target syllable pattern."
                        .to_owned(),
                kind: PluginKind::Editor,
                default_enabled: true,
                default_targets: Vec::new(),
                supported_targets: Vec::new(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for DummyLyricsEditorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for DummyLyricsEditorPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl EditorPlugin for DummyLyricsEditorPlugin {
    fn transform(&self, input: &str, _config_json: &Value) -> Result<String, PluginError> {
        Ok(input.to_owned())
    }
}

/// Built-in declarative Fade transition plugin shared by native Beamer and web displays.
pub struct FadeTransitionPlugin {
    manifest: PluginManifest,
}

impl FadeTransitionPlugin {
    pub fn new() -> Self {
        Self {
            manifest: PluginManifest {
                schema_version: CURRENT_SCHEMA_VERSION,
                id: PluginId::new(BUILTIN_TRANSITION_FADE_ID),
                name: "Fade Transition".to_owned(),
                version: BUILTIN_VERSION.to_owned(),
                author: BUILTIN_AUTHOR.to_owned(),
                description: "Smooth cross-fade transition for native Beamer and browser displays."
                    .to_owned(),
                kind: PluginKind::Transition,
                default_enabled: true,
                default_targets: vec![
                    DisplayTarget::Beamer,
                    DisplayTarget::Stream,
                    DisplayTarget::Audience,
                ],
                supported_targets: DisplayTarget::OUTPUT_TARGETS.to_vec(),
                file_extensions: Vec::new(),
                builtin: true,
                sbom: Vec::new(),
            },
        }
    }
}

impl Default for FadeTransitionPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for FadeTransitionPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl TransitionPlugin for FadeTransitionPlugin {
    fn describe(&self, config_json: &Value) -> Result<TransitionSpec, PluginError> {
        let duration_ms = config_json
            .get("duration_ms")
            .and_then(Value::as_u64)
            .and_then(|ms| u32::try_from(ms).ok())
            .unwrap_or(350);
        let easing = config_json
            .get("easing")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("ease-in-out")
            .to_owned();

        Ok(TransitionSpec {
            schema_version: CURRENT_SCHEMA_VERSION,
            effect: TransitionEffect::Fade,
            duration_ms,
            easing: easing.clone(),
            css_hint: Some(format!("opacity {duration_ms}ms {easing}")),
        })
    }
}
