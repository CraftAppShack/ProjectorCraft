use eframe::egui;
use lyrics_core::data::languages::ISO_639_1_LANGUAGES;

use crate::app::ProjectorCraftApp;

use super::icons::icon_image;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SongLanguagePickerPanel {
    None,
    ChangeCurrent,
    AddNew,
}

pub(crate) fn language_display_name(code: &str) -> String {
    let normalized = code.trim().to_ascii_lowercase();
    if let Some((_, name)) = ISO_639_1_LANGUAGES
        .iter()
        .find(|(iso, _)| *iso == normalized)
    {
        format!("{normalized} — {name}")
    } else if normalized.is_empty() {
        "—".to_owned()
    } else {
        normalized
    }
}

pub(crate) fn filtered_languages_with_favorites<'a>(
    favorite_languages: &[String],
    excluded_codes: &[String],
    query: &str,
) -> (Vec<(&'a str, &'a str)>, Vec<(&'a str, &'a str)>) {
    let filter = query.trim().to_ascii_lowercase();
    let matches_entry = |code: &str, name: &str| {
        if excluded_codes
            .iter()
            .any(|excluded| excluded.eq_ignore_ascii_case(code))
        {
            return false;
        }
        filter.is_empty()
            || code.contains(&filter)
            || name.to_ascii_lowercase().contains(&filter)
    };

    let mut favorites = Vec::new();
    for fav in favorite_languages {
        if let Some(&(code, name)) = ISO_639_1_LANGUAGES
            .iter()
            .find(|(iso, _)| iso.eq_ignore_ascii_case(fav))
        {
            if matches_entry(code, name)
                && !favorites.iter().any(|(existing, _)| *existing == code)
            {
                favorites.push((code, name));
            }
        }
    }

    let all = ISO_639_1_LANGUAGES
        .iter()
        .copied()
        .filter(|(code, name)| matches_entry(code, name))
        .collect();

    (favorites, all)
}

fn draw_searchable_language_list(
    ui: &mut egui::Ui,
    id: egui::Id,
    selected_code: Option<&str>,
    excluded_codes: &[String],
    favorite_languages: &[String],
    search_hint: &str,
    allow_empty: bool,
) -> Option<String> {
    let filter_id = id.with("search_filter");
    let mut query = ui
        .ctx()
        .data_mut(|data| data.get_temp::<String>(filter_id))
        .unwrap_or_default();

    ui.add(
        egui::TextEdit::singleline(&mut query)
            .id(id.with("search_input"))
            .hint_text(search_hint)
            .desired_width(210.0),
    );
    ui.add_space(4.0);

    let (favorites, all) =
        filtered_languages_with_favorites(favorite_languages, excluded_codes, &query);
    let mut picked = None;

    egui::ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .max_height(240.0)
        .show(ui, |ui| {
            ui.set_min_width(210.0);
            if allow_empty && query.trim().is_empty() {
                let is_selected = selected_code.is_some_and(str::is_empty);
                if ui.selectable_label(is_selected, "—").clicked() {
                    picked = Some(String::new());
                }
            }

            if !favorites.is_empty() {
                for (code, name) in &favorites {
                    let is_selected =
                        selected_code.is_some_and(|sel| sel.eq_ignore_ascii_case(code));
                    let label = format!("{code} — {name}");
                    if ui.selectable_label(is_selected, label).clicked() {
                        picked = Some((*code).to_owned());
                    }
                }
                ui.separator();
            }

            for (code, name) in &all {
                let is_selected =
                    selected_code.is_some_and(|sel| sel.eq_ignore_ascii_case(code));
                let label = format!("{code} — {name}");
                if ui.selectable_label(is_selected, label).clicked() {
                    picked = Some((*code).to_owned());
                }
            }
        });

    if picked.is_some() {
        ui.ctx()
            .data_mut(|data| data.remove_temp::<String>(filter_id));
        ui.close();
    } else {
        ui.ctx().data_mut(|data| data.insert_temp(filter_id, query));
    }

    picked
}

pub(crate) fn draw_language_combo(
    ui: &mut egui::Ui,
    id_salt: impl egui::AsIdSalt,
    selected: &mut String,
    favorite_languages: &[String],
    search_hint: &str,
    allow_empty: bool,
) -> bool {
    let id = ui.make_persistent_id(id_salt);
    let button_label = if selected.is_empty() {
        "— ▾".to_owned()
    } else {
        format!("{} ▾", selected)
    };

    let response = ui
        .button(button_label)
        .on_hover_text(language_display_name(selected));
    let mut changed = false;

    let popup = egui::Popup::menu(&response)
        .id(id.with("popup"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            if let Some(new_code) = draw_searchable_language_list(
                ui,
                id,
                Some(selected.as_str()),
                &[],
                favorite_languages,
                search_hint,
                allow_empty,
            ) {
                if *selected != new_code {
                    *selected = new_code;
                    changed = true;
                }
            }
        });

    if popup.is_none() {
        ui.ctx()
            .data_mut(|data| data.remove_temp::<String>(id.with("search_filter")));
    }

    changed
}

