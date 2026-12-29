use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use thiserror::Error;
use uuid::Uuid;
use zip::ZipArchive;

use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Section, Song,
    Technical, deduplicate_categories, sanitize_slug,
};
use crate::rtf;

const MAX_BUNDLE_XML_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ProPresenterError {
    #[error("Invalid ProPresenter XML syntax: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("Could not read ProPresenter bundle archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("ProPresenter bundle contains no valid .pro5/.pro6 presentation files")]
    EmptyBundle,
    #[error("Input is not a ProPresenter 5/6 (<RVPresentationDocument>) file")]
    NotProPresenter,
}

/// Imports a **ProPresenter 5 or 6** presentation file (`.pro5`, `.pro6`) or a zipped bundle
/// (`.pro5x`, `.pro6x`).
///
/// Supports both ProPresenter XML dialects:
/// - **ProPresenter 6 (`.pro6`)**: `<RVPresentationDocument>` with `<RVSlideGrouping>`,
///   `<RVDisplaySlide>`, `<RVTextElement>`, child `<NSString rvXMLIvarName="PlainText|RTFData">`
///   (Base64-encoded), and `<RVSongArrangement>` (`selectedArrangementID` + `groupIDs`).
/// - **ProPresenter 5 (`.pro5`)**: `<RVPresentationDocument>` with Base64-encoded `RTFData` /
///   `PlainText` attributes directly on `<RVTextElement>` and `<RVSlideGrouping>` / `<RVSongArrangement>`.
/// - Reuses [`crate::rtf::extract_plain_text`] to cleanly decode Base64-encoded RTF payloads
///   (ANSI/Windows-1252, MacRoman, Unicode `\uN`).
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, ProPresenterError> {
    if is_zip_bundle(input, filename) {
        return import_bundle_bytes(input);
    }
    let text = decode_utf8_or_cp1252(input);
    let song = parse_propresenter_xml(&text, filename)?;
    Ok(vec![song])
}

fn is_zip_bundle(input: &[u8], filename: &str) -> bool {
    let has_zip_magic = input.starts_with(b"PK\x03\x04")
        || input.starts_with(b"PK\x05\x06")
        || input.starts_with(b"PK\x07\x08");
    if has_zip_magic {
        return true;
    }
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".pro5x") || lower.ends_with(".pro6x") || lower.ends_with(".zip")
}

/// Extracts and parses all `.pro5`/`.pro6` presentation XML files from a `.pro5x`/`.pro6x` bundle.
pub fn import_bundle_bytes(input: &[u8]) -> Result<Vec<Song>, ProPresenterError> {
    let mut archive = ZipArchive::new(Cursor::new(input))?;
    let mut candidates: Vec<(String, usize)> = Vec::new();

    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if entry.is_dir() || entry.size() == 0 || entry.size() > MAX_BUNDLE_XML_BYTES {
            continue;
        }
        let path = entry.name().replace('\\', "/");
        if path.contains("__MACOSX/")
            || path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.starts_with('.'))
        {
            continue;
        }
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".pro5") || lower.ends_with(".pro6") || lower.ends_with(".xml") {
            candidates.push((path, i));
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    let mut songs = Vec::new();
    for (path, index) in candidates {
        let mut entry = archive.by_index(index)?;
        let mut bytes = Vec::with_capacity(entry.size().min(65536) as usize);
        if entry.read_to_end(&mut bytes).is_err() || bytes.contains(&0) {
            continue;
        }
        let text = decode_utf8_or_cp1252(&bytes);
        let file_name = path.rsplit('/').next().unwrap_or(&path);
        if let Ok(song) = parse_propresenter_xml(&text, file_name) {
            songs.push(song);
        }
    }

    if songs.is_empty() {
        return Err(ProPresenterError::EmptyBundle);
    }
    Ok(songs)
}

