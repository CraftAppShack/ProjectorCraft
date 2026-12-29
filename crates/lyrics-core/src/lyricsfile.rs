//! Pure-Rust **Lyricsfile (`.lyricsfile.yaml`, `.yaml`, `.yml`)** importer for the LRCLIB ecosystem.
//!
//! Supports:
//! - The official **Lyricsfile 1.0 YAML specification** (`version`, `metadata`, `lines` with
//!   optional word-level `words` timing, and multiline `plain` block scalars).
//! - Flat **LRCLIB API YAML exports** (`trackName`, `artistName`, `albumName`, `duration`,
//!   `instrumental`, `plainLyrics`, `syncedLyrics`, `id`).
//! - Safe-subset pure-Rust YAML parser (mappings, sequences, single/double-quoted strings,
//!   literal `|` / folded `>` block scalars with chomping indicators, comments, booleans,
//!   integers, floats, and `null`) — zero external YAML dependencies.
//! - Automatic stanza splitting (explicit `[Section]` tags, blank lines, empty timed lines,
//!   or ≥ 10 s timing gaps) and Chorus deduplication into `default_arrangement`.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use uuid::Uuid;

use crate::lrc;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, sanitize_slug,
};

/// Gap threshold (in ms) used to infer a stanza boundary between timed `lines` when no
/// explicit empty-line separators are present.
const IMPLICIT_STANZA_GAP_MS: u64 = 10_000;

/// Errors returned when importing a Lyricsfile YAML document.
#[derive(Debug)]
pub enum LyricsFileError {
    NotLyricsFile,
    InstrumentalTrack,
    EmptyLyrics,
    InvalidYaml(String),
}

impl fmt::Display for LyricsFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLyricsFile => {
                write!(f, "Input is not a valid Lyricsfile / LRCLIB YAML document")
            }
            Self::InstrumentalTrack => {
                write!(f, "Lyricsfile is marked as instrumental and contains no lyrics")
            }
            Self::EmptyLyrics => write!(f, "Lyricsfile does not contain any lyric lines"),
            Self::InvalidYaml(msg) => write!(f, "Invalid YAML syntax in Lyricsfile: {msg}"),
        }
    }
}

impl std::error::Error for LyricsFileError {}

/// Imports a Lyricsfile / LRCLIB YAML file from raw bytes into a ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, LyricsFileError> {
    if bytes.is_empty() || bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"MThd") {
        return Err(LyricsFileError::NotLyricsFile);
    }

    let text = decode_utf8_or_cp1252(bytes);
    let trimmed = text.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with('<')
        || trimmed.starts_with('{')
        || trimmed.starts_with('[')
    {
        return Err(LyricsFileError::NotLyricsFile);
    }

    let doc = parse_yaml_document(&text)?;
    let song = build_song_from_yaml(&doc, filename)?;
    Ok(vec![song])
}

// ============================================================================
// Minimal pure-Rust safe-subset YAML parser (JSON-compatible YAML 1.2 subset)
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
enum YamlValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<YamlValue>),
    Map(Vec<(String, YamlValue)>),
}

