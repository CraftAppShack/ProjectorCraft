use std::collections::{BTreeMap, HashMap};

use thiserror::Error;
use uuid::Uuid;

use crate::model::{
    CURRENT_SCHEMA_VERSION, LanguageLayer, Metadata, Musical, Section, Song, Technical,
    deduplicate_categories, sanitize_slug,
};

#[derive(Debug, Error)]
pub enum AiLyricsError {
    #[error("Input is not valid UTF-8: {0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("Input is empty or does not look like an AI lyrics text (expected [section] tags)")]
    InvalidFormat,
}

/// Imports an **AI-generated lyrics text** (Suno, Udio, etc., `.txt` or copy & paste):
/// - Preserves descriptive section tags such as `[instrumental intro]`, `[wild piano solo]`,
///   `[epic guitar solo]`, `[instrumental outro]` as clean labels while classifying them into
///   standard ProjectorCraft section types (`intro`, `instrumental`, `outro`, `chorus`, `verse`,
///   `pre_chorus`, `post_chorus`, `bridge`, `refrain`, `coda`, `tag`, `ending`).
/// - Keeps empty instrumental sections intact in both `sections` and `default_arrangement`.
/// - Deduplicates repeated sections (identical lyrics + type, or identical empty instrumental
///   label + type) and records the exact song flow in `musical.default_arrangement`.
/// - Treats `[...]` strictly as AI structural/cue metatags (no chord parsing).
pub fn import_bytes(input: &[u8], filename: &str) -> Result<Vec<Song>, AiLyricsError> {
    let text = std::str::from_utf8(input)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let song = parse_ai_lyrics(text, filename)?;
    Ok(vec![song])
}