/// Parses a ProPresenter 5/6 `<RVPresentationDocument>` XML string into a ProjectorCraft [`Song`].
pub fn parse_propresenter_xml(xml: &str, filename: &str) -> Result<Song, ProPresenterError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() || !trimmed.contains('<') {
        return Err(ProPresenterError::NotProPresenter);
    }

    let sanitized_storage: String;
    let doc = match Document::parse(trimmed) {
        Ok(doc) => doc,
        Err(first_err) => {
            sanitized_storage = escape_bare_ampersands(trimmed);
            match Document::parse(&sanitized_storage) {
                Ok(doc) => doc,
                Err(_) => return Err(ProPresenterError::XmlParse(first_err)),
            }
        }
    };

    let root = doc.root_element();
    if !root
        .tag_name()
        .name()
        .eq_ignore_ascii_case("RVPresentationDocument")
    {
        return Err(ProPresenterError::NotProPresenter);
    }

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();

    let title = attr_ci(root, "CCLISongTitle")
        .or_else(|| attr_ci(root, "title"))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback_title_from_filename(filename));

    if let Some(authors) = attr_ci(root, "CCLIAuthor") {
        for name in split_authors(authors) {
            push_credit(&mut metadata.credits, "author", &name);
        }
    }
    if let Some(artists) = attr_ci(root, "CCLIArtistCredits") {
        for name in split_authors(artists) {
            push_credit(&mut metadata.credits, "artist", &name);
        }
    }
    let publisher = attr_ci(root, "CCLIPublisher").map(str::to_owned);
    if let Some(ref pub_name) = publisher {
        push_credit(&mut metadata.credits, "publisher", pub_name);
    }

    let copyright_year = attr_ci(root, "CCLICopyrightYear").map(str::to_owned);
    if let Some(ref year) = copyright_year {
        metadata.year = year.clone();
    }

    if let Some(copyright) = attr_ci(root, "CCLICopyrightInfo") {
        metadata.copyright = strip_leading_copyright_symbol(copyright);
    } else if copyright_year.is_some() || publisher.is_some() {
        let combined = [
            copyright_year.as_deref().unwrap_or(""),
            publisher.as_deref().unwrap_or(""),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        metadata.copyright = combined;
    }

    if let Some(ccli_raw) = attr_ci(root, "CCLISongNumber") {
        let ccli = extract_ccli_number(ccli_raw);
        if !ccli.is_empty() {
            metadata.legal_refs.push(LegalRef {
                scheme: "CCLI".to_owned(),
                value: ccli,
            });
        }
    }

    if let Some(category) = attr_ci(root, "category") {
        let lower = category.to_ascii_lowercase();
        if !matches!(lower.as_str(), "presentation" | "song" | "default" | "") {
            metadata.categories = deduplicate_categories(&[category.to_owned()]);
        }
    }

    let notes = attr_ci(root, "notes").unwrap_or("").to_owned();
    let selected_arrangement_id = attr_ci(root, "selectedArrangementID").unwrap_or("");

    // Parse all <RVSlideGrouping> elements into sections.
    let mut sections: Vec<Section> = Vec::new();
    let mut group_uuid_to_section_id: HashMap<String, String> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for group_node in root.descendants().filter(|n| {
        n.is_element()
            && (n.tag_name().name().eq_ignore_ascii_case("RVSlideGrouping")
                || n.tag_name()
                    .name()
                    .eq_ignore_ascii_case("groups-RVSlideGrouping"))
    }) {
        let group_name = attr_ci(group_node, "name")
            .or_else(|| attr_ci(group_node, "groupName"))
            .unwrap_or("");
        let group_uuid = attr_ci(group_node, "uuid").unwrap_or("");

        let mut slide_texts: Vec<String> = Vec::new();
        let mut fallback_slide_label: Option<String> = None;

        for slide_node in group_node.descendants().filter(|n| {
            n.is_element() && n.tag_name().name().eq_ignore_ascii_case("RVDisplaySlide")
        }) {
            if attr_ci(slide_node, "enabled")
                .is_some_and(|v| v.eq_ignore_ascii_case("false") || v == "0")
            {
                continue;
            }
            if fallback_slide_label.is_none() {
                if let Some(label) = attr_ci(slide_node, "label") {
                    fallback_slide_label = Some(label.to_owned());
                }
            }

            let slide_text = extract_slide_text(slide_node);
            if !slide_text.is_empty() {
                slide_texts.push(slide_text);
            }
        }

        if slide_texts.is_empty() {
            continue;
        }

        let effective_name = if !group_name.is_empty() {
            group_name
        } else {
            fallback_slide_label.as_deref().unwrap_or("")
        };

        let (section_type, label) = if effective_name.is_empty() {
            let next_v = type_counters.get("v").copied().unwrap_or(0) + 1;
            ("verse".to_owned(), format!("Verse {next_v}"))
        } else {
            classify_group_name(effective_name)
        };

        let id = next_section_id(&section_type, &mut type_counters);
        if !group_uuid.is_empty() {
            group_uuid_to_section_id.insert(group_uuid.to_ascii_lowercase(), id.clone());
        }

        sections.push(Section {
            id,
            section_type,
            label,
            chordpro: slide_texts.join("\n\n"),
        });
    }

    // Resolve <RVSongArrangement> if present.
    let arrangement = resolve_arrangements(
        root,
        selected_arrangement_id,
        &group_uuid_to_section_id,
        &sections,
    );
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
            subtitle: String::new(),
            alt_titles: Vec::new(),
            notes,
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

fn extract_slide_text(slide_node: Node<'_, '_>) -> String {
    let mut element_texts: Vec<String> = Vec::new();

    for text_el in slide_node
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("RVTextElement"))
    {
        if let Some(text) = extract_text_element_content(text_el) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                element_texts.push(trimmed.to_owned());
            }
        }
    }

    element_texts.join("\n")
}

