use serde::{Deserialize, Serialize};

use crate::chordpro::{SongViewLine, build_song_view, render_sections};
use crate::model::{CURRENT_SCHEMA_VERSION, LanguageLayer, Song};
use crate::plugin::{ContentDescriptor, DisplayTarget, RoutedAddon, TransitionSpec};

const MAX_STREAM_LINES: usize = 4;

fn default_live_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayRole {
    Audience,
    Projector,
    Musician,
    Prompter,
    Stream,
}

impl DisplayRole {
    pub fn from_query(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "audience" => Some(Self::Audience),
            "projector" | "beamer" => Some(Self::Projector),
            "musician" => Some(Self::Musician),
            "prompter" => Some(Self::Prompter),
            "stream" => Some(Self::Stream),
            _ => None,
        }
    }
}

fn default_outline_color() -> [u8; 3] {
    [0, 0, 0]
}

fn default_outline_width() -> f32 {
    2.0
}

/// Optional visual styling transmitted to the local/network Beamer (`/projector`) and `/stream` surfaces.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProjectorStylePayload {
    pub background: [u8; 3],
    pub lyrics_color: [u8; 3],
    pub highlight_color: [u8; 3],
    pub lyrics_font_size: f32,
    #[serde(default)]
    pub text_outline_enabled: bool,
    #[serde(default = "default_outline_color")]
    pub text_outline_color: [u8; 3],
    #[serde(default = "default_outline_width")]
    pub text_outline_width: f32,
}

/// Optional inherited or group-defined background transmitted exclusively to the native Beamer
/// and network `/projector` displays (never to `/audience`, `/stream`, `/musician`, or `/prompter`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProjectorBackground {
    /// Portable library-relative image path inside `<library>/media/`, e.g. `"media/worship.jpg"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_path: Option<String>,
    /// Optional solid background RGB color override / fallback while image loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<[u8; 3]>,
    /// Darkening scrim alpha (`0.0..=0.85`) rendered over `image_path` to guarantee text legibility.
    #[serde(default)]
    pub scrim_opacity: f32,
    /// Optional lyrics/text RGB color override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<[u8; 3]>,
    /// Optional heading/highlight RGB color override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight_color: Option<[u8; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StageOverlay {
    Clock,
    Countdown {
        target_iso: String,
        #[serde(default)]
        label: String,
    },
    InfoText {
        text: String,
    },
    BibleVerse {
        reference: String,
        text: String,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveSectionSummary {
    pub id: String,
    pub label: String,
    pub section_type: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LiveState {
    #[serde(default = "default_live_schema_version")]
    pub schema_version: u32,
    pub active_song_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub key: String,
    pub lines: Vec<String>,
    pub full_chordpro: Option<String>,
    #[serde(default)]
    pub sections: Vec<LiveSectionSummary>,
    pub current_section_index: Option<usize>,
    pub stage_overlay: Option<StageOverlay>,
    pub blackout: bool,
    pub clear_text: bool,
    #[serde(default)]
    pub copyright: String,
    /// Strictly separated control-to-prompter channel. Never sent to `/audience`, `/musician`, `/stream`, or Beamer.
    pub prompter_message: Option<String>,
    /// Active plugin display addons, each carrying its target display surfaces.
    #[serde(default)]
    pub active_addons: Vec<RoutedAddon>,
    /// Optional active non-song content item (e.g. Video/Image), routed by `targets`.
    #[serde(default)]
    pub active_content: Option<ContentDescriptor>,
    /// Optional declarative transition specification shared by native and web displays.
    #[serde(default)]
    pub active_transition: Option<TransitionSpec>,
    /// Optional visual style configured for the Beamer / `/projector` output.
    #[serde(default)]
    pub beamer_style: Option<ProjectorStylePayload>,
    /// Optional visual style configured for the `/stream` (OBS) output.
    #[serde(default)]
    pub stream_style: Option<ProjectorStylePayload>,
    /// Optional group-inherited or item-specific background for Beamer / `/projector`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projector_background: Option<ProjectorBackground>,
}

impl Default for LiveState {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            active_song_id: None,
            title: String::new(),
            subtitle: String::new(),
            key: String::new(),
            lines: Vec::new(),
            full_chordpro: None,
            sections: Vec::new(),
            current_section_index: None,
            stage_overlay: None,
            blackout: false,
            clear_text: false,
            copyright: String::new(),
            prompter_message: None,
            active_addons: Vec::new(),
            active_content: None,
            active_transition: None,
            beamer_style: None,
            stream_style: None,
            projector_background: None,
        }
    }
}

