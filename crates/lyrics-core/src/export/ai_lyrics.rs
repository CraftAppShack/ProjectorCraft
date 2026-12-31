use crate::chordpro::{SongViewLine, parse_chordpro_line};
use crate::model::{Section, Song};

use super::{ExportError, arranged_sections, primary_language_and_layer};

/// Exports one or more songs into AI music prompt lyrics format (Suno / Udio / `.txt`).
///
/// Expands the full arrangement order, emits `[Section]` tags (preserving descriptive labels such as
/// `[Instrumental Intro]`), and strips all inline chord symbols so the output can be pasted directly
/// into AI music generators.
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    if songs.is_empty() {
        return Err(ExportError::NoSongs);
    }

    let mut out = String::new();
    for (idx, song) in songs.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n---\n\n");
        }
        out.push_str(&export_single_song(song));
    }
    Ok(out.into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let (_lang, layer) = primary_language_and_layer(song);
    let Some(layer) = layer else {
        return String::new();
    };

    let sections = arranged_sections(song, layer);
    let mut blocks: Vec<String> = Vec::new();

    for section in sections {
        let mut block_lines: Vec<String> = Vec::new();
        let tag = ai_section_tag(section);
        if !tag.is_empty() {
            block_lines.push(format!("[{tag}]"));
        }

        for raw_line in section.chordpro.lines() {
            match parse_chordpro_line(raw_line) {
                SongViewLine::Empty => {}
                SongViewLine::Comment(comment) => {
                    let trimmed = comment.trim();
                    if !trimmed.is_empty() {
                        block_lines.push(format!("({trimmed})"));
                    }
                }
                SongViewLine::Lyrics { segments, .. } => {
                    let lyric: String = segments.into_iter().map(|seg| seg.lyrics).collect();
                    let trimmed = lyric.trim();
                    if !trimmed.is_empty() {
                        block_lines.push(trimmed.to_owned());
                    }
                }
            }
        }

        if !block_lines.is_empty() {
            blocks.push(block_lines.join("\n"));
        }
    }

    let mut result = blocks.join("\n\n");
    if !result.is_empty() && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn ai_section_tag(section: &Section) -> String {
    if section.section_type == "raw" {
        return String::new();
    }
    let trimmed = section.label.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    match section.section_type.trim().to_ascii_lowercase().as_str() {
        "chorus" => "Chorus".to_owned(),
        "refrain" => "Refrain".to_owned(),
        "pre_chorus" | "pre-chorus" => "Pre-Chorus".to_owned(),
        "post_chorus" | "post-chorus" => "Post-Chorus".to_owned(),
        "bridge" => "Bridge".to_owned(),
        "intro" => "Intro".to_owned(),
        "outro" | "ending" => "Outro".to_owned(),
        "coda" => "Coda".to_owned(),
        "instrumental" | "solo" | "interlude" => "Instrumental".to_owned(),
        _ => "Verse".to_owned(),
    }
}
