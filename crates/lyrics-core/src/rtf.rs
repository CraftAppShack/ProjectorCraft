use thiserror::Error;

use crate::model::{Credit, Song, sanitize_slug};
use crate::onsong;

#[derive(Debug, Error)]
pub enum RtfError {
    #[error("Input is not a valid Rich Text Format (.rtf) document")]
    NotRtf,
    #[error("RTF document contains no readable song text")]
    EmptyDocument,
}

/// Extracted plain text and optional `\info` metadata from an RTF document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RtfDocument {
    pub text: String,
    pub title: String,
    pub author: String,
    pub comments: String,
    pub keywords: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RtfCodepage {
    Windows1252,
    MacRoman,
    Utf8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupDestination {
    Body,
    Skip,
    InfoContainer,
    InfoTitle,
    InfoAuthor,
    InfoComments,
    InfoKeywords,
}

#[derive(Clone, Copy)]
struct GroupState {
    uc: usize,
    destination: GroupDestination,
}

/// Imports a standalone **Rich Text Format (`.rtf`)** song file.
///
/// Extracts clean plain text (handling Windows-1252, MacRoman, UTF-8, `\uN` Unicode escapes,
/// `\par`/`\line` breaks, and `\info` metadata) and parses optional section headings and
/// chords-over-lyrics / inline ChordPro chords into a ProjectorCraft [`Song`].
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, RtfError> {
    let doc = parse_rtf_bytes(input)?;
    if doc.text.trim().is_empty() {
        return Err(RtfError::EmptyDocument);
    }

    let effective_filename = if !doc.title.trim().is_empty() {
        doc.title.trim()
    } else {
        filename
    };

    let mut song = onsong::parse_chords_over_lyrics(&doc.text, effective_filename)
        .map_err(|_| RtfError::EmptyDocument)?;

    // Enrich with RTF `\info` metadata when not already present in the body.
    if !doc.title.trim().is_empty() {
        if let Some(layer) = song.languages.get_mut(&song.default_language) {
            if layer.title.eq_ignore_ascii_case(filename_stem(filename))
                || layer.title == "Untitled Song"
            {
                layer.title = doc.title.trim().to_owned();
                song.slug = sanitize_slug(&layer.title);
            }
        }
    }

    if !doc.author.trim().is_empty() {
        for part in doc.author.split([';', '/']) {
            let name = part.trim();
            if !name.is_empty()
                && !song
                    .metadata
                    .credits
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(name))
            {
                song.metadata.credits.push(Credit {
                    role: "author".to_owned(),
                    name: name.to_owned(),
                    language: None,
                });
            }
        }
    }

    if !doc.comments.trim().is_empty() {
        if let Some(layer) = song.languages.get_mut(&song.default_language) {
            let comment = doc.comments.trim();
            if layer.notes.is_empty() {
                layer.notes = comment.to_owned();
            } else if !layer.notes.contains(comment) {
                layer.notes.push('\n');
                layer.notes.push_str(comment);
            }
        }
    }

    if !doc.keywords.trim().is_empty() {
        for kw in doc.keywords.split([',', ';']) {
            let cleaned = kw.trim();
            if !cleaned.is_empty()
                && !song
                    .metadata
                    .tags
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(cleaned))
            {
                song.metadata.tags.push(cleaned.to_owned());
            }
        }
    }

    Ok(vec![song])
}

/// Extracts clean plain text from an RTF payload (used by both the `.rtf` importer and
/// ProPresenter `.pro5` / `.pro6` Base64-encoded `RTFData` blocks).
pub fn extract_plain_text(rtf_bytes: &[u8]) -> Result<String, RtfError> {
    let doc = parse_rtf_bytes(rtf_bytes)?;
    Ok(doc.text)
}

