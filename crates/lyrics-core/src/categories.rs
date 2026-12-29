use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::SongSummary;
use crate::model::{CURRENT_SCHEMA_VERSION, Song, deduplicate_categories};

const CATEGORIES_FILE: &str = "categories.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CategoryCatalog {
    #[serde(default = "default_categories_data_type")]
    pub data_type: String,
    #[serde(default)]
    pub categories: Vec<String>,
}

impl Default for CategoryCatalog {
    fn default() -> Self {
        Self {
            data_type: default_categories_data_type(),
            categories: Vec::new(),
        }
    }
}

fn default_categories_data_type() -> String {
    "categories".to_owned()
}

impl CategoryCatalog {
    pub fn load(library_root: &Path) -> Self {
        let path = categories_path(library_root);
        let Ok(json) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(mut catalog) = serde_json::from_str::<Self>(&json) else {
            eprintln!("Could not parse category catalog {}", path.display());
            return Self::default();
        };
        if catalog.data_type != "categories" {
            eprintln!("Skipping category catalog with foreign data_type");
            return Self::default();
        }
        catalog.categories = deduplicate_categories(&catalog.categories);
        catalog
    }

    pub fn save(&self, library_root: &Path) -> Result<(), io::Error> {
        let path = categories_path(library_root);
        let Some(parent) = path.parent() else {
            return Err(io::Error::other("category catalog has no parent directory"));
        };
        fs::create_dir_all(parent)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| io::Error::other(error.to_string()))?;
        fs::write(path, json)
    }

    pub fn add(&mut self, category: &str) {
        self.categories =
            deduplicate_categories(&[self.categories.clone(), vec![category.to_owned()]].concat());
    }

    pub fn rename(&mut self, old_name: &str, new_name: &str) -> bool {
        rename_category_in_list(&mut self.categories, old_name, new_name)
    }

    pub fn remove(&mut self, category: &str) -> bool {
        remove_category_from_list(&mut self.categories, category)
    }
}

pub fn rename_category_in_list(
    categories: &mut Vec<String>,
    old_name: &str,
    new_name: &str,
) -> bool {
    let trimmed_new = new_name.trim();
    if trimmed_new.is_empty() {
        return false;
    }

    let updated = deduplicate_categories(
        &categories
            .iter()
            .map(|category| {
                if category.eq_ignore_ascii_case(old_name) {
                    trimmed_new.to_owned()
                } else {
                    category.clone()
                }
            })
            .collect::<Vec<_>>(),
    );

    if *categories == updated {
        false
    } else {
        *categories = updated;
        true
    }
}

pub fn remove_category_from_list(categories: &mut Vec<String>, name: &str) -> bool {
    let before = categories.len();
    categories.retain(|category| !category.eq_ignore_ascii_case(name));
    categories.len() != before
}

pub fn affected_song_paths(summaries: &[SongSummary], category: &str) -> Vec<PathBuf> {
    summaries
        .iter()
        .filter(|summary| {
            summary
                .categories
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(category))
        })
        .map(|summary| summary.file_path.clone())
        .collect()
}

pub fn rename_category_in_song_files(
    paths: &[PathBuf],
    old_name: &str,
    new_name: &str,
    updated_at: Option<&str>,
) -> Result<usize, io::Error> {
    update_category_in_song_files(paths, updated_at, |categories| {
        rename_category_in_list(categories, old_name, new_name)
    })
}

pub fn remove_category_in_song_files(
    paths: &[PathBuf],
    name: &str,
    updated_at: Option<&str>,
) -> Result<usize, io::Error> {
    update_category_in_song_files(paths, updated_at, |categories| {
        remove_category_from_list(categories, name)
    })
}

