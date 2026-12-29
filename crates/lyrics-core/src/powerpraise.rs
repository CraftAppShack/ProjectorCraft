//! Pure-Rust **PowerPraise 3 (`.ppl`)** XML song importer.
//!
//! Supports the PowerPraise 3 XML song format (also supported by OpenLP, WordsLive, and
//! PraiseBase Presenter):
//! - `<ppl version="3.0">` root element (rejects non-XML / legacy binary `.ppl` cleanly).
//! - `<general>`: `<title>`, `<category>`, `<language>`, plus optional `<author>`,
//!   `<copyright>`, `<ccli>` elements.
//! - `<songtext>`: `<part caption="...">` sections containing `<slide>` elements with
//!   `<line>` lyric lines and optional `<translation>` lines (imported cleanly as a second
//!   [`LanguageLayer`] sharing identical section IDs when present).
//! - `<order>`: `<item>` presentation order mapped to `musical.default_arrangement` by
//!   matching part captions.
//! - `<information>`: `<copyright><text><line>` and `<source><text><line>` (songbook /
//!   hymnal references).
//! - Ignores visual `<formatting>` tags (fonts, colors, backgrounds, alignment).

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use roxmltree::{Document, Node};
use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, sanitize_slug,
};

/// Errors produced when importing a PowerPraise (`.ppl`) song file.
#[derive(Debug)]
pub enum PowerPraiseError {
    NotPowerPraise,
    BinaryLegacyUnsupported,
    InvalidXml(String),
    EmptyLyrics,
}

impl fmt::Display for PowerPraiseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPowerPraise => {
                write!(f, "Input is not a valid PowerPraise 3 (.ppl) XML song file")
            }
            Self::BinaryLegacyUnsupported => write!(
                f,
                "Legacy binary PowerPraise (< v3) .ppl files are not supported; please export as PowerPraise 3 XML (.ppl)"
            ),
            Self::InvalidXml(msg) => write!(f, "Invalid PowerPraise XML: {msg}"),
            Self::EmptyLyrics => write!(f, "PowerPraise song contains no lyric lines"),
        }
    }
}

impl std::error::Error for PowerPraiseError {}

/// Imports a PowerPraise 3 (`.ppl`) XML song file from raw bytes into a ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, PowerPraiseError> {
    if bytes.is_empty() || bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"MThd") {
        return Err(PowerPraiseError::NotPowerPraise);
    }

    let raw = decode_utf8_or_cp1252(bytes);
    let trimmed = raw.trim_start();
    if !trimmed.starts_with('<') {
        if filename.to_ascii_lowercase().ends_with(".ppl") {
            return Err(PowerPraiseError::BinaryLegacyUnsupported);
        }
        return Err(PowerPraiseError::NotPowerPraise);
    }

    let doc = Document::parse(&raw).map_err(|e| PowerPraiseError::InvalidXml(e.to_string()))?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("ppl") {
        return Err(PowerPraiseError::NotPowerPraise);
    }

    let song = parse_ppl_document(root, filename)?;
    Ok(vec![song])
}

