use eframe::egui;
use lyrics_core::data::modules::{MODULE_POSITION_DISPLAYS, MODULE_POSITION_PRESETS};
use lyrics_core::module::{format_hex_rgb, parse_hex_rgb};
use lyrics_core::plugin::{
    BUILTIN_ADDON_CLOCK_ID, BUILTIN_ADDON_INFOBOX_ID, BUILTIN_CONTENT_MEDIA_ID, DisplayTarget,
    PluginId, PluginKind,
};
use serde_json::json;

use crate::app::ProjectorCraftApp;

use super::icons::icon_image;

impl ProjectorCraftApp {
    pub(crate) fn draw_modules_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();

        ui.horizontal(|ui| {
            ui.heading(i18n.t("modules-title"));
            ui.add_space(12.0);
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("plus", 16.0, theme.text_primary),
                    i18n.t("module-cmd-new"),
                ))
                .clicked()
            {
                self.create_new_module();
            }
            let has_selection = self.selected_module_id.is_some();
            if ui
                .add_enabled(
                    has_selection,
                    egui::Button::image_and_text(
                        icon_image("file-plus", 16.0, theme.text_primary),
                        i18n.t("module-cmd-duplicate"),
                    ),
                )
                .clicked()
            {
                self.duplicate_selected_module();
            }
            if ui
                .add_enabled(
                    has_selection,
                    egui::Button::image_and_text(
                        icon_image("save", 16.0, theme.text_primary),
                        i18n.t("cmd-save"),
                    ),
                )
                .clicked()
            {
                self.save_selected_module();
            }
            if ui
                .add_enabled(
                    has_selection,
                    egui::Button::image_and_text(
                        icon_image("trash", 16.0, theme.danger),
                        i18n.t("cmd-delete"),
                    ),
                )
                .clicked()
            {
                self.delete_selected_module();
            }
        });
        ui.label(egui::RichText::new(i18n.t("modules-subtitle")).small().color(theme.text_muted));
        ui.add_space(10.0);

        let available_height = ui.available_height().max(240.0);
        let module_list: Vec<(String, String, PluginKind)> = self
            .modules
            .iter()
            .map(|m| (m.preset.id.clone(), m.preset.name.clone(), m.preset.kind))
            .collect();

        let mut select_id: Option<String> = None;

        ui.horizontal_top(|ui| {
            // Left column: preset list
            ui.allocate_ui(egui::vec2(230.0, available_height), |ui| {
                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(5.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height((available_height - 16.0).max(120.0));
                        egui::ScrollArea::vertical()
                            .id_salt("modules_preset_list")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if module_list.is_empty() {
                                    ui.label(
                                        egui::RichText::new(i18n.t("modules-empty"))
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                } else {
                                    for (id, name, kind) in &module_list {
                                        let selected = self.selected_module_id.as_deref()
                                            == Some(id.as_str());
                                        let icon = match kind {
                                            PluginKind::DisplayAddon => "presentation",
                                            _ => "layout-grid",
                                        };
                                        let label = if name.trim().is_empty() {
                                            i18n.t("module-untitled")
                                        } else {
                                            name.clone()
                                        };
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), 32.0),
                                            egui::Sense::click(),
                                        );
                                        if resp.is_pointer_button_down_on() {
                                            ui.painter().rect_filled(
                                                rect,
                                                4.0,
                                                theme.selection_fill,
                                            );
                                            ui.painter().rect_stroke(
                                                rect,
                                                4.0,
                                                egui::Stroke::new(1.0, theme.accent),
                                                egui::StrokeKind::Inside,
                                            );
                                        } else if selected {
                                            ui.painter().rect_filled(
                                                rect,
                                                4.0,
                                                if resp.hovered() {
                                                    theme.hover_fill
                                                } else {
                                                    theme.selection_fill
                                                },
                                            );
                                            ui.painter().rect_stroke(
                                                rect,
                                                4.0,
                                                egui::Stroke::new(1.0, theme.accent),
                                                egui::StrokeKind::Inside,
                                            );
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(rect, 4.0, theme.hover_fill);
                                            ui.painter().rect_stroke(
                                                rect,
                                                4.0,
                                                egui::Stroke::new(
                                                    1.0,
                                                    theme.accent.gamma_multiply(0.55),
                                                ),
                                                egui::StrokeKind::Inside,
                                            );
                                        } else {
                                            ui.painter().rect_filled(rect, 4.0, theme.panel_fill);
                                        }
                                        let mut row_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(rect.shrink2(egui::vec2(8.0, 2.0)))
                                                .layout(egui::Layout::left_to_right(
                                                    egui::Align::Center,
                                                )),
                                        );
                                        row_ui.add(icon_image(icon, 16.0, theme.accent));
                                        row_ui.add_space(6.0);
                                        let mut text = egui::RichText::new(label)
                                            .color(theme.text_primary);
                                        if selected {
                                            text = text.strong();
                                        }
                                        row_ui.add(
                                            egui::Label::new(text).truncate().selectable(false),
                                        );
                                        if resp.hovered() {
                                            ui.ctx()
                                                .set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            select_id = Some(id.clone());
                                        }
                                    }
                                }
                            });
                    });
            });

            if let Some(id) = select_id {
                self.selected_module_id = Some(id);
                self.module_editor_dirty = false;
            }

            ui.add_space(10.0);

            // Right column: preset configuration form
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("modules_editor_form")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.draw_selected_module_form(ui, &theme);
                    });
            });
        });
    }

    fn draw_selected_module_form(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        let i18n = self.i18n.clone();
        let Some(selected_id) = self.selected_module_id.clone() else {
            ui.label(
                egui::RichText::new(i18n.t("modules-select-hint")).color(theme.text_muted),
            );
            return;
        };

        let addon_plugins: Vec<(PluginId, String)> = self
            .plugin_registry
            .entries_by_kind(PluginKind::DisplayAddon)
            .into_iter()
            .map(|entry| (entry.manifest.id.clone(), i18n.plugin_name(entry.manifest)))
            .collect();
        let content_plugins: Vec<(PluginId, String)> = self
            .plugin_registry
            .entries_by_kind(PluginKind::Content)
            .into_iter()
            .map(|entry| (entry.manifest.id.clone(), i18n.plugin_name(entry.manifest)))
            .collect();

        let Some(loaded) = self
            .modules
            .iter_mut()
            .find(|m| m.preset.id == selected_id)
        else {
            return;
        };
        let preset = &mut loaded.preset;
        let mut changed = false;

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // Live mini preview bar
                let fg = parse_hex_rgb(&preset.style.text_color, [255, 255, 255]);
                let bg = parse_hex_rgb(&preset.style.background_color, [30, 41, 59]);
                let preview_text = preset
                    .default_text
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or(&preset.name);
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(bg[0], bg[1], bg[2]))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let label = if preset.style.marquee {
                                format!("◀ {preview_text} ◀")
                            } else {
                                preview_text.to_owned()
                            };
                            ui.label(
                                egui::RichText::new(label)
                                    .strong()
                                    .color(egui::Color32::from_rgb(fg[0], fg[1], fg[2])),
                            );
                        });
                    });

                ui.add_space(12.0);

                egui::Grid::new("module_general_grid")
                    .num_columns(2)
                    .min_col_width(210.0)
                    .spacing([18.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(i18n.t("module-field-name"));
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut preset.name)
                                    .desired_width(280.0),
                            )
                            .changed();
                        ui.end_row();

                        ui.label(i18n.t("module-field-slug"));
                        let mut slug_buf = preset.slug.clone().unwrap_or_default();
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut slug_buf)
                                    .hint_text(preset.effective_slug())
                                    .desired_width(280.0),
                            )
                            .changed()
                        {
                            let trimmed = slug_buf.trim();
                            preset.slug = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(i18n.t("module-field-kind"));
                        ui.horizontal(|ui| {
                            for kind in [PluginKind::DisplayAddon, PluginKind::Content] {
                                let label = i18n.t(kind.label_key());
                                if ui.selectable_label(preset.kind == kind, label).clicked()
                                    && preset.kind != kind
                                {
                                    preset.kind = kind;
                                    preset.plugin_id = match kind {
                                        PluginKind::DisplayAddon => {
                                            PluginId::from(BUILTIN_ADDON_INFOBOX_ID)
                                        }
                                        _ => PluginId::from(BUILTIN_CONTENT_MEDIA_ID),
                                    };
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(i18n.t("module-field-plugin"));
                        let candidates = if preset.kind == PluginKind::DisplayAddon {
                            &addon_plugins
                        } else {
                            &content_plugins
                        };
                        let current_plugin_label = candidates
                            .iter()
                            .find(|(id, _)| *id == preset.plugin_id)
                            .map(|(_, name)| name.clone())
                            .unwrap_or_else(|| preset.plugin_id.as_str().to_owned());
                        egui::ComboBox::from_id_salt(("module_plugin_select", &preset.id))
                            .width(260.0)
                            .selected_text(current_plugin_label)
                            .show_ui(ui, |ui| {
                                for (id, name) in candidates {
                                    if ui
                                        .selectable_label(preset.plugin_id == *id, name)
                                        .clicked()
                                    {
                                        preset.plugin_id = id.clone();
                                        changed = true;
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(i18n.t("module-field-default-text"));
                        let mut text_buf = preset.default_text.clone().unwrap_or_default();
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut text_buf)
                                    .hint_text(i18n.t("module-field-default-text-hint"))
                                    .desired_width(340.0),
                            )
                            .changed()
                        {
                            preset.default_text =
                                (!text_buf.trim().is_empty()).then_some(text_buf);
                            changed = true;
                        }
                        ui.end_row();

                        ui.label(i18n.t("module-field-live-override"));
                        changed |= ui
                            .checkbox(
                                &mut preset.allow_live_text_override,
                                i18n.t("module-field-live-override-hint"),
                            )
                            .changed();
                        ui.end_row();

                        // Countdown duration or Media URI config shortcut
                        if preset.plugin_id.as_str() == BUILTIN_ADDON_CLOCK_ID {
                            ui.label(i18n.t("module-field-countdown-seconds"));
                            let mut is_countdown = preset
                                .config_json
                                .get("mode")
                                .and_then(serde_json::Value::as_str)
                                == Some("countdown");
                            let mut secs = preset
                                .config_json
                                .get("duration_seconds")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(300) as u32;
                            ui.horizontal(|ui| {
                                if ui
                                    .checkbox(&mut is_countdown, i18n.t("cmd-countdown"))
                                    .changed()
                                {
                                    if is_countdown {
                                        preset.config_json = json!({
                                            "mode": "countdown",
                                            "duration_seconds": secs
                                        });
                                    } else {
                                        preset.config_json = json!({ "format": "24h" });
                                    }
                                    changed = true;
                                }
                                if is_countdown
                                    && ui
                                        .add(
                                            egui::DragValue::new(&mut secs)
                                                .range(5..=7200)
                                                .suffix(" s"),
                                        )
                                        .changed()
                                {
                                    preset.config_json = json!({
                                        "mode": "countdown",
                                        "duration_seconds": secs
                                    });
                                    changed = true;
                                }
                            });
                            ui.end_row();
                        } else if preset.kind == PluginKind::Content {
                            ui.label(i18n.t("module-field-media-uri"));
                            let mut uri = preset
                                .config_json
                                .get("uri")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut uri)
                                        .hint_text("media/intro.mp4")
                                        .desired_width(340.0),
                                )
                                .changed()
                            {
                                preset.config_json = json!({
                                    "content_type": "video",
                                    "uri": uri.trim()
                                });
                                changed = true;
                            }
                            ui.end_row();
                        }
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);

                // Design section
                ui.label(egui::RichText::new(i18n.t("module-section-design")).strong());
                ui.add_space(6.0);
                egui::Grid::new("module_design_grid")
                    .num_columns(2)
                    .min_col_width(210.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(i18n.t("module-field-text-color"));
                        ui.horizontal(|ui| {
                            let mut rgb = parse_hex_rgb(&preset.style.text_color, [255, 255, 255]);
                            if ui.color_edit_button_srgb(&mut rgb).changed() {
                                preset.style.text_color = format_hex_rgb(rgb);
                                changed = true;
                            }
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut preset.style.text_color)
                                        .desired_width(96.0),
                                )
                                .changed();
                        });
                        ui.end_row();

                        ui.label(i18n.t("module-field-bg-color"));
                        ui.horizontal(|ui| {
                            let mut rgb =
                                parse_hex_rgb(&preset.style.background_color, [30, 41, 59]);
                            if ui.color_edit_button_srgb(&mut rgb).changed() {
                                preset.style.background_color = format_hex_rgb(rgb);
                                changed = true;
                            }
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(
                                        &mut preset.style.background_color,
                                    )
                                    .desired_width(96.0),
                                )
                                .changed();
                        });
                        ui.end_row();

                        ui.label(i18n.t("module-field-marquee"));
                        changed |= ui
                            .checkbox(
                                &mut preset.style.marquee,
                                i18n.t("module-field-marquee-hint"),
                            )
                            .changed();
                        ui.end_row();
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);

                // Positions per display
                ui.label(egui::RichText::new(i18n.t("module-section-positions")).strong());
                ui.add_space(6.0);
                egui::Grid::new("module_positions_grid")
                    .num_columns(2)
                    .min_col_width(210.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        for &target in MODULE_POSITION_DISPLAYS {
                            ui.label(i18n.t(target.label_key()));
                            let current = preset
                                .style
                                .positions
                                .get(&target)
                                .cloned()
                                .unwrap_or_else(|| "top".to_owned());
                            egui::ComboBox::from_id_salt(("module_pos", &preset.id, target))
                                .width(150.0)
                                .selected_text(&current)
                                .show_ui(ui, |ui| {
                                    for &pos in MODULE_POSITION_PRESETS {
                                        if ui.selectable_label(current == pos, pos).clicked() {
                                            preset
                                                .style
                                                .positions
                                                .insert(target, pos.to_owned());
                                            changed = true;
                                        }
                                    }
                                });
                            ui.end_row();
                        }
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);

                // Display routing checkboxes
                ui.label(egui::RichText::new(i18n.t("module-section-routing")).strong());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for &target in &DisplayTarget::OUTPUT_TARGETS {
                        let mut checked = preset.targets.contains(&target);
                        if ui
                            .checkbox(&mut checked, i18n.t(target.label_key()))
                            .changed()
                        {
                            if checked {
                                if !preset.targets.contains(&target) {
                                    preset.targets.push(target);
                                }
                            } else {
                                preset.targets.retain(|existing| *existing != target);
                            }
                            changed = true;
                        }
                    }
                });
            });

        if changed {
            self.module_editor_dirty = true;
        }
    }
}
