pub mod builtins;
pub mod registry;
pub mod traits;
pub mod types;

pub use builtins::{
    BUILTIN_ADDON_CLOCK_ID, BUILTIN_ADDON_INFOBOX_ID, BUILTIN_ADDON_TEAM_CHAT_ID,
    BUILTIN_CONTENT_FREETEXT_ID, BUILTIN_CONTENT_IMAGE_ID, BUILTIN_CONTENT_MEDIA_ID,
    BUILTIN_CONTENT_SCHEDULE_ID,
    BUILTIN_DATASOURCE_BIBLE_ID, BUILTIN_EDITOR_DUMMY_LYRICS_ID,
    BUILTIN_EXPORT_AI_LYRICS_ID, BUILTIN_EXPORT_CHORDPRO_ID,
    BUILTIN_EXPORT_CHORDS_OVER_LYRICS_ID, BUILTIN_EXPORT_MUSICXML_ID,
    BUILTIN_EXPORT_OPENLYRICS_ID, BUILTIN_EXPORT_OPENSONG_ID, BUILTIN_EXPORT_PDF_ID,
    BUILTIN_EXPORT_SONGBEAMER_ID, BUILTIN_EXPORT_SONGBOOKPRO_ID, BUILTIN_IMPORT_AI_LYRICS_ID,
    BUILTIN_IMPORT_AUDIO_TAGS_ID, BUILTIN_IMPORT_CHORDS_OVER_LYRICS_ID,
    BUILTIN_IMPORT_GUITARPRO_ID, BUILTIN_IMPORT_KARAOKE_MIDI_ID, BUILTIN_IMPORT_LILYPOND_ID,
    BUILTIN_IMPORT_LRC_ID, BUILTIN_IMPORT_LYRICSFILE_ID, BUILTIN_IMPORT_MUSICXML_ID,
    BUILTIN_IMPORT_ONSONG_ID, BUILTIN_IMPORT_OPENLP_ID, BUILTIN_IMPORT_OPENLYRICS_ID,
    BUILTIN_IMPORT_OPENSONG_ID, BUILTIN_IMPORT_POWERPRAISE_ID, BUILTIN_IMPORT_PPTX_ID,
    BUILTIN_IMPORT_PROPRESENTER_ID, BUILTIN_IMPORT_QUELEA_ID, BUILTIN_IMPORT_RTF_ID,
    BUILTIN_IMPORT_SONGBEAMER_ID, BUILTIN_IMPORT_SONGBOOKPRO_ID,
    BUILTIN_IMPORT_SONGSELECT_CHORDPRO_ID, BUILTIN_IMPORT_SUBTITLES_ID,
    BUILTIN_IMPORT_ULTRASTAR_ID, BUILTIN_TRANSITION_FADE_ID, BUILTIN_TRIGGER_WEBHOOK_ID,
    AiLyricsExportPlugin, AiLyricsImportPlugin, AudioTagsImportPlugin, BibleDataSourcePlugin,
    ChordProExportPlugin,
    ChordsOverLyricsExportPlugin, ChordsOverLyricsImportPlugin, ClockAddonPlugin,
    DummyLyricsEditorPlugin, FadeTransitionPlugin, FreeTextContentPlugin, GuitarProImportPlugin,
    ImageContentPlugin, InfoBoxAddonPlugin, KaraokeMidiImportPlugin, LilyPondImportPlugin, LrcImportPlugin,
    LyricsFileImportPlugin, MediaContentPlugin, MusicXmlExportPlugin, MusicXmlImportPlugin,
    OnSongImportPlugin, OpenLpImportPlugin, OpenLyricsExportPlugin, OpenLyricsImportPlugin,
    OpenSongExportPlugin, OpenSongImportPlugin, PdfExportPlugin, PowerPraiseImportPlugin,
    PptxImportPlugin, ProPresenterImportPlugin, QueleaImportPlugin, RtfImportPlugin,
    ScheduleContentPlugin, SongBeamerExportPlugin,
    SongBeamerImportPlugin, SongSelectChordProImportPlugin, SongbookProExportPlugin,
    SongbookProImportPlugin, SubtitlesImportPlugin, TeamChatAddonPlugin, UltraStarImportPlugin,
    WebhookTriggerPlugin, register_builtin_plugins,
};
pub use registry::{PluginEntryView, PluginRegistry};
pub use traits::{
    ContentPlugin, DataSourcePlugin, DisplayAddonPlugin, EditorPlugin, ExportPlugin, ImportPlugin,
    Plugin, TransitionPlugin, TriggerPlugin,
};
pub use types::{
    AddonPayload, ContentDescriptor, DataSourceResult, DisplayTarget, PluginError, PluginId,
    PluginKind, PluginManifest, RoutedAddon, TransitionEffect, TransitionSpec, TriggerEvent,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn registry_registers_toggles_and_filters_by_kind_and_display_target() {
        let mut registry = PluginRegistry::with_builtins();

        // Importers: all 23 built-in importers are enabled by default.
        let importers = registry.enabled_importers();
        assert_eq!(importers.len(), 23);
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_SONGBOOKPRO_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_OPENLYRICS_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_OPENSONG_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_OPENLP_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_QUELEA_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_PROPRESENTER_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_POWERPRAISE_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_PPTX_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_RTF_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_LRC_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_LYRICSFILE_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_SUBTITLES_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_ULTRASTAR_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_AUDIO_TAGS_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_KARAOKE_MIDI_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_MUSICXML_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_LILYPOND_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_GUITARPRO_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_SONGSELECT_CHORDPRO_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_SONGBEAMER_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_ONSONG_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_CHORDS_OVER_LYRICS_ID));
        assert!(importers
            .iter()
            .any(|imp| imp.manifest().id.as_str() == BUILTIN_IMPORT_AI_LYRICS_ID));

        // Exporters: all 8 built-in exporters are disabled by default (on-demand).
        assert!(registry.enabled_exporters().is_empty());
        assert!(registry.set_enabled(&PluginId::from(BUILTIN_EXPORT_CHORDPRO_ID), true));
        assert!(registry.set_enabled(&PluginId::from(BUILTIN_EXPORT_PDF_ID), true));
        assert_eq!(registry.enabled_exporters().len(), 2);

        // Disabling SongbookPro importer leaves the other 22 importers enabled.
        assert!(registry.set_enabled(&PluginId::from(BUILTIN_IMPORT_SONGBOOKPRO_ID), false));
        let remaining_importers = registry.enabled_importers();
        assert_eq!(remaining_importers.len(), 22);
        assert!(remaining_importers
            .iter()
            .all(|imp| imp.manifest().id.as_str() != BUILTIN_IMPORT_SONGBOOKPRO_ID));

        // DisplayAddon routing defaults: infobox -> [Beamer, Audience], clock -> [Beamer, Musician].
        let beamer_addons = registry.enabled_addons_for(DisplayTarget::Beamer);
        assert_eq!(beamer_addons.len(), 2);
        let audience_addons = registry.enabled_addons_for(DisplayTarget::Audience);
        assert_eq!(audience_addons.len(), 1);
        assert_eq!(audience_addons[0].manifest().id.as_str(), BUILTIN_ADDON_INFOBOX_ID);
        assert!(registry.enabled_addons_for(DisplayTarget::Teleprompter).is_empty());

        // Override routing for infobox to include Stream, ignoring unsupported Regie.
        assert!(registry.set_routing(
            &PluginId::from(BUILTIN_ADDON_INFOBOX_ID),
            vec![DisplayTarget::Stream, DisplayTarget::Regie],
        ));
        assert_eq!(
            registry.routing_for(&PluginId::from(BUILTIN_ADDON_INFOBOX_ID)),
            Some(&[DisplayTarget::Stream][..])
        );
        assert_eq!(registry.enabled_addons_for(DisplayTarget::Stream).len(), 1);
        assert!(registry.enabled_addons_for(DisplayTarget::Audience).is_empty());

        // Content plugin defaults: image & media (AV) -> [Beamer, Stream] (not Audience);
        // schedule & freetext -> [Beamer, Stream, Audience].
        assert_eq!(registry.enabled_content_for(DisplayTarget::Beamer).len(), 4);
        assert_eq!(registry.enabled_content_for(DisplayTarget::Stream).len(), 4);
        let audience_content = registry.enabled_content_for(DisplayTarget::Audience);
        assert_eq!(audience_content.len(), 2);
        assert!(audience_content.iter().all(|p| {
            !matches!(
                p.manifest().id.as_str(),
                BUILTIN_CONTENT_MEDIA_ID | BUILTIN_CONTENT_IMAGE_ID
            )
        }));

        let image_desc = ImageContentPlugin::new()
            .validate_item(&json!({
                "uri": "media/banner.png",
                "fit": "contain",
                "caption": "Welcome Banner"
            }))
            .expect("image plugin should validate");
        assert_eq!(image_desc.content_type, "image");
        assert_eq!(image_desc.uri.as_deref(), Some("media/banner.png"));

        let schedule_desc = ScheduleContentPlugin::new()
            .validate_item(&json!({
                "heading": "Termine",
                "rows": [{ "when": "So, 10:00", "text": "Gottesdienst" }]
            }))
            .expect("schedule plugin should validate");
        assert_eq!(schedule_desc.content_type, "schedule");

        let freetext_desc = FreeTextContentPlugin::new()
            .validate_item(&json!({
                "heading": "Willkommen",
                "body": "Herzlich willkommen!"
            }))
            .expect("freetext plugin should validate");
        assert_eq!(freetext_desc.content_type, "freetext");

        // Editor & Transition & Trigger/DataSource defaults.
        assert_eq!(registry.enabled_editor_plugins().len(), 1);
        assert_eq!(registry.enabled_transitions().len(), 1);
        assert!(registry.enabled_triggers().is_empty());
        assert!(registry.enabled_data_sources().is_empty());

        // Team Chat built-in plugin is disabled by default and only supports Regie/Musician/Teleprompter.
        let chat_id = PluginId::from(BUILTIN_ADDON_TEAM_CHAT_ID);
        assert!(!registry.is_enabled(&chat_id));
        assert!(registry.set_enabled(&chat_id, true));
        assert!(registry.is_enabled(&chat_id));
        assert_eq!(
            registry.routing_for(&chat_id),
            Some(&[DisplayTarget::Regie, DisplayTarget::Musician, DisplayTarget::Teleprompter][..])
        );
        assert!(registry.enabled_addons_for(DisplayTarget::Audience).is_empty());
    }

    #[test]
    fn transition_spec_serializes_declaratively() {
        let fade = FadeTransitionPlugin::new();
        let spec = fade
            .describe(&json!({}))
            .expect("default fade transition should succeed");
        assert_eq!(spec.effect, TransitionEffect::Fade);
        assert_eq!(spec.duration_ms, 350);
        assert_eq!(spec.easing, "ease-in-out");
        assert_eq!(spec.css_hint.as_deref(), Some("opacity 350ms ease-in-out"));

        let serialized = serde_json::to_string(&spec).expect("transition spec should serialize");
        let decoded: TransitionSpec =
            serde_json::from_str(&serialized).expect("transition spec should deserialize");
        assert_eq!(decoded, spec);
    }

    #[test]
    fn songbookpro_import_plugin_imports_via_trait() {
        let plugin = SongbookProImportPlugin::new();
        let json = br#"{
            "Id": 10,
            "name": "Plugin Imported Song",
            "Subtitle": "Via Trait",
            "TimeSignature": "4/4",
            "SongNo": "7",
            "SyncId": "sync-plugin-10",
            "content": "[C]Hello plugin world"
        }"#;

        let songs = plugin
            .import(json, "song.json")
            .expect("SongbookProImportPlugin should parse single song JSON");

        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["de"].title, "Plugin Imported Song");
        assert_eq!(songs[0].languages["de"].subtitle, "Via Trait");
        assert_eq!(songs[0].musical.time_signature, "4/4");
    }

    #[test]
    fn openlyrics_import_plugin_imports_via_trait() {
        let plugin = OpenLyricsImportPlugin::new();
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.9" xml:lang="de">
  <properties>
    <titles><title lang="de">Lobet den Herrn</title></titles>
    <ccliNo>7654321</ccliNo>
    <verseOrder>v1</verseOrder>
  </properties>
  <lyrics>
    <verse name="v1" lang="de">
      <lines><chord root="C"/>Lobet den <chord root="G"/>Herrn!</lines>
    </verse>
  </lyrics>
</song>"#;

        let songs = plugin
            .import(xml, "lobet.xml")
            .expect("OpenLyricsImportPlugin should parse OpenLyrics XML");

        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].default_language, "de");
        assert_eq!(songs[0].languages["de"].title, "Lobet den Herrn");
        assert_eq!(
            songs[0].languages["de"].sections[0].chordpro,
            "[C]Lobet den [G]Herrn!"
        );
        assert_eq!(songs[0].metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(songs[0].metadata.legal_refs[0].value, "7654321");
    }

    #[test]
    fn songselect_chordpro_import_plugin_imports_via_trait() {
        let plugin = SongSelectChordProImportPlugin::new();
        let data = b"{title: Test Song}\n{key: G}\n{ccli: 112233}\n\n{comment: VERS 1}\n[G]Hello [D]world\n";
        let songs = plugin
            .import(data, "test-song-G.txt")
            .expect("SongSelectChordProImportPlugin should parse ChordPro");

        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].musical.original_key, "G");
        assert_eq!(songs[0].metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(songs[0].metadata.legal_refs[0].value, "112233");
    }

    #[test]
    fn songbeamer_import_plugin_imports_via_trait() {
        let plugin = SongBeamerImportPlugin::new();
        let data = b"#LangCount=2\n#Title=Hallo Welt\n#TitleLang2=Hello World\n#Key=C\n---\nVers 1\n##1 Hallo Welt\n##2 Hello World\n";
        let songs = plugin
            .import(data, "hallo.sng")
            .expect("SongBeamerImportPlugin should parse .sng");

        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].musical.original_key, "C");
        assert_eq!(songs[0].languages.len(), 2);
    }

    #[test]
    fn onsong_and_chords_over_lyrics_plugins_import_via_trait() {
        let onsong = OnSongImportPlugin::new();
        let onsong_data = b"Morning Light\nSample Artist\nKey: G\n\nVerse 1:\nG    D\nHello world\n";
        let songs = onsong
            .import(onsong_data, "morning.onsong")
            .expect("OnSongImportPlugin should parse OnSong");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].musical.original_key, "G");
        assert!(songs[0].languages[&songs[0].default_language].sections[0]
            .chordpro
            .contains("[G]Hello[D] world"));

        let generic = ChordsOverLyricsImportPlugin::new();
        let plain_data = b"[Verse 1]\nC     G\nSimple chord line\n";
        let plain_songs = generic
            .import(plain_data, "Simple Song.txt")
            .expect("ChordsOverLyricsImportPlugin should parse pasted chords-over-lyrics");
        assert_eq!(plain_songs.len(), 1);
        assert_eq!(
            plain_songs[0].languages[&plain_songs[0].default_language].title,
            "Simple Song"
        );
        assert!(
            plain_songs[0].languages[&plain_songs[0].default_language].sections[0]
                .chordpro
                .contains("[C]Simple[G] chord line")
        );
    }

    #[test]
    fn opensong_import_plugin_imports_via_trait() {
        let plugin = OpenSongImportPlugin::new();
        assert!(plugin.manifest().file_extensions.iter().any(|e| e == "osb"));
        let data = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><song><title>River Walk</title><key>D</key><lyrics>[V1]\n.D     G\n Walk along the river\n</lyrics></song>";
        let songs = plugin
            .import(data, "river walk")
            .expect("OpenSongImportPlugin should parse extensionless OpenSong XML");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].musical.original_key, "D");
        assert!(songs[0].languages[&songs[0].default_language].sections[0]
            .chordpro
            .contains("[D]Walk a[G]long the river"));
    }

    #[test]
    fn openlp_import_plugin_imports_via_trait() {
        let plugin = OpenLpImportPlugin::new();
        assert!(plugin.manifest().file_extensions.iter().any(|e| e == "sqlite"));

        let path = std::env::temp_dir().join(format!(
            "projectorcraft-openlp-trait-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        {
            let conn = rusqlite::Connection::open(&path).expect("create sqlite");
            conn.execute_batch(
                "CREATE TABLE songs (id INTEGER PRIMARY KEY, title TEXT, lyrics TEXT);
                 INSERT INTO songs VALUES (1, 'Quiet Dawn', '<song version=\"1.0\"><lyrics><verse type=\"v\" label=\"1\"><![CDATA[[G]Quiet dawn over hills]]></verse></lyrics></song>');",
            )
            .expect("seed sqlite");
        }
        let bytes = std::fs::read(&path).expect("read sqlite");
        let _ = std::fs::remove_file(&path);

        let songs = plugin
            .import(&bytes, "songs.sqlite")
            .expect("OpenLpImportPlugin should parse SQLite database");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Quiet Dawn");
        assert_eq!(
            songs[0].languages["en"].sections[0].chordpro,
            "[G]Quiet dawn over hills"
        );
    }

    #[test]
    fn quelea_import_plugin_imports_via_trait() {
        let plugin = QueleaImportPlugin::new();
        assert!(plugin.manifest().file_extensions.iter().any(|e| e == "qsp"));
        let xml = b"<song><updateInDB>true</updateInDB><title>Evening Star</title><key>F</key><lyrics><section title=\"Verse 1\" capitalise=\"true\"><lyrics>F     C\nEvening light shines bright</lyrics></section></lyrics></song>";
        let songs = plugin
            .import(xml, "evening.xml")
            .expect("QueleaImportPlugin should parse Quelea XML");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].musical.original_key, "F");
        assert!(songs[0].languages["en"].sections[0]
            .chordpro
            .contains("[F]Evenin[C]g light shines bright"));
    }

    #[test]
    fn ai_lyrics_import_plugin_imports_via_trait() {
        let plugin = AiLyricsImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["txt"]);
        let text = b"[instrumental intro]\n\n[chorus]\nSing aloud\n\n[chorus]\nSing aloud\n\n[instrumental outro]\n";
        let songs = plugin
            .import(text, "Joyful Song.txt")
            .expect("AiLyricsImportPlugin should parse AI lyrics");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].sections.len(), 3);
        assert_eq!(songs[0].musical.default_arrangement, vec!["i1", "c1", "c1", "o1"]);
    }

    #[test]
    fn propresenter_and_rtf_plugins_import_via_trait() {
        let pp = ProPresenterImportPlugin::new();
        assert!(pp.manifest().file_extensions.iter().any(|e| e == "pro6"));
        let pp_xml = b"<?xml version=\"1.0\"?><RVPresentationDocument versionNumber=\"600\" CCLISongTitle=\"Dawn\"><array rvXMLIvarName=\"groups\"><RVSlideGrouping name=\"Verse 1\" uuid=\"U1\"><array rvXMLIvarName=\"slides\"><RVDisplaySlide enabled=\"true\"><array rvXMLIvarName=\"displayElements\"><RVTextElement><NSString rvXMLIvarName=\"PlainText\">SGVsbG8gd29ybGQ=</NSString></RVTextElement></array></RVDisplaySlide></array></RVSlideGrouping></array></RVPresentationDocument>";
        let pp_songs = pp
            .import(pp_xml, "dawn.pro6")
            .expect("ProPresenterImportPlugin should parse .pro6");
        assert_eq!(pp_songs.len(), 1);
        assert_eq!(pp_songs[0].languages["en"].sections[0].chordpro, "Hello world");

        let rtf = RtfImportPlugin::new();
        assert_eq!(rtf.manifest().file_extensions, vec!["rtf"]);
        let rtf_doc = br#"{\rtf1\ansi {\info{\title Quiet Song}} [Verse 1]\par Quiet morning light}"#;
        let rtf_songs = rtf
            .import(rtf_doc, "quiet.rtf")
            .expect("RtfImportPlugin should parse .rtf");
        assert_eq!(rtf_songs.len(), 1);
        assert_eq!(
            rtf_songs[0].languages[&rtf_songs[0].default_language].title,
            "Quiet Song"
        );
    }

    #[test]
    fn lrc_and_karaoke_midi_plugins_import_via_trait() {
        let lrc = LrcImportPlugin::new();
        assert_eq!(lrc.manifest().file_extensions, vec!["lrc"]);
        let lrc_songs = lrc
            .import(b"[ti:Evening Walk]\n[00:05.00]Walk along the quiet road\n", "walk.lrc")
            .expect("LrcImportPlugin should parse .lrc");
        assert_eq!(lrc_songs.len(), 1);
        assert_eq!(lrc_songs[0].languages["en"].title, "Evening Walk");

        let kar = KaraokeMidiImportPlugin::new();
        assert!(kar.manifest().file_extensions.iter().any(|e| e == "kar"));
        assert!(kar.manifest().file_extensions.iter().any(|e| e == "mid"));
        // Minimal SMF with a single Lyric meta-event `Hello`
        let midi_bytes: &[u8] = &[
            b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0,
            b'M', b'T', b'r', b'k', 0, 0, 0, 13,
            0x00, 0xFF, 0x05, 0x05, b'H', b'e', b'l', b'l', b'o',
            0x00, 0xFF, 0x2F, 0x00,
        ];
        let kar_songs = kar
            .import(midi_bytes, "hello.kar")
            .expect("KaraokeMidiImportPlugin should parse .kar");
        assert_eq!(kar_songs.len(), 1);
        assert_eq!(kar_songs[0].languages["en"].sections[0].chordpro, "Hello");
    }

    #[test]
    fn musicxml_import_plugin_imports_via_trait() {
        let plugin = MusicXmlImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["musicxml", "xml"]);
        let xml = b"<?xml version=\"1.0\"?><score-partwise version=\"3.1\"><work><work-title>Bright Tune</work-title></work><part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions></attributes><harmony><root><root-step>C</root-step></root><kind>major</kind></harmony><note><duration>1</duration><lyric number=\"1\"><syllabic>single</syllabic><text>Bright</text></lyric></note></measure></part></score-partwise>";
        let songs = plugin
            .import(xml, "bright.musicxml")
            .expect("MusicXmlImportPlugin should parse .musicxml");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Bright Tune");
        assert_eq!(songs[0].languages["en"].sections[0].chordpro, "[C]Bright");
    }

    #[test]
    fn lilypond_import_plugin_imports_via_trait() {
        let plugin = LilyPondImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["ly"]);
        let ly = br#"\version "2.24.0" \header { title = "Quiet Tune" } \score { << \chords { c1 } \relative c' { c2 d2 } \addlyrics { Qui -- et } >> }"#;
        let songs = plugin
            .import(ly, "quiet.ly")
            .expect("LilyPondImportPlugin should parse .ly");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Quiet Tune");
        assert_eq!(songs[0].languages["en"].sections[0].chordpro, "[C]Quiet");
    }

    #[test]
    fn lyricsfile_import_plugin_imports_via_trait() {
        let plugin = LyricsFileImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["yaml", "yml"]);
        let yaml = b"version: '1.0'\nmetadata:\n  title: 'Evening Mist'\n  artist: 'Demo'\nlines:\n  - text: 'Soft evening mist'\n    start_ms: 1000\n";
        let songs = plugin
            .import(yaml, "evening.lyricsfile.yaml")
            .expect("LyricsFileImportPlugin should parse .lyricsfile.yaml");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Evening Mist");
        assert_eq!(
            songs[0].languages["en"].sections[0].chordpro,
            "Soft evening mist"
        );
    }

    #[test]
    fn guitarpro_import_plugin_imports_via_trait_and_rejects_gps_gpx() {
        let plugin = GuitarProImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["gp", "gpx", "gp5"]);

        let gpif = b"<?xml version=\"1.0\"?><GPIF><Score><Title>Campfire Tune</Title></Score><Tracks><Track id=\"0\"><Lyrics><Line><Text>Camp-fire glow</Text><Offset>0</Offset></Line></Lyrics></Track></Tracks></GPIF>";
        let songs = plugin
            .import(gpif, "campfire.gp")
            .expect("GuitarProImportPlugin should parse GPIF");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Campfire Tune");
        assert_eq!(
            songs[0].languages["en"].sections[0].chordpro,
            "Campfire glow"
        );

        let gps = b"<?xml version=\"1.0\"?><gpx version=\"1.1\"><trk><name>Route</name></trk></gpx>";
        let err = plugin.import(gps, "route.gpx").unwrap_err();
        assert!(err.to_string().contains("GPS"));
    }

    #[test]
    fn subtitles_import_plugin_imports_via_trait() {
        let plugin = SubtitlesImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["vtt", "srt"]);
        let vtt = b"WEBVTT\nLanguage: en\n\n00:00:01.000 --> 00:00:04.000\nMorning light shines\n";
        let songs = plugin
            .import(vtt, "Morning_Song.en.vtt")
            .expect("SubtitlesImportPlugin should parse .vtt");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Morning Song");
        assert_eq!(
            songs[0].languages["en"].sections[0].chordpro,
            "Morning light shines"
        );
    }

    #[test]
    fn ultrastar_import_plugin_imports_via_trait() {
        let plugin = UltraStarImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["txt"]);
        let usdx = b"#TITLE:Bright Echo\n#ARTIST:Demo\n#BPM:120\n: 0 4 5 Bright \n: 4 4 7 echo\nE\n";
        let songs = plugin
            .import(usdx, "bright_echo.txt")
            .expect("UltraStarImportPlugin should parse UltraStar .txt");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Bright Echo");
        assert_eq!(songs[0].languages["en"].sections[0].chordpro, "Bright echo");
    }

    #[test]
    fn audio_tags_import_plugin_advertises_lofty_extensions() {
        let plugin = AudioTagsImportPlugin::new();
        for ext in ["mp3", "flac", "ogg", "opus", "wav", "m4a", "mp4", "aac"] {
            assert!(
                plugin.manifest().file_extensions.iter().any(|e| e == ext),
                "expected extension .{ext}"
            );
        }
        assert!(plugin.import(b"not audio", "notes.txt").is_err());
    }

    #[test]
    fn powerpraise_import_plugin_imports_via_trait() {
        let plugin = PowerPraiseImportPlugin::new();
        assert_eq!(plugin.manifest().file_extensions, vec!["ppl"]);
        let ppl = b"<?xml version=\"1.0\"?><ppl version=\"3.0\"><general><title>Abendlied</title><language>Deutsch</language></general><songtext><part caption=\"Strophe 1\"><slide><line>Friede sei mit dir</line></slide></part></songtext></ppl>";
        let songs = plugin
            .import(ppl, "abendlied.ppl")
            .expect("PowerPraiseImportPlugin should parse .ppl XML");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["de"].title, "Abendlied");
        assert_eq!(
            songs[0].languages["de"].sections[0].chordpro,
            "Friede sei mit dir"
        );
    }
}
