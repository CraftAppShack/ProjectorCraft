use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

use eframe::egui;
use fontdb::{Database, Family, Query, Source, Style, Weight};
use lyrics_core::data::fonts::{EXCLUDED_UI_FONT_SUBSTRINGS, PREFERRED_UI_FONTS};

use crate::settings::UiFontSize;

const CUSTOM_UI_FONT_KEY: &str = "projectorcraft_ui_font";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FontApplyOutcome {
    BuiltInDefault,
    Loaded(String),
    FallbackUsed {
        requested: String,
        active_fallback: Option<String>,
    },
}

pub(crate) struct SystemFontCatalog {
    db: Database,
    preferred: Vec<String>,
    families: Vec<String>,
}

impl SystemFontCatalog {
    pub(crate) fn load() -> Self {
        let mut db = Database::new();
        db.load_system_fonts();
        Self::from_database(db)
    }

    fn from_database(db: Database) -> Self {
        let mut unique = BTreeSet::new();
        for face in db.faces() {
            if face.style != Style::Normal || face.monospaced {
                continue;
            }
            for (name, _lang) in &face.families {
                let trimmed = name.trim();
                if trimmed.is_empty() || is_excluded_font_family(trimmed) {
                    continue;
                }
                unique.insert(trimmed.to_owned());
            }
        }

        let families: Vec<String> = unique.into_iter().collect();
        let preferred: Vec<String> = PREFERRED_UI_FONTS
            .iter()
            .filter_map(|candidate| {
                families
                    .iter()
                    .find(|installed| installed.eq_ignore_ascii_case(candidate))
                    .cloned()
            })
            .collect();

        Self {
            db,
            preferred,
            families,
        }
    }

    pub(crate) fn preferred_families(&self) -> &[String] {
        &self.preferred
    }

    pub(crate) fn all_families(&self) -> &[String] {
        &self.families
    }

    fn load_family_bytes(&self, family_name: &str) -> Option<(Vec<u8>, u32)> {
        let query = Query {
            families: &[Family::Name(family_name)],
            weight: Weight::NORMAL,
            style: Style::Normal,
            ..Query::default()
        };
        let face_id = self.db.query(&query).or_else(|| {
            // Fall back to any normal-style face matching the family name case-insensitively.
            self.db.faces().find_map(|face| {
                if face.style != Style::Normal {
                    return None;
                }
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(family_name))
                    .then_some(face.id)
            })
        })?;
        let face = self.db.face(face_id)?;
        let bytes = match &face.source {
            Source::File(path) => fs::read(path).ok()?,
            Source::Binary(data) => data.as_ref().as_ref().to_vec(),
            Source::SharedFile(_, data) => data.as_ref().as_ref().to_vec(),
        };
        if bytes.is_empty() {
            return None;
        }
        Some((bytes, face.index))
    }

    pub(crate) fn build_font_definitions(
        &self,
        requested_family: Option<&str>,
    ) -> (egui::FontDefinitions, FontApplyOutcome) {
        let mut defs = egui::FontDefinitions::default();
        let Some(requested) = requested_family.map(str::trim).filter(|name| !name.is_empty())
        else {
            return (defs, FontApplyOutcome::BuiltInDefault);
        };

        if let Some((bytes, index)) = self.load_family_bytes(requested) {
            insert_primary_proportional_font(&mut defs, bytes, index);
            return (defs, FontApplyOutcome::Loaded(requested.to_owned()));
        }

        // Requested font does not exist on this system -> try preferred installed system font,
        // otherwise keep egui's bundled built-in font cleanly without failing.
        for fallback_name in &self.preferred {
            if let Some((bytes, index)) = self.load_family_bytes(fallback_name) {
                insert_primary_proportional_font(&mut defs, bytes, index);
                return (
                    defs,
                    FontApplyOutcome::FallbackUsed {
                        requested: requested.to_owned(),
                        active_fallback: Some(fallback_name.clone()),
                    },
                );
            }
        }

        (
            defs,
            FontApplyOutcome::FallbackUsed {
                requested: requested.to_owned(),
                active_fallback: None,
            },
        )
    }
}