/// Parses an RTF byte stream into plain text and optional `\info` metadata.
pub fn parse_rtf_bytes(input: &[u8]) -> Result<RtfDocument, RtfError> {
    // Strip optional UTF-8 BOM and leading whitespace.
    let bytes = input.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(input);
    let mut start = 0usize;
    while start < bytes.len() && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    let slice = &bytes[start..];
    if !slice.starts_with(b"{\\rtf") && !slice.starts_with(b"{\\RTF") {
        return Err(RtfError::NotRtf);
    }

    let mut doc = RtfDocument::default();
    let mut codepage = RtfCodepage::Windows1252;
    let mut stack: Vec<GroupState> = vec![GroupState {
        uc: 1,
        destination: GroupDestination::Body,
    }];
    let mut skip_chars: usize = 0;
    let mut pending_utf16_high: Option<u16> = None;
    let mut pending_utf8_bytes: Vec<u8> = Vec::new();
    let mut i = 0usize;

    while i < slice.len() {
        let b = slice[i];
        match b {
            b'{' => {
                flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                let top = *stack.last().unwrap_or(&GroupState {
                    uc: 1,
                    destination: GroupDestination::Body,
                });
                stack.push(top);
                i += 1;
            }
            b'}' => {
                flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                if stack.len() > 1 {
                    stack.pop();
                }
                skip_chars = 0;
                pending_utf16_high = None;
                i += 1;
            }
            b'\r' | b'\n' => {
                // Unescaped CR/LF in RTF source is layout noise, not a paragraph break.
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= slice.len() {
                    break;
                }
                let next = slice[i];
                match next {
                    b'\\' | b'{' | b'}' => {
                        flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                        if skip_chars > 0 {
                            skip_chars -= 1;
                        } else {
                            push_char(&mut doc, current_dest(&stack), next as char);
                        }
                        i += 1;
                    }
                    b'\r' | b'\n' => {
                        // Escaped newline (`\<LF>` / `\<CRLF>`) acts like `\par`.
                        flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                        push_char(&mut doc, current_dest(&stack), '\n');
                        if next == b'\r' && slice.get(i + 1) == Some(&b'\n') {
                            i += 2;
                        } else {
                            i += 1;
                        }
                    }
                    b'~' => {
                        flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                        if skip_chars > 0 {
                            skip_chars -= 1;
                        } else {
                            push_char(&mut doc, current_dest(&stack), ' ');
                        }
                        i += 1;
                    }
                    b'_' => {
                        flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                        if skip_chars > 0 {
                            skip_chars -= 1;
                        } else {
                            push_char(&mut doc, current_dest(&stack), '-');
                        }
                        i += 1;
                    }
                    b'-' => {
                        // Optional hyphen — omit in plain text.
                        i += 1;
                    }
                    b'*' => {
                        // Ignorable destination marker `{\*\...}`.
                        if let Some(top) = stack.last_mut() {
                            top.destination = GroupDestination::Skip;
                        }
                        i += 1;
                    }
                    b'\'' => {
                        // Hex-escaped byte `\'hh`.
                        i += 1;
                        if i + 1 < slice.len() {
                            if let Some(byte_val) = parse_hex_byte(slice[i], slice[i + 1]) {
                                i += 2;
                                if skip_chars > 0 {
                                    skip_chars -= 1;
                                } else if codepage == RtfCodepage::Utf8 {
                                    pending_utf8_bytes.push(byte_val);
                                } else {
                                    let ch = decode_single_byte(byte_val, codepage);
                                    push_char(&mut doc, current_dest(&stack), ch);
                                }
                                continue;
                            }
                        }
                    }
                    c if c.is_ascii_alphabetic() => {
                        flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                        let word_start = i;
                        while i < slice.len() && slice[i].is_ascii_alphabetic() {
                            i += 1;
                        }
                        let word = std::str::from_utf8(&slice[word_start..i]).unwrap_or("");

                        // Optional signed numeric parameter.
                        let param_start = i;
                        if i < slice.len() && slice[i] == b'-' {
                            i += 1;
                        }
                        let digits_start = i;
                        while i < slice.len() && slice[i].is_ascii_digit() {
                            i += 1;
                        }
                        let param: Option<i32> = if i > digits_start {
                            std::str::from_utf8(&slice[param_start..i])
                                .ok()
                                .and_then(|s| s.parse::<i32>().ok())
                        } else {
                            i = param_start;
                            None
                        };

                        // RTF control words consume a single trailing space delimiter if present.
                        if i < slice.len() && slice[i] == b' ' {
                            i += 1;
                        }

                        handle_control_word(
                            word,
                            param,
                            &mut codepage,
                            &mut stack,
                            &mut doc,
                            &mut skip_chars,
                            &mut pending_utf16_high,
                        );
                    }
                    _ => {
                        // Other control symbol (e.g. `\:`, `\|`) — ignore cleanly.
                        i += 1;
                    }
                }
            }
            _ => {
                if skip_chars > 0 {
                    skip_chars -= 1;
                    i += 1;
                    continue;
                }
                if b < 0x80 {
                    flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));
                    push_char(&mut doc, current_dest(&stack), b as char);
                    i += 1;
                } else if codepage == RtfCodepage::Utf8 {
                    pending_utf8_bytes.push(b);
                    i += 1;
                } else {
                    // Some modern RTF generators embed literal UTF-8 bytes even with `\ansi`.
                    if let Some((utf8_ch, len)) = try_decode_utf8_char(&slice[i..]) {
                        push_char(&mut doc, current_dest(&stack), utf8_ch);
                        i += len;
                    } else {
                        push_char(&mut doc, current_dest(&stack), decode_single_byte(b, codepage));
                        i += 1;
                    }
                }
            }
        }
    }

    flush_utf8_buffer(&mut pending_utf8_bytes, &mut doc, current_dest(&stack));

    doc.text = normalize_extracted_text(&doc.text);
    doc.title = doc.title.trim().to_owned();
    doc.author = doc.author.trim().to_owned();
    doc.comments = doc.comments.trim().to_owned();
    doc.keywords = doc.keywords.trim().to_owned();

    Ok(doc)
}

