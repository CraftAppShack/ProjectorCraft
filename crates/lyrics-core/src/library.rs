use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::categories::CategoryCatalog;
use crate::genres::GenreCatalog;
use crate::model::{CURRENT_SCHEMA_VERSION, Song};

const LIBRARY_METADATA_FILE: &str = "library.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryMetadata {
    #[serde(default = "default_library_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_library_data_type")]
    pub data_type: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn default_library_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_library_data_type() -> String {
    "library".to_owned()
}

impl LibraryMetadata {
    pub fn new(name: String, timestamp: &str) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data_type: default_library_data_type(),
            id: Uuid::new_v4().to_string(),
            name,
            created_at: timestamp.to_owned(),
            updated_at: timestamp.to_owned(),
        }
    }

    pub fn load(library_root: &Path) -> Option<Self> {
        let path = library_metadata_path(library_root);
        let json = fs::read_to_string(&path).ok()?;
        let meta = serde_json::from_str::<Self>(&json).ok()?;
        if meta.data_type != "library" || meta.schema_version != CURRENT_SCHEMA_VERSION {
            return None;
        }
        Some(meta)
    }

    pub fn save(&self, library_root: &Path) -> Result<(), io::Error> {
        let path = library_metadata_path(library_root);
        let Some(parent) = path.parent() else {
            return Err(io::Error::other("library metadata has no parent directory"));
        };
        fs::create_dir_all(parent)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| io::Error::other(error.to_string()))?;
        fs::write(path, json)
    }
}

#[derive(Debug, Error)]
pub enum LibraryCreateError {
    #[error("library name must not be empty")]
    EmptyName,
    #[error("library name '{0}' contains invalid path characters")]
    InvalidName(String),
    #[error("parent directory does not exist: {}", .0.display())]
    ParentNotFound(PathBuf),
    #[error("target library directory already exists: {}", .0.display())]
    AlreadyExists(PathBuf),
    #[error("could not create library directory or metadata: {0}")]
    Io(#[from] io::Error),
}

pub fn validate_library_name(name: &str) -> Result<&str, LibraryCreateError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(LibraryCreateError::EmptyName);
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || trimmed.chars().any(char::is_control)
    {
        return Err(LibraryCreateError::InvalidName(trimmed.to_owned()));
    }
    Ok(trimmed)
}

pub fn create_library(
    parent_dir: &Path,
    name: &str,
    timestamp: &str,
) -> Result<(PathBuf, LibraryMetadata), LibraryCreateError> {
    let trimmed_name = validate_library_name(name)?;
    if !parent_dir.is_dir() {
        return Err(LibraryCreateError::ParentNotFound(parent_dir.to_path_buf()));
    }

    let library_root = parent_dir.join(trimmed_name);
    if library_root.exists() {
        return Err(LibraryCreateError::AlreadyExists(library_root));
    }

    fs::create_dir_all(library_root.join("songs"))?;
    fs::create_dir_all(library_root.join("modules"))?;
    fs::create_dir_all(library_root.join("setlists"))?;
    fs::create_dir_all(library_root.join("media"))?;
    fs::create_dir_all(library_root.join("meta"))?;

    let metadata = LibraryMetadata::new(trimmed_name.to_owned(), timestamp);
    metadata.save(&library_root)?;
    CategoryCatalog::default().save(&library_root)?;
    GenreCatalog::default().save(&library_root)?;

    Ok((library_root, metadata))
}

pub fn library_display_name(library_root: &Path) -> String {
    if let Some(meta) = LibraryMetadata::load(library_root) {
        let trimmed = meta.name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    library_root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| library_root.display().to_string())
}

