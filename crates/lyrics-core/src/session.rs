use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{CURRENT_SCHEMA_VERSION, sanitize_slug};

pub const SESSION_DATA_TYPE: &str = "session";
pub const SETLISTS_DIR_NAME: &str = "setlists";

fn default_session_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_session_data_type() -> String {
    SESSION_DATA_TYPE.to_owned()
}

/// Ordered entry persisted inside a saved session / setlist file (`<library>/setlists/*.json`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionItem {
    Song {
        /// Portable library-relative path using forward slashes (e.g. `"songs/grace.json"`),
        /// or an absolute path if the song resides outside the library root.
        song_path: String,
        title: String,
        #[serde(default)]
        language: String,
    },
    ContentModule {
        module_id: String,
        title: String,
    },
    GroupHeader {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template_id: Option<String>,
        #[serde(default)]
        collapsed: bool,
    },
}

/// Persisted session / service playlist stored in `<library_root>/setlists/<slug>-<short-id>.json`.
///
/// Allows technicians to prepare multiple independent events ahead of time
/// (e.g. Sunday Service, Band Rehearsal, Weekend Concert, Baptism Service).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionFile {
    #[serde(default = "default_session_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_session_data_type")]
    pub data_type: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    pub name: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub items: Vec<SessionItem>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

impl SessionFile {
    pub fn new(name: impl Into<String>, timestamp: &str) -> Self {
        let name = name.into();
        let slug = sanitize_slug(&name);
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            data_type: default_session_data_type(),
            id: Uuid::new_v4().to_string(),
            slug: Some(slug),
            name,
            date: String::new(),
            notes: String::new(),
            items: Vec::new(),
            created_at: timestamp.to_owned(),
            updated_at: timestamp.to_owned(),
        }
    }

    pub fn effective_slug(&self) -> String {
        let raw = self
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name);
        sanitize_slug(raw)
    }

    pub fn file_name(&self) -> String {
        let slug = self.effective_slug();
        let short_id: String = self
            .id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect();
        let suffix = if short_id.is_empty() {
            "ses".to_owned()
        } else {
            short_id
        };
        format!("{slug}-{suffix}.json")
    }

    pub fn duplicated(&self, copy_suffix: &str, timestamp: &str) -> Self {
        let mut copy = self.clone();
        copy.id = Uuid::new_v4().to_string();
        copy.name = format!("{} ({copy_suffix})", self.name.trim());
        copy.slug = Some(sanitize_slug(&copy.name));
        copy.created_at = timestamp.to_owned();
        copy.updated_at = timestamp.to_owned();
        copy
    }

    pub fn playable_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| !matches!(item, SessionItem::GroupHeader { .. }))
            .count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSession {
    pub path: Option<PathBuf>,
    pub session: SessionFile,
}

pub fn setlists_dir(library_root: &Path) -> PathBuf {
    library_root.join(SETLISTS_DIR_NAME)
}

/// Converts a song path into a portable library-relative forward-slash string when it sits
/// inside `library_root`, falling back to its full path string otherwise.
pub fn to_portable_song_path(library_root: Option<&Path>, song_path: &Path) -> String {
    if let Some(root) = library_root {
        if let Ok(rel) = song_path.strip_prefix(root) {
            return rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
        }
    }
    song_path.to_string_lossy().into_owned()
}

/// Resolves a stored portable song path back into a filesystem `PathBuf`.
pub fn resolve_portable_song_path(library_root: Option<&Path>, stored: &str) -> PathBuf {
    let trimmed = stored.trim();
    let candidate = Path::new(trimmed);
    if candidate.is_absolute() {
        return candidate.to_path_buf();
    }
    if let Some(root) = library_root {
        let mut resolved = root.to_path_buf();
        for segment in trimmed.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".") {
            if segment == ".." {
                return candidate.to_path_buf();
            }
            resolved.push(segment);
        }
        resolved
    } else {
        candidate.to_path_buf()
    }
}

/// Loads all valid persisted sessions (`data_type == "session"`) from `<library_root>/setlists/`.
/// Foreign or broken JSON files are silently ignored.
pub fn load_sessions(library_root: &Path) -> Vec<LoadedSession> {
    let dir = setlists_dir(library_root);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };

    let mut loaded = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Ok(json) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(session) = serde_json::from_str::<SessionFile>(&json) else {
            continue;
        };
        if session.schema_version != CURRENT_SCHEMA_VERSION || session.data_type != SESSION_DATA_TYPE
        {
            continue;
        }
        loaded.push(LoadedSession {
            path: Some(path),
            session,
        });
    }

    loaded.sort_by(|left, right| {
        left.session
            .name
            .to_lowercase()
            .cmp(&right.session.name.to_lowercase())
            .then_with(|| left.session.id.cmp(&right.session.id))
    });
    loaded
}

