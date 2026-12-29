use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

use roxmltree::{Document, Node};
use rusqlite::{Connection, OpenFlags, Row};
use thiserror::Error;
use uuid::Uuid;

use crate::chordpro::is_chord_token;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, deduplicate_categories, sanitize_slug,
};
use crate::openlyrics;

const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

#[derive(Debug, Error)]
pub enum OpenLpError {
    #[error("Input is not a valid OpenLP v2/v3 SQLite song database")]
    NotOpenLp,
    #[error("Could not prepare temporary file for OpenLP SQLite import: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite error while reading OpenLP database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("OpenLP database contains no non-temporary songs")]
    EmptyDatabase,
}

struct TempSqliteFile {
    path: PathBuf,
}

impl TempSqliteFile {
    fn from_bytes(bytes: &[u8]) -> Result<Self, std::io::Error> {
        let path = std::env::temp_dir()
            .join(format!("projectorcraft-openlp-{}.sqlite", Uuid::new_v4()));
        fs::write(&path, bytes)?;
        Ok(Self { path })
    }
}

impl Drop for TempSqliteFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Imports all non-temporary songs from an **OpenLP v2 or v3 SQLite database** (`songs.sqlite`).
///
/// Inspects the live SQLite schema dynamically so every OpenLP v2 (2.0, 2.2, 2.4) and
/// OpenLP v3 (3.0, 3.1+) migration layout is handled cleanly:
/// - **OpenLP v2.0 / v2.2:** legacy `songs.song_book_id` + `songs.song_number`, `authors_songs`
///   without `author_type`.
/// - **OpenLP v2.4 / v3.x:** `songs_songbooks` many-to-many table with `entry`, `authors_songs`
///   with `author_type` (`words`, `music`, `words+music`, `translation`), `temporary`,
///   `create_date`, `last_modified`, `is_favourite`.
/// - **Lyrics:** parses OpenLP internal `SongXML` (`<song version="1.0"><lyrics><verse type=... label=...><![CDATA[...]]></verse></lyrics></song>`),
///   OpenLP 3.x inline chords `[G]` and key hints `[=G]`, slide splits `[---]`/`[--]`, strips
///   OpenLP formatting tags (`{st}`, `{/st}`, etc.), and also supports OpenLyrics XML rows.
pub fn import_bytes(input: &[u8], _filename: &str) -> Result<Vec<Song>, OpenLpError> {
    if input.len() < SQLITE_MAGIC.len() || &input[..SQLITE_MAGIC.len()] != SQLITE_MAGIC {
        return Err(OpenLpError::NotOpenLp);
    }

    let temp_file = TempSqliteFile::from_bytes(input)?;
    let conn = Connection::open_with_flags(
        &temp_file.path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;

    import_from_connection(&conn)
}

/// Reads all non-temporary songs from an open read-only OpenLP SQLite [`Connection`].
pub fn import_from_connection(conn: &Connection) -> Result<Vec<Song>, OpenLpError> {
    let tables = list_tables(conn)?;
    if !tables.contains("songs") {
        return Err(OpenLpError::NotOpenLp);
    }

    let song_cols = list_columns(conn, "songs")?;
    if !song_cols.contains("id") || !song_cols.contains("title") || !song_cols.contains("lyrics") {
        return Err(OpenLpError::NotOpenLp);
    }

    let authors_by_song = load_authors(conn, &tables)?;
    let songbooks_by_song = load_many_to_many_songbooks(conn, &tables)?;
    let songbook_names_by_id = load_songbook_names(conn, &tables)?;
    let topics_by_song = load_topics(conn, &tables)?;

    let has_alternate_title = song_cols.contains("alternate_title");
    let has_alt_title = song_cols.contains("alt_title");
    let has_verse_order = song_cols.contains("verse_order");
    let has_copyright = song_cols.contains("copyright");
    let has_comments = song_cols.contains("comments");
    let has_ccli = song_cols.contains("ccli_number");
    let has_song_book_id = song_cols.contains("song_book_id");
    let has_song_number = song_cols.contains("song_number");
    let has_temporary = song_cols.contains("temporary");
    let has_create_date = song_cols.contains("create_date");
    let has_last_modified = song_cols.contains("last_modified");
    let has_is_favourite = song_cols.contains("is_favourite");

    let alt_title_expr = if has_alternate_title {
        "COALESCE(alternate_title, '')"
    } else if has_alt_title {
        "COALESCE(alt_title, '')"
    } else {
        "''"
    };
    let verse_order_expr = if has_verse_order {
        "COALESCE(verse_order, '')"
    } else {
        "''"
    };
    let copyright_expr = if has_copyright {
        "COALESCE(copyright, '')"
    } else {
        "''"
    };
    let comments_expr = if has_comments {
        "COALESCE(comments, '')"
    } else {
        "''"
    };
    let ccli_expr = if has_ccli {
        "COALESCE(ccli_number, '')"
    } else {
        "''"
    };
    let song_book_id_expr = if has_song_book_id {
        "song_book_id"
    } else {
        "NULL"
    };
    let song_number_expr = if has_song_number {
        "COALESCE(song_number, '')"
    } else {
        "''"
    };
    let temporary_expr = if has_temporary {
        "COALESCE(temporary, 0)"
    } else {
        "0"
    };
    let create_date_expr = if has_create_date {
        "COALESCE(CAST(create_date AS TEXT), '')"
    } else {
        "''"
    };
    let last_modified_expr = if has_last_modified {
        "COALESCE(CAST(last_modified AS TEXT), '')"
    } else {
        "''"
    };
    let favourite_expr = if has_is_favourite {
        "COALESCE(is_favourite, 0)"
    } else {
        "0"
    };

    let sql = format!(
        "SELECT id, COALESCE(title, ''), {alt_title_expr}, COALESCE(lyrics, ''), \
         {verse_order_expr}, {copyright_expr}, {comments_expr}, {ccli_expr}, \
         {song_book_id_expr}, {song_number_expr}, {temporary_expr}, \
         {create_date_expr}, {last_modified_expr}, {favourite_expr} \
         FROM songs ORDER BY id ASC"
    );

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| RawOpenLpSong::from_row(row))?;

    let mut songs = Vec::new();
    for row_res in rows {
        let raw = row_res?;
        if raw.temporary != 0 {
            continue;
        }
        if raw.title.trim().is_empty() && raw.lyrics.trim().is_empty() {
            continue;
        }

        let song = build_song(
            raw,
            &authors_by_song,
            &songbooks_by_song,
            &songbook_names_by_id,
            &topics_by_song,
        );
        songs.push(song);
    }

    if songs.is_empty() {
        return Err(OpenLpError::EmptyDatabase);
    }

    Ok(songs)
}

