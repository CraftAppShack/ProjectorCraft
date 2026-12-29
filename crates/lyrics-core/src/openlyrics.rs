use std::collections::BTreeMap;

use roxmltree::{Document, Node};
use thiserror::Error;
use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, deduplicate_categories, sanitize_slug,
};

const OPENLYRICS_NS_2009: &str = "http://openlyrics.info/namespace/2009/song";
const OPENLYRICS_NS_2008: &str = "http://openlyrics.info/namespace/2008/song";
const OPENLYRICS_NS_SHORT: &str = "http://openlyrics.info";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

#[derive(Debug, Error)]
pub enum OpenLyricsError {
    #[error("OpenLyrics input is not valid UTF-8: {0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("Invalid XML syntax: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("XML document is not an OpenLyrics <song> document")]
    NotOpenLyrics,
}

/// Imports a single OpenLyrics XML song (v0.7, v0.8, v0.9) from raw UTF-8 bytes.
///
/// Follows the official OpenLyrics 0.8/0.9 specification (`http://openlyrics.info/namespace/2009/song`)
/// with graceful tolerance for minor legacy/exporter variations (e.g. shortened namespace or v0.8
/// `<chord name="..."/>` alongside v0.9 `<chord root="..." structure="..." bass="..."/>`).
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, OpenLyricsError> {
    let text = std::str::from_utf8(input)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let song = parse_openlyrics_xml(text, filename)?;
    Ok(vec![song])
}