/// Filtered payload for `/audience`, `/projector`, and the native Beamer display.
/// Intentionally omits `prompter_message` and `full_chordpro`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AudiencePayload {
    pub schema_version: u32,
    pub active_song_id: Option<String>,
    pub title: String,
    pub lines: Vec<String>,
    pub stage_overlay: Option<StageOverlay>,
    pub blackout: bool,
    pub clear_text: bool,
    pub copyright: String,
    #[serde(default)]
    pub active_addons: Vec<RoutedAddon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_content: Option<ContentDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_transition: Option<TransitionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_style: Option<ProjectorStylePayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ProjectorBackground>,
}

/// Filtered payload for `/musician`.
/// Includes `full_chordpro` and section metadata, but strictly omits `prompter_message`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MusicianPayload {
    pub schema_version: u32,
    pub active_song_id: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub key: String,
    pub lines: Vec<String>,
    pub full_chordpro: Option<String>,
    pub sections: Vec<LiveSectionSummary>,
    pub current_section_index: Option<usize>,
    pub stage_overlay: Option<StageOverlay>,
    pub blackout: bool,
    pub clear_text: bool,
    pub copyright: String,
    #[serde(default)]
    pub active_addons: Vec<RoutedAddon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_transition: Option<TransitionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_style: Option<ProjectorStylePayload>,
}

/// Filtered payload for `/prompter`.
/// Exclusively carries `prompter_message` alongside the current lyrics section.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PrompterPayload {
    pub schema_version: u32,
    pub active_song_id: Option<String>,
    pub title: String,
    pub lines: Vec<String>,
    pub current_section_index: Option<usize>,
    pub stage_overlay: Option<StageOverlay>,
    pub blackout: bool,
    pub clear_text: bool,
    pub prompter_message: Option<String>,
    #[serde(default)]
    pub active_addons: Vec<RoutedAddon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_transition: Option<TransitionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_style: Option<ProjectorStylePayload>,
}

/// Compact payload for `/stream` (OBS / vMix lower-third overlay, capped to 4 lines).
/// Strictly omits `prompter_message` and `full_chordpro`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StreamPayload {
    pub schema_version: u32,
    pub active_song_id: Option<String>,
    pub title: String,
    pub lines: Vec<String>,
    pub stage_overlay: Option<StageOverlay>,
    pub blackout: bool,
    pub clear_text: bool,
    pub copyright: String,
    #[serde(default)]
    pub active_addons: Vec<RoutedAddon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_content: Option<ContentDescriptor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_transition: Option<TransitionSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_style: Option<ProjectorStylePayload>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct QueueProposal {
    #[serde(default = "default_live_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub song_id: String,
    pub title: String,
    #[serde(default)]
    pub requested_by: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created_at: String,
}

impl LiveState {
    fn addons_for(&self, target: DisplayTarget) -> Vec<RoutedAddon> {
        self.active_addons
            .iter()
            .filter(|addon| addon.targets.contains(&target))
            .cloned()
            .collect()
    }

    fn content_for(&self, target: DisplayTarget) -> Option<ContentDescriptor> {
        self.active_content
            .as_ref()
            .filter(|content| content.targets.contains(&target))
            .cloned()
    }

    fn audience_payload_for_target(&self, target: DisplayTarget) -> AudiencePayload {
        let hide_lines = self.blackout || self.clear_text;
        AudiencePayload {
            schema_version: self.schema_version,
            active_song_id: self.active_song_id.clone(),
            title: if hide_lines {
                String::new()
            } else {
                self.title.clone()
            },
            lines: if hide_lines {
                Vec::new()
            } else {
                self.lines.clone()
            },
            stage_overlay: if self.blackout {
                None
            } else {
                self.stage_overlay.clone()
            },
            blackout: self.blackout,
            clear_text: self.clear_text,
            copyright: if self.blackout {
                String::new()
            } else {
                self.copyright.clone()
            },
            active_addons: if self.blackout {
                Vec::new()
            } else {
                self.addons_for(target)
            },
            active_content: if self.blackout {
                None
            } else {
                self.content_for(target)
            },
            active_transition: self.active_transition.clone(),
            presentation_style: if target == DisplayTarget::Beamer {
                self.beamer_style.clone()
            } else {
                None
            },
            background: if target == DisplayTarget::Beamer && !self.blackout {
                self.projector_background.clone()
            } else {
                None
            },
        }
    }

    /// Filtered payload for browser `/audience` clients.
    pub fn to_audience_payload(&self) -> AudiencePayload {
        self.audience_payload_for_target(DisplayTarget::Audience)
    }

    /// Filtered payload for the native Beamer display (receives Beamer-routed addons & media).
    pub fn to_beamer_payload(&self) -> AudiencePayload {
        self.audience_payload_for_target(DisplayTarget::Beamer)
    }

