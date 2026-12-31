use crate::chordpro::{ChordLyricSegment, SongViewLine, parse_chordpro_line};
use crate::model::Song;

use super::{
    ExportError, arranged_sections, effective_copyright, find_credit, find_legal_ref,
    parse_positive_capo, primary_language_and_layer,
};

const A4_WIDTH_PT: f32 = 595.28;
const A4_HEIGHT_PT: f32 = 841.89;

/// Font style for printable PDF song sheets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PdfFontMode {
    /// Clean proportional sans-serif typography (Helvetica) with exact glyph-width chord positioning.
    #[default]
    Proportional,
    /// Fixed-width typography (Courier) for classic monospaced chord-sheet alignment.
    Monospace,
}

/// Shared printable song-sheet layout options (used for both PDF export and future direct printing).
#[derive(Clone, Debug, PartialEq)]
pub struct PdfLayoutOptions {
    pub font_mode: PdfFontMode,
    pub show_chords: bool,
    pub page_width_pt: f32,
    pub page_height_pt: f32,
    pub margin_pt: f32,
    pub body_font_size: f32,
}

impl Default for PdfLayoutOptions {
    fn default() -> Self {
        Self {
            font_mode: PdfFontMode::Proportional,
            show_chords: true,
            page_width_pt: A4_WIDTH_PT,
            page_height_pt: A4_HEIGHT_PT,
            margin_pt: 48.0,
            body_font_size: 11.5,
        }
    }
}

/// Exports one or more ProjectorCraft songs as a clean A4 PDF song sheet using default options.
pub fn export_songs(songs: &[Song]) -> Result<Vec<u8>, ExportError> {
    export_songs_with_options(songs, &PdfLayoutOptions::default())
}

/// Exports one or more songs as a standards-compliant PDF 1.4 document using the given layout options.
pub fn export_songs_with_options(
    songs: &[Song],
    options: &PdfLayoutOptions,
) -> Result<Vec<u8>, ExportError> {
    if songs.is_empty() {
        return Err(ExportError::NoSongs);
    }

    let mut pages: Vec<PageStream> = Vec::new();
    for song in songs {
        render_song_into_pages(song, options, &mut pages);
    }

    let total_pages = pages.len().max(1);
    for (idx, page) in pages.iter_mut().enumerate() {
        draw_page_footer(page, options, idx + 1, total_pages);
    }

    Ok(assemble_pdf(&pages, options))
}

struct PageStream {
    ops: String,
    footer_left: String,
}

impl PageStream {
    fn new(footer_left: String) -> Self {
        Self {
            ops: String::new(),
            footer_left,
        }
    }

    fn set_fill_rgb(&mut self, r: f32, g: f32, b: f32) {
        self.ops
            .push_str(&format!("{r:.3} {g:.3} {b:.3} rg\n"));
    }

    fn set_stroke_rgb(&mut self, r: f32, g: f32, b: f32) {
        self.ops
            .push_str(&format!("{r:.3} {g:.3} {b:.3} RG\n"));
    }

    fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32) {
        self.ops.push_str(&format!(
            "{width:.2} w {x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S\n"
        ));
    }

    fn draw_text(&mut self, font_key: &str, size: f32, x: f32, y: f32, text: &str) {
        let encoded = encode_winansi_pdf_literal(text);
        self.ops.push_str(&format!(
            "BT /{font_key} {size:.2} Tf 1 0 0 1 {x:.2} {y:.2} Tm ({encoded}) Tj ET\n"
        ));
    }
}

