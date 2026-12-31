use crate::chordpro::{SongViewLine, parse_chordpro_line};
use crate::model::Song;

use super::{
    ExportError, arranged_sections, effective_copyright, find_credit, find_credit_for_language,
    key_to_fifths_and_mode, parse_bpm_number, parse_chord_parts, parse_time_signature,
    primary_language_and_layer, xml_escape,
};

/// Exports a ProjectorCraft song into MusicXML 4.0 `<score-partwise>` format (`.musicxml`).
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    let song = songs.first().ok_or(ExportError::NoSongs)?;
    Ok(export_single_song(song).into_bytes())
}

pub fn export_single_song(song: &Song) -> String {
    let (lang, layer) = primary_language_and_layer(song);
    let title = layer
        .map(|l| l.title.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or("Untitled");

    let composer = find_credit(song, &["composer", "music", "artist", "author"]);
    let lyricist = find_credit_for_language(song, &["lyricist", "words"], &lang);
    let copyright = effective_copyright(song, layer);

    let (fifths, mode) = key_to_fifths_and_mode(&song.musical.original_key);
    let (beats, beat_type) = parse_time_signature(&song.musical.time_signature);

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<score-partwise version=\"4.0\">\n");
    xml.push_str(&format!(
        "  <work><work-title>{}</work-title></work>\n",
        xml_escape(title)
    ));
    xml.push_str("  <identification>\n");
    if let Some(composer) = composer {
        xml.push_str(&format!(
            "    <creator type=\"composer\">{}</creator>\n",
            xml_escape(composer)
        ));
    }
    if let Some(lyricist) = lyricist {
        xml.push_str(&format!(
            "    <creator type=\"lyricist\">{}</creator>\n",
            xml_escape(lyricist)
        ));
    }
    if let Some(copyright) = copyright {
        xml.push_str(&format!("    <rights>{}</rights>\n", xml_escape(copyright)));
    }
    xml.push_str("    <encoding><software>ProjectorCraft</software></encoding>\n");
    xml.push_str("  </identification>\n");
    xml.push_str("  <part-list>\n");
    xml.push_str("    <score-part id=\"P1\">\n");
    xml.push_str("      <part-name>Vocals</part-name>\n");
    xml.push_str("    </score-part>\n");
    xml.push_str("  </part-list>\n");
    xml.push_str("  <part id=\"P1\">\n");

    let mut measure_num: usize = 0;

    if let Some(layer) = layer {
        let sections = arranged_sections(song, layer);
        for section in sections {
            let section_label = if section.section_type != "raw" && !section.label.trim().is_empty()
            {
                Some(section.label.trim().to_owned())
            } else {
                None
            };
            let mut pending_rehearsal = section_label;

            for raw_line in section.chordpro.lines() {
                let SongViewLine::Lyrics { segments, .. } = parse_chordpro_line(raw_line) else {
                    continue;
                };

                // Collect word tokens paired with optional leading chord.
                let mut tokens: Vec<(Option<String>, String)> = Vec::new();
                for seg in segments {
                    let mut seg_chord = seg
                        .chord
                        .as_deref()
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .map(str::to_owned);
                    let words: Vec<&str> = seg.lyrics.split_whitespace().collect();
                    if words.is_empty() {
                        if let Some(chord) = seg_chord.take() {
                            tokens.push((Some(chord), String::new()));
                        }
                    } else {
                        for word in words {
                            tokens.push((seg_chord.take(), word.to_owned()));
                        }
                    }
                }
                if tokens.is_empty() {
                    continue;
                }

                // Emit one measure per lyric line (with a clean system break between lines).
                measure_num += 1;
                xml.push_str(&format!("    <measure number=\"{measure_num}\">\n"));
                if measure_num > 1 {
                    xml.push_str("      <print new-system=\"yes\"/>\n");
                }
                if measure_num == 1 {
                    xml.push_str("      <attributes>\n");
                    xml.push_str("        <divisions>4</divisions>\n");
                    xml.push_str(&format!(
                        "        <key><fifths>{fifths}</fifths><mode>{mode}</mode></key>\n"
                    ));
                    xml.push_str(&format!(
                        "        <time><beats>{beats}</beats><beat-type>{beat_type}</beat-type></time>\n"
                    ));
                    xml.push_str("        <clef><sign>G</sign><line>2</line></clef>\n");
                    xml.push_str("      </attributes>\n");
                    if let Some(bpm) = parse_bpm_number(&song.musical.bpm) {
                        xml.push_str(&format!(
                            "      <direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type><sound tempo=\"{bpm}\"/></direction>\n"
                        ));
                    }
                }
                if let Some(rehearsal) = pending_rehearsal.take() {
                    xml.push_str(&format!(
                        "      <direction placement=\"above\"><direction-type><rehearsal>{}</rehearsal></direction-type></direction>\n",
                        xml_escape(&rehearsal)
                    ));
                }

                for (chord, word) in tokens {
                    if let Some(chord_text) = chord {
                        xml.push_str(&render_harmony_xml(&chord_text));
                    }
                    xml.push_str("      <note>\n");
                    xml.push_str("        <pitch><step>C</step><octave>4</octave></pitch>\n");
                    xml.push_str("        <duration>4</duration>\n");
                    xml.push_str("        <type>quarter</type>\n");
                    if !word.is_empty() {
                        xml.push_str(&format!(
                            "        <lyric number=\"1\"><syllabic>single</syllabic><text>{}</text></lyric>\n",
                            xml_escape(&word)
                        ));
                    }
                    xml.push_str("      </note>\n");
                }

                xml.push_str("    </measure>\n");
            }
        }
    }

    if measure_num == 0 {
        xml.push_str("    <measure number=\"1\">\n");
        xml.push_str("      <attributes>\n");
        xml.push_str("        <divisions>4</divisions>\n");
        xml.push_str(&format!(
            "        <key><fifths>{fifths}</fifths><mode>{mode}</mode></key>\n"
        ));
        xml.push_str(&format!(
            "        <time><beats>{beats}</beats><beat-type>{beat_type}</beat-type></time>\n"
        ));
        xml.push_str("        <clef><sign>G</sign><line>2</line></clef>\n");
        xml.push_str("      </attributes>\n");
        xml.push_str("      <note><rest/><duration>16</duration><type>whole</type></note>\n");
        xml.push_str("    </measure>\n");
    }

    xml.push_str("  </part>\n");
    xml.push_str("</score-partwise>\n");
    xml
}

