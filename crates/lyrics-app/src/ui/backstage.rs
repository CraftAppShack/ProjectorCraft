use std::path::PathBuf;

use eframe::egui;
use lyrics_core::export::pdf::PdfFontMode;
use lyrics_core::library::library_display_name;
use lyrics_core::plugin::{
    BUILTIN_EXPORT_AI_LYRICS_ID, BUILTIN_EXPORT_CHORDPRO_ID,
    BUILTIN_EXPORT_CHORDS_OVER_LYRICS_ID, BUILTIN_EXPORT_PDF_ID, BUILTIN_IMPORT_AI_LYRICS_ID,
    BUILTIN_IMPORT_CHORDS_OVER_LYRICS_ID, BUILTIN_IMPORT_LRC_ID, BUILTIN_IMPORT_LYRICSFILE_ID,
    BUILTIN_IMPORT_ONSONG_ID, BUILTIN_IMPORT_SUBTITLES_ID, BUILTIN_IMPORT_ULTRASTAR_ID,
};
use lyrics_core::sbom::core_sbom_components;

use crate::app::{APP_NAME, BackstageTab, ProjectorCraftApp, SettingsSection};
use crate::theme::ThemeConfig;
use crate::time_format::format_local_date;

use super::icons::icon_image;

const BACKSTAGE_RAIL_WIDTH: f32 = 220.0;
const GITHUB_URL: &str = "https://github.com/CraftAppShack/projectorcraft";

impl ProjectorCraftApp {
    pub(crate) fn draw_backstage(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let theme = self.theme.clone();

        if !self.is_native_dialog_open()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|input| input.key_pressed(egui::Key::Escape))
        {
            self.close_backstage();
            return;
        }