fn library_metadata_path(library_root: &Path) -> PathBuf {
    library_root.join("meta").join(LIBRARY_METADATA_FILE)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SongLanguageTitle {
    pub language: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SongSummary {
    pub id: String,
    pub title: String,
    pub default_language: String,
    pub language_titles: Vec<SongLanguageTitle>,
    pub file_path: PathBuf,
    pub categories: Vec<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibrarySongEntry {
    pub title: String,
    pub language: String,
    pub file_path: PathBuf,
    pub is_multilingual: bool,
}

pub fn available_library_languages(summaries: &[SongSummary]) -> Vec<String> {
    let mut languages = BTreeSet::new();
    for summary in summaries {
        for entry in &summary.language_titles {
            let trimmed = entry.language.trim();
            if !trimmed.is_empty() {
                languages.insert(trimmed.to_ascii_lowercase());
            }
        }
    }
    languages.into_iter().collect()
}

pub fn library_entries(
    summaries: &[SongSummary],
    selected_categories: &[String],
    selected_languages: &[String],
    search_query: &str,
) -> Vec<LibrarySongEntry> {
    let normalized_query = normalized_sort_key(search_query);
    let mut keyed_entries = Vec::with_capacity(summaries.len());

    for summary in summaries {
        if !matches_categories(summary, selected_categories) {
            continue;
        }
        let is_multilingual = summary.language_titles.len() > 1;
        for lang_title in &summary.language_titles {
            if !selected_languages.is_empty()
                && !selected_languages
                    .iter()
                    .any(|selected| selected.eq_ignore_ascii_case(&lang_title.language))
            {
                continue;
            }
            let sort_key = normalized_sort_key(&lang_title.title);
            if !normalized_query.is_empty() && !sort_key.contains(&normalized_query) {
                continue;
            }
            keyed_entries.push((
                sort_key,
                LibrarySongEntry {
                    title: lang_title.title.clone(),
                    language: lang_title.language.clone(),
                    file_path: summary.file_path.clone(),
                    is_multilingual,
                },
            ));
        }
    }

    keyed_entries.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.language.cmp(&right.1.language))
            .then_with(|| left.1.file_path.cmp(&right.1.file_path))
    });
    keyed_entries
        .into_iter()
        .map(|(_, entry)| entry)
        .collect()
}

fn matches_categories(summary: &SongSummary, selected_categories: &[String]) -> bool {
    selected_categories.iter().all(|selected| {
        summary
            .categories
            .iter()
            .any(|category| category.eq_ignore_ascii_case(selected))
    })
}

pub fn filter_summaries_by_categories(
    summaries: &[SongSummary],
    selected_categories: &[String],
) -> Vec<SongSummary> {
    summaries
        .iter()
        .filter(|summary| matches_categories(summary, selected_categories))
        .cloned()
        .collect()
}

pub fn load_library(root: &Path) -> Vec<SongSummary> {
    let mut summaries = Vec::new();
    collect_summaries(root, &mut summaries);
    let mut keyed: Vec<(String, SongSummary)> = summaries
        .into_iter()
        .map(|summary| (normalized_sort_key(&summary.title), summary))
        .collect();
    keyed.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.file_path.cmp(&right.1.file_path))
    });
    keyed.into_iter().map(|(_, summary)| summary).collect()
}