struct RawOpenLpSong {
    id: i64,
    title: String,
    alternate_title: String,
    lyrics: String,
    verse_order: String,
    copyright: String,
    comments: String,
    ccli_number: String,
    legacy_song_book_id: Option<i64>,
    legacy_song_number: String,
    temporary: i64,
    create_date: String,
    last_modified: String,
    is_favourite: i64,
}

impl RawOpenLpSong {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            alternate_title: row.get(2)?,
            lyrics: row.get(3)?,
            verse_order: row.get(4)?,
            copyright: row.get(5)?,
            comments: row.get(6)?,
            ccli_number: row.get(7)?,
            legacy_song_book_id: row.get(8)?,
            legacy_song_number: row.get(9)?,
            temporary: row.get(10)?,
            create_date: row.get(11)?,
            last_modified: row.get(12)?,
            is_favourite: row.get(13)?,
        })
    }
}

fn build_song(
    raw: RawOpenLpSong,
    authors_by_song: &HashMap<i64, Vec<Credit>>,
    songbooks_by_song: &HashMap<i64, Vec<Reference>>,
    songbook_names_by_id: &HashMap<i64, String>,
    topics_by_song: &HashMap<i64, Vec<String>>,
) -> Song {
    let title = raw.title.trim().to_owned();
    let mut metadata = Metadata::default();
    let mut musical = Musical::default();

    let copyright = strip_leading_copyright_symbol(&raw.copyright);
    if !copyright.is_empty() {
        metadata.copyright = copyright;
    }

    let ccli = extract_ccli_number(&raw.ccli_number);
    if !ccli.is_empty() {
        metadata.legal_refs.push(LegalRef {
            scheme: "CCLI".to_owned(),
            value: ccli,
        });
    }

    if let Some(credits) = authors_by_song.get(&raw.id) {
        for credit in credits {
            push_credit(&mut metadata.credits, &credit.role, &credit.name);
        }
    }

    if let Some(refs) = songbooks_by_song.get(&raw.id) {
        for r in refs {
            push_unique_reference(&mut metadata.references, r.clone());
        }
    }

    // OpenLP v2.0 / v2.2 legacy 1-to-1 songbook reference on `songs` table.
    if let Some(book_id) = raw.legacy_song_book_id {
        if let Some(book_name) = songbook_names_by_id.get(&book_id) {
            let entry = raw.legacy_song_number.trim();
            push_unique_reference(
                &mut metadata.references,
                Reference {
                    source: book_name.clone(),
                    value: entry.to_owned(),
                },
            );
        }
    } else if !raw.legacy_song_number.trim().is_empty() {
        push_unique_reference(
            &mut metadata.references,
            Reference {
                source: "Songbook".to_owned(),
                value: raw.legacy_song_number.trim().to_owned(),
            },
        );
    }

    if let Some(topics) = topics_by_song.get(&raw.id) {
        metadata.categories = deduplicate_categories(topics);
    }

    if raw.is_favourite != 0 {
        metadata.tags.push("Favourite".to_owned());
    }

    let alt_titles = if raw.alternate_title.trim().is_empty() {
        Vec::new()
    } else {
        vec![raw.alternate_title.trim().to_owned()]
    };
    let notes = raw.comments.trim().to_owned();

    // Parse lyrics: try OpenLyrics XML first if it carries an OpenLyrics namespace/structure,
    // otherwise parse OpenLP internal SongXML (`<song version="1.0">`) with plain-text fallback.
    let (default_language, mut languages, detected_key, aliases_for_order) =
        parse_openlp_lyrics_field(&raw.lyrics, &title);

    if let Some(key) = detected_key {
        musical.original_key = key;
    }

    let arrangement = resolve_verse_order(&raw.verse_order, &aliases_for_order);
    musical.default_arrangement = arrangement;

    // Attach title, alt_titles, and notes to the default language layer (and ensure every
    // language layer has at least a non-empty title).
    for (lang_code, layer) in &mut languages {
        if layer.title.is_empty() {
            layer.title = if title.is_empty() {
                "Untitled Song".to_owned()
            } else {
                title.clone()
            };
        }
        if *lang_code == default_language {
            if !alt_titles.is_empty() {
                for alt in &alt_titles {
                    if !layer
                        .alt_titles
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(alt))
                    {
                        layer.alt_titles.push(alt.clone());
                    }
                }
            }
            if !notes.is_empty() {
                if layer.notes.is_empty() {
                    layer.notes = notes.clone();
                } else if !layer.notes.contains(&notes) {
                    layer.notes.push('\n');
                    layer.notes.push_str(&notes);
                }
            }
        }
    }

    let effective_title = languages
        .get(&default_language)
        .map(|l| l.title.as_str())
        .unwrap_or(&title);
    let slug = sanitize_slug(effective_title);

    let technical = Technical {
        created_at: normalize_openlp_timestamp(&raw.create_date),
        updated_at: normalize_openlp_timestamp(&raw.last_modified),
    };

    Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: Uuid::new_v4().to_string(),
        slug,
        data_type: "song".to_owned(),
        metadata,
        musical,
        default_language,
        languages,
        custom_fields: None,
        technical,
    }
}

struct ParsedVerseOrderEntry {
    id: String,
    section_type: String,
    aliases: Vec<String>,
}