fn handle_control_word(
    word: &str,
    param: Option<i32>,
    codepage: &mut RtfCodepage,
    stack: &mut [GroupState],
    doc: &mut RtfDocument,
    skip_chars: &mut usize,
    pending_utf16_high: &mut Option<u16>,
) {
    let dest = current_dest(stack);

    match word {
        "ansi" => *codepage = RtfCodepage::Windows1252,
        "mac" => *codepage = RtfCodepage::MacRoman,
        "ansicpg" => {
            if param == Some(65001) {
                *codepage = RtfCodepage::Utf8;
            } else if param == Some(10000) {
                *codepage = RtfCodepage::MacRoman;
            } else {
                *codepage = RtfCodepage::Windows1252;
            }
        }
        "uc" => {
            if let Some(n) = param {
                if let Some(top) = stack.last_mut() {
                    top.uc = n.max(0) as usize;
                }
            }
        }
        "info" => {
            if dest == GroupDestination::Body {
                if let Some(top) = stack.last_mut() {
                    top.destination = GroupDestination::InfoContainer;
                }
            }
        }
        "title" if dest == GroupDestination::InfoContainer => {
            if let Some(top) = stack.last_mut() {
                top.destination = GroupDestination::InfoTitle;
            }
        }
        "author" if dest == GroupDestination::InfoContainer => {
            if let Some(top) = stack.last_mut() {
                top.destination = GroupDestination::InfoAuthor;
            }
        }
        "doccomm" | "subject" if dest == GroupDestination::InfoContainer => {
            if let Some(top) = stack.last_mut() {
                top.destination = GroupDestination::InfoComments;
            }
        }
        "keywords" if dest == GroupDestination::InfoContainer => {
            if let Some(top) = stack.last_mut() {
                top.destination = GroupDestination::InfoKeywords;
            }
        }
        // Standard non-body RTF destination groups to ignore completely.
        "fonttbl" | "colortbl" | "stylesheet" | "pict" | "object" | "objdata" | "header"
        | "footer" | "headerl" | "headerr" | "headerf" | "footerl" | "footerr" | "footerf"
        | "footnote" | "listtable" | "listoverridetable" | "revtbl" | "rsidtbl" | "mmathPr"
        | "generator" | "xmlnstbl" | "themedata" | "colorschememapping" | "latentstyles"
        | "datastore" | "pntxtb" | "pntxta" | "bkmkstart" | "bkmkend" | "fldinst"
        | "expandedcolortbl" | "filetbl" | "operator" | "creatim" | "revtim" | "printim"
        | "company" => {
            if let Some(top) = stack.last_mut() {
                top.destination = GroupDestination::Skip;
            }
        }
        "par" | "line" => push_char(doc, dest, '\n'),
        "tab" => push_str(doc, dest, "    "),
        "emdash" => push_char(doc, dest, '—'),
        "endash" => push_char(doc, dest, '–'),
        "lquote" => push_char(doc, dest, '‘'),
        "rquote" => push_char(doc, dest, '’'),
        "ldblquote" => push_char(doc, dest, '“'),
        "rdblquote" => push_char(doc, dest, '”'),
        "bullet" => push_char(doc, dest, '•'),
        "u" => {
            if let Some(raw_val) = param {
                let code_unit = if raw_val < 0 {
                    (65536 + raw_val) as u16
                } else {
                    raw_val as u16
                };

                if (0xD800..=0xDBFF).contains(&code_unit) {
                    *pending_utf16_high = Some(code_unit);
                } else if (0xDC00..=0xDFFF).contains(&code_unit) {
                    if let Some(high) = pending_utf16_high.take() {
                        let combined = 0x10000
                            + (((high as u32 - 0xD800) << 10) | (code_unit as u32 - 0xDC00));
                        if let Some(ch) = char::from_u32(combined) {
                            push_char(doc, dest, ch);
                        }
                    }
                } else {
                    *pending_utf16_high = None;
                    if let Some(ch) = char::from_u32(code_unit as u32) {
                        push_char(doc, dest, ch);
                    }
                }

                *skip_chars = stack.last().map(|s| s.uc).unwrap_or(1);
            }
        }
        _ => {}
    }
}

