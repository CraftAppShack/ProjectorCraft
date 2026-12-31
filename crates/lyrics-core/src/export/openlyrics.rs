use std::collections::HashMap;

use crate::chordpro::{SongViewLine, parse_chordpro_line};
use crate::model::{Section, Song};

use super::{
    ExportError, effective_copyright, find_legal_ref, ordered_language_keys, parse_bpm_number,
    primary_language_and_layer, xml_escape,
};

/// Exports a ProjectorCraft song into OpenLyrics v0.9 XML (`.xml`).
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    let song = songs.first().ok_or(ExportError::NoSongs)?;
    Ok(export_single_song(song).into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let (_primary_lang, primary_layer) = primary_language_and_layer(song);
    let langs = ordered_language_keys(song);

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<song xmlns=\"http://openlyrics.info/namespace/2009/song\" version=\"0.9\" createdIn=\"ProjectorCraft\" modifiedIn=\"ProjectorCraft\">\n",
    );
    xml.push_str("  <properties>\n");

    // Titles (one per language layer)
    xml.push_str("    <titles>\n");
    let mut wrote_title = false;
    for lang in &langs {
        if let Some(layer) = song.languages.get(lang) {
            let title = layer.title.trim();
            if !title.is_empty() {
                xml.push_str(&format!(
                    "      <title lang=\"{}\">{}</title>\n",
                    xml_escape(lang),
                    xml_escape(title)
                ));
                wrote_title = true;
            }
        }
    }
    if !wrote_title {
        xml.push_str("      <title>Untitled</title>\n");
    }
    xml.push_str("    </titles>\n");

    // Authors
    let mut authors: Vec<(Option<&str>, String)> = Vec::new();
    for credit in &song.metadata.credits {
        let name = credit.name.trim();
        if name.is_empty() {
            continue;
        }
        let author_type = match credit.role.trim().to_ascii_lowercase().as_str() {
            "lyricist" | "words" => Some("words"),
            "composer" | "music" => Some("music"),
            "translator" | "translation" => Some("translation"),
            _ => None,
        };
        authors.push((author_type, name.to_owned()));
    }
    if !authors.is_empty() {
        xml.push_str("    <authors>\n");
        for (kind, name) in authors {
            if let Some(kind) = kind {
                xml.push_str(&format!(
                    "      <author type=\"{kind}\">{}</author>\n",
                    xml_escape(&name)
                ));
            } else {
                xml.push_str(&format!("      <author>{}</author>\n", xml_escape(&name)));
            }
        }
        xml.push_str("    </authors>\n");
    }

    if let Some(copyright) = effective_copyright(song, primary_layer) {
        xml.push_str(&format!(
            "    <copyright>{}</copyright>\n",
            xml_escape(copyright)
        ));
    }

    if let Some(ccli) = find_legal_ref(song, &["ccli", "ccli_song_number"]) {
        xml.push_str(&format!("    <ccliNo>{}</ccliNo>\n", xml_escape(ccli)));
    }

    if !song.musical.original_key.trim().is_empty() {
        xml.push_str(&format!(
            "    <key>{}</key>\n",
            xml_escape(song.musical.original_key.trim())
        ));
    }
    if let Some(bpm) = parse_bpm_number(&song.musical.bpm) {
        xml.push_str(&format!("    <tempo type=\"bpm\">{bpm}</tempo>\n"));
    }

    // Build stable OpenLyrics verse name map (section.id -> v1 / c1 / b1 / ...)
    let verse_names = build_openlyrics_verse_names(primary_layer.map(|l| l.sections.as_slice()).unwrap_or(&[]));
    if !song.musical.default_arrangement.is_empty() {
        let order: Vec<&str> = song
            .musical
            .default_arrangement
            .iter()
            .filter_map(|id| verse_names.get(id).map(String::as_str))
            .collect();
        if !order.is_empty() {
            xml.push_str(&format!(
                "    <verseOrder>{}</verseOrder>\n",
                xml_escape(&order.join(" "))
            ));
        }
    }

    let mut themes: Vec<&str> = Vec::new();
    for item in song
        .metadata
        .categories
        .iter()
        .chain(song.metadata.genres.iter())
        .chain(song.metadata.tags.iter())
    {
        let trimmed = item.trim();
        if !trimmed.is_empty() && !themes.iter().any(|t| t.eq_ignore_ascii_case(trimmed)) {
            themes.push(trimmed);
        }
    }
    if !themes.is_empty() {
        xml.push_str("    <themes>\n");
        for theme in themes {
            xml.push_str(&format!("      <theme>{}</theme>\n", xml_escape(theme)));
        }
        xml.push_str("    </themes>\n");
    }

    if let Some(notes) = primary_layer
        .map(|l| l.notes.trim())
        .filter(|n| !n.is_empty())
    {
        xml.push_str("    <comments>\n");
        xml.push_str(&format!(
            "      <comment>{}</comment>\n",
            xml_escape(notes)
        ));
        xml.push_str("    </comments>\n");
    }

    xml.push_str("  </properties>\n");
    xml.push_str("  <lyrics>\n");

    let multilingual = langs.len() > 1;
    for lang in &langs {
        let Some(layer) = song.languages.get(lang) else {
            continue;
        };
        let lang_names = if verse_names.is_empty() {
            build_openlyrics_verse_names(&layer.sections)
        } else {
            let mut merged = verse_names.clone();
            let extra = build_openlyrics_verse_names(&layer.sections);
            for (k, v) in extra {
                merged.entry(k).or_insert(v);
            }
            merged
        };

        for section in &layer.sections {
            let name = lang_names
                .get(&section.id)
                .map(String::as_str)
                .unwrap_or("v1");
            if multilingual && !lang.is_empty() {
                xml.push_str(&format!(
                    "    <verse name=\"{}\" lang=\"{}\">\n",
                    xml_escape(name),
                    xml_escape(lang)
                ));
            } else {
                xml.push_str(&format!("    <verse name=\"{}\">\n", xml_escape(name)));
            }
            xml.push_str("      <lines>");
            let rendered_lines = render_openlyrics_lines(&section.chordpro);
            xml.push_str(&rendered_lines);
            xml.push_str("</lines>\n");
            xml.push_str("    </verse>\n");
        }
    }

    xml.push_str("  </lyrics>\n");
    xml.push_str("</song>\n");
    xml
}