fn parse_openlp_lyrics_field(
    raw_lyrics: &str,
    title: &str,
) -> (
    String,
    BTreeMap<String, LanguageLayer>,
    Option<String>,
    Vec<ParsedVerseOrderEntry>,
) {
    let trimmed = raw_lyrics.trim();

    // Case 1: Full OpenLyrics XML document stored directly in `songs.lyrics`.
    if trimmed.contains("openlyrics.info") || trimmed.contains("<lines") {
        if let Ok(ol_song) = openlyrics::parse_openlyrics_xml(trimmed, title) {
            let order_entries = ol_song
                .languages
                .get(&ol_song.default_language)
                .map(|layer| {
                    layer
                        .sections
                        .iter()
                        .map(|s| ParsedVerseOrderEntry {
                            id: s.id.clone(),
                            section_type: s.section_type.clone(),
                            aliases: vec![s.id.clone(), s.label.clone()],
                        })
                        .collect()
                })
                .unwrap_or_default();
            let key = if ol_song.musical.original_key.is_empty() {
                None
            } else {
                Some(ol_song.musical.original_key)
            };
            return (ol_song.default_language, ol_song.languages, key, order_entries);
        }
    }

    // Case 2: Standard OpenLP v2 / v3 internal `SongXML`:
    // `<song version="1.0"><lyrics><verse type="v" label="1"><![CDATA[...]]></verse></lyrics></song>`
    if trimmed.starts_with('<') {
        if let Some(parsed) = parse_openlp_song_xml(trimmed, title) {
            return parsed;
        }
    }

    // Case 3: Plain-text fallback (corrupted or pre-XML legacy row).
    let (cleaned, detected_key) = clean_openlp_verse_text(trimmed);
    let lang = detect_language(&format!("{title}\n{cleaned}"));
    let mut sections = Vec::new();
    let mut order_entries = Vec::new();
    for (idx, paragraph) in cleaned.split("\n\n").enumerate() {
        let body = paragraph.trim();
        if body.is_empty() {
            continue;
        }
        let id = format!("v{}", idx + 1);
        let label = format!("Verse {}", idx + 1);
        sections.push(Section {
            id: id.clone(),
            section_type: "verse".to_owned(),
            label: label.clone(),
            chordpro: body.to_owned(),
        });
        order_entries.push(ParsedVerseOrderEntry {
            id: id.clone(),
            section_type: "verse".to_owned(),
            aliases: vec![id, label],
        });
    }

    let mut languages = BTreeMap::new();
    languages.insert(
        lang.clone(),
        LanguageLayer {
            title: title.to_owned(),
            subtitle: String::new(),
            alt_titles: Vec::new(),
            notes: String::new(),
            copyright: String::new(),
            sections,
        },
    );

    (lang, languages, detected_key, order_entries)
}

fn parse_openlp_song_xml(
    xml: &str,
    title: &str,
) -> Option<(
    String,
    BTreeMap<String, LanguageLayer>,
    Option<String>,
    Vec<ParsedVerseOrderEntry>,
)> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("song") {
        return None;
    }

    let lyrics_node = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("lyrics"))
        .unwrap_or(root);

    struct RawVerse {
        section_type: String,
        base_label: String,
        raw_tag: String,
        lang: Option<String>,
        chordpro: String,
    }

    let mut raw_verses = Vec::new();
    let mut detected_key: Option<String> = None;

    for node in lyrics_node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("verse"))
    {
        let raw_text = collect_verse_text(node);
        let (chordpro, verse_key) = clean_openlp_verse_text(&raw_text);
        if detected_key.is_none() {
            detected_key = verse_key;
        }
        if chordpro.is_empty() {
            continue;
        }

        let lang = node
            .attribute("lang")
            .or_else(|| node.attribute(("http://www.w3.org/XML/1998/namespace", "lang")))
            .map(normalize_lang_code);

        // OpenLP SongXML uses `type="v" label="1"`, while some variants use `name="v1"`.
        let (section_type, base_label, raw_tag) =
            if let Some(vtype) = node.attribute("type") {
                let label_num = node.attribute("label").unwrap_or("").trim();
                let (sec_type, label_prefix, code_prefix) = map_openlp_verse_type(vtype);
                let label = if label_num.is_empty() {
                    label_prefix.to_owned()
                } else {
                    format!("{label_prefix} {label_num}")
                };
                let raw_tag = format!("{code_prefix}{label_num}");
                (sec_type.to_owned(), label, raw_tag)
            } else if let Some(name) = node.attribute("name") {
                classify_openlp_tag_name(name)
            } else {
                ("verse".to_owned(), "Verse".to_owned(), "v".to_owned())
            };

        raw_verses.push(RawVerse {
            section_type,
            base_label,
            raw_tag,
            lang,
            chordpro,
        });
    }

    if raw_verses.is_empty() {
        return None;
    }

    // Check if verses carry multiple distinct explicit `lang` attributes.
    let explicit_langs: Vec<String> = {
        let mut seen = Vec::new();
        for v in &raw_verses {
            if let Some(lang) = &v.lang {
                if !seen.contains(lang) {
                    seen.push(lang.clone());
                }
            }
        }
        seen
    };

    let sample_text = format!(
        "{title}\n{}",
        raw_verses
            .iter()
            .map(|v| v.chordpro.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let default_language = explicit_langs
        .first()
        .cloned()
        .unwrap_or_else(|| detect_language(&sample_text));

    let mut languages: BTreeMap<String, LanguageLayer> = BTreeMap::new();
    let mut order_entries: Vec<ParsedVerseOrderEntry> = Vec::new();
    let mut tag_to_id: HashMap<String, String> = HashMap::new();
    let mut used_ids_per_lang: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut type_counters: BTreeMap<String, usize> = BTreeMap::new();

    for verse in raw_verses {
        let lang_key = verse.lang.unwrap_or_else(|| default_language.clone());
        let tag_lower = verse.raw_tag.to_ascii_lowercase();

        // Reuse the same section ID across languages when both languages share e.g. `v1`.
        let id = if explicit_langs.len() > 1 {
            if let Some(existing) = tag_to_id.get(&tag_lower) {
                let lang_used = used_ids_per_lang.entry(lang_key.clone()).or_default();
                if lang_used.insert(existing.clone()) {
                    existing.clone()
                } else {
                    let fresh = next_unique_section_id(
                        &verse.section_type,
                        &verse.raw_tag,
                        lang_used,
                        &mut type_counters,
                    );
                    fresh
                }
            } else {
                let lang_used = used_ids_per_lang.entry(lang_key.clone()).or_default();
                let fresh = next_unique_section_id(
                    &verse.section_type,
                    &verse.raw_tag,
                    lang_used,
                    &mut type_counters,
                );
                tag_to_id.insert(tag_lower.clone(), fresh.clone());
                order_entries.push(ParsedVerseOrderEntry {
                    id: fresh.clone(),
                    section_type: verse.section_type.clone(),
                    aliases: vec![verse.raw_tag.clone(), fresh.clone(), verse.base_label.clone()],
                });
                fresh
            }
        } else {
            let lang_used = used_ids_per_lang.entry(lang_key.clone()).or_default();
            let fresh = next_unique_section_id(
                &verse.section_type,
                &verse.raw_tag,
                lang_used,
                &mut type_counters,
            );
            order_entries.push(ParsedVerseOrderEntry {
                id: fresh.clone(),
                section_type: verse.section_type.clone(),
                aliases: vec![verse.raw_tag.clone(), fresh.clone(), verse.base_label.clone()],
            });
            fresh
        };

        let layer = languages.entry(lang_key).or_insert_with(|| LanguageLayer {
            title: title.to_owned(),
            subtitle: String::new(),
            alt_titles: Vec::new(),
            notes: String::new(),
            copyright: String::new(),
            sections: Vec::new(),
        });

        layer.sections.push(Section {
            id,
            section_type: verse.section_type,
            label: verse.base_label,
            chordpro: verse.chordpro,
        });
    }

    Some((default_language, languages, detected_key, order_entries))
}

fn collect_verse_text(verse_node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for child in verse_node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                out.push_str(t);
            }
        } else if child.is_element() {
            let name = child.tag_name().name();
            if name.eq_ignore_ascii_case("br") {
                out.push('\n');
            } else {
                out.push_str(&collect_verse_text(child));
            }
        }
    }
    out
}

