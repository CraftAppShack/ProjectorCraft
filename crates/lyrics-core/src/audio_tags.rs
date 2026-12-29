//! Audio / media file metadata tag importer powered by `lofty`.
//!
//! Reads rich metadata (and optional embedded lyrics) from all audio/media containers
//! supported by `lofty`: MP3, FLAC, Ogg Vorbis, Opus, WAV, MP4/M4A, AAC, AIFF, WavPack,
//! APE, Musepack, Speex, DSF, and DFF.
//!
//! Also provides [`merge_audio_tags_into_song`] so the desktop UI can offer either creating
//! a new song or non-destructively enriching the currently open song with tags from a
//! media file.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::Cursor;
use std::path::Path;

use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};
use uuid::Uuid;

use crate::lrc;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, LegalRef, Metadata, Musical, Reference, Section,
    Song, Technical, sanitize_slug,
};

/// Errors produced when reading tags from an audio/media file.
#[derive(Debug)]
pub enum AudioTagsError {
    UnsupportedOrInvalidMedia(String),
    NoMetadataFound,
}

impl fmt::Display for AudioTagsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOrInvalidMedia(msg) => {
                write!(f, "Could not read audio/media file tags: {msg}")
            }
            Self::NoMetadataFound => {
                write!(f, "Audio/media file contains no readable metadata tags")
            }
        }
    }
}

impl std::error::Error for AudioTagsError {}

/// Summary of how many fields were enriched when merging audio tags into an existing [`Song`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeTagSummary {
    pub fields_updated: usize,
    pub imported_lyrics: bool,
}