/// Extracts text from an `<RVTextElement>` across both ProPresenter 6 (child `<NSString
/// rvXMLIvarName="PlainText|RTFData">`) and ProPresenter 5 (`RTFData` / `PlainText` attributes).
fn extract_text_element_content(text_el: Node<'_, '_>) -> Option<String> {
    // 1. ProPresenter 6 child <NSString rvXMLIvarName="PlainText"> (Base64-encoded UTF-8 or plain)
    if let Some(plain_node) = find_ivar_child(text_el, "PlainText") {
        let raw = collect_element_text(plain_node);
        if let Some(decoded) = decode_plain_text_field(&raw) {
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }

    // 2. ProPresenter 6 child <NSString rvXMLIvarName="RTFData"> (Base64-encoded RTF)
    if let Some(rtf_node) = find_ivar_child(text_el, "RTFData") {
        let raw = collect_element_text(rtf_node);
        if let Some(decoded) = decode_rtf_field(&raw) {
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }

    // 3. ProPresenter 5 attribute `PlainText="..."`
    if let Some(plain_attr) = attr_ci(text_el, "PlainText") {
        if let Some(decoded) = decode_plain_text_field(plain_attr) {
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }

    // 4. ProPresenter 5 attribute `RTFData="..."`
    if let Some(rtf_attr) = attr_ci(text_el, "RTFData") {
        if let Some(decoded) = decode_rtf_field(rtf_attr) {
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }

    None
}

fn find_ivar_child<'a, 'input>(
    parent: Node<'a, 'input>,
    ivar_name: &str,
) -> Option<Node<'a, 'input>> {
    parent.children().find(|child| {
        child.is_element()
            && (child.tag_name().name().eq_ignore_ascii_case(ivar_name)
                || attr_ci(*child, "rvXMLIvarName")
                    .is_some_and(|v| v.eq_ignore_ascii_case(ivar_name)))
    })
}

fn decode_plain_text_field(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(decoded_bytes) = decode_base64_lenient(trimmed) {
        if let Ok(utf8) = std::str::from_utf8(&decoded_bytes) {
            // Confirm decoded bytes look like valid text rather than random binary noise.
            if !utf8.contains('\0')
                && utf8
                    .chars()
                    .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
            {
                return Some(utf8.replace("\r\n", "\n").replace('\r', "\n"));
            }
        }
    }
    // Fallback: some exporters write PlainText unencoded directly in XML.
    Some(trimmed.replace("\r\n", "\n").replace('\r', "\n"))
}

fn decode_rtf_field(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Direct unencoded RTF fallback (rare custom exporters).
    if trimmed.starts_with("{\\rtf") || trimmed.starts_with("{\\RTF") {
        return rtf::extract_plain_text(trimmed.as_bytes()).ok();
    }
    let decoded_bytes = decode_base64_lenient(trimmed)?;
    rtf::extract_plain_text(&decoded_bytes).ok()
}

fn resolve_arrangements(
    root: Node<'_, '_>,
    selected_id: &str,
    uuid_to_section_id: &HashMap<String, String>,
    sections: &[Section],
) -> Vec<String> {
    let mut parsed_arrangements: Vec<(String, Vec<String>)> = Vec::new();

    for arr_node in root.descendants().filter(|n| {
        n.is_element() && n.tag_name().name().eq_ignore_ascii_case("RVSongArrangement")
    }) {
        let arr_uuid = attr_ci(arr_node, "uuid").unwrap_or("").to_owned();
        let mut group_ids: Vec<String> = Vec::new();

        for id_node in arr_node
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("NSString"))
        {
            let raw_guid = collect_element_text(id_node);
            let cleaned = raw_guid.trim().to_ascii_lowercase();
            if let Some(sec_id) = uuid_to_section_id.get(&cleaned) {
                group_ids.push(sec_id.clone());
            }
        }

        if !group_ids.is_empty() {
            parsed_arrangements.push((arr_uuid, group_ids));
        }
    }

    if !selected_id.is_empty() {
        if let Some((_, ids)) = parsed_arrangements
            .iter()
            .find(|(uuid, _)| uuid.eq_ignore_ascii_case(selected_id))
        {
            return ids.clone();
        }
    }

    if let Some((_, first_ids)) = parsed_arrangements.first() {
        return first_ids.clone();
    }

    sections.iter().map(|s| s.id.clone()).collect()
}

fn classify_group_name(raw: &str) -> (String, String) {
    let normalized = raw.trim().to_ascii_lowercase();
    const PREFIXES: &[(&str, &str, &str)] = &[
        ("pre-chorus", "pre_chorus", "Pre-Chorus"),
        ("prechorus", "pre_chorus", "Pre-Chorus"),
        ("pre chorus", "pre_chorus", "Pre-Chorus"),
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("postchorus", "post_chorus", "Post-Chorus"),
        ("post chorus", "post_chorus", "Post-Chorus"),
        ("instrumental", "instrumental", "Instrumental"),
        ("zwischenspiel", "instrumental", "Instrumental"),
        ("interlude", "instrumental", "Instrumental"),
        ("strophe", "verse", "Verse"),
        ("refrain", "refrain", "Refrain"),
        ("schluss", "ending", "Ending"),
        ("chorus", "chorus", "Chorus"),
        ("bridge", "bridge", "Bridge"),
        ("brücke", "bridge", "Bridge"),
        ("ending", "ending", "Ending"),
        ("verse", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
        ("vers", "verse", "Verse"),
        ("coda", "coda", "Coda"),
        ("tag", "tag", "Tag"),
        ("solo", "instrumental", "Instrumental"),
    ];

    for &(prefix, section_type, base_label) in PREFIXES {
        if let Some(rest) = normalized.strip_prefix(prefix) {
            if rest.is_empty()
                || rest.starts_with([' ', '-', '#'])
                || rest.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                let suffix = rest.trim_start_matches([' ', '-', '#']).trim();
                let label = if suffix.is_empty() {
                    base_label.to_owned()
                } else {
                    format!("{base_label} {}", suffix.to_ascii_uppercase())
                };
                return (section_type.to_owned(), label);
            }
        }
    }

    ("other".to_owned(), raw.trim().to_owned())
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
        "instrumental" => "inst",
        _ => "s",
    };
    let count = counters.entry(prefix.to_owned()).or_insert(0);
    *count += 1;
    format!("{prefix}{count}")
}

fn attr_ci<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attr| attr.name().eq_ignore_ascii_case(name))
        .map(|attr| attr.value().trim())
        .filter(|v| !v.is_empty())
}