fn current_dest(stack: &[GroupState]) -> GroupDestination {
    stack
        .last()
        .map(|s| s.destination)
        .unwrap_or(GroupDestination::Body)
}

fn push_char(doc: &mut RtfDocument, dest: GroupDestination, ch: char) {
    match dest {
        GroupDestination::Body => doc.text.push(ch),
        GroupDestination::InfoTitle => doc.title.push(ch),
        GroupDestination::InfoAuthor => doc.author.push(ch),
        GroupDestination::InfoComments => doc.comments.push(ch),
        GroupDestination::InfoKeywords => doc.keywords.push(ch),
        GroupDestination::Skip | GroupDestination::InfoContainer => {}
    }
}

fn push_str(doc: &mut RtfDocument, dest: GroupDestination, s: &str) {
    match dest {
        GroupDestination::Body => doc.text.push_str(s),
        GroupDestination::InfoTitle => doc.title.push_str(s),
        GroupDestination::InfoAuthor => doc.author.push_str(s),
        GroupDestination::InfoComments => doc.comments.push_str(s),
        GroupDestination::InfoKeywords => doc.keywords.push_str(s),
        GroupDestination::Skip | GroupDestination::InfoContainer => {}
    }
}

fn flush_utf8_buffer(buf: &mut Vec<u8>, doc: &mut RtfDocument, dest: GroupDestination) {
    if buf.is_empty() {
        return;
    }
    let decoded = String::from_utf8_lossy(buf);
    push_str(doc, dest, &decoded);
    buf.clear();
}

