use eframe::egui;
use lyrics_core::chat::{CHAT_MAX_MESSAGE_CHARS, ChatClientSnapshot, ChatRecipient, ChatRole};
use lyrics_core::live::LiveSectionSummary;
use lyrics_core::module::parse_hex_rgb;
use lyrics_core::plugin::PluginKind;

use crate::app::{
    BackstageTab, PlaylistItemKind, ProjectorCraftApp, SettingsSection, SidebarDragPayload,
};
use crate::i18n::I18n;
use crate::theme::ThemeConfig;

use super::icons::icon_image;

impl ProjectorCraftApp {
    fn draw_session_switcher_combo(&mut self, ui: &mut egui::Ui, id_salt: &str, width: f32) {
        let i18n = self.i18n.clone();
        let active_id = self.active_session_id.clone();
        let session_list: Vec<(String, String, String, usize)> = self
            .sessions
            .iter()
            .map(|entry| {
                let name = if entry.session.name.trim().is_empty() {
                    i18n.t("session-untitled")
                } else {
                    entry.session.name.clone()
                };
                (
                    entry.session.id.clone(),
                    name,
                    entry.session.date.clone(),
                    entry.session.playable_count(),
                )
            })
            .collect();

        let selected_label = session_list
            .iter()
            .find(|(id, _, _, _)| active_id.as_deref() == Some(id.as_str()))
            .map(|(_, name, date, count)| {
                if date.trim().is_empty() {
                    format!("{name} ({count})")
                } else {
                    format!("{name} · {date} ({count})")
                }
            })
            .unwrap_or_else(|| i18n.t("session-default-name"));

        let mut switch_to: Option<String> = None;
        egui::ComboBox::from_id_salt(id_salt)
            .width(width)
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                for (id, name, date, count) in &session_list {
                    let label = if date.trim().is_empty() {
                        format!("{name} ({count})")
                    } else {
                        format!("{name} · {date} ({count})")
                    };
                    let selected = active_id.as_deref() == Some(id.as_str());
                    if ui.selectable_label(selected, label).clicked() && !selected {
                        switch_to = Some(id.clone());
                    }
                }
            });

        if let Some(target_id) = switch_to {
            self.select_session(&target_id);
        }
    }

    pub(crate) fn draw_session_management(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();

        ui.horizontal_wrapped(|ui| {
            ui.heading(i18n.t("session-title"));
            ui.add_space(10.0);
            self.draw_session_switcher_combo(ui, "playlist_session_selector", 240.0);
            ui.add_space(4.0);
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("plus", 15.0, theme.text_primary),
                    i18n.t("session-cmd-new"),
                ))
                .clicked()
            {
                self.create_new_session(None);
            }
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("file-plus", 15.0, theme.text_primary),
                    i18n.t("module-cmd-duplicate"),
                ))
                .clicked()
            {
                self.duplicate_active_session();
            }
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("save", 15.0, theme.text_primary),
                    i18n.t("cmd-save"),
                ))
                .clicked()
            {
                self.save_active_session();
            }
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("trash", 15.0, theme.danger),
                    i18n.t("cmd-delete"),
                ))
                .clicked()
            {
                self.request_delete_active_session();
            }
            if ui
                .add_enabled(
                    !self.playlist_items.is_empty(),
                    egui::Button::new(i18n.t("playlist-clear")),
                )
                .clicked()
            {
                self.playlist_items.clear();
                self.active_playlist_item_id = None;
                self.mark_session_dirty_and_sync();
            }
        });
        ui.label(
            egui::RichText::new(i18n.t("session-subtitle"))
                .small()
                .color(theme.text_muted),
        );
        ui.add_space(8.0);

        // Compact session metadata strip (name, optional date, optional notes)
        let mut meta_changed = false;
        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(i18n.t("session-field-name"))
                            .small()
                            .color(theme.text_muted),
                    );
                    let name_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.session_name_input)
                            .hint_text(i18n.t("session-field-name-hint"))
                            .desired_width(210.0),
                    );
                    if name_resp.changed() {
                        meta_changed = true;
                    }
                    if name_resp.lost_focus() && self.session_dirty {
                        self.save_active_session();
                    }

                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(i18n.t("session-field-date"))
                            .small()
                            .color(theme.text_muted),
                    );
                    let date_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.session_date_input)
                            .hint_text("2027-01-03")
                            .desired_width(115.0),
                    );
                    if date_resp.changed() {
                        meta_changed = true;
                    }
                    if date_resp.lost_focus() && self.session_dirty {
                        self.save_active_session();
                    }

                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(i18n.t("session-field-notes"))
                            .small()
                            .color(theme.text_muted),
                    );
                    let notes_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.session_notes_input)
                            .hint_text(i18n.t("session-field-notes-hint"))
                            .desired_width(220.0),
                    );
                    if notes_resp.changed() {
                        meta_changed = true;
                    }
                    if notes_resp.lost_focus() && self.session_dirty {
                        self.save_active_session();
                    }
                });
            });
        if meta_changed {
            self.session_dirty = true;
        }
        ui.add_space(10.0);

        self.draw_playlist_drop_list(ui, false);
    }

    pub(crate) fn draw_live_mode(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();

        // Compact live control strip directly above Playlist (Clean Desk)
        let mut prev_clicked = false;
        let mut next_clicked = false;
        let mut toggle_clear = false;
        let mut toggle_blackout = false;
        let mut toggle_beamer = false;

        ui.horizontal_wrapped(|ui| {
            ui.heading(i18n.t("live-title"));
            ui.add_space(8.0);
            self.draw_session_switcher_combo(ui, "live_session_selector", 200.0);
            ui.add_space(8.0);
            if ui.button(i18n.t("cmd-previous")).clicked() {
                prev_clicked = true;
            }
            if ui.button(i18n.t("cmd-next")).clicked() {
                next_clicked = true;
            }
            if ui
                .selectable_label(self.live_state.clear_text, i18n.t("cmd-clear"))
                .clicked()
            {
                toggle_clear = true;
            }
            if ui
                .selectable_label(self.live_state.blackout, i18n.t("cmd-blackout"))
                .clicked()
            {
                toggle_blackout = true;
            }
            let beamer_label = if self.beamer_window_open {
                i18n.t("live-beamer-close")
            } else {
                i18n.t("live-beamer-open")
            };
            if ui
                .selectable_label(self.beamer_window_open, beamer_label)
                .clicked()
            {
                toggle_beamer = true;
            }

            if !self.live_state.title.trim().is_empty() {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(i18n.t_one(
                        "status-live-song-pushed",
                        "title",
                        &self.live_state.title,
                    ))
                    .strong()
                    .color(theme.accent),
                );
            }
        });

        if prev_clicked {
            self.live_previous_section();
        } else if next_clicked {
            self.live_next_section();
        }
        if toggle_clear {
            self.toggle_live_clear_text();
        }
        if toggle_blackout {
            self.toggle_live_blackout();
        }
        if toggle_beamer {
            self.beamer_window_open = !self.beamer_window_open;
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(10.0);

        // Clean Desk main area: Playlist (bounded) + scrollable Live Slides grid + optional Musician queue banner.
        // The Overlay Channel lives in its own pinned `egui::Panel::right` so it never scrolls out of view.
        self.draw_live_queue_banner(ui);
        self.draw_playlist_drop_list(ui, true);
        self.draw_live_slides_strip(ui);
    }

    fn draw_playlist_drop_list(&mut self, ui: &mut egui::Ui, activate_on_click: bool) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();

        let playable_count = self
            .playlist_items
            .iter()
            .filter(|item| item.kind.is_playable())
            .count();

        let mut add_group_title: Option<(String, Option<String>, bool)> = None;
        let template_choices: Vec<(String, String, [u8; 3], bool)> = self
            .group_templates
            .iter()
            .map(|entry| {
                (
                    entry.template.id.clone(),
                    entry.template.name.clone(),
                    parse_hex_rgb(&entry.template.header_color, [59, 130, 246]),
                    entry
                        .template
                        .background_image
                        .as_deref()
                        .is_some_and(|p| !p.trim().is_empty()),
                )
            })
            .collect();

        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(i18n.t("mode-session"))
                    .strong()
                    .size(15.0),
            );
            if playable_count > 0 {
                ui.label(
                    egui::RichText::new(format!("({playable_count})"))
                        .small()
                        .color(theme.text_muted),
                );
            }
            ui.label(
                egui::RichText::new(i18n.t("live-playlist-drop-hint"))
                    .small()
                    .color(theme.text_muted),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(
                    egui::RichText::new(format!("+ {}", i18n.t("playlist-add-group"))).small(),
                    |ui| {
                        if !template_choices.is_empty() {
                            ui.label(
                                egui::RichText::new(i18n.t("group-templates-section-title"))
                                    .small()
                                    .strong()
                                    .color(theme.text_muted),
                            );
                            for (tpl_id, tpl_name, swatch_rgb, has_image) in &template_choices {
                                let label = if *has_image {
                                    format!("■ {tpl_name} 🖼")
                                } else {
                                    format!("■ {tpl_name}")
                                };
                                let color = egui::Color32::from_rgb(
                                    swatch_rgb[0],
                                    swatch_rgb[1],
                                    swatch_rgb[2],
                                );
                                if ui
                                    .button(egui::RichText::new(label).color(color))
                                    .clicked()
                                {
                                    add_group_title =
                                        Some((tpl_name.clone(), Some(tpl_id.clone()), false));
                                    ui.close();
                                }
                            }
                            ui.separator();
                        }
                        for preset_key in [
                            "playlist-group-preset-intro",
                            "playlist-group-preset-worship",
                            "playlist-group-preset-message",
                            "playlist-group-preset-announcements",
                            "playlist-group-preset-outro",
                        ] {
                            let label = i18n.t(preset_key);
                            if ui.button(&label).clicked() {
                                add_group_title = Some((label, None, false));
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button(i18n.t("playlist-group-custom")).clicked() {
                            add_group_title =
                                Some((i18n.t("playlist-group-default-name"), None, true));
                            ui.close();
                        }
                    },
                );
            });
        });
        if let Some((title, template_id, start_editing)) = add_group_title {
            let new_id = self.add_playlist_group_header(title.clone(), template_id);
            if start_editing {
                self.editing_playlist_group_id = Some(new_id);
                self.editing_playlist_group_text = title;
            }
        }
        ui.add_space(6.0);

        let is_dragging_valid = egui::DragAndDrop::payload::<SidebarDragPayload>(ui.ctx())
            .is_some_and(|payload| {
                matches!(
                    *payload,
                    SidebarDragPayload::Song { .. }
                        | SidebarDragPayload::PlaylistReorder(_)
                        | SidebarDragPayload::Module {
                            kind: PluginKind::Content,
                            ..
                        }
                )
            });

        let mut drop_payload: Option<SidebarDragPayload> = None;
        let mut reorder_pair: Option<(usize, usize)> = None;
        let mut activate_id: Option<usize> = None;
        let mut remove_id: Option<usize> = None;
        let mut toggle_collapse_id: Option<usize> = None;
        let mut start_rename_group: Option<(usize, String)> = None;
        let mut commit_rename_group: Option<(usize, String)> = None;
        let mut cancel_rename_group = false;
        let mut set_group_template: Option<(usize, Option<String>)> = None;

        let items = self.playlist_items.clone();
        let active_id = self.active_playlist_item_id;
        let rename_tooltip = i18n.t("playlist-group-rename-tooltip");
        let no_template_label = i18n.t("playlist-group-template-none");
        let template_tooltip = i18n.t("playlist-group-template-tooltip");

        let frame = egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(
                if is_dragging_valid { 1.5 } else { 1.0 },
                if is_dragging_valid {
                    theme.accent
                } else {
                    theme.border
                },
            ))
            .corner_radius(6.0)
            .inner_margin(10.0);

        let has_live_slides = activate_on_click && !self.live_state.sections.is_empty();
        let min_list_height = if has_live_slides { 96.0 } else { 150.0 };
        let max_scroll_height = if has_live_slides { 220.0 } else { 380.0 };

        let drop_zone = ui.dnd_drop_zone::<SidebarDragPayload, _>(frame, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(min_list_height);

            if items.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(i18n.t("live-playlist-empty"))
                            .color(theme.text_muted),
                    );
                });
                ui.add_space(16.0);
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt(("playlist_items_scroll", activate_on_click))
                .max_height(max_scroll_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut in_group = false;
                    let mut current_group_collapsed = false;
                    let mut playable_number: usize = 0;

                    for (index, item) in items.iter().enumerate() {
                        match &item.kind {
                            PlaylistItemKind::GroupHeader {
                                collapsed,
                                template_id,
                            } => {
                                let collapsed = *collapsed;
                                in_group = true;
                                current_group_collapsed = collapsed;
                                let group_child_count = items[index + 1..]
                                    .iter()
                                    .take_while(|next| next.kind.is_playable())
                                    .count();

                                let linked_tpl = template_id.as_deref().and_then(|tid| {
                                    template_choices.iter().find(|(id, _, _, _)| id == tid)
                                });
                                let accent_color = linked_tpl
                                    .map(|(_, _, rgb, _)| {
                                        egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
                                    })
                                    .unwrap_or(theme.accent);

                                if index > 0 {
                                    ui.add_space(4.0);
                                }

                                let row_width = ui.available_width();
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(row_width, 28.0),
                                    egui::Sense::click_and_drag(),
                                );
                                let header_fill = if response.hovered() {
                                    theme.hover_fill
                                } else {
                                    theme.selection_fill.gamma_multiply(0.55)
                                };
                                ui.painter().rect_filled(rect, 4.0, header_fill);
                                // Left accent bar (uses linked GroupTemplate header_color)
                                let bar_rect = egui::Rect::from_min_size(
                                    rect.min,
                                    egui::vec2(3.5, rect.height()),
                                );
                                ui.painter().rect_filled(bar_rect, 2.0, accent_color);

                                if response.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                                }
                                if response.drag_started() {
                                    egui::DragAndDrop::set_payload(
                                        ui.ctx(),
                                        SidebarDragPayload::PlaylistReorder(index),
                                    );
                                }
                                if response.hovered()
                                    && ui.input(|input| input.pointer.any_released())
                                {
                                    if let Some(payload) =
                                        egui::DragAndDrop::payload::<SidebarDragPayload>(ui.ctx())
                                    {
                                        if let SidebarDragPayload::PlaylistReorder(from) = *payload
                                        {
                                            reorder_pair = Some((from, index));
                                        }
                                    }
                                }

                                let is_editing = self.editing_playlist_group_id == Some(item.id);
                                let mut clicked_remove = false;
                                let mut clicked_collapse = false;
                                let mut clicked_edit = false;

                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(egui::Rect::from_min_max(
                                            egui::pos2(rect.left() + 8.0, rect.top() + 2.0),
                                            egui::pos2(rect.right() - 6.0, rect.bottom() - 2.0),
                                        ))
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                child.horizontal_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new("⋮").small().color(theme.text_muted),
                                    );
                                    let chevron = if collapsed { "▸" } else { "▾" };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(chevron)
                                                    .small()
                                                    .color(theme.accent),
                                            )
                                            .frame_when_inactive(false),
                                        )
                                        .clicked()
                                    {
                                        clicked_collapse = true;
                                    }

                                    if is_editing {
                                        let edit_resp = ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.editing_playlist_group_text,
                                            )
                                            .desired_width(180.0),
                                        );
                                        if !edit_resp.has_focus() && !edit_resp.lost_focus() {
                                            edit_resp.request_focus();
                                        }
                                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                            cancel_rename_group = true;
                                        } else if (edit_resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                            || edit_resp.lost_focus()
                                        {
                                            commit_rename_group = Some((
                                                item.id,
                                                self.editing_playlist_group_text.clone(),
                                            ));
                                        }
                                    } else {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&item.title)
                                                    .strong()
                                                    .color(theme.accent),
                                            )
                                            .truncate()
                                            .selectable(false),
                                        );
                                        if collapsed && group_child_count > 0 {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "({group_child_count})"
                                                ))
                                                .small()
                                                .color(theme.text_muted),
                                            );
                                        }
                                    }

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::image(icon_image(
                                                        "x",
                                                        13.0,
                                                        theme.text_muted,
                                                    ))
                                                    .frame_when_inactive(false),
                                                )
                                                .clicked()
                                            {
                                                clicked_remove = true;
                                            }
                                            if !is_editing
                                                && ui
                                                    .add(
                                                        egui::Button::image(icon_image(
                                                            "square-pen",
                                                            13.0,
                                                            theme.text_muted,
                                                        ))
                                                        .frame_when_inactive(false),
                                                    )
                                                    .on_hover_text(&rename_tooltip)
                                                    .clicked()
                                            {
                                                clicked_edit = true;
                                            }
                                            if !is_editing {
                                                let badge_text = match linked_tpl {
                                                    Some((_, name, _, true)) => {
                                                        format!("🖼 {name}")
                                                    }
                                                    Some((_, name, _, false)) => name.clone(),
                                                    None => no_template_label.clone(),
                                                };
                                                ui.menu_button(
                                                    egui::RichText::new(badge_text)
                                                        .small()
                                                        .color(if linked_tpl.is_some() {
                                                            accent_color
                                                        } else {
                                                            theme.text_muted
                                                        }),
                                                    |ui| {
                                                        if ui
                                                            .selectable_label(
                                                                template_id.is_none(),
                                                                &no_template_label,
                                                            )
                                                            .clicked()
                                                        {
                                                            set_group_template =
                                                                Some((item.id, None));
                                                            ui.close();
                                                        }
                                                        if !template_choices.is_empty() {
                                                            ui.separator();
                                                        }
                                                        for (tid, tname, rgb, has_img) in
                                                            &template_choices
                                                        {
                                                            let is_sel = template_id.as_deref()
                                                                == Some(tid.as_str());
                                                            let label = if *has_img {
                                                                format!("■ {tname} 🖼")
                                                            } else {
                                                                format!("■ {tname}")
                                                            };
                                                            let col = egui::Color32::from_rgb(
                                                                rgb[0], rgb[1], rgb[2],
                                                            );
                                                            if ui
                                                                .selectable_label(
                                                                    is_sel,
                                                                    egui::RichText::new(label)
                                                                        .color(col),
                                                                )
                                                                .clicked()
                                                            {
                                                                set_group_template = Some((
                                                                    item.id,
                                                                    Some(tid.clone()),
                                                                ));
                                                                ui.close();
                                                            }
                                                        }
                                                    },
                                                )
                                                .response
                                                .on_hover_text(&template_tooltip);
                                            }
                                        },
                                    );
                                });

                                if clicked_remove {
                                    remove_id = Some(item.id);
                                } else if clicked_collapse {
                                    toggle_collapse_id = Some(item.id);
                                } else if clicked_edit || (!is_editing && response.double_clicked())
                                {
                                    start_rename_group = Some((item.id, item.title.clone()));
                                }
                                ui.add_space(4.0);
                            }
                            PlaylistItemKind::Song { .. }
                            | PlaylistItemKind::ContentModule { .. } => {
                                playable_number += 1;
                                if current_group_collapsed {
                                    continue;
                                }

                                let is_active = active_id == Some(item.id);
                                let icon = match item.kind {
                                    PlaylistItemKind::Song { .. } => "list-music",
                                    PlaylistItemKind::ContentModule { .. } => "layout-grid",
                                    PlaylistItemKind::GroupHeader { .. } => unreachable!(),
                                };
                                let indent = if in_group { 14.0 } else { 0.0 };
                                let row_width = ui.available_width();
                                let (full_rect, response) = ui.allocate_exact_size(
                                    egui::vec2(row_width, 34.0),
                                    egui::Sense::click_and_drag(),
                                );
                                let rect = egui::Rect::from_min_max(
                                    egui::pos2(full_rect.left() + indent, full_rect.top()),
                                    full_rect.max,
                                );
                                let fill = if is_active {
                                    theme.selection_fill
                                } else if response.hovered() {
                                    theme.hover_fill
                                } else {
                                    theme.worksheet_fill
                                };
                                ui.painter().rect_filled(rect, 4.0, fill);
                                ui.painter().rect_stroke(
                                    rect,
                                    4.0,
                                    egui::Stroke::new(
                                        1.0,
                                        if is_active || response.hovered() {
                                            theme.accent
                                        } else {
                                            theme.border
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if response.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }

                                if response.drag_started() {
                                    egui::DragAndDrop::set_payload(
                                        ui.ctx(),
                                        SidebarDragPayload::PlaylistReorder(index),
                                    );
                                }
                                if response.hovered()
                                    && ui.input(|input| input.pointer.any_released())
                                {
                                    if let Some(payload) =
                                        egui::DragAndDrop::payload::<SidebarDragPayload>(ui.ctx())
                                    {
                                        if let SidebarDragPayload::PlaylistReorder(from) = *payload
                                        {
                                            reorder_pair = Some((from, index));
                                        }
                                    }
                                }

                                let mut clicked_remove = false;
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(egui::vec2(8.0, 2.0)))
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                child.horizontal_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new("⋮").small().color(theme.text_muted),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("{playable_number}."))
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                    ui.add(icon_image(icon, 15.0, theme.accent));
                                    let mut text = egui::RichText::new(&item.title)
                                        .color(theme.text_primary);
                                    if is_active {
                                        text = text.strong();
                                    }
                                    ui.add(egui::Label::new(text).truncate().selectable(false));

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::image(icon_image(
                                                        "x",
                                                        13.0,
                                                        theme.text_muted,
                                                    ))
                                                    .frame_when_inactive(false),
                                                )
                                                .clicked()
                                            {
                                                clicked_remove = true;
                                            }
                                        },
                                    );
                                });

                                if clicked_remove {
                                    remove_id = Some(item.id);
                                } else if activate_on_click
                                    && (response.clicked() || response.double_clicked())
                                {
                                    activate_id = Some(item.id);
                                }
                                ui.add_space(4.0);
                            }
                        }
                    }
                });
        });

        if let Some(payload) = drop_zone.1 {
            drop_payload = Some((*payload).clone());
        }

        if cancel_rename_group {
            self.editing_playlist_group_id = None;
            self.editing_playlist_group_text.clear();
        } else if let Some((id, new_title)) = commit_rename_group {
            self.rename_playlist_group_header(id, &new_title);
            self.editing_playlist_group_id = None;
            self.editing_playlist_group_text.clear();
        } else if let Some((id, current_title)) = start_rename_group {
            self.editing_playlist_group_id = Some(id);
            self.editing_playlist_group_text = current_title;
        }

        if let Some((group_id, tpl_id)) = set_group_template {
            self.set_playlist_group_template(group_id, tpl_id);
        }

        if let Some(id) = toggle_collapse_id {
            self.toggle_playlist_group_collapsed(id);
        }

        if let Some((from, to)) = reorder_pair {
            self.reorder_playlist_item(from, to);
        } else if let Some(payload) = drop_payload {
            match payload {
                SidebarDragPayload::Song {
                    path,
                    title,
                    language,
                } => self.add_song_to_playlist(path, title, language),
                SidebarDragPayload::Module {
                    module_id,
                    kind: PluginKind::Content,
                    ..
                } => self.add_content_module_to_playlist(module_id),
                SidebarDragPayload::PlaylistReorder(from) => {
                    let last = self.playlist_items.len().saturating_sub(1);
                    self.reorder_playlist_item(from, last);
                }
                _ => {}
            }
        }

        if let Some(id) = remove_id {
            self.playlist_items.retain(|item| item.id != id);
            if self.active_playlist_item_id == Some(id) {
                self.active_playlist_item_id = None;
            }
            if self.editing_playlist_group_id == Some(id) {
                self.editing_playlist_group_id = None;
                self.editing_playlist_group_text.clear();
            }
            self.mark_session_dirty_and_sync();
            self.refresh_active_item_background();
        } else if let Some(id) = activate_id {
            self.activate_playlist_item(id);
        }
    }

    fn draw_live_slides_strip(&mut self, ui: &mut egui::Ui) {
        let sections = self.live_state.sections.clone();
        if sections.is_empty() {
            return;
        }
        let theme = self.theme.clone();
        let active_idx = self.live_state.current_section_index;
        let slide_heading = self.i18n.t("live-slide");

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(slide_heading).strong().size(14.0));
            ui.label(
                egui::RichText::new(format!("({})", sections.len()))
                    .small()
                    .color(theme.text_muted),
            );
        });
        ui.add_space(6.0);

        let select_idx = draw_live_slide_cards_grid(ui, &theme, &sections, active_idx).0;
        if let Some(idx) = select_idx {
            self.live_select_section(idx);
        }
    }

    fn draw_live_queue_banner(&mut self, ui: &mut egui::Ui) {
        let proposals = self
            .live_server
            .as_ref()
            .map(|server| server.queue_proposals())
            .unwrap_or_default();
        if proposals.is_empty() {
            return;
        }
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();
        let mut accept: Option<(String, String)> = None;
        let mut dismiss: Option<String> = None;

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.accent))
            .corner_radius(5.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new(i18n.t("live-queue-title"))
                        .small()
                        .strong()
                        .color(theme.accent),
                );
                for proposal in &proposals {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&proposal.title).strong());
                        if !proposal.requested_by.is_empty() {
                            ui.label(
                                egui::RichText::new(&proposal.requested_by)
                                    .small()
                                    .color(theme.text_muted),
                            );
                        }
                        if ui.small_button(i18n.t("live-queue-accept")).clicked() {
                            accept = Some((proposal.id.clone(), proposal.song_id.clone()));
                        }
                        if ui.small_button(i18n.t("live-queue-dismiss")).clicked() {
                            dismiss = Some(proposal.id.clone());
                        }
                    });
                }
            });
        ui.add_space(10.0);

        if let Some((proposal_id, song_id)) = accept {
            self.accept_queue_proposal(&proposal_id, &song_id);
        } else if let Some(proposal_id) = dismiss {
            self.dismiss_queue_proposal(&proposal_id);
        }
    }

    pub(crate) fn draw_overlay_channel_panel(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();
        let chat_plugin_enabled = self.is_team_chat_enabled();

        if self.overlay_panel_collapsed {
            let active_count = self.overlay_channel.iter().filter(|item| item.active).count();
            let avail_h = ui.available_height().max(120.0);
            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(30.0), avail_h),
                egui::Sense::click(),
            );
            let fill = if resp.hovered() {
                theme.hover_fill
            } else {
                theme.panel_fill
            };
            ui.painter().rect_filled(rect, 6.0, fill);
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(
                    1.0,
                    if resp.hovered() {
                        theme.accent
                    } else {
                        theme.border
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(4.0))
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            child.add_space(6.0);
            child.label(egui::RichText::new("«").strong());
            child.add_space(8.0);
            child.add(icon_image("presentation", 16.0, theme.accent));
            if active_count > 0 {
                child.add_space(4.0);
                child.label(
                    egui::RichText::new(active_count.to_string())
                        .small()
                        .strong()
                        .color(theme.accent),
                );
            }
            if chat_plugin_enabled {
                let participant_count = self.current_chat_snapshot().participants.len();
                child.add_space(12.0);
                child.add(icon_image("globe", 15.0, theme.text_muted));
                if participant_count > 0 {
                    child.add_space(2.0);
                    child.label(
                        egui::RichText::new(participant_count.to_string())
                            .small()
                            .color(theme.text_muted),
                    );
                }
            }
            if resp
                .on_hover_text(i18n.t("live-overlay-channel-expand"))
                .clicked()
            {
                self.overlay_panel_collapsed = false;
            }
            return;
        }

        let panel_width = ui.available_width().max(160.0);
        let total_height = ui.available_height().max(240.0);

        if !chat_plugin_enabled {
            self.draw_overlay_channel_section(ui, panel_width, total_height);
            return;
        }

        // Split right column vertically with a draggable horizontal divider (same behavior as Songs/Modules)
        let splitter_height = 10.0;
        let usable_height = (total_height - splitter_height).max(200.0);
        let min_top = 120.0_f32.min(usable_height * 0.45);
        let min_bottom = 180.0_f32.min(usable_height * 0.55);
        let top_height = (usable_height * self.right_panel_split_ratio)
            .clamp(min_top, (usable_height - min_bottom).max(min_top));
        let bottom_height = (usable_height - top_height).max(min_bottom);

        ui.allocate_ui(egui::vec2(panel_width, top_height), |ui| {
            ui.set_max_width(panel_width);
            ui.set_min_height(top_height);
            ui.set_max_height(top_height);
            self.draw_overlay_channel_section(ui, panel_width, top_height);
        });

        let (splitter_rect, splitter_resp) = ui.allocate_exact_size(
            egui::vec2(panel_width, splitter_height),
            egui::Sense::drag(),
        );
        if splitter_resp.hovered() || splitter_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if splitter_resp.dragged() {
            let delta_y = splitter_resp.drag_delta().y;
            self.right_panel_split_ratio =
                (self.right_panel_split_ratio + delta_y / usable_height).clamp(0.20, 0.75);
        }
        let line_color = if splitter_resp.hovered() || splitter_resp.dragged() {
            theme.accent
        } else {
            theme.border
        };
        ui.painter().hline(
            splitter_rect.x_range(),
            splitter_rect.center().y,
            egui::Stroke::new(2.0, line_color),
        );
        let grip = egui::Rect::from_center_size(splitter_rect.center(), egui::vec2(36.0, 4.0));
        ui.painter().rect_filled(grip, 2.0, line_color);

        ui.allocate_ui(egui::vec2(panel_width, bottom_height), |ui| {
            ui.set_max_width(panel_width);
            ui.set_min_height(bottom_height);
            ui.set_max_height(bottom_height);
            self.draw_team_chat_section(ui, panel_width, bottom_height);
        });
    }

    fn draw_overlay_channel_section(
        &mut self,
        ui: &mut egui::Ui,
        panel_width: f32,
        section_height: f32,
    ) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();

        ui.horizontal(|ui| {
            ui.set_max_width(panel_width);
            ui.label(
                egui::RichText::new(i18n.t("live-overlay-channel-title"))
                    .strong()
                    .size(15.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("»")
                    .on_hover_text(i18n.t("live-overlay-channel-collapse"))
                    .clicked()
                {
                    self.overlay_panel_collapsed = true;
                }
            });
        });
        ui.add_space(6.0);

        let is_dragging_addon = egui::DragAndDrop::payload::<SidebarDragPayload>(ui.ctx())
            .is_some_and(|payload| {
                matches!(
                    *payload,
                    SidebarDragPayload::Module {
                        kind: PluginKind::DisplayAddon,
                        ..
                    }
                )
            });

        let dropzone_inner_h = (section_height - 54.0).max(76.0);

        // Keep frame stroke width constant (1.0) so dragging never changes layout dimensions;
        // draw the thicker drag highlight border with `StrokeKind::Inside` afterward.
        let frame = egui::Frame::new()
            .fill(if is_dragging_addon {
                theme.selection_fill
            } else {
                theme.worksheet_fill
            })
            .stroke(egui::Stroke::new(
                1.0,
                if is_dragging_addon {
                    theme.accent
                } else {
                    theme.border
                },
            ))
            .corner_radius(6.0)
            .inner_margin(10.0);

        let mut toggle_id: Option<usize> = None;
        let mut commit_id: Option<usize> = None;
        let mut remove_id: Option<usize> = None;
        let mut dropped_addon: Option<String> = None;
        let show_tooltip = i18n.t("live-overlay-show-tooltip");
        let hide_tooltip = i18n.t("live-overlay-hide-tooltip");
        let update_label = i18n.t("live-overlay-update");
        let update_tooltip = i18n.t("live-overlay-update-tooltip");

        let preset_meta: Vec<(String, String, bool)> = self
            .modules
            .iter()
            .map(|m| {
                (
                    m.preset.id.clone(),
                    m.preset.name.clone(),
                    m.preset.allow_live_text_override,
                )
            })
            .collect();

        let drop_zone = ui.dnd_drop_zone::<SidebarDragPayload, _>(frame, |ui| {
            let dropzone_inner_w = ui.available_width().max(100.0);
            ui.set_width(dropzone_inner_w);
            ui.set_max_width(dropzone_inner_w);
            ui.set_min_height(dropzone_inner_h);
            ui.set_max_height(dropzone_inner_h);

            if self.overlay_channel.is_empty() {
                ui.add_space((dropzone_inner_h * 0.22).min(24.0));
                ui.vertical_centered(|ui| {
                    ui.add(icon_image(
                        "presentation",
                        22.0,
                        if is_dragging_addon {
                            theme.accent
                        } else {
                            theme.text_muted
                        },
                    ));
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(i18n.t("live-overlay-channel-empty"))
                            .small()
                            .color(if is_dragging_addon {
                                theme.accent
                            } else {
                                theme.text_muted
                            }),
                    );
                });
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("live_overlay_channel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(dropzone_inner_w);
                    for item in &mut self.overlay_channel {
                        let (name, allow_override) = preset_meta
                            .iter()
                            .find(|(id, _, _)| id == &item.module_id)
                            .map(|(_, name, allow)| (name.clone(), *allow))
                            .unwrap_or_else(|| (i18n.t("module-untitled"), false));

                        let has_pending_edit = item.active && item.draft_text != item.live_text;

                        egui::Frame::new()
                            .fill(if item.active {
                                theme.selection_fill
                            } else {
                                theme.panel_fill
                            })
                            .stroke(egui::Stroke::new(
                                1.0,
                                if item.active {
                                    theme.accent
                                } else {
                                    theme.border
                                },
                            ))
                            .corner_radius(5.0)
                            .inner_margin(6.0)
                            .show(ui, |ui| {
                                let card_w = (dropzone_inner_w - 20.0).max(88.0);
                                ui.set_width(card_w);
                                ui.set_max_width(card_w);
                                ui.horizontal(|ui| {
                                    let eye_icon = if item.active { "eye" } else { "eye-off" };
                                    let eye_tint = if item.active {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    };
                                    let eye_tip = if item.active {
                                        &hide_tooltip
                                    } else {
                                        &show_tooltip
                                    };
                                    let eye_resp = ui
                                        .add(
                                            egui::Button::image(icon_image(
                                                eye_icon, 16.0, eye_tint,
                                            ))
                                            .selected(item.active)
                                            .small(),
                                        )
                                        .on_hover_text(eye_tip);
                                    if eye_resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if eye_resp.clicked() {
                                        toggle_id = Some(item.id);
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&name).strong(),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::image(icon_image(
                                                        "x",
                                                        13.0,
                                                        theme.text_muted,
                                                    ))
                                                    .frame_when_inactive(false),
                                                )
                                                .clicked()
                                            {
                                                remove_id = Some(item.id);
                                            }
                                        },
                                    );
                                });

                                // Minimalist draft text override ONLY when explicitly enabled in the preset.
                                // Edits stay local until the technician clicks Update (or shows the overlay),
                                // so the audience never watches live typing.
                                if allow_override {
                                    ui.add_space(4.0);
                                    let edit_resp = ui.add(
                                        egui::TextEdit::singleline(&mut item.draft_text)
                                            .hint_text(i18n.t("live-overlay-text-hint"))
                                            .desired_width(card_w),
                                    );
                                    let submitted_enter = item.active
                                        && edit_resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if submitted_enter && item.draft_text != item.live_text {
                                        commit_id = Some(item.id);
                                    }
                                    if has_pending_edit {
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            let btn = ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new(&update_label)
                                                            .small()
                                                            .strong()
                                                            .color(theme.accent),
                                                    )
                                                    .fill(theme.panel_fill)
                                                    .stroke(egui::Stroke::new(1.0, theme.accent)),
                                                )
                                                .on_hover_text(&update_tooltip);
                                            if btn.hovered() {
                                                ui.ctx()
                                                    .set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if btn.clicked() {
                                                commit_id = Some(item.id);
                                            }
                                        });
                                    }
                                }
                            });
                        ui.add_space(6.0);
                    }
                });
        });

        // Paint a crisp inside highlight border while dragging an addon without altering layout size.
        if is_dragging_addon {
            ui.painter().rect_stroke(
                drop_zone.0.response.rect,
                6.0,
                egui::Stroke::new(2.0, theme.accent),
                egui::StrokeKind::Inside,
            );
        }

        if let Some(payload) = drop_zone.1 {
            if let SidebarDragPayload::Module {
                module_id,
                kind: PluginKind::DisplayAddon,
                ..
            } = &*payload
            {
                dropped_addon = Some(module_id.clone());
            }
        } else if drop_zone.0.response.hovered()
            && ui.input(|input| input.pointer.any_released())
        {
            if let Some(payload) = egui::DragAndDrop::take_payload::<SidebarDragPayload>(ui.ctx()) {
                if let SidebarDragPayload::Module {
                    module_id,
                    kind: PluginKind::DisplayAddon,
                    ..
                } = &*payload
                {
                    dropped_addon = Some(module_id.clone());
                }
            }
        }

        if let Some(module_id) = dropped_addon {
            self.add_addon_module_to_overlay_channel(module_id);
        }
        if let Some(id) = remove_id {
            self.remove_overlay_item(id);
        } else if let Some(id) = toggle_id {
            self.toggle_overlay_item(id);
        } else if let Some(id) = commit_id {
            self.commit_overlay_draft_text(id);
        }
    }

    fn draw_team_chat_section(
        &mut self,
        ui: &mut egui::Ui,
        panel_width: f32,
        section_height: f32,
    ) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();
        let snapshot = self.current_chat_snapshot();

        let actions = draw_team_chat_section_contents(
            ui,
            &theme,
            &i18n,
            &snapshot,
            &mut self.chat_recipient,
            &mut self.chat_input,
            self.chat_error.as_deref(),
            panel_width,
            section_height,
        );

        if actions.toggle_pause {
            self.toggle_chat_paused();
        }
        if let Some((uid, muted)) = actions.mute_change {
            self.set_chat_user_muted(&uid, muted);
        }
        if actions.send_clicked {
            self.send_regie_chat_message();
        }
    }

    pub(crate) fn draw_status_bar(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let i18n = self.i18n.clone();
        let status = if self.is_dirty {
            i18n.t_one("status-unsaved-changes", "status", &self.status_message)
        } else {
            self.status_message.clone()
        };
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, theme.ribbon_fill);

        let mut start_server = false;
        let mut stop_server = false;
        let mut open_server_settings = false;
        let mut copied_url: Option<String> = None;

        let server_label = match &self.live_server {
            Some(server) => i18n.t_one(
                "status-bar-server-on",
                "addr",
                server.bound_addr().to_string(),
            ),
            None => i18n.t("status-bar-server-off"),
        };
        let is_running = self.live_server.is_some();
        let urls = self
            .settings
            .server_config
            .client_urls_with_network(&self.local_network);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(status).color(theme.text_muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let zoom_pct = (ui.ctx().zoom_factor() * 100.0).round() as u32;
                ui.label(format!("Zoom {zoom_pct}%"));
                ui.separator();

                let server_btn = ui.add(
                    egui::Button::new(
                        egui::RichText::new(&server_label)
                            .small()
                            .color(if is_running {
                                theme.accent
                            } else {
                                theme.text_muted
                            }),
                    )
                    .frame(false),
                );
                egui::Popup::menu(&server_btn).show(|ui| {
                    ui.set_min_width(240.0);
                    if is_running {
                        if ui.button(i18n.t("settings-server-stop")).clicked() {
                            stop_server = true;
                            ui.close();
                        }
                    } else if ui.button(i18n.t("settings-server-start")).clicked() {
                        start_server = true;
                        ui.close();
                    }
                    if ui.button(i18n.t("live-open-server-settings")).clicked() {
                        open_server_settings = true;
                        ui.close();
                    }
                    ui.separator();
                    let copy_label = i18n.t("settings-server-copy-url");
                    for (label, url) in [
                        (i18n.t("settings-display-role-audience"), &urls.audience),
                        (i18n.t("settings-display-role-musician"), &urls.musician),
                        (i18n.t("settings-display-role-teleprompter"), &urls.prompter),
                        (i18n.t("settings-display-role-stream"), &urls.stream),
                    ] {
                        if ui.button(format!("{copy_label}: {label}")).clicked() {
                            ui.ctx().copy_text(url.clone());
                            copied_url = Some(url.clone());
                            ui.close();
                        }
                    }
                });

                ui.separator();
                ui.label(i18n.t("status-format"));
                ui.separator();
                ui.label(i18n.t("status-bpm"));
                ui.separator();
                ui.label(i18n.t("status-key"));
            });
        });

        if start_server {
            self.start_live_server();
        } else if stop_server {
            self.stop_live_server();
        } else if open_server_settings {
            self.active_settings_section = SettingsSection::DisplaySetup;
            self.open_backstage(BackstageTab::Options);
        } else if let Some(url) = copied_url {
            self.status_message = format!("{}: {url}", i18n.t("status-url-copied"));
        }
    }
}