/// Imports tags (and optional embedded lyrics) from an audio/media file into a ProjectorCraft [`Song`].
pub fn import_bytes(bytes: &[u8], filename: &str) -> Result<Vec<Song>, AudioTagsError> {
    if bytes.is_empty() {
        return Err(AudioTagsError::UnsupportedOrInvalidMedia(
            "empty input".to_owned(),
        ));
    }

    let tagged_file = probe_audio_bytes(bytes, filename)?;
    let duration_secs = tagged_file.properties().duration().as_secs();

    // Order tags so the primary tag has precedence, followed by any secondary tags (e.g. ID3v1/APEv2/RIFF INFO).
    let mut ordered_tags: Vec<&Tag> = Vec::new();
    if let Some(primary) = tagged_file.primary_tag() {
        ordered_tags.push(primary);
    }
    for tag in tagged_file.tags() {
        if !ordered_tags
            .iter()
            .any(|existing| std::ptr::eq(*existing, tag))
        {
            ordered_tags.push(tag);
        }
    }

    let first_string = |keys: &[ItemKey]| -> Option<String> {
        for tag in &ordered_tags {
            for key in keys {
                if let Some(val) = tag.get_string(*key) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_owned());
                    }
                }
            }
        }
        None
    };

    let all_strings = |keys: &[ItemKey]| -> Vec<String> {
        let mut out = Vec::new();
        for tag in &ordered_tags {
            for key in keys {
                for val in tag.get_strings(*key) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty()
                        && !out.iter().any(|e: &String| e.eq_ignore_ascii_case(trimmed))
                    {
                        out.push(trimmed.to_owned());
                    }
                }
            }
        }
        out
    };

    let raw_title = first_string(&[ItemKey::TrackTitle]).unwrap_or_default();
    let subtitle = first_string(&[ItemKey::TrackSubtitle]).unwrap_or_default();

    let mut metadata = Metadata::default();
    let mut musical = Musical::default();
    let mut notes_parts: Vec<String> = Vec::new();

    for artist in all_strings(&[ItemKey::TrackArtist, ItemKey::TrackArtists]) {
        for name in artist.split([';', '\n']) {
            push_credit(&mut metadata.credits, "artist", name);
        }
    }
    if metadata.credits.is_empty() {
        for artist in all_strings(&[ItemKey::AlbumArtist, ItemKey::AlbumArtists]) {
            for name in artist.split([';', '\n']) {
                push_credit(&mut metadata.credits, "artist", name);
            }
        }
    }
    for composer in all_strings(&[ItemKey::Composer]) {
        for name in composer.split([';', '\n']) {
            push_credit(&mut metadata.credits, "composer", name);
        }
    }
    for lyricist in all_strings(&[ItemKey::Lyricist, ItemKey::OriginalLyricist]) {
        for name in lyricist.split([';', '\n']) {
            push_credit(&mut metadata.credits, "lyricist", name);
        }
    }
    for arranger in all_strings(&[ItemKey::Arranger]) {
        for name in arranger.split([';', '\n']) {
            push_credit(&mut metadata.credits, "arranger", name);
        }
    }
    for publisher in all_strings(&[ItemKey::Publisher, ItemKey::Label]) {
        for name in publisher.split([';', '\n']) {
            push_credit(&mut metadata.credits, "publisher", name);
        }
    }

    if let Some(album) = first_string(&[ItemKey::AlbumTitle]) {
        metadata.album = album;
    }
    if let Some(track) = ordered_tags.iter().find_map(|tag| tag.track()) {
        metadata.track_number = track.to_string();
    } else if let Some(track) = first_string(&[ItemKey::TrackNumber]) {
        let number = track.split('/').next().unwrap_or(&track).trim();
        let digits: String = number.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            metadata.track_number = digits.trim_start_matches('0').to_owned();
            if metadata.track_number.is_empty() {
                metadata.track_number = digits;
            }
        }
    }
    if let Some(date_raw) = first_string(&[
        ItemKey::OriginalReleaseDate,
        ItemKey::RecordingDate,
        ItemKey::ReleaseDate,
        ItemKey::Year,
    ]) {
        if let Some(year) = extract_four_digit_year(&date_raw) {
            metadata.year = year;
        }
    }
    for genre_raw in all_strings(&[ItemKey::Genre]) {
        for part in genre_raw.split([';', ',']) {
            let cleaned = part.trim();
            if !cleaned.is_empty()
                && !metadata
                    .genres
                    .iter()
                    .any(|g| g.eq_ignore_ascii_case(cleaned))
            {
                metadata.genres.push(cleaned.to_owned());
            }
        }
    }
    if let Some(copyright) = first_string(&[ItemKey::CopyrightMessage]) {
        metadata.copyright = strip_leading_copyright_symbol(&copyright);
    }
    if let Some(isrc) = first_string(&[ItemKey::Isrc]) {
        push_legal_ref(&mut metadata.legal_refs, "ISRC", &isrc);
    }
    if let Some(mbid) = first_string(&[
        ItemKey::MusicBrainzRecordingId,
        ItemKey::MusicBrainzWorkId,
        ItemKey::MusicBrainzTrackId,
    ]) {
        push_external_ref(&mut metadata.external_refs, "musicbrainz", &mbid);
    }

    if let Some(bpm_raw) = first_string(&[ItemKey::IntegerBpm, ItemKey::Bpm]) {
        let normalized = bpm_raw.replace(',', ".");
        if let Ok(val) = normalized.parse::<f64>() {
            let rounded = val.round() as u32;
            if (20..=300).contains(&rounded) {
                musical.bpm = rounded.to_string();
            }
        }
    }
    if let Some(key_raw) = first_string(&[ItemKey::InitialKey]) {
        let cleaned = normalize_musical_key(&key_raw);
        if !cleaned.is_empty() {
            musical.original_key = cleaned;
        }
    }
    if duration_secs > 0 {
        musical.duration = format_duration_secs(duration_secs);
    }

    for comment in all_strings(&[ItemKey::Comment, ItemKey::Description]) {
        if !notes_parts.iter().any(|n| n == &comment) {
            notes_parts.push(comment);
        }
    }

    // Extract optional embedded lyrics (`ItemKey::Lyrics` or `ItemKey::UnsyncLyrics`)
    let embedded_lyrics = first_string(&[ItemKey::Lyrics, ItemKey::UnsyncLyrics]);
    let (sections, arrangement) = match embedded_lyrics.as_deref() {
        Some(raw_lyrics) => parse_embedded_lyrics(raw_lyrics, filename),
        None => (Vec::new(), Vec::new()),
    };

    // Ensure the media file actually yielded at least some metadata, duration, or lyrics.
    let has_any_info = !raw_title.is_empty()
        || !subtitle.is_empty()
        || !metadata.credits.is_empty()
        || !metadata.album.is_empty()
        || !metadata.year.is_empty()
        || !metadata.genres.is_empty()
        || !metadata.copyright.is_empty()
        || !metadata.legal_refs.is_empty()
        || !metadata.external_refs.is_empty()
        || !musical.bpm.is_empty()
        || !musical.original_key.is_empty()
        || !musical.duration.is_empty()
        || !notes_parts.is_empty()
        || !sections.is_empty();

    if !has_any_info {
        return Err(AudioTagsError::NoMetadataFound);
    }

    let title = if raw_title.is_empty() {
        fallback_title_from_filename(filename)
    } else {
        raw_title
    };

    musical.default_arrangement = arrangement;

    let explicit_lang =
        first_string(&[ItemKey::Language]).and_then(|raw| normalize_audio_language(&raw));
    let sample = format!(
        "{title}\n{}\n{}",
        metadata.album,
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
            subtitle,
            alt_titles: Vec::new(),
            notes: notes_parts.join("\n"),
            copyright: String::new(),
            sections,
        },
    );

    Ok(vec![Song {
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
    }])
}