fn parse_hex_byte(hi: u8, lo: u8) -> Option<u8> {
    let h = hex_nibble(hi)?;
    let l = hex_nibble(lo)?;
    Some((h << 4) | l)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn try_decode_utf8_char(bytes: &[u8]) -> Option<(char, usize)> {
    let first = *bytes.first()?;
    let len = if first & 0xE0 == 0xC0 {
        2
    } else if first & 0xF0 == 0xE0 {
        3
    } else if first & 0xF8 == 0xF0 {
        4
    } else {
        return None;
    };
    if bytes.len() < len {
        return None;
    }
    let s = std::str::from_utf8(&bytes[..len]).ok()?;
    let ch = s.chars().next()?;
    Some((ch, len))
}

fn decode_single_byte(b: u8, codepage: RtfCodepage) -> char {
    if b < 0x80 {
        return b as char;
    }
    match codepage {
        RtfCodepage::MacRoman => MAC_ROMAN_HIGH[(b - 0x80) as usize],
        RtfCodepage::Windows1252 | RtfCodepage::Utf8 => {
            if (0x80..=0x9F).contains(&b) {
                CP1252_EXTRA[(b - 0x80) as usize]
            } else {
                b as char
            }
        }
    }
}

const CP1252_EXTRA: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// Complete Mac OS Roman high-byte table (`0x80..=0xFF`), common in macOS ProPresenter 5/6 RTF.
const MAC_ROMAN_HIGH: [char; 128] = [
    'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è',
    'ê', 'ë', 'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü',
    '†', '°', '¢', '£', '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø',
    '∞', '±', '≤', '≥', '¥', 'µ', '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø',
    '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«', '»', '…', ' ', 'À', 'Ã', 'Õ', 'Œ', 'œ',
    '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ', 'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ',
    '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í', 'Î', 'Ï', 'Ì', 'Ó', 'Ô',
    '\u{F8FF}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚', '¸', '˝', '˛', 'ˇ',
];

fn normalize_extracted_text(raw: &str) -> String {
    let mut lines: Vec<&str> = raw.lines().map(|l| l.trim_end()).collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn filename_stem(filename: &str) -> &str {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    name.rsplit_once('.')
        .filter(|(base, ext)| !base.is_empty() && ext.len() <= 8)
        .map(|(base, _)| base)
        .unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_plain_text_with_cp1252_macroman_unicode_and_ignores_tables() {
        let rtf_ansi = br#"{\rtf1\ansi\ansicpg1252\uc1
{\fonttbl{\f0 Arial;}}
{\colortbl;\red0\green0\blue0;}
{\*\generator Synthetic Editor;}
Gr\'fc\'dfe aus dem Tal\par
\u214?ffne das Tor\~und singe\endash hell!
}"#;
        let text = extract_plain_text(rtf_ansi).expect("decode ANSI RTF");
        assert_eq!(text, "Grüße aus dem Tal\nÖffne das Tor und singe–hell!");

        // MacRoman (typical of macOS ProPresenter 5/6 RTFData): 0x8A = ä, 0x9A = ö, 0x9F = ü, 0xA7 = ß
        let rtf_mac = br#"{\rtf1\mac\uc1
{\fonttbl{\f0 Helvetica;}}
Gr\'9f\'a7e f\'9fr die H\'9ahe und W\'8alder\par
}"#;
        let mac_text = extract_plain_text(rtf_mac).expect("decode MacRoman RTF");
        assert_eq!(mac_text, "Grüße für die Höhe und Wälder");
    }

    #[test]
    fn imports_standalone_rtf_song_with_info_metadata_sections_and_chords() {
        let rtf = br#"{\rtf1\ansi\ansicpg1252\uc1
{\fonttbl{\f0 Courier New;}}
{\info{\title Sonnenaufgang am Fluss}{\author Clara Muster}{\doccomm Sanft beginnen}{\keywords Morgen, Akustik}}
[Verse 1]\par
G          D/F#\par
Helles Licht am fr\'fchen Morgen\par
Em7        C\par
Weckt das Tal in stiller Ruh\par
\par
[Chorus]\par
C          G\par
Wir erheben unsre Stimme\par
}"#;

        let songs = import_bytes(rtf, "draft.rtf").expect("import standalone .rtf");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        let layer = &song.languages["de"];
        assert_eq!(layer.title, "Sonnenaufgang am Fluss");
        assert_eq!(layer.notes, "Sanft beginnen");
        assert_eq!(song.metadata.credits[0].name, "Clara Muster");
        assert_eq!(song.metadata.tags, vec!["Morgen", "Akustik"]);
        assert_eq!(layer.sections.len(), 2);
        assert_eq!(layer.sections[0].section_type, "verse");
        assert!(
            layer.sections[0]
                .chordpro
                .contains("[G]Helles Lich[D/F#]t am frühen Morgen"),
            "got: {}",
            layer.sections[0].chordpro
        );
        assert_eq!(layer.sections[1].section_type, "chorus");
    }

    #[test]
    fn rejects_non_rtf_input() {
        assert!(matches!(
            import_bytes(b"Plain text without rtf header", "note.txt"),
            Err(RtfError::NotRtf)
        ));
    }
}