/// Parses an OpenLyrics XML string into a ProjectorCraft [`Song`].
pub fn parse_openlyrics_xml(xml: &str, filename: &str) -> Result<Song, OpenLyricsError> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "song" {
        return Err(OpenLyricsError::NotOpenLyrics);
    }

    if let Some(ns) = root.tag_name().namespace() {
        let valid_ns = ns.eq_ignore_ascii_case(OPENLYRICS_NS_2009)
            || ns.eq_ignore_ascii_case(OPENLYRICS_NS_2008)
            || ns.eq_ignore_ascii_case(OPENLYRICS_NS_SHORT)
            || ns.starts_with("http://openlyrics.info/");
        if !valid_ns {
            return Err(OpenLyricsError::NotOpenLyrics);
        }
    } else if child_by_name(root, "properties").is_none() && child_by_name(root, "lyrics").is_none()
    {
        return Err(OpenLyricsError::NotOpenLyrics);
    }

    let properties = child_by_name(root, "properties");
    let lyrics = child_by_name(root, "lyrics");
    if properties.is_none() && lyrics.is_none() {
        return Err(OpenLyricsError::NotOpenLyrics);
    }

    let default_language = detect_default_language(root, properties, lyrics);
    let mut languages: BTreeMap<String, LanguageLayer> = BTreeMap::new();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut custom_fields: BTreeMap<String, String> = BTreeMap::new();

    if let Some(notation) = attr_trimmed(root, "chordNotation") {
        custom_fields.insert("openlyrics_chord_notation".to_owned(), notation);
    }
    if let Some(created_in) = attr_trimmed(root, "createdIn") {
        custom_fields.insert("openlyrics_created_in".to_owned(), created_in);
    }
    if let Some(modified_in) = attr_trimmed(root, "modifiedIn") {
        custom_fields.insert("openlyrics_modified_in".to_owned(), modified_in);
    }

    let modified_date = attr_trimmed(root, "modifiedDate")
        .map(|raw| normalize_openlyrics_timestamp(&raw))
        .unwrap_or_default();

    // Parse <properties> according to OpenLyrics 0.8 / 0.9 spec
    if let Some(props) = properties {
        parse_titles(props, &default_language, &mut languages);
        parse_authors(props, &mut metadata.credits);

        if let Some(publisher) = child_text_trimmed(props, "publisher") {
            metadata.credits.push(Credit {
                role: "publisher".to_owned(),
                name: publisher,
                language: None,
            });
        }
        if let Some(copyright) = child_text_trimmed(props, "copyright") {
            metadata.copyright = copyright;
        }
        if let Some(ccli) = child_text_trimmed(props, "ccliNo") {
            metadata.legal_refs.push(LegalRef {
                scheme: "CCLI".to_owned(),
                value: ccli,
            });
        }
        // Official v0.8/0.9 element is <released>; v0.7 used <releaseDate>.
        if let Some(released) =
            child_text_trimmed(props, "released").or_else(|| child_text_trimmed(props, "releaseDate"))
        {
            metadata.year = released;
        }
        if let Some(tempo) = child_text_trimmed(props, "tempo") {
            musical.bpm = tempo;
        }
        if let Some(key) = child_text_trimmed(props, "key") {
            musical.original_key = key;
        }
        if let Some(time_sig) = child_text_trimmed(props, "timeSignature") {
            musical.time_signature = time_sig;
        }
        if let Some(transposition) = child_text_trimmed(props, "transposition") {
            custom_fields.insert("openlyrics_transposition".to_owned(), transposition);
        }
        if let Some(variant) = child_text_trimmed(props, "variant") {
            let layer = languages.entry(default_language.clone()).or_default();
            if layer.subtitle.is_empty() {
                layer.subtitle = variant;
            } else {
                custom_fields.insert("openlyrics_variant".to_owned(), variant);
            }
        }
        if let Some(order) = child_text_trimmed(props, "verseOrder") {
            musical.default_arrangement = parse_verse_order(&order);
        }
        parse_songbooks(props, &mut metadata.references);
        parse_themes(props, &mut metadata.categories);
        parse_keywords(props, &mut metadata.tags);
        parse_comments(props, &default_language, &mut languages);
    }

    // Fallback: some exporters place <verseOrder> as a direct child of <song>.
    if musical.default_arrangement.is_empty() {
        if let Some(order) = child_text_trimmed(root, "verseOrder") {
            musical.default_arrangement = parse_verse_order(&order);
        }
    }

    // Parse <lyrics> (<verse> and v0.9 <instrument> elements)
    if let Some(lyrics_node) = lyrics {
        parse_lyrics(lyrics_node, &default_language, &mut languages);
    }

    // Ensure default language layer exists and derive fallback arrangement when <verseOrder> was omitted.
    let default_layer = languages.entry(default_language.clone()).or_default();
    if musical.default_arrangement.is_empty() {
        musical.default_arrangement = default_layer
            .sections
            .iter()
            .map(|section| section.id.clone())
            .collect();
    }

    let primary_title = languages
        .get(&default_language)
        .map(|layer| layer.title.as_str())
        .filter(|title| !title.trim().is_empty())
        .or_else(|| {
            languages
                .values()
                .map(|layer| layer.title.as_str())
                .find(|title| !title.trim().is_empty())
        })
        .unwrap_or_else(|| filename_stem(filename))
        .to_owned();

    if languages
        .get(&default_language)
        .is_some_and(|layer| layer.title.trim().is_empty())
        && !primary_title.is_empty()
    {
        languages
            .entry(default_language.clone())
            .or_default()
            .title = primary_title.clone();
    }

    if !filename.trim().is_empty() {
        metadata.external_refs.push(Reference {
            source: "openlyrics_file".to_owned(),
            value: filename.trim().to_owned(),
        });
    }

    metadata.categories = deduplicate_categories(&metadata.categories);

    Ok(Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug: sanitize_slug(&primary_title),
        data_type: "song".to_owned(),
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: (!custom_fields.is_empty()).then_some(custom_fields),
        technical: Technical {
            created_at: modified_date.clone(),
            updated_at: modified_date,
        },
    })
}

fn detect_default_language(
    root: Node<'_, '_>,
    properties: Option<Node<'_, '_>>,
    lyrics: Option<Node<'_, '_>>,
) -> String {
    // 1. Official OpenLyrics 0.9 root xml:lang attribute (or plain lang attribute).
    if let Some(lang) = xml_lang_attr(root).or_else(|| attr_trimmed(root, "lang")) {
        return normalize_lang_code(&lang);
    }

    // 2. <title original="true" lang="..."> or first <title lang="...">.
    if let Some(props) = properties {
        if let Some(titles) = child_by_name(props, "titles") {
            let mut first_lang: Option<String> = None;
            for title in children_by_name(titles, "title") {
                if let Some(lang) = attr_trimmed(title, "lang") {
                    let normalized = normalize_lang_code(&lang);
                    if attr_trimmed(title, "original")
                        .is_some_and(|flag| flag.eq_ignore_ascii_case("true"))
                    {
                        return normalized;
                    }
                    if first_lang.is_none() {
                        first_lang = Some(normalized);
                    }
                }
            }
            if let Some(lang) = first_lang {
                return lang;
            }
        }
    }

    // 3. First <verse lang="..."> inside <lyrics>.
    if let Some(lyrics_node) = lyrics {
        for verse in children_by_name(lyrics_node, "verse") {
            if let Some(lang) = attr_trimmed(verse, "lang") {
                return normalize_lang_code(&lang);
            }
        }
    }

    "en".to_owned()
}