impl YamlValue {
    fn as_map(&self) -> Option<&[(String, YamlValue)]> {
        match self {
            Self::Map(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_seq(&self) -> Option<&[YamlValue]> {
        match self {
            Self::Seq(items) => Some(items),
            _ => None,
        }
    }

    fn get_ci(&self, key: &str) -> Option<&YamlValue> {
        self.as_map()?
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    fn as_str_lossy(&self) -> Option<String> {
        match self {
            Self::Str(s) => Some(s.clone()),
            Self::Int(n) => Some(n.to_string()),
            Self::Float(n) => Some(n.to_string()),
            Self::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Int(n) if *n >= 0 => Some(*n as u64),
            Self::Float(f) if *f >= 0.0 && f.is_finite() => Some(f.round() as u64),
            Self::Str(s) => s.trim().parse::<f64>().ok().and_then(|f| {
                if f >= 0.0 && f.is_finite() {
                    Some(f.round() as u64)
                } else {
                    None
                }
            }),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(n) => Some(*n as f64),
            Self::Float(f) => Some(*f),
            Self::Str(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" => Some(true),
                "false" | "no" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

struct YamlParser<'a> {
    lines: Vec<&'a str>,
    pos: usize,
}

fn parse_yaml_document(input: &str) -> Result<YamlValue, LyricsFileError> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut parser = YamlParser { lines, pos: 0 };

    parser.skip_ignored();
    // Skip optional YAML document start marker `---`
    if let Some(line) = parser.peek_raw() {
        let trimmed = strip_inline_comment(line).trim();
        if trimmed == "---" {
            parser.pos += 1;
            parser.skip_ignored();
        }
    }

    if parser.pos >= parser.lines.len() {
        return Err(LyricsFileError::NotLyricsFile);
    }

    let root_indent = leading_spaces(parser.lines[parser.pos]);
    parser.parse_node(root_indent)
}

impl<'a> YamlParser<'a> {
    fn peek_raw(&self) -> Option<&'a str> {
        self.lines.get(self.pos).copied()
    }

    fn skip_ignored(&mut self) {
        while let Some(line) = self.peek_raw() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                self.pos += 1;
            } else if trimmed == "..." {
                self.pos = self.lines.len();
                break;
            } else {
                break;
            }
        }
    }

    fn parse_node(&mut self, min_indent: usize) -> Result<YamlValue, LyricsFileError> {
        self.skip_ignored();
        let Some(line) = self.peek_raw() else {
            return Ok(YamlValue::Null);
        };
        let indent = leading_spaces(line);
        if indent < min_indent {
            return Ok(YamlValue::Null);
        }
        let rest = &line[indent..];
        if is_seq_item(rest) {
            self.parse_sequence(indent)
        } else if split_mapping_entry(rest).is_some() {
            self.parse_mapping(indent)
        } else {
            self.pos += 1;
            Ok(parse_scalar(rest))
        }
    }

    fn parse_mapping(&mut self, map_indent: usize) -> Result<YamlValue, LyricsFileError> {
        let mut entries: Vec<(String, YamlValue)> = Vec::new();

        while {
            self.skip_ignored();
            self.pos < self.lines.len()
        } {
            let line = self.lines[self.pos];
            let indent = leading_spaces(line);
            if indent < map_indent {
                break;
            }
            if indent > map_indent {
                return Err(LyricsFileError::InvalidYaml(format!(
                    "Unexpected indentation on line {}",
                    self.pos + 1
                )));
            }
            let rest = &line[indent..];
            if is_seq_item(rest) {
                break;
            }
            let Some((raw_key, raw_val)) = split_mapping_entry(rest) else {
                return Err(LyricsFileError::InvalidYaml(format!(
                    "Expected mapping key on line {}",
                    self.pos + 1
                )));
            };
            let key = unquote_key(raw_key);
            self.pos += 1;
            let val = self.parse_value_after_colon(raw_val, map_indent)?;
            entries.push((key, val));
        }

        Ok(YamlValue::Map(entries))
    }

    fn parse_sequence(&mut self, seq_indent: usize) -> Result<YamlValue, LyricsFileError> {
        let mut items: Vec<YamlValue> = Vec::new();

        while {
            self.skip_ignored();
            self.pos < self.lines.len()
        } {
            let line = self.lines[self.pos];
            let indent = leading_spaces(line);
            if indent < seq_indent {
                break;
            }
            if indent != seq_indent {
                return Err(LyricsFileError::InvalidYaml(format!(
                    "Unexpected sequence indentation on line {}",
                    self.pos + 1
                )));
            }
            let rest = &line[indent..];
            if !is_seq_item(rest) {
                break;
            }
            let after_dash = rest.strip_prefix('-').unwrap_or("");
            let content_offset = after_dash.len() - after_dash.trim_start().len();
            let item_rest = after_dash.trim_start();
            let item_indent = seq_indent + 1 + content_offset;
            self.pos += 1;

            if item_rest.is_empty() || item_rest.starts_with('#') {
                // Value is on the next indented line(s)
                let val = self.parse_nested_child(seq_indent)?;
                items.push(val);
            } else if let Some((raw_key, raw_val)) = split_mapping_entry(item_rest) {
                // Compact inline mapping inside a sequence item:
                // `- text: 'hello'\n  start_ms: 1000`
                let mut entries = Vec::new();
                let key = unquote_key(raw_key);
                let val = self.parse_value_after_colon(raw_val, item_indent)?;
                entries.push((key, val));

                // Parse any sibling keys at `item_indent`
                while {
                    self.skip_ignored();
                    self.pos < self.lines.len()
                } {
                    let next_line = self.lines[self.pos];
                    let next_indent = leading_spaces(next_line);
                    if next_indent < item_indent {
                        break;
                    }
                    if next_indent > item_indent {
                        return Err(LyricsFileError::InvalidYaml(format!(
                            "Unexpected indentation inside sequence mapping on line {}",
                            self.pos + 1
                        )));
                    }
                    let next_rest = &next_line[next_indent..];
                    if is_seq_item(next_rest) {
                        break;
                    }
                    let Some((k2, v2)) = split_mapping_entry(next_rest) else {
                        break;
                    };
                    self.pos += 1;
                    let key2 = unquote_key(k2);
                    let val2 = self.parse_value_after_colon(v2, item_indent)?;
                    entries.push((key2, val2));
                }
                items.push(YamlValue::Map(entries));
            } else if let Some(block_spec) = parse_block_scalar_header(item_rest) {
                let text = self.parse_block_scalar(seq_indent, block_spec);
                items.push(YamlValue::Str(text));
            } else {
                items.push(parse_scalar(item_rest));
            }
        }

        Ok(YamlValue::Seq(items))
    }

    fn parse_value_after_colon(
        &mut self,
        raw_val: &str,
        parent_indent: usize,
    ) -> Result<YamlValue, LyricsFileError> {
        let trimmed = raw_val.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return self.parse_nested_child(parent_indent);
        }

        if let Some(block_spec) = parse_block_scalar_header(trimmed) {
            let text = self.parse_block_scalar(parent_indent, block_spec);
            return Ok(YamlValue::Str(text));
        }

        if trimmed == "[]" {
            return Ok(YamlValue::Seq(Vec::new()));
        }
        if trimmed == "{}" {
            return Ok(YamlValue::Map(Vec::new()));
        }

        Ok(parse_scalar(trimmed))
    }

    fn parse_nested_child(&mut self, parent_indent: usize) -> Result<YamlValue, LyricsFileError> {
        self.skip_ignored();
        let Some(next_line) = self.peek_raw() else {
            return Ok(YamlValue::Null);
        };
        let next_indent = leading_spaces(next_line);
        let next_rest = &next_line[next_indent..];

        // In YAML, a sequence under a mapping key may be indented at the same level as the key (`>= parent_indent`)
        if is_seq_item(next_rest) && next_indent >= parent_indent {
            return self.parse_sequence(next_indent);
        }
        if next_indent > parent_indent {
            return self.parse_node(next_indent);
        }

        Ok(YamlValue::Null)
    }

    fn parse_block_scalar(&mut self, parent_indent: usize, spec: BlockScalarSpec) -> String {
        let mut raw_lines: Vec<&str> = Vec::new();
        let mut detected_indent: Option<usize> = spec.explicit_indent.map(|n| parent_indent + n);

        while self.pos < self.lines.len() {
            let line = self.lines[self.pos];
            if line.trim().is_empty() {
                raw_lines.push("");
                self.pos += 1;
                continue;
            }
            let indent = leading_spaces(line);
            if indent <= parent_indent {
                break;
            }
            let block_indent = *detected_indent.get_or_insert(indent);
            if indent < block_indent {
                break;
            }
            raw_lines.push(&line[block_indent..]);
            self.pos += 1;
        }

        // Handle trailing empty lines according to chomping mode
        let trailing_empty = raw_lines.iter().rev().take_while(|l| l.is_empty()).count();
        let content_end = raw_lines.len().saturating_sub(trailing_empty);
        let body_lines = &raw_lines[..content_end];

        let mut out = if spec.folded {
            fold_yaml_lines(body_lines)
        } else {
            body_lines.join("\n")
        };

        match spec.chomping {
            Chomping::Strip => {}
            Chomping::Clip => {
                if !out.is_empty() {
                    out.push('\n');
                }
            }
            Chomping::Keep => {
                for _ in 0..=trailing_empty {
                    out.push('\n');
                }
            }
        }

        out
    }
}

#[derive(Debug, Clone, Copy)]
enum Chomping {
    Clip,
    Strip,
    Keep,
}

#[derive(Debug, Clone, Copy)]
struct BlockScalarSpec {
    folded: bool,
    chomping: Chomping,
    explicit_indent: Option<usize>,
}

fn parse_block_scalar_header(s: &str) -> Option<BlockScalarSpec> {
    let without_comment = strip_inline_comment(s).trim();
    let mut chars = without_comment.chars();
    let first = chars.next()?;
    let folded = match first {
        '|' => false,
        '>' => true,
        _ => return None,
    };

    let mut chomping = Chomping::Clip;
    let mut explicit_indent = None;
    for ch in chars {
        match ch {
            '-' => chomping = Chomping::Strip,
            '+' => chomping = Chomping::Keep,
            '1'..='9' => explicit_indent = Some((ch as u8 - b'0') as usize),
            _ => return None,
        }
    }

    Some(BlockScalarSpec {
        folded,
        chomping,
        explicit_indent,
    })
}

fn fold_yaml_lines(lines: &[&str]) -> String {
    let mut out = String::new();
    for (idx, &line) in lines.iter().enumerate() {
        if idx > 0 {
            let prev = lines[idx - 1];
            if line.is_empty() || prev.is_empty() || line.starts_with(' ') || prev.starts_with(' ') {
                out.push('\n');
            } else {
                out.push(' ');
            }
        }
        out.push_str(line);
    }
    out
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn is_seq_item(rest: &str) -> bool {
    rest == "-" || rest.starts_with("- ") || rest.starts_with("-\t")
}

/// Splits a YAML mapping line `key: value` into `(raw_key, raw_value)`, ignoring `:` inside quotes.
fn split_mapping_entry(rest: &str) -> Option<(&str, &str)> {
    let bytes = rest.as_bytes();
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }

        match b {
            b'\'' if i == 0 => {
                in_single = true;
                i += 1;
            }
            b'"' if i == 0 => {
                in_double = true;
                i += 1;
            }
            b':' => {
                let after = i + 1;
                if after == bytes.len() || bytes[after] == b' ' || bytes[after] == b'\t' {
                    let key = rest[..i].trim();
                    if !key.is_empty() {
                        return Some((key, &rest[after..]));
                    }
                    return None;
                }
                i += 1;
            }
            b'#' if i > 0 && bytes[i - 1].is_ascii_whitespace() => {
                return None;
            }
            _ => i += 1,
        }
    }
    None
}

fn unquote_key(raw: &str) -> String {
    match parse_scalar(raw) {
        YamlValue::Str(s) => s,
        other => other.as_str_lossy().unwrap_or_else(|| raw.to_owned()),
    }
}

fn strip_inline_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' if i == 0 => {
                in_single = true;
                i += 1;
            }
            b'"' if i == 0 => {
                in_double = true;
                i += 1;
            }
            b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => {
                return &s[..i];
            }
            _ => i += 1,
        }
    }
    s
}