    pub fn to_musician_payload(&self) -> MusicianPayload {
        MusicianPayload {
            schema_version: self.schema_version,
            active_song_id: self.active_song_id.clone(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            key: self.key.clone(),
            lines: self.lines.clone(),
            full_chordpro: self.full_chordpro.clone(),
            sections: self.sections.clone(),
            current_section_index: self.current_section_index,
            stage_overlay: self.stage_overlay.clone(),
            blackout: self.blackout,
            clear_text: self.clear_text,
            copyright: self.copyright.clone(),
            active_addons: self.addons_for(DisplayTarget::Musician),
            active_transition: self.active_transition.clone(),
            presentation_style: self
                .stream_style
                .clone()
                .or_else(|| self.beamer_style.clone()),
        }
    }

    pub fn to_prompter_payload(&self) -> PrompterPayload {
        PrompterPayload {
            schema_version: self.schema_version,
            active_song_id: self.active_song_id.clone(),
            title: self.title.clone(),
            lines: if self.blackout || self.clear_text {
                Vec::new()
            } else {
                self.lines.clone()
            },
            current_section_index: self.current_section_index,
            stage_overlay: self.stage_overlay.clone(),
            blackout: self.blackout,
            clear_text: self.clear_text,
            prompter_message: self.prompter_message.clone(),
            active_addons: self.addons_for(DisplayTarget::Teleprompter),
            active_transition: self.active_transition.clone(),
            presentation_style: self
                .stream_style
                .clone()
                .or_else(|| self.beamer_style.clone()),
        }
    }

    pub fn to_stream_payload(&self) -> StreamPayload {
        let hide_lines = self.blackout || self.clear_text;
        let lines = if hide_lines {
            Vec::new()
        } else {
            self.lines
                .iter()
                .filter(|line| !line.trim().is_empty())
                .take(MAX_STREAM_LINES)
                .cloned()
                .collect()
        };
        StreamPayload {
            schema_version: self.schema_version,
            active_song_id: self.active_song_id.clone(),
            title: if hide_lines {
                String::new()
            } else {
                self.title.clone()
            },
            lines,
            stage_overlay: if self.blackout {
                None
            } else {
                self.stage_overlay.clone()
            },
            blackout: self.blackout,
            clear_text: self.clear_text,
            copyright: if self.blackout {
                String::new()
            } else {
                self.copyright.clone()
            },
            active_addons: if self.blackout {
                Vec::new()
            } else {
                self.addons_for(DisplayTarget::Stream)
            },
            active_content: if self.blackout {
                None
            } else {
                self.content_for(DisplayTarget::Stream)
            },
            active_transition: self.active_transition.clone(),
            presentation_style: self
                .stream_style
                .clone()
                .or_else(|| self.beamer_style.clone()),
        }
    }

    /// Loads a song into the live state using a single language and full sections
    /// while preserving `prompter_message`, `blackout`, `clear_text`, and `stage_overlay`.
    pub fn load_song(&mut self, song: &Song, language: &str) {
        self.load_song_paginated(song, language, &[], 0);
    }

    /// Loads a song into the live state with optional ordered multilingual interleaving
    /// and a maximum number of lyric lines per slide (`0` = unlimited / whole section).
    pub fn load_song_paginated(
        &mut self,
        song: &Song,
        fallback_language: &str,
        display_languages: &[String],
        max_lines_per_slide: usize,
    ) {
        let effective_languages = resolve_display_languages(song, fallback_language, display_languages);
        let primary_layer = effective_languages
            .first()
            .and_then(|code| song.languages.get(code))
            .or_else(|| song.languages.get(fallback_language))
            .or_else(|| song.languages.get(&song.default_language))
            .or_else(|| song.languages.values().next());

        let (title, subtitle, layer_copyright, chordpro) = match primary_layer {
            Some(layer) => (
                layer.title.clone(),
                layer.subtitle.clone(),
                layer.copyright.clone(),
                render_sections(&layer.sections),
            ),
            None => (String::new(), String::new(), String::new(), String::new()),
        };

        let sections = paginate_song_slides(
            song,
            fallback_language,
            display_languages,
            max_lines_per_slide,
        );
        let first_lines = sections
            .first()
            .map(|section| section.lines.clone())
            .unwrap_or_default();

        self.active_song_id = if song.id.trim().is_empty() {
            None
        } else {
            Some(song.id.clone())
        };
        self.title = title;
        self.subtitle = subtitle;
        self.key = song.musical.original_key.clone();
        self.full_chordpro = if chordpro.trim().is_empty() {
            None
        } else {
            Some(chordpro)
        };
        self.current_section_index = (!sections.is_empty()).then_some(0);
        self.lines = first_lines;
        self.sections = sections;
        self.copyright = if !layer_copyright.trim().is_empty() {
            layer_copyright
        } else {
            song.metadata.copyright.clone()
        };
    }

    pub fn select_section(&mut self, index: usize) -> bool {
        let Some(section) = self.sections.get(index) else {
            return false;
        };
        self.current_section_index = Some(index);
        self.lines = section.lines.clone();
        true
    }

    pub fn next_section(&mut self) -> bool {
        if self.sections.is_empty() {
            return false;
        }
        let next = self
            .current_section_index
            .map(|index| (index + 1).min(self.sections.len() - 1))
            .unwrap_or(0);
        self.select_section(next)
    }

    pub fn previous_section(&mut self) -> bool {
        if self.sections.is_empty() {
            return false;
        }
        let prev = self
            .current_section_index
            .map(|index| index.saturating_sub(1))
            .unwrap_or(0);
        self.select_section(prev)
    }
}

/// Converts raw or structured ChordPro text into clean lyric-only sections suitable for live slides.
pub fn build_live_sections(chordpro: &str) -> Vec<LiveSectionSummary> {
    let view_sections = build_song_view(chordpro);
    let mut result = Vec::new();

    for (sec_idx, section) in view_sections.into_iter().enumerate() {
        let mut current_chunk: Vec<String> = Vec::new();
        let mut chunk_counter = 0usize;
        let base_label = section
            .label
            .clone()
            .unwrap_or_else(|| format!("Slide {}", sec_idx + 1));

        for line in section.lines {
            match line {
                SongViewLine::Empty => {
                    if section.section_type == "raw" && !current_chunk.is_empty() {
                        chunk_counter += 1;
                        let label = if chunk_counter == 1 && section.label.is_some() {
                            base_label.clone()
                        } else {
                            format!("Slide {}", result.len() + 1)
                        };
                        result.push(LiveSectionSummary {
                            id: format!("s{}", result.len() + 1),
                            label,
                            section_type: section.section_type.clone(),
                            lines: std::mem::take(&mut current_chunk),
                        });
                    }
                }
                SongViewLine::Comment(_) => {}
                SongViewLine::Lyrics { segments, .. } => {
                    let plain: String = segments
                        .into_iter()
                        .map(|segment| segment.lyrics)
                        .collect();
                    let trimmed = plain.trim();
                    if !trimmed.is_empty() {
                        current_chunk.push(trimmed.to_owned());
                    }
                }
            }
        }

        if !current_chunk.is_empty() {
            let label = if section.label.is_some() {
                base_label
            } else {
                format!("Slide {}", result.len() + 1)
            };
            result.push(LiveSectionSummary {
                id: format!("s{}", result.len() + 1),
                label,
                section_type: section.section_type,
                lines: current_chunk,
            });
        }
    }

    result
}

/// Resolves which song language keys should be rendered in order for a given display.
///
/// Honors `display_languages` in exact user-configured order (filtering to languages actually
/// present in `song.languages`). Falls back to `fallback_language`, `song.default_language`,
/// or the first available language layer when none of `display_languages` match.
pub fn resolve_display_languages(
    song: &Song,
    fallback_language: &str,
    display_languages: &[String],
) -> Vec<String> {
    let mut resolved = Vec::new();
    for requested in display_languages {
        let trimmed = requested.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(actual_key) = song
            .languages
            .keys()
            .find(|key| key.eq_ignore_ascii_case(trimmed))
        {
            if !resolved.iter().any(|existing| existing == actual_key) {
                resolved.push(actual_key.clone());
            }
        }
    }

    if !resolved.is_empty() {
        return resolved;
    }

    if let Some(actual_key) = song
        .languages
        .keys()
        .find(|key| key.eq_ignore_ascii_case(fallback_language))
    {
        return vec![actual_key.clone()];
    }
    if let Some(actual_key) = song
        .languages
        .keys()
        .find(|key| key.eq_ignore_ascii_case(&song.default_language))
    {
        return vec![actual_key.clone()];
    }
    if let Some(first) = song.languages.keys().next() {
        return vec![first.clone()];
    }
    Vec::new()
}

fn extract_layer_sections(layer: &LanguageLayer) -> Vec<LiveSectionSummary> {
    let mut sections = Vec::new();
    for (idx, section) in layer.sections.iter().enumerate() {
        if section.section_type == "raw" {
            let mut raw_slides = build_live_sections(&section.chordpro);
            for slide in &mut raw_slides {
                let n = sections.len() + 1;
                slide.id = format!("raw_{n}");
                if slide.label.starts_with("Slide ") {
                    slide.label = format!("Slide {n}");
                }
            }
            sections.extend(raw_slides);
            continue;
        }

        let clean_lines: Vec<String> = build_live_sections(&section.chordpro)
            .into_iter()
            .flat_map(|summary| summary.lines)
            .collect();
        if clean_lines.is_empty() {
            continue;
        }
        let label = if section.label.trim().is_empty() {
            format!("Slide {}", idx + 1)
        } else {
            section.label.clone()
        };
        let id = if section.id.trim().is_empty() {
            format!("sec_{}", sections.len() + 1)
        } else {
            section.id.clone()
        };
        sections.push(LiveSectionSummary {
            id,
            label,
            section_type: section.section_type.clone(),
            lines: clean_lines,
        });
    }
    sections
}

fn push_paginated_groups(
    result: &mut Vec<LiveSectionSummary>,
    base_label: &str,
    section_type: &str,
    groups: Vec<Vec<String>>,
    max_lines_per_slide: usize,
) {
    if groups.is_empty() {
        return;
    }

    let pages: Vec<Vec<String>> = if max_lines_per_slide == 0 {
        vec![groups.into_iter().flatten().collect()]
    } else {
        let mut chunks: Vec<Vec<String>> = Vec::new();
        let mut current: Vec<String> = Vec::new();
        for group in groups {
            if !current.is_empty() && current.len() + group.len() > max_lines_per_slide {
                chunks.push(std::mem::take(&mut current));
            }
            current.extend(group);
        }
        if !current.is_empty() {
            chunks.push(current);
        }
        chunks
    };

    let page_count = pages.len();
    for (page_idx, lines) in pages.into_iter().enumerate() {
        let label = if page_count > 1 {
            format!("{base_label} ({}/{page_count})", page_idx + 1)
        } else {
            base_label.to_owned()
        };
        result.push(LiveSectionSummary {
            id: format!("s{}", result.len() + 1),
            label,
            section_type: section_type.to_owned(),
            lines,
        });
    }
}

/// Paginates a song's sections into live slides, optionally interleaving multiple languages
/// in the exact order given by `display_languages` (e.g. 1st line DE, 2nd line EN, 3rd line FR)
/// while honoring `max_lines_per_slide` (`0` = unlimited / full section per slide).
pub fn paginate_song_slides(
    song: &Song,
    fallback_language: &str,
    display_languages: &[String],
    max_lines_per_slide: usize,
) -> Vec<LiveSectionSummary> {
    let effective_languages = resolve_display_languages(song, fallback_language, display_languages);
    if effective_languages.is_empty() {
        return Vec::new();
    }

    let layers_sections: Vec<Vec<LiveSectionSummary>> = effective_languages
        .iter()
        .filter_map(|code| song.languages.get(code))
        .map(extract_layer_sections)
        .collect();

    let Some(primary_sections) = layers_sections.first() else {
        return Vec::new();
    };

    let mut result = Vec::new();

    if layers_sections.len() == 1 {
        for section in primary_sections {
            let groups = section
                .lines
                .iter()
                .map(|line| vec![line.clone()])
                .collect();
            push_paginated_groups(
                &mut result,
                &section.label,
                &section.section_type,
                groups,
                max_lines_per_slide,
            );
        }
        return result;
    }

    for (sec_idx, primary) in primary_sections.iter().enumerate() {
        let matched: Vec<Option<&LiveSectionSummary>> = layers_sections
            .iter()
            .enumerate()
            .map(|(lang_idx, sections)| {
                if lang_idx == 0 {
                    Some(primary)
                } else {
                    sections
                        .iter()
                        .find(|candidate| {
                            !primary.id.is_empty()
                                && candidate.id.eq_ignore_ascii_case(&primary.id)
                        })
                        .or_else(|| sections.get(sec_idx))
                }
            })
            .collect();

        let max_rows = matched
            .iter()
            .flatten()
            .map(|section| section.lines.len())
            .max()
            .unwrap_or(0);

        let mut groups: Vec<Vec<String>> = Vec::with_capacity(max_rows);
        for row_idx in 0..max_rows {
            let mut row_group = Vec::with_capacity(matched.len());
            for sec_opt in &matched {
                if let Some(line) = sec_opt
                    .and_then(|sec| sec.lines.get(row_idx))
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    row_group.push(line.to_owned());
                }
            }
            if !row_group.is_empty() {
                groups.push(row_group);
            }
        }

        push_paginated_groups(
            &mut result,
            &primary.label,
            &primary.section_type,
            groups,
            max_lines_per_slide,
        );
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LanguageLayer, Section};