fn parse_titles(
    props: Node<'_, '_>,
    default_language: &str,
    languages: &mut BTreeMap<String, LanguageLayer>,
) {
    let Some(titles) = child_by_name(props, "titles") else {
        return;
    };

    for title_node in children_by_name(titles, "title") {
        let text = collect_plain_text(title_node);
        if text.is_empty() {
            continue;
        }
        let lang = attr_trimmed(title_node, "lang")
            .map(|l| normalize_lang_code(&l))
            .unwrap_or_else(|| default_language.to_owned());
        let is_original = attr_trimmed(title_node, "original")
            .is_some_and(|flag| flag.eq_ignore_ascii_case("true"));
        let is_translit = attr_trimmed(title_node, "translit").is_some();

        let layer = languages.entry(lang).or_default();
        if is_translit {
            push_unique_ci(&mut layer.alt_titles, text);
        } else if layer.title.is_empty() {
            layer.title = text;
        } else if is_original {
            let previous = std::mem::replace(&mut layer.title, text);
            push_unique_ci(&mut layer.alt_titles, previous);
        } else if !layer.title.eq_ignore_ascii_case(&text) {
            push_unique_ci(&mut layer.alt_titles, text);
        }
    }
}

fn parse_authors(props: Node<'_, '_>, credits: &mut Vec<Credit>) {
    let Some(authors) = child_by_name(props, "authors") else {
        return;
    };

    for author in children_by_name(authors, "author") {
        let name = collect_plain_text(author);
        if name.is_empty() {
            continue;
        }
        let role = match attr_trimmed(author, "type")
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("words") => "lyricist".to_owned(),
            Some("music") => "composer".to_owned(),
            Some("translation") => "translator".to_owned(),
            Some("arrangement") => "arranger".to_owned(),
            Some(other) if !other.is_empty() => other.to_owned(),
            _ => "artist".to_owned(),
        };
        let language = attr_trimmed(author, "lang").map(|lang| normalize_lang_code(&lang));
        credits.push(Credit {
            role,
            name,
            language,
        });
    }
}

fn parse_songbooks(props: Node<'_, '_>, references: &mut Vec<Reference>) {
    let Some(songbooks) = child_by_name(props, "songbooks") else {
        return;
    };

    for book in children_by_name(songbooks, "songbook") {
        let source = attr_trimmed(book, "name").unwrap_or_default();
        let value = attr_trimmed(book, "entry").unwrap_or_default();
        if !source.is_empty() || !value.is_empty() {
            references.push(Reference { source, value });
        }
    }
}

fn parse_themes(props: Node<'_, '_>, categories: &mut Vec<String>) {
    let Some(themes) = child_by_name(props, "themes") else {
        return;
    };

    for theme in children_by_name(themes, "theme") {
        let text = collect_plain_text(theme);
        if !text.is_empty() {
            categories.push(text);
        }
    }
}

fn parse_keywords(props: Node<'_, '_>, tags: &mut Vec<String>) {
    let Some(keywords_text) = child_text_trimmed(props, "keywords") else {
        return;
    };
    let parts: Vec<&str> = if keywords_text.contains(',') || keywords_text.contains(';') {
        keywords_text.split([',', ';']).collect()
    } else {
        keywords_text.split_whitespace().collect()
    };
    for part in parts {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            push_unique_ci(tags, trimmed.to_owned());
        }
    }
}

fn parse_comments(
    props: Node<'_, '_>,
    default_language: &str,
    languages: &mut BTreeMap<String, LanguageLayer>,
) {
    let Some(comments) = child_by_name(props, "comments") else {
        return;
    };
    let collected: Vec<String> = children_by_name(comments, "comment")
        .map(collect_plain_text)
        .filter(|text| !text.is_empty())
        .collect();
    if !collected.is_empty() {
        let layer = languages.entry(default_language.to_owned()).or_default();
        if layer.notes.is_empty() {
            layer.notes = collected.join("\n");
        } else {
            layer.notes.push('\n');
            layer.notes.push_str(&collected.join("\n"));
        }
    }
}

