//! Pure-Rust **Guitar Pro (`.gp`, `.gpx`, `.gp5`)** song & lyrics importer.
//!
//! Supports all three major Guitar Pro file generations with zero additional dependencies:
//! - **Guitar Pro 7 / 8 (`.gp`)**: Standard ZIP archive containing `Content/score.gpif` XML.
//! - **Guitar Pro 6 (`.gpx`)**: Proprietary `BCFZ` (bit-packed LZ77) / `BCFS` (4 KiB sector
//!   virtual filesystem) container holding `score.gpif` XML. Explicitly detects and rejects
//!   GPS Exchange Format (`.gpx` XML `<gpx>`) files to avoid extension confusion.
//! - **Guitar Pro 5 (`.gp5`, v5.00 & v5.10)**: Binary format (`FICHIER GUITAR PRO v5.xx`)
//!   parsing score metadata (`title`, `subtitle`, `artist`, `album`, `words`, `music`,
//!   `copyright`, `instructions`, `notices`), all 5 lyric lines, plus best-effort tempo and
//!   key signature.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use uuid::Uuid;
use zip::ZipArchive;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    sanitize_slug,
};

/// Sector size of Guitar Pro 6's internal `BCFS` virtual filesystem.
const BCFS_SECTOR_SIZE: usize = 0x1000;
/// Maximum decompressed `BCFS` size safeguard (32 MiB) against malformed/corrupt inputs.
const MAX_BCFZ_OUTPUT_BYTES: usize = 32 * 1024 * 1024;

/// Errors produced when importing a Guitar Pro (`.gp`, `.gpx`, `.gp5`) file.
#[derive(Debug)]
pub enum GuitarProError {
    GpsExchangeFile,
    NotGuitarPro,
    NoLyricsFound,
    CorruptContainer(String),
    InvalidXml(String),
}

impl fmt::Display for GuitarProError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GpsExchangeFile => write!(
                f,
                "Input is a GPS Exchange (.gpx) track file, not a Guitar Pro 6 (.gpx) score"
            ),
            Self::NotGuitarPro => {
                write!(f, "Input is not a valid Guitar Pro (.gp, .gpx, .gp5) file")
            }
            Self::NoLyricsFound => {
                write!(f, "Guitar Pro score does not contain any lyric lines")
            }
            Self::CorruptContainer(msg) => {
                write!(f, "Failed to unpack Guitar Pro container: {msg}")
            }
            Self::InvalidXml(msg) => write!(f, "Invalid Guitar Pro GPIF XML: {msg}"),
        }
    }
}

impl std::error::Error for GuitarProError {}

/// Imports a Guitar Pro file (`.gp`, `.gpx`, `.gp5`) from raw bytes into a ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, GuitarProError> {
    if bytes.len() < 4 {
        return Err(GuitarProError::NotGuitarPro);
    }

    // 1. Explicitly reject GPS Exchange Format (`.gpx` XML `<gpx ...>`) so users get a clear error.
    if looks_like_gps_gpx(bytes) {
        return Err(GuitarProError::GpsExchangeFile);
    }

    // 2. Guitar Pro 7 / 8 (`.gp`): ZIP archive containing `Content/score.gpif`.
    if bytes.starts_with(b"PK\x03\x04") {
        let gpif_bytes = extract_gpif_from_zip(bytes)?;
        let song = parse_gpif_xml(&gpif_bytes, filename)?;
        return Ok(vec![song]);
    }

    // 3. Guitar Pro 6 (`.gpx`): `BCFZ` (compressed) or `BCFS` (uncompressed) virtual filesystem.
    if bytes.starts_with(b"BCFZ") || bytes.starts_with(b"BCFS") {
        let gpif_bytes = extract_gpif_from_gpx_container(bytes)?;
        let song = parse_gpif_xml(&gpif_bytes, filename)?;
        return Ok(vec![song]);
    }

    // 4. Guitar Pro 5 (`.gp5`): 1-byte length + `"FICHIER GUITAR PRO v5."` header.
    if is_gp5_header(bytes) {
        let song = parse_gp5_binary(bytes, filename)?;
        return Ok(vec![song]);
    }

    // 5. Raw `score.gpif` XML (helpful if extracted directly).
    if looks_like_raw_gpif_xml(bytes) {
        let song = parse_gpif_xml(bytes, filename)?;
        return Ok(vec![song]);
    }

    Err(GuitarProError::NotGuitarPro)
}

fn looks_like_gps_gpx(bytes: &[u8]) -> bool {
    let head = bytes.get(..bytes.len().min(512)).unwrap_or(bytes);
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    let Ok(s) = std::str::from_utf8(head) else {
        return false;
    };
    let lower = s.trim_start().to_ascii_lowercase();
    if !lower.starts_with('<') {
        return false;
    }
    lower.contains("<gpx")
        && (lower.contains("topografix.com/gpx")
            || lower.contains("<trk")
            || lower.contains("<wpt")
            || lower.contains("<rte")
            || lower.starts_with("<gpx")
            || lower.contains("\n<gpx"))
}

fn looks_like_raw_gpif_xml(bytes: &[u8]) -> bool {
    let head = bytes.get(..bytes.len().min(512)).unwrap_or(bytes);
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    let Ok(s) = std::str::from_utf8(head) else {
        return false;
    };
    let trimmed = s.trim_start();
    trimmed.starts_with('<') && (trimmed.contains("<GPIF") || trimmed.contains("<gpif"))
}

// ============================================================================
// Guitar Pro 7 / 8 (.gp) ZIP extraction
// ============================================================================

fn extract_gpif_from_zip(bytes: &[u8]) -> Result<Vec<u8>, GuitarProError> {
    let cursor = Cursor::new(bytes);
    let mut archive =
        ZipArchive::new(cursor).map_err(|e| GuitarProError::CorruptContainer(e.to_string()))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| GuitarProError::CorruptContainer(e.to_string()))?;
        let name = entry.name().replace('\\', "/").to_ascii_lowercase();
        if name == "content/score.gpif" || name == "score.gpif" || name.ends_with("/score.gpif") {
            let mut out = Vec::new();
            entry
                .read_to_end(&mut out)
                .map_err(|e| GuitarProError::CorruptContainer(e.to_string()))?;
            return Ok(out);
        }
    }

    Err(GuitarProError::NotGuitarPro)
}

// ============================================================================
// Guitar Pro 6 (.gpx) BCFZ / BCFS container unpacking
// ============================================================================