pub(crate) fn draw_language_add_picker(
    ui: &mut egui::Ui,
    id_salt: impl egui::AsIdSalt,
    button_label: &str,
    excluded_codes: &[String],
    favorite_languages: &[String],
    search_hint: &str,
) -> Option<String> {
    let id = ui.make_persistent_id(id_salt);
    let response = ui.button(format!("{button_label} ▾"));
    let mut picked = None;

    let popup = egui::Popup::menu(&response)
        .id(id.with("popup"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            picked = draw_searchable_language_list(
                ui,
                id,
                None,
                excluded_codes,
                favorite_languages,
                search_hint,
                false,
            );
        });

    if popup.is_none() {
        ui.ctx()
            .data_mut(|data| data.remove_temp::<String>(id.with("search_filter")));
    }

    picked
}

impl ProjectorCraftApp {
    pub(crate) fn draw_song_language_switcher(&mut self, ui: &mut egui::Ui, allow_add: bool) {
        let active_code = self.ensure_active_song_language();
        let default_code = self.song.default_language.clone();
        let mut available_codes: Vec<String> = self.song.languages.keys().cloned().collect();
        if !available_codes.contains(&active_code) {
            available_codes.push(active_code.clone());
            available_codes.sort();
        }

        let button_label = format!("{} ▾", active_code.to_ascii_uppercase());
        let tooltip = self.i18n.t("song-language-switcher-tooltip");
        let default_tag = self.i18n.t("song-language-default-tag");
        let set_default_label = self.i18n.t("song-language-set-default");
        let change_language_label = self.i18n.t("song-language-change-current");
        let add_language_label = self.i18n.t("song-language-add");
        let search_hint = self.i18n.t("song-language-search-hint");
        let favorites = self.settings.favorite_languages.clone();
        let tint = self.theme.text_primary;

        let switcher_id = ui.make_persistent_id(("song_language_switcher", allow_add));
        let panel_state_id = switcher_id.with("sub_panel");
        let mut sub_panel = ui
            .ctx()
            .data_mut(|data| data.get_temp::<SongLanguagePickerPanel>(panel_state_id))
            .unwrap_or(SongLanguagePickerPanel::None);

        let mut switch_to = None;
        let mut add_code = None;
        let mut change_to = None;
        let mut set_default = None;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(icon_image("globe", 18.0, tint))
                .on_hover_text(&tooltip);
            let response = ui
                .button(&button_label)
                .on_hover_text(language_display_name(&active_code));
            let popup = egui::Popup::menu(&response)
                .id(switcher_id.with("popup"))
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(235.0);
                    for code in &available_codes {
                        let is_active = *code == active_code;
                        let base_name = language_display_name(code);
                        let layer_title = self
                            .song
                            .languages
                            .get(code)
                            .map(|layer| layer.title.trim())
                            .filter(|title| !title.is_empty());
                        let mut entry = if *code == default_code {
                            format!("{base_name} ({default_tag})")
                        } else {
                            base_name
                        };
                        if let Some(title) = layer_title {
                            entry.push_str(&format!(" · {title}"));
                        }
                        if ui.selectable_label(is_active, entry).clicked() {
                            switch_to = Some(code.clone());
                            sub_panel = SongLanguagePickerPanel::None;
                            ui.close();
                        }
                    }

                    if allow_add {
                        if active_code != default_code {
                            ui.separator();
                            if ui.button(&set_default_label).clicked() {
                                set_default = Some(active_code.clone());
                                sub_panel = SongLanguagePickerPanel::None;
                                ui.close();
                            }
                        }

                        ui.separator();
                        let change_open = sub_panel == SongLanguagePickerPanel::ChangeCurrent;
                        let change_text = format!(
                            "{} {}",
                            if change_open { "▾" } else { "▸" },
                            change_language_label
                        );
                        if ui.selectable_label(change_open, change_text).clicked() {
                            sub_panel = if change_open {
                                SongLanguagePickerPanel::None
                            } else {
                                SongLanguagePickerPanel::ChangeCurrent
                            };
                        }
                        if sub_panel == SongLanguagePickerPanel::ChangeCurrent {
                            ui.add_space(4.0);
                            if let Some(code) = draw_searchable_language_list(
                                ui,
                                switcher_id.with("change_list"),
                                None,
                                &available_codes,
                                &favorites,
                                &search_hint,
                                false,
                            ) {
                                change_to = Some(code);
                                sub_panel = SongLanguagePickerPanel::None;
                            }
                            ui.add_space(4.0);
                        }

                        let add_open = sub_panel == SongLanguagePickerPanel::AddNew;
                        let add_text = format!(
                            "{} {}",
                            if add_open { "▾" } else { "▸" },
                            add_language_label
                        );
                        if ui.selectable_label(add_open, add_text).clicked() {
                            sub_panel = if add_open {
                                SongLanguagePickerPanel::None
                            } else {
                                SongLanguagePickerPanel::AddNew
                            };
                        }
                        if sub_panel == SongLanguagePickerPanel::AddNew {
                            ui.add_space(4.0);
                            if let Some(code) = draw_searchable_language_list(
                                ui,
                                switcher_id.with("add_list"),
                                None,
                                &available_codes,
                                &favorites,
                                &search_hint,
                                false,
                            ) {
                                add_code = Some(code);
                                sub_panel = SongLanguagePickerPanel::None;
                            }
                        }
                    }
                });

            if popup.is_none() {
                sub_panel = SongLanguagePickerPanel::None;
                ui.ctx().data_mut(|data| {
                    data.remove_temp::<String>(switcher_id.with("change_list").with("search_filter"));
                    data.remove_temp::<String>(switcher_id.with("add_list").with("search_filter"));
                });
            }
            ui.ctx()
                .data_mut(|data| data.insert_temp(panel_state_id, sub_panel));
        });

        if let Some(code) = switch_to {
            self.switch_song_language(&code);
        } else if let Some(code) = change_to {
            self.change_active_song_language_code(&code);
        } else if let Some(code) = add_code {
            self.add_song_language(&code);
        } else if let Some(code) = set_default {
            self.set_default_song_language(&code);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_appear_at_top_in_addition_to_full_list_and_respect_filter() {
        let favorites = vec!["de".to_owned(), "en".to_owned(), "fr".to_owned()];
        let excluded = vec!["fr".to_owned()];

        let (favs, all) = filtered_languages_with_favorites(&favorites, &excluded, "");
        assert_eq!(favs, [("de", "German"), ("en", "English")]);
        assert!(all.contains(&("de", "German")));
        assert!(all.contains(&("en", "English")));
        assert!(!all.contains(&("fr", "French")));

        let (favs_en, all_en) = filtered_languages_with_favorites(&favorites, &excluded, "eng");
        assert_eq!(favs_en, [("en", "English")]);
        assert!(all_en.contains(&("en", "English")));
        assert!(!all_en.contains(&("de", "German")));
    }

    #[test]
    fn clicking_filter_input_inside_language_combo_keeps_popup_open() {
        let ctx = egui::Context::default();
        let mut selected = "de".to_owned();
        let favorites = vec!["en".to_owned(), "de".to_owned()];
        let mut button_pos = egui::Pos2::ZERO;
        let mut input_pos = egui::Pos2::ZERO;
        let mut popup_open_after_input_click = false;

        // Frame 1: locate combo button.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let before = ui.next_widget_position();
            draw_language_combo(ui, "test_lang", &mut selected, &favorites, "Filter...", false);
            button_pos = before + egui::vec2(10.0, 10.0);
        });
        out.textures_delta.clear();

        // Frame 2: click combo button to open popup.
        let click_button = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(button_pos),
                egui::Event::PointerButton {
                    pos: button_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: button_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(click_button, |ui| {
            draw_language_combo(ui, "test_lang", &mut selected, &favorites, "Filter...", false);
        });
        out.textures_delta.clear();

        // Frame 3: popup is open; locate the filter TextEdit inside it.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            draw_language_combo(ui, "test_lang", &mut selected, &favorites, "Filter...", false);
            let input_id = ui.make_persistent_id("test_lang").with("search_input");
            if let Some(rect) = ui.ctx().read_response(input_id).map(|r| r.rect) {
                input_pos = rect.center();
            }
        });
        out.textures_delta.clear();
        assert_ne!(input_pos, egui::Pos2::ZERO, "popup filter input should be rendered");

        // Frame 4: click inside the filter TextEdit to focus it.
        let click_input = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(input_pos),
                egui::Event::PointerButton {
                    pos: input_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: input_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(click_input, |ui| {
            draw_language_combo(ui, "test_lang", &mut selected, &favorites, "Filter...", false);
        });
        out.textures_delta.clear();

        // Frame 5: type "eng" into the focused filter TextEdit.
        let type_text = egui::RawInput {
            events: vec![egui::Event::Text("eng".to_owned())],
            ..Default::default()
        };
        let mut out = ctx.run_ui(type_text, |ui| {
            draw_language_combo(ui, "test_lang", &mut selected, &favorites, "Filter...", false);
        });
        out.textures_delta.clear();

        // Frame 6: verify popup stayed open and captured typed text.
        let mut typed_filter = String::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            draw_language_combo(ui, "test_lang", &mut selected, &favorites, "Filter...", false);
            let id = ui.make_persistent_id("test_lang");
            popup_open_after_input_click = egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
            typed_filter = ui
                .ctx()
                .data(|data| data.get_temp::<String>(id.with("search_filter")))
                .unwrap_or_default();
        });
        out.textures_delta.clear();

        assert!(
            popup_open_after_input_click,
            "clicking inside the filter input must not close the language dropdown"
        );
        assert_eq!(typed_filter, "eng");
    }
}