fn parse_verse_order(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(|token| token.trim().to_ascii_lowercase())
        .filter(|token| !token.is_empty())
        .collect()
}

fn parse_lyrics(
    lyrics_node: Node<'_, '_>,
    default_language: &str,
    languages: &mut BTreeMap<String, LanguageLayer>,
) {
    let mut unnamed_index = 1usize;

    for child in lyrics_node.children().filter(Node::is_element) {
        let tag = child.tag_name().name();
        if tag != "verse" && tag != "instrument" {
            continue;
        }

        let is_instrument = tag == "instrument";
        let raw_name = attr_trimmed(child, "name").unwrap_or_else(|| {
            let fallback = if is_instrument {
                format!("i{unnamed_index}")
            } else {
                format!("v{unnamed_index}")
            };
            unnamed_index += 1;
            fallback
        });
        let section_id = raw_name.to_ascii_lowercase();
        let (section_type, label) = classify_openlyrics_section(&raw_name, is_instrument);

        let lang = attr_trimmed(child, "lang")
            .map(|l| normalize_lang_code(&l))
            .unwrap_or_else(|| default_language.to_owned());

        // Skip transliteration-only duplicate verses if the same language already has this section ID.
        let is_translit = attr_trimmed(child, "translit").is_some();
        if is_translit
            && languages
                .get(&lang)
                .is_some_and(|layer| layer.sections.iter().any(|s| s.id == section_id))
        {
            continue;
        }

        let chordpro = render_section_body(child, is_instrument);
        let layer = languages.entry(lang).or_default();
        if let Some(existing) = layer.sections.iter_mut().find(|s| s.id == section_id) {
            if !chordpro.is_empty() {
                if !existing.chordpro.is_empty() {
                    existing.chordpro.push_str("\n\n");
                }
                existing.chordpro.push_str(&chordpro);
            }
        } else {
            layer.sections.push(Section {
                id: section_id,
                section_type,
                label,
                chordpro,
            });
        }
    }
}

/// Maps official OpenLyrics section names (`v1`, `c1`, `p1`, `b1`, `e1`, `i1`, `t1`, `o1`)
/// to ProjectorCraft `(section_type, label)` pairs.
fn classify_openlyrics_section(raw_name: &str, is_instrument: bool) -> (String, String) {
    let trimmed = raw_name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let mut chars = lower.chars();
    let prefix = chars.next();
    let suffix = chars.as_str();

    if is_instrument {
        let label = format_section_label("Instrumental", suffix);
        return ("instrumental".to_owned(), label);
    }

    // Official OpenLyrics 0.8/0.9 verse name prefixes:
    // v = Verse, c = Chorus, p = Pre-Chorus, b = Bridge, e = Ending, o = Other, i = Intro, t = Tag.
    let valid_suffix = suffix.is_empty() || suffix.chars().all(|c| c.is_ascii_alphanumeric());
    if valid_suffix {
        match prefix {
            Some('v') => return ("verse".to_owned(), format_section_label("Verse", suffix)),
            Some('c') => return ("chorus".to_owned(), format_section_label("Chorus", suffix)),
            Some('p') => {
                return (
                    "pre_chorus".to_owned(),
                    format_section_label("Pre-Chorus", suffix),
                );
            }
            Some('b') => return ("bridge".to_owned(), format_section_label("Bridge", suffix)),
            Some('e') => return ("ending".to_owned(), format_section_label("Ending", suffix)),
            Some('i') => return ("intro".to_owned(), format_section_label("Intro", suffix)),
            Some('t') => return ("tag".to_owned(), format_section_label("Tag", suffix)),
            Some('o') => return ("custom".to_owned(), format_section_label("Other", suffix)),
            _ => {}
        }
    }

    ("custom".to_owned(), trimmed.to_owned())
}

fn format_section_label(base: &str, suffix: &str) -> String {
    if suffix.is_empty() {
        base.to_owned()
    } else {
        format!("{base} {suffix}")
    }
}