/// Cleans OpenLP verse text (CDATA):
/// - Extracts OpenLP 3.x key hint `[=G]` / `[=F#m]` and removes it from lyrics.
/// - Converts OpenLP slide breaks `[---]` into blank-line breaks and removes optional `[--]`.
/// - Converts legacy `{c}G{/c}` chord tags into `[G]`.
/// - Strips OpenLP HTML-style formatting tags (`{st}`, `{/st}`, `{r}`, `{/r}`, `{su}`, etc.)
///   while preserving ChordPro directives containing `:` (such as `{comment: ...}`).
fn clean_openlp_verse_text(raw: &str) -> (String, Option<String>) {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut detected_key: Option<String> = None;

    // 1. Handle `[=Key]`, `[---]`, `[--]`
    let mut after_brackets = String::with_capacity(normalized.len());
    let mut rest = normalized.as_str();
    while let Some(start) = rest.find('[') {
        after_brackets.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let Some(end) = tail.find(']') else {
            after_brackets.push('[');
            rest = tail;
            continue;
        };
        let inside = &tail[..end];
        if let Some(key_raw) = inside.strip_prefix('=') {
            let key = key_raw.trim();
            if !key.is_empty() && detected_key.is_none() {
                detected_key = Some(key.to_owned());
            }
        } else if inside == "---" {
            if !after_brackets.ends_with("\n\n") {
                if !after_brackets.ends_with('\n') {
                    after_brackets.push('\n');
                }
                after_brackets.push('\n');
            }
        } else if inside == "--" {
            // Optional slide break — remove cleanly.
        } else {
            after_brackets.push('[');
            after_brackets.push_str(inside);
            after_brackets.push(']');
        }
        rest = &tail[end + 1..];
    }
    after_brackets.push_str(rest);

    // 2. Convert legacy `{c}Chord{/c}` / `{ch}Chord{/ch}` and strip OpenLP `{tag}`/`{/tag}`
    let cleaned_tags = strip_openlp_formatting_tags(&after_brackets);

    // 3. Normalize whitespace per line without collapsing intentional slide-break blank lines.
    let mut lines: Vec<String> = Vec::new();
    for line in cleaned_tags.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !lines.is_empty() && !lines.last().is_some_and(|l| l.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(trimmed.to_owned());
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    (lines.join("\n"), detected_key)
}

fn strip_openlp_formatting_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let Some(end) = tail.find('}') else {
            out.push('{');
            rest = tail;
            continue;
        };
        let tag = &tail[..end];
        let after_tag = &tail[end + 1..];

        // Preserve ChordPro directives (`{comment: ...}`, `{soc}`, etc. with colon).
        if tag.contains(':') {
            out.push('{');
            out.push_str(tag);
            out.push('}');
            rest = after_tag;
            continue;
        }

        // Legacy OpenLP 2.x custom chord formatting tag `{c}Am7{/c}` or `{ch}G{/ch}`:
        if tag.eq_ignore_ascii_case("c") || tag.eq_ignore_ascii_case("ch") {
            let close_pat = format!("{{/{}}}", tag);
            if let Some(close_idx) = after_tag.find(&close_pat) {
                let inner = after_tag[..close_idx].trim();
                if inner.starts_with('[') && inner.ends_with(']') {
                    out.push_str(inner);
                } else if !inner.is_empty() && is_chord_token(inner) {
                    out.push('[');
                    out.push_str(inner);
                    out.push(']');
                } else {
                    out.push_str(inner);
                }
                rest = &after_tag[close_idx + close_pat.len()..];
                continue;
            }
        }

        // Strip short OpenLP styling tags like `{st}`, `{/st}`, `{it}`, `{/it}`, `{r}`, `{/r}`, `{su}`, `{cl}`.
        let tag_name = tag.strip_prefix('/').unwrap_or(tag);
        let is_openlp_style_tag = !tag_name.is_empty()
            && tag_name.len() <= 8
            && tag_name.chars().all(|c| c.is_ascii_alphanumeric());
        if is_openlp_style_tag {
            rest = after_tag;
        } else {
            out.push('{');
            out.push_str(tag);
            out.push('}');
            rest = after_tag;
        }
    }
    out.push_str(rest);
    out
}