fn parse_ppl_document(root: Node<'_, '_>, filename: &str) -> Result<Song, PowerPraiseError> {
    let mut title = String::new();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut explicit_lang: Option<String> = None;

    // 1. `<general>` metadata
    if let Some(general) = child_by_name_ci(root, "general") {
        if let Some(v) = child_text_trimmed(general, "title") {
            title = v;
        }
        if let Some(v) = child_text_trimmed(general, "category") {
            for cat in v.split([',', ';']) {
                let cleaned = cat.trim();
                if !cleaned.is_empty()
                    && !metadata
                        .categories
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(cleaned))
                {
                    metadata.categories.push(cleaned.to_owned());
                }
            }
        }
        if let Some(v) = child_text_trimmed(general, "language") {
            explicit_lang = normalize_language_name(&v);
        }
        if let Some(v) = child_text_trimmed(general, "author") {
            for name in v.split([';', '\n']) {
                push_credit(&mut metadata.credits, "author", name);
            }
        }
        if let Some(v) = child_text_trimmed(general, "copyright") {
            metadata.copyright = strip_leading_copyright_symbol(&v);
        }
        if let Some(v) = child_text_trimmed(general, "ccli") {
            let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                metadata.legal_refs.push(LegalRef {
                    scheme: "CCLI".to_owned(),
                    value: digits,
                });
            }
        }
    }

    // 2. `<information>` copyright & source (hymnal / songbook) blocks
    if let Some(info) = child_by_name_ci(root, "information") {
        if let Some(cp_node) = child_by_name_ci(info, "copyright") {
            let cp_lines = collect_info_text_lines(cp_node);
            if !cp_lines.is_empty() {
                let mut joined_cp = Vec::new();
                for line in cp_lines {
                    let lower = line.to_ascii_lowercase();
                    if lower.contains("ccli") {
                        let digits: String = line.chars().filter(|c| c.is_ascii_digit()).collect();
                        if !digits.is_empty()
                            && !metadata
                                .legal_refs
                                .iter()
                                .any(|r| r.scheme.eq_ignore_ascii_case("CCLI"))
                        {
                            metadata.legal_refs.push(LegalRef {
                                scheme: "CCLI".to_owned(),
                                value: digits,
                            });
                            continue;
                        }
                    }
                    joined_cp.push(strip_leading_copyright_symbol(&line));
                }
                let cp_text = joined_cp
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ");
                if metadata.copyright.is_empty() && !cp_text.is_empty() {
                    metadata.copyright = cp_text;
                }
            }
        }

        if let Some(src_node) = child_by_name_ci(info, "source") {
            for line in collect_info_text_lines(src_node) {
                if !line.is_empty() {
                    metadata.external_refs.push(Reference {
                        source: "PowerPraise Source".to_owned(),
                        value: line,
                    });
                }
            }
        }
    }

    // 3. `<songtext>` -> `<part caption="...">` -> `<slide>` -> `<line>` + optional `<translation>`
    let mut main_sections: Vec<Section> = Vec::new();
    let mut trans_sections: Vec<Section> = Vec::new();
    let mut has_translation = false;
    let mut caption_to_id: HashMap<String, String> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    if let Some(songtext) = child_by_name_ci(root, "songtext") {
        for part in songtext
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("part"))
        {
            let caption = part
                .attribute("caption")
                .or_else(|| part.attribute("name"))
                .unwrap_or("")
                .trim();

            let mut main_slides: Vec<String> = Vec::new();
            let mut trans_slides: Vec<String> = Vec::new();

            for slide in part
                .children()
                .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("slide"))
            {
                let mut slide_main_lines: Vec<String> = Vec::new();
                let mut slide_trans_lines: Vec<String> = Vec::new();

                for child in slide.children().filter(Node::is_element) {
                    let tag = child.tag_name().name().to_ascii_lowercase();
                    if tag == "line" {
                        let text = collect_element_text(child).trim().to_owned();
                        if !text.is_empty() {
                            slide_main_lines.push(text);
                        }
                    } else if tag == "translation" {
                        let text = collect_element_text(child).trim().to_owned();
                        if !text.is_empty() {
                            slide_trans_lines.push(text);
                        }
                    }
                }

                if !slide_main_lines.is_empty() {
                    main_slides.push(slide_main_lines.join("\n"));
                }
                if !slide_trans_lines.is_empty() {
                    has_translation = true;
                    trans_slides.push(slide_trans_lines.join("\n"));
                }
            }

            // Fallback: some variants place `<line>` directly inside `<part>`
            if main_slides.is_empty() {
                let direct_lines: Vec<String> = part
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("line"))
                    .map(|n| collect_element_text(n).trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !direct_lines.is_empty() {
                    main_slides.push(direct_lines.join("\n"));
                }
            }

            if main_slides.is_empty() && trans_slides.is_empty() {
                continue;
            }

            let (sec_type, label) = classify_part_caption(caption, &mut type_counters);
            let id = next_section_id(&sec_type, &mut type_counters);

            if !caption.is_empty() {
                caption_to_id
                    .entry(caption.to_ascii_lowercase())
                    .or_insert_with(|| id.clone());
            }

            main_sections.push(Section {
                id: id.clone(),
                section_type: sec_type.clone(),
                label: label.clone(),
                chordpro: main_slides.join("\n\n"),
            });
            trans_sections.push(Section {
                id,
                section_type: sec_type,
                label,
                chordpro: trans_slides.join("\n\n"),
            });
        }
    }

    if main_sections.is_empty() {
        return Err(PowerPraiseError::EmptyLyrics);
    }

    // 4. `<order><item>...</item></order>` -> `musical.default_arrangement`
    let mut arrangement: Vec<String> = Vec::new();
    if let Some(order_node) = child_by_name_ci(root, "order") {
        for item in order_node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("item"))
        {
            let name = collect_element_text(item).trim().to_ascii_lowercase();
            if let Some(sec_id) = caption_to_id.get(&name) {
                arrangement.push(sec_id.clone());
            }
        }
    }
    if arrangement.is_empty() {
        arrangement = main_sections.iter().map(|s| s.id.clone()).collect();
    }
    musical.default_arrangement = arrangement;

    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

    let main_sample = format!(
        "{title}\n{}",
        main_sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let default_language = explicit_lang.unwrap_or_else(|| detect_language(&main_sample));
    let slug = sanitize_slug(&title);

    let mut languages = BTreeMap::new();
    languages.insert(
        default_language.clone(),
        LanguageLayer {
            title: title.clone(),
            subtitle: String::new(),
            alt_titles: Vec::new(),
            notes: String::new(),
            copyright: String::new(),
            sections: main_sections,
        },
    );

    if has_translation {
        let trans_sample = trans_sections
            .iter()
            .map(|s| s.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let mut trans_lang = detect_language(&trans_sample);
        if trans_lang == default_language {
            trans_lang = if default_language == "de" {
                "en".to_owned()
            } else {
                "de".to_owned()
            };
        }
        languages.insert(
            trans_lang,
            LanguageLayer {
                title,
                subtitle: String::new(),
                alt_titles: Vec::new(),
                notes: String::new(),
                copyright: String::new(),
                sections: trans_sections,
            },
        );
    }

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

fn collect_info_text_lines(parent: Node<'_, '_>) -> Vec<String> {
    let container = child_by_name_ci(parent, "text").unwrap_or(parent);
    let lines: Vec<String> = container
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("line"))
        .map(|n| collect_element_text(n).trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if !lines.is_empty() {
        return lines;
    }
    let fallback = collect_element_text(container).trim().to_owned();
    if fallback.is_empty() {
        Vec::new()
    } else {
        vec![fallback]
    }
}

fn classify_part_caption(
    caption: &str,
    counters: &mut BTreeMap<String, usize>,
) -> (String, String) {
    let trimmed = caption.trim();
    if trimmed.is_empty() {
        let next_v = counters.get("v").copied().unwrap_or(0) + 1;
        return ("verse".to_owned(), format!("Verse {next_v}"));
    }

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
        ("vers", "verse", "Verse"),
        ("verse", "verse", "Verse"),
        ("strophe", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
        ("schluss", "ending", "Ending"),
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

    ("verse".to_owned(), trimmed.to_owned())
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

fn normalize_language_name(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "de" | "deu" | "ger" | "deutsch" | "german" => Some("de".to_owned()),
        "en" | "eng" | "english" | "englisch" => Some("en".to_owned()),
        "fr" | "fra" | "fre" | "french" | "französisch" | "français" => Some("fr".to_owned()),
        "it" | "ita" | "italian" | "italienisch" | "italiano" => Some("it".to_owned()),
        "es" | "spa" | "spanish" | "spanisch" | "español" => Some("es".to_owned()),
        other => {
            let base = other.split(['-', '_']).next().unwrap_or("");
            if base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic()) {
                Some(base.to_owned())
            } else {
                None
            }
        }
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
    let text = collect_element_text(child);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn collect_element_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for desc in node.descendants().filter(Node::is_text) {
        if let Some(t) = desc.text() {
            out.push_str(t);
        }
    }
    out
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

    #[test]
    fn imports_powerpraise_3_xml_with_order_copyright_source_and_bilingual_translation() {
        let ppl = r#"<?xml version="1.0" encoding="UTF-8"?>
<ppl version="3.0">
  <general>
    <title>Morgenlicht im Tal</title>
    <category>Lobpreis, Gemeinde</category>
    <language>Deutsch</language>
  </general>
  <songtext>
    <part caption="Strophe 1">
      <slide mainsize="26">
        <line>Leise zieht der Morgen auf</line>
        <line>Und dein Licht erfüllt das Haus</line>
        <translation>Quietly the morning dawns</translation>
        <translation>And your light fills all the house</translation>
      </slide>
    </part>
    <part caption="Refrain">
      <slide mainsize="26">
        <line>Herr, wir loben dich allein</line>
        <translation>Lord, we praise your name alone</translation>
      </slide>
    </part>
    <part caption="Strophe 2">
      <slide mainsize="26">
        <line>Friede kehrt in Herzen ein</line>
        <translation>Peace returns to every heart</translation>
      </slide>
    </part>
  </songtext>
  <order>
    <item>Strophe 1</item>
    <item>Refrain</item>
    <item>Strophe 2</item>
    <item>Refrain</item>
  </order>
  <information>
    <copyright>
      <position>bottom</position>
      <text>
        <line>© 2026 Muster-Verlag</line>
        <line>CCLI 9876543</line>
      </text>
    </copyright>
    <source>
      <position>top</position>
      <text>
        <line>Liederbuch #42</line>
      </text>
    </source>
  </information>
</ppl>"#;

        let songs = import_bytes(ppl.as_bytes(), "morgenlicht.ppl").expect("parse PowerPraise XML");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.languages["de"].title, "Morgenlicht im Tal");
        assert!(song.metadata.categories.iter().any(|c| c == "Lobpreis"));
        assert_eq!(song.metadata.copyright, "2026 Muster-Verlag");
        assert!(song
            .metadata
            .legal_refs
            .iter()
            .any(|r| r.scheme == "CCLI" && r.value == "9876543"));
        assert!(song
            .metadata
            .external_refs
            .iter()
            .any(|r| r.value == "Liederbuch #42"));

        assert_eq!(song.musical.default_arrangement, vec!["v1", "r1", "v2", "r1"]);
        assert_eq!(song.languages["de"].sections.len(), 3);
        assert_eq!(song.languages["de"].sections[1].section_type, "refrain");

        // Bilingual translation layer created with matching section IDs
        assert!(song.languages.contains_key("en"));
        assert_eq!(song.languages["en"].sections[0].id, "v1");
        assert_eq!(
            song.languages["en"].sections[0].chordpro,
            "Quietly the morning dawns\nAnd your light fills all the house"
        );
    }

    #[test]
    fn rejects_non_powerpraise_xml_and_binary_legacy_ppl() {
        assert!(matches!(
            import_bytes(b"<song><title>OpenSong</title></song>", "song.xml"),
            Err(PowerPraiseError::NotPowerPraise)
        ));
        assert!(matches!(
            import_bytes(b"\x00\x01\x02BINARY_LEGACY_PPL", "old.ppl"),
            Err(PowerPraiseError::BinaryLegacyUnsupported)
        ));
    }
}
