use crate::chordpro::{ChordLyricSegment, SongViewLine, parse_chordpro_line};
use crate::model::Song;

use super::{
    ExportError, arranged_sections, effective_copyright, find_credit, parse_positive_capo,
    primary_language_and_layer,
};

/// Exports one or more songs as monospaced Chords-over-Lyrics plain text (`.txt`).
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    if songs.is_empty() {
        return Err(ExportError::NoSongs);
    }

    let mut out = String::new();
    for (idx, song) in songs.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n========================================\n\n");
        }
        out.push_str(&export_single_song(song));
    }
    Ok(out.into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let (_lang, layer) = primary_language_and_layer(song);
    let mut lines: Vec<String> = Vec::new();

    let title = layer
        .map(|l| l.title.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or("Untitled");
    lines.push(title.to_owned());

    if let Some(subtitle) = layer.map(|l| l.subtitle.trim()).filter(|s| !s.is_empty()) {
        lines.push(subtitle.to_owned());
    }
    if let Some(artist) = find_credit(song, &["artist", "author", "composer"]) {
        lines.push(format!("Artist: {artist}"));
    }

    let mut meta_parts: Vec<String> = Vec::new();
    if !song.musical.original_key.trim().is_empty() {
        meta_parts.push(format!("Key: {}", song.musical.original_key.trim()));
    }
    if let Some(capo) = parse_positive_capo(&song.musical.capo) {
        meta_parts.push(format!("Capo: {capo}"));
    }
    if !song.musical.bpm.trim().is_empty() {
        meta_parts.push(format!("Tempo: {} BPM", song.musical.bpm.trim()));
    }
    if !song.musical.time_signature.trim().is_empty() {
        meta_parts.push(format!("Time: {}", song.musical.time_signature.trim()));
    }
    if !meta_parts.is_empty() {
        lines.push(meta_parts.join(" | "));
    }

    if let Some(layer) = layer {
        let sections = arranged_sections(song, layer);
        for section in sections {
            lines.push(String::new());
            if section.section_type != "raw" && !section.label.trim().is_empty() {
                lines.push(format!("[{}]", section.label.trim()));
            }
            for raw_line in section.chordpro.lines() {
                match parse_chordpro_line(raw_line) {
                    SongViewLine::Empty => lines.push(String::new()),
                    SongViewLine::Comment(comment) => {
                        lines.push(format!("({comment})"));
                    }
                    SongViewLine::Lyrics {
                        has_chords,
                        segments,
                    } => {
                        if has_chords {
                            let (chord_line, lyric_line) =
                                format_chord_over_lyric_pair(&segments);
                            if !chord_line.is_empty() {
                                lines.push(chord_line);
                            }
                            if !lyric_line.is_empty() {
                                lines.push(lyric_line);
                            }
                        } else {
                            let lyric: String =
                                segments.into_iter().map(|seg| seg.lyrics).collect();
                            lines.push(lyric.trim_end().to_owned());
                        }
                    }
                }
            }
        }
    }

    if let Some(copyright) = effective_copyright(song, layer) {
        lines.push(String::new());
        lines.push(copyright.to_owned());
    }

    let mut result = lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// Aligns a ChordPro line's segments into a monospaced `(chord_line, lyric_line)` pair.
///
/// Guarantees at least one space between adjacent chords and preserves UTF-8 character column alignment.
pub(crate) fn format_chord_over_lyric_pair(segments: &[ChordLyricSegment]) -> (String, String) {
    let mut chord_line = String::new();
    let mut lyric_line = String::new();
    let mut chord_col: usize = 0;
    let mut lyric_col: usize = 0;

    for seg in segments {
        if let Some(chord) = seg.chord.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            let target_col = if chord_col > 0 && lyric_col <= chord_col {
                chord_col + 1
            } else {
                lyric_col
            };
            if target_col > chord_col {
                for _ in 0..(target_col - chord_col) {
                    chord_line.push(' ');
                }
                chord_col = target_col;
            }
            if target_col > lyric_col {
                for _ in 0..(target_col - lyric_col) {
                    lyric_line.push(' ');
                }
                lyric_col = target_col;
            }
            chord_line.push_str(chord);
            chord_col += chord.chars().count();
        }
        if !seg.lyrics.is_empty() {
            lyric_line.push_str(&seg.lyrics);
            lyric_col += seg.lyrics.chars().count();
        }
    }

    (
        chord_line.trim_end().to_owned(),
        lyric_line.trim_end().to_owned(),
    )
}
