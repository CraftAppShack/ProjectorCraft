use crate::chordpro::render_sections;
use crate::model::Song;

use super::{
    ExportError, effective_copyright, find_credit, find_credit_for_language, find_legal_ref,
    parse_positive_capo, primary_language_and_layer,
};

/// Exports one or more ProjectorCraft songs into standard ChordPro text (`.cho` / `.chopro` / `.chordpro`).
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    if songs.is_empty() {
        return Err(ExportError::NoSongs);
    }

    let mut out = String::new();
    for (idx, song) in songs.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n{new_song}\n\n");
        }
        out.push_str(&export_single_song(song));
    }
    Ok(out.into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let (lang, layer) = primary_language_and_layer(song);
    let mut lines: Vec<String> = Vec::new();

    let title = layer
        .map(|l| l.title.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or("Untitled");
    lines.push(format!("{{title: {title}}}"));

    if let Some(subtitle) = layer.map(|l| l.subtitle.trim()).filter(|s| !s.is_empty()) {
        lines.push(format!("{{subtitle: {subtitle}}}"));
    }
    if let Some(artist) = find_credit(song, &["artist", "author"]) {
        lines.push(format!("{{artist: {artist}}}"));
    }
    if let Some(composer) = find_credit(song, &["composer", "music"]) {
        lines.push(format!("{{composer: {composer}}}"));
    }
    if let Some(lyricist) = find_credit_for_language(song, &["lyricist", "words"], &lang) {
        lines.push(format!("{{lyricist: {lyricist}}}"));
    }
    if !song.musical.original_key.trim().is_empty() {
        lines.push(format!("{{key: {}}}", song.musical.original_key.trim()));
    }
    if !song.musical.bpm.trim().is_empty() {
        lines.push(format!("{{tempo: {}}}", song.musical.bpm.trim()));
    }
    if !song.musical.time_signature.trim().is_empty() {
        lines.push(format!("{{time: {}}}", song.musical.time_signature.trim()));
    }
    if let Some(capo) = parse_positive_capo(&song.musical.capo) {
        lines.push(format!("{{capo: {capo}}}"));
    }
    if !song.metadata.year.trim().is_empty() {
        lines.push(format!("{{year: {}}}", song.metadata.year.trim()));
    }
    if !song.metadata.album.trim().is_empty() {
        lines.push(format!("{{album: {}}}", song.metadata.album.trim()));
    }
    if let Some(copyright) = effective_copyright(song, layer) {
        lines.push(format!("{{copyright: {copyright}}}"));
    }
    if let Some(ccli) = find_legal_ref(song, &["ccli", "ccli_song_number"]) {
        lines.push(format!("{{ccli: {ccli}}}"));
    }
    if !lang.is_empty() {
        lines.push(format!("{{meta: language {lang}}}"));
    }

    if let Some(layer) = layer {
        let body = render_sections(&layer.sections);
        if !body.trim().is_empty() {
            lines.push(String::new());
            lines.push(body);
        }
    }

    let mut result = lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}