    fn sample_live_state() -> LiveState {
        LiveState {
            schema_version: CURRENT_SCHEMA_VERSION,
            active_song_id: Some("song-1".to_owned()),
            title: "Amazing Grace".to_owned(),
            subtitle: "Traditional".to_owned(),
            key: "G".to_owned(),
            lines: vec![
                "Line 1".to_owned(),
                "Line 2".to_owned(),
                "Line 3".to_owned(),
                "Line 4".to_owned(),
                "Line 5".to_owned(),
            ],
            full_chordpro: Some("[G]Amazing grace, how [C]sweet the sound".to_owned()),
            sections: vec![LiveSectionSummary {
                id: "s1".to_owned(),
                label: "Verse 1".to_owned(),
                section_type: "verse".to_owned(),
                lines: vec!["Line 1".to_owned(), "Line 2".to_owned()],
            }],
            current_section_index: Some(0),
            stage_overlay: Some(StageOverlay::InfoText {
                text: "Welcome!".to_owned(),
            }),
            blackout: false,
            clear_text: false,
            copyright: "Public Domain".to_owned(),
            prompter_message: Some("SECRET: Repeat chorus twice!".to_owned()),
            active_addons: Vec::new(),
            active_content: None,
            active_transition: None,
            beamer_style: None,
            stream_style: None,
            projector_background: None,
        }
    }

