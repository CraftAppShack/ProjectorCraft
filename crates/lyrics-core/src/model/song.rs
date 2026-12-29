use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::data::transliteration::{
    COMBINING_DIAERESIS, is_combining_diacritical_mark, is_slug_word_separator, transliterate_latin,
};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

pub fn default_song_data_type() -> String {
    "song".to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Song {
    pub schema_version: u32,
    pub id: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default = "default_song_data_type")]
    pub data_type: String,
    pub metadata: Metadata,
    pub musical: Musical,
    pub default_language: String,
    pub languages: BTreeMap<String, LanguageLayer>,
    #[serde(default)]
    pub custom_fields: Option<BTreeMap<String, String>>,
    pub technical: Technical,
}

impl Default for Song {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            id: String::new(),
            slug: String::new(),
            data_type: default_song_data_type(),
            metadata: Metadata::default(),
            musical: Musical::default(),
            default_language: String::new(),
            languages: BTreeMap::new(),
            custom_fields: None,
            technical: Technical::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingSeparator {
    None,
    Dash,
    Underscore,
}

pub fn sanitize_slug(value: &str) -> String {
    let mut slug = String::new();
    let mut separator = PendingSeparator::None;
    let mut last_base_char = None;

    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            push_pending_separator(&mut slug, &mut separator);
            let lower = character.to_ascii_lowercase();
            slug.push(lower);
            last_base_char = Some(lower);
        } else if let Some(transliterated) = transliterate_latin(character) {
            push_pending_separator(&mut slug, &mut separator);
            slug.push_str(transliterated);
            last_base_char = transliterated.chars().last();
        } else if is_combining_diacritical_mark(character) {
            if character == COMBINING_DIAERESIS
                && matches!(last_base_char, Some('a' | 'o' | 'u'))
                && separator == PendingSeparator::None
            {
                slug.push('e');
                last_base_char = Some('e');
            }
        } else if is_slug_word_separator(character) {
            if separator == PendingSeparator::None {
                separator = PendingSeparator::Dash;
            }
            last_base_char = None;
        } else {
            separator = PendingSeparator::Underscore;
            last_base_char = None;
        }
    }

    let slug = slug
        .chars()
        .take(50)
        .collect::<String>()
        .trim_end_matches(['-', '_'])
        .to_owned();
    if slug.is_empty() {
        "song".to_owned()
    } else {
        slug
    }
}

fn push_pending_separator(slug: &mut String, separator: &mut PendingSeparator) {
    if !slug.is_empty() {
        match *separator {
            PendingSeparator::None => {}
            PendingSeparator::Dash => slug.push('-'),
            PendingSeparator::Underscore => slug.push('_'),
        }
    }
    *separator = PendingSeparator::None;
}

pub fn deduplicate_categories(categories: &[String]) -> Vec<String> {
    let mut deduplicated = Vec::new();
    for category in categories {
        let trimmed = category.trim();
        if trimmed.is_empty()
            || deduplicated
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            continue;
        }
        deduplicated.push(trimmed.to_owned());
    }
    deduplicated
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum CategoryValues {
    One(String),
    Many(Vec<String>),
}