fn render_section_body(section_node: Node<'_, '_>, is_instrument: bool) -> String {
    let mut blocks = Vec::new();

    for lines_node in children_by_name(section_node, "lines") {
        let mut block = String::new();
        let part = attr_trimmed(lines_node, "part");
        let repeat = attr_trimmed(lines_node, "repeat").filter(|r| r != "1");

        // Preserve <lines part="..."> as a ChordPro comment unless the block already starts with a <comment>.
        if let Some(part_name) = part {
            let starts_with_comment = lines_node
                .children()
                .find(|node| {
                    node.is_element()
                        || node.text().is_some_and(|text| !text.trim().is_empty())
                })
                .is_some_and(|first| first.is_element() && first.tag_name().name() == "comment");
            if !starts_with_comment {
                block.push_str(&format!("{{comment: {part_name}}}\n"));
            }
        }

        let rendered_lines = render_lines_children(lines_node, is_instrument);
        if !rendered_lines.is_empty() {
            block.push_str(&rendered_lines);
        }
        if let Some(repeat_count) = repeat {
            if !block.is_empty() {
                block.push(' ');
            }
            block.push_str(&format!("({repeat_count}x)"));
        }

        let trimmed = block.trim();
        if !trimmed.is_empty() {
            blocks.push(trimmed.to_owned());
        }
    }

    // Legacy OpenLyrics v0.7 fallback: direct <line> children under <verse>.
    if blocks.is_empty() {
        let legacy_lines: Vec<String> = children_by_name(section_node, "line")
            .map(|line| render_lines_children(line, is_instrument))
            .filter(|line| !line.is_empty())
            .collect();
        if !legacy_lines.is_empty() {
            blocks.push(legacy_lines.join("\n"));
        }
    }

    blocks.join("\n\n")
}

fn render_lines_children(parent: Node<'_, '_>, is_instrument: bool) -> String {
    let mut lines: Vec<String> = vec![String::new()];
    render_inline_nodes(parent, is_instrument, &mut lines);

    // Clean leading/trailing spaces on every line and drop empty leading/trailing lines.
    let cleaned: Vec<String> = lines
        .into_iter()
        .map(|line| line.trim().to_owned())
        .collect();
    let first = cleaned.iter().position(|line| !line.is_empty());
    let last = cleaned.iter().rposition(|line| !line.is_empty());
    match (first, last) {
        (Some(start), Some(end)) => cleaned[start..=end].join("\n"),
        _ => String::new(),
    }
}

fn render_inline_nodes(parent: Node<'_, '_>, is_instrument: bool, lines: &mut Vec<String>) {
    for child in parent.children() {
        if child.is_text() {
            if let Some(raw) = child.text() {
                push_normalized_text(lines.last_mut().expect("at least one line"), raw);
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }

        match child.tag_name().name() {
            "br" => {
                if let Some(current) = lines.last_mut() {
                    let trimmed_end = current.trim_end().len();
                    current.truncate(trimmed_end);
                }
                lines.push(String::new());
            }
            "chord" => {
                if let Some(symbol) = format_openlyrics_chord(child) {
                    let current = lines.last_mut().expect("at least one line");
                    if is_instrument && !current.is_empty() && !current.ends_with(' ') {
                        current.push(' ');
                    }
                    current.push('[');
                    current.push_str(&symbol);
                    current.push(']');
                }
                // OpenLyrics 0.9 allows <chord> to wrap lyric text as child nodes.
                if child.has_children() {
                    render_inline_nodes(child, is_instrument, lines);
                }
            }
            "tag" => {
                // Formatting tags (<tag name="b">Gott</tag>) preserve inner lyrics and chords.
                render_inline_nodes(child, is_instrument, lines);
            }
            "beat" => {
                // OpenLyrics 0.9 rhythmic beat container inside <lines> or <instrument>.
                let current = lines.last_mut().expect("at least one line");
                if is_instrument && !current.is_empty() && !current.ends_with(' ') {
                    current.push(' ');
                }
                render_inline_nodes(child, is_instrument, lines);
            }
            "comment" => {
                let text = collect_plain_text(child);
                if !text.is_empty() {
                    let current = lines.last_mut().expect("at least one line");
                    if !current.trim().is_empty() {
                        let trimmed_end = current.trim_end().len();
                        current.truncate(trimmed_end);
                        lines.push(String::new());
                    } else {
                        current.clear();
                    }
                    lines
                        .last_mut()
                        .expect("at least one line")
                        .push_str(&format!("{{comment: {text}}}"));
                }
            }
            _ => {
                render_inline_nodes(child, is_instrument, lines);
            }
        }
    }
}

/// Normalizes XML pretty-print whitespace while preserving intentional single spaces
/// between words and inline elements (such as `<tag>` or `<chord>`).
fn push_normalized_text(target: &mut String, raw: &str) {
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space && !target.is_empty() && !target.ends_with(' ') {
                target.push(' ');
            }
            pending_space = false;
            target.push(ch);
        }
    }
    if pending_space && !target.is_empty() && !target.ends_with(' ') {
        target.push(' ');
    }
}

