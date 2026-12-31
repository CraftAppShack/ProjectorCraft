pub mod ai_lyrics;
pub mod chordpro;
pub mod chords_over_lyrics;
pub mod musicxml;
pub mod openlyrics;
pub mod opensong;
pub mod pdf;
pub mod songbeamer;

use thiserror::Error;

use crate::model::{LanguageLayer, Section, Song};

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("No songs provided for export")]
    NoSongs,
    #[error("Export failed: {0}")]
    Failed(String),
}

pub(crate) fn primary_language_and_layer(song: &Song) -> (String, Option<&LanguageLayer>) {
    let default = song.default_language.trim();
    if !default.is_empty() {
        if let Some(layer) = song.languages.get(default) {
            return (default.to_owned(), Some(layer));
        }
    }
    if let Some((lang, layer)) = song.languages.iter().next() {
        return (lang.clone(), Some(layer));
    }
    (default.to_owned(), None)
}

pub(crate) fn ordered_language_keys(song: &Song) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let default = song.default_language.trim();
    if !default.is_empty() && song.languages.contains_key(default) {
        keys.push(default.to_owned());
    }
    for key in song.languages.keys() {
        if !keys.iter().any(|existing| existing == key) {
            keys.push(key.clone());
        }
    }
    keys
}

pub(crate) fn arranged_sections<'a>(song: &Song, layer: &'a LanguageLayer) -> Vec<&'a Section> {
    if !song.musical.default_arrangement.is_empty() {
        let mut out = Vec::new();
        for section_id in &song.musical.default_arrangement {
            if let Some(section) = layer.sections.iter().find(|s| s.id == *section_id) {
                out.push(section);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    layer.sections.iter().collect()
}

pub(crate) fn find_credit<'a>(song: &'a Song, roles: &[&str]) -> Option<&'a str> {
    for role in roles {
        if let Some(credit) = song
            .metadata
            .credits
            .iter()
            .find(|c| c.role.eq_ignore_ascii_case(role) && !c.name.trim().is_empty())
        {
            return Some(credit.name.trim());
        }
    }
    None
}

pub(crate) fn find_credit_for_language<'a>(
    song: &'a Song,
    roles: &[&str],
    lang: &str,
) -> Option<&'a str> {
    for role in roles {
        if let Some(credit) = song.metadata.credits.iter().find(|c| {
            c.role.eq_ignore_ascii_case(role)
                && !c.name.trim().is_empty()
                && c.language
                    .as_deref()
                    .is_some_and(|l| l.eq_ignore_ascii_case(lang))
        }) {
            return Some(credit.name.trim());
        }
    }
    find_credit(song, roles)
}

pub(crate) fn find_legal_ref<'a>(song: &'a Song, schemes: &[&str]) -> Option<&'a str> {
    for scheme in schemes {
        if let Some(reference) = song
            .metadata
            .legal_refs
            .iter()
            .find(|r| r.scheme.eq_ignore_ascii_case(scheme) && !r.value.trim().is_empty())
        {
            return Some(reference.value.trim());
        }
    }
    None
}

pub(crate) fn effective_copyright<'a>(song: &'a Song, layer: Option<&'a LanguageLayer>) -> Option<&'a str> {
    layer
        .map(|l| l.copyright.trim())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let c = song.metadata.copyright.trim();
            (!c.is_empty()).then_some(c)
        })
}

pub(crate) fn parse_positive_capo(capo: &str) -> Option<u8> {
    let trimmed = capo.trim();
    trimmed.parse::<u8>().ok().filter(|&n| n > 0)
}

pub(crate) fn parse_bpm_number(bpm: &str) -> Option<u32> {
    let digits: String = bpm.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok().filter(|&n| n > 0)
}