fn collect_element_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for descendant in node.descendants().filter(Node::is_text) {
        if let Some(text) = descendant.text() {
            out.push_str(text);
        }
    }
    out
}

/// Pure-Rust Base64 decoder tolerating whitespace and omitted trailing `=` padding.
fn decode_base64_lenient(input: &str) -> Option<Vec<u8>> {
    let filtered: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if filtered.is_empty() {
        return None;
    }

    let mut out = Vec::with_capacity(filtered.len() * 3 / 4);
    let mut chunk = [0u8; 4];
    let mut count = 0usize;
    let mut saw_pad = false;

    for &b in &filtered {
        if b == b'=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            return None;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        chunk[count] = val;
        count += 1;
        if count == 4 {
            out.push((chunk[0] << 2) | (chunk[1] >> 4));
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
            out.push((chunk[2] << 6) | chunk[3]);
            count = 0;
        }
    }

    match count {
        0 => Some(out),
        1 => None,
        2 => {
            out.push((chunk[0] << 2) | (chunk[1] >> 4));
            Some(out)
        }
        3 => {
            out.push((chunk[0] << 2) | (chunk[1] >> 4));
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
            Some(out)
        }
        _ => None,
    }
}

fn escape_bare_ampersands(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() + 16);
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let rest = &xml[i + 1..];
            let is_valid_entity = rest.starts_with("amp;")
                || rest.starts_with("lt;")
                || rest.starts_with("gt;")
                || rest.starts_with("quot;")
                || rest.starts_with("apos;")
                || is_numeric_char_ref(rest);
            if is_valid_entity {
                out.push('&');
            } else {
                out.push_str("&amp;");
            }
            i += 1;
        } else {
            let ch = xml[i..].chars().next().unwrap_or_default();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_numeric_char_ref(after_amp: &str) -> bool {
    let Some(rest) = after_amp.strip_prefix('#') else {
        return false;
    };
    let Some(semi) = rest.find(';') else {
        return false;
    };
    if semi == 0 || semi > 8 {
        return false;
    }
    let digits = &rest[..semi];
    if let Some(hex) = digits.strip_prefix('x').or_else(|| digits.strip_prefix('X')) {
        !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit())
    } else {
        digits.chars().all(|c| c.is_ascii_digit())
    }
}