fn map_openlp_verse_type(vtype: &str) -> (&'static str, &'static str, &'static str) {
    match vtype.trim().to_ascii_lowercase().as_str() {
        "v" | "verse" => ("verse", "Verse", "v"),
        "c" | "chorus" => ("chorus", "Chorus", "c"),
        "b" | "bridge" => ("bridge", "Bridge", "b"),
        "p" | "pre-chorus" | "pre_chorus" => ("pre_chorus", "Pre-Chorus", "p"),
        "i" | "intro" => ("intro", "Intro", "i"),
        "e" | "ending" => ("ending", "Ending", "e"),
        "t" | "tag" => ("tag", "Tag", "t"),
        "r" | "refrain" => ("refrain", "Refrain", "r"),
        "o" | "other" => ("other", "Other", "o"),
        _ => ("other", "Section", "o"),
    }
}

fn classify_openlp_tag_name(name: &str) -> (String, String, String) {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let first_alpha: String = lower.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let rest = &trimmed[first_alpha.len()..];
    let (sec_type, base_label, code) = map_openlp_verse_type(&first_alpha);
    let label = if rest.is_empty() {
        base_label.to_owned()
    } else {
        format!("{base_label} {}", rest.to_ascii_uppercase())
    };
    (sec_type.to_owned(), label, format!("{code}{rest}"))
}

fn next_unique_section_id(
    section_type: &str,
    raw_tag: &str,
    used: &mut BTreeSet<String>,
    counters: &mut BTreeMap<String, usize>,
) -> String {
    let candidate = raw_tag.trim().to_ascii_lowercase();
    if !candidate.is_empty()
        && candidate.chars().all(|c| c.is_ascii_alphanumeric())
        && used.insert(candidate.clone())
    {
        return candidate;
    }

    let prefix = match section_type {
        "verse" => "v",
        "chorus" => "c",
        "refrain" => "r",
        "pre_chorus" => "p",
        "bridge" => "b",
        "intro" => "i",
        "ending" => "e",
        "tag" => "t",
        _ => "o",
    };
    loop {
        let count = counters.entry(prefix.to_owned()).or_insert(0);
        *count += 1;
        let id = format!("{prefix}{count}");
        if used.insert(id.clone()) {
            return id;
        }
    }
}

fn resolve_verse_order(verse_order: &str, entries: &[ParsedVerseOrderEntry]) -> Vec<String> {
    if verse_order.trim().is_empty() {
        return entries.iter().map(|e| e.id.clone()).collect();
    }

    let mut resolved = Vec::new();
    for token in verse_order.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';'));
        if cleaned.is_empty() {
            continue;
        }
        if let Some(entry) = entries.iter().find(|e| {
            e.aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(cleaned))
        }) {
            resolved.push(entry.id.clone());
            continue;
        }
        // Fallback: unnumbered shorthand like `c` -> first chorus (`c1`).
        let (target_type, _, _) = map_openlp_verse_type(cleaned);
        if let Some(entry) = entries.iter().find(|e| e.section_type == target_type) {
            resolved.push(entry.id.clone());
        }
    }

    if resolved.is_empty() {
        entries.iter().map(|e| e.id.clone()).collect()
    } else {
        resolved
    }
}

fn list_tables(conn: &Connection) -> Result<BTreeSet<String>, rusqlite::Error> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut tables = BTreeSet::new();
    for name in rows {
        tables.insert(name?.to_ascii_lowercase());
    }
    Ok(tables)
}

fn list_columns(conn: &Connection, table: &str) -> Result<BTreeSet<String>, rusqlite::Error> {
    let sql = format!("PRAGMA table_info(\"{table}\")");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    let mut cols = BTreeSet::new();
    for name in rows {
        cols.insert(name?.to_ascii_lowercase());
    }
    Ok(cols)
}

fn load_authors(
    conn: &Connection,
    tables: &BTreeSet<String>,
) -> Result<HashMap<i64, Vec<Credit>>, rusqlite::Error> {
    let mut map: HashMap<i64, Vec<Credit>> = HashMap::new();
    if !tables.contains("authors") || !tables.contains("authors_songs") {
        return Ok(map);
    }

    let author_cols = list_columns(conn, "authors")?;
    let link_cols = list_columns(conn, "authors_songs")?;
    if !link_cols.contains("song_id") || !link_cols.contains("author_id") {
        return Ok(map);
    }

    let name_expr = if author_cols.contains("display_name") {
        if author_cols.contains("first_name") && author_cols.contains("last_name") {
            "COALESCE(NULLIF(TRIM(a.display_name), ''), TRIM(COALESCE(a.first_name, '') || ' ' || COALESCE(a.last_name, '')))"
        } else {
            "COALESCE(a.display_name, '')"
        }
    } else if author_cols.contains("first_name") && author_cols.contains("last_name") {
        "TRIM(COALESCE(a.first_name, '') || ' ' || COALESCE(a.last_name, ''))"
    } else {
        return Ok(map);
    };

    let type_expr = if link_cols.contains("author_type") {
        "COALESCE(l.author_type, '')"
    } else if link_cols.contains("type") {
        "COALESCE(l.type, '')"
    } else {
        "''"
    };

    let sql = format!(
        "SELECT l.song_id, {name_expr}, {type_expr} \
         FROM authors_songs l \
         JOIN authors a ON a.id = l.author_id \
         ORDER BY l.song_id ASC, a.id ASC"
    );

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;

    for row in rows {
        let (song_id, name, raw_type) = row?;
        let cleaned = name.trim();
        if cleaned.is_empty() {
            continue;
        }
        let entry = map.entry(song_id).or_default();
        match raw_type.trim().to_ascii_lowercase().as_str() {
            "words" => push_credit(entry, "lyricist", cleaned),
            "music" => push_credit(entry, "composer", cleaned),
            "words+music" | "words and music" => {
                push_credit(entry, "lyricist", cleaned);
                push_credit(entry, "composer", cleaned);
            }
            "translation" => push_credit(entry, "translator", cleaned),
            _ => push_credit(entry, "author", cleaned),
        }
    }

    Ok(map)
}