/// Persists a session into `<library_root>/setlists/<slug>-<short-id>.json`,
/// cleaning up `previous_path` if the slug/filename changed.
pub fn save_session(
    library_root: &Path,
    session: &SessionFile,
    previous_path: Option<&Path>,
) -> Result<PathBuf, io::Error> {
    let dir = setlists_dir(library_root);
    fs::create_dir_all(&dir)?;

    let mut normalized = session.clone();
    normalized.schema_version = CURRENT_SCHEMA_VERSION;
    normalized.data_type = default_session_data_type();
    if normalized.id.trim().is_empty() {
        normalized.id = Uuid::new_v4().to_string();
    }
    normalized.slug = Some(sanitize_slug(&normalized.name));

    let target_path = dir.join(normalized.file_name());
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|err| io::Error::other(err.to_string()))?;
    fs::write(&target_path, json)?;

    if let Some(old_path) = previous_path {
        if old_path != target_path && old_path.exists() {
            let _ = fs::remove_file(old_path);
        }
    }

    Ok(target_path)
}

pub fn delete_session(path: &Path) -> Result<(), io::Error> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_library_dir(tag: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "performcraft-sessions-{tag}-{}-{unique}",
            std::process::id()
        ))
    }

    #[test]
    fn saves_loads_duplicates_and_filters_sessions() {
        let root = temp_library_dir("crud");
        fs::create_dir_all(setlists_dir(&root)).unwrap();

        let mut sunday = SessionFile::new("Sunday Service", "2026-12-31T10:00:00Z");
        sunday.date = "2027-01-03".to_owned();
        sunday.notes = "Morning service with choir".to_owned();
        sunday.items = vec![
            SessionItem::GroupHeader {
                title: "Worship".to_owned(),
                template_id: Some("tpl-worship".to_owned()),
                collapsed: false,
            },
            SessionItem::Song {
                song_path: "songs/morning-light.json".to_owned(),
                title: "Morning Light".to_owned(),
                language: "en".to_owned(),
            },
            SessionItem::ContentModule {
                module_id: "mod-schedule".to_owned(),
                title: "Announcements".to_owned(),
            },
        ];

        let saved_sunday = save_session(&root, &sunday, None).expect("sunday session should save");
        assert!(saved_sunday.is_file());

        let rehearsal = SessionFile::new("Band Rehearsal", "2026-12-31T11:00:00Z");
        let _ = save_session(&root, &rehearsal, None).expect("rehearsal session should save");

        // Foreign and invalid JSON files in setlists/ must be ignored silently.
        fs::write(
            setlists_dir(&root).join("foreign.json"),
            r#"{"schema_version":1,"data_type":"song","id":"x","name":"Not a session"}"#,
        )
        .unwrap();
        fs::write(setlists_dir(&root).join("broken.json"), "{ invalid").unwrap();

        let loaded = load_sessions(&root);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].session.name, "Band Rehearsal");
        assert_eq!(loaded[1].session.name, "Sunday Service");
        assert_eq!(loaded[1].session.items, sunday.items);
        assert_eq!(loaded[1].session.playable_count(), 2);

        // Renaming should remove old file and write updated filename.
        sunday.name = "Baptism Service".to_owned();
        let renamed_path =
            save_session(&root, &sunday, Some(&saved_sunday)).expect("renamed save should work");
        assert!(renamed_path.is_file());
        assert!(!saved_sunday.exists());

        // Duplicating creates a fresh UUID and preserves items.
        let copy = sunday.duplicated("Copy", "2026-12-31T12:00:00Z");
        assert_ne!(copy.id, sunday.id);
        assert_eq!(copy.items, sunday.items);

        delete_session(&renamed_path).expect("delete should succeed");
        assert!(!renamed_path.exists());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn portable_song_paths_roundtrip_across_separators() {
        let root = Path::new("/tmp/my-library");
        let song = root.join("songs").join("grace.json");
        let portable = to_portable_song_path(Some(root), &song);
        assert_eq!(portable, "songs/grace.json");

        let resolved = resolve_portable_song_path(Some(root), &portable);
        assert_eq!(resolved, song);

        // Path traversal must not escape library root.
        let traversal = resolve_portable_song_path(Some(root), "../outside.json");
        assert_eq!(traversal, PathBuf::from("../outside.json"));
    }
}