fn update_category_in_song_files<F>(
    paths: &[PathBuf],
    updated_at: Option<&str>,
    mut transform: F,
) -> Result<usize, io::Error>
where
    F: FnMut(&mut Vec<String>) -> bool,
{
    let mut updated_files = 0;
    for path in paths {
        let json = fs::read_to_string(path)?;
        let mut song: Song = serde_json::from_str(&json)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
        if song.schema_version != CURRENT_SCHEMA_VERSION || song.data_type != "song" {
            continue;
        }
        if !transform(&mut song.metadata.categories) {
            continue;
        }
        if let Some(timestamp) = updated_at {
            song.technical.updated_at = timestamp.to_owned();
        }
        let serialized = serde_json::to_string_pretty(&song)
            .map_err(|error| io::Error::other(error.to_string()))?;
        fs::write(path, serialized)?;
        updated_files += 1;
    }
    Ok(updated_files)
}

fn categories_path(library_root: &Path) -> PathBuf {
    library_root.join("meta").join(CATEGORIES_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn catalog_roundtrip_deduplicates_categories() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "performcraft-categories-{}-{unique}",
            std::process::id()
        ));
        let catalog = CategoryCatalog {
            data_type: "categories".to_owned(),
            categories: vec!["Lobpreis".to_owned(), "lobpreis".to_owned()],
        };

        catalog.save(&root).expect("catalog should save");
        let loaded = CategoryCatalog::load(&root);

        assert_eq!(loaded.categories, ["Lobpreis"]);
        fs::remove_dir_all(root).expect("temporary category catalog should be removed");
    }

    #[test]
    fn renames_and_removes_categories_in_song_files() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time should be after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "performcraft-category-ops-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary directory should be created");

        let mut song_a = Song::default();
        song_a.id = "song-a".to_owned();
        song_a.metadata.categories = vec!["Lobpreis".to_owned(), "Deutsch".to_owned()];
        let path_a = root.join("song-a.json");
        fs::write(
            &path_a,
            serde_json::to_string_pretty(&song_a).expect("song A should serialize"),
        )
        .expect("song A should write");

        let mut song_b = Song::default();
        song_b.id = "song-b".to_owned();
        song_b.metadata.categories = vec!["Lobpreis".to_owned(), "Worship".to_owned()];
        let path_b = root.join("song-b.json");
        fs::write(
            &path_b,
            serde_json::to_string_pretty(&song_b).expect("song B should serialize"),
        )
        .expect("song B should write");

        let updated = rename_category_in_song_files(
            &[path_a.clone(), path_b.clone()],
            "lobpreis",
            "Worship",
            Some("2026-12-26T12:00:00Z"),
        )
        .expect("rename should succeed");
        assert_eq!(updated, 2);

        let loaded_a: Song = serde_json::from_str(
            &fs::read_to_string(&path_a).expect("song A should be readable"),
        )
        .expect("song A should deserialize");
        let loaded_b: Song = serde_json::from_str(
            &fs::read_to_string(&path_b).expect("song B should be readable"),
        )
        .expect("song B should deserialize");
        assert_eq!(loaded_a.metadata.categories, ["Worship", "Deutsch"]);
        assert_eq!(loaded_b.metadata.categories, ["Worship"]);
        assert_eq!(loaded_a.technical.updated_at, "2026-12-26T12:00:00Z");

        let removed = remove_category_in_song_files(
            &[path_a.clone(), path_b.clone()],
            "Worship",
            Some("2026-12-26T12:05:00Z"),
        )
        .expect("remove should succeed");
        assert_eq!(removed, 2);

        let loaded_a: Song = serde_json::from_str(
            &fs::read_to_string(&path_a).expect("song A should be readable"),
        )
        .expect("song A should deserialize");
        let loaded_b: Song = serde_json::from_str(
            &fs::read_to_string(&path_b).expect("song B should be readable"),
        )
        .expect("song B should deserialize");
        assert_eq!(loaded_a.metadata.categories, ["Deutsch"]);
        assert!(loaded_b.metadata.categories.is_empty());

        fs::remove_dir_all(root).expect("temporary directory should be removed");
    }
}