fn load_songbook_names(
    conn: &Connection,
    tables: &BTreeSet<String>,
) -> Result<HashMap<i64, String>, rusqlite::Error> {
    let mut map = HashMap::new();
    let table_name = if tables.contains("song_books") {
        "song_books"
    } else if tables.contains("songbooks") {
        "songbooks"
    } else {
        return Ok(map);
    };

    let cols = list_columns(conn, table_name)?;
    if !cols.contains("id") || !cols.contains("name") {
        return Ok(map);
    }

    let sql = format!("SELECT id, COALESCE(name, '') FROM \"{table_name}\"");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (id, name) = row?;
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            map.insert(id, trimmed.to_owned());
        }
    }
    Ok(map)
}

fn load_many_to_many_songbooks(
    conn: &Connection,
    tables: &BTreeSet<String>,
) -> Result<HashMap<i64, Vec<Reference>>, rusqlite::Error> {
    let mut map: HashMap<i64, Vec<Reference>> = HashMap::new();
    if !tables.contains("songs_songbooks") {
        return Ok(map);
    }

    let book_table = if tables.contains("song_books") {
        "song_books"
    } else if tables.contains("songbooks") {
        "songbooks"
    } else {
        return Ok(map);
    };

    let link_cols = list_columns(conn, "songs_songbooks")?;
    let fk_col = if link_cols.contains("songbook_id") {
        "songbook_id"
    } else if link_cols.contains("song_book_id") {
        "song_book_id"
    } else {
        return Ok(map);
    };
    if !link_cols.contains("song_id") {
        return Ok(map);
    }
    let entry_expr = if link_cols.contains("entry") {
        "COALESCE(l.entry, '')"
    } else {
        "''"
    };

    let sql = format!(
        "SELECT l.song_id, COALESCE(b.name, ''), {entry_expr} \
         FROM songs_songbooks l \
         JOIN \"{book_table}\" b ON b.id = l.{fk_col} \
         ORDER BY l.song_id ASC, b.id ASC"
    );

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;

    for row in rows {
        let (song_id, book_name, entry) = row?;
        let source = book_name.trim();
        let value = entry.trim();
        if source.is_empty() && value.is_empty() {
            continue;
        }
        let refs = map.entry(song_id).or_default();
        push_unique_reference(
            refs,
            Reference {
                source: if source.is_empty() {
                    "Songbook".to_owned()
                } else {
                    source.to_owned()
                },
                value: value.to_owned(),
            },
        );
    }

    Ok(map)
}

fn load_topics(
    conn: &Connection,
    tables: &BTreeSet<String>,
) -> Result<HashMap<i64, Vec<String>>, rusqlite::Error> {
    let mut map: HashMap<i64, Vec<String>> = HashMap::new();
    if !tables.contains("topics") {
        return Ok(map);
    }

    let link_table = if tables.contains("songs_topics") {
        "songs_topics"
    } else if tables.contains("topics_songs") {
        "topics_songs"
    } else {
        return Ok(map);
    };

    let link_cols = list_columns(conn, link_table)?;
    if !link_cols.contains("song_id") || !link_cols.contains("topic_id") {
        return Ok(map);
    }

    let sql = format!(
        "SELECT l.song_id, COALESCE(t.name, '') \
         FROM \"{link_table}\" l \
         JOIN topics t ON t.id = l.topic_id \
         ORDER BY l.song_id ASC, t.id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (song_id, name) = row?;
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            map.entry(song_id).or_default().push(trimmed.to_owned());
        }
    }

    Ok(map)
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

