use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::data::genres::DEFAULT_GENRES;
use crate::model::deduplicate_categories;

const GENRES_FILE: &str = "genres.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GenreCatalog {
    #[serde(default = "default_genres_data_type")]
    pub data_type: String,
    #[serde(default)]
    pub genres: Vec<String>,
}

fn default_genres_data_type() -> String {
    "genres".to_owned()
}

impl Default for GenreCatalog {
    fn default() -> Self {
        Self {
            data_type: default_genres_data_type(),
            genres: DEFAULT_GENRES
                .iter()
                .map(|genre| (*genre).to_owned())
                .collect(),
        }
    }
}

impl GenreCatalog {
    pub fn load(library_root: &Path) -> Self {
        let path = genres_path(library_root);
        let Ok(json) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(mut catalog) = serde_json::from_str::<Self>(&json) else {
            eprintln!("Could not parse genre catalog {}", path.display());
            return Self::default();
        };
        if catalog.data_type != "genres" {
            eprintln!("Skipping genre catalog with foreign data_type");
            return Self::default();
        }
        catalog.genres = deduplicate_categories(&catalog.genres);
        catalog
    }

    pub fn save(&self, library_root: &Path) -> Result<(), io::Error> {
        let path = genres_path(library_root);
        let Some(parent) = path.parent() else {
            return Err(io::Error::other("genre catalog has no parent directory"));
        };
        fs::create_dir_all(parent)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| io::Error::other(error.to_string()))?;
        fs::write(path, json)
    }

    pub fn add(&mut self, genre: &str) {
        self.genres =
            deduplicate_categories(&[self.genres.clone(), vec![genre.to_owned()]].concat());
    }
}

fn genres_path(library_root: &Path) -> PathBuf {
    library_root.join("meta").join(GENRES_FILE)
}
