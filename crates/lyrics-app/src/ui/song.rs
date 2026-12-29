use eframe::egui;
use lyrics_core::data::metadata::CREDIT_ROLES;
use lyrics_core::data::music::MUSICAL_KEYS;
use lyrics_core::data::sections::SECTION_TYPES;
use lyrics_core::model::Credit;

use crate::app::{ProjectorCraftApp, SongViewMode};
use crate::theme::RibbonMode;

use super::chords::{apply_quick_insert, draw_quick_insert_row, remember_cursor_on_blur};
use super::icons::icon_image;
use super::language::draw_language_combo;

impl ProjectorCraftApp {
    pub(crate) fn draw_work_area(&mut self, ui: &mut egui::Ui) {
        match self.active_mode {
            RibbonMode::Songs => self.draw_song_management(ui),
            RibbonMode::Modules => self.draw_modules_editor(ui),
            RibbonMode::Session => self.draw_session_management(ui),
            RibbonMode::Live => self.draw_live_mode(ui),
        }
    }

    pub(crate) fn draw_song_management(&mut self, ui: &mut egui::Ui) {
        if self.song_view_mode == SongViewMode::SongView {
            self.draw_song_view(ui);
            return;
        }

        let title_label = self.i18n.t("song-title");
        let subtitle_label = self.i18n.t("song-subtitle");
        let key_label = self.i18n.t("song-key");
        let credits_label = self.i18n.t("song-credits");
        let artist_label = self.i18n.t("song-artist");
        let active_lang = self.ensure_active_song_language();

        egui::Grid::new("song_metadata")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(&title_label);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.draw_song_language_switcher(ui, true);
                        let title_response = ui.add(
                            egui::TextEdit::singleline(&mut self.song_title)
                                .desired_width(ui.available_width().max(120.0)),
                        );
                        if title_response.changed() {
                            self.is_dirty = true;
                        }
                    });
                });
                ui.end_row();
                ui.label(&subtitle_label);
                let subtitle_response = ui.add(
                    egui::TextEdit::singleline(
                        &mut self.song.languages.entry(active_lang).or_default().subtitle,
                    )
                    .desired_width(ui.available_width()),
                );
                if subtitle_response.changed() {
                    self.is_dirty = true;
                }
                ui.end_row();
                ui.label(&key_label);
                egui::ComboBox::from_id_salt("song_key")
                    .selected_text(&self.song_key)
                    .show_ui(ui, |ui| {
                        for key in MUSICAL_KEYS {
                            if ui.selectable_label(self.song_key == key, key).clicked() {
                                self.song_key = key.to_owned();
                                self.is_dirty = true;
                            }
                        }
                    });
                ui.end_row();
            });

        ui.add_space(12.0);
        let credits_response = egui::CollapsingHeader::new(&credits_label)
            .default_open(false)
            .show(ui, |ui| {
                self.draw_credits(ui);
            });
        if credits_response.openness <= 0.0 {
            egui::Grid::new("collapsed_artist")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(&artist_label);
                    let artist_response = ui.add(
                        egui::TextEdit::singleline(&mut self.artist)
                            .desired_width(ui.available_width()),
                    );
                    if artist_response.changed() {
                        self.is_dirty = true;
                    }
                    ui.end_row();
                });
        }

        ui.add_space(16.0);
        match self.song_view_mode {
            SongViewMode::SongView => self.draw_song_view(ui),
            SongViewMode::ChordProEditor => self.draw_classic_editor(ui),
            SongViewMode::ArrangementEditor => self.draw_arrangement_editor(ui),
        }
    }

    pub(crate) fn draw_classic_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let editor_title = self.i18n.t("song-editor-title");
        let auto_detect_label = self.i18n.t("song-auto-detect-sections");
        let select_text_first = self.i18n.t("song-select-text-first");
        let create_section_label = self.i18n.t("song-create-section");
        let custom_label_text = self.i18n.t("song-custom-label");
        let create_custom_label = self.i18n.t("song-create-custom");

        let cursor_id = egui::Id::unique("classic_chord_cursor");
        let saved_selection = ui
            .ctx()
            .data(|data| data.get_temp::<egui::text::CCursorRange>(cursor_id))
            .map(|range| {
                let sorted = range.as_sorted_char_range();
                sorted.start.0..sorted.end.0
            })
            .filter(|range| !range.is_empty());

        egui::Frame::new()
            .fill(theme.worksheet_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .inner_margin(18.0)
            .show(ui, |ui| {
                ui.label(egui::RichText::new(&editor_title).strong().size(16.0));
                ui.horizontal(|ui| {
                    let auto_detect = egui::Button::image_and_text(
                        icon_image("wand-sparkles", 18.0, self.theme.text_primary),
                        &auto_detect_label,
                    );
                    if ui.add(auto_detect).clicked() {
                        self.auto_detect_sections();
                    }

                    let create_section_btn = ui.add(egui::Button::image_and_text(
                        icon_image("layout-grid-plus", 18.0, self.theme.text_primary),
                        format!("{create_section_label} ▾"),
                    ));
                    if saved_selection.is_none() {
                        create_section_btn
                            .clone()
                            .on_hover_text(&select_text_first);
                    }
                    let mut created_action: Option<(std::ops::Range<usize>, String, String)> = None;
                    egui::Popup::menu(&create_section_btn)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            if let Some(range) = saved_selection.clone() {
                                for section_type in SECTION_TYPES {
                                    if ui.button(*section_type).clicked() {
                                        created_action = Some((
                                            range.clone(),
                                            (*section_type).to_owned(),
                                            String::new(),
                                        ));
                                        ui.close();
                                    }
                                }

                                ui.separator();
                                ui.label(&custom_label_text);
                                let custom_input =
                                    ui.text_edit_singleline(&mut self.create_section_label);
                                let enter_pressed = custom_input.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                if ui.button(&create_custom_label).clicked() || enter_pressed {
                                    created_action = Some((
                                        range,
                                        "custom".to_owned(),
                                        self.create_section_label.clone(),
                                    ));
                                    ui.close();
                                }
                            } else {
                                ui.label(
                                    egui::RichText::new(&select_text_first)
                                        .color(theme.text_muted),
                                );
                            }
                        });
                    if let Some((range, section_type, custom_label)) = created_action {
                        self.create_section_from_selection(range, &section_type, &custom_label);
                        self.create_section_label.clear();
                        ui.ctx()
                            .data_mut(|data| data.remove::<egui::text::CCursorRange>(cursor_id));
                    }
                });
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 32.0)
                    .show(ui, |ui| {
                        let quick_insert = draw_quick_insert_row(
                            ui,
                            &self.editor_text,
                            &self.song_key,
                            egui::Id::unique("classic_chord_quick_insert"),
                        );
                        let output = egui::TextEdit::multiline(&mut self.editor_text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .desired_rows(12)
                            .show(ui);
                        let mut output = output;
                        remember_cursor_on_blur(ui, &output, cursor_id);
                        if let Some(chord) = quick_insert {
                            apply_quick_insert(
                                ui,
                                &mut self.editor_text,
                                &mut output,
                                &chord,
                                cursor_id,
                            );
                        }
                        if output.response.changed() {
                            self.is_dirty = true;
                        }

                        let context_selection = output
                            .cursor_range
                            .map(|range| {
                                let sorted = range.as_sorted_char_range();
                                sorted.start.0..sorted.end.0
                            })
                            .filter(|range| !range.is_empty())
                            .or(saved_selection);
                        let mut context_action: Option<(std::ops::Range<usize>, String, String)> =
                            None;
                        output.response.context_menu(|ui| {
                            let Some(range) = context_selection.clone() else {
                                ui.label(&select_text_first);
                                return;
                            };

                            ui.menu_button(&create_section_label, |ui| {
                                for section_type in SECTION_TYPES {
                                    if ui.button(*section_type).clicked() {
                                        context_action = Some((
                                            range.clone(),
                                            (*section_type).to_owned(),
                                            String::new(),
                                        ));
                                        ui.close();
                                    }
                                }

                                ui.separator();
                                ui.label(&custom_label_text);
                                ui.text_edit_singleline(&mut self.create_section_label);
                                if ui.button(&create_custom_label).clicked() {
                                    context_action = Some((
                                        range,
                                        "custom".to_owned(),
                                        self.create_section_label.clone(),
                                    ));
                                    ui.close();
                                }
                            });
                        });
                        if let Some((range, section_type, custom_label)) = context_action {
                            self.create_section_from_selection(
                                range,
                                &section_type,
                                &custom_label,
                            );
                            self.create_section_label.clear();
                            ui.ctx().data_mut(|data| {
                                data.remove::<egui::text::CCursorRange>(cursor_id)
                            });
                        }
                    });
            });
    }

    pub(crate) fn draw_credits(&mut self, ui: &mut egui::Ui) {
        let artist_label = self.i18n.t("song-artist");
        let role_label = self.i18n.t("song-credit-role");
        let name_label = self.i18n.t("song-credit-name");
        let delete_credit_tooltip = self.i18n.t("song-credit-delete-tooltip");
        let language_tooltip = self.i18n.t("song-credit-language-tooltip");
        let add_credit_label = self.i18n.t("song-credit-add");

        egui::Grid::new("artist_credit")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(&artist_label);
                let artist_response = ui.add(
                    egui::TextEdit::singleline(&mut self.artist)
                        .desired_width(ui.available_width()),
                );
                if artist_response.changed() {
                    self.is_dirty = true;
                }
                ui.end_row();
            });

        let active_lang = self.ensure_active_song_language();
        let favorite_languages = self.settings.favorite_languages.clone();
        let language_search_hint = self.i18n.t("song-language-search-hint");
        let mut remove_index = None;
        for index in 0..self.song.metadata.credits.len() {
            if self.song.metadata.credits[index].role == "artist" {
                continue;
            }
            if let Some(credit_lang) = self.song.metadata.credits[index].language.as_deref() {
                if !credit_lang.is_empty() && !credit_lang.eq_ignore_ascii_case(&active_lang) {
                    continue;
                }
            }

            let credit = &mut self.song.metadata.credits[index];
            let mut language = credit.language.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(&role_label);
                egui::ComboBox::from_id_salt(("credit_role", index))
                    .width(170.0)
                    .selected_text(&credit.role)
                    .show_ui(ui, |ui| {
                        for role in CREDIT_ROLES {
                            if ui.selectable_label(credit.role == role, role).clicked() {
                                credit.role = role.to_owned();
                                if matches!(role, "lyricist" | "translator")
                                    && language.is_empty()
                                {
                                    language = active_lang.clone();
                                }
                                self.is_dirty = true;
                            }
                        }
                        if !CREDIT_ROLES.contains(&credit.role.as_str())
                            && ui.selectable_label(true, &credit.role).clicked()
                        {
                            credit.role = credit.role.clone();
                        }
                    });
                ui.label(&name_label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tint = self.theme.text_primary;
                    if ui
                        .add(egui::Button::image(icon_image("user-minus", 18.0, tint)).small())
                        .on_hover_text(&delete_credit_tooltip)
                        .clicked()
                    {
                        remove_index = Some(index);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.add(icon_image("globe", 18.0, tint))
                            .on_hover_text(&language_tooltip);
                        draw_language_combo(
                            ui,
                            ("credit_language", index),
                            &mut language,
                            &favorite_languages,
                            &language_search_hint,
                            true,
                        );
                    });
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut credit.name)
                                .desired_width(ui.available_width().max(160.0)),
                        )
                        .changed()
                    {
                        self.is_dirty = true;
                    }
                });
            });
            let next_language = (!language.is_empty()).then_some(language);
            if credit.language != next_language {
                credit.language = next_language;
                self.is_dirty = true;
            }
        }

        if let Some(index) = remove_index {
            self.song.metadata.credits.remove(index);
        }

        let tint = self.theme.text_primary;
        if ui
            .add(
                egui::Button::image_and_text(
                    icon_image("user-plus", 18.0, tint),
                    &add_credit_label,
                )
                .small(),
            )
            .clicked()
        {
            self.song.metadata.credits.push(Credit {
                role: "composer".to_owned(),
                name: String::new(),
                language: None,
            });
        }
    }
}
