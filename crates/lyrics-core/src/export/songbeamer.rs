use crate::chordpro::{SongViewLine, parse_chordpro_line};
use crate::model::{Section, Song};

use super::{
    ExportError, base64_encode, effective_copyright, find_credit, find_legal_ref,
    ordered_language_keys, primary_language_and_layer,
};

/// Exports a ProjectorCraft song into SongBeamer `.sng` format (UTF-8 with Base64 `#Chords` & `#Comments`).
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    let song = songs.first().ok_or(ExportError::NoSongs)?;
    Ok(export_single_song(song).into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let langs = ordered_language_keys(song);
    let lang_count = langs.len().max(1);
    let (_primary_lang, primary_layer) = primary_language_and_layer(song);

    let mut headers: Vec<String> = Vec::new();
    headers.push("#Version=3".to_owned());
    headers.push(format!("#LangCount={lang_count}"));

    for (idx, lang) in langs.iter().enumerate() {
        if let Some(layer) = song.languages.get(lang) {
            let title = layer.title.trim();
            if !title.is_empty() {
                if idx == 0 {
                    headers.push(format!("#Title={title}"));
                } else {
                    headers.push(format!("#TitleLang{}={title}", idx + 1));
                }
            }
        }
    }
    if !headers.iter().any(|h| h.starts_with("#Title=")) {
        headers.push("#Title=Untitled".to_owned());
    }

    if let Some(author) = find_credit(song, &["lyricist", "author", "artist"]) {
        headers.push(format!("#Author={author}"));
    }
    if let Some(melody) = find_credit(song, &["composer", "music"]) {
        headers.push(format!("#Melody={melody}"));
    }
    if let Some(copyright) = effective_copyright(song, primary_layer) {
        headers.push(format!("#(c)={copyright}"));
    }
    if let Some(ccli) = find_legal_ref(song, &["ccli", "ccli_song_number"]) {
        headers.push(format!("#CCLI={ccli}"));
    }
    if !song.musical.original_key.trim().is_empty() {
        headers.push(format!("#Key={}", song.musical.original_key.trim()));
    }
    if !song.musical.bpm.trim().is_empty() {
        headers.push(format!("#Tempo={}", song.musical.bpm.trim()));
    }
    if !song.musical.time_signature.trim().is_empty() {
        headers.push(format!(
            "#TimeSignature={}",
            song.musical.time_signature.trim()
        ));
    }
    if !song.metadata.categories.is_empty() {
        headers.push(format!("#Categories={}", song.metadata.categories.join(", ")));
    }

    let primary_sections: &[Section] = primary_layer
        .map(|l| l.sections.as_slice())
        .unwrap_or(&[]);

    // VerseOrder from arrangement
    if !song.musical.default_arrangement.is_empty() {
        let labels: Vec<String> = song
            .musical
            .default_arrangement
            .iter()
            .filter_map(|id| {
                primary_sections
                    .iter()
                    .find(|s| s.id == *id)
                    .map(|s| songbeamer_section_marker(s))
            })
            .collect();
        if !labels.is_empty() {
            headers.push(format!("#VerseOrder={}", labels.join(",")));
        }
    }

    if let Some(notes) = primary_layer
        .map(|l| l.notes.trim())
        .filter(|n| !n.is_empty())
    {
        headers.push(format!("#Comments={}", base64_encode(notes.as_bytes())));
    }

    // Build body lines (slides separated by `---`) and track exact 0-based row indices for `#Chords`.
    let mut body_lines: Vec<String> = Vec::new();
    let mut chord_entries: Vec<String> = Vec::new();

    for (sec_idx, section) in primary_sections.iter().enumerate() {
        if sec_idx > 0 {
            body_lines.push("---".to_owned());
        }
        let marker = songbeamer_section_marker(section);
        if !marker.is_empty() {
            body_lines.push(marker);
        }

        // Collect parallel lyric lines per language for this section.
        let primary_lines = extract_chordpro_lines_and_chords(&section.chordpro);
        let secondary_tracks: Vec<Vec<String>> = langs
            .iter()
            .skip(1)
            .map(|lang| {
                song.languages
                    .get(lang)
                    .and_then(|l| {
                        l.sections
                            .iter()
                            .find(|s| s.id == section.id)
                            .or_else(|| l.sections.get(sec_idx))
                    })
                    .map(|s| {
                        extract_chordpro_lines_and_chords(&s.chordpro)
                            .into_iter()
                            .map(|(text, _)| text)
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();

        let line_count = primary_lines
            .len()
            .max(secondary_tracks.iter().map(Vec::len).max().unwrap_or(0));

        for line_idx in 0..line_count {
            let row_index = body_lines.len();
            if let Some((plain_line, line_chords)) = primary_lines.get(line_idx) {
                let prefix = if lang_count > 1 { "##1 " } else { "" };
                let prefix_len = prefix.chars().count();
                for (col, chord) in line_chords {
                    chord_entries.push(format!("{},{},{}", col + prefix_len, row_index, chord));
                }
                body_lines.push(format!("{prefix}{plain_line}"));
            } else if lang_count > 1 {
                body_lines.push("##1 ".to_owned());
            }

            for (track_offset, track) in secondary_tracks.iter().enumerate() {
                if let Some(sec_text) = track.get(line_idx) {
                    if !sec_text.is_empty() {
                        body_lines.push(format!("##{} {sec_text}", track_offset + 2));
                    }
                }
            }
        }
    }

    if !chord_entries.is_empty() {
        let joined = chord_entries.join("\r\n");
        headers.push(format!("#Chords={}", base64_encode(joined.as_bytes())));
    }

    let mut out = String::new();
    for header in headers {
        out.push_str(&header);
        out.push('\n');
    }
    out.push_str("---\n");
    for line in body_lines {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn songbeamer_section_marker(section: &Section) -> String {
    if section.section_type == "raw" {
        return String::new();
    }
    let trimmed = section.label.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    match section.section_type.trim().to_ascii_lowercase().as_str() {
        "chorus" | "refrain" => "Chorus".to_owned(),
        "bridge" => "Bridge".to_owned(),
        "pre_chorus" | "pre-chorus" => "Pre-Chorus".to_owned(),
        "intro" => "Intro".to_owned(),
        "outro" | "ending" | "coda" => "Ending".to_owned(),
        _ => "Verse".to_owned(),
    }
}

fn extract_chordpro_lines_and_chords(chordpro: &str) -> Vec<(String, Vec<(usize, String)>)> {
    let mut result = Vec::new();
    for raw_line in chordpro.lines() {
        match parse_chordpro_line(raw_line) {
            SongViewLine::Empty | SongViewLine::Comment(_) => {}
            SongViewLine::Lyrics { segments, .. } => {
                let mut plain = String::new();
                let mut chords = Vec::new();
                for seg in segments {
                    if let Some(chord) = seg.chord.as_deref().map(str::trim).filter(|c| !c.is_empty())
                    {
                        chords.push((plain.chars().count(), chord.to_owned()));
                    }
                    plain.push_str(&seg.lyrics);
                }
                if !plain.trim().is_empty() || !chords.is_empty() {
                    result.push((plain, chords));
                }
            }
        }
    }
    result
}