/// Parses an AI-format lyrics string into a ProjectorCraft [`Song`].
pub fn parse_ai_lyrics(text: &str, filename: &str) -> Result<Song, AiLyricsError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed_start = normalized.trim_start();
    if trimmed_start.is_empty()
        || trimmed_start.starts_with("<?xml")
        || trimmed_start.starts_with("<song")
        || trimmed_start.starts_with("{\"")
        || trimmed_start.starts_with("{\n")
    {
        return Err(AiLyricsError::InvalidFormat);
    }

    let lines: Vec<&str> = normalized.lines().collect();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut title = String::new();
    let mut notes = String::new();
    let mut body_start = 0usize;

    // Consume optional top-of-file metadata headers before the first `[...]` tag
    // (e.g. `Title: ...`, `Style: ...`, `BPM: ...`, `Key: ...`).
    while body_start < lines.len() {
        let trimmed = lines[body_start].trim();
        if trimmed.is_empty() {
            body_start += 1;
            continue;
        }
        if parse_standalone_bracket(trimmed).is_some() {
            break;
        }
        if let Some((key, val)) = parse_optional_header(trimmed) {
            match key {
                "title" => title = val.to_owned(),
                "style" | "genre" | "genres" => {
                    for part in val.split([',', ';']) {
                        let cleaned = part.trim();
                        if !cleaned.is_empty() {
                            metadata.genres.push(cleaned.to_owned());
                        }
                    }
                }
                "bpm" | "tempo" => musical.bpm = val.to_owned(),
                "key" => musical.original_key = val.to_owned(),
                "notes" | "prompt" => {
                    if !notes.is_empty() {
                        notes.push('\n');
                    }
                    notes.push_str(val);
                }
                _ => {}
            }
            body_start += 1;
            continue;
        }
        break;
    }

    metadata.genres = deduplicate_categories(&metadata.genres);

    struct RawBlock {
        section_type: String,
        raw_tag: String,
        is_generic_tag: bool,
        body_lines: Vec<String>,
    }

    let mut raw_blocks: Vec<RawBlock> = Vec::new();
    let mut current: Option<RawBlock> = None;
    let mut saw_bracket_tag = false;
    let mut prev_was_blank = true;

    for (idx, &raw_line) in lines[body_start..].iter().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if let Some(block) = current.as_mut() {
                if !block.body_lines.is_empty()
                    && !block.body_lines.last().is_some_and(String::is_empty)
                {
                    block.body_lines.push(String::new());
                }
            }
            prev_was_blank = true;
            continue;
        }

        if let Some(tag_inner) = parse_standalone_bracket(trimmed) {
            saw_bracket_tag = true;
            let (sec_type, is_structural, is_generic) = classify_ai_tag(tag_inner);

            // Non-structural mood/vocal cues (e.g. `[soft vocals]` directly under `[verse 1]`
            // with lyrics right below) become `{comment: ...}` inside the current section.
            let next_is_lyric = lines
                .get(body_start + idx + 1)
                .map(|l| l.trim())
                .is_some_and(|next| !next.is_empty() && parse_standalone_bracket(next).is_none());

            if !is_structural && !prev_was_blank && next_is_lyric {
                if let Some(block) = current.as_mut() {
                    let cue = format_descriptive_label(tag_inner);
                    block.body_lines.push(format!("{{comment: {cue}}}"));
                    prev_was_blank = false;
                    continue;
                }
            }

            if let Some(prev) = current.take() {
                raw_blocks.push(prev);
            }
            current = Some(RawBlock {
                section_type: sec_type,
                raw_tag: tag_inner.to_owned(),
                is_generic_tag: is_generic,
                body_lines: Vec::new(),
            });
            prev_was_blank = false;
            continue;
        }

        if current.is_none() {
            current = Some(RawBlock {
                section_type: "verse".to_owned(),
                raw_tag: "verse".to_owned(),
                is_generic_tag: true,
                body_lines: Vec::new(),
            });
        }

        if let Some(block) = current.as_mut() {
            block.body_lines.push(trimmed.to_owned());
        }
        prev_was_blank = false;
    }

    if let Some(last) = current.take() {
        raw_blocks.push(last);
    }

    if !saw_bracket_tag || raw_blocks.is_empty() {
        return Err(AiLyricsError::InvalidFormat);
    }

    // Deduplicate blocks and build the exact arrangement.
    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut dedup_index: HashMap<(String, String), String> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for mut block in raw_blocks {
        while block.body_lines.last().is_some_and(String::is_empty) {
            block.body_lines.pop();
        }
        let body = block.body_lines.join("\n").trim().to_owned();

        let dedup_key = if body.is_empty() {
            (
                block.section_type.clone(),
                format!("__empty__:{}", normalize_comparison_key(&block.raw_tag)),
            )
        } else {
            (block.section_type.clone(), normalize_comparison_key(&body))
        };

        if let Some(existing_id) = dedup_index.get(&dedup_key) {
            arrangement.push(existing_id.clone());
            continue;
        }

        let (id, ordinal) = next_section_id_and_ordinal(&block.section_type, &mut type_counters);
        let label = build_section_label(
            &block.section_type,
            &block.raw_tag,
            block.is_generic_tag,
            ordinal,
        );

        dedup_index.insert(dedup_key, id.clone());
        arrangement.push(id.clone());
        sections.push(Section {
            id,
            section_type: block.section_type,
            label,
            chordpro: body,
        });
    }

    if title.is_empty() {
        title = fallback_title_from_filename(filename);
    }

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

    musical.default_arrangement = arrangement;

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

fn parse_standalone_bracket(trimmed: &str) -> Option<&str> {
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() || inner.contains('[') || inner.contains(']') {
        return None;
    }
    Some(inner)
}

fn parse_optional_header(trimmed: &str) -> Option<(&'static str, &str)> {
    let (raw_key, raw_val) = trimmed.split_once(':')?;
    let val = raw_val.trim();
    if val.is_empty() {
        return None;
    }
    let key = match raw_key.trim().to_ascii_lowercase().as_str() {
        "title" | "titel" => "title",
        "style" | "styles" | "genre" | "genres" => "style",
        "bpm" | "tempo" => "bpm",
        "key" | "tonart" => "key",
        "notes" | "note" | "prompt" => "notes",
        _ => return None,
    };
    Some((key, val))
}

