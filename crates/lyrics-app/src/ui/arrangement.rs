use eframe::egui;
use lyrics_core::chordpro::{copy_chords_by_syllables, count_syllables};
use lyrics_core::data::sections::ARRANGEMENT_SECTION_TYPES;

use crate::app::ProjectorCraftApp;
use crate::arrangement::{
    ArrangementCardResult, ArrangementComponent, ArrangementDragPayload, ArrangementSection,
};
use crate::i18n::I18n;

use super::chords::{apply_quick_insert, draw_quick_insert_row, remember_cursor_on_blur};
use super::icons::icon_image;

impl ProjectorCraftApp {
    pub(crate) fn draw_arrangement_editor(&mut self, ui: &mut egui::Ui) {
        let available_width = ui.available_width();
        let split_width = available_width * 0.5;
        let min_column = (available_width * 0.35).clamp(120.0, split_width);
        let max_column = (available_width - min_column).max(min_column);

        egui::Panel::left("arrangement_editor_song")
            .resizable(true)
            .default_size(split_width)
            .min_size(min_column)
            .max_size(max_column)
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(self.theme.window_fill)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.heading(self.i18n.t("arrangement-title"));
                        ui.separator();
                        self.draw_arrangement_sections(ui);
                    });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::Frame::new()
                .fill(self.theme.window_fill)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    self.draw_arrangement_toolkit(ui);
                });
        });
    }

    pub(crate) fn draw_arrangement_sections(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();
        let mut remove_index = None;
        let mut dropped_payload = None;
        let mut section_rects = Vec::new();
        let mut section_edits = Vec::new();

        let (_, payload) = ui.dnd_drop_zone::<ArrangementDragPayload, ()>(
            egui::Frame::new()
                .fill(theme.window_fill)
                .stroke(egui::Stroke::NONE)
                .inner_margin(0.0),
            |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (index, section) in self.arrangement_sections.iter_mut().enumerate() {
                            let card_response = egui::Frame::new()
                                .fill(theme.panel_fill)
                                .stroke(egui::Stroke::new(1.0, theme.border))
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    let card_result = Self::draw_arrangement_card(
                                        ui,
                                        &i18n,
                                        egui::Id::unique((
                                            "arrangement_section",
                                            section.id.clone(),
                                        )),
                                        ArrangementDragPayload::Section(index),
                                        &mut section.section_type,
                                        &mut section.label,
                                        &mut section.chordpro,
                                        &mut section.locked,
                                        true,
                                        theme.danger,
                                        &self.song_key,
                                        &[],
                                    );
                                    if card_result.remove {
                                        remove_index = Some(index);
                                    }
                                    if card_result.changed && !section.locked {
                                        self.is_dirty = true;
                                        section_edits.push((
                                            section.component_id,
                                            section.section_type.clone(),
                                            section.label.clone(),
                                            section.chordpro.clone(),
                                        ));
                                    }
                                });
                            section_rects.push(card_response.response.rect);
                            ui.add_space(8.0);
                        }
                    });
            },
        );

        if let Some(payload) = payload {
            let target_index = ui
                .ctx()
                .pointer_interact_pos()
                .map_or(section_rects.len(), |position| {
                    Self::insertion_index_for_pointer(&section_rects, position.y)
                });
            dropped_payload = Some((target_index, (*payload).clone()));
        }

        if let Some(index) = remove_index {
            self.arrangement_sections.remove(index);
        }
        if let Some((target_index, payload)) = dropped_payload {
            self.apply_arrangement_drop(target_index, payload);
        }
        for (component_id, section_type, label, chordpro) in section_edits {
            if let Some(component) = component_id.and_then(|component_id| {
                self.arrangement_components
                    .iter_mut()
                    .find(|component| component.id == component_id)
            }) {
                component.section_type = section_type;
                component.label = label;
                component.chordpro = chordpro;
            }
        }
    }

    pub(crate) fn insertion_index_for_pointer(
        section_rects: &[egui::Rect],
        pointer_y: f32,
    ) -> usize {
        section_rects
            .iter()
            .position(|rect| pointer_y < rect.max.y)
            .unwrap_or(section_rects.len())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_arrangement_card(
        ui: &mut egui::Ui,
        i18n: &I18n,
        id: egui::Id,
        payload: ArrangementDragPayload,
        section_type: &mut String,
        label: &mut String,
        chordpro: &mut String,
        locked: &mut bool,
        editing_enabled: bool,
        danger: egui::Color32,
        key: &str,
        magic_sources: &[ArrangementSection],
    ) -> ArrangementCardResult {
        let mut remove = false;
        let mut changed = false;
        let mut magic_source = None;

        ui.horizontal(|ui| {
            ui.dnd_drag_source(id, payload, |ui| {
                ui.label(":::")
                    .on_hover_text(i18n.t("arrangement-drag-tooltip"));
            });

            ui.add_enabled_ui(editing_enabled, |ui| {
                egui::ComboBox::from_id_salt(id)
                    .width(150.0)
                    .selected_text(section_type.as_str())
                    .show_ui(ui, |ui| {
                        for available_type in ARRANGEMENT_SECTION_TYPES {
                            if ui
                                .selectable_label(section_type == available_type, *available_type)
                                .clicked()
                            {
                                *section_type = (*available_type).to_owned();
                                changed = true;
                            }
                        }
                    });
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let lock_icon = if *locked { "lock" } else { "lock-open" };
                let tint = ui.style().visuals.text_color();
                if ui
                    .add(egui::Button::image(icon_image(lock_icon, 18.0, tint)).selected(*locked))
                    .on_hover_text(i18n.t("arrangement-lock-tooltip"))
                    .clicked()
                {
                    *locked = !*locked;
                }

                if !magic_sources.is_empty() {
                    ui.menu_image_button(icon_image("wand-sparkles", 18.0, tint), |ui| {
                        ui.label(i18n.t("arrangement-copy-chords-from"));
                        for (source_index, source) in magic_sources.iter().enumerate() {
                            let label = format!(
                                "{} — {} — {}",
                                source.label, source.section_type, source.id
                            );
                            if ui.button(label).clicked() {
                                magic_source = Some(source_index);
                                ui.close();
                            }
                        }
                    });
                }

                if ui
                    .add(egui::Button::image(icon_image("x", 18.0, danger)).small())
                    .on_hover_text(i18n.t("arrangement-remove-tooltip"))
                    .clicked()
                {
                    remove = true;
                }
            });
        });

        ui.horizontal(|ui| {
            ui.label(i18n.t("arrangement-label"));
            let label_response = ui.add_enabled(
                editing_enabled,
                egui::TextEdit::singleline(label).desired_width(ui.available_width()),
            );
            changed |= label_response.changed();
        });
        ui.horizontal_top(|ui| {
            let editor_width = (ui.available_width() - 32.0).max(120.0);
            ui.vertical(|ui| {
                let cursor_id = egui::Id::unique(("arrangement_chord_quick_insert", id));
                let quick_insert = draw_quick_insert_row(ui, chordpro, key, cursor_id);
                let text_output = ui
                    .add_enabled_ui(editing_enabled, |ui| {
                        egui::TextEdit::multiline(chordpro)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(editor_width)
                            .desired_rows(6)
                            .show(ui)
                    })
                    .inner;
                let mut text_output = text_output;
                remember_cursor_on_blur(ui, &text_output, cursor_id);
                if let Some(chord) = quick_insert {
                    apply_quick_insert(ui, chordpro, &mut text_output, &chord, cursor_id);
                    changed = true;
                }
                changed |= text_output.response.changed();
            });

            let syllables_tooltip = i18n.t("arrangement-syllables-tooltip");
            ui.vertical(|ui| {
                ui.add_space(6.0);
                for line in chordpro.split('\n') {
                    let count = count_syllables(line);
                    ui.label(count.to_string()).on_hover_text(&syllables_tooltip);
                }
            });
        });

        ArrangementCardResult {
            remove,
            changed,
            magic_source,
        }
    }

    pub(crate) fn draw_arrangement_toolkit(&mut self, ui: &mut egui::Ui) {
        let i18n = self.i18n.clone();
        ui.heading(i18n.t("arrangement-toolkit-title"));
        ui.separator();
        let danger = self.theme.danger;
        let mut remove_component_index = None;
        let source_sections = self.arrangement_sections.clone();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::CollapsingHeader::new(i18n.t("arrangement-available-components"))
                    .default_open(true)
                    .show(ui, |ui| {
                        for component in &mut self.arrangement_components {
                            egui::Frame::new()
                                .fill(self.theme.panel_fill)
                                .stroke(egui::Stroke::new(1.0, self.theme.border))
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    let editing_enabled = !component.locked;
                                    let card_result = Self::draw_arrangement_card(
                                        ui,
                                        &i18n,
                                        egui::Id::unique(("arrangement_component", component.id)),
                                        ArrangementDragPayload::Component(component.id),
                                        &mut component.section_type,
                                        &mut component.label,
                                        &mut component.chordpro,
                                        &mut component.locked,
                                        editing_enabled,
                                        danger,
                                        &self.song_key,
                                        &source_sections,
                                    );
                                    if card_result.remove {
                                        remove_component_index = Some(component.id);
                                    }
                                    if card_result.changed {
                                        self.is_dirty = true;
                                    }
                                    if let Some(source_index) = card_result.magic_source {
                                        if let Some(source) = source_sections.get(source_index) {
                                            component.chordpro = copy_chords_by_syllables(
                                                &source.chordpro,
                                                &component.chordpro,
                                            );
                                            self.is_dirty = true;
                                            self.status_message = i18n.t_one(
                                                "status-copied-chords",
                                                "label",
                                                &source.label,
                                            );
                                        }
                                    }
                                });
                            ui.add_space(8.0);
                        }

                        if ui.button(i18n.t("arrangement-add-component")).clicked() {
                            self.add_arrangement_component("verse", "Verse");
                        }
                    });
            });

        if let Some(component_id) = remove_component_index {
            self.request_component_delete(component_id);
        }
        self.sync_components_to_sections();
        self.draw_component_delete_confirmation(ui.ctx());
    }

    fn request_component_delete(&mut self, component_id: usize) {
        let is_used = self
            .arrangement_sections
            .iter()
            .any(|section| section.component_id == Some(component_id));
        if is_used {
            self.pending_component_delete = Some(component_id);
        } else {
            self.delete_component(component_id);
        }
    }

    fn delete_component(&mut self, component_id: usize) {
        ProjectorCraftApp::delete_component_data(
            &mut self.arrangement_components,
            &mut self.arrangement_sections,
            component_id,
        );
        self.pending_component_delete = None;
        self.is_dirty = true;
        self.status_message = self.i18n.t("status-component-deleted");
    }

    fn draw_component_delete_confirmation(&mut self, ctx: &egui::Context) {
        let Some(component_id) = self.pending_component_delete else {
            return;
        };

        let title = self.i18n.t("dialog-delete-component-title");
        let body = self.i18n.t("dialog-delete-component-body");
        let yes_label = self.i18n.t("common-yes");
        let no_label = self.i18n.t("common-no");

        let modal = egui::Modal::new(egui::Id::unique("delete_component_confirmation")).show(
            ctx,
            |ui| {
                ui.heading(&title);
                ui.label(&body);
                ui.horizontal(|ui| {
                    let yes = ui.button(&yes_label).clicked();
                    let no = ui.button(&no_label).clicked();
                    (yes, no)
                })
            },
        );

        if modal.inner.inner.0 {
            self.delete_component(component_id);
        } else if modal.inner.inner.1 || modal.should_close() {
            self.pending_component_delete = None;
            self.status_message = self.i18n.t("status-component-delete-cancelled");
        }
    }

    pub(crate) fn add_arrangement_component(&mut self, section_type: &str, label: &str) {
        let id = self.next_arrangement_component_id;
        self.next_arrangement_component_id += 1;
        self.arrangement_components.push(ArrangementComponent {
            id,
            section_type: section_type.to_owned(),
            label: label.to_owned(),
            chordpro: String::new(),
            locked: false,
        });
    }

    pub(crate) fn apply_arrangement_drop(
        &mut self,
        target_index: usize,
        payload: ArrangementDragPayload,
    ) {
        match payload {
            ArrangementDragPayload::Component(component_id) => {
                Self::insert_component_section(
                    &mut self.arrangement_sections,
                    &self.arrangement_components,
                    target_index,
                    component_id,
                );
            }
            ArrangementDragPayload::Section(from_index) => {
                Self::move_arrangement_section(
                    &mut self.arrangement_sections,
                    from_index,
                    target_index,
                );
            }
        }
    }

    pub(crate) fn insert_component_section(
        sections: &mut Vec<ArrangementSection>,
        components: &[ArrangementComponent],
        target_index: usize,
        component_id: usize,
    ) {
        let Some(component) = components
            .iter()
            .find(|component| component.id == component_id)
            .cloned()
        else {
            return;
        };
        let index = target_index.min(sections.len());
        let section_index = sections.len() + 1;
        sections.insert(
            index,
            ArrangementSection {
                id: format!("{}{}", component.section_type, section_index),
                section_type: component.section_type,
                label: component.label,
                chordpro: component.chordpro,
                component_id: Some(component.id),
                locked: false,
            },
        );
    }

    pub(crate) fn move_arrangement_section(
        sections: &mut Vec<ArrangementSection>,
        from_index: usize,
        target_index: usize,
    ) {
        if target_index >= sections.len() {
            if from_index < sections.len() {
                let section = sections.remove(from_index);
                sections.push(section);
            }
        } else if from_index != target_index
            && from_index < sections.len()
            && target_index < sections.len()
        {
            let section = sections.remove(from_index);
            let insert_index = if from_index < target_index {
                target_index - 1
            } else {
                target_index
            };
            sections.insert(insert_index, section);
        }
    }

    pub(crate) fn sync_components_to_sections(&mut self) {
        Self::sync_component_data(&mut self.arrangement_sections, &self.arrangement_components);
    }

    pub(crate) fn sync_component_data(
        sections: &mut [ArrangementSection],
        components: &[ArrangementComponent],
    ) {
        for section in sections {
            if section.locked {
                continue;
            }
            if let Some(component) = section.component_id.and_then(|component_id| {
                components
                    .iter()
                    .find(|component| component.id == component_id)
            }) {
                section.section_type = component.section_type.clone();
                section.label = component.label.clone();
                section.chordpro = component.chordpro.clone();
            }
        }
    }
}
