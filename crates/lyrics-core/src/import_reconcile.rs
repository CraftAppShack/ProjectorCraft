use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::model::{CURRENT_SCHEMA_VERSION, Reference, Song};

#[derive(Clone, Debug, PartialEq)]
pub struct ExistingLibrarySong {
    pub path: PathBuf,
    pub song: Song,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportDiffField {
    Title,
    Subtitle,
    Lyrics,
    Musical,
    Metadata,
    Language,
    CustomFields,
}

impl ImportDiffField {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Title => "import-diff-title",
            Self::Subtitle => "import-diff-subtitle",
            Self::Lyrics => "import-diff-lyrics",
            Self::Musical => "import-diff-musical",
            Self::Metadata => "import-diff-metadata",
            Self::Language => "import-diff-language",
            Self::CustomFields => "import-diff-custom-fields",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportConflict {
    pub existing_path: PathBuf,
    pub existing_song: Song,
    pub incoming_song: Song,
    pub matched_ref: Reference,
    pub changed_fields: Vec<ImportDiffField>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReconciledImport {
    pub new_songs: Vec<Song>,
    pub unchanged_count: usize,
    pub conflicts: Vec<ImportConflict>,
}

pub fn load_existing_library_songs(paths: &[PathBuf]) -> Vec<ExistingLibrarySong> {
    let mut existing = Vec::new();
    for path in paths {
        let Ok(json) = fs::read_to_string(path) else {
            continue;
        };
        let Ok(song) = serde_json::from_str::<Song>(&json) else {
            continue;
        };
        if song.schema_version == CURRENT_SCHEMA_VERSION && song.data_type == "song" {
            existing.push(ExistingLibrarySong {
                path: path.clone(),
                song,
            });
        }
    }
    existing
}

pub fn reconcile_imported_songs(
    existing: &[ExistingLibrarySong],
    incoming: Vec<Song>,
) -> ReconciledImport {
    let mut existing_by_ref: HashMap<(String, String), usize> = HashMap::new();
    for (index, entry) in existing.iter().enumerate() {
        for ext_ref in &entry.song.metadata.external_refs {
            if let Some(key) = normalized_ref_key(ext_ref) {
                existing_by_ref.entry(key).or_insert(index);
            }
        }
    }

    let mut result = ReconciledImport::default();
    let mut seen_new_refs: HashMap<(String, String), usize> = HashMap::new();

    for incoming_song in incoming {
        if let Some((existing_index, matched_ref)) =
            find_matching_existing(&existing_by_ref, &incoming_song)
        {
            let existing_entry = &existing[existing_index];
            let changed_fields = import_diff_fields(&existing_entry.song, &incoming_song);
            if changed_fields.is_empty() {
                result.unchanged_count += 1;
            } else {
                result.conflicts.push(ImportConflict {
                    existing_path: existing_entry.path.clone(),
                    existing_song: existing_entry.song.clone(),
                    incoming_song,
                    matched_ref,
                    changed_fields,
                });
            }
            continue;
        }

        // Also avoid importing exact duplicates within the same batch.
        if let Some((new_index, _)) = find_matching_existing(&seen_new_refs, &incoming_song) {
            if import_content_equals(&result.new_songs[new_index], &incoming_song) {
                result.unchanged_count += 1;
                continue;
            }
        }

        let new_index = result.new_songs.len();
        for ext_ref in &incoming_song.metadata.external_refs {
            if let Some(key) = normalized_ref_key(ext_ref) {
                seen_new_refs.entry(key).or_insert(new_index);
            }
        }
        result.new_songs.push(incoming_song);
    }

    result
}

pub fn import_content_equals(existing: &Song, incoming: &Song) -> bool {
    import_diff_fields(existing, incoming).is_empty()
}

pub fn import_diff_fields(existing: &Song, incoming: &Song) -> Vec<ImportDiffField> {
    let mut diffs = Vec::new();

    if existing.default_language != incoming.default_language
        || existing.languages.len() != incoming.languages.len()
        || existing
            .languages
            .keys()
            .ne(incoming.languages.keys())
    {
        diffs.push(ImportDiffField::Language);
    }

    let mut title_diff = existing.slug != incoming.slug;
    let mut subtitle_diff = false;
    let mut lyrics_diff = false;
    let mut layer_meta_diff = false;

    for (lang, incoming_layer) in &incoming.languages {
        match existing.languages.get(lang) {
            Some(existing_layer) => {
                if existing_layer.title != incoming_layer.title {
                    title_diff = true;
                }
                if existing_layer.subtitle != incoming_layer.subtitle {
                    subtitle_diff = true;
                }
                if existing_layer.sections != incoming_layer.sections {
                    lyrics_diff = true;
                }
                if existing_layer.alt_titles != incoming_layer.alt_titles
                    || existing_layer.notes != incoming_layer.notes
                    || existing_layer.copyright != incoming_layer.copyright
                {
                    layer_meta_diff = true;
                }
            }
            None => {
                title_diff = true;
                lyrics_diff = true;
            }
        }
    }

    if title_diff {
        diffs.push(ImportDiffField::Title);
    }
    if subtitle_diff {
        diffs.push(ImportDiffField::Subtitle);
    }
    if lyrics_diff {
        diffs.push(ImportDiffField::Lyrics);
    }
    if existing.musical != incoming.musical {
        diffs.push(ImportDiffField::Musical);
    }
    if existing.metadata != incoming.metadata || layer_meta_diff {
        diffs.push(ImportDiffField::Metadata);
    }
    if existing.custom_fields != incoming.custom_fields {
        diffs.push(ImportDiffField::CustomFields);
    }

    diffs
}

pub fn prepare_overwrite_song(existing: &Song, incoming: &Song, updated_at: &str) -> Song {
    let mut merged = incoming.clone();
    if !existing.id.trim().is_empty() {
        merged.id = existing.id.clone();
    }
    if !existing.technical.created_at.trim().is_empty() {
        merged.technical.created_at = existing.technical.created_at.clone();
    }
    merged.technical.updated_at = updated_at.to_owned();
    merged
}

pub fn song_display_title(song: &Song) -> String {
    song.languages
        .get(&song.default_language)
        .map(|layer| layer.title.trim())
        .filter(|title| !title.is_empty())
        .or_else(|| {
            song.languages
                .values()
                .map(|layer| layer.title.trim())
                .find(|title| !title.is_empty())
        })
        .unwrap_or(if song.slug.is_empty() {
            "Untitled"
        } else {
            &song.slug
        })
        .to_owned()
}

fn normalized_ref_key(reference: &Reference) -> Option<(String, String)> {
    let source = reference.source.trim().to_ascii_lowercase();
    let value = reference.value.trim().to_owned();
    if source.is_empty() || value.is_empty() {
        None
    } else {
        Some((source, value))
    }
}

fn find_matching_existing(
    index_map: &HashMap<(String, String), usize>,
    song: &Song,
) -> Option<(usize, Reference)> {
    for ext_ref in &song.metadata.external_refs {
        if let Some(key) = normalized_ref_key(ext_ref) {
            if let Some(&index) = index_map.get(&key) {
                return Some((index, ext_ref.clone()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LanguageLayer, Section};

    fn sample_song(id: &str, sync_id: &str, title: &str, lyrics: &str) -> Song {
        let mut song = Song::default();
        song.id = id.to_owned();
        song.slug = "sample-song".to_owned();
        song.default_language = "de".to_owned();
        song.metadata.external_refs.push(Reference {
            source: "songbookpro_sync_id".to_owned(),
            value: sync_id.to_owned(),
        });
        song.languages.insert(
            "de".to_owned(),
            LanguageLayer {
                title: title.to_owned(),
                subtitle: "Sub".to_owned(),
                sections: vec![Section {
                    id: "raw".to_owned(),
                    section_type: "raw".to_owned(),
                    label: String::new(),
                    chordpro: lyrics.to_owned(),
                }],
                ..LanguageLayer::default()
            },
        );
        song
    }

    #[test]
    fn identical_reimport_is_ignored_even_with_different_uuid_and_timestamps() {
        let mut existing_song = sample_song("uuid-1", "sync-42", "Grace", "[C]Amazing");
        existing_song.technical.created_at = "2026-01-01T00:00:00Z".to_owned();
        existing_song.technical.updated_at = "2026-01-01T00:00:00Z".to_owned();

        let mut incoming_song = sample_song("uuid-new", "sync-42", "Grace", "[C]Amazing");
        incoming_song.technical.created_at = "2026-12-26T10:00:00Z".to_owned();
        incoming_song.technical.updated_at = "2026-12-26T10:00:00Z".to_owned();

        let reconciled = reconcile_imported_songs(
            &[ExistingLibrarySong {
                path: PathBuf::from("/lib/songs/sample-uuid-1.json"),
                song: existing_song,
            }],
            vec![incoming_song],
        );

        assert!(reconciled.new_songs.is_empty());
        assert_eq!(reconciled.unchanged_count, 1);
        assert!(reconciled.conflicts.is_empty());
    }

    #[test]
    fn modified_reimport_produces_conflict_with_changed_fields() {
        let existing_song = sample_song("uuid-1", "sync-42", "Grace", "[C]Amazing");
        let mut incoming_song = sample_song("uuid-new", "sync-42", "Grace", "[D]Amazing updated");
        incoming_song.musical.time_signature = "3/4".to_owned();

        let reconciled = reconcile_imported_songs(
            &[ExistingLibrarySong {
                path: PathBuf::from("/lib/songs/sample-uuid-1.json"),
                song: existing_song,
            }],
            vec![incoming_song],
        );

        assert!(reconciled.new_songs.is_empty());
        assert_eq!(reconciled.unchanged_count, 0);
        assert_eq!(reconciled.conflicts.len(), 1);
        assert_eq!(reconciled.conflicts[0].matched_ref.value, "sync-42");
        assert!(reconciled.conflicts[0].changed_fields.contains(&ImportDiffField::Lyrics));
        assert!(reconciled.conflicts[0].changed_fields.contains(&ImportDiffField::Musical));
    }

    #[test]
    fn overwrite_preserves_existing_uuid_and_created_at() {
        let mut existing = sample_song("uuid-keep", "sync-42", "Old", "[C]Old");
        existing.technical.created_at = "2025-05-01T12:00:00Z".to_owned();
        let incoming = sample_song("uuid-incoming", "sync-42", "New", "[G]New");

        let merged = prepare_overwrite_song(&existing, &incoming, "2026-12-26T18:00:00Z");

        assert_eq!(merged.id, "uuid-keep");
        assert_eq!(merged.technical.created_at, "2025-05-01T12:00:00Z");
        assert_eq!(merged.technical.updated_at, "2026-12-26T18:00:00Z");
        assert_eq!(merged.languages["de"].title, "New");
    }

    #[test]
    fn unmatched_song_is_classified_as_new_and_batch_duplicate_is_ignored() {
        let song_a = sample_song("uuid-a", "sync-99", "Brand New", "[C]Hello");
        let song_b = sample_song("uuid-b", "sync-99", "Brand New", "[C]Hello");

        let reconciled = reconcile_imported_songs(&[], vec![song_a, song_b]);

        assert_eq!(reconciled.new_songs.len(), 1);
        assert_eq!(reconciled.unchanged_count, 1);
        assert!(reconciled.conflicts.is_empty());
    }
}