        egui::Panel::left("backstage_rail")
            .exact_size(BACKSTAGE_RAIL_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme.backstage_rail_fill))
            .show(ui, |ui| {
                self.draw_backstage_rail(ctx, ui, &theme);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme.window_fill))
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(theme.window_fill)
                    .inner_margin(egui::Margin::symmetric(28, 24))
                    .show(ui, |ui| match self.backstage_tab {
                        BackstageTab::Start => self.draw_backstage_start(ui, &theme),
                        BackstageTab::NewLibrary => self.draw_backstage_new_library(ui, &theme),
                        BackstageTab::Open => self.draw_backstage_open(ui, &theme),
                        BackstageTab::Import => self.draw_backstage_import(ui, &theme),
                        BackstageTab::Export => self.draw_backstage_export(ui, &theme),
                        BackstageTab::Options => self.draw_settings_options_view(ui),
                        BackstageTab::Info => self.draw_backstage_info(ui, &theme),
                    });
            });
    }

    fn draw_backstage_rail(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        theme: &ThemeConfig,
    ) {
        ui.spacing_mut().item_spacing.y = 2.0;

        // Top circular back arrow button
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let tooltip = self.i18n.t("backstage-back-tooltip");
            if draw_back_circle_button(ui, theme).on_hover_text(tooltip).clicked() {
                self.close_backstage();
            }
        });
        ui.add_space(14.0);

        // Primary navigation tabs
        let start_label = self.i18n.t("backstage-tab-start");
        if draw_rail_item(
            ui,
            "home",
            &start_label,
            self.backstage_tab == BackstageTab::Start,
            true,
            theme,
        )
        .clicked()
        {
            self.backstage_tab = BackstageTab::Start;
        }

        let new_label = self.i18n.t("backstage-tab-new");
        if draw_rail_item(
            ui,
            "folder-plus",
            &new_label,
            self.backstage_tab == BackstageTab::NewLibrary,
            true,
            theme,
        )
        .clicked()
        {
            self.new_library_error = None;
            self.backstage_tab = BackstageTab::NewLibrary;
        }

        let open_label = self.i18n.t("backstage-tab-open");
        if draw_rail_item(
            ui,
            "folder-open",
            &open_label,
            self.backstage_tab == BackstageTab::Open,
            true,
            theme,
        )
        .clicked()
        {
            self.backstage_tab = BackstageTab::Open;
        }

        draw_rail_divider(ui, theme);

        // File actions (Save, Save As, Import)
        let can_save =
            self.settings.last_library_path.is_some() || self.current_song_path.is_some();
        let save_label = self.i18n.t("cmd-save");
        if draw_rail_item(ui, "save", &save_label, false, can_save, theme).clicked() && can_save {
            self.save_song(false);
            self.close_backstage();
        }

        let save_as_label = self.i18n.t("cmd-save-as");
        if draw_rail_item(ui, "save-plus", &save_as_label, false, true, theme).clicked() {
            self.save_song(true);
            self.close_backstage();
        }

        let import_label = self.i18n.t("cmd-import");
        if draw_rail_item(
            ui,
            "import",
            &import_label,
            self.backstage_tab == BackstageTab::Import,
            true,
            theme,
        )
        .clicked()
        {
            self.backstage_tab = BackstageTab::Import;
        }

        let export_label = self.i18n.t("cmd-export");
        if draw_rail_item(
            ui,
            "export",
            &export_label,
            self.backstage_tab == BackstageTab::Export,
            true,
            theme,
        )
        .clicked()
        {
            self.backstage_tab = BackstageTab::Export;
        }

        draw_rail_divider(ui, theme);

        let options_label = self.i18n.t("backstage-tab-options");
        if draw_rail_item(
            ui,
            "settings",
            &options_label,
            self.backstage_tab == BackstageTab::Options,
            true,
            theme,
        )
        .clicked()
        {
            self.backstage_tab = BackstageTab::Options;
        }

        // Bottom-pinned Info & Quit
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(12.0);

            let quit_label = self.i18n.t("backstage-tab-quit");
            if draw_rail_item(ui, "log-out", &quit_label, false, true, theme).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }

            let info_label = self.i18n.t("backstage-tab-info");
            if draw_rail_item(
                ui,
                "info",
                &info_label,
                self.backstage_tab == BackstageTab::Info,
                true,
                theme,
            )
            .clicked()
            {
                self.backstage_tab = BackstageTab::Info;
            }

            draw_rail_divider(ui, theme);
        });
    }

    fn draw_backstage_start(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-start-greeting"))
                .size(26.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-start-subtitle"))
                .color(theme.text_muted),
        );
        ui.add_space(18.0);

        // Quick-start action cards (WordCraft / Office style)
        let mut go_new = false;
        let mut trigger_open = false;
        let mut trigger_continue = false;

        let new_card_title = self.i18n.t("backstage-start-card-new-title");
        let new_card_desc = self.i18n.t("backstage-start-card-new-desc");
        let open_card_title = self.i18n.t("backstage-start-card-open-title");
        let open_card_desc = self.i18n.t("backstage-start-card-open-desc");
        let active_library = self.settings.last_library_path.clone();
        let active_song_count = self.library_summaries.len();

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(14.0, 14.0);

            if draw_start_action_card(
                ui,
                "folder-plus",
                &new_card_title,
                &new_card_desc,
                false,
                theme,
            )
            .clicked()
            {
                go_new = true;
            }

            if draw_start_action_card(
                ui,
                "folder-open",
                &open_card_title,
                &open_card_desc,
                false,
                theme,
            )
            .clicked()
            {
                trigger_open = true;
            }

            if let Some(active_path) = active_library.as_deref() {
                let active_name = library_display_name(active_path);
                let active_desc = self
                    .i18n
                    .t_count("backstage-start-card-continue-desc", active_song_count);
                let continue_title = self.i18n.t_one(
                    "backstage-start-card-continue-title",
                    "name",
                    active_name,
                );
                if draw_start_action_card(
                    ui,
                    "presentation",
                    &continue_title,
                    &active_desc,
                    true,
                    theme,
                )
                .clicked()
                {
                    trigger_continue = true;
                }
            }
        });

        if go_new {
            self.new_library_error = None;
            self.backstage_tab = BackstageTab::NewLibrary;
            return;
        }
        if trigger_open {
            self.open_library_folder();
            return;
        }
        if trigger_continue {
            self.close_backstage();
            return;
        }

        ui.add_space(24.0);
        self.draw_recent_libraries_section(ui, theme);
    }

    fn draw_recent_libraries_section(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        let recent_pill_label = self.i18n.t("backstage-recent-pill");
        egui::Frame::new()
            .fill(theme.backstage_rail_active)
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(14, 5))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(recent_pill_label)
                        .strong()
                        .color(theme.backstage_rail_text),
                );
            });

        ui.add_space(10.0);

        let col_name = self.i18n.t("backstage-recent-col-name");
        let col_opened = self.i18n.t("backstage-recent-col-opened");
        let empty_hint = self.i18n.t("backstage-recent-empty");
        let unavailable_badge = self.i18n.t("backstage-recent-unavailable");
        let remove_tooltip = self.i18n.t("backstage-recent-remove-tooltip");
        let active_badge = self.i18n.t("backstage-recent-active-badge");

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&col_name)
                            .small()
                            .color(theme.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(32.0);
                        ui.label(
                            egui::RichText::new(&col_opened)
                                .small()
                                .color(theme.text_muted),
                        );
                    });
                });
                ui.separator();

                let entries = self.settings.recent_libraries.clone();
                if entries.is_empty() {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(&empty_hint).color(theme.text_muted));
                    ui.add_space(10.0);
                    return;
                }

                let active_path = self.settings.last_library_path.clone();
                let mut open_path: Option<PathBuf> = None;
                let mut remove_path: Option<PathBuf> = None;

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for entry in &entries {
                            let exists = entry.path.is_dir();
                            let is_active = active_path.as_ref() == Some(&entry.path);
                            let formatted_date = format_recent_timestamp(&entry.last_opened);

                            let row_width = ui.available_width();
                            let (row_rect, row_response) = ui.allocate_exact_size(
                                egui::vec2(row_width, 52.0),
                                egui::Sense::click(),
                            );

                            if row_response.hovered() {
                                ui.painter().rect_filled(row_rect, 5.0, theme.hover_fill);
                                ui.painter().rect_stroke(
                                    row_rect,
                                    5.0,
                                    egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.55)),
                                    egui::StrokeKind::Inside,
                                );
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            } else if is_active {
                                ui.painter()
                                    .rect_filled(row_rect, 5.0, theme.selection_fill);
                            }

                            let row_clicked = row_response.clicked();
                            let mut remove_clicked = false;

                            let mut child = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(row_rect.shrink2(egui::vec2(8.0, 4.0)))
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            child.horizontal_centered(|ui| {
                                ui.add(icon_image(
                                    "folder-open",
                                    22.0,
                                    if exists {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    },
                                ));
                                ui.add_space(6.0);

                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&entry.name)
                                                    .strong()
                                                    .color(if exists {
                                                        theme.text_primary
                                                    } else {
                                                        theme.text_muted
                                                    }),
                                            )
                                            .selectable(false),
                                        );
                                        if is_active {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!(
                                                        "· {active_badge}"
                                                    ))
                                                    .small()
                                                    .color(theme.accent),
                                                )
                                                .selectable(false),
                                            );
                                        }
                                        if !exists {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!(
                                                        "({unavailable_badge})"
                                                    ))
                                                    .small()
                                                    .color(theme.danger),
                                                )
                                                .selectable(false),
                                            );
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(entry.path.display().to_string())
                                                .small()
                                                .color(theme.text_muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::image(icon_image(
                                                    "x",
                                                    14.0,
                                                    theme.text_muted,
                                                ))
                                                .frame_when_inactive(false),
                                            )
                                            .on_hover_text(&remove_tooltip)
                                            .clicked()
                                        {
                                            remove_clicked = true;
                                        }
                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new(&formatted_date)
                                                .small()
                                                .color(theme.text_muted),
                                        );
                                    },
                                );
                            });

                            if remove_clicked {
                                remove_path = Some(entry.path.clone());
                            } else if row_clicked {
                                open_path = Some(entry.path.clone());
                            }

                            ui.painter().hline(
                                row_rect.x_range(),
                                row_rect.bottom(),
                                egui::Stroke::new(0.5, theme.border),
                            );
                        }
                    });

                if let Some(path) = remove_path {
                    self.remove_recent_library(&path);
                } else if let Some(path) = open_path {
                    self.open_library_at_path(path);
                }
            });
    }

    fn draw_backstage_new_library(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-new-title"))
                .size(24.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-new-subtitle"))
                .color(theme.text_muted),
        );
        ui.add_space(18.0);

        let parent_label = self.i18n.t("backstage-new-parent-label");
        let parent_placeholder = self.i18n.t("backstage-new-parent-placeholder");
        let browse_label = self.i18n.t("backstage-new-browse-button");
        let name_label = self.i18n.t("backstage-new-name-label");
        let name_hint = self.i18n.t("backstage-new-name-hint");
        let preview_label = self.i18n.t("backstage-new-preview-label");
        let scaffold_hint = self.i18n.t("backstage-new-scaffold-hint");
        let create_button = self.i18n.t("backstage-new-create-button");

        let mut pick_parent = false;
        let mut create_clicked = false;

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(20.0)
            .show(ui, |ui| {
                ui.set_max_width(680.0);
                ui.set_width(ui.available_width().min(680.0));

                ui.label(egui::RichText::new(&parent_label).strong());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let parent_text = self
                        .new_library_parent
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| parent_placeholder.clone());
                    egui::Frame::new()
                        .fill(theme.worksheet_fill)
                        .stroke(egui::Stroke::new(1.0, theme.border))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 170.0).max(200.0));
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(parent_text).color(
                                        if self.new_library_parent.is_some() {
                                            theme.text_primary
                                        } else {
                                            theme.text_muted
                                        },
                                    ),
                                )
                                .truncate(),
                            );
                        });
                    if ui
                        .add(egui::Button::image_and_text(
                            icon_image("folder-open", 16.0, theme.text_primary),
                            &browse_label,
                        ))
                        .clicked()
                    {
                        pick_parent = true;
                    }
                });

                ui.add_space(14.0);
                ui.label(egui::RichText::new(&name_label).strong());
                ui.add_space(4.0);
                let name_response = ui.add(
                    egui::TextEdit::singleline(&mut self.new_library_name)
                        .hint_text(&name_hint)
                        .desired_width(360.0),
                );
                if name_response.changed() {
                    self.new_library_error = None;
                }

                let trimmed_name = self.new_library_name.trim();
                let can_create = self.new_library_parent.is_some() && !trimmed_name.is_empty();
                if let Some(parent) = &self.new_library_parent {
                    if !trimmed_name.is_empty() {
                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(&preview_label)
                                .small()
                                .color(theme.text_muted),
                        );
                        let target_preview = parent.join(trimmed_name);
                        ui.label(
                            egui::RichText::new(target_preview.display().to_string())
                                .monospace()
                                .color(theme.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(&scaffold_hint)
                                .small()
                                .color(theme.text_muted),
                        );
                    }
                }

                if let Some(error) = &self.new_library_error {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(error).color(theme.danger));
                }

                ui.add_space(16.0);
                let enter_submit = can_create
                    && name_response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui
                    .add_enabled(
                        can_create,
                        egui::Button::image_and_text(
                            icon_image("folder-plus", 18.0, theme.text_primary),
                            &create_button,
                        )
                        .min_size(egui::vec2(180.0, 34.0)),
                    )
                    .clicked()
                    || enter_submit
                {
                    create_clicked = true;
                }
            });

        if pick_parent {
            self.pick_new_library_parent();
        }
        if create_clicked {
            self.create_new_library();
        }
    }

    fn draw_backstage_open(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-open-title"))
                .size(24.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-open-subtitle"))
                .color(theme.text_muted),
        );
        ui.add_space(16.0);

        let open_folder_label = self.i18n.t("backstage-open-library-button");
        let open_song_label = self.i18n.t("backstage-open-song-button");

        let mut open_library = false;
        let mut open_song = false;

        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::image_and_text(
                        icon_image("folder-open", 18.0, theme.text_primary),
                        &open_folder_label,
                    )
                    .min_size(egui::vec2(210.0, 36.0)),
                )
                .clicked()
            {
                open_library = true;
            }
            ui.add_space(8.0);
            if ui
                .add(
                    egui::Button::image_and_text(
                        icon_image("file-plus", 18.0, theme.text_primary),
                        &open_song_label,
                    )
                    .min_size(egui::vec2(210.0, 36.0)),
                )
                .clicked()
            {
                open_song = true;
            }
        });

        if open_library {
            self.open_library_folder();
            return;
        }
        if open_song {
            self.open_song();
            return;
        }

        ui.add_space(22.0);
        self.draw_recent_libraries_section(ui, theme);
    }

    fn draw_backstage_import(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        egui::ScrollArea::vertical()
            .id_salt("backstage_import_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.draw_backstage_import_contents(ui, theme);
            });
    }

    fn draw_backstage_import_contents(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-import-title"))
                .size(24.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-import-subtitle"))
                .color(theme.text_muted),
        );
        ui.add_space(16.0);

        let has_library = self.settings.last_library_path.is_some();
        let no_library_notice = self.i18n.t("backstage-import-no-library");
        let mut jump_to_new = false;
        let mut jump_to_open = false;

        if let Some(library_path) = self.settings.last_library_path.as_deref() {
            let name = library_display_name(library_path);
            let target_text = self.i18n.t_args(
                "backstage-import-target-library",
                &[
                    ("name", name.as_str().into()),
                    ("path", library_path.display().to_string().into()),
                ],
            );
            egui::Frame::new()
                .fill(theme.panel_fill)
                .stroke(egui::Stroke::new(1.0, theme.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(icon_image("folder-open", 18.0, theme.accent));
                        ui.label(target_text);
                    });
                });
        } else {
            let new_btn = self.i18n.t("backstage-tab-new");
            let open_btn = self.i18n.t("backstage-open-library-button");
            egui::Frame::new()
                .fill(theme.panel_fill)
                .stroke(egui::Stroke::new(1.5, theme.danger))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(&no_library_notice)
                            .strong()
                            .color(theme.danger),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::image_and_text(
                                icon_image("folder-plus", 16.0, theme.text_primary),
                                &new_btn,
                            ))
                            .clicked()
                        {
                            jump_to_new = true;
                        }
                        if ui
                            .add(egui::Button::image_and_text(
                                icon_image("folder-open", 16.0, theme.text_primary),
                                &open_btn,
                            ))
                            .clicked()
                        {
                            jump_to_open = true;
                        }
                    });
                });
        }

        if jump_to_new {
            self.new_library_error = None;
            self.backstage_tab = BackstageTab::NewLibrary;
            return;
        }
        if jump_to_open {
            self.open_library_folder();
            return;
        }

        ui.add_space(16.0);

        let formats_heading = self.i18n.t("backstage-import-formats-heading");
        let extensions_label = self.i18n.t("backstage-import-extensions-label");
        let run_import_label = self.i18n.t("backstage-import-run-button");
        let no_plugins_notice = self.i18n.t("backstage-import-no-plugins");
        let open_plugins_label = self.i18n.t("backstage-import-open-plugins");

        let mut enabled_importers = self.plugin_registry.enabled_importers();
        enabled_importers.sort_by_key(|plugin| self.i18n.plugin_name(plugin.manifest()).to_lowercase());
        let selected_valid = self.selected_import_plugin.as_ref().is_some_and(|id| {
            enabled_importers
                .iter()
                .any(|plugin| plugin.manifest().id == *id)
        });
        if !selected_valid {
            self.selected_import_plugin = enabled_importers
                .first()
                .map(|plugin| plugin.manifest().id.clone());
        }

        let mut run_import = false;
        let mut run_paste_import = false;
        let mut open_plugins_settings = false;
        let paste_heading = self.i18n.t("backstage-import-paste-heading");
        let paste_title_label = self.i18n.t("backstage-import-paste-title-label");
        let paste_title_hint = self.i18n.t("backstage-import-paste-title-hint");
        let paste_text_hint = self.i18n.t("backstage-import-paste-text-hint");
        let paste_run_label = self.i18n.t("backstage-import-paste-run-button");

        ui.label(egui::RichText::new(&formats_heading).strong());
        ui.add_space(8.0);

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_max_width(720.0);
                ui.set_width(ui.available_width().min(720.0));

                if enabled_importers.is_empty() {
                    ui.label(egui::RichText::new(&no_plugins_notice).color(theme.text_muted));
                    ui.add_space(8.0);
                    if ui
                        .add(egui::Button::image_and_text(
                            icon_image("settings", 16.0, theme.text_primary),
                            &open_plugins_label,
                        ))
                        .clicked()
                    {
                        open_plugins_settings = true;
                    }
                    return;
                }

                for importer in &enabled_importers {
                    let manifest = importer.manifest();
                    let plugin_name = self.i18n.plugin_name(manifest);
                    let plugin_description = self.i18n.plugin_description(manifest);
                    let selected = self.selected_import_plugin.as_ref() == Some(&manifest.id);
                    let exts = manifest
                        .file_extensions
                        .iter()
                        .map(|ext| format!(".{ext}"))
                        .collect::<Vec<_>>()
                        .join(", ");

                    let row_width = ui.available_width();
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(row_width, 56.0),
                        egui::Sense::click(),
                    );
                    if selected {
                        ui.painter().rect_filled(
                            rect,
                            5.0,
                            if response.hovered() {
                                theme.hover_fill
                            } else {
                                theme.selection_fill
                            },
                        );
                        ui.painter().rect_stroke(
                            rect,
                            5.0,
                            egui::Stroke::new(1.0, theme.accent),
                            egui::StrokeKind::Inside,
                        );
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, 5.0, theme.hover_fill);
                        ui.painter().rect_stroke(
                            rect,
                            5.0,
                            egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.55)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }

                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(egui::vec2(10.0, 6.0)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    child.horizontal_centered(|ui| {
                        ui.add(icon_image("import", 20.0, theme.accent));
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&plugin_name)
                                        .strong()
                                        .color(theme.text_primary),
                                );
                                if !exts.is_empty() {
                                    ui.label(
                                        egui::RichText::new(format!("({exts})"))
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                }
                            });
                            ui.label(
                                egui::RichText::new(&plugin_description)
                                    .small()
                                    .color(theme.text_muted),
                            );
                        });
                    });

                    if response.clicked() {
                        self.selected_import_plugin = Some(manifest.id.clone());
                    }
                    ui.add_space(6.0);
                }

                let selected_exts = self
                    .selected_import_plugin
                    .as_ref()
                    .and_then(|id| {
                        enabled_importers
                            .iter()
                            .find(|plugin| plugin.manifest().id == *id)
                    })
                    .map(|plugin| {
                        plugin
                            .manifest()
                            .file_extensions
                            .iter()
                            .map(|ext| format!(".{ext}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(10.0);

                if !selected_exts.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{extensions_label}: {selected_exts}"))
                                .small()
                                .color(theme.text_muted),
                        );
                    });
                    ui.add_space(10.0);
                }

                let can_import = has_library && self.selected_import_plugin.is_some();
                let import_button = ui.add_enabled(
                    can_import,
                    egui::Button::image_and_text(
                        icon_image("import", 18.0, theme.text_primary),
                        &run_import_label,
                    )
                    .min_size(egui::vec2(180.0, 34.0)),
                );
                let import_button = if !has_library {
                    import_button.on_disabled_hover_text(&no_library_notice)
                } else {
                    import_button
                };
                if import_button.clicked() {
                    run_import = true;
                }

                let supports_paste = self.selected_import_plugin.as_ref().is_some_and(|id| {
                    matches!(
                        id.as_str(),
                        BUILTIN_IMPORT_CHORDS_OVER_LYRICS_ID
                            | BUILTIN_IMPORT_ONSONG_ID
                            | BUILTIN_IMPORT_AI_LYRICS_ID
                            | BUILTIN_IMPORT_LRC_ID
                            | BUILTIN_IMPORT_LYRICSFILE_ID
                            | BUILTIN_IMPORT_SUBTITLES_ID
                            | BUILTIN_IMPORT_ULTRASTAR_ID
                    )
                });
                if supports_paste {
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(&paste_heading).strong());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(&paste_title_label);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.import_paste_title)
                                .hint_text(&paste_title_hint)
                                .desired_width((ui.available_width() - 12.0).max(180.0)),
                        );
                    });
                    ui.add_space(6.0);
                    let paste_width = (ui.available_width() - 4.0).max(240.0);
                    ui.add(
                        egui::TextEdit::multiline(&mut self.import_paste_text)
                            .font(egui::TextStyle::Monospace)
                            .hint_text(&paste_text_hint)
                            .desired_width(paste_width)
                            .desired_rows(8),
                    );
                    ui.add_space(8.0);
                    let can_paste_import =
                        can_import && !self.import_paste_text.trim().is_empty();
                    let paste_btn = ui.add_enabled(
                        can_paste_import,
                        egui::Button::image_and_text(
                            icon_image("import", 16.0, theme.text_primary),
                            &paste_run_label,
                        )
                        .min_size(egui::vec2(180.0, 32.0)),
                    );
                    if paste_btn.clicked() {
                        run_paste_import = true;
                    }
                }

                if let Some((ok, message)) = &self.last_import_feedback {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(message).color(if *ok {
                        theme.accent
                    } else {
                        theme.danger
                    }));
                }
            });

        if open_plugins_settings {
            self.active_settings_section = SettingsSection::Plugins;
            self.backstage_tab = BackstageTab::Options;
        } else if run_paste_import {
            self.run_pasted_import();
        } else if run_import {
            self.run_selected_import();
        }
    }

    fn draw_backstage_export(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-export-title"))
                .size(24.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(self.i18n.t("backstage-export-subtitle"))
                .color(theme.text_muted),
        );
        ui.add_space(16.0);

        let song_label = self.i18n.t("backstage-export-song-label");
        let active_title = if self.song_title.trim().is_empty() {
            self.i18n.t("song-untitled")
        } else {
            self.song_title.trim().to_owned()
        };
        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_max_width(720.0);
                ui.set_width(ui.available_width().min(720.0));
                ui.horizontal(|ui| {
                    ui.add(icon_image("list-music", 18.0, theme.accent));
                    ui.label(format!("{song_label}: {active_title}"));
                });
            });

        ui.add_space(16.0);

        let formats_heading = self.i18n.t("backstage-export-formats-heading");
        let extensions_label = self.i18n.t("backstage-import-extensions-label");
        let run_export_label = self.i18n.t("backstage-export-run-button");
        let copy_export_label = self.i18n.t("backstage-export-copy-button");
        let no_plugins_notice = self.i18n.t("backstage-export-no-plugins");
        let open_plugins_label = self.i18n.t("backstage-import-open-plugins");
        let pdf_font_label = self.i18n.t("backstage-export-pdf-font-label");
        let pdf_font_prop = self.i18n.t("backstage-export-pdf-font-proportional");
        let pdf_font_mono = self.i18n.t("backstage-export-pdf-font-monospace");
        let pdf_show_chords_label = self.i18n.t("backstage-export-pdf-show-chords");

        let mut enabled_exporters = self.plugin_registry.enabled_exporters();
        enabled_exporters
            .sort_by_key(|plugin| self.i18n.plugin_name(plugin.manifest()).to_lowercase());
        let selected_valid = self.selected_export_plugin.as_ref().is_some_and(|id| {
            enabled_exporters
                .iter()
                .any(|plugin| plugin.manifest().id == *id)
        });
        if !selected_valid {
            self.selected_export_plugin = enabled_exporters
                .first()
                .map(|plugin| plugin.manifest().id.clone());
        }

        let mut run_export = false;
        let mut copy_export = false;
        let mut open_plugins_settings = false;

        ui.label(egui::RichText::new(&formats_heading).strong());
        ui.add_space(8.0);

        egui::ScrollArea::vertical()
            .id_salt("backstage_export_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(6.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_max_width(720.0);
                        ui.set_width(ui.available_width().min(720.0));

                        if enabled_exporters.is_empty() {
                            ui.label(
                                egui::RichText::new(&no_plugins_notice).color(theme.text_muted),
                            );
                            ui.add_space(8.0);
                            if ui
                                .add(egui::Button::image_and_text(
                                    icon_image("settings", 16.0, theme.text_primary),
                                    &open_plugins_label,
                                ))
                                .clicked()
                            {
                                open_plugins_settings = true;
                            }
                            return;
                        }

                        for exporter in &enabled_exporters {
                            let manifest = exporter.manifest();
                            let plugin_name = self.i18n.plugin_name(manifest);
                            let plugin_description = self.i18n.plugin_description(manifest);
                            let selected =
                                self.selected_export_plugin.as_ref() == Some(&manifest.id);
                            let exts = manifest
                                .file_extensions
                                .iter()
                                .map(|ext| format!(".{ext}"))
                                .collect::<Vec<_>>()
                                .join(", ");

                            let row_width = ui.available_width();
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(row_width, 56.0),
                                egui::Sense::click(),
                            );
                            if selected {
                                ui.painter().rect_filled(
                                    rect,
                                    5.0,
                                    if response.hovered() {
                                        theme.hover_fill
                                    } else {
                                        theme.selection_fill
                                    },
                                );
                                ui.painter().rect_stroke(
                                    rect,
                                    5.0,
                                    egui::Stroke::new(1.0, theme.accent),
                                    egui::StrokeKind::Inside,
                                );
                            } else if response.hovered() {
                                ui.painter().rect_filled(rect, 5.0, theme.hover_fill);
                                ui.painter().rect_stroke(
                                    rect,
                                    5.0,
                                    egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.55)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if response.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }

                            let mut child = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(rect.shrink2(egui::vec2(10.0, 6.0)))
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            child.horizontal_centered(|ui| {
                                ui.add(icon_image("export", 20.0, theme.accent));
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&plugin_name)
                                                .strong()
                                                .color(theme.text_primary),
                                        );
                                        if !exts.is_empty() {
                                            ui.label(
                                                egui::RichText::new(format!("({exts})"))
                                                    .small()
                                                    .color(theme.text_muted),
                                            );
                                        }
                                    });
                                    ui.label(
                                        egui::RichText::new(&plugin_description)
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                });
                            });

                            if response.clicked() {
                                self.selected_export_plugin = Some(manifest.id.clone());
                            }
                            ui.add_space(6.0);
                        }

                        let selected_exts = self
                            .selected_export_plugin
                            .as_ref()
                            .and_then(|id| {
                                enabled_exporters
                                    .iter()
                                    .find(|plugin| plugin.manifest().id == *id)
                            })
                            .map(|plugin| {
                                plugin
                                    .manifest()
                                    .file_extensions
                                    .iter()
                                    .map(|ext| format!(".{ext}"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .unwrap_or_default();

                        if self
                            .selected_export_plugin
                            .as_ref()
                            .is_some_and(|id| id.as_str() == BUILTIN_EXPORT_PDF_ID)
                        {
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&pdf_font_label);
                                if ui
                                    .selectable_label(
                                        self.export_pdf_font_mode == PdfFontMode::Proportional,
                                        &pdf_font_prop,
                                    )
                                    .clicked()
                                {
                                    self.export_pdf_font_mode = PdfFontMode::Proportional;
                                }
                                if ui
                                    .selectable_label(
                                        self.export_pdf_font_mode == PdfFontMode::Monospace,
                                        &pdf_font_mono,
                                    )
                                    .clicked()
                                {
                                    self.export_pdf_font_mode = PdfFontMode::Monospace;
                                }
                            });
                            ui.add_space(4.0);
                            ui.checkbox(&mut self.export_pdf_show_chords, &pdf_show_chords_label);
                        }

                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(10.0);

                        if !selected_exts.is_empty() {
                            ui.label(
                                egui::RichText::new(format!("{extensions_label}: {selected_exts}"))
                                    .small()
                                    .color(theme.text_muted),
                            );
                            ui.add_space(10.0);
                        }

                        let supports_clipboard = self.selected_export_plugin.as_ref().is_some_and(|id| {
                            matches!(
                                id.as_str(),
                                BUILTIN_EXPORT_AI_LYRICS_ID
                                    | BUILTIN_EXPORT_CHORDPRO_ID
                                    | BUILTIN_EXPORT_CHORDS_OVER_LYRICS_ID
                            )
                        });

                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    self.selected_export_plugin.is_some(),
                                    egui::Button::image_and_text(
                                        icon_image("export", 18.0, theme.text_primary),
                                        &run_export_label,
                                    )
                                    .min_size(egui::vec2(180.0, 34.0)),
                                )
                                .clicked()
                            {
                                run_export = true;
                            }
                            if supports_clipboard
                                && ui
                                    .add(
                                        egui::Button::image_and_text(
                                            icon_image("copy", 16.0, theme.text_primary),
                                            &copy_export_label,
                                        )
                                        .min_size(egui::vec2(180.0, 34.0)),
                                    )
                                    .clicked()
                            {
                                copy_export = true;
                            }
                        });

                        if let Some((ok, message)) = &self.last_export_feedback {
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new(message).color(if *ok {
                                theme.accent
                            } else {
                                theme.danger
                            }));
                        }
                    });
            });

        if open_plugins_settings {
            self.active_settings_section = SettingsSection::Plugins;
            self.backstage_tab = BackstageTab::Options;
        } else if copy_export {
            self.copy_selected_export_to_clipboard(ui.ctx());
        } else if run_export {
            self.run_selected_export();
        }
    }

    fn draw_backstage_info(&mut self, ui: &mut egui::Ui, theme: &ThemeConfig) {
        let i18n = self.i18n.clone();
        egui::ScrollArea::vertical()
            .id_salt("backstage_info_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(i18n.t("backstage-info-title"))
                        .size(24.0)
                        .strong()
                        .color(theme.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(i18n.t("backstage-info-tagline"))
                        .color(theme.text_muted),
                );
                ui.add_space(18.0);

                let version_label = i18n.t("backstage-info-version-label");
                let license_label = i18n.t("backstage-info-license-label");
                let license_value = i18n.t("backstage-info-license-value");
                let github_label = i18n.t("backstage-info-github-label");
                let library_label = i18n.t("backstage-info-library-label");
                let no_library = i18n.t("backstage-info-no-library");
                let privacy_note = i18n.t("backstage-info-privacy");

                let card_width = ui.available_width().min(860.0);

                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(6.0)
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_max_width(card_width);
                        ui.set_width(card_width);

                        ui.horizontal(|ui| {
                            ui.add(icon_image("info", 24.0, theme.accent));
                            ui.label(egui::RichText::new(APP_NAME).size(20.0).strong());
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(12.0);

                        egui::Grid::new("backstage_info_grid")
                            .num_columns(2)
                            .min_col_width(170.0)
                            .spacing([20.0, 10.0])
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(&version_label).strong());
                                ui.label(env!("CARGO_PKG_VERSION"));
                                ui.end_row();

                                ui.label(egui::RichText::new(&license_label).strong());
                                ui.label(&license_value);
                                ui.end_row();

                                ui.label(egui::RichText::new(&github_label).strong());
                                ui.hyperlink_to(GITHUB_URL, GITHUB_URL);
                                ui.end_row();

                                ui.label(egui::RichText::new(&library_label).strong());
                                if let Some(path) = &self.settings.last_library_path {
                                    let name = library_display_name(path);
                                    let count = self.library_summaries.len();
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{name} ({})",
                                                i18n.t_count("backstage-info-song-count", count)
                                            ))
                                            .strong(),
                                        );
                                        ui.label(
                                            egui::RichText::new(path.display().to_string())
                                                .small()
                                                .color(theme.text_muted),
                                        );
                                    });
                                } else {
                                    ui.label(
                                        egui::RichText::new(&no_library).color(theme.text_muted),
                                    );
                                }
                                ui.end_row();
                            });

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(&privacy_note)
                                .small()
                                .color(theme.text_muted),
                        );
                    });

                ui.add_space(18.0);

                // External Components (SBOM) — read directly from embedded docs/SBOM.md + plugin manifests
                let mut components = core_sbom_components();
                components.extend(self.plugin_registry.all_plugin_sbom_components());
                let total_count = components.len();
                let query = self.info_sbom_search.trim().to_ascii_lowercase();
                let filtered: Vec<_> = components
                    .into_iter()
                    .filter(|item| {
                        query.is_empty()
                            || item.name.to_ascii_lowercase().contains(&query)
                            || item.license.to_ascii_lowercase().contains(&query)
                            || item.category.to_ascii_lowercase().contains(&query)
                            || item.purpose.to_ascii_lowercase().contains(&query)
                            || item
                                .source
                                .as_deref()
                                .is_some_and(|s| s.to_ascii_lowercase().contains(&query))
                    })
                    .collect();

                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(6.0)
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_max_width(card_width);
                        ui.set_width(card_width);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(i18n.t("backstage-info-external-title"))
                                    .size(18.0)
                                    .strong(),
                            );
                            ui.label(
                                egui::RichText::new(format!("({total_count})"))
                                    .small()
                                    .color(theme.text_muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.info_sbom_search)
                                            .hint_text(i18n.t("settings-search-hint"))
                                            .desired_width(200.0),
                                    );
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(i18n.t("backstage-info-external-subtitle"))
                                .small()
                                .color(theme.text_muted),
                        );
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(8.0);

                        let open_url_label = i18n.t("backstage-info-sbom-open-url");
                        let copy_url_label = i18n.t("backstage-info-sbom-copy-url");
                        let copied_prefix = i18n.t("status-url-copied");
                        let mut copied_url: Option<String> = None;

                        egui::Grid::new("backstage_sbom_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([16.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(i18n.t("backstage-info-sbom-col-name"))
                                        .small()
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(i18n.t("backstage-info-sbom-col-version"))
                                        .small()
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(i18n.t("backstage-info-sbom-col-license"))
                                        .small()
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(i18n.t("backstage-info-sbom-col-link"))
                                        .small()
                                        .strong(),
                                );
                                ui.end_row();

                                for item in &filtered {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(&item.name).strong());
                                            if let Some(source) = &item.source {
                                                ui.label(
                                                    egui::RichText::new(format!("[{source}]"))
                                                        .small()
                                                        .color(theme.accent),
                                                );
                                            }
                                        });
                                        if !item.purpose.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&item.purpose)
                                                    .small()
                                                    .color(theme.text_muted),
                                            );
                                        }
                                    });

                                    let version_text = if item.version.is_empty() {
                                        "—"
                                    } else {
                                        &item.version
                                    };
                                    ui.label(egui::RichText::new(version_text).small().monospace());
                                    ui.label(egui::RichText::new(&item.license).small());
                                    if item.url.starts_with("https://")
                                        || item.url.starts_with("http://")
                                    {
                                        let link_resp = ui
                                            .hyperlink_to(
                                                i18n.t("backstage-info-sbom-open-link"),
                                                &item.url,
                                            )
                                            .on_hover_text(&item.url);
                                        link_resp.context_menu(|ui| {
                                            if ui.button(&open_url_label).clicked() {
                                                ui.ctx().open_url(egui::OpenUrl::new_tab(
                                                    &item.url,
                                                ));
                                                ui.close();
                                            }
                                            if ui.button(&copy_url_label).clicked() {
                                                ui.ctx().copy_text(item.url.clone());
                                                copied_url = Some(item.url.clone());
                                                ui.close();
                                            }
                                        });
                                    } else {
                                        ui.label("—");
                                    }
                                    ui.end_row();
                                }
                            });

                        if let Some(url) = copied_url {
                            self.status_message = format!("{copied_prefix}: {url}");
                        }

                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(i18n.t("backstage-info-external-plugins-note"))
                                .small()
                                .color(theme.text_muted),
                        );
                    });
            });
    }
}