/// Non-destructively merges metadata tags (and embedded lyrics when the target song currently
/// has no lyrics) from an audio-tag [`Song`] into `target`.
pub fn merge_audio_tags_into_song(
    target: &mut Song,
    active_language: &str,
    incoming: &Song,
) -> MergeTagSummary {
    let mut summary = MergeTagSummary::default();

    // 1. Metadata scalar fields (fill only if missing)
    if target.metadata.album.trim().is_empty() && !incoming.metadata.album.trim().is_empty() {
        target.metadata.album = incoming.metadata.album.clone();
        summary.fields_updated += 1;
    }
    if target.metadata.track_number.trim().is_empty()
        && !incoming.metadata.track_number.trim().is_empty()
    {
        target.metadata.track_number = incoming.metadata.track_number.clone();
        summary.fields_updated += 1;
    }
    if target.metadata.year.trim().is_empty() && !incoming.metadata.year.trim().is_empty() {
        target.metadata.year = incoming.metadata.year.clone();
        summary.fields_updated += 1;
    }
    if target.metadata.copyright.trim().is_empty()
        && !incoming.metadata.copyright.trim().is_empty()
    {
        target.metadata.copyright = incoming.metadata.copyright.clone();
        summary.fields_updated += 1;
    }

    // 2. Metadata collections (deduplicated union)
    for credit in &incoming.metadata.credits {
        let before = target.metadata.credits.len();
        push_credit(&mut target.metadata.credits, &credit.role, &credit.name);
        if target.metadata.credits.len() > before {
            summary.fields_updated += 1;
        }
    }
    for genre in &incoming.metadata.genres {
        if !target
            .metadata
            .genres
            .iter()
            .any(|g| g.eq_ignore_ascii_case(genre))
        {
            target.metadata.genres.push(genre.clone());
            summary.fields_updated += 1;
        }
    }
    for legal in &incoming.metadata.legal_refs {
        let before = target.metadata.legal_refs.len();
        push_legal_ref(&mut target.metadata.legal_refs, &legal.scheme, &legal.value);
        if target.metadata.legal_refs.len() > before {
            summary.fields_updated += 1;
        }
    }
    for ext in &incoming.metadata.external_refs {
        let before = target.metadata.external_refs.len();
        push_external_ref(&mut target.metadata.external_refs, &ext.source, &ext.value);
        if target.metadata.external_refs.len() > before {
            summary.fields_updated += 1;
        }
    }

    // 3. Musical metadata (fill only if empty)
    if target.musical.bpm.trim().is_empty() && !incoming.musical.bpm.trim().is_empty() {
        target.musical.bpm = incoming.musical.bpm.clone();
        summary.fields_updated += 1;
    }
    if target.musical.original_key.trim().is_empty()
        && !incoming.musical.original_key.trim().is_empty()
    {
        target.musical.original_key = incoming.musical.original_key.clone();
        summary.fields_updated += 1;
    }
    if target.musical.duration.trim().is_empty() && !incoming.musical.duration.trim().is_empty() {
        target.musical.duration = incoming.musical.duration.clone();
        summary.fields_updated += 1;
    }

    // 4. Language-layer fields (title if empty/untitled, subtitle, notes, and lyrics only if target has none)
    if let Some(in_layer) = incoming.languages.get(&incoming.default_language) {
        let target_lang = if target.languages.contains_key(active_language) {
            active_language.to_owned()
        } else if !target.default_language.is_empty() {
            target.default_language.clone()
        } else {
            incoming.default_language.clone()
        };
        let t_layer = target.languages.entry(target_lang).or_default();

        if (t_layer.title.trim().is_empty() || t_layer.title.eq_ignore_ascii_case("Untitled Song"))
            && !in_layer.title.trim().is_empty()
        {
            t_layer.title = in_layer.title.clone();
            if target.slug.trim().is_empty() {
                target.slug = sanitize_slug(&t_layer.title);
            }
            summary.fields_updated += 1;
        }
        if t_layer.subtitle.trim().is_empty() && !in_layer.subtitle.trim().is_empty() {
            t_layer.subtitle = in_layer.subtitle.clone();
            summary.fields_updated += 1;
        }
        if !in_layer.notes.trim().is_empty() && !t_layer.notes.contains(in_layer.notes.trim()) {
            if !t_layer.notes.trim().is_empty() {
                t_layer.notes.push('\n');
            }
            t_layer.notes.push_str(in_layer.notes.trim());
            summary.fields_updated += 1;
        }

        let target_has_lyrics = t_layer
            .sections
            .iter()
            .any(|s| !s.chordpro.trim().is_empty());
        if !target_has_lyrics && !in_layer.sections.is_empty() {
            t_layer.sections = in_layer.sections.clone();
            if target.musical.default_arrangement.is_empty() {
                target.musical.default_arrangement = incoming.musical.default_arrangement.clone();
            }
            summary.fields_updated += 1;
            summary.imported_lyrics = true;
        }
    }

    summary
}