fn deserialize_string_list<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = Option::<CategoryValues>::deserialize(deserializer)?;
    let categories = match values {
        Some(CategoryValues::One(category)) => vec![category],
        Some(CategoryValues::Many(categories)) => categories,
        None => Vec::new(),
    };
    Ok(deduplicate_categories(&categories))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Metadata {
    #[serde(
        default,
        alias = "category",
        deserialize_with = "deserialize_string_list"
    )]
    pub categories: Vec<String>,
    #[serde(default, alias = "genre", deserialize_with = "deserialize_string_list")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub album: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub track_number: String,
    pub year: String,
    pub copyright: String,
    pub tags: Vec<String>,
    pub credits: Vec<Credit>,
    pub references: Vec<Reference>,
    pub legal_refs: Vec<LegalRef>,
    pub external_refs: Vec<Reference>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Credit {
    pub role: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Reference {
    pub source: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LegalRef {
    pub scheme: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Link {
    #[serde(rename = "type")]
    pub link_type: String,
    pub label: String,
    pub uri: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Musical {
    pub bpm: String,
    pub time_signature: String,
    pub duration: String,
    pub original_key: String,
    pub last_played_key: String,
    pub capo: String,
    pub feel: String,
    pub vocal_range: String,
    pub default_arrangement: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LanguageLayer {
    pub title: String,
    pub subtitle: String,
    pub alt_titles: Vec<String>,
    pub notes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub copyright: String,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Section {
    pub id: String,
    #[serde(rename = "type")]
    pub section_type: String,
    pub label: String,
    pub chordpro: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Technical {
    pub created_at: String,
    pub updated_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_SONG: &str = include_str!("../../../../docs/example_song_schema.json");

    #[test]
    fn deserializes_example_schema() {
        let song: Song = serde_json::from_str(EXAMPLE_SONG).unwrap();

        assert_eq!(song.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(song.metadata.album, "Weihnachten in Oberndorf");
        assert_eq!(song.metadata.track_number, "1");
        assert_eq!(song.metadata.credits.len(), 7);
        assert_eq!(song.languages.len(), 2);
        assert_eq!(song.languages["de"].sections.len(), 3);
        assert_eq!(song.musical.default_arrangement, ["v1", "v2", "v3"]);
        for link in &song.metadata.links {
            assert!(
                crate::data::metadata::LINK_TYPES.contains(&link.link_type.as_str()),
                "example link type '{}' missing from LINK_TYPES",
                link.link_type
            );
        }
        for legal in &song.metadata.legal_refs {
            assert!(
                crate::data::metadata::LEGAL_REF_SCHEMES.contains(&legal.scheme.as_str()),
                "example legal scheme '{}' missing from LEGAL_REF_SCHEMES",
                legal.scheme
            );
        }
    }

    #[test]
    fn round_trips_example_schema() {
        let song: Song = serde_json::from_str(EXAMPLE_SONG).unwrap();
        let json = serde_json::to_string(&song).unwrap();
        let round_tripped: Song = serde_json::from_str(&json).unwrap();

        assert_eq!(song, round_tripped);
    }

    #[test]
    fn sanitizes_song_slug() {
        assert_eq!(sanitize_slug("  My Song ü 2026 "), "my-song-ue-2026");
        assert_eq!(sanitize_slug("Ünicode"), "uenicode");
        assert_eq!(sanitize_slug("Größer als die Straße"), "groesser-als-die-strasse");
        assert_eq!(sanitize_slug("Café á la crème & Niño"), "cafe-a-la-creme_nino");
        assert_eq!(sanitize_slug("Søren Łódź İstanbul"), "soeren-lodz-istanbul");
        assert_eq!(sanitize_slug("A♥B #1"), "a_b_1");
        assert_eq!(sanitize_slug("O\u{0308}l Cafe\u{0301}"), "oel-cafe");
        assert_eq!(sanitize_slug("中文歌曲"), "song");
        assert_eq!(sanitize_slug("Привет мир"), "song");
        assert_eq!(sanitize_slug("Αγάπη"), "song");
        assert_eq!(sanitize_slug(""), "song");
        assert_eq!(sanitize_slug("a".repeat(60).as_str()).len(), 50);
    }

    #[test]
    fn deduplicates_categories_case_insensitively() {
        assert_eq!(
            deduplicate_categories(&[
                "Lobpreis".to_owned(),
                "lobpreis".to_owned(),
                "Schlager".to_owned(),
                " ".to_owned(),
            ]),
            ["Lobpreis", "Schlager"]
        );
    }

    #[test]
    fn deserializes_legacy_category_string() {
        let json = r#"{
            "schema_version": 1,
            "id": "test",
            "metadata": {
                "category": "Lobpreis",
                "genres": [],
                "year": "",
                "copyright": "",
                "tags": [],
                "credits": [],
                "references": [],
                "legal_refs": [],
                "external_refs": [],
                "links": []
            },
            "musical": {
                "bpm": "", "time_signature": "", "duration": "",
                "original_key": "", "last_played_key": "", "capo": "",
                "feel": "", "vocal_range": "", "default_arrangement": []
            },
            "default_language": "en",
            "languages": {},
            "technical": {"created_at": "", "updated_at": ""}
        }"#;

        let song: Song = serde_json::from_str(json).expect("legacy category should deserialize");

        assert_eq!(song.metadata.categories, ["Lobpreis"]);
    }

    #[test]
    fn deserializes_legacy_genre_string() {
        let json = r#"{
            "schema_version": 1,
            "id": "test",
            "metadata": {
                "categories": [],
                "genre": "Ballad",
                "year": "",
                "copyright": "",
                "tags": [],
                "credits": [],
                "references": [],
                "legal_refs": [],
                "external_refs": [],
                "links": []
            },
            "musical": {
                "bpm": "", "time_signature": "", "duration": "",
                "original_key": "", "last_played_key": "", "capo": "",
                "feel": "", "vocal_range": "", "default_arrangement": []
            },
            "default_language": "en",
            "languages": {},
            "technical": {"created_at": "", "updated_at": ""}
        }"#;

        let song: Song = serde_json::from_str(json).expect("legacy genre should deserialize");

        assert_eq!(song.metadata.genres, ["Ballad"]);
    }
}