fn parse_scalar(raw: &str) -> YamlValue {
    let s = strip_inline_comment(raw).trim();
    if s.is_empty() || s == "~" || s.eq_ignore_ascii_case("null") {
        return YamlValue::Null;
    }

    // Single-quoted YAML string `'...'` (`''` -> `'`)
    if s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2 {
        let inner = &s[1..s.len() - 1];
        return YamlValue::Str(inner.replace("''", "'"));
    }

    // Double-quoted YAML string `"..."`
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        return YamlValue::Str(unescape_double_quoted(&s[1..s.len() - 1]));
    }

    if s.eq_ignore_ascii_case("true") {
        return YamlValue::Bool(true);
    }
    if s.eq_ignore_ascii_case("false") {
        return YamlValue::Bool(false);
    }

    if let Ok(n) = s.parse::<i64>() {
        return YamlValue::Int(n);
    }
    if let Ok(f) = s.parse::<f64>() {
        if f.is_finite() {
            return YamlValue::Float(f);
        }
    }

    YamlValue::Str(s.to_owned())
}

fn unescape_double_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('0') => out.push('\0'),
                Some('u') => {
                    let mut hex = String::with_capacity(4);
                    for _ in 0..4 {
                        if let Some(h) = chars.next() {
                            hex.push(h);
                        }
                    }
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                        }
                    }
                }
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