fn insert_primary_proportional_font(
    defs: &mut egui::FontDefinitions,
    bytes: Vec<u8>,
    index: u32,
) {
    let mut data = egui::FontData::from_owned(bytes);
    data.index = index;
    defs.font_data
        .insert(CUSTOM_UI_FONT_KEY.to_owned(), Arc::new(data));
    defs.families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, CUSTOM_UI_FONT_KEY.to_owned());
}

fn is_excluded_font_family(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    EXCLUDED_UI_FONT_SUBSTRINGS
        .iter()
        .any(|needle| lower.contains(needle))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UiTextSizes {
    pub(crate) small: f32,
    pub(crate) body: f32,
    pub(crate) button: f32,
    pub(crate) monospace: f32,
    pub(crate) heading: f32,
}

pub(crate) const BASE_TEXT_SIZES: UiTextSizes = UiTextSizes {
    small: 11.5,
    body: 13.5,
    button: 13.5,
    monospace: 12.5,
    heading: 19.5,
};

pub(crate) fn zoom_factor_for(size: UiFontSize) -> f32 {
    match size {
        UiFontSize::Small => 0.90,
        UiFontSize::Normal => 1.00,
        UiFontSize::Large => 1.15,
        UiFontSize::Larger => 1.30,
    }
}

pub(crate) fn apply_base_text_styles(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::proportional(BASE_TEXT_SIZES.small),
        );
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(BASE_TEXT_SIZES.body),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::proportional(BASE_TEXT_SIZES.button),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            egui::FontId::monospace(BASE_TEXT_SIZES.monospace),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::proportional(BASE_TEXT_SIZES.heading),
        );
    });
}

pub(crate) fn apply_ui_font_size(ctx: &egui::Context, font_size: UiFontSize) {
    apply_base_text_styles(ctx);
    ctx.set_zoom_factor(zoom_factor_for(font_size));
}

pub(crate) fn apply_ui_typography(
    ctx: &egui::Context,
    catalog: &SystemFontCatalog,
    requested_family: Option<&str>,
    font_size: UiFontSize,
) -> FontApplyOutcome {
    let (defs, outcome) = catalog.build_font_definitions(requested_family);
    ctx.set_fonts(defs);
    apply_ui_font_size(ctx, font_size);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_font_falls_back_gracefully_without_error() {
        let empty_catalog = SystemFontCatalog::from_database(Database::new());
        let (defs, outcome) =
            empty_catalog.build_font_definitions(Some("NonExistentFontFamily_XYZ_999"));

        assert_eq!(
            outcome,
            FontApplyOutcome::FallbackUsed {
                requested: "NonExistentFontFamily_XYZ_999".to_owned(),
                active_fallback: None,
            }
        );
        assert!(defs.families.contains_key(&egui::FontFamily::Proportional));
    }

    #[test]
    fn font_size_presets_scale_zoom_monotonically_with_readable_small_text() {
        let small = zoom_factor_for(UiFontSize::Small);
        let normal = zoom_factor_for(UiFontSize::Normal);
        let large = zoom_factor_for(UiFontSize::Large);
        let larger = zoom_factor_for(UiFontSize::Larger);

        assert!(BASE_TEXT_SIZES.small >= 11.5);
        assert!(small < normal && normal < large && large < larger);
        assert!((normal - 1.0).abs() < 0.001);
    }

    #[test]
    fn apply_ui_font_size_updates_egui_context_styles_and_zoom() {
        let ctx = egui::Context::default();
        apply_ui_font_size(&ctx, UiFontSize::Larger);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        assert!((ctx.zoom_factor() - 1.30).abs() < 0.01);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let style = ctx.style_of(theme);
            let small_size = style.text_styles[&egui::TextStyle::Small].size;
            let body_size = style.text_styles[&egui::TextStyle::Body].size;
            assert!((small_size - BASE_TEXT_SIZES.small).abs() < 0.01);
            assert!((body_size - BASE_TEXT_SIZES.body).abs() < 0.01);
        }
    }
}