fn extract_gpif_from_gpx_container(bytes: &[u8]) -> Result<Vec<u8>, GuitarProError> {
    let bcfs = if bytes.starts_with(b"BCFZ") {
        decompress_bcfz(bytes)?
    } else if bytes.starts_with(b"BCFS") {
        bytes.to_vec()
    } else {
        return Err(GuitarProError::NotGuitarPro);
    };

    if !bcfs.starts_with(b"BCFS") {
        return Err(GuitarProError::CorruptContainer(
            "Decompressed GPX stream does not begin with BCFS header".to_owned(),
        ));
    }

    extract_file_from_bcfs(&bcfs[4..], "score.gpif")
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8, // 0..8, MSB first (bit 7 down to bit 0)
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    fn read_bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.byte_pos)?;
        let bit = ((byte >> (7 - self.bit_pos)) & 1) as u32;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        Some(bit)
    }

    fn read_bits(&mut self, count: u32) -> Option<u32> {
        let mut val = 0u32;
        for _ in 0..count {
            val = (val << 1) | self.read_bit()?;
        }
        Some(val)
    }

    fn read_bits_reversed(&mut self, count: u32) -> Option<u32> {
        let mut val = 0u32;
        for i in 0..count {
            val |= self.read_bit()? << i;
        }
        Some(val)
    }
}

/// Decompresses a Guitar Pro 6 `BCFZ` bit-packed LZ77 stream into its inner `BCFS` buffer.
fn decompress_bcfz(bytes: &[u8]) -> Result<Vec<u8>, GuitarProError> {
    if bytes.len() < 8 || !bytes.starts_with(b"BCFZ") {
        return Err(GuitarProError::CorruptContainer(
            "Truncated BCFZ header".to_owned(),
        ));
    }

    let expected_len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if expected_len > MAX_BCFZ_OUTPUT_BYTES {
        return Err(GuitarProError::CorruptContainer(format!(
            "BCFZ uncompressed size {expected_len} exceeds safety limit"
        )));
    }

    let mut out = Vec::with_capacity(expected_len.min(1024 * 1024));
    let mut reader = BitReader::new(&bytes[8..]);

    while out.len() < expected_len {
        let Some(flag) = reader.read_bit() else {
            break;
        };
        if flag == 0 {
            // Uncompressed chunk: 2-bit reversed length followed by raw bytes.
            let Some(chunk_len) = reader.read_bits_reversed(2) else {
                break;
            };
            for _ in 0..chunk_len {
                let Some(byte) = reader.read_bits(8) else {
                    break;
                };
                out.push(byte as u8);
                if out.len() >= expected_len {
                    break;
                }
            }
        } else {
            // Compressed back-reference chunk: 4-bit word_size, then offset & length (reversed).
            let Some(word_size) = reader.read_bits(4) else {
                break;
            };
            let Some(offset) = reader.read_bits_reversed(word_size) else {
                break;
            };
            let Some(length) = reader.read_bits_reversed(word_size) else {
                break;
            };
            let offset = offset as usize;
            let length = length as usize;
            if offset == 0 || offset > out.len() {
                return Err(GuitarProError::CorruptContainer(format!(
                    "Invalid BCFZ back-reference offset {offset} at output position {}",
                    out.len()
                )));
            }
            let src_start = out.len() - offset;
            for step in 0..length {
                let b = out[src_start + step];
                out.push(b);
                if out.len() >= expected_len {
                    break;
                }
            }
        }
    }

    Ok(out)
}

/// Extracts a named file (e.g. `"score.gpif"`) from the sector-based `BCFS` virtual filesystem.
fn extract_file_from_bcfs(data: &[u8], target_name: &str) -> Result<Vec<u8>, GuitarProError> {
    let target_lower = target_name.to_ascii_lowercase();
    let mut sector_offset = 0usize;

    while sector_offset + BCFS_SECTOR_SIZE <= data.len() {
        let sector = &data[sector_offset..sector_offset + BCFS_SECTOR_SIZE];
        let entry_type = u32::from_le_bytes([sector[0], sector[1], sector[2], sector[3]]);

        if entry_type == 2 {
            // File entry: name at 0x04..0x83 (NUL-terminated), size at 0x8C..0x90,
            // sector indices starting at 0x94.
            let name_slice = &sector[0x04..0x83];
            let name_len = name_slice
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(name_slice.len());
            let name = String::from_utf8_lossy(&name_slice[..name_len])
                .replace('\\', "/")
                .to_ascii_lowercase();

            if name == target_lower || name.ends_with(&format!("/{target_lower}")) {
                let file_size =
                    u32::from_le_bytes([sector[0x8C], sector[0x8D], sector[0x8E], sector[0x8F]])
                        as usize;
                let mut file_bytes = Vec::with_capacity(file_size.min(MAX_BCFZ_OUTPUT_BYTES));

                let mut idx_pos = 0x94usize;
                while idx_pos + 4 <= BCFS_SECTOR_SIZE && file_bytes.len() < file_size {
                    let sec_idx = u32::from_le_bytes([
                        sector[idx_pos],
                        sector[idx_pos + 1],
                        sector[idx_pos + 2],
                        sector[idx_pos + 3],
                    ]) as usize;
                    idx_pos += 4;
                    if sec_idx == 0 {
                        break;
                    }
                    let start = sec_idx.saturating_mul(BCFS_SECTOR_SIZE);
                    if start >= data.len() {
                        break;
                    }
                    let end = (start + BCFS_SECTOR_SIZE).min(data.len());
                    file_bytes.extend_from_slice(&data[start..end]);
                }

                file_bytes.truncate(file_size);
                return Ok(file_bytes);
            }
        }

        sector_offset += BCFS_SECTOR_SIZE;
    }

    Err(GuitarProError::CorruptContainer(format!(
        "File '{target_name}' not found inside BCFS container"
    )))
}

// ============================================================================
// Guitar Pro 6 / 7 / 8 `score.gpif` XML parser
// ============================================================================