// ============================================================================
// Lyricsfile -> ProjectorCraft Song mapping
// ============================================================================

#[derive(Debug, Clone)]
struct TimedLine {
    start_ms: u64,
    end_ms: Option<u64>,
    text: String,
}

fn build_song_from_yaml(doc: &YamlValue, filename: &str) -> Result<Song, LyricsFileError> {
    if doc.as_map().is_none() {
        return Err(LyricsFileError::NotLyricsFile);
    }

    // Verify this YAML actually looks like a Lyricsfile or LRCLIB record.
    let meta_node = doc.get_ci("metadata");
    let has_lyricsfile_keys = doc.get_ci("lines").is_some()
        || doc.get_ci("plain").is_some()
        || doc.get_ci("plainLyrics").is_some()
        || doc.get_ci("syncedLyrics").is_some()
        || (doc.get_ci("version").is_some() && meta_node.is_some())
        || doc.get_ci("trackName").is_some();

    if !has_lyricsfile_keys {
        return Err(LyricsFileError::NotLyricsFile);
    }

    // Helper to look up a metadata field inside `metadata: { ... }` first, then top-level (LRCLIB API style).
    let meta_get = |keys: &[&str]| -> Option<&YamlValue> {
        for &k in keys {
            if let Some(m) = meta_node {
                if let Some(v) = m.get_ci(k) {
                    if !matches!(v, YamlValue::Null) {
                        return Some(v);
                    }
                }
            }
            if let Some(v) = doc.get_ci(k) {
                if !matches!(v, YamlValue::Null) {
                    return Some(v);
                }
            }
        }
        None
    };

    let mut title = meta_get(&["title", "trackName", "name"])
        .and_then(YamlValue::as_str_lossy)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();

    if let Some(artist) = meta_get(&["artist", "artistName"]).and_then(YamlValue::as_str_lossy) {
        for name in artist.split([';', '\n']) {
            push_credit(&mut metadata.credits, "artist", name);
        }
    }
    if let Some(composer) = meta_get(&["composer"]).and_then(YamlValue::as_str_lossy) {
        push_credit(&mut metadata.credits, "composer", &composer);
    }
    if let Some(lyricist) = meta_get(&["lyricist", "author", "poet"]).and_then(YamlValue::as_str_lossy)
    {
        push_credit(&mut metadata.credits, "lyricist", &lyricist);
    }
    if let Some(album) = meta_get(&["album", "albumName"]).and_then(YamlValue::as_str_lossy) {
        metadata.album = album.trim().to_owned();
    }
    if let Some(copyright) = meta_get(&["copyright"]).and_then(YamlValue::as_str_lossy) {
        metadata.copyright = strip_leading_copyright_symbol(&copyright);
    }
    if let Some(isrc) = meta_get(&["isrc"]).and_then(YamlValue::as_str_lossy) {
        let cleaned = isrc.trim();
        if !cleaned.is_empty() {
            metadata.legal_refs.push(LegalRef {
                scheme: "ISRC".to_owned(),
                value: cleaned.to_owned(),
            });
        }
    }
    if let Some(lrclib_id) = meta_get(&["lrclib_id", "id"]).and_then(YamlValue::as_str_lossy) {
        let cleaned = lrclib_id.trim();
        if !cleaned.is_empty() {
            metadata.external_refs.push(Reference {
                source: "lrclib".to_owned(),
                value: cleaned.to_owned(),
            });
        }
    }

    if let Some(dur_ms) = meta_get(&["duration_ms"]).and_then(YamlValue::as_u64) {
        musical.duration = format_duration_secs((dur_ms + 500) / 1000);
    } else if let Some(dur_secs) = meta_get(&["duration"]).and_then(YamlValue::as_f64) {
        if dur_secs > 0.0 && dur_secs.is_finite() {
            musical.duration = format_duration_secs(dur_secs.round() as u64);
        }
    }

    let explicit_lang = meta_get(&["language", "lang"])
        .and_then(YamlValue::as_str_lossy)
        .and_then(|raw| normalize_language_code(&raw));

    let instrumental = meta_get(&["instrumental"])
        .and_then(YamlValue::as_bool)
        .unwrap_or(false);

    // Extract plain text, structured `lines`, and optional LRC `syncedLyrics`.
    let plain_text = doc
        .get_ci("plain")
        .or_else(|| doc.get_ci("plainLyrics"))
        .and_then(YamlValue::as_str_lossy)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let timed_lines = extract_timed_lines(doc.get_ci("lines"));

    let synced_lrc_text = doc
        .get_ci("syncedLyrics")
        .and_then(YamlValue::as_str_lossy)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    // Choose the richest lyric source:
    // 1. `plain` if it contains explicit `[Section]` markers or explicit blank-line stanza breaks.
    // 2. Structured `lines` if non-empty (preserving timing-based stanza gaps).
    // 3. `syncedLyrics` (LRC format) if present.
    // 4. `plain` fallback.
    let (sections, arrangement) = if let Some(ref plain) = plain_text {
        if plain_has_structure(plain) || timed_lines.is_empty() {
            build_sections_from_plain(plain)
        } else {
            build_sections_from_timed_lines(&timed_lines)
        }
    } else if !timed_lines.is_empty() {
        build_sections_from_timed_lines(&timed_lines)
    } else if let Some(ref lrc_str) = synced_lrc_text {
        if let Ok(lrc_song) = lrc::parse_lrc(lrc_str, filename) {
            let lrc_lang = &lrc_song.default_language;
            let secs = lrc_song
                .languages
                .get(lrc_lang)
                .map(|l| l.sections.clone())
                .unwrap_or_default();
            let arr = lrc_song.musical.default_arrangement.clone();
            (secs, arr)
        } else {
            (Vec::new(), Vec::new())
        }
    } else {
        (Vec::new(), Vec::new())
    };

    if sections.is_empty() {
        return Err(if instrumental {
            LyricsFileError::InstrumentalTrack
        } else {
            LyricsFileError::EmptyLyrics
        });
    }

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
    let default_language = explicit_lang.unwrap_or_else(|| detect_language(&sample));
    let slug = sanitize_slug(&title);

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title,
            subtitle: String::new(),
            alt_titles: Vec::new(),
            notes: String::new(),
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

fn extract_timed_lines(lines_node: Option<&YamlValue>) -> Vec<TimedLine> {
    let Some(items) = lines_node.and_then(YamlValue::as_seq) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in items {
        let Some(_) = item.as_map() else {
            continue;
        };
        let start_ms = item
            .get_ci("start_ms")
            .or_else(|| item.get_ci("startTimeMs"))
            .and_then(YamlValue::as_u64)
            .unwrap_or(0);
        let end_ms = item
            .get_ci("end_ms")
            .or_else(|| item.get_ci("endTimeMs"))
            .and_then(YamlValue::as_u64);

        let mut text = item
            .get_ci("text")
            .and_then(YamlValue::as_str_lossy)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();

        // Fallback: rebuild line text from word-level `words` sequence if `text` is omitted/empty.
        if text.is_empty() {
            if let Some(words) = item.get_ci("words").and_then(YamlValue::as_seq) {
                let mut joined = String::new();
                for word in words {
                    if let Some(w_text) = word.get_ci("text").and_then(YamlValue::as_str_lossy) {
                        joined.push_str(&w_text);
                    }
                }
                text = joined.trim().to_owned();
            }
        }

        out.push(TimedLine {
            start_ms,
            end_ms,
            text,
        });
    }

    out
}

fn plain_has_structure(plain: &str) -> bool {
    let mut saw_content = false;
    let mut saw_blank_after_content = false;
    for line in plain.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if saw_content {
                saw_blank_after_content = true;
            }
            continue;
        }
        if parse_bracket_section_header(trimmed).is_some() {
            return true;
        }
        if saw_blank_after_content {
            return true;
        }
        saw_content = true;
    }
    false
}