/// Classifies an AI bracket metatag into `(section_type, is_structural, is_generic_tag)`.
///
/// Order matters: `[instrumental intro]` classifies as `intro`, `[instrumental outro]` as `outro`,
/// `[pre-chorus]` / `[post-chorus]` before `[chorus]`, and `[wild piano solo]` as `instrumental`.
fn classify_ai_tag(raw_tag: &str) -> (String, bool, bool) {
    let lower = raw_tag.trim().to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();

    let has_word = |target: &str| words.iter().any(|&w| w == target);
    let has_phrase = |phrase: &str| lower.contains(phrase);

    // 1. Intro / Outro (take priority over "instrumental" in e.g. `[instrumental intro]`)
    if has_word("intro") || has_word("introduction") || has_word("opening") {
        let is_generic = matches!(lower.as_str(), "intro" | "introduction");
        return ("intro".to_owned(), true, is_generic);
    }
    if has_word("outro") || has_phrase("fade out") || has_phrase("fade-out") || has_word("fadeout")
    {
        let is_generic = lower == "outro";
        return ("outro".to_owned(), true, is_generic);
    }

    // 2. Pre-Chorus / Post-Chorus (must be checked before Chorus)
    if has_phrase("pre-chorus") || has_phrase("pre chorus") || has_word("prechorus") {
        let is_generic = matches!(lower.as_str(), "pre-chorus" | "pre chorus" | "prechorus");
        return ("pre_chorus".to_owned(), true, is_generic);
    }
    if has_phrase("post-chorus") || has_phrase("post chorus") || has_word("postchorus") {
        let is_generic = matches!(lower.as_str(), "post-chorus" | "post chorus" | "postchorus");
        return ("post_chorus".to_owned(), true, is_generic);
    }

    // 3. Chorus / Refrain / Hook
    if has_word("chorus") || has_word("hook") {
        let is_generic = lower == "chorus";
        return ("chorus".to_owned(), true, is_generic);
    }
    if has_word("refrain") {
        let is_generic = lower == "refrain";
        return ("refrain".to_owned(), true, is_generic);
    }

    // 4. Bridge
    if has_word("bridge") || has_word("brücke") || has_word("bruecke") {
        let is_generic = matches!(lower.as_str(), "bridge" | "brücke" | "bruecke");
        return ("bridge".to_owned(), true, is_generic);
    }

    // 5. Coda / Ending / Tag
    if has_word("coda") {
        return ("coda".to_owned(), true, lower == "coda");
    }
    if has_word("ending") || has_word("end") || has_word("finale") || has_word("schluss") {
        let is_generic = matches!(lower.as_str(), "ending" | "end" | "schluss");
        return ("ending".to_owned(), true, is_generic);
    }
    if has_word("tag") {
        return ("tag".to_owned(), true, lower == "tag");
    }

    // 6. Verse
    if has_word("verse") || has_word("strophe") || has_word("vers") {
        let is_generic = matches!(lower.as_str(), "verse" | "strophe" | "vers");
        return ("verse".to_owned(), true, is_generic);
    }

    // 7. Instrumental / Solo / Interlude / Breakdown / Drop
    if has_word("solo")
        || has_word("instrumental")
        || has_word("interlude")
        || has_word("breakdown")
        || has_word("break")
        || has_word("turnaround")
        || has_word("zwischenspiel")
        || has_word("riff")
        || has_word("drop")
    {
        let is_generic = lower == "instrumental";
        return ("instrumental".to_owned(), true, is_generic);
    }

    // 8. Unclassified descriptive AI metatag (vocal cue, mood, spoken section, etc.)
    ("other".to_owned(), false, false)
}

fn build_section_label(
    section_type: &str,
    raw_tag: &str,
    is_generic_tag: bool,
    ordinal: usize,
) -> String {
    if !is_generic_tag {
        return format_descriptive_label(raw_tag);
    }

    match section_type {
        "verse" => format!("Verse {ordinal}"),
        "chorus" => {
            if ordinal == 1 {
                "Chorus".to_owned()
            } else {
                format!("Chorus {ordinal}")
            }
        }
        "refrain" => {
            if ordinal == 1 {
                "Refrain".to_owned()
            } else {
                format!("Refrain {ordinal}")
            }
        }
        "pre_chorus" => {
            if ordinal == 1 {
                "Pre-Chorus".to_owned()
            } else {
                format!("Pre-Chorus {ordinal}")
            }
        }
        "post_chorus" => {
            if ordinal == 1 {
                "Post-Chorus".to_owned()
            } else {
                format!("Post-Chorus {ordinal}")
            }
        }
        "bridge" => {
            if ordinal == 1 {
                "Bridge".to_owned()
            } else {
                format!("Bridge {ordinal}")
            }
        }
        "intro" => "Intro".to_owned(),
        "outro" => "Outro".to_owned(),
        "ending" => "Ending".to_owned(),
        "coda" => "Coda".to_owned(),
        "tag" => "Tag".to_owned(),
        "instrumental" => {
            if ordinal == 1 {
                "Instrumental".to_owned()
            } else {
                format!("Instrumental {ordinal}")
            }
        }
        _ => format_descriptive_label(raw_tag),
    }
}