pub(crate) fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// Pure-Rust standard Base64 encoder (RFC 4648).
pub(crate) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub(crate) struct ChordParts {
    pub(crate) root_step: char,
    pub(crate) root_alter: i8,
    pub(crate) kind: &'static str,
    pub(crate) kind_text: String,
    pub(crate) bass: Option<(char, i8)>,
}

pub(crate) fn parse_chord_parts(chord: &str) -> Option<ChordParts> {
    let trimmed = chord.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (main, bass_raw) = match trimmed.split_once('/') {
        Some((m, b)) => (m.trim(), Some(b.trim())),
        None => (trimmed, None),
    };
    let (root_step, root_alter, suffix) = parse_note_prefix(main)?;
    let (kind, kind_text) = classify_chord_kind(suffix);
    let bass = bass_raw.and_then(|b| parse_note_prefix(b).map(|(s, a, _)| (s, a)));
    Some(ChordParts {
        root_step,
        root_alter,
        kind,
        kind_text,
        bass,
    })
}

fn parse_note_prefix(input: &str) -> Option<(char, i8, &str)> {
    let mut chars = input.chars();
    let raw_step = chars.next()?.to_ascii_uppercase();
    let step = match raw_step {
        'A'..='G' => raw_step,
        'H' => 'B',
        _ => return None,
    };
    let rest = chars.as_str();
    if let Some(after) = rest.strip_prefix('#').or_else(|| rest.strip_prefix('♯')) {
        Some((step, 1, after))
    } else if let Some(after) = rest.strip_prefix('b').or_else(|| rest.strip_prefix('♭')) {
        Some((step, -1, after))
    } else {
        Some((step, 0, rest))
    }
}

fn classify_chord_kind(suffix: &str) -> (&'static str, String) {
    let s = suffix.trim();
    match s {
        "" => ("major", String::new()),
        "m" | "min" | "-" => ("minor", "m".to_owned()),
        "7" => ("dominant", "7".to_owned()),
        "maj7" | "M7" => ("major-seventh", "maj7".to_owned()),
        "m7" | "min7" => ("minor-seventh", "m7".to_owned()),
        "dim" | "o" => ("diminished", "dim".to_owned()),
        "dim7" => ("diminished-seventh", "dim7".to_owned()),
        "aug" | "+" => ("augmented", "aug".to_owned()),
        "sus4" | "sus" => ("suspended-fourth", s.to_owned()),
        "sus2" => ("suspended-second", "sus2".to_owned()),
        "6" => ("major-sixth", "6".to_owned()),
        "m6" => ("minor-sixth", "m6".to_owned()),
        "9" => ("dominant-ninth", "9".to_owned()),
        "add9" | "2" => ("major", s.to_owned()),
        "5" => ("power", "5".to_owned()),
        other => {
            if other.starts_with('m') && !other.starts_with("maj") {
                ("minor", other.to_owned())
            } else {
                ("major", other.to_owned())
            }
        }
    }
}

pub(crate) fn key_to_fifths_and_mode(key: &str) -> (i8, &'static str) {
    let trimmed = key.trim();
    let is_minor = trimmed.ends_with('m') && !trimmed.ends_with("maj");
    let root = if is_minor {
        &trimmed[..trimmed.len() - 1]
    } else {
        trimmed
    };
    let fifths = if is_minor {
        match root {
            "A" => 0,
            "E" => 1,
            "B" | "H" => 2,
            "F#" => 3,
            "C#" => 4,
            "G#" => 5,
            "D#" => 6,
            "D" => -1,
            "G" => -2,
            "C" => -3,
            "F" => -4,
            "Bb" => -5,
            "Eb" => -6,
            _ => 0,
        }
    } else {
        match root {
            "C" => 0,
            "G" => 1,
            "D" => 2,
            "A" => 3,
            "E" => 4,
            "B" | "H" => 5,
            "F#" => 6,
            "C#" => 7,
            "F" => -1,
            "Bb" => -2,
            "Eb" => -3,
            "Ab" => -4,
            "Db" => -5,
            "Gb" => -6,
            "Cb" => -7,
            _ => 0,
        }
    };
    (fifths, if is_minor { "minor" } else { "major" })
}