fn split_authors(raw: &str) -> Vec<String> {
    let mut result = Vec::new();
    for part in raw.split([';', '/', ',']) {
        let cleaned = part.trim();
        if !cleaned.is_empty() {
            result.push(cleaned.to_owned());
        }
    }
    if result.is_empty() && !raw.trim().is_empty() {
        result.push(raw.trim().to_owned());
    }
    result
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

fn extract_ccli_number(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        raw.trim().to_owned()
    } else {
        digits
    }
}

fn fallback_title_from_filename(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    let stem = name
        .rsplit_once('.')
        .filter(|(base, ext)| !base.is_empty() && ext.len() <= 8)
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

    fn encode_base64(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
            let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(triple & 0x3F) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    #[test]
    fn imports_propresenter_6_xml_with_plaintext_rtf_fallback_and_selected_arrangement() {
        let v1_slide1_plain = encode_base64("Golden morning on the hills\nSoft wind blowing clear".as_bytes());
        let v1_slide2_rtf = encode_base64(
            br#"{\rtf1\ansi\ansicpg1252\uc1{\fonttbl{\f0 Arial;}}Every valley wakes to sing\par Rising with the dawn}"#,
        );
        let chorus_plain = encode_base64("Sing aloud a brand new melody".as_bytes());
        let disabled_slide_plain = encode_base64("Hidden cue slide".as_bytes());

        let xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<RVPresentationDocument height="1080" width="1920" versionNumber="600"
    CCLISongTitle="Morning Hills"
    CCLIAuthor="Alex Sample, Jamie Demo"
    CCLISongNumber="334455"
    CCLICopyrightYear="2024"
    CCLIPublisher="Synthetic Press"
    category="Worship"
    notes="Start with acoustic guitar."
    selectedArrangementID="ARR-MAIN">
  <array rvXMLIvarName="groups">
    <RVSlideGrouping name="Verse 1" uuid="GRP-V1">
      <array rvXMLIvarName="slides">
        <RVDisplaySlide enabled="true" label="Verse 1">
          <array rvXMLIvarName="displayElements">
            <RVTextElement>
              <NSString rvXMLIvarName="PlainText">{v1_slide1_plain}</NSString>
            </RVTextElement>
          </array>
        </RVDisplaySlide>
        <RVDisplaySlide enabled="true">
          <array rvXMLIvarName="displayElements">
            <RVTextElement>
              <NSString rvXMLIvarName="PlainText"></NSString>
              <NSString rvXMLIvarName="RTFData">{v1_slide2_rtf}</NSString>
            </RVTextElement>
          </array>
        </RVDisplaySlide>
        <RVDisplaySlide enabled="false">
          <array rvXMLIvarName="displayElements">
            <RVTextElement>
              <NSString rvXMLIvarName="PlainText">{disabled_slide_plain}</NSString>
            </RVTextElement>
          </array>
        </RVDisplaySlide>
      </array>
    </RVSlideGrouping>
    <RVSlideGrouping name="Chorus" uuid="GRP-C1">
      <array rvXMLIvarName="slides">
        <RVDisplaySlide enabled="true">
          <array rvXMLIvarName="displayElements">
            <RVTextElement>
              <NSString rvXMLIvarName="PlainText">{chorus_plain}</NSString>
            </RVTextElement>
          </array>
        </RVDisplaySlide>
      </array>
    </RVSlideGrouping>
  </array>
  <array rvXMLIvarName="arrangements">
    <RVSongArrangement name="Short" uuid="ARR-SHORT">
      <array rvXMLIvarName="groupIDs">
        <NSString>GRP-C1</NSString>
      </array>
    </RVSongArrangement>
    <RVSongArrangement name="Main" uuid="ARR-MAIN">
      <array rvXMLIvarName="groupIDs">
        <NSString>GRP-V1</NSString>
        <NSString>GRP-C1</NSString>
        <NSString>GRP-V1</NSString>
        <NSString>GRP-C1</NSString>
      </array>
    </RVSongArrangement>
  </array>
</RVPresentationDocument>"#
        );

        let songs = import_bytes(xml.as_bytes(), "Morning Hills.pro6").expect("import .pro6");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        let layer = &song.languages["en"];
        assert_eq!(layer.title, "Morning Hills");
        assert_eq!(layer.notes, "Start with acoustic guitar.");
        assert_eq!(song.metadata.year, "2024");
        assert_eq!(song.metadata.copyright, "2024 Synthetic Press");
        assert_eq!(song.metadata.categories, vec!["Worship"]);
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "334455");
        assert_eq!(song.metadata.credits.len(), 3); // 2 authors + 1 publisher

        // Selected arrangement ARR-MAIN resolved cleanly
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v1", "c1"]);

        assert_eq!(layer.sections.len(), 2);
        assert_eq!(
            layer.sections[0].chordpro,
            "Golden morning on the hills\nSoft wind blowing clear\n\nEvery valley wakes to sing\nRising with the dawn"
        );
        assert!(!layer.sections[0].chordpro.contains("Hidden cue slide"));
        assert_eq!(layer.sections[1].chordpro, "Sing aloud a brand new melody");
    }

    #[test]
    fn imports_propresenter_5_xml_with_macroman_rtf_attribute_and_pro6x_bundle() {
        // ProPresenter 5 style: Base64-encoded MacRoman RTF directly in `RTFData="..."` attribute.
        let rtf_v1 = encode_base64(
            br#"{\rtf1\mac\uc1{\fonttbl{\f0 Helvetica;}}Gr\'9f\'a7e aus dem Tal\par Frieden f\'9fr die Welt}"#,
        );
        let pro5_xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<RVPresentationDocument versionNumber="500" CCLISongTitle="Friedenslied" CCLIAuthor="Clara Muster">
  <groups>
    <RVSlideGrouping name="Strophe 1" uuid="G1">
      <slides>
        <RVDisplaySlide enabled="true">
          <displayElements>
            <RVTextElement RTFData="{rtf_v1}" />
          </displayElements>
        </RVDisplaySlide>
      </slides>
    </RVSlideGrouping>
  </groups>
</RVPresentationDocument>"#
        );

        let songs = import_bytes(pro5_xml.as_bytes(), "Friedenslied.pro5").expect("import .pro5");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].default_language, "de");
        assert_eq!(
            songs[0].languages["de"].sections[0].chordpro,
            "Grüße aus dem Tal\nFrieden für die Welt"
        );

        // Also test zipped `.pro6x` bundle containing the presentation + media file.
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default();
            zip.start_file("Friedenslied.pro5", opts).unwrap();
            zip.write_all(pro5_xml.as_bytes()).unwrap();
            zip.start_file("media/background.jpg", opts).unwrap();
            zip.write_all(&[0xFF, 0xD8, 0xFF, 0x00]).unwrap();
            zip.finish().unwrap();
        }
        let bundle_songs =
            import_bytes(buf.get_ref(), "Friedenslied.pro6x").expect("import .pro6x bundle");
        assert_eq!(bundle_songs.len(), 1);
        assert_eq!(bundle_songs[0].languages["de"].title, "Friedenslied");
    }

    #[test]
    fn rejects_non_propresenter_xml() {
        assert!(matches!(
            import_bytes(b"<song><title>Not ProPresenter</title></song>", "song.xml"),
            Err(ProPresenterError::NotProPresenter)
        ));
    }
}