    #[test]
    fn audience_payload_never_leaks_prompter_message_or_chordpro() {
        let state = sample_live_state();
        let payload = state.to_audience_payload();
        let json = serde_json::to_string(&payload).expect("audience payload should serialize");

        assert!(!json.contains("prompter_message"));
        assert!(!json.contains("SECRET: Repeat chorus twice!"));
        assert!(!json.contains("full_chordpro"));
        assert!(!json.contains("[G]Amazing"));
        assert_eq!(payload.title, "Amazing Grace");
        assert_eq!(payload.lines.len(), 5);
    }

    #[test]
    fn musician_payload_has_chordpro_but_never_prompter_message() {
        let state = sample_live_state();
        let payload = state.to_musician_payload();
        let json = serde_json::to_string(&payload).expect("musician payload should serialize");

        assert!(!json.contains("prompter_message"));
        assert!(!json.contains("SECRET: Repeat chorus twice!"));
        assert_eq!(
            payload.full_chordpro.as_deref(),
            Some("[G]Amazing grace, how [C]sweet the sound")
        );
        assert_eq!(payload.key, "G");
    }

    #[test]
    fn prompter_payload_exclusively_receives_prompter_message() {
        let state = sample_live_state();
        let payload = state.to_prompter_payload();
        let json = serde_json::to_string(&payload).expect("prompter payload should serialize");

        assert_eq!(
            payload.prompter_message.as_deref(),
            Some("SECRET: Repeat chorus twice!")
        );
        assert!(!json.contains("full_chordpro"));
    }