pub fn normalized_sort_key(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn collect_summaries(directory: &Path, summaries: &mut Vec<SongSummary>) {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!(
                "Could not read song library directory {}: {error}",
                directory.display()
            );
            return;
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!(
                    "Could not read an entry in song library {}: {error}",
                    directory.display()
                );
                continue;
            }
        };
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                eprintln!("Could not inspect {}: {error}", path.display());
                continue;
            }
        };

        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !matches!(name.as_ref(), "meta" | "modules" | "setlists" | "media")
                && !name.starts_with('.')
            {
                collect_summaries(&path, summaries);
            }
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            match fs::read_to_string(&path) {
                Ok(json) => {
                    if let Ok(probe) = serde_json::from_str::<DataTypeProbe>(&json) {
                        if let Some(ref data_type) = probe.data_type {
                            if data_type != "song" {
                                continue;
                            }
                        }
                    }
                    match serde_json::from_str::<Song>(&json) {
                        Ok(song)
                            if song.schema_version == CURRENT_SCHEMA_VERSION
                                && song.data_type == "song" =>
                        {
                            summaries.push(summary_from_song(song, path));
                        }
                        Ok(song) if song.data_type != "song" => {}
                        Ok(song) => eprintln!(
                            "Skipping {}: unsupported schema version {}",
                            path.display(),
                            song.schema_version
                        ),
                        Err(error) => {
                            eprintln!("Skipping invalid song JSON {}: {error}", path.display());
                        }
                    }
                }
                Err(error) => {
                    eprintln!("Skipping unreadable song JSON {}: {error}", path.display());
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct DataTypeProbe {
    #[serde(default)]
    data_type: Option<String>,
}

pub fn summary_from_song(song: Song, file_path: PathBuf) -> SongSummary {
    let fallback_title = file_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Untitled")
        .to_owned();
    let title = song
        .languages
        .get(&song.default_language)
        .map(|layer| layer.title.clone())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| fallback_title.clone());

    let mut language_titles = song
        .languages
        .iter()
        .map(|(language, layer)| SongLanguageTitle {
            language: language.clone(),
            title: if layer.title.trim().is_empty() {
                title.clone()
            } else {
                layer.title.clone()
            },
        })
        .collect::<Vec<_>>();
    if language_titles.is_empty() {
        language_titles.push(SongLanguageTitle {
            language: song.default_language.clone(),
            title: title.clone(),
        });
    }

    SongSummary {
        id: song.id,
        title,
        default_language: song.default_language,
        language_titles,
        file_path,
        categories: song.metadata.categories,
        genres: song.metadata.genres,
        tags: song.metadata.tags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::model::{LanguageLayer, Song};

    #[test]
    fn loads_recursive_json_and_skips_invalid_files() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "performcraft-library-{}-{unique}",
            std::process::id()
        ));
        let nested = root.join("nested");
        fs::create_dir_all(&nested).expect("nested library directory should be created");
        fs::create_dir_all(root.join(".hidden")).expect("hidden directory should be created");
        fs::create_dir_all(root.join("meta")).expect("meta directory should be created");

        let mut song = Song::default();
        song.id = "song-1".to_owned();
        song.default_language = "en".to_owned();
        song.languages.insert(
            "en".to_owned(),
            LanguageLayer {
                title: "Real Song".to_owned(),
                ..LanguageLayer::default()
            },
        );
        let valid_path = nested.join("real.json");
        fs::write(
            &valid_path,
            serde_json::to_string(&song).expect("song should serialize"),
        )
        .expect("valid song should be written");
        fs::write(root.join("invalid.json"), "{ invalid").expect("invalid file should be written");
        fs::write(
            root.join("meta/categories.json"),
            r#"{"data_type":"categories","categories":["Lobpreis"]}"#,
        )
        .expect("category catalog should be written");
        fs::write(
            root.join(".hidden/hidden.json"),
            serde_json::to_string(&song).expect("hidden song should serialize"),
        )
        .expect("hidden song should be written");

        let summaries = load_library(&root);

        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, "song-1");
        assert_eq!(summaries[0].title, "Real Song");
        assert_eq!(summaries[0].file_path, valid_path);

        fs::remove_dir_all(root).expect("temporary library should be removed");
    }

    #[test]
    fn skips_foreign_data_type_files() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "performcraft-foreign-type-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("library directory should be created");

        let mut foreign = Song::default();
        foreign.data_type = "setlist".to_owned();
        foreign.id = "foreign".to_owned();
        fs::write(
            root.join("foreign.json"),
            serde_json::to_string(&foreign).expect("foreign JSON should serialize"),
        )
        .expect("foreign JSON should be written");

        assert!(load_library(&root).is_empty());

        fs::remove_dir_all(root).expect("temporary library should be removed");
    }

    #[test]
    fn filters_summaries_by_multiple_categories() {
        let summaries = vec![
            SongSummary {
                id: "1".to_owned(),
                title: "One".to_owned(),
                default_language: "de".to_owned(),
                language_titles: vec![SongLanguageTitle {
                    language: "de".to_owned(),
                    title: "One".to_owned(),
                }],
                file_path: PathBuf::from("one.json"),
                categories: vec!["Lobpreis".to_owned(), "Deutsch".to_owned()],
                genres: vec!["Worship".to_owned()],
                tags: Vec::new(),
            },
            SongSummary {
                id: "2".to_owned(),
                title: "Two".to_owned(),
                default_language: "en".to_owned(),
                language_titles: vec![SongLanguageTitle {
                    language: "en".to_owned(),
                    title: "Two".to_owned(),
                }],
                file_path: PathBuf::from("two.json"),
                categories: vec!["Schlager".to_owned()],
                genres: vec!["Schlager".to_owned()],
                tags: Vec::new(),
            },
        ];

        let filtered = filter_summaries_by_categories(
            &summaries,
            &["lobpreis".to_owned(), "deutsch".to_owned()],
        );

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "1");
    }

    #[test]
    fn normalized_sort_key_ignores_punctuation_and_spaces() {
        assert_eq!(normalized_sort_key("  1. Amazing Grace!"), "1amazinggrace");
        assert_eq!(normalized_sort_key("Amazing-Grace"), "amazinggrace");
    }

    #[test]
    fn lists_all_song_languages_and_filters_entries_by_language() {
        let mut song = Song::default();
        song.id = "bilingual".to_owned();
        song.default_language = "de".to_owned();
        song.languages.insert(
            "de".to_owned(),
            LanguageLayer {
                title: "Stille Nacht".to_owned(),
                ..LanguageLayer::default()
            },
        );
        song.languages.insert(
            "en".to_owned(),
            LanguageLayer {
                title: "Silent Night".to_owned(),
                ..LanguageLayer::default()
            },
        );
        let summary = summary_from_song(song, PathBuf::from("silent-night.json"));
        let summaries = vec![summary];

        assert_eq!(available_library_languages(&summaries), ["de", "en"]);

        let all = library_entries(&summaries, &[], &[], "");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].title, "Silent Night");
        assert_eq!(all[0].language, "en");
        assert!(all[0].is_multilingual);
        assert_eq!(all[1].title, "Stille Nacht");
        assert_eq!(all[1].language, "de");

        let only_en = library_entries(&summaries, &[], &["en".to_owned()], "");
        assert_eq!(only_en.len(), 1);
        assert_eq!(only_en[0].title, "Silent Night");
        assert_eq!(only_en[0].language, "en");
    }

    #[test]
    fn create_library_scaffolds_directories_and_metadata() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        let parent = std::env::temp_dir().join(format!(
            "performcraft-create-lib-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&parent).expect("parent dir should be created");

        let (root, meta) = create_library(&parent, "Gemeinde Liederbuch", "2026-12-26T17:00:00Z")
            .expect("library creation should succeed");

        assert_eq!(root, parent.join("Gemeinde Liederbuch"));
        assert!(root.join("songs").is_dir());
        assert!(root.join("modules").is_dir());
        assert!(root.join("setlists").is_dir());
        assert!(root.join("media").is_dir());
        assert!(root.join("meta/library.json").is_file());
        assert!(root.join("meta/categories.json").is_file());
        assert!(root.join("meta/genres.json").is_file());
        assert_eq!(meta.name, "Gemeinde Liederbuch");
        assert_eq!(meta.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(meta.data_type, "library");
        assert_eq!(library_display_name(&root), "Gemeinde Liederbuch");

        let reloaded = LibraryMetadata::load(&root).expect("library metadata should reload");
        assert_eq!(reloaded, meta);

        fs::remove_dir_all(parent).expect("temp parent dir should be removed");
    }

    #[test]
    fn create_library_rejects_empty_invalid_and_existing_names() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        let parent = std::env::temp_dir().join(format!(
            "performcraft-create-lib-err-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&parent).expect("parent dir should be created");

        assert!(matches!(
            create_library(&parent, "   ", "2026-12-26T17:00:00Z"),
            Err(LibraryCreateError::EmptyName)
        ));
        assert!(matches!(
            create_library(&parent, "../escape", "2026-12-26T17:00:00Z"),
            Err(LibraryCreateError::InvalidName(_))
        ));

        create_library(&parent, "Existing", "2026-12-26T17:00:00Z")
            .expect("initial creation should succeed");
        assert!(matches!(
            create_library(&parent, "Existing", "2026-12-26T17:00:00Z"),
            Err(LibraryCreateError::AlreadyExists(_))
        ));

        fs::remove_dir_all(parent).expect("temp parent dir should be removed");
    }

    #[test]
    fn library_entries_handles_large_libraries_and_preserves_order() {
        let summaries: Vec<SongSummary> = (0..3000)
            .map(|idx| {
                let title = format!("Synthetic Hymn {:04}", 2999 - idx);
                let lang = if idx % 2 == 0 { "en" } else { "de" };
                SongSummary {
                    id: format!("id-{idx}"),
                    title: title.clone(),
                    default_language: lang.to_owned(),
                    language_titles: vec![SongLanguageTitle {
                        language: lang.to_owned(),
                        title,
                    }],
                    file_path: PathBuf::from(format!("song-{idx}.json")),
                    categories: vec![if idx % 3 == 0 {
                        "Praise".to_owned()
                    } else {
                        "General".to_owned()
                    }],
                    genres: Vec::new(),
                    tags: Vec::new(),
                }
            })
            .collect();

        let all = library_entries(&summaries, &[], &[], "");
        assert_eq!(all.len(), 3000);
        assert_eq!(all[0].title, "Synthetic Hymn 0000");
        assert_eq!(all[2999].title, "Synthetic Hymn 2999");

        let filtered = library_entries(
            &summaries,
            &["Praise".to_owned()],
            &["en".to_owned()],
            "000",
        );
        assert!(!filtered.is_empty());
        assert!(filtered.iter().all(|entry| entry.language == "en"));
        assert!(filtered.iter().all(|entry| entry.title.contains("000")));
    }
}
