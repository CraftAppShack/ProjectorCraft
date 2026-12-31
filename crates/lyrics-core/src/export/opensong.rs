use std::collections::HashMap;

use crate::chordpro::{SongViewLine, parse_chordpro_line};
use crate::model::{Section, Song};

use super::chords_over_lyrics::format_chord_over_lyric_pair;
use super::{
    ExportError, effective_copyright, find_credit, find_legal_ref, parse_positive_capo,
    primary_language_and_layer, xml_escape,
};

/// Exports a ProjectorCraft song into OpenSong XML format (`.xml`).
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    let song = songs.first().ok_or(ExportError::NoSongs)?;
    Ok(export_single_song(song).into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let (_lang, layer) = primary_language_and_layer(song);
    let title = layer
        .map(|l| l.title.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or("Untitled");

    let author = find_credit(song, &["artist", "author", "composer", "lyricist"]).unwrap_or("");
    let copyright = effective_copyright(song, layer).unwrap_or("");
    let ccli = find_legal_ref(song, &["ccli", "ccli_song_number"]).unwrap_or("");

    let sections = layer.map(|l| l.sections.as_slice()).unwrap_or(&[]);
    let section_tags = build_opensong_tags(sections);
    let presentation = song
        .musical
        .default_arrangement
        .iter()
        .filter_map(|id| section_tags.get(id).map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");

    let themes = song
        .metadata
        .categories
        .iter()
        .chain(song.metadata.genres.iter())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ");

    let lyrics = build_opensong_lyrics(sections, &section_tags);

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<song>\n");
    xml.push_str(&format!("  <title>{}</title>\n", xml_escape(title)));
    xml.push_str(&format!("  <author>{}</author>\n", xml_escape(author)));
    xml.push_str(&format!("  <copyright>{}</copyright>\n", xml_escape(copyright)));
    xml.push_str(&format!(
        "  <presentation>{}</presentation>\n",
        xml_escape(&presentation)
    ));
    xml.push_str(&format!("  <ccli>{}</ccli>\n", xml_escape(ccli)));
    if !song.musical.original_key.trim().is_empty() {
        xml.push_str(&format!(
            "  <key>{}</key>\n",
            xml_escape(song.musical.original_key.trim())
        ));
    }
    if !song.musical.bpm.trim().is_empty() {
        xml.push_str(&format!(
            "  <tempo>{}</tempo>\n",
            xml_escape(song.musical.bpm.trim())
        ));
    }
    if !song.musical.time_signature.trim().is_empty() {
        xml.push_str(&format!(
            "  <time_sig>{}</time_sig>\n",
            xml_escape(song.musical.time_signature.trim())
        ));
    }
    if let Some(capo) = parse_positive_capo(&song.musical.capo) {
        xml.push_str(&format!("  <capo print=\"true\">{capo}</capo>\n"));
    }
    if !themes.is_empty() {
        xml.push_str(&format!("  <theme>{}</theme>\n", xml_escape(&themes)));
    }
    xml.push_str(&format!("  <lyrics>{}</lyrics>\n", xml_escape(&lyrics)));
    xml.push_str("</song>\n");
    xml
}

fn build_opensong_tags(sections: &[Section]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for section in sections {
        let prefix = match section.section_type.trim().to_ascii_lowercase().as_str() {
            "chorus" | "refrain" => "C",
            "pre_chorus" | "pre-chorus" | "prechorus" => "P",
            "bridge" => "B",
            "tag" | "coda" | "outro" | "ending" | "post_chorus" | "post-chorus" => "T",
            _ => "V",
        };
        let count = counts.entry(prefix).or_insert(0);
        *count += 1;
        let tag = if prefix == "V" || *count > 1 {
            format!("{prefix}{count}")
        } else {
            prefix.to_owned()
        };
        map.insert(section.id.clone(), tag);
    }
    map
}

fn build_opensong_lyrics(sections: &[Section], tags: &HashMap<String, String>) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    for (idx, section) in sections.iter().enumerate() {
        if idx > 0 {
            out_lines.push(String::new());
        }
        let tag = tags.get(&section.id).map(String::as_str).unwrap_or("V1");
        out_lines.push(format!("[{tag}]"));

        for raw_line in section.chordpro.lines() {
            match parse_chordpro_line(raw_line) {
                SongViewLine::Empty => {}
                SongViewLine::Comment(comment) => {
                    out_lines.push(format!(";{comment}"));
                }
                SongViewLine::Lyrics {
                    has_chords,
                    segments,
                } => {
                    if has_chords {
                        let (chord_line, lyric_line) = format_chord_over_lyric_pair(&segments);
                        if !chord_line.is_empty() {
                            out_lines.push(format!(".{chord_line}"));
                        }
                        if !lyric_line.is_empty() {
                            out_lines.push(format!(" {lyric_line}"));
                        }
                    } else {
                        let lyric: String = segments.into_iter().map(|seg| seg.lyrics).collect();
                        if !lyric.trim().is_empty() {
                            out_lines.push(format!(" {}", lyric.trim_end()));
                        }
                    }
                }
            }
        }
    }
    out_lines.join("\n")
}
