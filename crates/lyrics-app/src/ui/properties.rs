use std::collections::BTreeMap;

use eframe::egui;
use lyrics_core::data::metadata::{LEGAL_REF_SCHEMES, LINK_TYPES};
use lyrics_core::model::{LegalRef, Link, Reference};

use crate::app::ProjectorCraftApp;
use crate::i18n::I18n;
use crate::time_format::format_local_timestamp;

use super::icons::icon_image;
use super::language::draw_language_combo;

impl ProjectorCraftApp {
    pub(crate) fn draw_properties(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.i18n.t("properties-title"));
        ui.separator();

        let content_max_width = (ui.available_width() - 14.0).max(240.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(content_max_width);
                egui::CollapsingHeader::new(self.i18n.t("properties-section-notes"))
                    .default_open(true)
                    .show(ui, |ui| {
                        self.draw_notes_properties(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-musical"))
                    .default_open(true)
                    .show(ui, |ui| {
                        self.draw_musical_properties(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-release"))
                    .default_open(true)
                    .show(ui, |ui| {
                        self.draw_release_properties(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-classification"))
                    .default_open(true)
                    .show(ui, |ui| {
                        self.draw_classification_properties(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-language"))
                    .default_open(false)
                    .show(ui, |ui| {
                        self.draw_language_properties(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-copyright"))
                    .default_open(false)
                    .show(ui, |ui| {
                        self.draw_copyright_properties(ui);
                    });

                let ref_tooltip = self.i18n.t("properties-references-tooltip");
                let ref_header =
                    egui::CollapsingHeader::new(self.i18n.t("properties-section-references"))
                        .default_open(false)
                        .show(ui, |ui| {
                            self.draw_reference_properties(ui);
                        });
                ref_header.header_response.on_hover_text(ref_tooltip);

                egui::CollapsingHeader::new(self.i18n.t("properties-section-links"))
                    .default_open(false)
                    .show(ui, |ui| {
                        self.draw_link_properties(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-custom-fields"))
                    .default_open(false)
                    .show(ui, |ui| {
                        self.draw_custom_fields(ui);
                    });

                egui::CollapsingHeader::new(self.i18n.t("properties-section-file-info"))
                    .default_open(false)
                    .show(ui, |ui| {
                        self.draw_file_info(ui);
                    });
            });
    }

    pub(crate) fn draw_notes_properties(&mut self, ui: &mut egui::Ui) {
        let active_lang = self.ensure_active_song_language();
        if self.song.languages.len() > 1 {
            ui.label(
                egui::RichText::new(self.i18n.t_one(
                    "properties-active-language",
                    "language",
                    active_lang.to_ascii_uppercase(),
                ))
                .small()
                .color(self.theme.text_muted),
            );
        }
        let layer = self.song.languages.entry(active_lang).or_default();
        let notes_width = (ui.available_width() - 4.0).max(160.0);
        if ui
            .add(
                egui::TextEdit::multiline(&mut layer.notes)
                    .desired_width(notes_width)
                    .desired_rows(3),
            )
            .changed()
        {
            self.is_dirty = true;
        }
    }

    pub(crate) fn draw_release_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        if Self::draw_property_field(
            ui,
            "album",
            &i18n.t("properties-album"),
            &mut self.song.metadata.album,
        ) {
            self.is_dirty = true;
        }
        if Self::draw_property_field(
            ui,
            "track_number",
            &i18n.t("properties-track-number"),
            &mut self.song.metadata.track_number,
        ) {
            self.is_dirty = true;
        }
        if Self::draw_property_field(
            ui,
            "year",
            &i18n.t("properties-year"),
            &mut self.song.metadata.year,
        ) {
            self.is_dirty = true;
        }
    }

    pub(crate) fn draw_property_field(
        ui: &mut egui::Ui,
        id: &str,
        label: &str,
        value: &mut String,
    ) -> bool {
        let mut changed = false;
        let label_width = 112.0;
        let input_width = (ui.available_width() - label_width - 12.0).max(96.0);
        ui.push_id(("property", id), |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [label_width, 20.0],
                    egui::Label::new(label).truncate(),
                )
                .on_hover_text(label);
                changed |= ui
                    .add(egui::TextEdit::singleline(value).desired_width(input_width))
                    .changed();
            });
        });
        changed
    }

    pub(crate) fn draw_musical_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        Self::draw_property_field(ui, "bpm", &i18n.t("properties-bpm"), &mut self.song.musical.bpm);
        Self::draw_property_field(
            ui,
            "time_signature",
            &i18n.t("properties-time-signature"),
            &mut self.song.musical.time_signature,
        );
        Self::draw_property_field(
            ui,
            "duration",
            &i18n.t("properties-duration"),
            &mut self.song.musical.duration,
        );
        Self::draw_property_field(
            ui,
            "original_key",
            &i18n.t("properties-original-key"),
            &mut self.song.musical.original_key,
        );
        Self::draw_property_field(
            ui,
            "last_played_key",
            &i18n.t("properties-last-played-key"),
            &mut self.song.musical.last_played_key,
        );
        Self::draw_property_field(
            ui,
            "capo",
            &i18n.t("properties-capo"),
            &mut self.song.musical.capo,
        );
        Self::draw_property_field(
            ui,
            "feel",
            &i18n.t("properties-feel"),
            &mut self.song.musical.feel,
        );
        Self::draw_property_field(
            ui,
            "vocal_range",
            &i18n.t("properties-vocal-range"),
            &mut self.song.musical.vocal_range,
        );

        ui.add_space(6.0);
        let section_order_label = i18n.t("properties-section-order");
        let section_order_tooltip = i18n.t("properties-section-order-tooltip");
        let active_lang = self.ensure_active_song_language();
        let active_sections = self
            .song
            .languages
            .get(&active_lang)
            .map(|layer| layer.sections.as_slice())
            .unwrap_or(&[]);
        let live_order: Vec<String> = if self.song_view_mode
            == crate::app::SongViewMode::ArrangementEditor
            && !self.arrangement_sections.is_empty()
        {
            self.arrangement_sections
                .iter()
                .map(|section| {
                    if section.label.trim().is_empty() {
                        section.id.clone()
                    } else {
                        format!("{} ({})", section.label.trim(), section.id)
                    }
                })
                .collect()
        } else {
            self.song
                .musical
                .default_arrangement
                .iter()
                .map(|section_id| {
                    active_sections
                        .iter()
                        .find(|section| section.id == *section_id)
                        .filter(|section| !section.label.trim().is_empty())
                        .map(|section| format!("{} ({})", section.label.trim(), section.id))
                        .unwrap_or_else(|| section_id.clone())
                })
                .collect()
        };
        let is_raw_only = !live_order.is_empty()
            && live_order
                .iter()
                .all(|entry| entry.eq_ignore_ascii_case("raw"));
        let effective_tooltip = if is_raw_only {
            i18n.t("properties-section-order-raw-tooltip")
        } else {
            section_order_tooltip
        };
        let order_display = if live_order.is_empty() {
            i18n.t("properties-section-order-empty")
        } else {
            live_order.join(" → ")
        };
        ui.label(egui::RichText::new(section_order_label).strong())
            .on_hover_text(&effective_tooltip);
        ui.add(
            egui::Label::new(
                egui::RichText::new(order_display)
                    .small()
                    .color(if live_order.is_empty() || is_raw_only {
                        self.theme.text_muted
                    } else {
                        self.theme.text_primary
                    }),
            )
            .wrap(),
        )
        .on_hover_text(effective_tooltip);
    }

    pub(crate) fn draw_classification_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        ui.label(egui::RichText::new(i18n.t("properties-categories")).strong());
        let mut remove_category = None;
        for (index, category) in self.song.metadata.categories.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(category);
                if ui.button("×").clicked() {
                    remove_category = Some(index);
                }
            });
        }
        if let Some(index) = remove_category {
            self.song.metadata.categories.remove(index);
            self.is_dirty = true;
        }

        ui.horizontal(|ui| {
            let input_response = ui.add(
                egui::TextEdit::singleline(&mut self.category_input)
                    .hint_text(i18n.t("properties-new-category-hint"))
                    .desired_width(180.0),
            );
            let tint = self.theme.text_primary;
            if ui
                .add(egui::Button::image(icon_image("plus", 18.0, tint)).small())
                .on_hover_text(i18n.t("properties-add-category-tooltip"))
                .clicked()
                || input_response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                self.add_category();
            }
        });

        let suggestions = self.category_catalog.categories.clone();
        let mut suggestion = None;
        egui::ComboBox::from_id_salt("category_suggestions")
            .selected_text(i18n.t("properties-category-suggestions"))
            .show_ui(ui, |ui| {
                for category in suggestions {
                    if ui.selectable_label(false, &category).clicked() {
                        suggestion = Some(category);
                    }
                }
            });
        if let Some(category) = suggestion {
            self.category_input = category;
            self.add_category();
        }

        ui.label(egui::RichText::new(i18n.t("properties-genres")).strong());
        let mut remove_genre = None;
        for (index, genre) in self.song.metadata.genres.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(genre);
                if ui.button("×").clicked() {
                    remove_genre = Some(index);
                }
            });
        }
        if let Some(index) = remove_genre {
            self.song.metadata.genres.remove(index);
            self.is_dirty = true;
        }

        ui.horizontal(|ui| {
            let input_response = ui.add(
                egui::TextEdit::singleline(&mut self.genre_input)
                    .hint_text(i18n.t("properties-new-genre-hint"))
                    .desired_width(180.0),
            );
            let tint = self.theme.text_primary;
            if ui
                .add(egui::Button::image(icon_image("plus", 18.0, tint)).small())
                .on_hover_text(i18n.t("properties-add-genre-tooltip"))
                .clicked()
                || input_response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                self.add_genre();
            }
        });

        let suggestions = self.genre_catalog.genres.clone();
        let mut suggestion = None;
        egui::ComboBox::from_id_salt("genre_suggestions")
            .selected_text(i18n.t("properties-genre-suggestions"))
            .show_ui(ui, |ui| {
                for genre in suggestions {
                    if ui.selectable_label(false, &genre).clicked() {
                        suggestion = Some(genre);
                    }
                }
            });
        if let Some(genre) = suggestion {
            self.genre_input = genre;
            self.add_genre();
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new(i18n.t("properties-tags")).strong());
        Self::draw_string_list(
            ui,
            &i18n,
            &mut self.song.metadata.tags,
            &i18n.t("properties-add-tag"),
        );
    }

    pub(crate) fn draw_language_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        let favorite_languages = self.settings.favorite_languages.clone();
        let search_hint = i18n.t("song-language-search-hint");
        let active_lang = self.ensure_active_song_language();
        let mut reassigned_lang = active_lang.clone();
        ui.horizontal(|ui| {
            ui.label(i18n.t("properties-active-language-label"));
            draw_language_combo(
                ui,
                "active_song_language_code",
                &mut reassigned_lang,
                &favorite_languages,
                &search_hint,
                false,
            );
        });
        if !reassigned_lang.is_empty() && reassigned_lang != active_lang {
            self.change_active_song_language_code(&reassigned_lang);
        }
        let active_lang = self.ensure_active_song_language();
        ui.horizontal(|ui| {
            ui.label(i18n.t("properties-default-language"));
            if draw_language_combo(
                ui,
                "default_language",
                &mut self.song.default_language,
                &favorite_languages,
                &search_hint,
                false,
            ) {
                self.is_dirty = true;
            }
        });
        ui.label(i18n.t_count("properties-language-layers", self.song.languages.len()));

        ui.add_space(6.0);
        let alt_titles_label = i18n.t("properties-alt-titles");
        let add_alt_title_label = i18n.t("properties-add-alt-title");
        let layer = self.song.languages.entry(active_lang).or_default();
        ui.label(egui::RichText::new(&alt_titles_label).strong());
        let before_alt = layer.alt_titles.clone();
        Self::draw_string_list(ui, &i18n, &mut layer.alt_titles, &add_alt_title_label);
        if layer.alt_titles != before_alt {
            self.is_dirty = true;
        }
    }