fn probe_audio_bytes(
    bytes: &[u8],
    filename: &str,
) -> Result<lofty::file::TaggedFile, AudioTagsError> {
    // 1. Try content-based probing first (most reliable even with mismatched extensions).
    if let Ok(probe) = Probe::new(Cursor::new(bytes)).guess_file_type() {
        if probe.file_type().is_some() {
            if let Ok(tf) = probe.read() {
                return Ok(tf);
            }
        }
    }

    // 2. Fallback: hint FileType from the filename extension.
    if let Some(ft) = FileType::from_path(Path::new(filename)) {
        return Probe::with_file_type(Cursor::new(bytes), ft)
            .read()
            .map_err(|e| AudioTagsError::UnsupportedOrInvalidMedia(e.to_string()));
    }

    Err(AudioTagsError::UnsupportedOrInvalidMedia(
        "unrecognized audio/media container format".to_owned(),
    ))
}

fn parse_embedded_lyrics(raw: &str, filename: &str) -> (Vec<Section>, Vec<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // If the embedded lyrics look like synchronized LRC (`[00:12.34]`), reuse our LRC parser!
    if trimmed.contains("[0") && trimmed.contains("]") {
        if let Ok(lrc_song) = lrc::parse_lrc(trimmed, filename) {
            if let Some(layer) = lrc_song.languages.get(&lrc_song.default_language) {
                if !layer.sections.is_empty() {
                    return (
                        layer.sections.clone(),
                        lrc_song.musical.default_arrangement.clone(),
                    );
                }
            }
        }
    }

    // Otherwise parse plain multiline lyrics with optional `[Section]` headers and stanza breaks.
    let normalized = trimmed.replace("\r\n", "\n").replace('\r', "\n");
    let mut raw_stanzas: Vec<(Option<(String, String)>, Vec<String>)> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut current_header: Option<(String, String)> = None;

    for line in normalized.lines() {
        let t = line.trim();
        if t.is_empty() {
            if !current_lines.is_empty() {
                raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            continue;
        }
        if let Some(header) = parse_bracket_section_header(t) {
            if !current_lines.is_empty() {
                raw_stanzas.push((current_header.take(), std::mem::take(&mut current_lines)));
            }
            current_header = Some(header);
            continue;
        }
        current_lines.push(t.to_owned());
    }
    if !current_lines.is_empty() {
        raw_stanzas.push((current_header, current_lines));
    }

    let mut freq: HashMap<String, usize> = HashMap::new();
    for (_, lines) in &raw_stanzas {
        let key = lines
            .iter()
            .map(|l| l.trim().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
        *freq.entry(key).or_insert(0) += 1;
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut arrangement: Vec<String> = Vec::new();
    let mut counters: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen: HashMap<(String, String), String> = HashMap::new();

    for (header_opt, lines) in raw_stanzas {
        let body = lines.join("\n");
        let norm = lines
            .iter()
            .map(|l| l.trim().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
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

        let prefix = match sec_type.as_str() {
            "chorus" => "c",
            "refrain" => "r",
            "pre_chorus" => "p",
            "post_chorus" => "pc",
            "bridge" => "b",
            "intro" => "i",
            "outro" => "o",
            "coda" => "co",
            "tag" => "t",
            _ => "v",
        };
        let count = counters.entry(prefix.to_owned()).or_insert(0);
        *count += 1;
        let id = format!("{prefix}{count}");
        let label = explicit_label.unwrap_or_else(|| match sec_type.as_str() {
            "chorus" if *count == 1 => "Chorus".to_owned(),
            "chorus" => format!("Chorus {count}"),
            _ => format!("Verse {count}"),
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
        ("post-chorus", "post_chorus", "Post-Chorus"),
        ("chorus", "chorus", "Chorus"),
        ("refrain", "refrain", "Refrain"),
        ("bridge", "bridge", "Bridge"),
        ("brücke", "bridge", "Bridge"),
        ("verse", "verse", "Verse"),
        ("strophe", "verse", "Verse"),
        ("intro", "intro", "Intro"),
        ("outro", "outro", "Outro"),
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

fn extract_four_digit_year(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() >= 4 && trimmed.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        return Some(trimmed[..4].to_owned());
    }
    None
}

fn normalize_musical_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 8 {
        return String::new();
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if !matches!(first.to_ascii_uppercase(), 'A'..='G' | 'H') {
        return trimmed.to_owned();
    }
    let rest: String = chars.collect();
    let root = if first.eq_ignore_ascii_case(&'H') {
        'B'
    } else {
        first.to_ascii_uppercase()
    };
    let rest_lower = rest.trim().to_ascii_lowercase();
    let suffix = match rest_lower.as_str() {
        "" | "maj" | "major" => "",
        "m" | "min" | "minor" => "m",
        "#" | "#maj" => "#",
        "#m" | "#min" => "#m",
        "b" | "bmaj" => "b",
        "bm" | "bmin" => "bm",
        _ => return format!("{root}{rest}"),
    };
    format!("{root}{suffix}")
}

fn normalize_audio_language(raw: &str) -> Option<String> {
    let first = raw
        .split([',', ';', '/', ' '])
        .next()?
        .trim()
        .to_ascii_lowercase();
    match first.as_str() {
        "en" | "eng" | "english" | "englisch" => Some("en".to_owned()),
        "de" | "deu" | "ger" | "german" | "deutsch" => Some("de".to_owned()),
        "fr" | "fra" | "fre" | "french" | "français" => Some("fr".to_owned()),
        "es" | "spa" | "spanish" | "español" => Some("es".to_owned()),
        "it" | "ita" | "italian" | "italiano" => Some("it".to_owned()),
        "pt" | "por" | "portuguese" => Some("pt".to_owned()),
        "nl" | "nld" | "dut" | "dutch" => Some("nl".to_owned()),
        "pl" | "pol" | "polish" => Some("pl".to_owned()),
        "sv" | "swe" | "swedish" => Some("sv".to_owned()),
        "la" | "lat" | "latin" => Some("la".to_owned()),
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

fn format_duration_secs(total_secs: u64) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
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

fn push_legal_ref(refs: &mut Vec<LegalRef>, scheme: &str, value: &str) {
    let cleaned = value.trim();
    if cleaned.is_empty() {
        return;
    }
    if !refs
        .iter()
        .any(|r| r.scheme.eq_ignore_ascii_case(scheme) && r.value.eq_ignore_ascii_case(cleaned))
    {
        refs.push(LegalRef {
            scheme: scheme.to_owned(),
            value: cleaned.to_owned(),
        });
    }
}

fn push_external_ref(refs: &mut Vec<Reference>, source: &str, value: &str) {
    let cleaned = value.trim();
    if cleaned.is_empty() {
        return;
    }
    if !refs
        .iter()
        .any(|r| r.source.eq_ignore_ascii_case(source) && r.value.eq_ignore_ascii_case(cleaned))
    {
        refs.push(Reference {
            source: source.to_owned(),
            value: cleaned.to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::tag::{TagExt, TagType};

    /// Builds a minimal, synthetic WAV file (RIFF WAVE + 1 second of silence + ID3v2 chunk)
    /// cleanly in memory using `lofty` itself — zero copyrighted or real-world audio needed.
    fn build_synthetic_wav_with_id3(include_lyrics: bool) -> Vec<u8> {
        let mut id3 = Tag::new(TagType::Id3v2);
        id3.insert_text(ItemKey::TrackTitle, "Acoustic Horizon".to_owned());
        id3.insert_text(ItemKey::TrackSubtitle, "Live Session".to_owned());
        id3.insert_text(ItemKey::TrackArtist, "Maya Example".to_owned());
        id3.insert_text(ItemKey::Composer, "Lukas Demo".to_owned());
        id3.insert_text(ItemKey::AlbumTitle, "Morning Echoes".to_owned());
        id3.set_track(4);
        id3.insert_text(ItemKey::RecordingDate, "2025-06-15".to_owned());
        id3.insert_text(ItemKey::Genre, "Acoustic; Folk".to_owned());
        id3.insert_text(ItemKey::IntegerBpm, "108".to_owned());
        id3.insert_text(ItemKey::InitialKey, "Gm".to_owned());
        id3.insert_text(ItemKey::Isrc, "USXXX2500001".to_owned());
        id3.insert_text(
            ItemKey::CopyrightMessage,
            "© 2025 Synthetic Records".to_owned(),
        );
        id3.insert_text(ItemKey::Language, "eng".to_owned());

        if include_lyrics {
            id3.insert_text(
                ItemKey::UnsyncLyrics,
                "[Verse 1]\nQuiet morning across the bay\n\n[Chorus]\nSing into the sunrise"
                    .to_owned(),
            );
        }

        let mut id3_bytes = Vec::new();
        id3.dump_to(&mut id3_bytes, WriteOptions::default())
            .expect("serialize ID3v2");

        // Build minimal PCM WAV (8000 Hz, mono, 8-bit, 8000 samples = 1 second) + `id3 ` chunk
        let sample_rate: u32 = 8000;
        let data_len: u32 = 8000;
        let mut fmt_chunk = Vec::new();
        fmt_chunk.extend_from_slice(b"fmt ");
        fmt_chunk.extend_from_slice(&16u32.to_le_bytes());
        fmt_chunk.extend_from_slice(&1u16.to_le_bytes()); // PCM
        fmt_chunk.extend_from_slice(&1u16.to_le_bytes()); // 1 channel
        fmt_chunk.extend_from_slice(&sample_rate.to_le_bytes());
        fmt_chunk.extend_from_slice(&sample_rate.to_le_bytes()); // byte rate
        fmt_chunk.extend_from_slice(&1u16.to_le_bytes()); // block align
        fmt_chunk.extend_from_slice(&8u16.to_le_bytes()); // bits per sample

        let mut data_chunk = Vec::new();
        data_chunk.extend_from_slice(b"data");
        data_chunk.extend_from_slice(&data_len.to_le_bytes());
        data_chunk.resize(8 + data_len as usize, 128);

        let mut id3_chunk = Vec::new();
        id3_chunk.extend_from_slice(b"id3 ");
        id3_chunk.extend_from_slice(&(id3_bytes.len() as u32).to_le_bytes());
        id3_chunk.extend_from_slice(&id3_bytes);
        if id3_bytes.len() % 2 == 1 {
            id3_chunk.push(0);
        }

        let body_len = 4 + fmt_chunk.len() + data_chunk.len() + id3_chunk.len();
        let mut wav = Vec::with_capacity(8 + body_len);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(body_len as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(&fmt_chunk);
        wav.extend_from_slice(&data_chunk);
        wav.extend_from_slice(&id3_chunk);
        wav
    }

    #[test]
    fn imports_rich_id3v2_metadata_duration_and_optional_lyrics_from_audio_file() {
        let wav = build_synthetic_wav_with_id3(true);
        let songs = import_bytes(&wav, "acoustic_horizon.wav").expect("read WAV tags");
        assert_eq!(songs.len(), 1);
        let song = &songs[0];

        assert_eq!(song.default_language, "en");
        assert_eq!(song.languages["en"].title, "Acoustic Horizon");
        assert_eq!(song.languages["en"].subtitle, "Live Session");
        assert_eq!(song.metadata.album, "Morning Echoes");
        assert_eq!(song.metadata.track_number, "4");
        assert_eq!(song.metadata.year, "2025");
        assert_eq!(song.metadata.copyright, "2025 Synthetic Records");
        assert_eq!(song.musical.bpm, "108");
        assert_eq!(song.musical.original_key, "Gm");
        assert_eq!(song.musical.duration, "0:01");
        assert!(song
            .metadata
            .legal_refs
            .iter()
            .any(|r| r.scheme == "ISRC" && r.value == "USXXX2500001"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "artist" && c.name == "Maya Example"));
        assert!(song
            .metadata
            .credits
            .iter()
            .any(|c| c.role == "composer" && c.name == "Lukas Demo"));
        assert_eq!(song.languages["en"].sections.len(), 2);
        assert_eq!(song.languages["en"].sections[1].section_type, "chorus");
    }

    #[test]
    fn merges_audio_tags_non_destructively_into_existing_song() {
        let wav = build_synthetic_wav_with_id3(false);
        let incoming = import_bytes(&wav, "acoustic_horizon.wav")
            .expect("read WAV tags")
            .remove(0);
        assert!(incoming.languages["en"].sections.is_empty());

        let mut existing = Song::default();
        existing.default_language = "en".to_owned();
        existing.languages.insert(
            "en".to_owned(),
            LanguageLayer {
                title: "Existing Title".to_owned(),
                sections: vec![Section {
                    id: "v1".to_owned(),
                    section_type: "verse".to_owned(),
                    label: "Verse 1".to_owned(),
                    chordpro: "[Gm]Keep my existing chords".to_owned(),
                }],
                ..Default::default()
            },
        );
        existing.musical.original_key = "Am".to_owned();

        let summary = merge_audio_tags_into_song(&mut existing, "en", &incoming);
        assert!(summary.fields_updated >= 7);
        assert!(!summary.imported_lyrics);
        // Existing title, key, and lyrics are preserved!
        assert_eq!(existing.languages["en"].title, "Existing Title");
        assert_eq!(existing.musical.original_key, "Am");
        assert_eq!(
            existing.languages["en"].sections[0].chordpro,
            "[Gm]Keep my existing chords"
        );
        // Missing metadata fields were enriched from the media file!
        assert_eq!(existing.metadata.album, "Morning Echoes");
        assert_eq!(existing.metadata.track_number, "4");
        assert_eq!(existing.metadata.year, "2025");
        assert_eq!(existing.musical.bpm, "108");
        assert_eq!(existing.musical.duration, "0:01");
        assert!(existing
            .metadata
            .legal_refs
            .iter()
            .any(|r| r.scheme == "ISRC" && r.value == "USXXX2500001"));
    }

    #[test]
    fn rejects_non_audio_text_files_cleanly() {
        assert!(matches!(
            import_bytes(b"Just a plain text file, not audio", "readme.txt"),
            Err(AudioTagsError::UnsupportedOrInvalidMedia(_))
        ));
    }
}