/// Formats an OpenLyrics `<chord>` element into a ChordPro chord symbol.
///
/// Official OpenLyrics 0.9 attributes (`root`, `structure`, `bass`) take precedence over
/// the legacy OpenLyrics 0.8 `name` attribute.
fn format_openlyrics_chord(chord_node: Node<'_, '_>) -> Option<String> {
    if let Some(root) = attr_trimmed(chord_node, "root") {
        let mut symbol = root;
        if let Some(structure) = attr_trimmed(chord_node, "structure") {
            symbol.push_str(map_openlyrics_chord_structure(&structure));
        }
        if let Some(bass) = attr_trimmed(chord_node, "bass") {
            symbol.push('/');
            symbol.push_str(&bass);
        }
        return Some(symbol);
    }

    attr_trimmed(chord_node, "name")
}

fn map_openlyrics_chord_structure(structure: &str) -> &str {
    match structure.trim() {
        "" | "maj" | "major" => "",
        "min" | "minor" => "m",
        "min7" => "m7",
        "min9" => "m9",
        "min11" => "m11",
        "min13" => "m13",
        "minmaj7" => "m(maj7)",
        "dom7" => "7",
        "dom9" => "9",
        "dom11" => "11",
        "dom13" => "13",
        "power" => "5",
        other => other,
    }
}

fn normalize_openlyrics_timestamp(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Strip fractional seconds if present while preserving or appending 'Z' / offset.
    if let Some((date_time, tz)) = split_iso_tz(trimmed) {
        let without_frac = date_time.split('.').next().unwrap_or(date_time);
        if tz.is_empty() {
            format!("{without_frac}Z")
        } else {
            format!("{without_frac}{tz}")
        }
    } else {
        trimmed.to_owned()
    }
}

fn split_iso_tz(s: &str) -> Option<(&str, &str)> {
    let t_pos = s.find('T')?;
    let time_part = &s[t_pos + 1..];
    if let Some(z_pos) = time_part.find(['Z', 'z']) {
        let split = t_pos + 1 + z_pos;
        return Some((&s[..split], "Z"));
    }
    if let Some(sign_pos) = time_part.find(['+', '-']) {
        let split = t_pos + 1 + sign_pos;
        return Some((&s[..split], &s[split..]));
    }
    Some((s, ""))
}

