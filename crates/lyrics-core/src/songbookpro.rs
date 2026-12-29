use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use zip::ZipArchive;

use crate::chordpro::raw_sections;
use crate::data::music::SONGBOOKPRO_KEYS;
use crate::model::{
    CURRENT_SCHEMA_VERSION, Credit, LanguageLayer, Link, Metadata, Musical, Reference, Song,
    Technical, deduplicate_categories, sanitize_slug,
};

pub const SONGBOOKPRO_SYNC_ID_SOURCE: &str = "songbookpro_sync_id";
pub const SONGBOOKPRO_ID_SOURCE: &str = "songbookpro_id";
pub const SONGBOOKPRO_SONG_NO_SOURCE: &str = "SongbookPro SongNo";

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("could not read SongbookPro file")]
    Io(#[from] std::io::Error),
    #[error("could not read SongbookPro ZIP archive")]
    Zip(#[from] zip::result::ZipError),
    #[error("SongbookPro dataFile.txt is missing")]
    MissingDataFile,
    #[error("unsupported SongbookPro data format: {0}")]
    UnsupportedVersion(String),
    #[error("not a valid SongbookPro JSON song or export")]
    InvalidSongJson,
    #[error("could not parse SongbookPro data")]
    Json(#[from] serde_json::Error),
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_optional_string_or_number<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let result = match value {
        Some(Value::String(text)) => text.trim().to_owned(),
        Some(Value::Number(num)) => {
            if num.as_i64() == Some(0) {
                String::new()
            } else {
                num.to_string()
            }
        }
        _ => String::new(),
    };
    Ok(result)
}

fn deserialize_optional_i64<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let parsed = match value {
        Some(Value::Number(num)) => num.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    Ok(parsed)
}

#[derive(Default)]
enum SongbookProKey {
    #[default]
    Unset,
    Index(i64),
    Named(String),
}

fn deserialize_songbookpro_key<'de, D>(deserializer: D) -> Result<SongbookProKey, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let key = match value {
        Some(Value::Number(num)) => num
            .as_i64()
            .map(SongbookProKey::Index)
            .unwrap_or(SongbookProKey::Unset),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                SongbookProKey::Unset
            } else if let Ok(index) = trimmed.parse::<i64>() {
                SongbookProKey::Index(index)
            } else {
                SongbookProKey::Named(trimmed.to_owned())
            }
        }
        _ => SongbookProKey::Unset,
    };
    Ok(key)
}

#[derive(Default)]
enum FolderRefs {
    #[default]
    Empty,
    Ids(Vec<i64>),
    Names(Vec<String>),
}

fn deserialize_folders<'de, D>(deserializer: D) -> Result<FolderRefs, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(parse_folders_value(value))
}

fn parse_folders_value(value: Option<Value>) -> FolderRefs {
    match value {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return FolderRefs::Empty;
            }
            if let Ok(ids) = serde_json::from_str::<Vec<i64>>(trimmed) {
                return FolderRefs::Ids(ids);
            }
            if let Ok(names) = serde_json::from_str::<Vec<String>>(trimmed) {
                return FolderRefs::Names(names);
            }
            FolderRefs::Empty
        }
        Some(Value::Array(items)) => {
            let mut ids = Vec::new();
            let mut names = Vec::new();
            for item in items {
                match item {
                    Value::Number(num) => {
                        if let Some(id) = num.as_i64() {
                            ids.push(id);
                        }
                    }
                    Value::String(name) if !name.trim().is_empty() => {
                        names.push(name.trim().to_owned());
                    }
                    _ => {}
                }
            }
            if !ids.is_empty() {
                FolderRefs::Ids(ids)
            } else if !names.is_empty() {
                FolderRefs::Names(names)
            } else {
                FolderRefs::Empty
            }
        }
        _ => FolderRefs::Empty,
    }
}