    #[test]
    fn stream_payload_caps_lines_and_never_leaks_prompter_or_chords() {
        let state = sample_live_state();
        let payload = state.to_stream_payload();
        let json = serde_json::to_string(&payload).expect("stream payload should serialize");

        assert_eq!(payload.lines.len(), 4);
        assert!(!json.contains("prompter_message"));
        assert!(!json.contains("full_chordpro"));
    }

    #[test]
    fn blackout_and_clear_text_hide_audience_and_stream_lines() {
        let mut state = sample_live_state();
        state.clear_text = true;
        let cleared = state.to_audience_payload();
        assert!(cleared.lines.is_empty());
        assert!(cleared.stage_overlay.is_some());

        state.blackout = true;
        let blacked = state.to_audience_payload();
        assert!(blacked.lines.is_empty());
        assert!(blacked.stage_overlay.is_none());
        assert!(blacked.copyright.is_empty());
    }

    #[test]
    fn load_song_extracts_clean_lyric_slides_and_preserves_prompter_message() {
        let mut song = Song::default();
        song.id = "uuid-grace".to_owned();
        song.default_language = "en".to_owned();
        song.musical.original_key = "G".to_owned();
        song.languages.insert(
            "en".to_owned(),
            LanguageLayer {
                title: "Amazing Grace".to_owned(),
                sections: vec![
                    Section {
                        id: "v1".to_owned(),
                        section_type: "verse".to_owned(),
                        label: "Verse 1".to_owned(),
                        chordpro: "[G]Amazing grace\n[C]How sweet the sound".to_owned(),
                    },
                    Section {
                        id: "v2".to_owned(),
                        section_type: "verse".to_owned(),
                        label: "Verse 2".to_owned(),
                        chordpro: "[G]Twas grace that taught".to_owned(),
                    },
                ],
                ..LanguageLayer::default()
            },
        );

        let mut live = LiveState::default();
        live.prompter_message = Some("Cue guitar".to_owned());
        live.load_song(&song, "en");

        assert_eq!(live.title, "Amazing Grace");
        assert_eq!(live.sections.len(), 2);
        assert_eq!(live.lines, ["Amazing grace", "How sweet the sound"]);
        assert_eq!(live.prompter_message.as_deref(), Some("Cue guitar"));
        assert!(live.next_section());
        assert_eq!(live.current_section_index, Some(1));
        assert_eq!(live.lines, ["Twas grace that taught"]);
        assert!(live.previous_section());
        assert_eq!(live.current_section_index, Some(0));
    }