fn draw_back_circle_button(ui: &mut egui::Ui, theme: &ThemeConfig) -> egui::Response {
    let size = egui::vec2(34.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .circle_filled(rect.center(), 17.0, theme.backstage_rail_hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().circle_stroke(
        rect.center(),
        16.0,
        egui::Stroke::new(1.5, theme.backstage_rail_text),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.centered_and_justified(|ui| {
        ui.add(icon_image("arrow-left", 18.0, theme.backstage_rail_text));
    });
    response
}

fn draw_rail_item(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    selected: bool,
    enabled: bool,
    theme: &ThemeConfig,
) -> egui::Response {
    let width = ui.available_width();
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 40.0), sense);

    if selected {
        ui.painter()
            .rect_filled(rect, 0.0, theme.backstage_rail_active);
        ui.painter().line_segment(
            [
                egui::pos2(rect.left() + 2.0, rect.top() + 6.0),
                egui::pos2(rect.left() + 2.0, rect.bottom() - 6.0),
            ],
            egui::Stroke::new(3.5, theme.backstage_rail_accent),
        );
    } else if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, 0.0, theme.backstage_rail_hover);
    }
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let fg = if enabled {
        theme.backstage_rail_text
    } else {
        theme.backstage_rail_text_muted
    };

    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(18.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.horizontal_centered(|ui| {
        ui.add(icon_image(icon, 18.0, fg));
        ui.add_space(10.0);
        let mut text = egui::RichText::new(label).size(14.0).color(fg);
        if selected {
            text = text.strong();
        }
        ui.add(egui::Label::new(text).selectable(false));
    });

    response
}