fn deserialize_tags<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let tags = match value {
        Some(Value::String(text)) => serde_json::from_str::<Vec<String>>(text.trim()).unwrap_or_default(),
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                Value::String(tag) if !tag.trim().is_empty() => Some(tag.trim().to_owned()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Ok(tags)
}

#[derive(Deserialize)]
struct SongbookProData {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    songs: Vec<SongbookProSong>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    folders: Vec<SongbookProFolder>,
}

#[derive(Deserialize)]
struct SongbookProFolder {
    #[serde(default, deserialize_with = "deserialize_optional_i64")]
    id: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    name: String,
}

#[derive(Deserialize)]
struct SongbookProSong {
    #[serde(default, deserialize_with = "deserialize_optional_i64")]
    id: i64,
    #[serde(default, alias = "artist", deserialize_with = "deserialize_null_default")]
    author: String,
    #[serde(default, deserialize_with = "deserialize_optional_i64")]
    capo: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    content: String,
    #[serde(default, deserialize_with = "deserialize_songbookpro_key")]
    key: SongbookProKey,
    #[serde(
        rename = "keyshift",
        default,
        deserialize_with = "deserialize_optional_i64"
    )]
    key_shift: i64,
    #[serde(default, alias = "title", deserialize_with = "deserialize_null_default")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    subtitle: String,
    #[serde(
        rename = "type",
        alias = "songtype",
        default,
        deserialize_with = "deserialize_optional_i64"
    )]
    song_type: i64,
    #[serde(
        rename = "modifieddatetime",
        alias = "modified",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    modified: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    deleted: bool,
    #[serde(
        rename = "syncid",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    sync_id: String,
    #[serde(
        rename = "timesig",
        alias = "timesignature",
        default,
        deserialize_with = "deserialize_optional_string_or_number"
    )]
    time_signature: String,
    #[serde(
        rename = "timesigtop",
        default,
        deserialize_with = "deserialize_optional_i64"
    )]
    time_sig_top: i64,
    #[serde(
        rename = "timesigbottom",
        default,
        deserialize_with = "deserialize_optional_i64"
    )]
    time_sig_bottom: i64,
    #[serde(
        rename = "tempoint",
        alias = "tempo",
        alias = "bpm",
        default,
        deserialize_with = "deserialize_optional_i64"
    )]
    tempo: i64,
    #[serde(default, deserialize_with = "deserialize_optional_i64")]
    duration: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    copyright: String,
    #[serde(
        rename = "notestext",
        alias = "notes",
        default,
        deserialize_with = "deserialize_null_default"
    )]
    notes: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    url: String,
    #[serde(
        rename = "songno",
        alias = "songnumber",
        default,
        deserialize_with = "deserialize_optional_string_or_number"
    )]
    song_no: String,
    #[serde(default, deserialize_with = "deserialize_tags")]
    tags: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_folders")]
    folders: FolderRefs,
}

/// Imports either a SongbookPro v1 archive (`.sync`, `.sbpbackup`) or a SongbookPro JSON file
/// (`.json` containing a single song, a list of songs, or a `{ "songs": [...] }` export object).
pub fn import_file(path: &Path) -> Result<Vec<Song>, ImportError> {
    let bytes = fs::read(path)?;
    import_bytes(&bytes)
}

/// Imports a SongbookPro v1 archive or JSON payload directly from raw bytes.
pub fn import_bytes(input: &[u8]) -> Result<Vec<Song>, ImportError> {
    if is_zip_bytes(input) {
        import_archive_reader(std::io::Cursor::new(input))
    } else {
        let raw = std::str::from_utf8(input).map_err(|_| ImportError::InvalidSongJson)?;
        import_json_str(raw)
    }
}

pub fn import_archive(path: &Path) -> Result<Vec<Song>, ImportError> {
    let file = File::open(path)?;
    import_archive_reader(file)
}