fn parse_gpif_xml(xml_bytes: &[u8], filename: &str) -> Result<Song, GuitarProError> {
    let xml = decode_utf8_or_cp1252(xml_bytes);
    let doc = Document::parse(&xml).map_err(|e| GuitarProError::InvalidXml(e.to_string()))?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("GPIF") {
        return Err(GuitarProError::NotGuitarPro);
    }

    let mut title = String::new();
    let mut subtitle = String::new();
    let mut notes_parts: Vec<String> = Vec::new();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();

    // 1. `<Score>` metadata
    if let Some(score_node) = child_by_name_ci(root, "Score") {
        if let Some(v) = child_text_trimmed(score_node, "Title") {
            title = v;
        }
        if let Some(v) = child_text_trimmed(score_node, "SubTitle") {
            subtitle = v;
        }
        if let Some(v) = child_text_trimmed(score_node, "Artist") {
            push_credit(&mut metadata.credits, "artist", &v);
        }
        if let Some(v) = child_text_trimmed(score_node, "Album") {
            metadata.album = v;
        }
        if let Some(v) = child_text_trimmed(score_node, "Words") {
            push_credit(&mut metadata.credits, "lyricist", &v);
        }
        if let Some(v) = child_text_trimmed(score_node, "Music")
            .or_else(|| child_text_trimmed(score_node, "Composer"))
        {
            push_credit(&mut metadata.credits, "composer", &v);
        }
        if let Some(v) = child_text_trimmed(score_node, "WordsAndMusic") {
            push_credit(&mut metadata.credits, "composer", &v);
            push_credit(&mut metadata.credits, "lyricist", &v);
        }
        if let Some(v) = child_text_trimmed(score_node, "Copyright") {
            metadata.copyright = strip_leading_copyright_symbol(&v);
        }
        if let Some(v) = child_text_trimmed(score_node, "Instructions") {
            notes_parts.push(v);
        }
        if let Some(v) = child_text_trimmed(score_node, "Notices") {
            notes_parts.push(v);
        }
    }

    // 2. `<MasterTrack><Automations>` -> initial Tempo BPM
    if let Some(mt) = child_by_name_ci(root, "MasterTrack") {
        if let Some(autos) = child_by_name_ci(mt, "Automations") {
            for auto in autos
                .children()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Automation"))
            {
                let is_tempo = child_text_trimmed(auto, "Type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("Tempo"));
                if is_tempo {
                    if let Some(val) = child_text_trimmed(auto, "Value") {
                        if let Some(first_num) = val.split_whitespace().next() {
                            if let Ok(bpm_f) = first_num.parse::<f64>() {
                                let bpm = bpm_f.round() as u32;
                                if (20..=300).contains(&bpm) {
                                    musical.bpm = bpm.to_string();
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. `<MasterBars><MasterBar>` -> Key, TimeSignature, Section markers, and Bar IDs per measure
    let mut section_markers: BTreeMap<usize, String> = BTreeMap::new();
    let mut master_bar_ids: Vec<Vec<String>> = Vec::new();
    if let Some(mbs) = child_by_name_ci(root, "MasterBars") {
        for (bar_idx, mb) in mbs
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("MasterBar"))
            .enumerate()
        {
            if musical.time_signature.is_empty() {
                if let Some(t) = child_text_trimmed(mb, "Time")
                    .or_else(|| mb.attribute("Time").map(str::to_owned))
                {
                    if t.contains('/') {
                        musical.time_signature = t;
                    }
                }
            }
            if musical.original_key.is_empty() {
                if let Some(key_node) = child_by_name_ci(mb, "Key") {
                    if let Some(acc) = child_text_trimmed(key_node, "AccidentalCount")
                        .and_then(|s| s.parse::<i8>().ok())
                    {
                        let minor = child_text_trimmed(key_node, "Mode")
                            .is_some_and(|m| m.eq_ignore_ascii_case("Minor"));
                        if let Some(name) = fifths_to_key_name(acc, minor) {
                            musical.original_key = name.to_owned();
                        }
                    }
                }
            }
            if let Some(sec_node) = child_by_name_ci(mb, "Section") {
                let text = child_text_trimmed(sec_node, "Text")
                    .or_else(|| sec_node.attribute("Text").map(str::to_owned))
                    .or_else(|| child_text_trimmed(sec_node, "Letter"))
                    .or_else(|| sec_node.attribute("Letter").map(str::to_owned));
                if let Some(lbl) = text.filter(|s| !s.trim().is_empty()) {
                    section_markers.insert(bar_idx, lbl);
                }
            }
            let bar_ids: Vec<String> = child_text_trimmed(mb, "Bars")
                .map(|s| s.split_whitespace().map(str::to_owned).collect())
                .unwrap_or_default();
            master_bar_ids.push(bar_ids);
        }
    }

    // 4. Collect Chord Diagrams (`DiagramCollection`) & Lyrics from `<Tracks>`
    let mut chord_names_by_id: HashMap<String, String> = HashMap::new();
    let mut best_lyric_lines: Vec<(usize, String)> = Vec::new();

    if let Some(tracks_node) = child_by_name_ci(root, "Tracks") {
        for track in tracks_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Track"))
        {
            // Collect chord diagram definitions (`Item id="..." name="..."`)
            for desc in track.descendants().filter(Node::is_element) {
                if desc.tag_name().name().eq_ignore_ascii_case("Property")
                    && desc
                        .attribute("name")
                        .is_some_and(|n| n.eq_ignore_ascii_case("DiagramCollection"))
                {
                    for item in desc
                        .descendants()
                        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Item"))
                    {
                        if let (Some(id), Some(name)) =
                            (item.attribute("id"), item.attribute("name"))
                        {
                            let cleaned = name.trim();
                            if !cleaned.is_empty() {
                                chord_names_by_id.insert(id.to_owned(), cleaned.to_owned());
                            }
                        }
                    }
                }
            }

            // Collect `<Lyrics><Line><Text> + <Offset>`
            if let Some(lyrics_node) = child_by_name_ci(track, "Lyrics") {
                let mut track_lines: Vec<(usize, String)> = Vec::new();
                for line_node in lyrics_node
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Line"))
                {
                    let text = child_text_trimmed(line_node, "Text").unwrap_or_default();
                    let offset = child_text_trimmed(line_node, "Offset")
                        .or_else(|| child_text_trimmed(line_node, "StartMeasure"))
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0);
                    if !text.trim().is_empty() {
                        track_lines.push((offset, text));
                    }
                }
                let total_chars: usize = track_lines.iter().map(|(_, t)| t.len()).sum();
                let best_chars: usize = best_lyric_lines.iter().map(|(_, t)| t.len()).sum();
                if total_chars > best_chars {
                    best_lyric_lines = track_lines;
                }
            }
        }
    }

    // Fallback: check top-level `<Lyrics>` (some simplified GPIF variants place `<Lyrics>` directly under `<GPIF>`)
    if best_lyric_lines.is_empty() {
        if let Some(lyrics_node) = child_by_name_ci(root, "Lyrics") {
            for line_node in lyrics_node
                .children()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Line"))
            {
                let text = child_text_trimmed(line_node, "Text").unwrap_or_default();
                let offset = child_text_trimmed(line_node, "Offset")
                    .or_else(|| child_text_trimmed(line_node, "StartMeasure"))
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                if !text.trim().is_empty() {
                    best_lyric_lines.push((offset, text));
                }
            }
        }
    }

    if best_lyric_lines.is_empty() {
        return Err(GuitarProError::NoLyricsFound);
    }

    // 5. Collect Chords per MasterBar (optional enrichment when `<Beat><Chord>` is present)
    let chords_by_bar = collect_gpif_chords_by_bar(root, &master_bar_ids, &chord_names_by_id);

    // 6. Build sections from Guitar Pro lyric lines
    let (sections, arrangement) =
        build_sections_from_gp_lyrics(&best_lyric_lines, &section_markers, &chords_by_bar);
    if sections.is_empty() {
        return Err(GuitarProError::NoLyricsFound);
    }

    finalize_song(title, subtitle, notes_parts, metadata, musical, sections, arrangement, filename)
}

fn collect_gpif_chords_by_bar(
    root: Node<'_, '_>,
    master_bar_ids: &[Vec<String>],
    chord_names_by_id: &HashMap<String, String>,
) -> BTreeMap<usize, Vec<String>> {
    let mut bar_to_voices: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(bars_node) = child_by_name_ci(root, "Bars") {
        for bar in bars_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Bar"))
        {
            if let Some(id) = bar.attribute("id") {
                let voices: Vec<String> = child_text_trimmed(bar, "Voices")
                    .map(|s| {
                        s.split_whitespace()
                            .filter(|v| *v != "-1")
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                bar_to_voices.insert(id.to_owned(), voices);
            }
        }
    }

    let mut voice_to_beats: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(voices_node) = child_by_name_ci(root, "Voices") {
        for voice in voices_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Voice"))
        {
            if let Some(id) = voice.attribute("id") {
                let beats: Vec<String> = child_text_trimmed(voice, "Beats")
                    .map(|s| s.split_whitespace().map(str::to_owned).collect())
                    .unwrap_or_default();
                voice_to_beats.insert(id.to_owned(), beats);
            }
        }
    }

    let mut beat_to_chord: HashMap<String, String> = HashMap::new();
    if let Some(beats_node) = child_by_name_ci(root, "Beats") {
        for beat in beats_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("Beat"))
        {
            if let Some(id) = beat.attribute("id") {
                if let Some(chord_ref) = child_text_trimmed(beat, "Chord") {
                    let resolved = chord_names_by_id
                        .get(&chord_ref)
                        .cloned()
                        .unwrap_or(chord_ref);
                    if !resolved.is_empty() && !resolved.chars().all(|c| c.is_ascii_digit()) {
                        beat_to_chord.insert(id.to_owned(), resolved);
                    }
                }
            }
        }
    }

    let mut out: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    if beat_to_chord.is_empty() {
        return out;
    }

    for (bar_idx, bar_ids) in master_bar_ids.iter().enumerate() {
        let mut bar_chords: Vec<String> = Vec::new();
        for bar_id in bar_ids {
            if let Some(voices) = bar_to_voices.get(bar_id) {
                for voice_id in voices {
                    if let Some(beats) = voice_to_beats.get(voice_id) {
                        for beat_id in beats {
                            if let Some(chord) = beat_to_chord.get(beat_id) {
                                if bar_chords.last() != Some(chord) {
                                    bar_chords.push(chord.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
        if !bar_chords.is_empty() {
            out.insert(bar_idx, bar_chords);
        }
    }

    out
}

// ============================================================================
// Guitar Pro 5 (.gp5) binary parser
// ============================================================================

fn is_gp5_header(bytes: &[u8]) -> bool {
    if bytes.len() < 31 {
        return false;
    }
    let len = (bytes[0] as usize).min(30);
    let header = String::from_utf8_lossy(&bytes[1..1 + len]);
    header.starts_with("FICHIER GUITAR PRO v5.")
}

struct Gp5Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Gp5Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u8(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn read_i16(&mut self) -> Option<i16> {
        let slice = self.data.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(i16::from_le_bytes([slice[0], slice[1]]))
    }

    fn read_i32(&mut self) -> Option<i32> {
        let slice = self.data.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        if self.pos.checked_add(n)? > self.data.len() {
            return None;
        }
        self.pos += n;
        Some(())
    }

    fn read_bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    /// Reads a fixed-window GP5 byte-size string (1-byte length + `fixed_len` padded bytes).
    fn read_byte_size_string(&mut self, fixed_len: usize) -> Option<String> {
        let actual_len = (self.read_u8()? as usize).min(fixed_len);
        let raw = self.read_bytes(fixed_len)?;
        Some(decode_utf8_or_cp1252(&raw[..actual_len]))
    }

    /// Reads a GP5 `IntByteSizeString` (`i32` total chunk size + `u8` string length + bytes).
    fn read_int_byte_size_string(&mut self) -> Option<String> {
        let chunk_size = self.read_i32()?;
        if chunk_size <= 0 {
            return Some(String::new());
        }
        let chunk_size = chunk_size as usize;
        let str_len = self.read_u8()? as usize;
        let payload_len = chunk_size.saturating_sub(1);
        let raw = self.read_bytes(payload_len)?;
        let take = str_len.min(raw.len());
        Some(decode_utf8_or_cp1252(&raw[..take]))
    }

    /// Reads a GP5 `IntSizeString` (`i32` length + raw bytes), used for Lyrics text.
    fn read_int_size_string(&mut self) -> Option<String> {
        let len = self.read_i32()?;
        if len <= 0 {
            return Some(String::new());
        }
        let raw = self.read_bytes(len as usize)?;
        Some(decode_utf8_or_cp1252(raw))
    }
}

fn parse_gp5_binary(bytes: &[u8], filename: &str) -> Result<Song, GuitarProError> {
    let mut reader = Gp5Reader::new(bytes);

    let version_str = reader
        .read_byte_size_string(30)
        .ok_or(GuitarProError::NotGuitarPro)?;
    let is_gp510 = parse_gp5_minor_version(&version_str) >= 10;

    // 1. Score info (`readInfo`)
    let title = reader
        .read_int_byte_size_string()
        .ok_or_else(|| GuitarProError::CorruptContainer("Truncated GP5 title".to_owned()))?;
    let subtitle = reader.read_int_byte_size_string().unwrap_or_default();
    let artist = reader.read_int_byte_size_string().unwrap_or_default();
    let album = reader.read_int_byte_size_string().unwrap_or_default();
    let words = reader.read_int_byte_size_string().unwrap_or_default();
    let music = reader.read_int_byte_size_string().unwrap_or_default();
    let copyright = reader.read_int_byte_size_string().unwrap_or_default();
    let _tab = reader.read_int_byte_size_string().unwrap_or_default();
    let instructions = reader.read_int_byte_size_string().unwrap_or_default();

    let notice_count = reader.read_i32().unwrap_or(0).clamp(0, 1024) as usize;
    let mut notes_parts: Vec<String> = Vec::new();
    if !instructions.trim().is_empty() {
        notes_parts.push(instructions.trim().to_owned());
    }
    for _ in 0..notice_count {
        if let Some(line) = reader.read_int_byte_size_string() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                notes_parts.push(trimmed.to_owned());
            }
        }
    }

    let mut metadata = Metadata::default();
    if !artist.trim().is_empty() {
        push_credit(&mut metadata.credits, "artist", &artist);
    }
    if !words.trim().is_empty() {
        push_credit(&mut metadata.credits, "lyricist", &words);
    }
    if !music.trim().is_empty() {
        push_credit(&mut metadata.credits, "composer", &music);
    }
    metadata.album = album.trim().to_owned();
    metadata.copyright = strip_leading_copyright_symbol(&copyright);

    // 2. Lyrics (`readLyrics`: track i32 + 5 x (start_measure i32 + IntSizeString))
    let _lyric_track = reader
        .read_i32()
        .ok_or_else(|| GuitarProError::CorruptContainer("Truncated GP5 lyrics block".to_owned()))?;
    let mut lyric_lines: Vec<(usize, String)> = Vec::new();
    for _ in 0..5 {
        let start_measure = reader.read_i32().unwrap_or(1).max(1) as usize;
        let text = reader.read_int_size_string().unwrap_or_default();
        if !text.trim().is_empty() {
            lyric_lines.push((start_measure.saturating_sub(1), text));
        }
    }

    if lyric_lines.is_empty() {
        return Err(GuitarProError::NoLyricsFound);
    }

    // 3. Best-effort Tempo & Key after RSEMasterEffect + PageSetup
    let mut musical = Musical::default();
    if let Some((bpm, key)) = try_read_gp5_tempo_and_key(&mut reader, is_gp510) {
        if let Some(b) = bpm {
            musical.bpm = b.to_string();
        }
        if let Some(k) = key {
            musical.original_key = k;
        }
    }

    let (sections, arrangement) =
        build_sections_from_gp_lyrics(&lyric_lines, &BTreeMap::new(), &BTreeMap::new());
    if sections.is_empty() {
        return Err(GuitarProError::NoLyricsFound);
    }

    finalize_song(
        title.trim().to_owned(),
        subtitle.trim().to_owned(),
        notes_parts,
        metadata,
        musical,
        sections,
        arrangement,
        filename,
    )
}

fn parse_gp5_minor_version(version_str: &str) -> u32 {
    version_str
        .split("v5.")
        .nth(1)
        .map(|rest| {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().unwrap_or(0)
        })
        .unwrap_or(0)
}

fn try_read_gp5_tempo_and_key(
    reader: &mut Gp5Reader<'_>,
    is_gp510: bool,
) -> Option<(Option<u32>, Option<String>)> {
    // RSEMasterEffect (GP5.10 only: volume i32 + reverb i32 + 11 equalizer bytes = 19 bytes)
    if is_gp510 {
        reader.skip(19)?;
    }

    // PageSetup: 7 x i32 (28 bytes) + header/footer flags i16 (2 bytes) + 10 IntByteSizeStrings
    reader.skip(28)?;
    let _flags = reader.read_i16()?;
    for _ in 0..10 {
        let _ = reader.read_int_byte_size_string()?;
    }

    // Tempo name + Tempo BPM (i32) + optional hideTempo (u8 in GP5.10) + Key (i32)
    let _tempo_name = reader.read_int_byte_size_string()?;
    let tempo_raw = reader.read_i32()?;
    let bpm = if (20..=300).contains(&tempo_raw) {
        Some(tempo_raw as u32)
    } else {
        None
    };

    if is_gp510 {
        let _hide_tempo = reader.read_u8()?;
    }

    let key_raw = reader.read_i32()?;
    let key = if (-7..=7).contains(&key_raw) {
        fifths_to_key_name(key_raw as i8, false).map(str::to_owned)
    } else {
        None
    };

    Some((bpm, key))
}

// ============================================================================
// Shared Guitar Pro Lyrics -> Sections builder
// ============================================================================

fn build_sections_from_gp_lyrics(
    lyric_lines: &[(usize, String)],
    section_markers: &BTreeMap<usize, String>,
    chords_by_bar: &BTreeMap<usize, Vec<String>>,
) -> (Vec<Section>, Vec<String>) {
    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut counters: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen: HashMap<(String, String), String> = HashMap::new();

    // If there is only a single lyric line slot, split it by blank lines / `[Section]` headers.
    if lyric_lines.len() == 1 {
        let (offset_bar, raw_text) = &lyric_lines[0];
        let cleaned = clean_gp_lyrics_text(raw_text);
        let stanzas = split_text_into_stanzas(&cleaned);

        // Count normalized stanza bodies for automatic Chorus classification on repeats.
        let mut freq: HashMap<String, usize> = HashMap::new();
        for (_, lines) in &stanzas {
            let norm = normalize_lines(lines);
            *freq.entry(norm).or_insert(0) += 1;
        }

        // Collect section markers at or after `offset_bar` as fallback labels when stanzas are unlabeled.
        let ordered_markers: Vec<&String> = section_markers
            .range(*offset_bar..)
            .map(|(_, lbl)| lbl)
            .collect();

        // Collect chords starting from `offset_bar` for single-stanza/simple chord injection.
        let relevant_chords: Vec<&String> = chords_by_bar
            .range(*offset_bar..)
            .flat_map(|(_, chs)| chs.iter())
            .collect();

        for (idx, (header_opt, lines)) in stanzas.into_iter().enumerate() {
            let mut body = lines.join("\n");
            if body.trim().is_empty() {
                continue;
            }
            // If this is a single-stanza song with chords at the starting bar, prepend the initial chord cleanly.
            if idx == 0 && !relevant_chords.is_empty() && !body.contains('[') {
                if let Some(first_chord) = relevant_chords.first() {
                    body = format!("[{first_chord}]{body}");
                }
            }

            let norm = normalize_lines(&lines);
            let is_repeated = freq.get(&norm).copied().unwrap_or(0) >= 2;
            let (sec_type, label) = if let Some((t, lbl)) = header_opt {
                (t, lbl)
            } else if let Some(marker) = ordered_markers.get(idx) {
                classify_section_label(marker, &mut counters)
            } else if is_repeated {
                let c = counters.get("c").copied().unwrap_or(0) + 1;
                (
                    "chorus".to_owned(),
                    if c == 1 {
                        "Chorus".to_owned()
                    } else {
                        format!("Chorus {c}")
                    },
                )
            } else {
                let v = counters.get("v").copied().unwrap_or(0) + 1;
                ("verse".to_owned(), format!("Verse {v}"))
            };

            let dedup_key = (sec_type.clone(), norm);
            if let Some(existing_id) = seen.get(&dedup_key) {
                arrangement.push(existing_id.clone());
                continue;
            }

            let id = next_section_id(&sec_type, &mut counters);
            seen.insert(dedup_key, id.clone());
            arrangement.push(id.clone());
            sections.push(Section {
                id,
                section_type: sec_type,
                label,
                chordpro: body,
            });
        }
    } else {
        // Multiple Guitar Pro lyric line slots (classic GP 5-verse layout: Line 1..5).
        for (slot_idx, (offset_bar, raw_text)) in lyric_lines.iter().enumerate() {
            let cleaned = clean_gp_lyrics_text(raw_text);
            if cleaned.trim().is_empty() {
                continue;
            }
            let mut body = cleaned;
            if let Some(bar_chords) = chords_by_bar.get(offset_bar) {
                if let Some(first_chord) = bar_chords.first() {
                    if !body.contains('[') {
                        body = format!("[{first_chord}]{body}");
                    }
                }
            }

            let (sec_type, label) = if let Some(marker) = section_markers.get(offset_bar) {
                let (t, base_lbl) = classify_section_label(marker, &mut counters);
                if t == "verse" {
                    (t, format!("Verse {}", slot_idx + 1))
                } else {
                    (t, base_lbl)
                }
            } else {
                ("verse".to_owned(), format!("Verse {}", slot_idx + 1))
            };

            let id = next_section_id(&sec_type, &mut counters);
            arrangement.push(id.clone());
            sections.push(Section {
                id,
                section_type: sec_type,
                label,
                chordpro: body,
            });
        }
    }

    (sections, arrangement)
}

/// Cleans Guitar Pro lyric encoding:
/// - Joins syllables connected by hyphens (`A-ma-zing` -> `Amazing`, `Mor- ning` -> `Morning`)
/// - Converts beat-joining `+` (`my+heart`) into spaces (`my heart`)
/// - Collapses repeated beat-skip spaces while preserving line breaks and blank stanza lines.
fn clean_gp_lyrics_text(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in normalized.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if out_lines.last().is_some_and(|l| !l.is_empty()) {
                out_lines.push(String::new());
            }
            continue;
        }

        // Convert `+` word ties to spaces, then join syllable hyphens between letters.
        let with_spaces = trimmed.replace('+', " ");
        let joined = join_gp_syllable_hyphens(&with_spaces);
        let collapsed: String = joined.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            out_lines.push(collapsed);
        }
    }

    while out_lines.last().is_some_and(|l| l.is_empty()) {
        out_lines.pop();
    }

    out_lines.join("\n")
}

fn join_gp_syllable_hyphens(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '-' {
            let prev_alpha = out.chars().last().is_some_and(char::is_alphabetic);
            // Skip optional spaces right after `-` if another alphabetic syllable follows
            let mut next_idx = i + 1;
            while next_idx < chars.len() && chars[next_idx] == ' ' {
                next_idx += 1;
            }
            let next_alpha = chars.get(next_idx).is_some_and(|c| c.is_alphabetic());
            if prev_alpha && next_alpha {
                i = next_idx;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

fn split_text_into_stanzas(text: &str) -> Vec<(Option<(String, String)>, Vec<String>)> {
    let mut stanzas: Vec<(Option<(String, String)>, Vec<String>)> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut current_header: Option<(String, String)> = None;

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !current_lines.is_empty() {
                stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            continue;
        }
        if let Some(header) = parse_bracket_section_header(trimmed) {
            if !current_lines.is_empty() {
                stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            current_header = Some(header);
            continue;
        }
        current_lines.push(trimmed.to_owned());
    }

    if !current_lines.is_empty() {
        stanzas.push((current_header, current_lines));
    }

    stanzas
}

#[allow(clippy::too_many_arguments)]
fn finalize_song(
    mut title: String,
    subtitle: String,
    notes_parts: Vec<String>,
    metadata: Metadata,
    mut musical: Musical,
    sections: Vec<Section>,
    arrangement: Vec<String>,
    filename: &str,
) -> Result<Song, GuitarProError> {
    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    musical.default_arrangement = arrangement;

    let sample = format!(
        "{title}\n{}",
        sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let default_language = detect_language(&sample);
    let slug = sanitize_slug(&title);

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle,
            alt_titles: Vec::new(),
            notes: notes_parts.join("\n"),
            copyright: String::new(),
            sections,
        },
    );

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug,
        data_type: "song".to_owned(),
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: None,
        technical: Technical::default(),
    })
}

fn parse_bracket_section_header(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() || inner.len() > 48 {
        return None;
    }
    let mut dummy = BTreeMap::new();
    let (sec_type, label) = classify_section_label(inner, &mut dummy);
    if sec_type != "verse"
        || inner.to_ascii_lowercase().starts_with("verse")
        || inner.to_ascii_lowercase().starts_with("strophe")
    {
        Some((sec_type, label))
    } else {
        None
    }
}

fn classify_section_label(
    raw: &str,
    counters: &mut BTreeMap<String, usize>,
) -> (String, String) {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    const PREFIXES: &[(&str, &str, &str)] = &[
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("pre chorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("post chorus", "post_chorus", "Post-Chorus"),
        ("chorus", "chorus", "Chorus"),
        ("refrain", "refrain", "Refrain"),
        ("bridge", "bridge", "Bridge"),
        ("brücke", "bridge", "Bridge"),
        ("verse", "verse", "Verse"),
        ("strophe", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
        ("ending", "ending", "Ending"),
        ("coda", "coda", "Coda"),
        ("tag", "tag", "Tag"),
    ];
    for &(prefix, sec_type, base_label) in PREFIXES {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.is_empty()
                || rest.starts_with([' ', '-', '#', ':'])
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let suffix = rest.trim_start_matches([' ', '-', '#', ':']).trim();
                let label = if suffix.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {}", suffix.to_ascii_uppercase())
                };
                return (sec_type.to_owned(), label);
            }
        }
    }
    if trimmed.is_empty() {
        let v = counters.get("v").copied().unwrap_or(0) + 1;
        ("verse".to_owned(), format!("Verse {v}"))
    } else {
        ("verse".to_owned(), trimmed.to_owned())
    }
}

fn next_section_id(section_type: &str, counters: &mut BTreeMap<String, usize>) -> String {
    let prefix = match section_type {
        "verse" => "v",
        "chorus" => "c",
        "refrain" => "r",
        "pre_chorus" => "p",
        "post_chorus" => "pc",
        "bridge" => "b",
        "intro" => "i",
        "outro" => "o",
        "ending" => "e",
        "coda" => "co",
        "tag" => "t",
        _ => "s",
    };
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    format!("{prefix}{count}")
}

fn normalize_lines(lines: &[String]) -> String {
    lines
        .iter()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn fifths_to_key_name(fifths: i8, minor: bool) -> Option<&'static str> {
    match (fifths, minor) {
        (-7, false) => Some("Cb"),
        (-6, false) => Some("Gb"),
        (-5, false) => Some("Db"),
        (-4, false) => Some("Ab"),
        (-3, false) => Some("Eb"),
        (-2, false) => Some("Bb"),
        (-1, false) => Some("F"),
        (0, false) => Some("C"),
        (1, false) => Some("G"),
        (2, false) => Some("D"),
        (3, false) => Some("A"),
        (4, false) => Some("E"),
        (5, false) => Some("B"),
        (6, false) => Some("F#"),
        (7, false) => Some("C#"),
        (-7, true) => Some("Abm"),
        (-6, true) => Some("Ebm"),
        (-5, true) => Some("Bbm"),
        (-4, true) => Some("Fm"),
        (-3, true) => Some("Cm"),
        (-2, true) => Some("Gm"),
        (-1, true) => Some("Dm"),
        (0, true) => Some("Am"),
        (1, true) => Some("Em"),
        (2, true) => Some("Bm"),
        (3, true) => Some("F#m"),
        (4, true) => Some("C#m"),
        (5, true) => Some("G#m"),
        (6, true) => Some("D#m"),
        (7, true) => Some("A#m"),
        _ => None,
    }
}

fn child_by_name_ci<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name().eq_ignore_ascii_case(name))
}

fn child_text_trimmed(node: Node<'_, '_>, name: &str) -> Option<String> {
    let child = child_by_name_ci(node, name)?;
    let mut out = String::new();
    for desc in child.descendants().filter(Node::is_text) {
        if let Some(t) = desc.text() {
            out.push_str(t);
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn push_credit(credits: &mut Vec<Credit>, role: &str, name: &str) {
    let cleaned = name.trim();
    if cleaned.is_empty() {
        return;
    }
    if !credits
        .iter()
        .any(|c| c.role.eq_ignore_ascii_case(role) && c.name.eq_ignore_ascii_case(cleaned))
    {
        credits.push(Credit {
            role: role.to_owned(),
            name: cleaned.to_owned(),
            language: None,
        });
    }
}

fn strip_leading_copyright_symbol(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('©')
        .trim_start_matches("(c)")
        .trim_start_matches("(C)")
        .trim()
        .to_owned()
}

fn fallback_title_from_filename(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = name
        .rsplit_once('.')
        .filter(|(base, ext)| !base.is_empty() && ext.len() <= 10)
        .map(|(base, _)| base)
        .unwrap_or(name);
    let cleaned = stem.replace('_', " ").trim().to_owned();
    if cleaned.is_empty() {
        "Untitled Song".to_owned()
    } else {
        cleaned
    }
}

fn detect_language(sample: &str) -> String {
    let lower = sample.to_ascii_lowercase();
    let has_german_chars = sample.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü']);
    let mut de_hits = if has_german_chars { 3usize } else { 0 };
    let mut en_hits = 0usize;

    for word in lower.split(|c: char| !c.is_alphabetic()) {
        match word {
            "und" | "der" | "die" | "das" | "ich" | "wir" | "nicht" | "dein" | "deine"
            | "mein" | "meine" | "herr" | "gott" | "lob" | "preist" | "ewigkeit" | "ruhe" => {
                de_hits += 1;
            }
            "the" | "and" | "you" | "your" | "with" | "this" | "that" | "from" | "grace"
            | "lord" | "praise" | "sing" | "heart" | "soul" | "glory" => {
                en_hits += 1;
            }
            _ => {}
        }
    }

    if de_hits > en_hits && de_hits >= 2 {
        "de".to_owned()
    } else {
        "en".to_owned()
    }
}

fn decode_utf8_or_cp1252(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }
    const CP1252_EXTRA: [char; 32] = [
        '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}',
        '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x80..=0x9F).contains(&b) {
            out.push(CP1252_EXTRA[(b - 0x80) as usize]);
        } else {
            out.push(b as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn sample_gpif_xml() -> &'static str {
        r#"<?xml version="1.0" encoding="utf-8"?>
<GPIF>
  <Score>
    <Title>Sunset Acoustic</Title>
    <SubTitle>Synthetic Tab</SubTitle>
    <Artist>Elena Demo</Artist>
    <Album>Warm Strings</Album>
    <Words>Lukas Example</Words>
    <Music>Elena Demo</Music>
    <Copyright>© 2026 Demo Tabs</Copyright>
  </Score>
  <MasterTrack>
    <Automations>
      <Automation>
        <Type>Tempo</Type>
        <Value>112 2</Value>
      </Automation>
    </Automations>
  </MasterTrack>
  <Tracks>
    <Track id="0">
      <Name>Acoustic Guitar</Name>
      <Properties>
        <Property name="DiagramCollection">
          <Items>
            <Item id="0" name="G"/>
            <Item id="1" name="D/F#"/>
          </Items>
        </Property>
      </Properties>
      <Lyrics dispatched="true">
        <Line>
          <Text>Gold-en light on+the hill
Warm-er winds be-gin</Text>
          <Offset>0</Offset>
        </Line>
        <Line>
          <Text>Si-lent stars fill the sky</Text>
          <Offset>0</Offset>
        </Line>
      </Lyrics>
    </Track>
  </Tracks>
  <MasterBars>
    <MasterBar>
      <Key><AccidentalCount>1</AccidentalCount><Mode>Major</Mode></Key>
      <Time>4/4</Time>
      <Section><Letter>A</Letter><Text>Verse</Text></Section>
      <Bars>0</Bars>
    </MasterBar>
  </MasterBars>
  <Bars>
    <Bar id="0"><Voices>0 -1 -1 -1</Voices></Bar>
  </Bars>
  <Voices>
    <Voice id="0"><Beats>0</Beats></Voice>
  </Voices>
  <Beats>
    <Beat id="0"><Chord>0</Chord></Beat>
  </Beats>
</GPIF>"#
    }

    fn build_gp_zip(gpif: &str) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            zip.start_file("Content/score.gpif", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(gpif.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf.into_inner()
    }

    /// Packs a single file into an uncompressed `BCFS` buffer and wraps it in a valid `BCFZ`
    /// bit-packed container (using literal 3-byte chunks + a back-reference) to test both
    /// `BCFZ` decompression and `BCFS` sector extraction end-to-end.
    fn build_gpx_bcfz(filename: &str, content: &[u8]) -> Vec<u8> {
        // Build BCFS: 4-byte magic + sector 0 (header/unused) + sector 1 (file entry) + sector 2.. (file data)
        let data_sectors = (content.len() + BCFS_SECTOR_SIZE - 1) / BCFS_SECTOR_SIZE;
        let total_sectors = 2 + data_sectors.max(1);
        let mut bcfs = vec![0u8; 4 + total_sectors * BCFS_SECTOR_SIZE];
        bcfs[0..4].copy_from_slice(b"BCFS");

        // Sector 1: file entry (`entry_type = 2`)
        let entry_off = 4 + BCFS_SECTOR_SIZE;
        bcfs[entry_off..entry_off + 4].copy_from_slice(&2u32.to_le_bytes());
        let name_bytes = filename.as_bytes();
        bcfs[entry_off + 0x04..entry_off + 0x04 + name_bytes.len()].copy_from_slice(name_bytes);
        bcfs[entry_off + 0x8C..entry_off + 0x90]
            .copy_from_slice(&(content.len() as u32).to_le_bytes());
        for s in 0..data_sectors.max(1) {
            let sec_idx = (2 + s) as u32;
            let p = entry_off + 0x94 + s * 4;
            bcfs[p..p + 4].copy_from_slice(&sec_idx.to_le_bytes());
        }

        // Write file data starting at sector 2
        let data_off = 4 + 2 * BCFS_SECTOR_SIZE;
        bcfs[data_off..data_off + content.len()].copy_from_slice(content);

        // Encode into BCFZ bitstream (uncompressed 3-byte chunks + LZ77 zero-run back-reference)
        struct BitWriter {
            out: Vec<u8>,
            cur: u8,
            bits: u8,
        }
        impl BitWriter {
            fn push_bit(&mut self, bit: u32) {
                self.cur = (self.cur << 1) | ((bit & 1) as u8);
                self.bits += 1;
                if self.bits == 8 {
                    self.out.push(self.cur);
                    self.cur = 0;
                    self.bits = 0;
                }
            }
            fn push_bits(&mut self, val: u32, count: u32) {
                for i in (0..count).rev() {
                    self.push_bit((val >> i) & 1);
                }
            }
            fn push_bits_reversed(&mut self, val: u32, count: u32) {
                for i in 0..count {
                    self.push_bit((val >> i) & 1);
                }
            }
            fn finish(mut self) -> Vec<u8> {
                if self.bits > 0 {
                    self.cur <<= 8 - self.bits;
                    self.out.push(self.cur);
                }
                self.out
            }
        }

        let mut bw = BitWriter {
            out: Vec::new(),
            cur: 0,
            bits: 0,
        };
        let mut i = 0;
        while i < bcfs.len() {
            // Exercise LZ77 back-reference on runs of zeros (common in 4 KiB BCFS sectors!)
            if i > 0 && bcfs[i] == 0 && bcfs[i - 1] == 0 {
                let mut run = 0usize;
                while i + run < bcfs.len() && bcfs[i + run] == 0 && run < 60 {
                    run += 1;
                }
                if run >= 4 {
                    bw.push_bit(1); // compressed chunk
                    bw.push_bits(6, 4); // word_size = 6 bits (up to 63)
                    bw.push_bits_reversed(1, 6); // offset = 1
                    bw.push_bits_reversed(run as u32, 6); // length = run
                    i += run;
                    continue;
                }
            }
            let chunk = (bcfs.len() - i).min(3);
            bw.push_bit(0); // uncompressed chunk
            bw.push_bits_reversed(chunk as u32, 2);
            for b in &bcfs[i..i + chunk] {
                bw.push_bits(*b as u32, 8);
            }
            i += chunk;
        }

        let mut packet = Vec::new();
        packet.extend_from_slice(b"BCFZ");
        packet.extend_from_slice(&(bcfs.len() as u32).to_le_bytes());
        packet.extend_from_slice(&bw.finish());
        packet
    }

    fn push_gp5_int_byte_str(buf: &mut Vec<u8>, s: &str) {
        let bytes = s.as_bytes();
        let chunk_size = (bytes.len() + 1) as i32;
        buf.extend_from_slice(&chunk_size.to_le_bytes());
        buf.push(bytes.len() as u8);
        buf.extend_from_slice(bytes);
    }

    fn push_gp5_int_str(buf: &mut Vec<u8>, s: &str) {
        let bytes = s.as_bytes();
        buf.extend_from_slice(&(bytes.len() as i32).to_le_bytes());
        buf.extend_from_slice(bytes);
    }

    #[test]
    fn imports_gp7_zip_archive_with_metadata_chords_and_multi_line_lyrics() {
        let zip_bytes = build_gp_zip(sample_gpif_xml());
        let songs = import_bytes(&zip_bytes, "sunset_acoustic.gp").expect("parse .gp archive");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Sunset Acoustic");
        assert_eq!(song.languages["en"].subtitle, "Synthetic Tab");
        assert_eq!(song.metadata.album, "Warm Strings");
        assert_eq!(song.metadata.copyright, "2026 Demo Tabs");
        assert_eq!(song.musical.original_key, "G");
        assert_eq!(song.musical.time_signature, "4/4");
        assert_eq!(song.musical.bpm, "112");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Elena Demo"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "lyricist" && c.name == "Lukas Example"));

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].label, "Verse 1");
        assert_eq!(
            sections[0].chordpro,
            "[G]Golden light on the hill\nWarmer winds begin"
        );
        assert_eq!(sections[1].label, "Verse 2");
        assert_eq!(sections[1].chordpro, "[G]Silent stars fill the sky");
    }

    #[test]
    fn imports_gp6_gpx_bcfz_bcfs_container_and_rejects_gps_gpx_files() {
        let gpx_bytes = build_gpx_bcfz("score.gpif", sample_gpif_xml().as_bytes());
        let songs = import_bytes(&gpx_bytes, "sunset.gpx").expect("parse GP6 .gpx");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "Sunset Acoustic");
        assert_eq!(songs[0].languages["en"].sections.len(), 2);

        // Must explicitly reject GPS Exchange Format (.gpx) XML files!
        let gps_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="DemoGPS" xmlns="http://www.topografix.com/GPX/1/1">
  <trk><name>Mountain Hike</name><trkseg><trkpt lat="47.0" lon="11.0"/></trkseg></trk>
</gpx>"#;
        assert!(matches!(
            import_bytes(gps_xml, "mountain_hike.gpx"),
            Err(GuitarProError::GpsExchangeFile)
        ));
    }

    #[test]
    fn imports_gp5_binary_file_with_metadata_lyrics_tempo_and_key() {
        let mut gp5 = Vec::new();
        // 31-byte version header: GP5.10
        let ver = b"FICHIER GUITAR PRO v5.10";
        gp5.push(ver.len() as u8);
        gp5.extend_from_slice(ver);
        gp5.resize(31, 0);

        // Score info (9 IntByteSizeStrings + 1 Notice line)
        push_gp5_int_byte_str(&mut gp5, "Morgenlied");
        push_gp5_int_byte_str(&mut gp5, "Akustik");
        push_gp5_int_byte_str(&mut gp5, "Timo Muster");
        push_gp5_int_byte_str(&mut gp5, "Akustik Sessions");
        push_gp5_int_byte_str(&mut gp5, "Anna Test");
        push_gp5_int_byte_str(&mut gp5, "Timo Muster");
        push_gp5_int_byte_str(&mut gp5, "(c) 2026 Demo Verlag");
        push_gp5_int_byte_str(&mut gp5, "Tabber");
        push_gp5_int_byte_str(&mut gp5, "Capo 2");
        gp5.extend_from_slice(&1i32.to_le_bytes()); // 1 notice line
        push_gp5_int_byte_str(&mut gp5, "Slow intro");

        // Lyrics: track 1 + 5 slots
        gp5.extend_from_slice(&1i32.to_le_bytes());
        gp5.extend_from_slice(&1i32.to_le_bytes());
        push_gp5_int_str(&mut gp5, "Mor-gen-licht und Ru-he\nHerr wir prei-sen dich");
        for _ in 0..4 {
            gp5.extend_from_slice(&1i32.to_le_bytes());
            push_gp5_int_str(&mut gp5, "");
        }

        // RSEMasterEffect (GP5.10 = 19 bytes)
        gp5.extend_from_slice(&[0u8; 19]);
        // PageSetup (28 bytes + 2 flags + 10 strings)
        gp5.extend_from_slice(&[0u8; 30]);
        for _ in 0..10 {
            push_gp5_int_byte_str(&mut gp5, "");
        }
        // Tempo name + BPM 92 + hide_tempo 0 + Key 2 (D major) + octave 0
        push_gp5_int_byte_str(&mut gp5, "Moderato");
        gp5.extend_from_slice(&92i32.to_le_bytes());
        gp5.push(0);
        gp5.extend_from_slice(&2i32.to_le_bytes());
        gp5.push(0);

        let songs = import_bytes(&gp5, "morgenlied.gp5").expect("parse GP5 binary");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Morgenlied");
        assert_eq!(song.languages["de"].subtitle, "Akustik");
        assert_eq!(song.metadata.album, "Akustik Sessions");
        assert_eq!(song.metadata.copyright, "2026 Demo Verlag");
        assert_eq!(song.musical.bpm, "92");
        assert_eq!(song.musical.original_key, "D");
        assert_eq!(
            song.languages["de"].sections[0].chordpro,
            "Morgenlicht und Ruhe\nHerr wir preisen dich"
        );
    }
}
