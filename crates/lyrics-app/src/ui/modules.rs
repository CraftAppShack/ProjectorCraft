use eframe::egui;
use lyrics_core::data::modules::{MODULE_POSITION_DISPLAYS, MODULE_POSITION_PRESETS};
use lyrics_core::media::{
    format_media_timecode, is_supported_audio_extension, parse_media_timecode_secs,
    resolve_library_media_path,
};
use lyrics_core::module::{
    format_clock_template, format_countdown_template, format_hex_rgb, parse_hex_rgb,
    parse_target_clock_time,
};
use lyrics_core::plugin::{
    BUILTIN_ADDON_CLOCK_ID, BUILTIN_ADDON_INFOBOX_ID, BUILTIN_CONTENT_FREETEXT_ID,
    BUILTIN_CONTENT_IMAGE_ID, BUILTIN_CONTENT_MEDIA_ID, BUILTIN_CONTENT_SCHEDULE_ID,
    DisplayTarget, PluginId, PluginKind,
};
use serde_json::json;

use crate::app::{ModuleEditorSelection, ProjectorCraftApp};
use crate::time_format::{local_clock_wall_time, resolve_target_time_today};

use super::icons::icon_image;
use super::{paint_contained_image, paint_cover_background_image};

impl ProjectorCraftApp {
    pub(crate) fn draw_modules_editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();

        // Keep `module_editor_selection` synchronized with legacy `selected_module_id`.
        if self.module_editor_selection.is_none() {
            if let Some(id) = self.selected_module_id.clone() {
                self.module_editor_selection = Some(ModuleEditorSelection::Module(id));
            } else if let Some(first) = self.group_templates.first() {
                self.module_editor_selection =
                    Some(ModuleEditorSelection::GroupTemplate(first.template.id.clone()));
            }
        }
        let selection = self.module_editor_selection.clone();
        let has_selection = selection.is_some();
        let is_group_selected = matches!(selection, Some(ModuleEditorSelection::GroupTemplate(_)));

        ui.horizontal_wrapped(|ui| {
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
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("layout-grid-plus", 16.0, theme.text_primary),
                    i18n.t("group-template-cmd-new"),
                ))
                .clicked()
            {
                self.create_new_group_template();
            }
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
                if is_group_selected {
                    self.duplicate_selected_group_template();
                } else {
                    self.duplicate_selected_module();
                }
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
                if is_group_selected {
                    self.save_selected_group_template();
                } else {
                    self.save_selected_module();
                }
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
                if is_group_selected {
                    self.delete_selected_group_template();
                } else {
                    self.delete_selected_module();
                }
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
        let group_list: Vec<(String, String, [u8; 3], bool)> = self
            .group_templates
            .iter()
            .map(|g| {
                (
                    g.template.id.clone(),
                    g.template.name.clone(),
                    parse_hex_rgb(&g.template.header_color, [59, 130, 246]),
                    g.template
                        .background_image
                        .as_deref()
                        .is_some_and(|p| !p.trim().is_empty()),
                )
            })
            .collect();

        let mut next_selection: Option<ModuleEditorSelection> = None;