fn import_archive_reader<R: Read + std::io::Seek>(reader: R) -> Result<Vec<Song>, ImportError> {
    let mut archive = ZipArchive::new(reader)?;
    let mut data_file = archive
        .by_name("dataFile.txt")
        .map_err(|error| match error {
            zip::result::ZipError::FileNotFound => ImportError::MissingDataFile,
            error => ImportError::Zip(error),
        })?;
    let mut text = String::new();
    data_file.read_to_string(&mut text)?;

    let (version, json) = text
        .split_once('\n')
        .ok_or_else(|| ImportError::UnsupportedVersion(text.trim().to_owned()))?;
    if version.trim() != "1.0" {
        return Err(ImportError::UnsupportedVersion(version.trim().to_owned()));
    }
    let normalized = normalize_json_keys(serde_json::from_str::<Value>(json.trim())?);
    let data: SongbookProData = serde_json::from_value(normalized)?;
    Ok(convert_data(data))
}

pub fn import_json(path: &Path) -> Result<Vec<Song>, ImportError> {
    let raw = fs::read_to_string(path)?;
    import_json_str(&raw)
}

pub fn import_json_str(raw: &str) -> Result<Vec<Song>, ImportError> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let json_text = if let Some((first_line, rest)) = trimmed.split_once('\n') {
        if first_line.trim() == "1.0" {
            rest.trim()
        } else {
            trimmed
        }
    } else {
        trimmed
    };

    let value = normalize_json_keys(serde_json::from_str::<Value>(json_text)?);
    match value {
        Value::Array(_) => {
            let songs: Vec<SongbookProSong> = serde_json::from_value(value)?;
            let empty_folders = BTreeMap::new();
            Ok(songs
                .into_iter()
                .filter(|song| !song.deleted)
                .map(|song| convert_song(song, &empty_folders))
                .collect())
        }
        Value::Object(ref map) => {
            if map.get("songs").is_some_and(Value::is_array) {
                let data: SongbookProData = serde_json::from_value(value)?;
                return Ok(convert_data(data));
            }
            if is_projectorcraft_song_object(map) || !looks_like_songbookpro_song(map) {
                return Err(ImportError::InvalidSongJson);
            }
            let song: SongbookProSong = serde_json::from_value(value)?;
            if song.deleted {
                return Ok(Vec::new());
            }
            Ok(vec![convert_song(song, &BTreeMap::new())])
        }
        _ => Err(ImportError::InvalidSongJson),
    }
}

/// Normalizes all JSON object keys recursively by lowercasing and stripping `_` / `-`
/// so imports match field names case-insensitively without altering string values.
fn normalize_json_keys(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(normalize_json_keys).collect()),
        Value::Object(map) => {
            let mut normalized = serde_json::Map::with_capacity(map.len());
            for (key, val) in map {
                let canonical = canonical_json_key(&key);
                let normalized_val = normalize_json_keys(val);
                let should_insert = match normalized.get(&canonical) {
                    None | Some(Value::Null) => true,
                    Some(Value::String(existing)) if existing.trim().is_empty() => true,
                    _ => false,
                };
                if should_insert {
                    normalized.insert(canonical, normalized_val);
                }
            }
            Value::Object(normalized)
        }
        other => other,
    }
}