pub(crate) fn parse_time_signature(ts: &str) -> (u8, u8) {
    if let Some((b, bt)) = ts.trim().split_once('/') {
        if let (Ok(beats), Ok(beat_type)) = (b.trim().parse::<u8>(), bt.trim().parse::<u8>()) {
            if beats > 0 && beat_type > 0 {
                return (beats, beat_type);
            }
        }
    }
    (4, 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Credit, CURRENT_SCHEMA_VERSION, LegalRef, Metadata, Musical, Technical};
    use std::collections::BTreeMap;

    fn sample_multilingual_song() -> Song {
        let mut languages = BTreeMap::new();
        languages.insert(
            "de".to_owned(),
            LanguageLayer {
                title: "Großer Gott, wir loben dich".to_owned(),
                subtitle: "Choral".to_owned(),
                alt_titles: Vec::new(),
                notes: "Ruhig beginnen, Strophe 2 kräftiger.".to_owned(),
                copyright: "Public Domain".to_owned(),
                sections: vec![
                    Section {
                        id: "v1".to_owned(),
                        section_type: "verse".to_owned(),
                        label: "Verse 1".to_owned(),
                        chordpro: "[C]Großer Gott, wir [G]loben dich,\n[Am]Herr, wir preisen [F]deine [G]Stärke.".to_owned(),
                    },
                    Section {
                        id: "c1".to_owned(),
                        section_type: "chorus".to_owned(),
                        label: "Chorus".to_owned(),
                        chordpro: "[F]Heilig, [C]heilig, [G]heilig bist [C]du.".to_owned(),
                    },
                ],
            },
        );
        languages.insert(
            "en".to_owned(),
            LanguageLayer {
                title: "Holy God, We Praise Thy Name".to_owned(),
                subtitle: String::new(),
                alt_titles: Vec::new(),
                notes: String::new(),
                copyright: "Public Domain".to_owned(),
                sections: vec![
                    Section {
                        id: "v1".to_owned(),
                        section_type: "verse".to_owned(),
                        label: "Verse 1".to_owned(),
                        chordpro: "[C]Holy God, we [G]praise Thy name,\n[Am]Lord of all, we [F]bow be[G]fore Thee.".to_owned(),
                    },
                    Section {
                        id: "c1".to_owned(),
                        section_type: "chorus".to_owned(),
                        label: "Chorus".to_owned(),
                        chordpro: "[F]Holy, [C]holy, [G]holy art [C]Thou.".to_owned(),
                    },
                ],
            },
        );

        Song {
            schema_version: CURRENT_SCHEMA_VERSION,
            id: "sample-export-song".to_owned(),
            slug: "grosser-gott".to_owned(),
            data_type: "song".to_owned(),
            metadata: Metadata {
                categories: vec!["Praise".to_owned()],
                genres: vec!["Hymn".to_owned()],
                album: "Sample Hymnal".to_owned(),
                track_number: "1".to_owned(),
                year: "1774".to_owned(),
                copyright: "Public Domain".to_owned(),
                tags: vec!["worship".to_owned()],
                credits: vec![
                    Credit {
                        role: "lyricist".to_owned(),
                        name: "Ignaz Franz".to_owned(),
                        language: Some("de".to_owned()),
                    },
                    Credit {
                        role: "composer".to_owned(),
                        name: "Traditional".to_owned(),
                        language: None,
                    },
                ],
                references: Vec::new(),
                legal_refs: vec![LegalRef {
                    scheme: "CCLI".to_owned(),
                    value: "123456".to_owned(),
                }],
                external_refs: Vec::new(),
                links: Vec::new(),
            },
            musical: Musical {
                bpm: "84".to_owned(),
                time_signature: "3/4".to_owned(),
                duration: "3:45".to_owned(),
                original_key: "C".to_owned(),
                last_played_key: "C".to_owned(),
                capo: "2".to_owned(),
                feel: String::new(),
                vocal_range: String::new(),
                default_arrangement: vec!["v1".to_owned(), "c1".to_owned()],
            },
            default_language: "de".to_owned(),
            languages,
            custom_fields: None,
            technical: Technical::default(),
        }
    }

    #[test]
    fn chordpro_export_contains_directives_and_sections() {
        let song = sample_multilingual_song();
        let bytes = chordpro::export_songs(&[song]).expect("chordpro export should succeed");
        let text = String::from_utf8(bytes).expect("utf-8");

        assert!(text.contains("{title: Großer Gott, wir loben dich}"));
        assert!(text.contains("{key: C}"));
        assert!(text.contains("{tempo: 84}"));
        assert!(text.contains("{time: 3/4}"));
        assert!(text.contains("{capo: 2}"));
        assert!(text.contains("{ccli: 123456}"));
        assert!(text.contains("[C]Großer Gott, wir [G]loben dich,"));
    }

    #[test]
    fn chords_over_lyrics_export_aligns_chords_and_roundtrips() {
        let song = sample_multilingual_song();
        let bytes = chords_over_lyrics::export_songs(&[song])
            .expect("chords-over-lyrics export should succeed");
        let text = String::from_utf8(bytes).expect("utf-8");

        assert!(text.contains("Großer Gott, wir loben dich"));
        assert!(text.contains("[Verse 1]"));
        assert!(text.contains("C                G"));
        assert!(text.contains("Großer Gott, wir loben dich,"));

        // Verify re-importable via our Chords-over-Lyrics importer
        let reimported = crate::onsong::import_chords_over_lyrics_bytes(
            text.as_bytes(),
            "grosser-gott.txt",
        )
        .expect("chords-over-lyrics output should re-import cleanly");
        assert_eq!(reimported.len(), 1);
    }

    #[test]
    fn openlyrics_export_roundtrips_multilingual_and_chords() {
        let song = sample_multilingual_song();
        let bytes = openlyrics::export_songs(&[song]).expect("openlyrics export should succeed");
        let xml = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(xml.contains("<ccliNo>123456</ccliNo>"));
        assert!(xml.contains("<chord name=\"C\"/>"));
        assert!(xml.contains("lang=\"de\""));
        assert!(xml.contains("lang=\"en\""));

        let imported = crate::openlyrics::import_bytes(&bytes, "grosser-gott.xml")
            .expect("openlyrics export should re-import cleanly");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].languages.len(), 2);
        assert_eq!(imported[0].musical.original_key, "C");
    }

    #[test]
    fn opensong_export_roundtrips_chords_and_metadata() {
        let song = sample_multilingual_song();
        let bytes = opensong::export_songs(&[song]).expect("opensong export should succeed");
        let xml = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(xml.contains("<title>Großer Gott, wir loben dich</title>"));
        assert!(xml.contains("[V1]"));
        assert!(xml.contains(".C                G"));

        let imported = crate::opensong::import_bytes(&bytes, "grosser-gott.xml")
            .expect("opensong export should re-import cleanly");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].musical.original_key, "C");
        let de = imported[0].languages.values().next().unwrap();
        assert!(de.sections.iter().any(|s| s.chordpro.contains("[C]")));
    }

    #[test]
    fn songbeamer_export_roundtrips_chords_and_multilingual_tracks() {
        let song = sample_multilingual_song();
        let bytes = songbeamer::export_songs(&[song]).expect("songbeamer export should succeed");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(text.contains("#LangCount=2"));
        assert!(text.contains("#Title=Großer Gott, wir loben dich"));
        assert!(text.contains("#TitleLang2=Holy God, We Praise Thy Name"));
        assert!(text.contains("#Chords="));
        assert!(text.contains("#CCLI=123456"));

        let imported = crate::songbeamer::import_bytes(&bytes, "grosser-gott.sng")
            .expect("songbeamer export should re-import cleanly");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].languages.len(), 2);
        let first_layer = imported[0].languages.values().next().unwrap();
        assert!(
            first_layer
                .sections
                .iter()
                .any(|s| s.chordpro.contains("[C]") && s.chordpro.contains("[G]")),
            "SongBeamer round-trip should preserve Base64 chords: {:?}",
            first_layer.sections
        );
    }

    #[test]
    fn musicxml_export_roundtrips_chords_and_lyrics() {
        let song = sample_multilingual_song();
        let bytes = musicxml::export_songs(&[song]).expect("musicxml export should succeed");
        let xml = String::from_utf8(bytes.clone()).expect("utf-8");
        assert!(xml.contains("<score-partwise version=\"4.0\">"));
        assert!(xml.contains("<work-title>Großer Gott, wir loben dich</work-title>"));
        assert!(xml.contains("<harmony>"));
        assert!(xml.contains("<rehearsal>Verse 1</rehearsal>"));

        let imported = crate::musicxml::import_bytes(&bytes, "grosser-gott.musicxml")
            .expect("musicxml export should re-import cleanly");
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].musical.original_key, "C");
        assert_eq!(imported[0].musical.time_signature, "3/4");
        let layer = imported[0].languages.values().next().unwrap();
        assert!(layer.sections.iter().any(|s| s.chordpro.contains("[C]")));
    }

    #[test]
    fn pdf_export_generates_valid_pdf_in_proportional_and_monospace_modes() {
        let song = sample_multilingual_song();
        let prop_bytes = pdf::export_songs_with_options(
            std::slice::from_ref(&song),
            &pdf::PdfLayoutOptions {
                font_mode: pdf::PdfFontMode::Proportional,
                ..pdf::PdfLayoutOptions::default()
            },
        )
        .expect("proportional PDF export should succeed");
        let prop_str = String::from_utf8_lossy(&prop_bytes);
        assert!(prop_str.starts_with("%PDF-1.4\n"));
        assert!(prop_str.contains("/BaseFont /Helvetica"));
        assert!(prop_str.contains("xref\n"));
        assert!(prop_str.ends_with("%%EOF\n"));

        let mono_bytes = pdf::export_songs_with_options(
            &[song],
            &pdf::PdfLayoutOptions {
                font_mode: pdf::PdfFontMode::Monospace,
                ..pdf::PdfLayoutOptions::default()
            },
        )
        .expect("monospace PDF export should succeed");
        let mono_str = String::from_utf8_lossy(&mono_bytes);
        assert!(mono_str.starts_with("%PDF-1.4\n"));
        assert!(mono_str.contains("/BaseFont /Courier"));
        assert!(mono_str.ends_with("%%EOF\n"));
    }

    #[test]
    fn ai_lyrics_export_expands_arrangement_strips_chords_and_roundtrips() {
        let mut song = sample_multilingual_song();
        // Repeat chorus in arrangement to verify full expansion for Suno/Udio
        song.musical.default_arrangement = vec!["v1".to_owned(), "c1".to_owned(), "c1".to_owned()];

        let bytes = ai_lyrics::export_songs(&[song]).expect("ai lyrics export should succeed");
        let text = String::from_utf8(bytes.clone()).expect("utf-8");

        assert!(text.contains("[Verse 1]\nGroßer Gott, wir loben dich,"));
        assert_eq!(text.matches("[Chorus]").count(), 2);
        assert!(!text.contains("[C]"));
        assert!(!text.contains("[G]"));
        assert!(!text.contains("{title:"));

        let reimported = crate::ai_lyrics::import_bytes(&bytes, "grosser-gott.txt")
            .expect("ai lyrics export should re-import cleanly");
        assert_eq!(reimported.len(), 1);
        assert_eq!(reimported[0].musical.default_arrangement.len(), 3);
    }
}