        ui.horizontal_top(|ui| {
            // Left column: preset & group template list (explicit top-down layout so items stack vertically)
            ui.allocate_ui_with_layout(
                egui::vec2(240.0, available_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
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
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    ui.label(
                                        egui::RichText::new(i18n.t("mode-modules"))
                                            .small()
                                            .strong()
                                            .color(theme.text_muted),
                                    );
                                    if module_list.is_empty() {
                                        ui.label(
                                            egui::RichText::new(i18n.t("modules-empty"))
                                                .small()
                                                .color(theme.text_muted),
                                        );
                                    } else {
                                        for (id, name, kind) in &module_list {
                                            let selected = matches!(
                                                &self.module_editor_selection,
                                                Some(ModuleEditorSelection::Module(sel)) if sel == id
                                            );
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
                                                ui.painter()
                                                    .rect_filled(rect, 4.0, theme.hover_fill);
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
                                                ui.painter()
                                                    .rect_filled(rect, 4.0, theme.panel_fill);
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
                                                egui::Label::new(text)
                                                    .truncate()
                                                    .selectable(false),
                                            );
                                            if resp.hovered() {
                                                ui.ctx().set_cursor_icon(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                            }
                                            if resp.clicked() {
                                                next_selection =
                                                    Some(ModuleEditorSelection::Module(id.clone()));
                                            }
                                        }
                                    }

                                    ui.add_space(10.0);
                                    ui.separator();
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(i18n.t("group-templates-section-title"))
                                            .small()
                                            .strong()
                                            .color(theme.text_muted),
                                    );
                                    if group_list.is_empty() {
                                        ui.label(
                                            egui::RichText::new(i18n.t("group-templates-empty"))
                                                .small()
                                                .color(theme.text_muted),
                                        );
                                    } else {
                                        for (id, name, swatch_rgb, has_image) in &group_list {
                                            let selected = matches!(
                                                &self.module_editor_selection,
                                                Some(ModuleEditorSelection::GroupTemplate(sel)) if sel == id
                                            );
                                            let label = if name.trim().is_empty() {
                                                i18n.t("group-template-untitled")
                                            } else {
                                                name.clone()
                                            };
                                            let (rect, resp) = ui.allocate_exact_size(
                                                egui::vec2(ui.available_width(), 32.0),
                                                egui::Sense::click(),
                                            );
                                            let fill = if resp.is_pointer_button_down_on()
                                                || selected
                                            {
                                                if resp.hovered() {
                                                    theme.hover_fill
                                                } else {
                                                    theme.selection_fill
                                                }
                                            } else if resp.hovered() {
                                                theme.hover_fill
                                            } else {
                                                theme.panel_fill
                                            };
                                            ui.painter().rect_filled(rect, 4.0, fill);
                                            if selected || resp.hovered() {
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    4.0,
                                                    egui::Stroke::new(
                                                        1.0,
                                                        if selected {
                                                            theme.accent
                                                        } else {
                                                            theme.accent.gamma_multiply(0.55)
                                                        },
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            let swatch_color = egui::Color32::from_rgb(
                                                swatch_rgb[0],
                                                swatch_rgb[1],
                                                swatch_rgb[2],
                                            );
                                            let bar_rect = egui::Rect::from_min_size(
                                                rect.min,
                                                egui::vec2(4.0, rect.height()),
                                            );
                                            ui.painter().rect_filled(bar_rect, 2.0, swatch_color);

                                            let mut row_ui = ui.new_child(
                                                egui::UiBuilder::new()
                                                    .max_rect(egui::Rect::from_min_max(
                                                        egui::pos2(rect.left() + 10.0, rect.top() + 2.0),
                                                        egui::pos2(rect.right() - 8.0, rect.bottom() - 2.0),
                                                    ))
                                                    .layout(egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    )),
                                            );
                                            let mut text = egui::RichText::new(label)
                                                .color(theme.text_primary);
                                            if selected {
                                                text = text.strong();
                                            }
                                            row_ui.add(
                                                egui::Label::new(text)
                                                    .truncate()
                                                    .selectable(false),
                                            );
                                            if *has_image {
                                                row_ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.add(icon_image(
                                                            "monitor-play",
                                                            13.0,
                                                            theme.text_muted,
                                                        ));
                                                    },
                                                );
                                            }
                                            if resp.hovered() {
                                                ui.ctx().set_cursor_icon(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                            }
                                            if resp.clicked() {
                                                next_selection = Some(
                                                    ModuleEditorSelection::GroupTemplate(
                                                        id.clone(),
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                });
                        });
                },
            );

            if let Some(sel) = next_selection {
                if let ModuleEditorSelection::Module(id) = &sel {
                    self.selected_module_id = Some(id.clone());
                }
                self.module_editor_selection = Some(sel);
                self.module_editor_dirty = false;
            }

            ui.add_space(10.0);

            // Right column: preset or group template configuration form
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("modules_editor_form")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.module_editor_selection.clone() {
                        Some(ModuleEditorSelection::GroupTemplate(template_id)) => {
                            self.draw_selected_group_template_form(ui, &theme, &template_id);
                        }
                        _ => {
                            self.draw_selected_module_form(ui, &theme);
                        }
                    });
            });
        });
    }

    fn draw_selected_group_template_form(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
        template_id: &str,
    ) {
        let i18n = self.i18n.clone();
        let library_root = self.settings.last_library_path.clone();
        let beamer_default_style = self.audience_presentation_style();
        let mut pick_image_requested = false;
        let mut changed = false;

        let Some(entry) = self
            .group_templates
            .iter_mut()
            .find(|g| g.template.id == template_id)
        else {
            ui.label(
                egui::RichText::new(i18n.t("modules-select-hint")).color(theme.text_muted),
            );
            return;
        };
        let tpl = &mut entry.template;

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // 16:9 Live Preview Card
                let preview_w = ui.available_width().clamp(260.0, 460.0);
                let preview_h = (preview_w * 9.0 / 16.0).clamp(130.0, 220.0);
                let (preview_rect, _) =
                    ui.allocate_exact_size(egui::vec2(preview_w, preview_h), egui::Sense::hover());

                let base_bg_rgb = tpl
                    .background_color
                    .as_deref()
                    .map(|hex| parse_hex_rgb(hex, beamer_default_style.background))
                    .unwrap_or(beamer_default_style.background);
                let fg_rgb = tpl
                    .text_color
                    .as_deref()
                    .map(|hex| parse_hex_rgb(hex, beamer_default_style.lyrics_color))
                    .unwrap_or(beamer_default_style.lyrics_color);
                let hi_rgb = tpl
                    .highlight_color
                    .as_deref()
                    .map(|hex| parse_hex_rgb(hex, beamer_default_style.highlight_color))
                    .unwrap_or(beamer_default_style.highlight_color);

                ui.painter().rect_filled(
                    preview_rect,
                    6.0,
                    egui::Color32::from_rgb(base_bg_rgb[0], base_bg_rgb[1], base_bg_rgb[2]),
                );

                if let (Some(root), Some(rel)) = (
                    library_root.as_deref(),
                    tpl.background_image.as_deref(),
                ) {
                    if let Some(full) = lyrics_core::media::resolve_library_media_path(root, rel) {
                        paint_cover_background_image(
                            ui,
                            preview_rect,
                            &full,
                            tpl.scrim_opacity,
                            6.0,
                        );
                    }
                }
                ui.painter().rect_stroke(
                    preview_rect,
                    6.0,
                    egui::Stroke::new(1.0, theme.border),
                    egui::StrokeKind::Inside,
                );

                let mut preview_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(preview_rect.shrink(14.0))
                        .layout(egui::Layout::top_down(egui::Align::Center)),
                );
                preview_ui.add_space(preview_h * 0.16);
                let title_preview = if tpl.name.trim().is_empty() {
                    i18n.t("group-template-untitled")
                } else {
                    tpl.name.clone()
                };
                preview_ui.label(
                    egui::RichText::new(title_preview)
                        .strong()
                        .size(15.0)
                        .color(egui::Color32::from_rgb(hi_rgb[0], hi_rgb[1], hi_rgb[2])),
                );
                preview_ui.add_space(8.0);
                preview_ui.label(
                    egui::RichText::new(i18n.t("group-template-preview-line-1"))
                        .size(18.0)
                        .strong()
                        .color(egui::Color32::from_rgb(fg_rgb[0], fg_rgb[1], fg_rgb[2])),
                );
                preview_ui.label(
                    egui::RichText::new(i18n.t("group-template-preview-line-2"))
                        .size(18.0)
                        .strong()
                        .color(egui::Color32::from_rgb(fg_rgb[0], fg_rgb[1], fg_rgb[2])),
                );

                ui.add_space(14.0);

                egui::Grid::new(("group_template_general_grid", &tpl.id))
                    .num_columns(2)
                    .min_col_width(210.0)
                    .spacing([18.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(i18n.t("module-field-name"));
                        changed |= ui
                            .add(egui::TextEdit::singleline(&mut tpl.name).desired_width(280.0))
                            .changed();
                        ui.end_row();

                        ui.label(i18n.t("module-field-slug"));
                        let mut slug_buf = tpl.slug.clone().unwrap_or_default();
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut slug_buf)
                                    .hint_text(tpl.effective_slug())
                                    .desired_width(280.0),
                            )
                            .changed()
                        {
                            let trimmed = slug_buf.trim();
                            tpl.slug = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                            changed = true;
                        }
                        ui.end_row();

                        // Background image picker (copies into portable `<library>/media/`)
                        ui.label(i18n.t("group-template-field-bg-image"));
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                let has_img = tpl
                                    .background_image
                                    .as_deref()
                                    .is_some_and(|s| !s.trim().is_empty());
                                if ui
                                    .add(egui::Button::image_and_text(
                                        icon_image("folder-open", 15.0, theme.text_primary),
                                        i18n.t("group-template-pick-image"),
                                    ))
                                    .clicked()
                                {
                                    pick_image_requested = true;
                                }
                                if has_img
                                    && ui
                                        .add(egui::Button::image_and_text(
                                            icon_image("x", 14.0, theme.danger),
                                            i18n.t("group-template-clear-image"),
                                        ))
                                        .clicked()
                                {
                                    tpl.background_image = None;
                                    changed = true;
                                }
                                let current_label = tpl
                                    .background_image
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| i18n.t("group-template-no-image"));
                                ui.label(
                                    egui::RichText::new(current_label)
                                        .small()
                                        .color(theme.text_muted),
                                );
                            });
                            ui.label(
                                egui::RichText::new(i18n.t("group-template-media-portable-hint"))
                                    .small()
                                    .color(theme.text_muted),
                            );
                        });
                        ui.end_row();

                        // Scrim dimming slider
                        ui.label(i18n.t("group-template-field-scrim"));
                        let mut scrim_pct = (tpl.scrim_opacity * 100.0).round() as u32;
                        if ui
                            .add(
                                egui::Slider::new(&mut scrim_pct, 0..=85)
                                    .suffix("%"),
                            )
                            .on_hover_text(i18n.t("group-template-field-scrim-hint"))
                            .changed()
                        {
                            tpl.scrim_opacity = (scrim_pct as f32) / 100.0;
                            changed = true;
                        }
                        ui.end_row();
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);

                ui.label(egui::RichText::new(i18n.t("module-section-design")).strong());
                ui.add_space(6.0);
                egui::Grid::new(("group_template_colors_grid", &tpl.id))
                    .num_columns(2)
                    .min_col_width(210.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        // Header accent color in Regie playlist
                        ui.label(i18n.t("group-template-field-header-color"));
                        ui.horizontal(|ui| {
                            let mut rgb = parse_hex_rgb(&tpl.header_color, [59, 130, 246]);
                            if ui.color_edit_button_srgb(&mut rgb).changed() {
                                tpl.header_color = format_hex_rgb(rgb);
                                changed = true;
                            }
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut tpl.header_color)
                                        .desired_width(96.0),
                                )
                                .changed();
                        });
                        ui.end_row();

                        // Optional background color override
                        ui.label(i18n.t("module-field-bg-color"));
                        ui.horizontal(|ui| {
                            let mut enabled = tpl.background_color.is_some();
                            if ui
                                .checkbox(&mut enabled, i18n.t("group-template-color-override"))
                                .changed()
                            {
                                tpl.background_color = enabled
                                    .then(|| format_hex_rgb(beamer_default_style.background));
                                changed = true;
                            }
                            if let Some(hex) = &mut tpl.background_color {
                                let mut rgb = parse_hex_rgb(hex, beamer_default_style.background);
                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                    *hex = format_hex_rgb(rgb);
                                    changed = true;
                                }
                                changed |= ui
                                    .add(egui::TextEdit::singleline(hex).desired_width(96.0))
                                    .changed();
                            }
                        });
                        ui.end_row();

                        // Optional text color override
                        ui.label(i18n.t("module-field-text-color"));
                        ui.horizontal(|ui| {
                            let mut enabled = tpl.text_color.is_some();
                            if ui
                                .checkbox(&mut enabled, i18n.t("group-template-color-override"))
                                .changed()
                            {
                                tpl.text_color = enabled
                                    .then(|| format_hex_rgb(beamer_default_style.lyrics_color));
                                changed = true;
                            }
                            if let Some(hex) = &mut tpl.text_color {
                                let mut rgb = parse_hex_rgb(hex, beamer_default_style.lyrics_color);
                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                    *hex = format_hex_rgb(rgb);
                                    changed = true;
                                }
                                changed |= ui
                                    .add(egui::TextEdit::singleline(hex).desired_width(96.0))
                                    .changed();
                            }
                        });
                        ui.end_row();

                        // Optional highlight color override
                        ui.label(i18n.t("group-template-field-highlight-color"));
                        ui.horizontal(|ui| {
                            let mut enabled = tpl.highlight_color.is_some();
                            if ui
                                .checkbox(&mut enabled, i18n.t("group-template-color-override"))
                                .changed()
                            {
                                tpl.highlight_color = enabled
                                    .then(|| format_hex_rgb(beamer_default_style.highlight_color));
                                changed = true;
                            }
                            if let Some(hex) = &mut tpl.highlight_color {
                                let mut rgb =
                                    parse_hex_rgb(hex, beamer_default_style.highlight_color);
                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                    *hex = format_hex_rgb(rgb);
                                    changed = true;
                                }
                                changed |= ui
                                    .add(egui::TextEdit::singleline(hex).desired_width(96.0))
                                    .changed();
                            }
                        });
                        ui.end_row();
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);

                ui.label(egui::RichText::new(i18n.t("module-section-routing")).strong());
                ui.add_space(6.0);
                let mut beamer_enabled = tpl.targets.contains(&DisplayTarget::Beamer);
                if ui
                    .checkbox(&mut beamer_enabled, i18n.t(DisplayTarget::Beamer.label_key()))
                    .changed()
                {
                    if beamer_enabled {
                        if !tpl.targets.contains(&DisplayTarget::Beamer) {
                            tpl.targets.push(DisplayTarget::Beamer);
                        }
                    } else {
                        tpl.targets.retain(|t| *t != DisplayTarget::Beamer);
                    }
                    changed = true;
                }
                ui.label(
                    egui::RichText::new(i18n.t("group-template-routing-hint"))
                        .small()
                        .color(theme.text_muted),
                );
            });

        if changed {
            self.module_editor_dirty = true;
            self.refresh_active_item_background();
        }
        if pick_image_requested {
            self.pick_group_template_background_image(template_id.to_owned());
        }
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

        let library_root = self.settings.last_library_path.clone();
        let mut pick_media_request: Option<(String, bool)> = None;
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

                // Live mini preview bar (evaluates clock/countdown placeholders or content slides in real time)
                let fg = parse_hex_rgb(&preset.style.text_color, [255, 255, 255]);
                let bg = parse_hex_rgb(&preset.style.background_color, [30, 41, 59]);
                let fg_color = egui::Color32::from_rgb(fg[0], fg[1], fg[2]);
                let bg_color = egui::Color32::from_rgb(bg[0], bg[1], bg[2]);

                egui::Frame::new()
                    .fill(bg_color)
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if preset.plugin_id.as_str() == BUILTIN_CONTENT_IMAGE_ID {
                            let uri = preset
                                .config_json
                                .get("uri")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("");
                            let fit = preset
                                .config_json
                                .get("fit")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("cover");
                            let caption = preset
                                .config_json
                                .get("caption")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .unwrap_or("");
                            let preview_w = ui.available_width().clamp(220.0, 380.0);
                            let preview_h = (preview_w * 9.0 / 16.0).clamp(110.0, 180.0);
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(preview_w, preview_h),
                                egui::Sense::hover(),
                            );
                            if let Some(full) = library_root
                                .as_deref()
                                .and_then(|root| resolve_library_media_path(root, uri))
                            {
                                if fit.eq_ignore_ascii_case("contain") {
                                    paint_contained_image(ui, rect, &full, 4.0);
                                } else {
                                    paint_cover_background_image(ui, rect, &full, 0.0, 4.0);
                                }
                            } else {
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    i18n.t("group-template-no-image"),
                                    egui::FontId::proportional(13.0),
                                    fg_color.gamma_multiply(0.7),
                                );
                            }
                            if !caption.is_empty() {
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(caption).small().color(fg_color));
                            }
                        } else if preset.plugin_id.as_str() == BUILTIN_CONTENT_SCHEDULE_ID {
                            let heading = preset
                                .config_json
                                .get("heading")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&preset.name);
                            ui.label(egui::RichText::new(heading).strong().color(fg_color));
                            if let Some(rows) = preset
                                .config_json
                                .get("rows")
                                .and_then(serde_json::Value::as_array)
                            {
                                ui.add_space(4.0);
                                egui::Grid::new(("module_schedule_preview_grid", &preset.id))
                                    .num_columns(2)
                                    .spacing([14.0, 3.0])
                                    .show(ui, |ui| {
                                        for row in rows.iter().take(4) {
                                            let when = row
                                                .get("when")
                                                .and_then(serde_json::Value::as_str)
                                                .unwrap_or("");
                                            let text = row
                                                .get("text")
                                                .and_then(serde_json::Value::as_str)
                                                .unwrap_or("");
                                            if when.trim().is_empty() && text.trim().is_empty() {
                                                continue;
                                            }
                                            ui.label(
                                                egui::RichText::new(when)
                                                    .strong()
                                                    .small()
                                                    .color(fg_color.gamma_multiply(0.85)),
                                            );
                                            ui.label(
                                                egui::RichText::new(text).small().color(fg_color),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            }
                        } else if preset.plugin_id.as_str() == BUILTIN_CONTENT_FREETEXT_ID {
                            let heading = preset
                                .config_json
                                .get("heading")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .unwrap_or("");
                            let body = preset
                                .config_json
                                .get("body")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .unwrap_or("");
                            if !heading.is_empty() {
                                ui.label(egui::RichText::new(heading).strong().color(fg_color));
                            }
                            let display_body = if body.is_empty() {
                                if heading.is_empty() {
                                    preset.name.as_str()
                                } else {
                                    ""
                                }
                            } else {
                                body
                            };
                            if !display_body.is_empty() {
                                ui.label(
                                    egui::RichText::new(display_body).small().color(fg_color),
                                );
                            }
                        } else {
                            let raw_template = preset.default_text.as_deref().unwrap_or("");
                            let preview_text =
                                if preset.plugin_id.as_str() == BUILTIN_ADDON_CLOCK_ID {
                                    ui.ctx().request_repaint_after(
                                        std::time::Duration::from_millis(500),
                                    );
                                    let is_countdown = preset
                                        .config_json
                                        .get("mode")
                                        .and_then(serde_json::Value::as_str)
                                        == Some("countdown");
                                    if is_countdown {
                                        let countdown_type = preset
                                            .config_json
                                            .get("countdown_type")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("duration");
                                        let remaining_secs = if countdown_type == "target_time" {
                                            let target_str = preset
                                                .config_json
                                                .get("target_time")
                                                .and_then(serde_json::Value::as_str)
                                                .unwrap_or("10:00:00");
                                            resolve_target_time_today(target_str)
                                                .map(|(_, rem)| rem.max(0))
                                                .unwrap_or(0)
                                        } else {
                                            preset
                                                .config_json
                                                .get("duration_seconds")
                                                .and_then(serde_json::Value::as_i64)
                                                .unwrap_or(300)
                                        };
                                        format_countdown_template(raw_template, remaining_secs)
                                    } else {
                                        format_clock_template(raw_template, local_clock_wall_time())
                                    }
                                } else {
                                    preset
                                        .default_text
                                        .as_deref()
                                        .filter(|text| !text.trim().is_empty())
                                        .unwrap_or(&preset.name)
                                        .to_owned()
                                };
                            ui.horizontal(|ui| {
                                let label = if preset.style.marquee {
                                    format!("◀ {preview_text} ◀")
                                } else {
                                    preview_text.clone()
                                };
                                ui.label(egui::RichText::new(label).strong().color(fg_color));
                            });
                        }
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
                        let kind_tooltip = i18n.t("module-field-kind-tooltip");
                        ui.horizontal(|ui| {
                            for (kind, label_key) in [
                                (PluginKind::DisplayAddon, "module-kind-display-addon"),
                                (PluginKind::Content, "module-kind-content"),
                            ] {
                                let label = i18n.t(label_key);
                                if ui
                                    .selectable_label(preset.kind == kind, label)
                                    .on_hover_text(&kind_tooltip)
                                    .clicked()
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
                            ui.add(icon_image("info", 16.0, theme.accent))
                                .on_hover_text(&kind_tooltip);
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

                        let is_structured_content = matches!(
                            preset.plugin_id.as_str(),
                            BUILTIN_CONTENT_SCHEDULE_ID
                                | BUILTIN_CONTENT_FREETEXT_ID
                                | BUILTIN_CONTENT_IMAGE_ID
                                | BUILTIN_CONTENT_MEDIA_ID
                        );
                        let is_clock_plugin = preset.plugin_id.as_str() == BUILTIN_ADDON_CLOCK_ID;

                        if !is_structured_content {
                            ui.label(i18n.t("module-field-default-text"));
                            let mut text_buf = preset.default_text.clone().unwrap_or_default();
                            let placeholder_tooltip = i18n.t("module-clock-placeholders-tooltip");
                            ui.horizontal(|ui| {
                                let hint = if is_clock_plugin {
                                    i18n.t("module-field-clock-text-hint")
                                } else {
                                    i18n.t("module-field-default-text-hint")
                                };
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut text_buf)
                                        .hint_text(hint)
                                        .desired_width(340.0),
                                );
                                if resp.changed() {
                                    preset.default_text =
                                        (!text_buf.trim().is_empty()).then_some(text_buf);
                                    changed = true;
                                }
                                if is_clock_plugin {
                                    let _ = resp.on_hover_text(&placeholder_tooltip);
                                    ui.add(icon_image("info", 16.0, theme.accent))
                                        .on_hover_text(&placeholder_tooltip);
                                }
                            });
                            ui.end_row();
                        }

                        if preset.kind == PluginKind::DisplayAddon {
                            ui.label(i18n.t("module-field-live-override"));
                            changed |= ui
                                .checkbox(
                                    &mut preset.allow_live_text_override,
                                    i18n.t("module-field-live-override-hint"),
                                )
                                .changed();
                            ui.end_row();
                        }

                        // Stage Clock / Countdown mode (Clock, Duration Countdown, or Target-Time Countdown)
                        if is_clock_plugin {
                            let is_countdown = preset
                                .config_json
                                .get("mode")
                                .and_then(serde_json::Value::as_str)
                                == Some("countdown");
                            let countdown_type = preset
                                .config_json
                                .get("countdown_type")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("duration")
                                .to_owned();
                            let mut secs = preset
                                .config_json
                                .get("duration_seconds")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(300) as u32;
                            let mut target_time = preset
                                .config_json
                                .get("target_time")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("10:00:00")
                                .to_owned();
                            let mut auto_advance = preset
                                .config_json
                                .get("auto_advance_on_expire")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);

                            ui.label(i18n.t("module-field-clock-mode"));
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .selectable_label(
                                        !is_countdown,
                                        i18n.t("module-clock-mode-clock"),
                                    )
                                    .clicked()
                                    && is_countdown
                                {
                                    preset.config_json = json!({ "format": "24h" });
                                    changed = true;
                                }
                                if ui
                                    .selectable_label(
                                        is_countdown && countdown_type != "target_time",
                                        i18n.t("module-clock-mode-duration"),
                                    )
                                    .clicked()
                                    && !(is_countdown && countdown_type != "target_time")
                                {
                                    preset.config_json = json!({
                                        "mode": "countdown",
                                        "countdown_type": "duration",
                                        "duration_seconds": secs,
                                        "target_time": target_time,
                                        "auto_advance_on_expire": auto_advance
                                    });
                                    changed = true;
                                }
                                if ui
                                    .selectable_label(
                                        is_countdown && countdown_type == "target_time",
                                        i18n.t("module-clock-mode-target-time"),
                                    )
                                    .clicked()
                                    && !(is_countdown && countdown_type == "target_time")
                                {
                                    preset.config_json = json!({
                                        "mode": "countdown",
                                        "countdown_type": "target_time",
                                        "duration_seconds": secs,
                                        "target_time": target_time,
                                        "auto_advance_on_expire": auto_advance
                                    });
                                    changed = true;
                                }
                            });
                            ui.end_row();

                            if is_countdown {
                                if countdown_type == "target_time" {
                                    ui.label(i18n.t("module-field-target-time"));
                                    ui.horizontal(|ui| {
                                        let time_changed = ui
                                            .add(
                                                egui::TextEdit::singleline(&mut target_time)
                                                    .hint_text("10:00:00")
                                                    .desired_width(110.0),
                                            )
                                            .on_hover_text(i18n.t("module-field-target-time-hint"))
                                            .changed();
                                        if time_changed {
                                            preset.config_json = json!({
                                                "mode": "countdown",
                                                "countdown_type": "target_time",
                                                "duration_seconds": secs,
                                                "target_time": target_time.trim(),
                                                "auto_advance_on_expire": auto_advance
                                            });
                                            changed = true;
                                        }
                                        if parse_target_clock_time(&target_time).is_some() {
                                            if let Some((_, rem)) =
                                                resolve_target_time_today(&target_time)
                                            {
                                                if rem <= 0 {
                                                    ui.label(
                                                        egui::RichText::new(i18n.t(
                                                            "module-target-time-already-passed",
                                                        ))
                                                        .small()
                                                        .color(theme.text_muted),
                                                    );
                                                } else {
                                                    let formatted =
                                                        format_countdown_template("{time}", rem);
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "→ {formatted}"
                                                        ))
                                                        .small()
                                                        .color(theme.accent),
                                                    );
                                                }
                                            }
                                        } else {
                                            ui.label(
                                                egui::RichText::new(
                                                    i18n.t("module-target-time-invalid"),
                                                )
                                                .small()
                                                .color(theme.danger),
                                            );
                                        }
                                    });
                                    ui.end_row();
                                } else {
                                    ui.label(i18n.t("module-field-countdown-seconds"));
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut secs)
                                                .range(5..=86_400)
                                                .suffix(" s"),
                                        )
                                        .changed()
                                    {
                                        preset.config_json = json!({
                                            "mode": "countdown",
                                            "countdown_type": "duration",
                                            "duration_seconds": secs,
                                            "target_time": target_time,
                                            "auto_advance_on_expire": auto_advance
                                        });
                                        changed = true;
                                    }
                                    ui.end_row();
                                }

                                ui.label(i18n.t("module-field-auto-advance"));
                                if ui
                                    .checkbox(
                                        &mut auto_advance,
                                        i18n.t("module-field-auto-advance-hint"),
                                    )
                                    .changed()
                                {
                                    preset.config_json = json!({
                                        "mode": "countdown",
                                        "countdown_type": countdown_type,
                                        "duration_seconds": secs,
                                        "target_time": target_time,
                                        "auto_advance_on_expire": auto_advance
                                    });
                                    changed = true;
                                }
                                ui.end_row();
                            }
                        } else if preset.plugin_id.as_str() == BUILTIN_CONTENT_SCHEDULE_ID {
                            let mut heading = preset
                                .config_json
                                .get("heading")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let mut rows: Vec<(String, String)> = preset
                                .config_json
                                .get("rows")
                                .and_then(serde_json::Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .map(|row| {
                                            (
                                                row.get("when")
                                                    .and_then(serde_json::Value::as_str)
                                                    .unwrap_or("")
                                                    .to_owned(),
                                                row.get("text")
                                                    .and_then(serde_json::Value::as_str)
                                                    .unwrap_or("")
                                                    .to_owned(),
                                            )
                                        })
                                        .collect()
                                })
                                .unwrap_or_else(|| vec![(String::new(), String::new())]);
                            let mut schedule_changed = false;

                            ui.label(i18n.t("module-field-content-heading"));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut heading)
                                        .hint_text(&preset.name)
                                        .desired_width(340.0),
                                )
                                .changed()
                            {
                                schedule_changed = true;
                            }
                            ui.end_row();

                            ui.label(i18n.t("module-field-schedule-entries"));
                            ui.vertical(|ui| {
                                let mut remove_idx: Option<usize> = None;
                                let mut move_up_idx: Option<usize> = None;
                                let mut move_down_idx: Option<usize> = None;
                                let col_when = i18n.t("module-schedule-col-when");
                                let col_text = i18n.t("module-schedule-col-text");

                                egui::Grid::new(("module_schedule_table", &preset.id))
                                    .num_columns(3)
                                    .spacing([8.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(&col_when)
                                                .small()
                                                .strong()
                                                .color(theme.text_muted),
                                        );
                                        ui.label(
                                            egui::RichText::new(&col_text)
                                                .small()
                                                .strong()
                                                .color(theme.text_muted),
                                        );
                                        ui.label("");
                                        ui.end_row();

                                        let row_count = rows.len();
                                        for (idx, (when, text)) in rows.iter_mut().enumerate() {
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(when)
                                                        .hint_text("So, 10:00")
                                                        .desired_width(135.0),
                                                )
                                                .changed()
                                            {
                                                schedule_changed = true;
                                            }
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(text)
                                                        .hint_text(&col_text)
                                                        .desired_width(250.0),
                                                )
                                                .changed()
                                            {
                                                schedule_changed = true;
                                            }
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                if ui
                                                    .add_enabled(idx > 0, egui::Button::new("↑").small())
                                                    .clicked()
                                                {
                                                    move_up_idx = Some(idx);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        idx + 1 < row_count,
                                                        egui::Button::new("↓").small(),
                                                    )
                                                    .clicked()
                                                {
                                                    move_down_idx = Some(idx);
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::image(icon_image(
                                                            "trash",
                                                            14.0,
                                                            theme.danger,
                                                        ))
                                                        .small(),
                                                    )
                                                    .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                            });
                                            ui.end_row();
                                        }
                                    });

                                if let Some(idx) = move_up_idx {
                                    rows.swap(idx, idx - 1);
                                    schedule_changed = true;
                                } else if let Some(idx) = move_down_idx {
                                    rows.swap(idx, idx + 1);
                                    schedule_changed = true;
                                } else if let Some(idx) = remove_idx {
                                    rows.remove(idx);
                                    schedule_changed = true;
                                }

                                ui.add_space(4.0);
                                if ui
                                    .add(egui::Button::image_and_text(
                                        icon_image("plus", 14.0, theme.text_primary),
                                        i18n.t("module-schedule-add-row"),
                                    ))
                                    .clicked()
                                {
                                    rows.push((String::new(), String::new()));
                                    schedule_changed = true;
                                }
                            });
                            ui.end_row();

                            if schedule_changed {
                                let json_rows: Vec<serde_json::Value> = rows
                                    .into_iter()
                                    .map(|(when, text)| json!({ "when": when, "text": text }))
                                    .collect();
                                preset.config_json = json!({
                                    "content_type": "schedule",
                                    "heading": heading,
                                    "rows": json_rows
                                });
                                changed = true;
                            }
                        } else if preset.plugin_id.as_str() == BUILTIN_CONTENT_FREETEXT_ID {
                            let mut heading = preset
                                .config_json
                                .get("heading")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let mut body = preset
                                .config_json
                                .get("body")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let mut text_changed = false;

                            ui.label(i18n.t("module-field-content-heading"));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut heading)
                                        .hint_text(&preset.name)
                                        .desired_width(340.0),
                                )
                                .changed()
                            {
                                text_changed = true;
                            }
                            ui.end_row();

                            ui.label(i18n.t("module-field-freetext-body"));
                            if ui
                                .add(
                                    egui::TextEdit::multiline(&mut body)
                                        .hint_text(i18n.t("module-field-freetext-body-hint"))
                                        .desired_width(420.0)
                                        .desired_rows(6),
                                )
                                .changed()
                            {
                                text_changed = true;
                            }
                            ui.end_row();

                            if text_changed {
                                preset.config_json = json!({
                                    "content_type": "freetext",
                                    "heading": heading,
                                    "body": body
                                });
                                changed = true;
                            }
                        } else if preset.plugin_id.as_str() == BUILTIN_CONTENT_IMAGE_ID {
                            let mut uri = preset
                                .config_json
                                .get("uri")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let mut fit = preset
                                .config_json
                                .get("fit")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("cover")
                                .to_owned();
                            let mut caption = preset
                                .config_json
                                .get("caption")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let mut img_changed = false;

                            ui.label(i18n.t("module-field-image-file"));
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add(egui::Button::image_and_text(
                                            icon_image("folder-open", 15.0, theme.text_primary),
                                            i18n.t("group-template-pick-image"),
                                        ))
                                        .clicked()
                                    {
                                        pick_media_request = Some((preset.id.clone(), true));
                                    }
                                    if !uri.trim().is_empty()
                                        && ui
                                            .add(egui::Button::image_and_text(
                                                icon_image("x", 14.0, theme.danger),
                                                i18n.t("group-template-clear-image"),
                                            ))
                                            .clicked()
                                    {
                                        uri.clear();
                                        img_changed = true;
                                    }
                                    let display_path = if uri.trim().is_empty() {
                                        i18n.t("group-template-no-image")
                                    } else {
                                        uri.clone()
                                    };
                                    ui.label(
                                        egui::RichText::new(display_path)
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(i18n.t("group-template-media-portable-hint"))
                                        .small()
                                        .color(theme.text_muted),
                                );
                            });
                            ui.end_row();

                            ui.label(i18n.t("module-field-image-fit"));
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        !fit.eq_ignore_ascii_case("contain"),
                                        i18n.t("module-image-fit-cover"),
                                    )
                                    .clicked()
                                    && fit.eq_ignore_ascii_case("contain")
                                {
                                    fit = "cover".to_owned();
                                    img_changed = true;
                                }
                                if ui
                                    .selectable_label(
                                        fit.eq_ignore_ascii_case("contain"),
                                        i18n.t("module-image-fit-contain"),
                                    )
                                    .clicked()
                                    && !fit.eq_ignore_ascii_case("contain")
                                {
                                    fit = "contain".to_owned();
                                    img_changed = true;
                                }
                            });
                            ui.end_row();

                            ui.label(i18n.t("module-field-image-caption"));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut caption)
                                        .hint_text(i18n.t("module-field-image-caption-hint"))
                                        .desired_width(340.0),
                                )
                                .changed()
                            {
                                img_changed = true;
                            }
                            ui.end_row();

                            if img_changed {
                                preset.config_json = json!({
                                    "content_type": "image",
                                    "uri": uri.trim(),
                                    "fit": fit,
                                    "caption": caption,
                                });
                                changed = true;
                            }
                        } else if preset.kind == PluginKind::Content {
                            let mut uri = preset
                                .config_json
                                .get("uri")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let mut start_text = preset
                                .config_json
                                .get("start_time")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_owned)
                                .or_else(|| {
                                    preset
                                        .config_json
                                        .get("start_secs")
                                        .and_then(serde_json::Value::as_f64)
                                        .filter(|&s| s > 0.0)
                                        .map(format_media_timecode)
                                })
                                .unwrap_or_default();
                            let mut end_text = preset
                                .config_json
                                .get("end_time")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_owned)
                                .or_else(|| {
                                    preset
                                        .config_json
                                        .get("end_secs")
                                        .and_then(serde_json::Value::as_f64)
                                        .filter(|&s| s > 0.0)
                                        .map(format_media_timecode)
                                })
                                .unwrap_or_default();
                            let mut loop_playback = preset
                                .config_json
                                .get("loop_playback")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            let mut muted = preset
                                .config_json
                                .get("muted")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            let mut volume_pct = (preset
                                .config_json
                                .get("volume")
                                .and_then(serde_json::Value::as_f64)
                                .unwrap_or(1.0)
                                .clamp(0.0, 1.0)
                                * 100.0)
                                .round() as u32;
                            let mut av_changed = false;

                            ui.label(i18n.t("module-field-av-file"));
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add(egui::Button::image_and_text(
                                            icon_image("folder-open", 15.0, theme.text_primary),
                                            i18n.t("module-av-pick-file"),
                                        ))
                                        .clicked()
                                    {
                                        pick_media_request = Some((preset.id.clone(), false));
                                    }
                                    if !uri.trim().is_empty()
                                        && ui
                                            .add(egui::Button::image_and_text(
                                                icon_image("x", 14.0, theme.danger),
                                                i18n.t("group-template-clear-image"),
                                            ))
                                            .clicked()
                                    {
                                        uri.clear();
                                        av_changed = true;
                                    }
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut uri)
                                                .hint_text("media/intro.mp4")
                                                .desired_width(220.0),
                                        )
                                        .changed()
                                    {
                                        av_changed = true;
                                    }
                                });
                                ui.label(
                                    egui::RichText::new(i18n.t("module-av-formats-hint"))
                                        .small()
                                        .color(theme.text_muted),
                                );
                            });
                            ui.end_row();

                            ui.label(i18n.t("module-field-av-start-stop"));
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new(i18n.t("module-av-start-label"))
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut start_text)
                                                .hint_text("00:00")
                                                .desired_width(76.0),
                                        )
                                        .changed()
                                    {
                                        av_changed = true;
                                    }
                                    ui.add_space(8.0);
                                    ui.label(
                                        egui::RichText::new(i18n.t("module-av-stop-label"))
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut end_text)
                                                .hint_text(i18n.t("module-av-stop-hint"))
                                                .desired_width(92.0),
                                        )
                                        .changed()
                                    {
                                        av_changed = true;
                                    }
                                });
                                let parsed_start = parse_media_timecode_secs(&start_text);
                                let parsed_end = parse_media_timecode_secs(&end_text);
                                let invalid_start =
                                    !start_text.trim().is_empty() && parsed_start.is_none();
                                let invalid_end =
                                    !end_text.trim().is_empty() && parsed_end.is_none();
                                let bad_order = match (parsed_start, parsed_end) {
                                    (Some(s), Some(e)) => e <= s,
                                    _ => false,
                                };
                                if invalid_start || invalid_end {
                                    ui.label(
                                        egui::RichText::new(i18n.t("module-av-timecode-invalid"))
                                            .small()
                                            .color(theme.danger),
                                    );
                                } else if bad_order {
                                    ui.label(
                                        egui::RichText::new(i18n.t("module-av-stop-before-start"))
                                            .small()
                                            .color(theme.danger),
                                    );
                                }
                            });
                            ui.end_row();

                            ui.label(i18n.t("module-field-av-playback"));
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .checkbox(&mut loop_playback, i18n.t("module-av-loop"))
                                    .changed()
                                {
                                    av_changed = true;
                                }
                                ui.add_space(10.0);
                                if ui.checkbox(&mut muted, i18n.t("module-av-mute")).changed() {
                                    av_changed = true;
                                }
                                if !muted {
                                    ui.add_space(10.0);
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut volume_pct, 0..=100)
                                                .suffix("%"),
                                        )
                                        .changed()
                                    {
                                        av_changed = true;
                                    }
                                }
                            });
                            ui.end_row();

                            if av_changed {
                                let is_audio = std::path::Path::new(uri.trim())
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(is_supported_audio_extension);
                                let start_secs = parse_media_timecode_secs(&start_text);
                                let end_secs = parse_media_timecode_secs(&end_text);
                                preset.config_json = json!({
                                    "content_type": if is_audio { "audio" } else { "video" },
                                    "uri": uri.trim(),
                                    "start_time": start_text.trim(),
                                    "end_time": end_text.trim(),
                                    "start_secs": start_secs,
                                    "end_secs": end_secs,
                                    "loop_playback": loop_playback,
                                    "muted": muted,
                                    "volume": (volume_pct as f64) / 100.0,
                                });
                                changed = true;
                            }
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

                        if preset.kind == PluginKind::Content && !preset.has_own_viewport() {
                            ui.label(i18n.t("module-field-inherit-group-bg"));
                            changed |= ui
                                .checkbox(
                                    &mut preset.style.inherit_group_background,
                                    i18n.t("module-field-inherit-group-bg-hint"),
                                )
                                .changed();
                            ui.end_row();
                        }
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);

                // Positions per display (dropdown + quick-align buttons + "no display" toggle)
                ui.label(egui::RichText::new(i18n.t("module-section-positions")).strong());
                ui.add_space(6.0);
                let align_top_tip = i18n.t("module-align-top-tooltip");
                let align_middle_tip = i18n.t("module-align-middle-tooltip");
                let align_bottom_tip = i18n.t("module-align-bottom-tooltip");
                let align_none_tip = i18n.t("module-align-none-tooltip");
                let not_shown_label = i18n.t("module-align-none-label");

                egui::Grid::new("module_positions_grid")
                    .num_columns(2)
                    .min_col_width(210.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        for &target in MODULE_POSITION_DISPLAYS {
                            ui.label(i18n.t(target.label_key()));
                            let is_enabled = preset.targets.contains(&target);
                            let current = preset
                                .style
                                .positions
                                .get(&target)
                                .cloned()
                                .unwrap_or_else(|| "top".to_owned());
                            let combo_text = if is_enabled {
                                current.as_str()
                            } else {
                                not_shown_label.as_str()
                            };
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                egui::ComboBox::from_id_salt(("module_pos", &preset.id, target))
                                    .width(150.0)
                                    .selected_text(combo_text)
                                    .show_ui(ui, |ui| {
                                        for &pos in MODULE_POSITION_PRESETS {
                                            if ui
                                                .selectable_label(is_enabled && current == pos, pos)
                                                .clicked()
                                            {
                                                preset
                                                    .style
                                                    .positions
                                                    .insert(target, pos.to_owned());
                                                if !preset.targets.contains(&target) {
                                                    preset.targets.push(target);
                                                }
                                                changed = true;
                                            }
                                        }
                                    });

                                ui.spacing_mut().item_spacing.x = 3.0;
                                for (icon_name, pos_value, is_active, tooltip) in [
                                    (
                                        "square-text-align-top-center",
                                        Some("top"),
                                        is_enabled && (current == "top" || current == "top-10"),
                                        &align_top_tip,
                                    ),
                                    (
                                        "square-text-align-middle-center",
                                        Some("center"),
                                        is_enabled && current == "center",
                                        &align_middle_tip,
                                    ),
                                    (
                                        "square-text-align-bottom-center",
                                        Some("bottom"),
                                        is_enabled
                                            && (current == "bottom" || current == "bottom-10"),
                                        &align_bottom_tip,
                                    ),
                                    (
                                        "square-text-align-none",
                                        None,
                                        !is_enabled,
                                        &align_none_tip,
                                    ),
                                ] {
                                    let tint = if is_active {
                                        if pos_value.is_none() {
                                            theme.danger
                                        } else {
                                            theme.accent
                                        }
                                    } else {
                                        theme.text_muted
                                    };
                                    let resp = ui
                                        .add(
                                            egui::Button::image(icon_image(icon_name, 16.0, tint))
                                                .selected(is_active)
                                                .small(),
                                        )
                                        .on_hover_text(tooltip);
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if resp.clicked() {
                                        if let Some(pos) = pos_value {
                                            preset.style.positions.insert(target, pos.to_owned());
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
        if let Some((module_id, is_image)) = pick_media_request {
            self.pick_module_media_file(module_id, is_image);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_preset_list_stacks_items_vertically_without_overlap() {
        let ctx = egui::Context::default();
        let mut row_rects: Vec<egui::Rect> = Vec::new();
        let items = ["Eilmeldung", "Uhr", "Countdown 5 Min", "Wir beginnen in Kürze"];

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(230.0, 400.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("test_modules_preset_list")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    for _name in items {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), 32.0),
                                            egui::Sense::click(),
                                        );
                                        row_rects.push(rect);
                                    }
                                });
                        },
                    );
                });
            });
        });
        output.textures_delta.clear();

        assert_eq!(row_rects.len(), 4);
        for pair in row_rects.windows(2) {
            assert!(
                pair[1].top() >= pair[0].bottom(),
                "module list items must stack vertically without overlap: {row_rects:?}"
            );
            assert!(
                (pair[0].left() - pair[1].left()).abs() < 1.0,
                "module list items must align on the same left column: {row_rects:?}"
            );
        }
    }
}