fn xml_lang_attr(node: Node<'_, '_>) -> Option<String> {
    node.attribute((XML_NS, "lang"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn attr_trimmed(node: Node<'_, '_>, name: &str) -> Option<String> {
    node.attribute(name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn child_by_name<'a, 'input>(
    parent: Node<'a, 'input>,
    name: &str,
) -> Option<Node<'a, 'input>> {
    parent
        .children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

fn children_by_name<'a, 'input>(
    parent: Node<'a, 'input>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    parent
        .children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

fn child_text_trimmed(parent: Node<'_, '_>, name: &str) -> Option<String> {
    child_by_name(parent, name)
        .map(collect_plain_text)
        .filter(|text| !text.is_empty())
}

fn collect_plain_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for descendant in node.descendants().filter(Node::is_text) {
        if let Some(text) = descendant.text() {
            push_normalized_text(&mut out, text);
        }
    }
    out.trim().to_owned()
}

fn normalize_lang_code(raw: &str) -> String {
    raw.trim()
        .replace('_', "-")
        .split('-')
        .next()
        .unwrap_or("en")
        .to_ascii_lowercase()
}

fn push_unique_ci(list: &mut Vec<String>, candidate: String) {
    if !list
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&candidate))
    {
        list.push(candidate);
    }
}

fn filename_stem(filename: &str) -> &str {
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    base.strip_suffix(".xml")
        .or_else(|| base.strip_suffix(".XML"))
        .unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYNTHETIC_BILINGUAL_OPENLYRICS: &str = r#"<?xml version='1.0' encoding='UTF-8'?>
<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.8" createdIn="SampleEditor 1.0" modifiedIn="SampleEditor 1.0" modifiedDate="2026-01-15T10:00:00">
  <properties>
    <titles>
      <title lang="de">Morgenlicht über dem Tal</title>
      <title lang="en">Morning Light Over the Valley</title>
    </titles>
    <authors>
      <author type="words">Example Lyricist</author>
      <author type="music">Example Composer</author>
      <author type="translation" lang="en">Example Translator</author>
    </authors>
    <copyright>2026 Example Music Publishing</copyright>
    <ccliNo>1000001</ccliNo>
    <tempo type="bpm">95</tempo>
    <key>F</key>
    <timeSignature>3/4</timeSignature>
    <verseOrder>v1 c1 v2 c1 b1 c1</verseOrder>
    <songbooks>
      <songbook name="Example Hymnal" entry="101"/>
      <songbook name="Sample Songbook 1" entry="42"/>
    </songbooks>
    <themes>
      <theme>Morning</theme>
      <theme>Acoustic</theme>
    </themes>
    <comments>
      <comment>Note: Verse 1 piano only, full band from chorus.</comment>
    </comments>
  </properties>
  <lyrics>
    <verse name="v1" lang="de">
      <lines part="men">
        <chord name="F"/>Helles <tag name="b">Licht</tag> scheint <chord name="C/E"/>über <chord name="Dm"/>uns,<br/>
        <chord name="Bb"/>leise <chord name="F/A"/>weht der <chord name="Gm7"/>Morgen<chord name="C"/>wind.
      </lines>
      <lines part="women">
        <comment>Only upper voices:</comment><br/>
        Ein neuer Tag beginnt im Tal.
      </lines>
    </verse>
    <verse name="v1" lang="en">
      <lines>
        <chord name="F"/>Brightest light shines <chord name="C/E"/>over <chord name="Dm"/>us;<br/>
        <chord name="Bb"/>softly blows the <chord name="F/A"/>mor<chord name="Gm7"/>ning <chord name="C"/>breeze.
      </lines>
    </verse>
    <verse name="c1" lang="de">
      <lines>
        Hoch am Himmel steht die Sonne,<br/>
        klar und weit ist dieser Tag!
      </lines>
      <lines>
        Alle Schatten weichen nun dem Licht!
      </lines>
    </verse>
    <verse name="b1" lang="de">
      <lines>
        Singen wir gemeinsam nun! (2x)
      </lines>
    </verse>
  </lyrics>
</song>"#;

    #[test]
    fn imports_bilingual_openlyrics_with_chords_parts_and_metadata() {
        let songs = import_bytes(
            SYNTHETIC_BILINGUAL_OPENLYRICS.as_bytes(),
            "morning-light.xml",
        )
        .expect("should import bilingual OpenLyrics XML");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Morgenlicht über dem Tal");
        assert_eq!(song.languages["en"].title, "Morning Light Over the Valley");
        assert_eq!(song.metadata.copyright, "2026 Example Music Publishing");
        assert_eq!(song.metadata.legal_refs.len(), 1);
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "1000001");
        assert_eq!(song.musical.bpm, "95");
        assert_eq!(song.musical.original_key, "F");
        assert_eq!(song.musical.time_signature, "3/4");
        assert_eq!(
            song.musical.default_arrangement,
            vec!["v1", "c1", "v2", "c1", "b1", "c1"]
        );
        assert_eq!(song.metadata.references.len(), 2);
        assert_eq!(song.metadata.references[0].source, "Example Hymnal");
        assert_eq!(song.metadata.references[0].value, "101");
        assert_eq!(song.metadata.categories, vec!["Morning", "Acoustic"]);
        assert_eq!(
            song.languages["de"].notes,
            "Note: Verse 1 piano only, full band from chorus."
        );
        assert_eq!(song.technical.updated_at, "2026-01-15T10:00:00Z");

        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "lyricist" && c.name == "Example Lyricist"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "composer" && c.name == "Example Composer"));
        assert!(song.metadata.credits.iter().any(|c| {
            c.role == "translator"
                && c.name == "Example Translator"
                && c.language.as_deref() == Some("en")
        }));

        let de_v1 = &song.languages["de"].sections[0];
        assert_eq!(de_v1.id, "v1");
        assert_eq!(de_v1.section_type, "verse");
        assert!(de_v1
            .chordpro
            .contains("[F]Helles Licht scheint [C/E]über [Dm]uns,"));
        assert!(de_v1
            .chordpro
            .contains("[Bb]leise [F/A]weht der [Gm7]Morgen[C]wind."));
        assert!(de_v1.chordpro.contains("{comment: men}"));
        assert!(de_v1.chordpro.contains("{comment: Only upper voices:}"));
        assert!(de_v1.chordpro.contains("\n\n"));

        let en_v1 = &song.languages["en"].sections[0];
        assert_eq!(en_v1.id, "v1");
        assert!(en_v1
            .chordpro
            .contains("[F]Brightest light shines [C/E]over [Dm]us;"));
        assert!(en_v1
            .chordpro
            .contains("[Bb]softly blows the [F/A]mor[Gm7]ning [C]breeze."));

        let de_c1 = &song.languages["de"].sections[1];
        assert_eq!(de_c1.id, "c1");
        assert_eq!(de_c1.section_type, "chorus");
        assert_eq!(
            de_c1.chordpro,
            "Hoch am Himmel steht die Sonne,\nklar und weit ist dieser Tag!\n\nAlle Schatten weichen nun dem Licht!"
        );

        let de_b1 = &song.languages["de"].sections[2];
        assert_eq!(de_b1.id, "b1");
        assert_eq!(de_b1.section_type, "bridge");
    }

    #[test]
    fn imports_official_openlyrics_09_spec_chords_instruments_and_properties() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.9" xml:lang="en-US" chordNotation="english" modifiedDate="2026-02-20T14:30:15.456Z">
  <properties>
    <titles>
      <title>Golden Horizon</title>
      <title>Daybreak Song</title>
    </titles>
    <authors>
      <author type="words">Sample Writer</author>
      <author type="arrangement">Studio Band</author>
    </authors>
    <publisher>Example Publishing</publisher>
    <released>2024</released>
    <variant>Acoustic Arrangement</variant>
    <keywords>morning, acoustic, sample</keywords>
    <transposition>2</transposition>
    <verseOrder>i1 v1 o1</verseOrder>
  </properties>
  <lyrics>
    <instrument name="i1">
      <lines>
        <beat><chord root="G" structure="maj"/></beat>
        <beat><chord root="C" structure="maj7" bass="E"/></beat>
        <beat><chord root="D" structure="dom7"/></beat>
      </lines>
    </instrument>
    <verse name="v1">
      <lines repeat="2">
        <chord root="G" structure="maj">Golden</chord> <chord root="E" structure="min7"/>light
      </lines>
    </verse>
    <verse name="o1">
      <lines>Spoken closing line</lines>
    </verse>
  </lyrics>
</song>"#;

        let song = parse_openlyrics_xml(xml, "golden_horizon.xml").expect("parse v0.9 spec");
        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Golden Horizon");
        assert_eq!(song.languages["en"].alt_titles, vec!["Daybreak Song"]);
        assert_eq!(song.languages["en"].subtitle, "Acoustic Arrangement");
        assert_eq!(song.metadata.year, "2024");
        assert_eq!(song.metadata.tags, vec!["morning", "acoustic", "sample"]);
        assert_eq!(song.technical.updated_at, "2026-02-20T14:30:15Z");
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "publisher" && c.name == "Example Publishing"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "arranger" && c.name == "Studio Band"));

        let sections = &song.languages["en"].sections;
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].id, "i1");
        assert_eq!(sections[0].section_type, "instrumental");
        assert_eq!(sections[0].chordpro, "[G] [Cmaj7/E] [D7]");

        assert_eq!(sections[1].id, "v1");
        assert_eq!(sections[1].chordpro, "[G]Golden [Em7]light (2x)");

        // Official OpenLyrics spec: 'o' prefix means "Other", not "Outro"
        assert_eq!(sections[2].id, "o1");
        assert_eq!(sections[2].section_type, "custom");
        assert_eq!(sections[2].label, "Other 1");
    }

    #[test]
    fn rejects_non_openlyrics_xml_cleanly() {
        let html = "<html><body>Not a song</body></html>";
        assert!(matches!(
            parse_openlyrics_xml(html, "page.xml"),
            Err(OpenLyricsError::NotOpenLyrics)
        ));

        let other_ns = r#"<song xmlns="http://example.com/other"><lyrics/></song>"#;
        assert!(matches!(
            parse_openlyrics_xml(other_ns, "other.xml"),
            Err(OpenLyricsError::NotOpenLyrics)
        ));
    }
}