fn build_openlyrics_verse_names(sections: &[Section]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut counters: HashMap<&str, usize> = HashMap::new();
    for section in sections {
        let prefix = match section.section_type.trim().to_ascii_lowercase().as_str() {
            "chorus" | "refrain" => "c",
            "pre_chorus" | "pre-chorus" | "prechorus" => "p",
            "bridge" => "b",
            "intro" => "i",
            "outro" | "ending" | "coda" | "tag" | "post_chorus" | "post-chorus" => "e",
            "interlude" | "instrumental" | "solo" => "o",
            _ => "v",
        };
        let count = counters.entry(prefix).or_insert(0);
        *count += 1;
        map.insert(section.id.clone(), format!("{prefix}{count}"));
    }
    map
}

fn render_openlyrics_lines(chordpro: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for raw_line in chordpro.lines() {
        match parse_chordpro_line(raw_line) {
            SongViewLine::Empty => {}
            SongViewLine::Comment(comment) => {
                parts.push(format!("<comment>{}</comment>", xml_escape(&comment)));
            }
            SongViewLine::Lyrics { segments, .. } => {
                let mut line_xml = String::new();
                for seg in segments {
                    if let Some(chord) = seg.chord.as_deref().map(str::trim).filter(|c| !c.is_empty())
                    {
                        line_xml.push_str(&format!("<chord name=\"{}\"/>", xml_escape(chord)));
                    }
                    line_xml.push_str(&xml_escape(&seg.lyrics));
                }
                if !line_xml.is_empty() {
                    parts.push(line_xml);
                }
            }
        }
    }
    parts.join("<br/>")
}