fn push_unique_reference(refs: &mut Vec<Reference>, candidate: Reference) {
    if !refs.iter().any(|existing| {
        existing.source.eq_ignore_ascii_case(&candidate.source)
            && existing.value.eq_ignore_ascii_case(&candidate.value)
    }) {
        refs.push(candidate);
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

/// Normalizes OpenLP SQLite datetime strings (e.g. `2025-04-10 14:22:31.123456` or
/// `2025-04-10T14:22:31Z`) into whole-second UTC RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`).
fn normalize_openlp_timestamp(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() < 19 {
        return String::new();
    }
    let bytes = trimmed.as_bytes();
    let looks_iso = bytes[4] == b'-'
        && bytes[7] == b'-'
        && (bytes[10] == b' ' || bytes[10] == b'T')
        && bytes[13] == b':'
        && bytes[16] == b':';
    if !looks_iso {
        return String::new();
    }
    let date = &trimmed[..10];
    let time = &trimmed[11..19];
    format!("{date}T{time}Z")
}

fn normalize_lang_code(raw: &str) -> String {
    let cleaned = raw.trim().to_ascii_lowercase();
    let primary = cleaned.split(['-', '_']).next().unwrap_or(&cleaned);
    match primary {
        "deutsch" | "german" | "deu" | "ger" => "de".to_owned(),
        "english" | "eng" => "en".to_owned(),
        "français" | "francais" | "french" | "fra" | "fre" => "fr".to_owned(),
        "español" | "espanol" | "spanish" | "spa" => "es".to_owned(),
        "italiano" | "italian" | "ita" => "it".to_owned(),
        other if other.len() == 2 && other.chars().all(|c| c.is_ascii_alphabetic()) => {
            other.to_owned()
        }
        _ => "en".to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn serialize_in_memory_db(setup_sql: &str) -> Vec<u8> {
        let path = std::env::temp_dir()
            .join(format!("projectorcraft-openlp-test-{}.sqlite", Uuid::new_v4()));
        {
            let conn = Connection::open(&path).expect("create test sqlite db");
            conn.execute_batch(setup_sql).expect("seed test sqlite db");
        }
        let bytes = fs::read(&path).expect("read test sqlite bytes");
        let _ = fs::remove_file(&path);
        bytes
    }

    #[test]
    fn imports_openlp_v2_legacy_schema_with_song_book_id_and_formatting_tags() {
        let db_bytes = serialize_in_memory_db(
            r#"
            CREATE TABLE song_books (
                id INTEGER PRIMARY KEY,
                name VARCHAR(128) NOT NULL,
                publisher VARCHAR(128)
            );
            CREATE TABLE authors (
                id INTEGER PRIMARY KEY,
                first_name VARCHAR(128),
                last_name VARCHAR(128),
                display_name VARCHAR(255) NOT NULL
            );
            CREATE TABLE topics (
                id INTEGER PRIMARY KEY,
                name VARCHAR(128) NOT NULL
            );
            CREATE TABLE songs (
                id INTEGER PRIMARY KEY,
                song_book_id INTEGER,
                title VARCHAR(255) NOT NULL,
                alternate_title VARCHAR(255),
                lyrics TEXT NOT NULL,
                verse_order VARCHAR(128),
                copyright VARCHAR(255),
                comments TEXT,
                ccli_number VARCHAR(64),
                song_number VARCHAR(64),
                theme_name VARCHAR(128)
            );
            CREATE TABLE authors_songs (
                author_id INTEGER NOT NULL,
                song_id INTEGER NOT NULL
            );
            CREATE TABLE songs_topics (
                song_id INTEGER NOT NULL,
                topic_id INTEGER NOT NULL
            );

            INSERT INTO song_books (id, name, publisher) VALUES (1, 'Synthetic Hymnal', 'Demo Press');
            INSERT INTO authors (id, first_name, last_name, display_name) VALUES (1, 'Clara', 'Sample', 'Clara Sample');
            INSERT INTO topics (id, name) VALUES (1, 'Morning'), (2, 'Gratitude');
            INSERT INTO songs (id, song_book_id, title, alternate_title, lyrics, verse_order, copyright, comments, ccli_number, song_number, theme_name)
            VALUES (
                1,
                1,
                'Sunrise Melody',
                'Dawn Song',
                '<?xml version=''1.0'' encoding=''UTF-8''?><song version="1.0"><lyrics><verse label="1" type="v"><![CDATA[{st}Golden light{/st} breaks on the hill[---]Every valley wakes to sing]]></verse><verse label="1" type="c"><![CDATA[Raise your voice with {c}G{/c}joy today]]></verse></lyrics></song>',
                'v1 c1',
                '© 2020 Synthetic Press',
                'Play softly on verse 1.',
                '445566',
                '108',
                'Blue Sky Theme'
            );
            INSERT INTO authors_songs (author_id, song_id) VALUES (1, 1);
            INSERT INTO songs_topics (song_id, topic_id) VALUES (1, 1), (1, 2);
            "#,
        );

        let songs = import_bytes(&db_bytes, "songs.sqlite").expect("import OpenLP v2 db");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        let layer = &song.languages["en"];
        assert_eq!(layer.title, "Sunrise Melody");
        assert_eq!(layer.alt_titles, vec!["Dawn Song"]);
        assert_eq!(layer.notes, "Play softly on verse 1.");

        assert_eq!(song.metadata.copyright, "2020 Synthetic Press");
        assert_eq!(song.metadata.credits.len(), 1);
        assert_eq!(song.metadata.credits[0].role, "author");
        assert_eq!(song.metadata.credits[0].name, "Clara Sample");
        assert_eq!(song.metadata.categories, vec!["Morning", "Gratitude"]);
        assert_eq!(song.metadata.legal_refs[0].scheme, "CCLI");
        assert_eq!(song.metadata.legal_refs[0].value, "445566");
        assert_eq!(song.metadata.references.len(), 1);
        assert_eq!(song.metadata.references[0].source, "Synthetic Hymnal");
        assert_eq!(song.metadata.references[0].value, "108");

        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1"]);
        assert_eq!(layer.sections.len(), 2);
        assert_eq!(
            layer.sections[0].chordpro,
            "Golden light breaks on the hill\n\nEvery valley wakes to sing"
        );
        assert_eq!(
            layer.sections[1].chordpro,
            "Raise your voice with [G]joy today"
        );
    }

    #[test]
    fn imports_openlp_v3_schema_with_author_types_songbooks_chords_key_and_skips_temporary() {
        let db_bytes = serialize_in_memory_db(
            r#"
            CREATE TABLE song_books (
                id INTEGER PRIMARY KEY,
                name VARCHAR(128) NOT NULL,
                publisher VARCHAR(128)
            );
            CREATE TABLE songs_songbooks (
                songbook_id INTEGER NOT NULL,
                song_id INTEGER NOT NULL,
                entry VARCHAR(255) NOT NULL
            );
            CREATE TABLE authors (
                id INTEGER PRIMARY KEY,
                first_name VARCHAR(128),
                last_name VARCHAR(128),
                display_name VARCHAR(255) NOT NULL
            );
            CREATE TABLE authors_songs (
                author_id INTEGER NOT NULL,
                song_id INTEGER NOT NULL,
                author_type VARCHAR(255) NOT NULL DEFAULT ''
            );
            CREATE TABLE topics (
                id INTEGER PRIMARY KEY,
                name VARCHAR(128) NOT NULL
            );
            CREATE TABLE songs_topics (
                song_id INTEGER NOT NULL,
                topic_id INTEGER NOT NULL
            );
            CREATE TABLE songs (
                id INTEGER PRIMARY KEY,
                title VARCHAR(255) NOT NULL,
                alternate_title VARCHAR(255),
                lyrics TEXT NOT NULL,
                verse_order VARCHAR(128),
                copyright VARCHAR(255),
                comments TEXT,
                ccli_number VARCHAR(64),
                temporary BOOLEAN DEFAULT 0,
                create_date DATETIME,
                last_modified DATETIME,
                is_favourite BOOLEAN DEFAULT 0
            );

            INSERT INTO song_books (id, name, publisher) VALUES (1, 'Liederbuch Nord', 'Nord'), (2, 'Junge Lieder', 'Sued');
            INSERT INTO authors (id, display_name) VALUES
                (1, 'Lukas Text'),
                (2, 'Mira Melodie'),
                (3, 'Jonas Beides'),
                (4, 'Eva Transfer');
            INSERT INTO topics (id, name) VALUES (1, 'Lobpreis');

            INSERT INTO songs (id, title, alternate_title, lyrics, verse_order, copyright, comments, ccli_number, temporary, create_date, last_modified, is_favourite)
            VALUES (
                1,
                'Morgenlied am See',
                'Ruhiges Wasser',
                '<?xml version=''1.0'' encoding=''UTF-8''?><song version="1.0"><lyrics><verse label="1" type="v"><![CDATA[[=D][D]Klarer Himmel überm [G]See,[--]
[Bm7]Frieden liegt auf [A4]diesem Weg.]]></verse><verse label="1" type="c"><![CDATA[[G]Wir singen [A]froh das neue [D]Lied.]]></verse></lyrics></song>',
                'v1 c1 v1',
                '2025 Beispiel Verlag',
                'Ruhiges Tempo.',
                '778899',
                0,
                '2025-03-15 09:30:45.123456',
                '2026-01-20 18:05:12',
                1
            );

            INSERT INTO songs (id, title, lyrics, temporary)
            VALUES (
                2,
                'Temporary Service Song',
                '<?xml version=''1.0'' encoding=''UTF-8''?><song version="1.0"><lyrics><verse label="1" type="v"><![CDATA[Skip me]]></verse></lyrics></song>',
                1
            );

            INSERT INTO authors_songs (author_id, song_id, author_type) VALUES
                (1, 1, 'words'),
                (2, 1, 'music'),
                (3, 1, 'words+music'),
                (4, 1, 'translation');
            INSERT INTO songs_songbooks (songbook_id, song_id, entry) VALUES
                (1, 1, '42'),
                (2, 1, '115a');
            INSERT INTO songs_topics (song_id, topic_id) VALUES (1, 1);
            "#,
        );

        let songs = import_bytes(&db_bytes, "songs.sqlite").expect("import OpenLP v3 db");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "de");
        assert_eq!(song.musical.original_key, "D");
        assert_eq!(song.musical.default_arrangement, vec!["v1", "c1", "v1"]);
        assert_eq!(song.technical.created_at, "2025-03-15T09:30:45Z");
        assert_eq!(song.technical.updated_at, "2026-01-20T18:05:12Z");
        assert_eq!(song.metadata.tags, vec!["Favourite"]);
        assert_eq!(song.metadata.categories, vec!["Lobpreis"]);
        assert_eq!(song.metadata.references.len(), 2);
        assert_eq!(song.metadata.references[0].source, "Liederbuch Nord");
        assert_eq!(song.metadata.references[0].value, "42");
        assert_eq!(song.metadata.references[1].source, "Junge Lieder");
        assert_eq!(song.metadata.references[1].value, "115a");

        // Author types mapped cleanly (`words+music` produces both lyricist & composer)
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "lyricist" && c.name == "Lukas Text"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "composer" && c.name == "Mira Melodie"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "lyricist" && c.name == "Jonas Beides"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "composer" && c.name == "Jonas Beides"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "translator" && c.name == "Eva Transfer"));

        let v1 = &song.languages["de"].sections[0];
        assert!(!v1.chordpro.contains("[=D]"));
        assert!(!v1.chordpro.contains("[--]"));
        assert!(v1
            .chordpro
            .starts_with("[D]Klarer Himmel überm [G]See,\n[Bm7]Frieden liegt auf [A4]diesem Weg."));
    }

    #[test]
    fn imports_bilingual_verses_and_openlyrics_rows_inside_openlp_db() {
        let db_bytes = serialize_in_memory_db(
            r#"
            CREATE TABLE songs (
                id INTEGER PRIMARY KEY,
                title VARCHAR(255) NOT NULL,
                lyrics TEXT NOT NULL,
                verse_order VARCHAR(128)
            );
            INSERT INTO songs (id, title, lyrics, verse_order) VALUES (
                1,
                'Bridge of Light',
                '<?xml version=''1.0'' encoding=''UTF-8''?><song version="1.0"><lyrics><verse label="1" type="v" lang="en"><![CDATA[Light across the hills]]></verse><verse label="1" type="v" lang="de"><![CDATA[Licht über den Hügeln]]></verse></lyrics></song>',
                'v1'
            );
            "#,
        );

        let songs = import_bytes(&db_bytes, "songs.sqlite").expect("import bilingual OpenLP db");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];
        assert_eq!(song.languages.len(), 2);
        assert_eq!(song.languages["en"].sections[0].id, "v1");
        assert_eq!(song.languages["de"].sections[0].id, "v1");
        assert_eq!(song.languages["de"].sections[0].chordpro, "Licht über den Hügeln");
    }

    #[test]
    fn rejects_non_sqlite_and_non_openlp_databases() {
        assert!(matches!(
            import_bytes(b"not a sqlite file", "song.txt"),
            Err(OpenLpError::NotOpenLp)
        ));

        let foreign_db = serialize_in_memory_db("CREATE TABLE notes (id INTEGER, body TEXT);");
        assert!(matches!(
            import_bytes(&foreign_db, "other.sqlite"),
            Err(OpenLpError::NotOpenLp)
        ));
    }
}