/// Formats descriptive AI metatags nicely:
/// - If already mixed-case (e.g. `"Wild Piano Solo"`), preserves the original casing.
/// - If all-lowercase or all-uppercase (e.g. `"instrumental intro"`, `"WILD PIANO SOLO"`),
///   converts to clean Title Case (`"Instrumental Intro"`, `"Wild Piano Solo"`).
fn format_descriptive_label(raw: &str) -> String {
    let trimmed = raw.trim();
    let has_upper = trimmed.chars().any(|c| c.is_uppercase());
    let has_lower = trimmed.chars().any(|c| c.is_lowercase());
    if has_upper && has_lower {
        return trimmed.to_owned();
    }

    let mut out = String::with_capacity(trimmed.len());
    let mut capitalize_next = true;
    for ch in trimmed.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '/' {
            out.push(ch);
            capitalize_next = true;
        } else if capitalize_next {
            for upper in ch.to_uppercase() {
                out.push(upper);
            }
            capitalize_next = false;
        } else {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
    out
}

fn next_section_id_and_ordinal(
    section_type: &str,
    counters: &mut BTreeMap<String, usize>,
) -> (String, usize) {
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
    let ordinal = *count;
    (format!("{prefix}{ordinal}"), ordinal)
}

fn normalize_comparison_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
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
            | "mein" | "meine" | "herr" | "gott" | "lob" | "preist" | "ewigkeit" | "ruhe"
            | "seele" | "morgen" => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_descriptive_ai_sections_and_deduplicates_repeated_blocks() {
        // Neutral synthetic German AI song mirroring Suno/Udio structure:
        // descriptive empty instrumental tags + repeated chorus & verse blocks.
        let sample = "\
[instrumental intro]

[chorus]
Lobe den Tag,
lobe das Licht,
singe ein Lied
voller Freude.

[chorus]
Lobe den Tag,
lobe das Licht,
singe ein Lied
voller Freude.

[verse]
Morgentau glänzt auf dem Feld,
frischer Wind zieht durch die Welt.
Neue Hoffnung wird nun wach,
helles Licht vertreibt die Nacht.

[chorus]
Lobe den Tag,
lobe das Licht,
singe ein Lied
voller Freude.

[chorus]
Lobe den Tag,
lobe das Licht,
singe ein Lied
voller Freude.

[verse]
Morgentau glänzt auf dem Feld,
frischer Wind zieht durch die Welt.
Neue Hoffnung wird nun wach,
helles Licht vertreibt die Nacht.

[wild piano solo]

[verse]
Morgentau glänzt auf dem Feld,
frischer Wind zieht durch die Welt.
Neue Hoffnung wird nun wach,
helles Licht vertreibt die Nacht.

[chorus]
Lobe den Tag,
lobe das Licht,
singe ein Lied
voller Freude.

[instrumental outro]
";

        let songs = import_bytes(sample.as_bytes(), "Morgenlied KI.txt")
            .expect("parse AI lyrics format");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        let layer = &song.languages["de"];
        assert_eq!(layer.title, "Morgenlied KI");

        // Only 5 unique sections after deduplication!
        assert_eq!(layer.sections.len(), 5);
        assert_eq!(layer.sections[0].id, "i1");
        assert_eq!(layer.sections[0].section_type, "intro");
        assert_eq!(layer.sections[0].label, "Instrumental Intro");
        assert_eq!(layer.sections[0].chordpro, "");

        assert_eq!(layer.sections[1].id, "c1");
        assert_eq!(layer.sections[1].section_type, "chorus");
        assert_eq!(layer.sections[1].label, "Chorus");
        assert!(layer.sections[1].chordpro.contains("Lobe den Tag,"));

        assert_eq!(layer.sections[2].id, "v1");
        assert_eq!(layer.sections[2].section_type, "verse");
        assert_eq!(layer.sections[2].label, "Verse 1");

        assert_eq!(layer.sections[3].id, "inst1");
        assert_eq!(layer.sections[3].section_type, "instrumental");
        assert_eq!(layer.sections[3].label, "Wild Piano Solo");
        assert_eq!(layer.sections[3].chordpro, "");

        assert_eq!(layer.sections[4].id, "o1");
        assert_eq!(layer.sections[4].section_type, "outro");
        assert_eq!(layer.sections[4].label, "Instrumental Outro");
        assert_eq!(layer.sections[4].chordpro, "");

        // Exact song arrangement order preserved
        assert_eq!(
            song.musical.default_arrangement,
            vec!["i1", "c1", "c1", "v1", "c1", "c1", "v1", "inst1", "v1", "c1", "o1"]
        );
    }

    #[test]
    fn distinguishes_multiple_verses_descriptive_tags_and_optional_headers() {
        let sample = "\
Title: Silver Horizon
Style: Acoustic Folk, Uplifting
BPM: 104

[soft acoustic intro]

[verse]
[whispered vocals]
Footsteps crossing over quiet sand

[pre-chorus]
Hold on to the rising tide

[chorus]
We sail into the silver dawn

[verse]
Lanterns glowing near the harbor wall

[epic guitar solo]

[final chorus]
We sail into the silver dawn and stay

[fade out]
";

        let songs = import_bytes(sample.as_bytes(), "draft.txt").expect("parse English AI song");
        let song = &songs[0];
        let layer = &song.languages["en"];

        assert_eq!(layer.title, "Silver Horizon");
        assert_eq!(song.metadata.genres, vec!["Acoustic Folk", "Uplifting"]);
        assert_eq!(song.musical.bpm, "104");

        assert_eq!(layer.sections.len(), 8);
        assert_eq!(layer.sections[0].section_type, "intro");
        assert_eq!(layer.sections[0].label, "Soft Acoustic Intro");

        assert_eq!(layer.sections[1].id, "v1");
        assert_eq!(layer.sections[1].label, "Verse 1");
        assert!(layer.sections[1]
            .chordpro
            .contains("{comment: Whispered Vocals}"));

        assert_eq!(layer.sections[2].section_type, "pre_chorus");
        assert_eq!(layer.sections[2].label, "Pre-Chorus");

        assert_eq!(layer.sections[3].id, "c1");
        assert_eq!(layer.sections[3].label, "Chorus");

        // Second verse has different lyrics -> gets v2 ("Verse 2")
        assert_eq!(layer.sections[4].id, "v2");
        assert_eq!(layer.sections[4].label, "Verse 2");

        assert_eq!(layer.sections[5].section_type, "instrumental");
        assert_eq!(layer.sections[5].label, "Epic Guitar Solo");

        // Final chorus with altered lyrics keeps descriptive label
        assert_eq!(layer.sections[6].id, "c2");
        assert_eq!(layer.sections[6].section_type, "chorus");
        assert_eq!(layer.sections[6].label, "Final Chorus");

        assert_eq!(layer.sections[7].section_type, "outro");
        assert_eq!(layer.sections[7].label, "Fade Out");
    }

    #[test]
    fn rejects_xml_json_and_untagged_plain_text() {
        assert!(matches!(
            import_bytes(b"<?xml version=\"1.0\"?><song/>", "song.xml"),
            Err(AiLyricsError::InvalidFormat)
        ));
        assert!(matches!(
            import_bytes(br#"{"title":"JSON"}"#, "song.json"),
            Err(AiLyricsError::InvalidFormat)
        ));
        assert!(matches!(
            import_bytes(b"Just plain text without any tags", "notes.txt"),
            Err(AiLyricsError::InvalidFormat)
        ));
    }
}