    pub(crate) fn draw_copyright_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        let active_lang = self.ensure_active_song_language();
        Self::draw_property_field(
            ui,
            "copyright",
            &i18n.t("properties-copyright"),
            &mut self.song.metadata.copyright,
        );
        let lang_copyright_label = i18n.t_one(
            "properties-language-copyright",
            "language",
            active_lang.to_ascii_uppercase(),
        );
        let layer = self.song.languages.entry(active_lang).or_default();
        let before = layer.copyright.clone();
        Self::draw_property_field(
            ui,
            "language_copyright",
            &lang_copyright_label,
            &mut layer.copyright,
        );
        if layer.copyright != before {
            self.is_dirty = true;
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new(i18n.t("properties-legal-references")).strong());
        Self::draw_legal_ref_list(ui, &i18n, &mut self.song.metadata.legal_refs);
    }

    pub(crate) fn draw_reference_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        ui.label(egui::RichText::new(i18n.t("properties-references")).strong())
            .on_hover_text(i18n.t("properties-references-tooltip"));
        Self::draw_reference_list(ui, &i18n, &mut self.song.metadata.references, "reference");
        ui.add_space(8.0);
        ui.label(egui::RichText::new(i18n.t("properties-external-references")).strong());
        Self::draw_reference_list(
            ui,
            &i18n,
            &mut self.song.metadata.external_refs,
            "external_reference",
        );
    }

    pub(crate) fn draw_link_properties(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        Self::draw_link_list(ui, &i18n, &mut self.song.metadata.links);
    }

    pub(crate) fn draw_custom_fields(&mut self, ui: &mut egui::Ui) {
        let delete_label = self.i18n.t("common-delete");
        let add_field_label = self.i18n.t("properties-add-custom-field");
        let fields = self.song.custom_fields.get_or_insert_with(BTreeMap::new);
        let mut remove_key = None;
        let mut rename = None;

        for (key, value) in fields.iter_mut() {
            let original_key = key.clone();
            let mut edited_key = original_key.clone();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut edited_key).desired_width(105.0));
                ui.add(egui::TextEdit::singleline(value).desired_width(150.0));
                if ui.button(&delete_label).clicked() {
                    remove_key = Some(original_key.clone());
                }
            });
            if edited_key != original_key {
                rename = Some((original_key, edited_key));
            }
        }

        if let Some(key) = remove_key {
            fields.remove(&key);
        }
        if let Some((old_key, new_key)) = rename {
            if !fields.contains_key(&new_key) {
                if let Some(value) = fields.remove(&old_key) {
                    fields.insert(new_key, value);
                }
            }
        }

        if ui.button(&add_field_label).clicked() {
            let mut index = 1;
            let mut key = "field_1".to_owned();
            while fields.contains_key(&key) {
                index += 1;
                key = format!("field_{index}");
            }
            fields.insert(key, String::new());
        }
    }

    pub(crate) fn draw_file_info(&mut self, ui: &mut egui::Ui) {
        ui.label(self.i18n.t_one(
            "properties-schema-version",
            "version",
            self.song.schema_version.to_string(),
        ));
        ui.label(self.i18n.t_one("properties-song-id", "id", &self.song.id));
        let slug_label = self.i18n.t("properties-slug");
        let slug_width = (ui.available_width() - 72.0).max(100.0);
        ui.horizontal(|ui| {
            ui.label(&slug_label);
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.song_slug).desired_width(slug_width),
            );
            if response.changed() {
                self.is_dirty = true;
            }
        });
        let created_display = format_local_timestamp(&self.song.technical.created_at);
        let updated_display = format_local_timestamp(&self.song.technical.updated_at);
        let created_label = ui.label(self.i18n.t_one(
            "properties-created",
            "timestamp",
            &created_display,
        ));
        if !self.song.technical.created_at.trim().is_empty() {
            created_label.on_hover_text(&self.song.technical.created_at);
        }
        let updated_label = ui.label(self.i18n.t_one(
            "properties-updated",
            "timestamp",
            &updated_display,
        ));
        if !self.song.technical.updated_at.trim().is_empty() {
            updated_label.on_hover_text(&self.song.technical.updated_at);
        }
    }

    pub(crate) fn draw_string_list(
        ui: &mut egui::Ui,
        i18n: &I18n,
        values: &mut Vec<String>,
        add_button_label: &str,
    ) {
        let delete_label = i18n.t("common-delete");
        let mut remove_index = None;
        for (index, value) in values.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 72.0).max(120.0);
                ui.add(egui::TextEdit::singleline(value).desired_width(width));
                if ui.button(&delete_label).clicked() {
                    remove_index = Some(index);
                }
            });
        }
        if let Some(index) = remove_index {
            values.remove(index);
        }
        if ui.button(add_button_label).clicked() {
            values.push(String::new());
        }
    }

    pub(crate) fn draw_reference_list(
        ui: &mut egui::Ui,
        i18n: &I18n,
        references: &mut Vec<Reference>,
        id_prefix: &str,
    ) {
        let delete_label = i18n.t("common-delete");
        let source_label = i18n.t("properties-source");
        let value_label = i18n.t("properties-value");
        let mut remove_index = None;
        for (index, reference) in references.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(i18n.t_one(
                        "properties-reference-item",
                        "index",
                        (index + 1).to_string(),
                    ));
                    if ui.button(&delete_label).clicked() {
                        remove_index = Some(index);
                    }
                });
                Self::draw_property_field(
                    ui,
                    &format!("{id_prefix}_source_{index}"),
                    &source_label,
                    &mut reference.source,
                );
                Self::draw_property_field(
                    ui,
                    &format!("{id_prefix}_value_{index}"),
                    &value_label,
                    &mut reference.value,
                );
            });
        }
        if let Some(index) = remove_index {
            references.remove(index);
        }
        if ui.button(i18n.t("properties-add-reference")).clicked() {
            references.push(Reference::default());
        }
    }

    pub(crate) fn draw_legal_ref_list(
        ui: &mut egui::Ui,
        i18n: &I18n,
        references: &mut Vec<LegalRef>,
    ) {
        let delete_label = i18n.t("common-delete");
        let scheme_label = i18n.t("properties-legal-scheme");
        let value_label = i18n.t("properties-value");
        let other_label = i18n.t("properties-type-other");
        let custom_hint = i18n.t("properties-custom-scheme-hint");
        let mut remove_index = None;
        for (index, reference) in references.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(i18n.t_one(
                        "properties-legal-reference-item",
                        "index",
                        (index + 1).to_string(),
                    ));
                    if ui.button(&delete_label).clicked() {
                        remove_index = Some(index);
                    }
                });
                Self::draw_preset_or_custom_field(
                    ui,
                    &format!("legal_scheme_{index}"),
                    &scheme_label,
                    &mut reference.scheme,
                    &LEGAL_REF_SCHEMES,
                    &other_label,
                    &custom_hint,
                );
                Self::draw_property_field(
                    ui,
                    &format!("legal_value_{index}"),
                    &value_label,
                    &mut reference.value,
                );
            });
        }
        if let Some(index) = remove_index {
            references.remove(index);
        }
        if ui.button(i18n.t("properties-add-legal-reference")).clicked() {
            references.push(LegalRef {
                scheme: LEGAL_REF_SCHEMES[0].to_owned(),
                value: String::new(),
            });
        }
    }

    pub(crate) fn draw_link_list(ui: &mut egui::Ui, i18n: &I18n, links: &mut Vec<Link>) {
        let delete_label = i18n.t("common-delete");
        let type_label = i18n.t("properties-link-type");
        let label_text = i18n.t("properties-link-label");
        let uri_label = i18n.t("properties-link-uri");
        let other_label = i18n.t("properties-type-other");
        let custom_hint = i18n.t("properties-custom-type-hint");
        let mut remove_index = None;
        for (index, link) in links.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(i18n.t_one(
                        "properties-link-item",
                        "index",
                        (index + 1).to_string(),
                    ));
                    if ui.button(&delete_label).clicked() {
                        remove_index = Some(index);
                    }
                });
                Self::draw_preset_or_custom_field(
                    ui,
                    &format!("link_type_{index}"),
                    &type_label,
                    &mut link.link_type,
                    &LINK_TYPES,
                    &other_label,
                    &custom_hint,
                );
                Self::draw_property_field(
                    ui,
                    &format!("link_label_{index}"),
                    &label_text,
                    &mut link.label,
                );
                Self::draw_property_field(
                    ui,
                    &format!("link_uri_{index}"),
                    &uri_label,
                    &mut link.uri,
                );
            });
        }
        if let Some(index) = remove_index {
            links.remove(index);
        }
        if ui.button(i18n.t("properties-add-link")).clicked() {
            links.push(Link {
                link_type: "internet".to_owned(),
                label: String::new(),
                uri: String::new(),
            });
        }
    }

    fn draw_preset_or_custom_field(
        ui: &mut egui::Ui,
        id: &str,
        label: &str,
        value: &mut String,
        presets: &[&str],
        other_label: &str,
        custom_hint: &str,
    ) {
        let matched_preset = presets
            .iter()
            .copied()
            .find(|preset| preset.eq_ignore_ascii_case(value.trim()));
        let custom_flag_id = ui.scope_id().with(("preset_custom_mode", id));
        let stored_custom = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(custom_flag_id))
            .unwrap_or(false);
        let mut is_custom = stored_custom || matched_preset.is_none();

        let selected_text = if is_custom {
            other_label.to_owned()
        } else {
            matched_preset.unwrap_or(other_label).to_owned()
        };

        let label_width = 112.0;
        let input_width = (ui.available_width() - label_width - 12.0).max(96.0);
        ui.push_id(("property_preset", id), |ui| {
            ui.horizontal(|ui| {
                ui.add_sized([label_width, 20.0], egui::Label::new(label).truncate())
                    .on_hover_text(label);
                egui::ComboBox::from_id_salt(("property_preset_combo", id))
                    .selected_text(&selected_text)
                    .width(input_width)
                    .show_ui(ui, |ui| {
                        for &preset in presets {
                            let selected = !is_custom
                                && matched_preset
                                    .is_some_and(|m| m.eq_ignore_ascii_case(preset));
                            if ui.selectable_label(selected, preset).clicked() {
                                *value = preset.to_owned();
                                is_custom = false;
                                ui.ctx()
                                    .data_mut(|data| data.insert_temp(custom_flag_id, false));
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(is_custom, other_label).clicked() {
                            if matched_preset.is_some() {
                                value.clear();
                            }
                            is_custom = true;
                            ui.ctx()
                                .data_mut(|data| data.insert_temp(custom_flag_id, true));
                        }
                    });
            });

            if is_custom {
                ui.horizontal(|ui| {
                    ui.add_space(label_width + ui.spacing().item_spacing.x);
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text(custom_hint)
                            .desired_width(input_width),
                    );
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_properties_panel_does_not_grow_width() {
        let ctx = egui::Context::default();
        let mut notes = "Long performance note for testing width stability across frames".to_owned();
        let mut bpm = "120".to_owned();
        let mut album = "Example Album Title That Should Never Push Panel Width".to_owned();
        let mut link_type = "youtube".to_owned();
        let mut widths = Vec::new();

        for _ in 0..20 {
            let mut panel_width = 0.0;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 780.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let resp = egui::Panel::right("song_properties")
                        .resizable(true)
                        .default_size(360.0)
                        .min_size(300.0)
                        .max_size(520.0)
                        .show(ui, |ui| {
                            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                                let content_max_width = (ui.available_width() - 14.0).max(240.0);
                                egui::ScrollArea::vertical()
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_max_width(content_max_width);
                                        let notes_w = (ui.available_width() - 4.0).max(160.0);
                                        ui.add(
                                            egui::TextEdit::multiline(&mut notes)
                                                .desired_width(notes_w)
                                                .desired_rows(3),
                                        );
                                        ProjectorCraftApp::draw_property_field(
                                            ui, "bpm", "BPM", &mut bpm,
                                        );
                                        ProjectorCraftApp::draw_property_field(
                                            ui, "album", "Album", &mut album,
                                        );
                                        ProjectorCraftApp::draw_preset_or_custom_field(
                                            ui,
                                            "link_0",
                                            "Type",
                                            &mut link_type,
                                            &LINK_TYPES,
                                            "Other…",
                                            "Custom…",
                                        );
                                    });
                            });
                        });
                    panel_width = resp.response.rect.width();
                    egui::CentralPanel::default().show(ui, |_ui| {});
                },
            );
            output.textures_delta.clear();
            widths.push(panel_width);
        }

        let settled = widths[2];
        assert!(
            settled <= 370.0,
            "song_properties panel must stay near default_size 360px, got {widths:?}"
        );
        for w in &widths[2..] {
            assert!(
                (w - settled).abs() < 0.5,
                "song_properties panel must not grow frame by frame: {widths:?}"
            );
        }
    }
}
