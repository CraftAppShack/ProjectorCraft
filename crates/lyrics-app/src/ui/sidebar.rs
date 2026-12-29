use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui;
use lyrics_core::library::{
    LibrarySongEntry, SongSummary, available_library_languages, library_entries,
    normalized_sort_key,
};
use lyrics_core::plugin::PluginKind;

use crate::app::{ProjectorCraftApp, SidebarDragPayload};
use crate::i18n::I18n;
use crate::theme::RibbonMode;

use super::icons::icon_image;
use super::language::language_display_name;

const SIDEBAR_SONG_ROW_MIN_HEIGHT: f32 = 28.0;
const SIDEBAR_SONG_ROW_SPACING: f32 = 4.0;

#[derive(Clone, Debug)]
pub(crate) enum SidebarSongRow {
    Header(char),
    Song {
        entry: LibrarySongEntry,
        display_title: String,
    },
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SidebarLibraryCache {
    languages_revision: u64,
    available_languages: Vec<String>,
    rows_revision: u64,
    search_text: String,
    category_filter: Option<String>,
    language_filter: Vec<String>,
    rows: Vec<SidebarSongRow>,
    available_initials: Vec<char>,
    initial_row_index: HashMap<char, usize>,
    pending_jump_initial: Option<char>,
}

impl SidebarLibraryCache {
    pub(crate) fn ensure_languages(&mut self, revision: u64, summaries: &[SongSummary]) {
        if self.languages_revision == revision {
            return;
        }
        self.available_languages = available_library_languages(summaries);
        self.languages_revision = revision;
    }

    pub(crate) fn ensure_rows(
        &mut self,
        revision: u64,
        summaries: &[SongSummary],
        category_filter: &Option<String>,
        language_filter: &[String],
        search_text: &str,
    ) {
        if self.rows_revision == revision
            && self.category_filter == *category_filter
            && self.language_filter == language_filter
            && self.search_text == search_text
        {
            return;
        }

        let selected_categories: Vec<String> = category_filter.iter().cloned().collect();
        let filtered = library_entries(
            summaries,
            &selected_categories,
            language_filter,
            search_text,
        );

        self.rows.clear();
        self.available_initials.clear();
        self.initial_row_index.clear();
        self.rows.reserve(filtered.len() + 32);

        let mut last_initial = None;
        for entry in filtered {
            let initial = normalized_sort_key(&entry.title)
                .chars()
                .next()
                .map(|character| character.to_ascii_uppercase());
            if initial != last_initial {
                if let Some(initial) = initial {
                    self.initial_row_index.insert(initial, self.rows.len());
                    self.available_initials.push(initial);
                    self.rows.push(SidebarSongRow::Header(initial));
                    last_initial = Some(initial);
                }
            }
            let display_title = if entry.is_multilingual && !entry.language.is_empty() {
                format!("{} [{}]", entry.title, entry.language.to_ascii_uppercase())
            } else {
                entry.title.clone()
            };
            self.rows.push(SidebarSongRow::Song {
                entry,
                display_title,
            });
        }

        self.rows_revision = revision;
        self.category_filter = category_filter.clone();
        self.language_filter = language_filter.to_vec();
        self.search_text = search_text.to_owned();
    }

    pub(crate) fn available_languages(&self) -> &[String] {
        &self.available_languages
    }

    pub(crate) fn rows(&self) -> &[SidebarSongRow] {
        &self.rows
    }

    pub(crate) fn available_initials(&self) -> &[char] {
        &self.available_initials
    }

    pub(crate) fn row_index_for_initial(&self, initial: char) -> Option<usize> {
        self.initial_row_index.get(&initial).copied()
    }
}

impl ProjectorCraftApp {
    pub(crate) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        let split_enabled = matches!(self.active_mode, RibbonMode::Session | RibbonMode::Live);
        if !split_enabled {
            self.draw_songs_sidebar_section(ui, ui.available_height(), false);
            return;
        }

        let total_height = ui.available_height().max(240.0);
        let splitter_height = 10.0;
        let usable_height = (total_height - splitter_height).max(160.0);
        let top_height = (usable_height * self.sidebar_split_ratio)
            .clamp(110.0, (usable_height - 90.0).max(110.0));
        let bottom_height = (usable_height - top_height).max(90.0);

        ui.allocate_ui(egui::vec2(ui.available_width(), top_height), |ui| {
            ui.set_min_height(top_height);
            ui.set_max_height(top_height);
            self.draw_songs_sidebar_section(ui, top_height, true);
        });