    #[test]
    fn routed_addons_and_video_content_respect_display_targets() {
        use crate::plugin::{
            BUILTIN_ADDON_INFOBOX_ID, ContentPlugin, DisplayAddonPlugin, FadeTransitionPlugin,
            InfoBoxAddonPlugin, MediaContentPlugin, PluginId, TransitionPlugin,
        };
        use serde_json::json;

        let infobox = InfoBoxAddonPlugin::new();
        let infobox_payload = infobox
            .render_payload(&json!({ "title": "Notice", "text": "Coffee after service" }))
            .expect("infobox payload should render");
        let media = MediaContentPlugin::new();
        let video_item = media
            .validate_item(&json!({ "content_type": "video", "uri": "intro.mp4", "label": "Intro Video" }))
            .expect("video item should validate");
        let fade = FadeTransitionPlugin::new()
            .describe(&json!({}))
            .expect("fade spec should describe");

        let mut state = sample_live_state();
        state.active_addons.push(RoutedAddon {
            plugin_id: PluginId::from(BUILTIN_ADDON_INFOBOX_ID),
            payload: infobox_payload,
            targets: vec![DisplayTarget::Beamer, DisplayTarget::Audience],
        });
        state.active_content = Some(video_item);
        state.active_transition = Some(fade.clone());

        // Beamer gets both the Beamer+Audience infobox AND the Beamer+Stream video content.
        let beamer = state.to_beamer_payload();
        assert_eq!(beamer.active_addons.len(), 1);
        assert!(beamer.active_content.is_some());
        assert_eq!(beamer.active_transition, Some(fade.clone()));

        // Browser Audience gets the infobox, NEVER the Beamer+Stream video content.
        let audience = state.to_audience_payload();
        assert_eq!(audience.active_addons.len(), 1);
        assert!(audience.active_content.is_none());
        assert_eq!(audience.active_transition, Some(fade.clone()));

        // Stream gets the video content, NEVER the Beamer+Audience infobox.
        let stream = state.to_stream_payload();
        assert!(stream.active_addons.is_empty());
        assert!(stream.active_content.is_some());

        // Prompter & Musician do NOT get the Beamer+Audience infobox.
        assert!(state.to_prompter_payload().active_addons.is_empty());
        assert!(state.to_musician_payload().active_addons.is_empty());
    }