fn canonical_json_key(key: &str) -> String {
    key.chars()
        .filter(|character| *character != '_' && *character != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_zip_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[..4] == [0x50, 0x4B, 0x03, 0x04]
}

fn is_projectorcraft_song_object(map: &serde_json::Map<String, Value>) -> bool {
    map.get("datatype").and_then(Value::as_str) == Some("song")
        && map.get("languages").is_some_and(Value::is_object)
}

fn looks_like_songbookpro_song(map: &serde_json::Map<String, Value>) -> bool {
    ["name", "title", "content", "syncid", "id", "songno"]
        .iter()
        .any(|key| map.contains_key(*key))
}

fn convert_data(data: SongbookProData) -> Vec<Song> {
    let folder_names = data
        .folders
        .iter()
        .map(|folder| (folder.id, folder.name.clone()))
        .collect::<BTreeMap<_, _>>();

    data.songs
        .into_iter()
        .filter(|song| !song.deleted)
        .map(|song| convert_song(song, &folder_names))
        .collect()
}

fn convert_song(song: SongbookProSong, folder_names: &BTreeMap<i64, String>) -> Song {
    let parsed = raw_sections(&song.content);
    let arrangement = parsed.arrangement;
    let sections = parsed.sections;

    let subtitle = if !song.subtitle.trim().is_empty() {
        song.subtitle.trim().to_owned()
    } else {
        extract_chordpro_directive(&song.content, &["subtitle", "st"]).unwrap_or_default()
    };

    let time_signature = if !song.time_signature.trim().is_empty() {
        song.time_signature.trim().to_owned()
    } else if song.time_sig_top > 0 && song.time_sig_bottom > 0 {
        format!("{}/{}", song.time_sig_top, song.time_sig_bottom)
    } else {
        extract_chordpro_directive(&song.content, &["time"]).unwrap_or_default()
    };

    let mut languages = BTreeMap::new();
    languages.insert(
        "de".to_owned(),
        LanguageLayer {
            title: song.name.clone(),
            subtitle,
            notes: song.notes,
            sections,
            ..LanguageLayer::default()
        },
    );

    let raw_categories = match song.folders {
        FolderRefs::Empty => Vec::new(),
        FolderRefs::Ids(ids) => ids
            .into_iter()
            .filter_map(|id| folder_names.get(&id).cloned())
            .collect(),
        FolderRefs::Names(names) => names,
    };
    let categories = deduplicate_categories(&raw_categories);
    let tags = deduplicate_categories(&song.tags);
    let mut credits = song
        .author
        .split(',')
        .map(str::trim)
        .filter(|author| !author.is_empty())
        .map(|author| Credit {
            role: "artist".to_owned(),
            name: author.to_owned(),
            language: None,
        })
        .collect::<Vec<_>>();
    if credits.is_empty() {
        credits.push(Credit {
            role: "artist".to_owned(),
            name: String::new(),
            language: None,
        });
    }

    let mut references = Vec::new();
    if !song.song_no.trim().is_empty() {
        references.push(Reference {
            source: SONGBOOKPRO_SONG_NO_SOURCE.to_owned(),
            value: song.song_no.trim().to_owned(),
        });
    }

    let mut external_refs = Vec::new();
    if !song.sync_id.trim().is_empty() {
        external_refs.push(Reference {
            source: SONGBOOKPRO_SYNC_ID_SOURCE.to_owned(),
            value: song.sync_id.trim().to_owned(),
        });
    } else if song.id != 0 {
        external_refs.push(Reference {
            source: SONGBOOKPRO_ID_SOURCE.to_owned(),
            value: song.id.to_string(),
        });
    }

    let mut links = Vec::new();
    if !song.url.trim().is_empty() {
        links.push(Link {
            link_type: "youtube".to_owned(),
            label: "External reference".to_owned(),
            uri: song.url.trim().to_owned(),
        });
    }

    let mut custom_fields = BTreeMap::new();
    custom_fields.insert("songbookpro_id".to_owned(), song.id.to_string());
    custom_fields.insert(
        "songbookpro_key_shift".to_owned(),
        song.key_shift.to_string(),
    );
    custom_fields.insert("songbookpro_type".to_owned(), song.song_type.to_string());

    let original_key = match song.key {
        SongbookProKey::Index(index) => key_from_index(index),
        SongbookProKey::Named(name) => name,
        SongbookProKey::Unset => key_from_index(0),
    };

    Song {
        schema_version: CURRENT_SCHEMA_VERSION,
        id: uuid::Uuid::new_v4().to_string(),
        slug: sanitize_slug(&song.name),
        data_type: "song".to_owned(),
        metadata: Metadata {
            categories,
            tags,
            credits,
            copyright: song.copyright,
            references,
            external_refs,
            links,
            ..Metadata::default()
        },
        musical: Musical {
            bpm: if song.tempo > 0 {
                song.tempo.to_string()
            } else {
                String::new()
            },
            time_signature,
            duration: if song.duration > 0 {
                song.duration.to_string()
            } else {
                String::new()
            },
            original_key,
            capo: song.capo.to_string(),
            default_arrangement: arrangement,
            ..Musical::default()
        },
        default_language: "de".to_owned(),
        languages,
        custom_fields: Some(custom_fields),
        technical: Technical {
            created_at: song.modified.clone(),
            updated_at: song.modified,
        },
    }
}

fn extract_chordpro_directive(content: &str, names: &[&str]) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        let Some(inner) = trimmed.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
            continue;
        };
        let Some((name, value)) = inner.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if !value.is_empty() && names.iter().any(|candidate| name.eq_ignore_ascii_case(candidate)) {
            return Some(value.to_owned());
        }
    }
    None
}