        // Draggable horizontal splitter between Songs (top) and Modules (bottom)
        let (splitter_rect, splitter_resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), splitter_height),
            egui::Sense::drag(),
        );
        if splitter_resp.hovered() || splitter_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if splitter_resp.dragged() {
            let delta_y = splitter_resp.drag_delta().y;
            self.sidebar_split_ratio =
                (self.sidebar_split_ratio + delta_y / usable_height).clamp(0.25, 0.80);
        }
        let line_color = if splitter_resp.hovered() || splitter_resp.dragged() {
            self.theme.accent
        } else {
            self.theme.border
        };
        ui.painter().hline(
            splitter_rect.x_range(),
            splitter_rect.center().y,
            egui::Stroke::new(2.0, line_color),
        );
        // Subtle center grip pill
        let grip = egui::Rect::from_center_size(splitter_rect.center(), egui::vec2(36.0, 4.0));
        ui.painter().rect_filled(grip, 2.0, line_color);

        ui.allocate_ui(egui::vec2(ui.available_width(), bottom_height), |ui| {
            ui.set_min_height(bottom_height);
            ui.set_max_height(bottom_height);
            self.draw_modules_sidebar_section(ui);
        });
    }

    fn draw_songs_sidebar_section(
        &mut self,
        ui: &mut egui::Ui,
        _section_height: f32,
        enable_drag: bool,
    ) {
        let theme = self.theme.clone();
        ui.heading(self.i18n.t("sidebar-title"));
        ui.add_space(4.0);

        let all_songs_label = self.i18n.t("sidebar-view-all-songs");
        let categories_view_label = self.i18n.t("sidebar-view-categories");
        let tags_key_label = self.i18n.t("sidebar-view-tags-key");
        egui::ComboBox::from_id_salt("library_view")
            .selected_text(&all_songs_label)
            .show_ui(ui, |ui| {
                let _ = ui.selectable_label(true, &all_songs_label);
                let _ = ui.selectable_label(false, &categories_view_label);
                let _ = ui.selectable_label(false, &tags_key_label);
            });

        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.search_text)
                .hint_text(self.i18n.t("sidebar-search-hint"))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);

        let available_categories = self.category_catalog.categories.clone();
        let selected_category = self.category_filter.clone();
        let (category_to_select, open_editor) = Self::draw_category_filter_row(
            ui,
            &self.i18n,
            &available_categories,
            selected_category.as_deref(),
            theme.text_primary,
        );
        if let Some(category) = category_to_select {
            self.category_filter = category;
        }
        if open_editor {
            self.open_category_manager();
        }

        ui.add_space(6.0);
        self.sidebar_cache
            .ensure_languages(self.library_revision, &self.library_summaries);
        Self::draw_language_filter_row(
            ui,
            &self.i18n,
            self.sidebar_cache.available_languages(),
            &mut self.language_filter,
            theme.text_primary,
        );

        ui.add_space(8.0);
        if self.library_summaries.is_empty() {
            ui.label(self.i18n.t("sidebar-empty-library"));
            if ui.button(self.i18n.t("sidebar-open-library-folder")).clicked() {
                self.open_library_folder();
            }
            return;
        }

        self.sidebar_cache.ensure_rows(
            self.library_revision,
            &self.library_summaries,
            &self.category_filter,
            &self.language_filter,
            &self.search_text,
        );
        if self.sidebar_cache.rows().is_empty() {
            ui.label(self.i18n.t("sidebar-no-matches"));
            return;
        }

        let row_height = (ui.text_style_height(&egui::TextStyle::Body) + 12.0)
            .max(SIDEBAR_SONG_ROW_MIN_HEIGHT);
        let row_stride = row_height + SIDEBAR_SONG_ROW_SPACING;
        let total_rows = self.sidebar_cache.rows().len();

        let mut scroll_area = egui::ScrollArea::vertical()
            .id_salt("sidebar_songs_scroll")
            .auto_shrink([false, false]);
        if let Some(target_initial) = self.sidebar_cache.pending_jump_initial.take() {
            if let Some(target_row) = self.sidebar_cache.row_index_for_initial(target_initial) {
                scroll_area = scroll_area.vertical_scroll_offset(target_row as f32 * row_stride);
            }
        }

        let mut jumped_initial: Option<char> = None;
        let mut clicked_song: Option<(PathBuf, String)> = None;
        let mut double_clicked_song: Option<(PathBuf, String, String)> = None;

        let selected_song = self.selected_song.as_ref();
        let active_song_language = self.active_song_language.as_str();
        let rows = self.sidebar_cache.rows();
        let available_initials = self.sidebar_cache.available_initials();

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = SIDEBAR_SONG_ROW_SPACING;
            scroll_area.show_rows(ui, row_height, total_rows, |ui, row_range| {
                for row in &rows[row_range] {
                    match row {
                        SidebarSongRow::Header(initial) => {
                            let initial = *initial;
                            let row_width = ui.available_width();
                            ui.allocate_ui_with_layout(
                                egui::vec2(row_width, row_height),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_size(egui::vec2(row_width, row_height));
                                    ui.set_max_size(egui::vec2(row_width, row_height));
                                    let menu_resp = ui.menu_button(initial.to_string(), |ui| {
                                        egui::Grid::new(("library_initial_jump_grid", initial))
                                            .num_columns(5)
                                            .min_col_width(28.0)
                                            .spacing([6.0, 6.0])
                                            .show(ui, |ui| {
                                                for (index, &available_initial) in
                                                    available_initials.iter().enumerate()
                                                {
                                                    let is_current = available_initial == initial;
                                                    let mut button = egui::Button::new(
                                                        available_initial.to_string(),
                                                    )
                                                    .min_size(egui::vec2(28.0, 28.0));
                                                    if is_current {
                                                        button = button.fill(theme.selection_fill);
                                                    }
                                                    if ui.add_enabled(!is_current, button).clicked()
                                                    {
                                                        jumped_initial = Some(available_initial);
                                                        ui.close();
                                                    }
                                                    if (index + 1) % 5 == 0 {
                                                        ui.end_row();
                                                    }
                                                }
                                            });
                                    });
                                    let line_left = menu_resp.response.rect.right() + 6.0;
                                    let line_right = ui.max_rect().right();
                                    if line_right > line_left {
                                        ui.painter().hline(
                                            line_left..=line_right,
                                            menu_resp.response.rect.center().y,
                                            egui::Stroke::new(1.0, theme.border),
                                        );
                                    }
                                },
                            );
                        }
                        SidebarSongRow::Song {
                            entry,
                            display_title,
                        } => {
                            let selected = selected_song == Some(&entry.file_path)
                                && (entry.language.is_empty()
                                    || active_song_language.eq_ignore_ascii_case(&entry.language));
                            let sense = if enable_drag {
                                egui::Sense::click_and_drag()
                            } else {
                                egui::Sense::click()
                            };
                            let (row_rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), row_height),
                                sense,
                            );
                            let row_fill = if selected {
                                theme.selection_fill
                            } else if response.hovered() {
                                theme.hover_fill
                            } else {
                                theme.panel_fill
                            };
                            let row_border = if selected || response.hovered() {
                                theme.accent
                            } else {
                                theme.border
                            };
                            ui.painter().rect_filled(row_rect, 4.0, row_fill);
                            ui.painter().rect_stroke(
                                row_rect,
                                4.0,
                                egui::Stroke::new(1.0, row_border),
                                egui::StrokeKind::Inside,
                            );
                            let mut child = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(row_rect.shrink2(egui::vec2(8.0, 0.0)))
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            child.horizontal_centered(|ui| {
                                let mut text =
                                    egui::RichText::new(display_title).color(theme.text_primary);
                                if selected {
                                    text = text.strong();
                                }
                                ui.add(egui::Label::new(text).truncate().selectable(false));
                            });
                            if response.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if enable_drag && response.drag_started() {
                                egui::DragAndDrop::set_payload(
                                    ui.ctx(),
                                    SidebarDragPayload::Song {
                                        path: entry.file_path.clone(),
                                        title: entry.title.clone(),
                                        language: entry.language.clone(),
                                    },
                                );
                            }
                            if response.double_clicked() && enable_drag {
                                double_clicked_song = Some((
                                    entry.file_path.clone(),
                                    entry.title.clone(),
                                    entry.language.clone(),
                                ));
                            } else if response.clicked() && !enable_drag {
                                clicked_song = Some((entry.file_path.clone(), entry.language.clone()));
                            }
                        }
                    }
                }
            });
        });

        if let Some(initial) = jumped_initial {
            self.sidebar_cache.pending_jump_initial = Some(initial);
            ui.ctx().request_repaint();
        }
        if let Some((path, title, language)) = double_clicked_song {
            self.add_song_to_playlist(path, title, language);
        } else if let Some((path, language)) = clicked_song {
            self.load_library_song_in_language(path, language);
        }
    }

    fn draw_modules_sidebar_section(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(i18n.t("mode-modules")).strong().size(15.0));
        });
        ui.add_space(4.0);

        let items: Vec<(String, String, PluginKind)> = self
            .modules
            .iter()
            .map(|m| (m.preset.id.clone(), m.preset.name.clone(), m.preset.kind))
            .collect();

        let mut quick_add_addon: Option<String> = None;
        let mut quick_add_content: Option<String> = None;

        egui::ScrollArea::vertical()
            .id_salt("sidebar_modules_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if items.is_empty() {
                    ui.label(
                        egui::RichText::new(i18n.t("modules-empty"))
                            .small()
                            .color(theme.text_muted),
                    );
                    return;
                }

                for (id, name, kind) in items {
                    let icon = match kind {
                        PluginKind::DisplayAddon => "presentation",
                        _ => "layout-grid",
                    };
                    let width = ui.available_width();
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(width, 30.0),
                        egui::Sense::click_and_drag(),
                    );
                    let fill = if response.hovered() || response.dragged() {
                        theme.hover_fill
                    } else {
                        theme.panel_fill
                    };
                    let border = if response.hovered() || response.dragged() {
                        theme.accent
                    } else {
                        theme.border
                    };
                    ui.painter().rect_filled(rect, 4.0, fill);
                    ui.painter().rect_stroke(
                        rect,
                        4.0,
                        egui::Stroke::new(1.0, border),
                        egui::StrokeKind::Inside,
                    );
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }

                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(egui::vec2(6.0, 2.0)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    child.horizontal_centered(|ui| {
                        ui.label(
                            egui::RichText::new("⋮")
                                .small()
                                .color(theme.text_muted),
                        );
                        ui.add(icon_image(icon, 14.0, theme.accent));
                        ui.add(
                            egui::Label::new(egui::RichText::new(&name).color(theme.text_primary))
                                .truncate()
                                .selectable(false),
                        );
                    });

                    if response.drag_started() {
                        egui::DragAndDrop::set_payload(
                            ui.ctx(),
                            SidebarDragPayload::Module {
                                module_id: id.clone(),
                                name: name.clone(),
                                kind,
                            },
                        );
                    }
                    if response.double_clicked() {
                        if kind == PluginKind::DisplayAddon {
                            quick_add_addon = Some(id);
                        } else if kind == PluginKind::Content {
                            quick_add_content = Some(id);
                        }
                    }
                    ui.add_space(4.0);
                }
            });

        if let Some(id) = quick_add_addon {
            self.add_addon_module_to_overlay_channel(id);
        } else if let Some(id) = quick_add_content {
            self.add_content_module_to_playlist(id);
        }
    }

    fn draw_language_filter_row(
        ui: &mut egui::Ui,
        i18n: &I18n,
        available_languages: &[String],
        selected_languages: &mut Vec<String>,
        icon_tint: egui::Color32,
    ) {
        let button_label = if selected_languages.is_empty() {
            format!("{} ▾", i18n.t("sidebar-all-languages"))
        } else {
            let codes = selected_languages
                .iter()
                .map(|code| code.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{} ▾",
                i18n.t_one("sidebar-languages-selected", "languages", codes)
            )
        };
        let reset_label = i18n.t("sidebar-language-filter-reset");
        let empty_label = i18n.t("sidebar-language-filter-empty");

        ui.horizontal(|ui| {
            ui.add(icon_image("globe", 16.0, icon_tint));
            let width = ui.available_width().max(60.0);
            let response = ui.add_sized(
                egui::vec2(width, 24.0),
                egui::Button::new(button_label).truncate(),
            );
            egui::Popup::menu(&response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(190.0);
                    if available_languages.is_empty() {
                        ui.label(&empty_label);
                        return;
                    }
                    for code in available_languages {
                        let mut checked = selected_languages
                            .iter()
                            .any(|selected| selected.eq_ignore_ascii_case(code));
                        if ui
                            .checkbox(&mut checked, language_display_name(code))
                            .changed()
                        {
                            if checked {
                                if !selected_languages
                                    .iter()
                                    .any(|selected| selected.eq_ignore_ascii_case(code))
                                {
                                    selected_languages.push(code.clone());
                                }
                            } else {
                                selected_languages
                                    .retain(|selected| !selected.eq_ignore_ascii_case(code));
                            }
                        }
                    }
                    if !selected_languages.is_empty() {
                        ui.separator();
                        if ui.button(&reset_label).clicked() {
                            selected_languages.clear();
                        }
                    }
                });
        });
    }

    fn draw_category_filter_row(
        ui: &mut egui::Ui,
        i18n: &I18n,
        available_categories: &[String],
        selected_category: Option<&str>,
        icon_tint: egui::Color32,
    ) -> (Option<Option<String>>, bool) {
        let mut category_to_select = None;
        let mut open_editor = false;
        let all_categories_label = i18n.t("sidebar-all-categories");
        let edit_tooltip = i18n.t("sidebar-edit-categories-tooltip");
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::image(icon_image("square-pen", 18.0, icon_tint)).small())
                    .on_hover_text(&edit_tooltip)
                    .clicked()
                {
                    open_editor = true;
                }
                let combo_width = ui.available_width().max(60.0);
                egui::ComboBox::from_id_salt("category_filter")
                    .width(combo_width)
                    .truncate()
                    .selected_text(selected_category.unwrap_or(&all_categories_label))
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(selected_category.is_none(), &all_categories_label)
                            .clicked()
                        {
                            category_to_select = Some(None);
                        }
                        for category in available_categories {
                            if ui
                                .selectable_label(
                                    selected_category == Some(category.as_str()),
                                    category,
                                )
                                .clicked()
                            {
                                category_to_select = Some(Some(category.clone()));
                            }
                        }
                    });
            });
        });
        (category_to_select, open_editor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::AppLocale;

    #[test]
    fn category_filter_row_does_not_grow_sidebar_width() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let i18n = I18n::new(AppLocale::En);
        let mut widths = Vec::new();
        let categories = vec!["Very Long Category Name That Should Truncate".to_owned()];
        let languages = vec!["de".to_owned(), "en".to_owned(), "fr".to_owned()];
        let mut selected_languages = vec!["de".to_owned(), "en".to_owned()];
        let mut search_text = String::new();

        for _ in 0..20 {
            let mut panel_width = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let response = egui::Panel::left("song_sidebar")
                    .resizable(true)
                    .default_size(245.0)
                    .min_size(180.0)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .stroke(egui::Stroke::new(1.0, egui::Color32::GRAY))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut search_text)
                                        .desired_width(f32::INFINITY),
                                );
                                let _ = ProjectorCraftApp::draw_category_filter_row(
                                    ui,
                                    &i18n,
                                    &categories,
                                    Some(&categories[0]),
                                    egui::Color32::WHITE,
                                );
                                ProjectorCraftApp::draw_language_filter_row(
                                    ui,
                                    &i18n,
                                    &languages,
                                    &mut selected_languages,
                                    egui::Color32::WHITE,
                                );
                            });
                    });
                panel_width = response.response.rect.width();
                egui::CentralPanel::default().show(ui, |_| {});
            });
            output.textures_delta.clear();
            widths.push(panel_width);
        }

        assert!(
            (widths[19] - widths[0]).abs() < 1.0 && (widths[19] - 245.0).abs() < 2.0,
            "sidebar width should stay at default 245px instead of growing: {widths:?}"
        );
    }

    #[test]
    fn sidebar_library_cache_indexes_initials_and_reuses_cached_rows() {
        use lyrics_core::library::SongLanguageTitle;

        let summaries: Vec<SongSummary> = ["Beta Hymn", "Alpha Song", "Gamma Psalm", "Another Tune"]
            .iter()
            .enumerate()
            .map(|(idx, title)| SongSummary {
                id: format!("id-{idx}"),
                title: (*title).to_owned(),
                default_language: "en".to_owned(),
                language_titles: vec![SongLanguageTitle {
                    language: "en".to_owned(),
                    title: (*title).to_owned(),
                }],
                file_path: PathBuf::from(format!("song-{idx}.json")),
                categories: Vec::new(),
                genres: Vec::new(),
                tags: Vec::new(),
            })
            .collect();

        let mut cache = SidebarLibraryCache::default();
        cache.ensure_languages(1, &summaries);
        assert_eq!(cache.available_languages(), &["en".to_owned()]);

        cache.ensure_rows(1, &summaries, &None, &[], "");
        assert_eq!(cache.available_initials(), &['A', 'B', 'G']);
        assert_eq!(cache.row_index_for_initial('A'), Some(0));
        assert_eq!(cache.row_index_for_initial('B'), Some(3));
        assert_eq!(cache.row_index_for_initial('G'), Some(5));
        assert_eq!(cache.rows().len(), 7); // 3 headers + 4 songs

        // Changing search query invalidates rows and updates initial index
        cache.ensure_rows(1, &summaries, &None, &[], "gamma");
        assert_eq!(cache.available_initials(), &['G']);
        assert_eq!(cache.row_index_for_initial('G'), Some(0));
        assert_eq!(cache.rows().len(), 2); // 1 header + 1 song
    }
}