fn build_sections_from_timed_lines(lines: &[TimedLine]) -> (Vec<Section>, Vec<String>) {
    let has_explicit_blanks = lines.iter().any(|l| l.text.trim().is_empty());

    let mut raw_stanzas: Vec<(Option<(String, String)>, Vec<String>)> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut current_header: Option<(String, String)> = None;
    let mut prev_end_ms: Option<u64> = None;

    for line in lines {
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            if !current_lines.is_empty() {
                raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            prev_end_ms = Some(line.end_ms.unwrap_or(line.start_ms));
            continue;
        }

        if let Some(header) = parse_bracket_section_header(trimmed) {
            if !current_lines.is_empty() {
                raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            current_header = Some(header);
            prev_end_ms = Some(line.end_ms.unwrap_or(line.start_ms));
            continue;
        }

        if !has_explicit_blanks && !current_lines.is_empty() {
            if let Some(prev) = prev_end_ms {
                if line.start_ms.saturating_sub(prev) >= IMPLICIT_STANZA_GAP_MS {
                    raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
                }
            }
        }

        current_lines.push(trimmed.to_owned());
        prev_end_ms = Some(line.end_ms.unwrap_or(line.start_ms));
    }

    if !current_lines.is_empty() {
        raw_stanzas.push((current_header, current_lines));
    }

    deduplicate_stanzas_into_sections(raw_stanzas)
}

fn build_sections_from_plain(plain: &str) -> (Vec<Section>, Vec<String>) {
    let mut raw_stanzas: Vec<(Option<(String, String)>, Vec<String>)> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut current_header: Option<(String, String)> = None;

    for raw_line in plain.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !current_lines.is_empty() {
                raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            continue;
        }

        if let Some(header) = parse_bracket_section_header(trimmed) {
            if !current_lines.is_empty() {
                raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            current_header = Some(header);
            continue;
        }

        current_lines.push(trimmed.to_owned());
    }

    if !current_lines.is_empty() {
        raw_stanzas.push((current_header, current_lines));
    }

    deduplicate_stanzas_into_sections(raw_stanzas)
}

fn deduplicate_stanzas_into_sections(
    stanzas: Vec<(Option<(String, String)>, Vec<String>)>,
) -> (Vec<Section>, Vec<String>) {
    // Count normalized body occurrences to auto-classify repeated unlabeled stanzas as Chorus.
    let mut freq: HashMap<String, usize> = HashMap::new();
    for (_, lines) in &stanzas {
        let key = normalize_stanza_lines(lines);
        *freq.entry(key).or_insert(0) += 1;
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut counters: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen: HashMap<(String, String), String> = HashMap::new();

    for (header_opt, lines) in stanzas {
        let body = lines.join("\n");
        if body.trim().is_empty() {
            continue;
        }
        let norm = normalize_stanza_lines(&lines);
        let is_repeated = freq.get(&norm).copied().unwrap_or(0) >= 2;

        let (sec_type, explicit_label) = match header_opt {
            Some((t, lbl)) => (t, Some(lbl)),
            None if is_repeated => ("chorus".to_owned(), None),
            None => ("verse".to_owned(), None),
        };

        let dedup_key = (sec_type.clone(), norm);
        if let Some(existing_id) = seen.get(&dedup_key) {
            arrangement.push(existing_id.clone());
            continue;
        }

        let id = next_section_id(&sec_type, &mut counters);
        let label = explicit_label.unwrap_or_else(|| {
            let count = counters.get(section_prefix(&sec_type)).copied().unwrap_or(1);
            match sec_type.as_str() {
                "chorus" if count == 1 => "Chorus".to_owned(),
                "chorus" => format!("Chorus {count}"),
                "refrain" if count == 1 => "Refrain".to_owned(),
                "refrain" => format!("Refrain {count}"),
                "bridge" if count == 1 => "Bridge".to_owned(),
                "bridge" => format!("Bridge {count}"),
                "pre_chorus" => "Pre-Chorus".to_owned(),
                "post_chorus" => "Post-Chorus".to_owned(),
                "intro" => "Intro".to_owned(),
                "outro" => "Outro".to_owned(),
                "coda" => "Coda".to_owned(),
                "tag" => "Tag".to_owned(),
                _ => format!("Verse {count}"),
            }
        });

        seen.insert(dedup_key, id.clone());
        arrangement.push(id.clone());
        sections.push(Section {
            id,
            section_type: sec_type,
            label,
            chordpro: body,
        });
    }

    (sections, arrangement)
}

fn parse_bracket_section_header(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() || inner.len() > 48 {
        return None;
    }
    let lower = inner.to_ascii_lowercase();
    const PATTERNS: &[(&str, &str, &str)] = &[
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
    for &(prefix, sec_type, base_label) in PATTERNS {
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
                return Some((sec_type.to_owned(), label));
            }
        }
    }
    None
}

fn section_prefix(section_type: &str) -> &'static str {
    match section_type {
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
    }
}