fn render_harmony_xml(chord: &str) -> String {
    let Some(parts) = parse_chord_parts(chord) else {
        return String::new();
    };
    let mut xml = String::new();
    xml.push_str("      <harmony>\n");
    xml.push_str("        <root>\n");
    xml.push_str(&format!(
        "          <root-step>{}</root-step>\n",
        parts.root_step
    ));
    if parts.root_alter != 0 {
        xml.push_str(&format!(
            "          <root-alter>{}</root-alter>\n",
            parts.root_alter
        ));
    }
    xml.push_str("        </root>\n");
    if parts.kind_text.is_empty() {
        xml.push_str(&format!("        <kind>{}</kind>\n", parts.kind));
    } else {
        xml.push_str(&format!(
            "        <kind text=\"{}\">{}</kind>\n",
            xml_escape(&parts.kind_text),
            parts.kind
        ));
    }
    if let Some((bass_step, bass_alter)) = parts.bass {
        xml.push_str("        <bass>\n");
        xml.push_str(&format!("          <bass-step>{bass_step}</bass-step>\n"));
        if bass_alter != 0 {
            xml.push_str(&format!(
                "          <bass-alter>{bass_alter}</bass-alter>\n"
            ));
        }
        xml.push_str("        </bass>\n");
    }
    xml.push_str("      </harmony>\n");
    xml
}