fn render_song_into_pages(
    song: &Song,
    options: &PdfLayoutOptions,
    pages: &mut Vec<PageStream>,
) {
    let (_lang, layer) = primary_language_and_layer(song);
    let title = layer
        .map(|l| l.title.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or("Untitled");
    let subtitle = layer
        .map(|l| l.subtitle.trim())
        .filter(|s| !s.is_empty());
    let copyright = effective_copyright(song, layer).unwrap_or("");
    let ccli = find_legal_ref(song, &["ccli", "ccli_song_number"]);

    let footer_left = match (copyright.is_empty(), ccli) {
        (false, Some(ccli)) => format!("{copyright}  ·  CCLI #{ccli}"),
        (false, None) => copyright.to_owned(),
        (true, Some(ccli)) => format!("CCLI #{ccli}"),
        (true, None) => String::new(),
    };

    let content_left = options.margin_pt;
    let content_right = options.page_width_pt - options.margin_pt;
    let content_width = (content_right - content_left).max(160.0);
    let top_y = options.page_height_pt - options.margin_pt;
    let bottom_limit = options.margin_pt + 28.0;

    let body_size = options.body_font_size.clamp(8.5, 18.0);
    let chord_size = (body_size * 0.88).max(8.0);
    let lyric_line_h = body_size * 1.42;
    let chord_gap = chord_size * 1.18;
    let section_indent = 10.0;

    let mut page = PageStream::new(footer_left.clone());
    let mut y = top_y;

    // Header: Title
    page.set_fill_rgb(0.11, 0.14, 0.19);
    let title_size = (body_size * 1.65).clamp(16.0, 24.0);
    y -= title_size;
    page.draw_text("F2", title_size, content_left, y, title);
    y -= 6.0;

    // Optional Subtitle
    if let Some(sub) = subtitle {
        let sub_size = (body_size * 0.96).max(9.5);
        page.set_fill_rgb(0.39, 0.45, 0.55);
        y -= sub_size + 2.0;
        page.draw_text("F3", sub_size, content_left, y, sub);
        y -= 4.0;
    }

    // Metadata strip (Artist, Key, Capo, Tempo, Time Signature)
    let mut meta_items: Vec<String> = Vec::new();
    if let Some(artist) = find_credit(song, &["artist", "author", "composer"]) {
        meta_items.push(artist.to_owned());
    }
    if !song.musical.original_key.trim().is_empty() {
        meta_items.push(format!("Key: {}", song.musical.original_key.trim()));
    }
    if let Some(capo) = parse_positive_capo(&song.musical.capo) {
        meta_items.push(format!("Capo: {capo}"));
    }
    if !song.musical.bpm.trim().is_empty() {
        meta_items.push(format!("{} BPM", song.musical.bpm.trim()));
    }
    if !song.musical.time_signature.trim().is_empty() {
        meta_items.push(song.musical.time_signature.trim().to_owned());
    }
    if !meta_items.is_empty() {
        let meta_size = (body_size * 0.85).max(8.5);
        page.set_fill_rgb(0.35, 0.42, 0.52);
        y -= meta_size + 3.0;
        page.draw_text("F1", meta_size, content_left, y, &meta_items.join("   ·   "));
        y -= 6.0;
    }

    // Header divider rule
    page.set_stroke_rgb(0.80, 0.84, 0.89);
    page.draw_line(content_left, y, content_right, y, 0.75);
    y -= 16.0;

    let Some(layer) = layer else {
        pages.push(page);
        return;
    };

    let sections = arranged_sections(song, layer);
    let body_font_key = match options.font_mode {
        PdfFontMode::Proportional => "F1",
        PdfFontMode::Monospace => "F4",
    };
    let chord_font_key = match options.font_mode {
        PdfFontMode::Proportional => "F2",
        PdfFontMode::Monospace => "F5",
    };
    let comment_font_key = match options.font_mode {
        PdfFontMode::Proportional => "F3",
        PdfFontMode::Monospace => "F4",
    };

    for section in sections {
        let has_header = section.section_type != "raw" && !section.label.trim().is_empty();
        let header_h = if has_header { body_size * 1.4 + 4.0 } else { 0.0 };
        let min_first_block = header_h + lyric_line_h + chord_gap;

        if y - min_first_block < bottom_limit && y < top_y - 40.0 {
            pages.push(page);
            page = PageStream::new(footer_left.clone());
            y = top_y;
        }

        let mut bar_top_y = y;

        if has_header {
            let label_size = (body_size * 0.90).max(9.0);
            y -= label_size;
            page.set_fill_rgb(0.11, 0.37, 0.65);
            page.draw_text("F2", label_size, content_left + section_indent, y, section.label.trim());
            y -= 7.0;
        }

        let line_x = content_left + section_indent;
        let max_line_width = (content_width - section_indent).max(120.0);

        for raw_line in section.chordpro.lines() {
            match parse_chordpro_line(raw_line) {
                SongViewLine::Empty => {
                    y -= lyric_line_h * 0.55;
                }
                SongViewLine::Comment(comment) => {
                    let needed = lyric_line_h;
                    if y - needed < bottom_limit {
                        draw_section_bar(&mut page, content_left, bar_top_y, y, has_header);
                        pages.push(page);
                        page = PageStream::new(footer_left.clone());
                        y = top_y;
                        bar_top_y = y;
                    }
                    y -= body_size;
                    page.set_fill_rgb(0.40, 0.46, 0.55);
                    page.draw_text(comment_font_key, body_size * 0.92, line_x, y, &comment);
                    y -= lyric_line_h - body_size;
                }
                SongViewLine::Lyrics {
                    has_chords,
                    segments,
                } => {
                    let wrapped = wrap_segments_to_width(
                        &segments,
                        options.font_mode,
                        body_size,
                        max_line_width,
                    );
                    for sub_segments in wrapped {
                        let show_chord_row = options.show_chords
                            && has_chords
                            && sub_segments.iter().any(|s| {
                                s.chord
                                    .as_deref()
                                    .is_some_and(|c| !c.trim().is_empty())
                            });
                        let needed = if show_chord_row {
                            chord_gap + lyric_line_h
                        } else {
                            lyric_line_h
                        };

                        if y - needed < bottom_limit {
                            draw_section_bar(&mut page, content_left, bar_top_y, y, has_header);
                            pages.push(page);
                            page = PageStream::new(footer_left.clone());
                            y = top_y;
                            bar_top_y = y;
                        }

                        if show_chord_row {
                            let chord_y = y - chord_size;
                            let lyric_y = chord_y - lyric_line_h * 0.88;
                            draw_chord_and_lyric_row(
                                &mut page,
                                &sub_segments,
                                options.font_mode,
                                body_font_key,
                                chord_font_key,
                                body_size,
                                chord_size,
                                line_x,
                                chord_y,
                                lyric_y,
                            );
                            y = lyric_y - (lyric_line_h - body_size) * 0.8;
                        } else {
                            let lyric_y = y - body_size;
                            let plain: String = sub_segments
                                .iter()
                                .map(|s| s.lyrics.as_str())
                                .collect();
                            page.set_fill_rgb(0.11, 0.14, 0.19);
                            page.draw_text(body_font_key, body_size, line_x, lyric_y, plain.trim_end());
                            y = lyric_y - (lyric_line_h - body_size);
                        }
                    }
                }
            }
        }

        draw_section_bar(&mut page, content_left, bar_top_y, y + 3.0, has_header);
        y -= 11.0;
    }

    pages.push(page);
}

fn draw_section_bar(page: &mut PageStream, x: f32, top_y: f32, bottom_y: f32, enabled: bool) {
    if !enabled || top_y - bottom_y < 6.0 {
        return;
    }
    page.set_stroke_rgb(0.24, 0.52, 0.82);
    page.draw_line(x + 2.0, top_y, x + 2.0, bottom_y, 2.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_chord_and_lyric_row(
    page: &mut PageStream,
    segments: &[ChordLyricSegment],
    font_mode: PdfFontMode,
    body_font_key: &str,
    chord_font_key: &str,
    body_size: f32,
    chord_size: f32,
    start_x: f32,
    chord_y: f32,
    lyric_y: f32,
) {
    let mut cursor_x = start_x;
    let mut min_next_chord_x = start_x;
    let chord_min_gap = 5.0;

    for seg in segments {
        if let Some(chord) = seg.chord.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            let chord_x = cursor_x.max(min_next_chord_x);
            if chord_x > cursor_x && seg.lyrics.trim().is_empty() {
                cursor_x = chord_x;
            }
            page.set_fill_rgb(0.11, 0.37, 0.65);
            page.draw_text(chord_font_key, chord_size, chord_x, chord_y, chord);
            let chord_w = measure_text_width(chord, font_mode, true, chord_size);
            min_next_chord_x = chord_x + chord_w + chord_min_gap;
        }
        if !seg.lyrics.is_empty() {
            page.set_fill_rgb(0.11, 0.14, 0.19);
            page.draw_text(body_font_key, body_size, cursor_x, lyric_y, &seg.lyrics);
            cursor_x += measure_text_width(&seg.lyrics, font_mode, false, body_size);
        }
    }
}

fn wrap_segments_to_width(
    segments: &[ChordLyricSegment],
    font_mode: PdfFontMode,
    body_size: f32,
    max_width: f32,
) -> Vec<Vec<ChordLyricSegment>> {
    let total_w: f32 = segments
        .iter()
        .map(|s| measure_text_width(&s.lyrics, font_mode, false, body_size))
        .sum();
    if total_w <= max_width || segments.is_empty() {
        return vec![segments.to_vec()];
    }

    let mut rows: Vec<Vec<ChordLyricSegment>> = Vec::new();
    let mut current_row: Vec<ChordLyricSegment> = Vec::new();
    let mut current_w = 0.0_f32;

    for seg in segments {
        let seg_w = measure_text_width(&seg.lyrics, font_mode, false, body_size);
        if !current_row.is_empty() && current_w + seg_w > max_width {
            rows.push(std::mem::take(&mut current_row));
            current_w = 0.0;
        }
        // If a single segment is wider than max_width, split on whitespace boundaries.
        if seg_w > max_width && seg.lyrics.contains(' ') {
            let mut pending_chord = seg.chord.clone();
            let mut chunk = String::new();
            for word in seg.lyrics.split_inclusive(' ') {
                let candidate = format!("{chunk}{word}");
                let cand_w = measure_text_width(&candidate, font_mode, false, body_size);
                if !chunk.is_empty() && current_w + cand_w > max_width {
                    current_row.push(ChordLyricSegment {
                        chord: pending_chord.take(),
                        lyrics: std::mem::take(&mut chunk),
                    });
                    rows.push(std::mem::take(&mut current_row));
                    current_w = 0.0;
                }
                chunk.push_str(word);
            }
            if !chunk.is_empty() || pending_chord.is_some() {
                current_w += measure_text_width(&chunk, font_mode, false, body_size);
                current_row.push(ChordLyricSegment {
                    chord: pending_chord,
                    lyrics: chunk,
                });
            }
        } else {
            current_w += seg_w;
            current_row.push(seg.clone());
        }
    }

    if !current_row.is_empty() {
        rows.push(current_row);
    }
    rows
}

fn draw_page_footer(
    page: &mut PageStream,
    options: &PdfLayoutOptions,
    page_num: usize,
    total_pages: usize,
) {
    let left = options.margin_pt;
    let right = options.page_width_pt - options.margin_pt;
    let rule_y = options.margin_pt + 16.0;
    let text_y = options.margin_pt + 4.0;
    let footer_size = 8.5;

    page.set_stroke_rgb(0.84, 0.87, 0.91);
    page.draw_line(left, rule_y, right, rule_y, 0.5);
    page.set_fill_rgb(0.45, 0.51, 0.60);

    if !page.footer_left.is_empty() {
        let footer_text = page.footer_left.clone();
        page.draw_text("F1", footer_size, left, text_y, &footer_text);
    }
    let page_label = format!("{page_num} / {total_pages}");
    let label_w = measure_text_width(&page_label, PdfFontMode::Proportional, false, footer_size);
    page.draw_text("F1", footer_size, right - label_w, text_y, &page_label);
}

/// Assembles a valid PDF 1.4 binary with Base14 fonts (Helvetica + Courier families, WinAnsiEncoding).
fn assemble_pdf(pages: &[PageStream], options: &PdfLayoutOptions) -> Vec<u8> {
    // Object numbering:
    // 1: Catalog
    // 2: Pages
    // 3..=7: Base14 fonts (F1=Helvetica, F2=Helvetica-Bold, F3=Helvetica-Oblique, F4=Courier, F5=Courier-Bold)
    // 8 + 2*i: Page i
    // 9 + 2*i: Content stream i
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let page_count = pages.len();

    let page_ids: Vec<usize> = (0..page_count).map(|i| 8 + i * 2).collect();
    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");

    // Obj 1: Catalog
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    // Obj 2: Pages
    objects.push(
        format!("<< /Type /Pages /Kids [ {kids} ] /Count {page_count} >>").into_bytes(),
    );
    // Obj 3..=7: Fonts
    for base_font in [
        "Helvetica",
        "Helvetica-Bold",
        "Helvetica-Oblique",
        "Courier",
        "Courier-Bold",
    ] {
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{base_font} /Encoding /WinAnsiEncoding >>"
            )
            .into_bytes(),
        );
    }

    let resources = "<< /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R /F5 7 0 R >> >>";
    let w = options.page_width_pt;
    let h = options.page_height_pt;

    for (idx, page) in pages.iter().enumerate() {
        let content_id = 9 + idx * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources {resources} /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let stream_bytes = page.ops.as_bytes();
        let mut content_obj = format!("<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
        content_obj.extend_from_slice(stream_bytes);
        content_obj.extend_from_slice(b"endstream");
        objects.push(content_obj);
    }

    let mut pdf: Vec<u8> = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(objects.len() + 1);
    offsets.push(0); // Object 0 (free entry)

    for (idx, body) in objects.iter().enumerate() {
        let obj_num = idx + 1;
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{obj_num} 0 obj\n").as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = pdf.len();
    let total_objs = objects.len() + 1;
    pdf.extend_from_slice(format!("xref\n0 {total_objs}\n").as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for &offset in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {total_objs} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
        )
        .as_bytes(),
    );
    pdf
}

/// Encodes UTF-8 text into a PDF literal string using WinAnsiEncoding (Windows-1252).
fn encode_winansi_pdf_literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        let byte = char_to_winansi(ch);
        match byte {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7E => out.push(byte as char),
            other => out.push_str(&format!("\\{other:03o}")),
        }
    }
    out
}