fn draw_rail_divider(ui: &mut egui::Ui, theme: &ThemeConfig) {
    ui.add_space(6.0);
    let rect = ui.available_rect_before_wrap();
    let y = rect.top();
    ui.painter().hline(
        (rect.left() + 16.0)..=(rect.right() - 16.0),
        y,
        egui::Stroke::new(1.0, theme.backstage_rail_border),
    );
    ui.add_space(7.0);
}

fn draw_start_action_card(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    description: &str,
    highlighted: bool,
    theme: &ThemeConfig,
) -> egui::Response {
    let size = egui::vec2(210.0, 126.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fill = if response.hovered() {
        theme.hover_fill
    } else if highlighted {
        theme.selection_fill
    } else {
        theme.panel_fill
    };
    let border_color = if response.hovered() || highlighted {
        theme.accent
    } else {
        theme.border
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, border_color),
        egui::StrokeKind::Inside,
    );

    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(14.0))
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    child.add(icon_image(icon, 26.0, theme.accent));
    child.add_space(10.0);
    child.add(
        egui::Label::new(
            egui::RichText::new(title)
                .strong()
                .size(14.0)
                .color(theme.text_primary),
        )
        .truncate()
        .selectable(false),
    );
    child.add_space(4.0);
    child.add(
        egui::Label::new(
            egui::RichText::new(description)
                .small()
                .color(theme.text_muted),
        )
        .wrap()
        .selectable(false),
    );

    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn format_recent_timestamp(timestamp: &str) -> String {
    format_local_date(timestamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::SettingsSection;

    #[test]
    fn formats_rfc3339_timestamps_as_compact_dates() {
        let formatted = format_recent_timestamp("2026-12-26T17:14:17+01:00");
        assert!(formatted.contains("2026"), "expected year in formatted date: {formatted}");
        assert!(formatted.contains("26"), "expected day in formatted date: {formatted}");
        assert!(formatted.contains("12"), "expected month in formatted date: {formatted}");
        assert_eq!(format_recent_timestamp(""), "");
    }

    #[test]
    fn backstage_rail_and_start_cards_render_cleanly_in_light_and_dark_themes() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);

        for dark_mode in [false, true] {
            let theme = ThemeConfig::for_mode(dark_mode, None);
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw_input, |ui| {
                egui::Panel::left("test_rail")
                    .exact_size(BACKSTAGE_RAIL_WIDTH)
                    .frame(egui::Frame::new().fill(theme.backstage_rail_fill))
                    .show(ui, |ui| {
                        let _ = draw_back_circle_button(ui, &theme);
                        let _ = draw_rail_item(ui, "home", "Start", true, true, &theme);
                        let _ = draw_rail_item(ui, "save", "Save", false, false, &theme);
                        draw_rail_divider(ui, &theme);
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = draw_start_action_card(
                        ui,
                        "folder-plus",
                        "New Library",
                        "Create a new library",
                        false,
                        &theme,
                    );
                });
            });
            output.textures_delta.clear();
            // Backstage rail palette must remain static light-blue regardless of dark mode.
            assert_eq!(
                theme.backstage_rail_fill,
                ThemeConfig::light().backstage_rail_fill
            );
        }
    }

    #[test]
    fn start_action_cards_align_horizontally_without_overlap() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let theme = ThemeConfig::light();
        let mut rects = Vec::new();

        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw_input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(14.0, 14.0);
                    rects.push(
                        draw_start_action_card(
                            ui,
                            "folder-plus",
                            "New Library",
                            "Create a new library",
                            false,
                            &theme,
                        )
                        .rect,
                    );
                    rects.push(
                        draw_start_action_card(
                            ui,
                            "folder-open",
                            "Open Library",
                            "Open an existing library",
                            false,
                            &theme,
                        )
                        .rect,
                    );
                    rects.push(
                        draw_start_action_card(
                            ui,
                            "presentation",
                            "Continue: songs",
                            "Return to workspace",
                            true,
                            &theme,
                        )
                        .rect,
                    );
                });
            });
        });
        output.textures_delta.clear();

        assert_eq!(rects.len(), 3);
        assert!(
            (rects[0].top() - rects[1].top()).abs() < 0.1
                && (rects[1].top() - rects[2].top()).abs() < 0.1,
            "start cards must share the exact same top y coordinate: {rects:?}"
        );
        assert!(
            rects[1].left() >= rects[0].right() + 10.0,
            "card 2 must not overlap card 1: {rects:?}"
        );
        assert!(
            rects[2].left() >= rects[1].right() + 10.0,
            "card 3 must not overlap card 2: {rects:?}"
        );
    }

    #[test]
    fn all_settings_sections_have_valid_labels() {
        let i18n = crate::i18n::I18n::new(crate::i18n::AppLocale::De);
        for section in SettingsSection::ALL {
            let label = i18n.t(section.label_key());
            assert!(
                !label.is_empty(),
                "settings section {section:?} should have a non-empty label"
            );
        }
    }
}