fn key_from_index(index: i64) -> String {
    SONGBOOKPRO_KEYS[index.rem_euclid(SONGBOOKPRO_KEYS.len() as i64) as usize].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    #[test]
    fn imports_songbookpro_v1_archive_with_subtitle_timesig_and_song_no() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("dataFile.txt", SimpleFileOptions::default())
            .expect("data file should start");
        zip.write_all(
            b"1.0\n{\"songs\":[{\"Id\":49,\"author\":\"A, B\",\"Capo\":2,\"content\":\"{c: Verse 1}\\n[C]Text\",\"hash\":\"deadbeef\",\"SyncId\":\"sync-49\",\"key\":5,\"name\":\"Gr\xc3\xb6\xc3\x9fer & St\xc3\xa4rker\",\"Subtitle\":\"Psalm 91\",\"TimeSignature\":\"6/8\",\"SongNo\":\"142\",\"Deleted\":false,\"_folders\":\"[2]\"}],\"folders\":[{\"Id\":2,\"Name\":\"Lobpreis\"}]}",
        )
        .expect("data file should write");
        let bytes = zip.finish().expect("zip should finish").into_inner();
        let path = std::env::temp_dir().join(format!(
            "songbookpro-import-{}-{}.sync",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time should be after epoch")
                .as_nanos()
        ));
        std::fs::write(&path, bytes).expect("archive should write");

        let songs = import_file(&path).expect("archive should import");

        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].slug, "groesser_staerker");
        assert_eq!(songs[0].metadata.credits.len(), 2);
        assert_eq!(songs[0].metadata.categories, ["Lobpreis"]);
        assert_eq!(songs[0].languages["de"].subtitle, "Psalm 91");
        assert_eq!(songs[0].musical.time_signature, "6/8");
        assert_eq!(
            songs[0].metadata.references,
            [Reference {
                source: "SongbookPro SongNo".to_owned(),
                value: "142".to_owned(),
            }]
        );
        assert_eq!(
            songs[0].metadata.external_refs,
            [Reference {
                source: "songbookpro_sync_id".to_owned(),
                value: "sync-49".to_owned(),
            }]
        );
        assert_eq!(songs[0].musical.original_key, "D");
        assert_eq!(songs[0].musical.capo, "2");
        assert_eq!(songs[0].languages["de"].sections.len(), 1);
        assert_eq!(songs[0].languages["de"].sections[0].section_type, "raw");
        assert_eq!(
            songs[0].languages["de"].sections[0].chordpro,
            "{c: Verse 1}\n[C]Text"
        );

        std::fs::remove_file(path).expect("temporary archive should be removed");
    }

    #[test]
    fn imports_single_songbookpro_json_with_nulls_and_directive_fallbacks() {
        let json = r#"{
            "Id": 77,
            "name": "Amazing Grace",
            "author": "John Newton",
            "Subtitle": null,
            "TimeSignature": null,
            "SongNo": 315,
            "Capo": null,
            "key": 5,
            "TempoInt": 72,
            "Copyright": null,
            "SyncId": "sync-77",
            "content": "{st: Traditional Hymn}\n{time: 3/4}\n[D]Amazing grace",
            "_tags": ["Hymn", "Classic"]
        }"#;

        let path = std::env::temp_dir().join(format!(
            "songbookpro-single-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time should be after epoch")
                .as_nanos()
        ));
        std::fs::write(&path, json).expect("single song json should write");

        let songs = import_file(&path).expect("single SongbookPro JSON should import");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["de"].title, "Amazing Grace");
        assert_eq!(songs[0].languages["de"].subtitle, "Traditional Hymn");
        assert_eq!(songs[0].musical.time_signature, "3/4");
        assert_eq!(songs[0].musical.bpm, "72");
        assert_eq!(songs[0].metadata.tags, ["Hymn", "Classic"]);
        assert_eq!(
            songs[0].metadata.references,
            [Reference {
                source: "SongbookPro SongNo".to_owned(),
                value: "315".to_owned(),
            }]
        );

        std::fs::remove_file(path).expect("temporary json should be removed");
    }

    #[test]
    fn imports_songbookpro_json_case_insensitively() {
        let weird_casing = r#"{
            "iD": 88,
            "TiTlE": "Mixed Case Song",
            "SuBtItLe": "Preserved Subtitle",
            "aUtHoR": "Jane Doe",
            "tImE_sIgNaTuRe": "12/8",
            "sOnG_nO": "EG 42",
            "sYnC_iD": "Sync-Case-88",
            "TeMpO_iNt": 96,
            "cApO": 3,
            "KeY": "G",
            "cOnTeNt": "[G]Hello World",
            "_TaGs": ["Praise"],
            "_FoLdErS": ["Worship"]
        }"#;

        let songs = import_json_str(weird_casing).expect("case-insensitive JSON should import");
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["de"].title, "Mixed Case Song");
        assert_eq!(songs[0].languages["de"].subtitle, "Preserved Subtitle");
        assert_eq!(songs[0].musical.time_signature, "12/8");
        assert_eq!(songs[0].musical.bpm, "96");
        assert_eq!(songs[0].musical.capo, "3");
        assert_eq!(songs[0].musical.original_key, "G");
        assert_eq!(songs[0].metadata.categories, ["Worship"]);
        assert_eq!(songs[0].metadata.tags, ["Praise"]);
        assert_eq!(
            songs[0].metadata.references,
            [Reference {
                source: "SongbookPro SongNo".to_owned(),
                value: "EG 42".to_owned(),
            }]
        );
        assert_eq!(
            songs[0].metadata.external_refs,
            [Reference {
                source: "songbookpro_sync_id".to_owned(),
                value: "Sync-Case-88".to_owned(),
            }]
        );
    }

    #[test]
    fn rejects_projectorcraft_native_json_in_songbookpro_importer() {
        let native_json = r#"{
            "schema_version": 1,
            "id": "abc",
            "data_type": "song",
            "default_language": "de",
            "languages": {}
        }"#;
        assert!(matches!(
            import_json_str(native_json),
            Err(ImportError::InvalidSongJson)
        ));
    }

    #[test]
    fn skips_deleted_songs_and_rejects_other_versions() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("dataFile.txt", SimpleFileOptions::default())
            .expect("data file should start");
        zip.write_all(
            b"1.0\n{\"songs\":[{\"Id\":1,\"name\":\"Deleted\",\"Deleted\":true},{\"Id\":2,\"name\":\"Active\",\"Deleted\":false}]}",
        )
        .expect("data file should write");
        let bytes = zip.finish().expect("zip should finish").into_inner();
        let path = std::env::temp_dir().join(format!(
            "songbookpro-deleted-{}-{}.sync",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time should be after epoch")
                .as_nanos()
        ));
        std::fs::write(&path, bytes).expect("archive should write");

        let songs = import_archive(&path).expect("archive should import");

        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].languages["de"].title, "Active");
        std::fs::remove_file(&path).expect("temporary archive should be removed");

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("dataFile.txt", SimpleFileOptions::default())
            .expect("data file should start");
        zip.write_all(b"2.0\n{}").expect("data file should write");
        let bytes = zip.finish().expect("zip should finish").into_inner();
        std::fs::write(&path, bytes).expect("archive should write");

        assert!(matches!(
            import_archive(&path),
            Err(ImportError::UnsupportedVersion(version)) if version == "2.0"
        ));
        std::fs::remove_file(path).expect("temporary archive should be removed");
    }
}