fn next_section_id(section_type: &str, counters: &mut BTreeMap<String, usize>) -> String {
    let prefix = section_prefix(section_type);
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    format!("{prefix}{count}")
}

fn normalize_stanza_lines(lines: &[String]) -> String {
    lines
        .iter()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_duration_secs(total_secs: u64) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

fn normalize_language_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let base = trimmed.split(['-', '_']).next().unwrap_or("");
    if base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic()) {
        Some(base.to_owned())
    } else {
        None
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
    let without_yaml = name
        .strip_suffix(".lyricsfile.yaml")
        .or_else(|| name.strip_suffix(".lyricsfile.yml"))
        .or_else(|| name.strip_suffix(".yaml"))
        .or_else(|| name.strip_suffix(".yml"))
        .unwrap_or(name);
    let cleaned = without_yaml.replace('_', " ").trim().to_owned();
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

    #[test]
    fn imports_official_lyricsfile_yaml_with_metadata_lines_words_and_plain_sections() {
        let yaml = r#"---
# Synthetic Lyricsfile 1.0 fixture
version: '1.0'
metadata:
  title: 'Lantern Road'
  artist: 'Maren Example'
  album: 'Quiet Horizons'
  duration_ms: 245000
  language: 'en'
  instrumental: false
lines:
  - text: 'Walk the lantern road tonight'
    start_ms: 12000
    end_ms: 15500
    words:
      - text: 'Walk '
        start_ms: 12000
        end_ms: 12800
      - text: 'the '
        start_ms: 12800
        end_ms: 13200
      - text: 'lantern road tonight'
        start_ms: 13200
        end_ms: 15500
  - text: 'Hold the steady morning light'
    start_ms: 16000
    end_ms: 19500
plain: |
  [Verse 1]
  Walk the lantern road tonight
  Carry hope into the dawn

  [Chorus]
  Hold the steady morning light
  Sing until the dark is gone

  [Verse 2]
  Every shadow fades away

  [Chorus]
  Hold the steady morning light
  Sing until the dark is gone
"#;

        let songs = import_bytes(yaml.as_bytes(), "lantern_road.lyricsfile.yaml")
            .expect("parse Lyricsfile YAML");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Lantern Road");
        assert_eq!(song.metadata.album, "Quiet Horizons");
        assert_eq!(song.musical.duration, "4:05");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Maren Example"));

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "v1");
        assert_eq!(sections[0].label, "Verse 1");
        assert_eq!(
            sections[0].chordpro,
            "Walk the lantern road tonight\nCarry hope into the dawn"
        );
        assert_eq!(sections[1].id, "c1");
        assert_eq!(sections[1].section_type, "chorus");
        assert_eq!(sections[2].id, "v2");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn imports_word_synced_lines_only_and_deduplicates_repeated_chorus_across_timing_gaps() {
        let yaml = r#"
version: "1.0"
metadata:
  title: "Abendstern"
  artist: "Klara Muster"
  language: "de"
lines:
  - start_ms: 5000
    end_ms: 8000
    words:
      - text: "Leise "
        start_ms: 5000
      - text: "zieht die Nacht"
        start_ms: 6000
  - text: "Stern am Himmel wacht"
    start_ms: 22000
    end_ms: 25000
  - text: "Neue Kraft erwacht"
    start_ms: 40000
    end_ms: 43000
  - text: "Stern am Himmel wacht"
    start_ms: 58000
    end_ms: 61000
"#;

        let songs = import_bytes(yaml.as_bytes(), "abendstern.yaml")
            .expect("parse lines-only Lyricsfile");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        let sections = &song.languages["de"].sections;
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].chordpro, "Leise zieht die Nacht");
        assert_eq!(sections[1].section_type, "chorus");
        assert_eq!(sections[1].chordpro, "Stern am Himmel wacht");
        assert_eq!(sections[2].chordpro, "Neue Kraft erwacht");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v2", "c1"]);
    }

    #[test]
    fn supports_flat_lrclib_yaml_and_rejects_instrumental_or_non_lyricsfile() {
        let flat_lrclib = r#"
id: 987654
trackName: "River Valley"
artistName: "Jonas Demo"
albumName: "Meadows"
duration: 192.4
instrumental: false
syncedLyrics: |
  [00:05.00]Down by the river valley
  [00:09.00]Water flows so clear
"#;
        let songs = import_bytes(flat_lrclib.as_bytes(), "river.yml").expect("parse LRCLIB YAML");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["en"].title, "River Valley");
        assert_eq!(songs[0].musical.duration, "3:12");
        assert!(songs[0]
            .metadata
            .external_refs
            .iter()
            .any(|r| r.source == "lrclib" && r.value == "987654"));
        assert_eq!(
            songs[0].languages["en"].sections[0].chordpro,
            "Down by the river valley\nWater flows so clear"
        );

        let instrumental = "version: '1.0'\nmetadata:\n  title: 'Etude'\n  artist: 'Solo'\n  instrumental: true\n";
        assert!(matches!(
            import_bytes(instrumental.as_bytes(), "etude.lyricsfile.yaml"),
            Err(LyricsFileError::InstrumentalTrack)
        ));

        assert!(matches!(
            import_bytes(b"database:\n  host: localhost\n  port: 5432\n", "config.yaml"),
            Err(LyricsFileError::NotLyricsFile)
        ));
    }
}