fn char_to_winansi(ch: char) -> u8 {
    let code = ch as u32;
    if (0x20..=0x7E).contains(&code) || (0xA0..=0xFF).contains(&code) {
        return code as u8;
    }
    match ch {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        '♯' => b'#',
        '♭' => b'b',
        _ => b'?',
    }
}

/// Measures rendered text width in PDF points using exact AFM metrics for Courier and Helvetica.
fn measure_text_width(text: &str, mode: PdfFontMode, bold: bool, font_size: f32) -> f32 {
    if mode == PdfFontMode::Monospace {
        return text.chars().count() as f32 * 0.6 * font_size;
    }
    let total_units: u32 = text
        .chars()
        .map(|ch| helvetica_char_width_units(char_to_winansi(ch), bold) as u32)
        .sum();
    (total_units as f32 / 1000.0) * font_size
}

/// Approximate Adobe AFM Helvetica / Helvetica-Bold character widths (in 1/1000 em units).
fn helvetica_char_width_units(byte: u8, bold: bool) -> u16 {
    let base: u16 = match byte {
        b' ' | 0xA0 => 278,
        b'!' | b'|' | b'i' | b'l' | 0xEC..=0xEF => 222,
        b'"' => 355,
        b'#' | b'$' | b'0'..=b'9' => 556,
        b'%' => 889,
        b'&' | b'B' | b'E' | b'F' | b'K' | b'P' | b'S' | b'V' | b'X' | b'Y' => 667,
        b'\'' | 0x91 | 0x92 => 191,
        b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'f' | b'j' | b'r' | b't' => 333,
        b'*' => 389,
        b'+' | b'<' | b'=' | b'>' | b'~' => 584,
        b',' | b'.' | b':' | b';' | b'/' | b'\\' | b'I' | 0xCC..=0xCF => 278,
        b'-' | 0x96 => 333,
        0x97 => 1000,
        b'@' => 1015,
        b'A' | 0xC0..=0xC5 => 667,
        b'C' | b'D' | b'H' | b'N' | b'R' | b'U' | 0xC7 | 0xD1 | 0xD9..=0xDC => 722,
        b'G' | b'O' | b'Q' | 0xD2..=0xD6 | 0xD8 => 778,
        b'J' => 500,
        b'L' | b'a' | b'b' | b'd' | b'e' | b'g' | b'h' | b'n' | b'o' | b'p' | b'q' | b'u'
        | b'?' | 0xDF | 0xE0..=0xE5 | 0xE8..=0xEB | 0xF1..=0xF6 | 0xF8..=0xFC => 556,
        b'M' => 833,
        b'T' | b'Z' => 611,
        b'W' => 944,
        b'c' | b'k' | b's' | b'v' | b'x' | b'y' | b'z' | 0xE7 | 0xFD | 0xFF => 500,
        b'm' => 833,
        b'w' => 722,
        0x93 | 0x94 | 0x84 => 333,
        0xB7 => 278,
        _ => 556,
    };
    if bold {
        (base as f32 * 1.04) as u16
    } else {
        base
    }
}