    #[test]
    fn paginate_song_slides_splits_long_verse_by_max_lines() {
        let mut song = Song::default();
        song.default_language = "de".to_owned();
        song.languages.insert(
            "de".to_owned(),
            LanguageLayer {
                title: "Langer Song".to_owned(),
                sections: vec![Section {
                    id: "v1".to_owned(),
                    section_type: "verse".to_owned(),
                    label: "Verse 1".to_owned(),
                    chordpro: (1..=10)
                        .map(|n| format!("[C]Zeile {n}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                }],
                ..LanguageLayer::default()
            },
        );

        let slides = paginate_song_slides(&song, "de", &[], 4);
        assert_eq!(slides.len(), 3);
        assert_eq!(slides[0].label, "Verse 1 (1/3)");
        assert_eq!(slides[0].lines, ["Zeile 1", "Zeile 2", "Zeile 3", "Zeile 4"]);
        assert_eq!(slides[1].label, "Verse 1 (2/3)");
        assert_eq!(slides[1].lines, ["Zeile 5", "Zeile 6", "Zeile 7", "Zeile 8"]);
        assert_eq!(slides[2].label, "Verse 1 (3/3)");
        assert_eq!(slides[2].lines, ["Zeile 9", "Zeile 10"]);

        let unlimited = paginate_song_slides(&song, "de", &[], 0);
        assert_eq!(unlimited.len(), 1);
        assert_eq!(unlimited[0].label, "Verse 1");
        assert_eq!(unlimited[0].lines.len(), 10);
    }

    #[test]
    fn paginate_song_slides_interleaves_ordered_multilingual_lines_within_limit() {
        let mut song = Song::default();
        song.default_language = "de".to_owned();
        song.languages.insert(
            "de".to_owned(),
            LanguageLayer {
                title: "Gnade".to_owned(),
                sections: vec![Section {
                    id: "v1".to_owned(),
                    section_type: "verse".to_owned(),
                    label: "Verse 1".to_owned(),
                    chordpro: "Erstaunliche Gnade\nWie süß der Klang".to_owned(),
                }],
                ..LanguageLayer::default()
            },
        );
        song.languages.insert(
            "en".to_owned(),
            LanguageLayer {
                title: "Amazing Grace".to_owned(),
                sections: vec![Section {
                    id: "v1".to_owned(),
                    section_type: "verse".to_owned(),
                    label: "Verse 1".to_owned(),
                    chordpro: "Amazing grace\nHow sweet the sound".to_owned(),
                }],
                ..LanguageLayer::default()
            },
        );
        song.languages.insert(
            "fr".to_owned(),
            LanguageLayer {
                title: "Grâce infinie".to_owned(),
                sections: vec![Section {
                    id: "v1".to_owned(),
                    section_type: "verse".to_owned(),
                    label: "Couplet 1".to_owned(),
                    chordpro: "Grâce infinie\nQuel son si doux".to_owned(),
                }],
                ..LanguageLayer::default()
            },
        );

        let langs = vec!["de".to_owned(), "en".to_owned(), "fr".to_owned()];
        let slides = paginate_song_slides(&song, "de", &langs, 3);
        assert_eq!(slides.len(), 2);
        assert_eq!(slides[0].label, "Verse 1 (1/2)");
        assert_eq!(
            slides[0].lines,
            ["Erstaunliche Gnade", "Amazing grace", "Grâce infinie"]
        );
        assert_eq!(slides[1].label, "Verse 1 (2/2)");
        assert_eq!(
            slides[1].lines,
            ["Wie süß der Klang", "How sweet the sound", "Quel son si doux"]
        );

        // With 6 max lines, both interleaved line-sets fit on one slide.
        let slides_6 = paginate_song_slides(&song, "de", &langs, 6);
        assert_eq!(slides_6.len(), 1);
        assert_eq!(slides_6[0].lines.len(), 6);
    }

    #[test]
    fn projector_payload_includes_beamer_style_and_omits_prompter_message() {
        let state = LiveState {
            title: "Projection Hymn".to_owned(),
            lines: vec!["Line one".to_owned()],
            full_chordpro: Some("[C]Line one".to_owned()),
            prompter_message: Some("Secret stage cue".to_owned()),
            beamer_style: Some(ProjectorStylePayload {
                background: [12, 16, 24],
                lyrics_color: [250, 250, 250],
                highlight_color: [100, 180, 255],
                lyrics_font_size: 42.0,
                text_outline_enabled: true,
                text_outline_color: [0, 0, 0],
                text_outline_width: 2.5,
            }),
            ..LiveState::default()
        };

        let beamer = state.to_beamer_payload();
        assert_eq!(beamer.presentation_style, state.beamer_style);
        let json = serde_json::to_string(&beamer).expect("beamer payload should serialize");
        assert!(!json.contains("Secret stage cue"));
        assert!(!json.contains("[C]Line one"));

        // Audience smartphone payload keeps presentation_style omitted so phones use their own theme.
        let audience = state.to_audience_payload();
        assert!(audience.presentation_style.is_none());
        assert!(audience.background.is_none());
        assert_eq!(DisplayRole::from_query("projector"), Some(DisplayRole::Projector));
        assert_eq!(DisplayRole::from_query("beamer"), Some(DisplayRole::Projector));
    }

    #[test]
    fn projector_background_routes_only_to_beamer_and_hides_on_blackout() {
        let mut state = LiveState {
            title: "Worship Song".to_owned(),
            lines: vec!["Sing aloud".to_owned()],
            projector_background: Some(ProjectorBackground {
                image_path: Some("media/worship-bg.jpg".to_owned()),
                background_color: Some([18, 28, 52]),
                scrim_opacity: 0.45,
                text_color: Some([255, 255, 255]),
                highlight_color: Some([120, 200, 255]),
            }),
            ..LiveState::default()
        };

        let beamer = state.to_beamer_payload();
        assert_eq!(beamer.background, state.projector_background);

        // Audience smartphones never receive heavy background images.
        let audience = state.to_audience_payload();
        assert!(audience.background.is_none());

        // Blackout suppresses background completely even on Beamer.
        state.blackout = true;
        assert!(state.to_beamer_payload().background.is_none());
    }
}