/// Renders live song slides in a scrollable, responsive multi-column grid of uniform-height cards.
/// Returns `(clicked_index, rendered_card_rects)`.
fn draw_live_slide_cards_grid(
    ui: &mut egui::Ui,
    theme: &ThemeConfig,
    sections: &[LiveSectionSummary],
    active_idx: Option<usize>,
) -> (Option<usize>, Vec<egui::Rect>) {
    let mut select_idx = None;
    let mut card_rects = Vec::with_capacity(sections.len());

    let max_preview_lines = sections
        .iter()
        .map(|s| s.lines.len())
        .max()
        .unwrap_or(3)
        .clamp(3, 6);
    let card_h = 34.0 + (max_preview_lines as f32) * 19.0;
    let spacing = 8.0_f32;

    egui::ScrollArea::vertical()
        .id_salt("live_clean_slides")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = (ui.available_width() - 12.0).max(200.0);
            let columns = ((avail_w + spacing) / 220.0).floor().max(1.0) as usize;
            let card_w = ((avail_w - spacing * (columns.saturating_sub(1) as f32))
                / columns as f32)
                .max(160.0);

            egui::Grid::new("live_slide_cards_grid")
                .num_columns(columns)
                .spacing([spacing, spacing])
                .show(ui, |ui| {
                    for (idx, section) in sections.iter().enumerate() {
                        let is_active = active_idx == Some(idx);
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(card_w, card_h),
                            egui::Sense::click(),
                        );
                        card_rects.push(rect);

                        let fill = if is_active {
                            theme.selection_fill
                        } else if resp.hovered() {
                            theme.hover_fill
                        } else {
                            theme.panel_fill
                        };
                        ui.painter().rect_filled(rect, 5.0, fill);
                        ui.painter().rect_stroke(
                            rect,
                            5.0,
                            egui::Stroke::new(
                                if is_active { 1.5 } else { 1.0 },
                                if is_active || resp.hovered() {
                                    theme.accent
                                } else {
                                    theme.border
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }

                        let inner_rect = rect.shrink(8.0);
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner_rect)
                                .layout(egui::Layout::top_down(egui::Align::LEFT)),
                        );
                        child.set_clip_rect(inner_rect);
                        child.spacing_mut().item_spacing.y = 2.0;
                        child.add(
                            egui::Label::new(
                                egui::RichText::new(&section.label)
                                    .small()
                                    .strong()
                                    .color(theme.accent),
                            )
                            .truncate()
                            .selectable(false),
                        );
                        for line in section.lines.iter().take(max_preview_lines) {
                            child.add(
                                egui::Label::new(
                                    egui::RichText::new(line).color(theme.text_primary),
                                )
                                .truncate()
                                .selectable(false),
                            );
                        }
                        if section.lines.len() > max_preview_lines {
                            child.add(
                                egui::Label::new(
                                    egui::RichText::new("…")
                                        .small()
                                        .color(theme.text_muted),
                                )
                                .selectable(false),
                            );
                        }

                        if resp.clicked() {
                            select_idx = Some(idx);
                        }
                        if (idx + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
        });

    (select_idx, card_rects)
}

#[derive(Default)]
struct TeamChatActions {
    toggle_pause: bool,
    mute_change: Option<(String, bool)>,
    send_clicked: bool,
}

#[allow(clippy::too_many_arguments)]
fn draw_team_chat_section_contents(
    ui: &mut egui::Ui,
    theme: &ThemeConfig,
    i18n: &I18n,
    snapshot: &ChatClientSnapshot,
    chat_recipient: &mut ChatRecipient,
    chat_input: &mut String,
    chat_error: Option<&str>,
    panel_width: f32,
    section_height: f32,
) -> TeamChatActions {
    let mut actions = TeamChatActions::default();
    let frame_inner_w = (panel_width - 18.0).max(120.0);

    // Header: Team-Chat title + global pause toggle
    ui.horizontal(|ui| {
        ui.set_max_width(panel_width);
        let online_count = snapshot.participants.len();
        let title = if online_count > 0 {
            format!("{} ({online_count})", i18n.t("live-chat-title"))
        } else {
            i18n.t("live-chat-title")
        };
        ui.label(egui::RichText::new(title).strong().size(15.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pause_label = if snapshot.chat_enabled {
                i18n.t("live-chat-pause")
            } else {
                i18n.t("live-chat-resume")
            };
            if ui
                .selectable_label(!snapshot.chat_enabled, pause_label)
                .clicked()
            {
                actions.toggle_pause = true;
            }
        });
    });

    if !snapshot.chat_enabled {
        ui.label(
            egui::RichText::new(i18n.t("live-chat-paused-banner"))
                .small()
                .color(theme.danger),
        );
    }
    ui.add_space(4.0);

    // Connected logical participants (compact, bounded height & width)
    let participants_max_h = (section_height * 0.24).clamp(48.0, 96.0);
    egui::Frame::new()
        .fill(theme.panel_fill)
        .stroke(egui::Stroke::new(1.0, theme.border))
        .corner_radius(5.0)
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.set_min_width(frame_inner_w);
            ui.set_max_width(frame_inner_w);
            ui.label(
                egui::RichText::new(i18n.t("live-chat-participants"))
                    .small()
                    .strong()
                    .color(theme.accent),
            );
            ui.add_space(2.0);
            if snapshot.participants.is_empty() {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(i18n.t("live-chat-no-participants"))
                            .small()
                            .color(theme.text_muted),
                    )
                    .wrap(),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("live_chat_participants_scroll")
                    .max_height(participants_max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_max_width(frame_inner_w);
                        for participant in &snapshot.participants {
                            ui.horizontal(|ui| {
                                ui.set_max_width(frame_inner_w);
                                let session_suffix = if participant.active_sessions > 1 {
                                    format!(" ({})", participant.active_sessions)
                                } else {
                                    String::new()
                                };
                                let label = if participant.role == ChatRole::Teleprompter {
                                    format!(
                                        "{}{session_suffix} ({})",
                                        participant.display_name,
                                        i18n.t("live-chat-read-only")
                                    )
                                } else {
                                    format!("{}{session_suffix}", participant.display_name)
                                };
                                if participant.role == ChatRole::Musician {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let btn_label = if participant.muted {
                                                i18n.t("live-chat-unmute")
                                            } else {
                                                i18n.t("live-chat-mute")
                                            };
                                            if ui
                                                .selectable_label(participant.muted, btn_label)
                                                .clicked()
                                            {
                                                actions.mute_change = Some((
                                                    participant.user_id.clone(),
                                                    !participant.muted,
                                                ));
                                            }
                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&label)
                                                                .small()
                                                                .color(if participant.muted {
                                                                    theme.text_muted
                                                                } else {
                                                                    theme.text_primary
                                                                }),
                                                        )
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                        },
                                    );
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&label)
                                                .small()
                                                .color(theme.text_primary),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                        }
                    });
            }
        });

    ui.add_space(6.0);

    // Message history (fills remaining height above composer)
    let composer_reserve = if chat_error.is_some() { 94.0 } else { 76.0 };
    let history_h = (ui.available_height() - composer_reserve).max(70.0);

    egui::Frame::new()
        .fill(theme.worksheet_fill)
        .stroke(egui::Stroke::new(1.0, theme.border))
        .corner_radius(5.0)
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.set_min_width(frame_inner_w);
            ui.set_max_width(frame_inner_w);
            ui.set_min_height(history_h);
            ui.set_max_height(history_h);

            if snapshot.messages.is_empty() {
                ui.label(
                    egui::RichText::new(i18n.t("live-chat-empty"))
                        .small()
                        .color(theme.text_muted),
                );
            } else {
                let all_label = i18n.t("live-chat-recipient-all");
                let prompter_label = i18n.t("plugin-target-teleprompter");
                let regie_name = &snapshot.regie_display_name;
                let msg_inner_w = (frame_inner_w - 22.0).max(90.0);

                egui::ScrollArea::vertical()
                    .id_salt("live_chat_messages_scroll")
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(frame_inner_w);
                        for msg in &snapshot.messages {
                            let route_tag = match &msg.recipient {
                                ChatRecipient::All => format!("[{all_label}]"),
                                ChatRecipient::Regie => format!("[-> {regie_name}]"),
                                ChatRecipient::Teleprompter => {
                                    format!("[-> {prompter_label}]")
                                }
                                ChatRecipient::User(uid) => {
                                    let target_name = snapshot
                                        .participants
                                        .iter()
                                        .find(|p| p.user_id == *uid)
                                        .map(|p| p.display_name.as_str())
                                        .unwrap_or(uid.as_str());
                                    format!("[{} -> {target_name}]", msg.sender_name)
                                }
                            };
                            egui::Frame::new()
                                .fill(if msg.sender_role == ChatRole::Regie {
                                    theme.selection_fill
                                } else {
                                    theme.panel_fill
                                })
                                .stroke(egui::Stroke::new(1.0, theme.border))
                                .corner_radius(4.0)
                                .inner_margin(5.0)
                                .show(ui, |ui| {
                                    ui.set_min_width(msg_inner_w);
                                    ui.set_max_width(msg_inner_w);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(&msg.sender_name).small().strong(),
                                        );
                                        ui.label(
                                            egui::RichText::new(&route_tag)
                                                .small()
                                                .color(theme.accent),
                                        );
                                    });
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&msg.text).small())
                                            .wrap(),
                                    );
                                });
                            ui.add_space(4.0);
                        }
                    });
            }
        });

    ui.add_space(6.0);

    // Composer: recipient dropdown + message input (strictly bounded to panel_width)
    let musicians: Vec<(String, String)> = snapshot
        .participants
        .iter()
        .filter(|p| p.role == ChatRole::Musician)
        .map(|p| (p.user_id.clone(), p.display_name.clone()))
        .collect();

    if let ChatRecipient::User(uid) = chat_recipient {
        if !musicians.iter().any(|(id, _)| id == uid) {
            *chat_recipient = ChatRecipient::All;
        }
    }

    let all_label = i18n.t("live-chat-recipient-all");
    let prompter_label = i18n.t("plugin-target-teleprompter");
    let selected_label = match chat_recipient {
        ChatRecipient::All => all_label.clone(),
        ChatRecipient::Teleprompter => prompter_label.clone(),
        ChatRecipient::Regie => snapshot.regie_display_name.clone(),
        ChatRecipient::User(uid) => musicians
            .iter()
            .find(|(id, _)| id == uid)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| uid.clone()),
    };

    ui.add_enabled_ui(snapshot.chat_enabled, |ui| {
        ui.set_max_width(panel_width);
        ui.horizontal(|ui| {
            ui.set_max_width(panel_width);
            ui.label(
                egui::RichText::new(i18n.t("live-chat-recipient-label"))
                    .small()
                    .color(theme.text_muted),
            );
            let combo_w = (panel_width - 52.0).max(80.0);
            egui::ComboBox::from_id_salt("live_chat_recipient_combo")
                .width(combo_w)
                .truncate()
                .selected_text(&selected_label)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(*chat_recipient == ChatRecipient::All, &all_label)
                        .clicked()
                    {
                        *chat_recipient = ChatRecipient::All;
                    }
                    if ui
                        .selectable_label(
                            *chat_recipient == ChatRecipient::Teleprompter,
                            &prompter_label,
                        )
                        .clicked()
                    {
                        *chat_recipient = ChatRecipient::Teleprompter;
                    }
                    for (uid, name) in &musicians {
                        let is_sel = *chat_recipient == ChatRecipient::User(uid.clone());
                        if ui.selectable_label(is_sel, name).clicked() {
                            *chat_recipient = ChatRecipient::User(uid.clone());
                        }
                    }
                });
        });
        ui.add_space(4.0);
        ui.allocate_ui(egui::vec2(panel_width, 24.0), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let send_btn = ui.small_button(i18n.t("live-chat-send"));
                let input_w = ui.available_width().max(60.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(chat_input)
                        .hint_text(i18n.t("live-chat-input-hint"))
                        .char_limit(CHAT_MAX_MESSAGE_CHARS)
                        .desired_width(input_w),
                );
                let enter =
                    resp.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if send_btn.clicked() || enter {
                    actions.send_clicked = true;
                }
            });
        });
    });

    if let Some(error) = chat_error {
        ui.add(
            egui::Label::new(egui::RichText::new(error).small().color(theme.danger)).wrap(),
        );
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::AppLocale;
    use lyrics_core::chat::{ChatMessage, ParticipantPresence};

    #[test]
    fn team_chat_right_panel_does_not_grow_width() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let theme = ThemeConfig::for_mode(false, None);
        let i18n = I18n::new(AppLocale::De);
        let snapshot = ChatClientSnapshot {
            plugin_enabled: true,
            chat_enabled: true,
            regie_display_name: "Ton-Horst".to_owned(),
            self_user_id: "regie".to_owned(),
            self_display_name: "Ton-Horst".to_owned(),
            self_muted: false,
            participants: vec![
                ParticipantPresence {
                    user_id: "u1".to_owned(),
                    display_name: "Maximilian Gitarre Sehr Langer Name".to_owned(),
                    role: ChatRole::Musician,
                    active_sessions: 2,
                    last_seen_ms: 1000,
                    muted: false,
                },
                ParticipantPresence {
                    user_id: "teleprompter".to_owned(),
                    display_name: "Teleprompter".to_owned(),
                    role: ChatRole::Teleprompter,
                    active_sessions: 1,
                    last_seen_ms: 1000,
                    muted: false,
                },
            ],
            messages: vec![ChatMessage {
                id: "m1".to_owned(),
                sender_id: "u1".to_owned(),
                sender_name: "Maximilian".to_owned(),
                sender_role: ChatRole::Musician,
                recipient: ChatRecipient::Regie,
                text: "Eine sehr lange Nachricht, die sauber umbrechen muss und niemals das rechte Panel verbreitern darf.".to_owned(),
                timestamp_ms: 1000,
                auto_hide_secs: Some(10),
            }],
        };
        let mut recipient = ChatRecipient::User("u1".to_owned());
        let mut chat_input = String::new();
        let mut widths = Vec::new();

        for _ in 0..20 {
            let mut panel_width = 0.0;
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw_input, |ui| {
                let response = egui::Panel::right("live_overlay_panel")
                    .resizable(true)
                    .default_size(290.0)
                    .min_size(230.0)
                    .max_size(520.0)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(theme.sidebar_fill)
                            .stroke(egui::Stroke::new(1.0, theme.border))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                let w = ui.available_width().max(160.0);
                                let h = ui.available_height().max(240.0);
                                draw_team_chat_section_contents(
                                    ui,
                                    &theme,
                                    &i18n,
                                    &snapshot,
                                    &mut recipient,
                                    &mut chat_input,
                                    None,
                                    w,
                                    h,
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
            (widths[19] - widths[0]).abs() < 1.0 && (widths[19] - 290.0).abs() < 2.0,
            "right panel width must remain stable at ~290px instead of growing: {widths:?}"
        );
    }

    #[test]
    fn live_slide_cards_align_uniformly_without_vertical_stagger() {
        let ctx = egui::Context::default();
        let theme = ThemeConfig::for_mode(false, None);
        let sections: Vec<LiveSectionSummary> = (1..=8)
            .map(|n| LiveSectionSummary {
                id: format!("s{n}"),
                label: format!("Slide {n}"),
                section_type: "verse".to_owned(),
                lines: vec![
                    format!("Line 1 of slide {n}"),
                    format!("Line 2 of slide {n}"),
                    format!("Line 3 of slide {n}"),
                ],
            })
            .collect();

        let mut rects = Vec::new();
        for _ in 0..3 {
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 600.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw_input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    rects = draw_live_slide_cards_grid(ui, &theme, &sections, Some(0)).1;
                });
            });
            output.textures_delta.clear();
        }

        assert_eq!(rects.len(), 8);
        // At 1000px width, 4 cards fit in the first row and must share exact top & height.
        let first_top = rects[0].top();
        let first_height = rects[0].height();
        assert!(
            first_height > 70.0 && first_height < 140.0,
            "card height should stay compact: {first_height}"
        );
        for (idx, rect) in rects.iter().take(4).enumerate() {
            assert!(
                (rect.top() - first_top).abs() < 0.5,
                "card {idx} should align on row 0 top ({first_top}), got {}",
                rect.top()
            );
            assert!(
                (rect.height() - first_height).abs() < 0.5,
                "card {idx} should keep uniform height ({first_height}), got {}",
                rect.height()
            );
        }
        // Row 1 starts cleanly below Row 0 with no overlap.
        assert!(
            rects[4].top() >= rects[0].bottom() + 4.0,
            "row 1 should start cleanly below row 0: row0 bottom={}, row1 top={}",
            rects[0].bottom(),
            rects[4].top()
        );
        assert!(
            (rects[4].top() - rects[5].top()).abs() < 0.5,
            "cards on row 1 must share exact top"
        );
    }

    #[test]
    fn overlay_channel_width_stays_constant_while_dragging_addon() {
        let ctx = egui::Context::default();
        let theme = ThemeConfig::light();
        let mut widths = Vec::new();

        for frame_idx in 0..16 {
            let mut panel_w = 0.0;
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 700.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw_input, |ui| {
                if frame_idx >= 4 {
                    egui::DragAndDrop::set_payload(
                        ui.ctx(),
                        SidebarDragPayload::Module {
                            module_id: "m1".to_owned(),
                            name: "Eilmeldung".to_owned(),
                            kind: PluginKind::DisplayAddon,
                        },
                    );
                }
                let resp = egui::Panel::right("test_live_overlay_panel")
                    .resizable(true)
                    .default_size(290.0)
                    .min_size(230.0)
                    .max_size(520.0)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(theme.sidebar_fill)
                            .stroke(egui::Stroke::new(1.0, theme.border))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                let frame = egui::Frame::new()
                                    .fill(theme.worksheet_fill)
                                    .stroke(egui::Stroke::new(1.0, theme.border))
                                    .corner_radius(6.0)
                                    .inner_margin(10.0);
                                let drop_zone =
                                    ui.dnd_drop_zone::<SidebarDragPayload, _>(frame, |ui| {
                                        let inner_w = ui.available_width().max(100.0);
                                        ui.set_width(inner_w);
                                        ui.set_max_width(inner_w);
                                        ui.label("Drop zone");
                                    });
                                if frame_idx >= 4 {
                                    ui.painter().rect_stroke(
                                        drop_zone.0.response.rect,
                                        6.0,
                                        egui::Stroke::new(2.0, theme.accent),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                            });
                    });
                panel_w = resp.response.rect.width();
                egui::CentralPanel::default().show(ui, |_| {});
            });
            output.textures_delta.clear();
            widths.push(panel_w);
        }

        let baseline = widths[3];
        for (i, w) in widths.iter().enumerate().skip(4) {
            assert!(
                (*w - baseline).abs() < 1.0,
                "overlay panel width drifted while dragging on frame {i}: baseline={baseline}, got={w} ({widths:?})"
            );
        }
    }
}
