use eframe::egui;
use lyrics_core::plugin::{
    BUILTIN_ADDON_TEAM_CHAT_ID, BUILTIN_IMPORT_PPTX_ID, DisplayTarget, PluginId, PluginKind,
};
use lyrics_core::pptx::PptxFirstSlideMode;
use lyrics_core::users::{KeyringStatus, UserRole};
use qrcode::{Color as QrColor, QrCode};

use crate::app::{ProjectorCraftApp, SettingsSection};
use crate::fonts::FontApplyOutcome;
use crate::i18n::{AppLocale, I18n};
use crate::settings::{DisplayLayoutMode, DisplayScreenRole, PresentationStyle, UiFontSize};

use super::icons::icon_image;
use super::language::{draw_language_add_picker, language_display_name};

impl ProjectorCraftApp {
    pub(crate) fn draw_settings_options_view(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();

        ui.label(
            egui::RichText::new(self.i18n.t("settings-title"))
                .size(24.0)
                .strong()
                .color(theme.text_primary),
        );
        ui.add_space(12.0);

        let search_hint = self.i18n.t("settings-search-hint");
        let visible_sections = self.filtered_settings_sections();
        if !visible_sections.is_empty() && !visible_sections.contains(&self.active_settings_section)
        {
            self.active_settings_section = visible_sections[0];
        }

        let available_height = ui.available_height().max(200.0);
        ui.horizontal_top(|ui| {
            // Left sub-navigation column (WordCraft Options layout)
            ui.allocate_ui(egui::vec2(205.0, available_height), |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.add(icon_image("search", 15.0, theme.text_muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_search)
                                .hint_text(&search_hint)
                                .desired_width(172.0),
                        );
                    });
                    ui.add_space(10.0);

                    for section in &visible_sections {
                        let selected = self.active_settings_section == *section;
                        let label = self.i18n.t(section.label_key());
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 30.0),
                            egui::Sense::click(),
                        );
                        if selected {
                            ui.painter().rect_filled(
                                rect,
                                4.0,
                                if response.hovered() {
                                    theme.hover_fill
                                } else {
                                    theme.selection_fill
                                },
                            );
                            ui.painter().line_segment(
                                [
                                    egui::pos2(rect.left() + 2.0, rect.top() + 5.0),
                                    egui::pos2(rect.left() + 2.0, rect.bottom() - 5.0),
                                ],
                                egui::Stroke::new(2.5, theme.accent),
                            );
                        } else if response.hovered() {
                            ui.painter().rect_filled(rect, 4.0, theme.hover_fill);
                            ui.painter().rect_stroke(
                                rect,
                                4.0,
                                egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.45)),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect.shrink2(egui::vec2(10.0, 0.0)))
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        child.horizontal_centered(|ui| {
                            let mut text = egui::RichText::new(&label)
                                .size(13.5)
                                .color(theme.text_primary);
                            if selected {
                                text = text.strong();
                            }
                            ui.add(egui::Label::new(text).selectable(false));
                        });
                        if response.clicked() {
                            self.active_settings_section = *section;
                        }
                    }

                    if visible_sections.is_empty() {
                        ui.label(
                            egui::RichText::new(self.i18n.t("settings-search-no-matches"))
                                .small()
                                .color(theme.text_muted),
                        );
                    }
                });
            });

            ui.separator();
            ui.add_space(8.0);

            // Right sub-page content
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.active_settings_section {
                        SettingsSection::General => self.draw_settings_general_section(ui, &theme),
                        SettingsSection::Language => self.draw_settings_language_section(ui, &theme),
                        SettingsSection::Appearance => {
                            self.draw_settings_theming_section(ui, &theme);
                        }
                        SettingsSection::DisplaySetup => {
                            self.draw_settings_display_section(ui, &theme);
                        }
                        SettingsSection::Users => {
                            self.draw_settings_users_section(ui, &theme);
                        }
                        SettingsSection::Plugins => {
                            self.draw_settings_plugins_section(ui, &theme);
                        }
                    });
            });
        });
    }

    fn filtered_settings_sections(&self) -> Vec<SettingsSection> {
        let query = self.settings_search.trim().to_ascii_lowercase();
        if query.is_empty() {
            return SettingsSection::ALL.to_vec();
        }
        SettingsSection::ALL
            .iter()
            .copied()
            .filter(|section| {
                let title = self.i18n.t(section.label_key()).to_ascii_lowercase();
                let keywords = match section {
                    SettingsSection::General => {
                        format!(
                            "{} {}",
                            self.i18n.t("settings-general-startup-group"),
                            self.i18n.t("settings-general-show-start-screen")
                        )
                    }
                    SettingsSection::Language => {
                        format!(
                            "{} {}",
                            self.i18n.t("settings-language-title"),
                            self.i18n.t("settings-preferred-languages-label")
                        )
                    }
                    SettingsSection::Appearance => {
                        format!(
                            "{} {} {} {} {}",
                            self.i18n.t("settings-theming-title"),
                            self.i18n.t("settings-theming-mode-label"),
                            self.i18n.t("settings-theming-font-family-label"),
                            self.i18n.t("settings-theming-font-size-label"),
                            self.i18n.t("settings-theming-presentation-group")
                        )
                    }
                    SettingsSection::DisplaySetup => {
                        format!(
                            "{} {} {}",
                            self.i18n.t("settings-display-title"),
                            self.i18n.t("settings-display-role-musician"),
                            self.i18n.t("settings-display-role-stream")
                        )
                    }
                    SettingsSection::Users => {
                        format!(
                            "{} {} pin login audience cookie keyring",
                            self.i18n.t("settings-users-title"),
                            self.i18n.t("settings-users-hint")
                        )
                    }
                    SettingsSection::Plugins => {
                        format!(
                            "{} {} import export addon trigger transition",
                            self.i18n.t("settings-plugins-title"),
                            self.i18n.t("settings-plugins-hint")
                        )
                    }
                }
                .to_ascii_lowercase();
                title.contains(&query) || keywords.contains(&query)
            })
            .collect()
    }

    fn draw_settings_general_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        ui.label(
            egui::RichText::new(self.i18n.t("settings-nav-general"))
                .strong()
                .size(17.0),
        );
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);

        ui.label(egui::RichText::new(self.i18n.t("settings-general-startup-group")).strong());
        ui.add_space(6.0);

        let show_start_label = self.i18n.t("settings-general-show-start-screen");
        let show_start_hint = self.i18n.t("settings-general-show-start-screen-hint");
        if ui
            .checkbox(
                &mut self.settings.show_start_screen_on_launch,
                &show_start_label,
            )
            .changed()
        {
            self.save_appearance_settings();
        }
        ui.label(
            egui::RichText::new(&show_start_hint)
                .small()
                .color(theme.text_muted),
        );

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);

        ui.label(egui::RichText::new(self.i18n.t("settings-general-recent-group")).strong());
        ui.add_space(6.0);
        let recent_count = self.settings.recent_libraries.len();
        ui.label(
            egui::RichText::new(self.i18n.t_count("settings-general-recent-count", recent_count))
                .small()
                .color(theme.text_muted),
        );
        ui.add_space(6.0);
        let clear_label = self.i18n.t("settings-general-clear-recent");
        if ui
            .add_enabled(recent_count > 0, egui::Button::new(&clear_label))
            .clicked()
        {
            self.settings.recent_libraries.clear();
            self.save_appearance_settings();
        }
    }

    fn draw_settings_language_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        ui.horizontal(|ui| {
            ui.add(icon_image("globe", 20.0, theme.accent));
            ui.label(
                egui::RichText::new(self.i18n.t("settings-language-title"))
                    .strong()
                    .size(17.0),
            );
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);

        let current_locale = self.i18n.locale();
        let mut selected_locale = None;
        let mut add_favorite = None;
        let mut remove_favorite = None;
        let app_lang_label = self.i18n.t("settings-language-app-label");
        let app_lang_hint = self.i18n.t("settings-language-app-hint");
        let preferred_label = self.i18n.t("settings-preferred-languages-label");
        let preferred_hint = self.i18n.t("settings-preferred-languages-hint");
        let preferred_add_label = self.i18n.t("settings-preferred-languages-add");
        let preferred_empty = self.i18n.t("settings-preferred-languages-empty");
        let search_hint = self.i18n.t("song-language-search-hint");
        let favorites = self.settings.favorite_languages.clone();

        egui::Grid::new("settings_language_grid")
            .num_columns(2)
            .min_col_width(260.0)
            .spacing([24.0, 14.0])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(260.0);
                    ui.label(&app_lang_label);
                    ui.label(
                        egui::RichText::new(&app_lang_hint)
                            .color(theme.text_muted)
                            .small(),
                    );
                });
                egui::ComboBox::from_id_salt("settings_app_language")
                    .width(240.0)
                    .selected_text(format!(
                        "{} ({})",
                        current_locale.native_name(),
                        current_locale.code()
                    ))
                    .show_ui(ui, |ui| {
                        for locale in AppLocale::ALL {
                            let label =
                                format!("{} ({})", locale.native_name(), locale.code());
                            if ui
                                .selectable_label(current_locale == locale, label)
                                .clicked()
                            {
                                selected_locale = Some(locale);
                            }
                        }
                    });
                ui.end_row();

                ui.vertical(|ui| {
                    ui.set_min_width(260.0);
                    ui.label(&preferred_label);
                    ui.label(
                        egui::RichText::new(&preferred_hint)
                            .color(theme.text_muted)
                            .small(),
                    );
                });
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        if favorites.is_empty() {
                            ui.label(
                                egui::RichText::new(&preferred_empty)
                                    .color(theme.text_muted)
                                    .small(),
                            );
                        } else {
                            for code in &favorites {
                                egui::Frame::new()
                                    .fill(theme.ribbon_fill)
                                    .stroke(egui::Stroke::new(1.0, theme.border))
                                    .corner_radius(4.0)
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            ui.label(language_display_name(code));
                                            if ui.small_button("×").clicked() {
                                                remove_favorite = Some(code.clone());
                                            }
                                        });
                                    });
                            }
                        }
                    });
                    ui.add_space(4.0);
                    if let Some(code) = draw_language_add_picker(
                        ui,
                        "settings_add_preferred_language",
                        &preferred_add_label,
                        &favorites,
                        &favorites,
                        &search_hint,
                    ) {
                        add_favorite = Some(code);
                    }
                });
                ui.end_row();
            });

        if let Some(locale) = selected_locale {
            self.set_language(locale);
        }
        if let Some(code) = add_favorite {
            self.add_favorite_language(&code);
        }
        if let Some(code) = remove_favorite {
            self.remove_favorite_language(&code);
        }
    }

    fn draw_settings_theming_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        let mut requested_dark_mode = None;
        let mut requested_accent: Option<Option<[u8; 3]>> = None;
        let mut requested_font_family: Option<Option<String>> = None;
        let mut requested_font_size: Option<UiFontSize> = None;
        let mut presentation_changed = false;
        let mut reset_presentation = false;
        let i18n = self.i18n.clone();

        ui.horizontal(|ui| {
            ui.add(icon_image("presentation", 20.0, theme.accent));
            ui.label(
                egui::RichText::new(i18n.t("settings-theming-title"))
                    .strong()
                    .size(17.0),
            );
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);

        ui.label(egui::RichText::new(i18n.t("settings-theming-app-group")).strong());
        ui.add_space(6.0);

        let mode_label = i18n.t("settings-theming-mode-label");
        let light_label = i18n.t("settings-theming-mode-light");
        let dark_label = i18n.t("settings-theming-mode-dark");
        let tint_label = i18n.t("settings-theming-tint-label");
        let font_family_label = i18n.t("settings-theming-font-family-label");
        let font_family_default = i18n.t("settings-theming-font-family-default");
        let font_size_label = i18n.t("settings-theming-font-size-label");
        let reset_label = i18n.t("settings-theming-reset");

        let selected_font_display = self
            .settings
            .ui_font_family
            .clone()
            .unwrap_or_else(|| font_family_default.clone());
        let preferred_fonts = self.font_catalog.preferred_families().to_vec();
        let all_fonts = self.font_catalog.all_families().to_vec();
        let fallback_notice = match &self.ui_font_outcome {
            FontApplyOutcome::FallbackUsed {
                requested,
                active_fallback,
            } => {
                let fallback_name = active_fallback
                    .as_deref()
                    .unwrap_or(&font_family_default);
                Some(i18n.t_args(
                    "settings-theming-font-fallback-notice",
                    &[
                        ("requested", requested.as_str().into()),
                        ("fallback", fallback_name.into()),
                    ],
                ))
            }
            _ => None,
        };

        let mut accent_rgb = self.settings.app_accent.unwrap_or([
            theme.accent.r(),
            theme.accent.g(),
            theme.accent.b(),
        ]);

        egui::Grid::new("settings_app_theme_grid")
            .num_columns(2)
            .min_col_width(260.0)
            .spacing([24.0, 10.0])
            .show(ui, |ui| {
                ui.label(&mode_label);
                ui.horizontal(|ui| {
                    if ui.selectable_label(!self.dark_mode, &light_label).clicked() {
                        requested_dark_mode = Some(false);
                    }
                    if ui.selectable_label(self.dark_mode, &dark_label).clicked() {
                        requested_dark_mode = Some(true);
                    }
                });
                ui.end_row();

                ui.label(&tint_label);
                ui.horizontal(|ui| {
                    if ui.color_edit_button_srgb(&mut accent_rgb).changed() {
                        requested_accent = Some(Some(accent_rgb));
                    }
                    if self.settings.app_accent.is_some()
                        && ui.small_button(&reset_label).clicked()
                    {
                        requested_accent = Some(None);
                    }
                });
                ui.end_row();

                ui.label(&font_family_label);
                ui.vertical(|ui| {
                    egui::ComboBox::from_id_salt("settings_ui_font_family")
                        .width(240.0)
                        .selected_text(&selected_font_display)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    self.settings.ui_font_family.is_none(),
                                    &font_family_default,
                                )
                                .clicked()
                            {
                                requested_font_family = Some(None);
                            }

                            if !preferred_fonts.is_empty() {
                                ui.separator();
                                for family in &preferred_fonts {
                                    let is_selected = self
                                        .settings
                                        .ui_font_family
                                        .as_deref()
                                        .is_some_and(|current| current.eq_ignore_ascii_case(family));
                                    if ui.selectable_label(is_selected, family).clicked() {
                                        requested_font_family = Some(Some(family.clone()));
                                    }
                                }
                            }

                            if !all_fonts.is_empty() {
                                ui.separator();
                                for family in &all_fonts {
                                    let is_selected = self
                                        .settings
                                        .ui_font_family
                                        .as_deref()
                                        .is_some_and(|current| current.eq_ignore_ascii_case(family));
                                    if ui.selectable_label(is_selected, family).clicked() {
                                        requested_font_family = Some(Some(family.clone()));
                                    }
                                }
                            }
                        });
                    if let Some(notice) = &fallback_notice {
                        ui.label(egui::RichText::new(notice).small().color(theme.danger));
                    }
                });
                ui.end_row();

                ui.label(&font_size_label);
                ui.horizontal_wrapped(|ui| {
                    for size in UiFontSize::ALL {
                        let label = i18n.t(size.label_key());
                        if ui
                            .selectable_label(self.settings.ui_font_size == size, label)
                            .clicked()
                        {
                            requested_font_size = Some(size);
                        }
                    }
                });
                ui.end_row();
            });

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(i18n.t("settings-theming-presentation-group")).strong(),
            );
            if ui.small_button(&reset_label).clicked() {
                reset_presentation = true;
            }
        });
        ui.label(
            egui::RichText::new(i18n.t("settings-theming-presentation-hint"))
                .color(theme.text_muted)
                .small(),
        );
        ui.add_space(8.0);

        let favorite_languages = self.settings.favorite_languages.clone();
        if Self::draw_presentation_style_editor(
            ui,
            &i18n,
            theme,
            "default_presentation_style",
            &mut self.settings.presentation_style,
            &favorite_languages,
            false,
        ) {
            presentation_changed = true;
        }

        if let Some(enabled) = requested_dark_mode {
            if enabled != self.dark_mode {
                self.set_dark_mode(enabled, ui.ctx());
            }
        }
        if let Some(accent) = requested_accent {
            self.set_app_accent(accent, ui.ctx());
        }
        if let Some(font_family) = requested_font_family {
            self.set_ui_font_family(font_family, ui.ctx());
        }
        if let Some(font_size) = requested_font_size {
            self.set_ui_font_size(font_size, ui.ctx());
        }
        if reset_presentation {
            self.reset_presentation_style();
            self.refresh_live_song_pagination();
        } else if presentation_changed {
            self.settings.presentation_style_customized = true;
            self.save_appearance_settings();
            self.refresh_live_song_pagination();
        }
    }

    fn draw_settings_display_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        let i18n = self.i18n.clone();
        let mut remove_screen_id = None;
        let mut add_role = None;
        let mut displays_changed = false;
        let primary_badge = i18n.t("settings-display-primary-badge");
        let beamer_badge = i18n.t("settings-display-beamer-badge");
        let remove_tooltip = i18n.t("settings-display-remove-tooltip");
        let add_button_label = i18n.t("settings-display-add-button");
        let appearance_header = i18n.t("settings-display-appearance-header");
        let inherit_label = i18n.t("settings-display-inherit-default");
        let app_dark_mode = self.dark_mode;
        let favorite_languages = self.settings.favorite_languages.clone();

        ui.horizontal(|ui| {
            ui.add(icon_image("monitor-play", 20.0, theme.accent));
            ui.label(
                egui::RichText::new(i18n.t("settings-display-title"))
                    .strong()
                    .size(17.0),
            );
        });
        ui.label(
            egui::RichText::new(i18n.t("settings-display-hint"))
                .color(theme.text_muted)
                .small(),
        );
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);

        for screen in &mut self.display_screens {
            let role_label = i18n.t(screen.role.label_key());
            egui::Frame::new()
                .fill(theme.panel_fill)
                .stroke(egui::Stroke::new(1.0, theme.border))
                .corner_radius(5.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if screen.removable {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut screen.name)
                                        .desired_width(180.0),
                                )
                                .changed()
                            {
                                displays_changed = true;
                            }
                            egui::ComboBox::from_id_salt(("display_role", screen.id))
                                .width(170.0)
                                .selected_text(&role_label)
                                .show_ui(ui, |ui| {
                                    for role in DisplayScreenRole::ADDABLE {
                                        let option_label = i18n.t(role.label_key());
                                        if ui
                                            .selectable_label(screen.role == role, option_label)
                                            .clicked()
                                        {
                                            screen.role = role;
                                            if !screen.inherit_default_style {
                                                screen.style = PresentationStyle::for_role(
                                                    role,
                                                    app_dark_mode,
                                                );
                                            }
                                            displays_changed = true;
                                        }
                                    }
                                });
                        } else {
                            let badge = if screen.role == DisplayScreenRole::Beamer {
                                &beamer_badge
                            } else {
                                &primary_badge
                            };
                            ui.add(icon_image("lock", 16.0, theme.text_muted));
                            ui.label(egui::RichText::new(&screen.name).strong());
                            ui.label(
                                egui::RichText::new(badge)
                                    .color(theme.accent)
                                    .small(),
                            );
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if screen.removable
                                && ui
                                    .add(
                                        egui::Button::image(icon_image("trash", 18.0, theme.danger))
                                            .small(),
                                    )
                                    .on_hover_text(&remove_tooltip)
                                    .clicked()
                            {
                                remove_screen_id = Some(screen.id);
                            }
                        });
                    });

                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(&appearance_header)
                        .id_salt(("display_appearance", screen.id))
                        .default_open(false)
                        .show(ui, |ui| {
                            if ui
                                .checkbox(&mut screen.inherit_default_style, &inherit_label)
                                .changed()
                            {
                                displays_changed = true;
                            }
                            if !screen.inherit_default_style {
                                ui.add_space(6.0);
                                if Self::draw_presentation_style_editor(
                                    ui,
                                    &i18n,
                                    theme,
                                    ("display_style", screen.id),
                                    &mut screen.style,
                                    &favorite_languages,
                                    true,
                                ) {
                                    displays_changed = true;
                                }
                            }
                        });
                });
            ui.add_space(6.0);
        }

        ui.add_space(6.0);
        let selected_new_role_label = i18n.t(self.new_display_role.label_key());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("settings_new_display_role")
                .width(190.0)
                .selected_text(&selected_new_role_label)
                .show_ui(ui, |ui| {
                    for role in DisplayScreenRole::ADDABLE {
                        let label = i18n.t(role.label_key());
                        if ui
                            .selectable_label(self.new_display_role == role, label)
                            .clicked()
                        {
                            self.new_display_role = role;
                        }
                    }
                });
            if ui
                .add(egui::Button::image_and_text(
                    icon_image("plus", 16.0, theme.text_primary),
                    &add_button_label,
                ))
                .clicked()
            {
                add_role = Some(self.new_display_role);
            }
        });

        if displays_changed {
            self.save_appearance_settings();
            self.refresh_live_song_pagination();
        }
        if let Some(screen_id) = remove_screen_id {
            self.remove_display_screen(screen_id);
        }
        if let Some(role) = add_role {
            self.add_display_screen(role);
        }

        ui.add_space(18.0);
        ui.separator();
        ui.add_space(12.0);
        self.draw_settings_live_server_section(ui, theme);
    }

    fn draw_settings_live_server_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        let i18n = self.i18n.clone();
        let running_addr = self
            .live_server
            .as_ref()
            .map(|server| server.bound_addr().to_string());
        let is_running = running_addr.is_some();
        let config_dirty_while_running = self.live_server.as_ref().is_some_and(|server| {
            server.config().bind_host != self.settings.server_config.bind_host
                || server.config().port != self.settings.server_config.port
                || server.config().public_host != self.settings.server_config.public_host
                || self.server_port_input.trim() != self.settings.server_config.port.to_string()
                || self.server_public_host_input.trim()
                    != self
                        .settings
                        .server_config
                        .public_host
                        .as_deref()
                        .unwrap_or("")
        });

        ui.horizontal(|ui| {
            ui.add(icon_image("globe", 20.0, theme.accent));
            ui.label(
                egui::RichText::new(i18n.t("settings-server-title"))
                    .strong()
                    .size(16.0),
            );
        });
        ui.label(
            egui::RichText::new(i18n.t("settings-server-hint"))
                .color(theme.text_muted)
                .small(),
        );
        ui.add_space(10.0);

        let mut start_clicked = false;
        let mut stop_clicked = false;
        let mut restart_clicked = false;
        let mut config_changed = false;

        // Status & Start/Stop/Restart bar
        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(5.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let status_text = match &running_addr {
                        Some(addr) => i18n.t_one("settings-server-status-running", "addr", addr),
                        None => i18n.t("settings-server-status-stopped"),
                    };
                    ui.label(
                        egui::RichText::new(status_text)
                            .strong()
                            .color(if is_running {
                                theme.accent
                            } else {
                                theme.text_muted
                            }),
                    );
                    ui.add_space(8.0);
                    if !is_running {
                        if ui.button(i18n.t("settings-server-start")).clicked() {
                            start_clicked = true;
                        }
                    } else {
                        if ui.button(i18n.t("settings-server-stop")).clicked() {
                            stop_clicked = true;
                        }
                        if ui.button(i18n.t("settings-server-restart")).clicked() {
                            restart_clicked = true;
                        }
                    }
                });

                if config_dirty_while_running {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(i18n.t("settings-server-restart-hint"))
                            .small()
                            .color(theme.accent),
                    );
                }
                if let Some(error) = &self.live_server_error {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(error).color(theme.danger));
                }
            });

        ui.add_space(10.0);

        // Bind host, port, public host form
        let bind_host_label = i18n.t("settings-server-bind-host-label");
        let bind_host_hint = i18n.t("settings-server-bind-host-hint");
        let port_label = i18n.t("settings-server-port-label");
        let public_host_label = i18n.t("settings-server-public-host-label");
        let public_host_hint = i18n.t("settings-server-public-host-hint");
        let public_host_auto = i18n.t("settings-server-public-host-auto");
        let refresh_network_label = i18n.t("settings-server-network-refresh");
        let manage_users_label = i18n.t("settings-server-manage-users");
        let mut open_users_section = false;
        let mut refresh_network = false;

        let bind_candidates = self.local_network.bind_host_candidates();
        let public_candidates = self.local_network.public_host_candidates();
        let public_host_placeholder = self
            .local_network
            .preferred_hostname()
            .or_else(|| self.local_network.preferred_ipv4())
            .unwrap_or_else(|| "regie.local".to_owned());

        egui::Grid::new("settings_live_server_grid")
            .num_columns(2)
            .min_col_width(240.0)
            .spacing([20.0, 10.0])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(240.0);
                    ui.label(&bind_host_label);
                    ui.label(
                        egui::RichText::new(&bind_host_hint)
                            .small()
                            .color(theme.text_muted),
                    );
                });
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::TextEdit::singleline(
                                    &mut self.settings.server_config.bind_host,
                                )
                                .desired_width(220.0),
                            )
                            .changed()
                        {
                            config_changed = true;
                        }
                        if ui.small_button(&refresh_network_label).clicked() {
                            refresh_network = true;
                        }
                    });
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (value, label) in &bind_candidates {
                            let selected =
                                self.settings.server_config.bind_host.trim() == value.as_str();
                            if ui.selectable_label(selected, label).clicked() {
                                self.settings.server_config.bind_host = value.clone();
                                config_changed = true;
                            }
                        }
                    });
                });
                ui.end_row();

                ui.label(&port_label);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.server_port_input)
                            .desired_width(110.0),
                    )
                    .changed()
                {
                    self.server_port_input.retain(|ch| ch.is_ascii_digit());
                    config_changed = true;
                }
                ui.end_row();

                ui.vertical(|ui| {
                    ui.set_min_width(240.0);
                    ui.label(&public_host_label);
                    ui.label(
                        egui::RichText::new(&public_host_hint)
                            .small()
                            .color(theme.text_muted),
                    );
                });
                ui.vertical(|ui| {
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.server_public_host_input)
                                .hint_text(&public_host_placeholder)
                                .desired_width(220.0),
                        )
                        .changed()
                    {
                        config_changed = true;
                    }
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let is_auto = self.server_public_host_input.trim().is_empty();
                        if ui.selectable_label(is_auto, &public_host_auto).clicked() && !is_auto {
                            self.server_public_host_input.clear();
                            config_changed = true;
                        }
                        for (value, label) in &public_candidates {
                            let selected =
                                self.server_public_host_input.trim() == value.as_str();
                            if ui.selectable_label(selected, label).clicked() {
                                self.server_public_host_input = value.clone();
                                config_changed = true;
                            }
                        }
                    });
                });
                ui.end_row();

                ui.label(i18n.t("settings-nav-users"));
                if ui
                    .add(egui::Button::image_and_text(
                        icon_image("lock", 15.0, theme.accent),
                        &manage_users_label,
                    ))
                    .clicked()
                {
                    open_users_section = true;
                }
                ui.end_row();
            });

        if refresh_network {
            self.refresh_local_network();
        }
        if open_users_section {
            self.active_settings_section = SettingsSection::Users;
        }
        if config_changed {
            self.apply_server_config_inputs();
        }
        if start_clicked {
            self.start_live_server();
        } else if stop_clicked {
            self.stop_live_server();
        } else if restart_clicked {
            self.restart_live_server();
        }

        // Generated client URLs with copy & QR-code icon buttons + side-by-side QR preview
        ui.add_space(12.0);
        let urls = self
            .settings
            .server_config
            .client_urls_with_network(&self.local_network);
        let copy_tooltip = i18n.t("settings-server-copy-url-tooltip");
        let qr_tooltip = i18n.t("settings-server-qr-tooltip");
        let urls_heading = i18n.t("settings-server-urls-heading");
        let copied_status_prefix = i18n.t("status-url-copied");

        // Keep displayed QR code URL synced if bind_host / port / public_host changed
        let url_rows: Vec<(String, String)> = vec![
            (i18n.t("settings-display-role-beamer"), urls.projector.clone()),
            (i18n.t("settings-display-role-audience"), urls.audience.clone()),
            (i18n.t("settings-display-role-musician"), urls.musician.clone()),
            (i18n.t("settings-display-role-teleprompter"), urls.prompter.clone()),
            (i18n.t("settings-display-role-stream"), urls.stream.clone()),
            (
                i18n.t("settings-server-stream-transparent"),
                urls.stream_transparent.clone(),
            ),
        ];
        if let Some((ref label, ref mut qr_url)) = self.selected_qr_client {
            if let Some((_, updated_url)) = url_rows.iter().find(|(l, _)| l == label) {
                *qr_url = updated_url.clone();
            }
        }

        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(5.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(&urls_heading).strong());
                ui.add_space(6.0);
                let mut copied_url: Option<String> = None;
                let mut toggled_qr: Option<(String, String)> = None;
                let mut close_qr = false;
                let selected_qr = self.selected_qr_client.clone();

                ui.horizontal_top(|ui| {
                    egui::Grid::new("settings_server_urls_grid")
                        .num_columns(3)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            for (label, url) in &url_rows {
                                let is_qr_selected = selected_qr
                                    .as_ref()
                                    .is_some_and(|(sel_label, _)| sel_label == label);
                                ui.label(label);
                                ui.label(egui::RichText::new(url).monospace());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui
                                        .add(
                                            egui::Button::image(icon_image(
                                                "copy",
                                                16.0,
                                                theme.text_primary,
                                            ))
                                            .small(),
                                        )
                                        .on_hover_text(&copy_tooltip)
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(url.clone());
                                        copied_url = Some(url.clone());
                                    }
                                    if ui
                                        .add(
                                            egui::Button::image(icon_image(
                                                "qr-code",
                                                16.0,
                                                if is_qr_selected {
                                                    theme.accent
                                                } else {
                                                    theme.text_primary
                                                },
                                            ))
                                            .selected(is_qr_selected)
                                            .small(),
                                        )
                                        .on_hover_text(&qr_tooltip)
                                        .clicked()
                                    {
                                        toggled_qr = Some((label.clone(), url.clone()));
                                    }
                                });
                                ui.end_row();
                            }
                        });

                    if let Some((qr_label, qr_url)) = &selected_qr {
                        ui.add_space(24.0);
                        close_qr = draw_qr_code_card(ui, theme, qr_label, qr_url);
                    }
                });

                if close_qr {
                    self.selected_qr_client = None;
                } else if let Some((label, url)) = toggled_qr {
                    if self
                        .selected_qr_client
                        .as_ref()
                        .is_some_and(|(sel, _)| sel == &label)
                    {
                        self.selected_qr_client = None;
                    } else {
                        self.selected_qr_client = Some((label, url));
                    }
                }
                if let Some(url) = copied_url {
                    self.status_message = format!("{copied_status_prefix}: {url}");
                }
            });
    }

    fn draw_settings_users_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        let i18n = self.i18n.clone();
        ui.horizontal(|ui| {
            ui.add(icon_image("lock", 20.0, theme.accent));
            ui.label(
                egui::RichText::new(i18n.t("settings-users-title"))
                    .strong()
                    .size(17.0),
            );
        });
        ui.label(
            egui::RichText::new(i18n.t("settings-users-hint"))
                .color(theme.text_muted)
                .small(),
        );
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);

        // OS Keyring status notice
        match self.signing_key.status() {
            KeyringStatus::Available => {
                ui.label(
                    egui::RichText::new(i18n.t("settings-users-keyring-ok"))
                        .small()
                        .color(theme.accent),
                );
            }
            KeyringStatus::FallbackInMemory(_) => {
                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(5.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(i18n.t("settings-users-keyring-fallback"))
                                .small()
                                .color(theme.text_muted),
                        );
                    });
            }
        }
        ui.add_space(10.0);

        // Access & privacy policy (Audience protection, max guest slots, GDPR technical cookie notice)
        let mut policy_changed = false;
        let mut reset_cookie_notice = false;
        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(5.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new(i18n.t("settings-users-policy-heading")).strong(),
                );
                ui.add_space(6.0);

                if ui
                    .checkbox(
                        &mut self.settings.server_config.require_projector_pin,
                        i18n.t("settings-users-require-projector-pin"),
                    )
                    .changed()
                {
                    policy_changed = true;
                }
                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.settings.server_config.require_audience_pin,
                        i18n.t("settings-users-require-audience-pin"),
                    )
                    .changed()
                {
                    policy_changed = true;
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(i18n.t("settings-users-audience-max-slots"));
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.server_audience_max_slots_input)
                                .hint_text(i18n.t("settings-display-max-lines-unlimited"))
                                .desired_width(110.0),
                        )
                        .changed()
                    {
                        self.server_audience_max_slots_input
                            .retain(|ch| ch.is_ascii_digit());
                        policy_changed = true;
                    }
                });
                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.settings.server_config.show_cookie_notice,
                        i18n.t("settings-users-show-cookie-notice"),
                    )
                    .changed()
                {
                    policy_changed = true;
                }
                if self.settings.server_config.show_cookie_notice {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(i18n.t("settings-users-cookie-notice-text-label"))
                                .small()
                                .color(theme.text_muted),
                        );
                        if ui
                            .small_button(i18n.t("settings-theming-reset"))
                            .clicked()
                        {
                            reset_cookie_notice = true;
                        }
                    });
                    ui.add_space(2.0);
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut self.server_cookie_notice_input)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        )
                        .changed()
                    {
                        policy_changed = true;
                    }
                }
            });

        if reset_cookie_notice {
            self.reset_cookie_notice_text();
        } else if policy_changed {
            self.sync_auth_policy_to_server();
        }

        ui.add_space(14.0);

        // Existing user accounts list
        ui.label(egui::RichText::new(i18n.t("settings-users-accounts-heading")).strong());
        ui.add_space(6.0);

        let accounts = self.user_store.accounts.clone();
        let mut toggle_enabled: Option<(String, bool)> = None;
        let mut start_edit_pin: Option<String> = None;
        let mut apply_pin_change = false;
        let mut cancel_pin_change = false;
        let mut remove_user_id: Option<String> = None;

        if accounts.is_empty() {
            egui::Frame::new()
                .fill(theme.panel_fill)
                .stroke(egui::Stroke::new(1.0, theme.border))
                .corner_radius(5.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        egui::RichText::new(i18n.t("settings-users-empty"))
                            .small()
                            .color(theme.text_muted),
                    );
                });
        } else {
            for account in &accounts {
                let role_label = i18n.t(account.role.label_key());
                let slots_text = account
                    .max_slots
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".to_owned());
                let is_editing_pin = self.editing_pin_user_id.as_deref() == Some(&account.id);
                let mut enabled = account.enabled;

                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(5.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if ui.checkbox(&mut enabled, "").changed() {
                                toggle_enabled = Some((account.id.clone(), enabled));
                            }
                            ui.label(egui::RichText::new(&account.username).monospace().strong());
                            ui.label(
                                egui::RichText::new(format!("· {}", account.display_name))
                                    .color(theme.text_primary),
                            );
                            egui::Frame::new()
                                .fill(theme.selection_fill)
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::symmetric(6, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(&role_label)
                                            .small()
                                            .color(theme.accent),
                                    );
                                });
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}: {slots_text}",
                                    i18n.t("settings-users-col-slots")
                                ))
                                .small()
                                .color(theme.text_muted),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::image(icon_image(
                                                "trash",
                                                16.0,
                                                theme.danger,
                                            ))
                                            .small(),
                                        )
                                        .on_hover_text(i18n.t("settings-users-delete-tooltip"))
                                        .clicked()
                                    {
                                        remove_user_id = Some(account.id.clone());
                                    }
                                    if !is_editing_pin
                                        && ui
                                            .small_button(i18n.t("settings-users-change-pin"))
                                            .clicked()
                                    {
                                        start_edit_pin = Some(account.id.clone());
                                    }
                                },
                            );
                        });

                        if is_editing_pin {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(i18n.t("settings-users-new-pin")).small());
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.editing_pin_input)
                                        .password(true)
                                        .hint_text(i18n.t("settings-users-pin-hint"))
                                        .desired_width(140.0),
                                );
                                let enter = resp.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                                if ui.small_button(i18n.t("cmd-save")).clicked() || enter {
                                    apply_pin_change = true;
                                }
                                if ui.small_button(i18n.t("common-cancel")).clicked() {
                                    cancel_pin_change = true;
                                }
                            });
                        }
                    });
                ui.add_space(5.0);
            }
        }

        if let Some((uid, enabled)) = toggle_enabled {
            self.toggle_user_enabled(&uid, enabled);
        }
        if let Some(uid) = start_edit_pin {
            self.editing_pin_user_id = Some(uid);
            self.editing_pin_input.clear();
            self.user_form_error = None;
        }
        if apply_pin_change {
            self.apply_user_pin_change();
        } else if cancel_pin_change {
            self.editing_pin_user_id = None;
            self.editing_pin_input.clear();
        }
        if let Some(uid) = remove_user_id {
            self.remove_user_account(&uid);
        }

        ui.add_space(14.0);

        // "New User" creation form
        let mut create_user = false;
        egui::Frame::new()
            .fill(theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .corner_radius(5.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(i18n.t("settings-users-new-heading")).strong());
                ui.add_space(8.0);

                let selected_role_label = i18n.t(self.new_user_role.label_key());
                egui::Grid::new("settings_new_user_grid")
                    .num_columns(2)
                    .min_col_width(180.0)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(i18n.t("settings-users-field-username"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_user_username)
                                .hint_text("max")
                                .desired_width(220.0),
                        );
                        ui.end_row();

                        ui.label(i18n.t("settings-users-field-display-name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_user_display_name)
                                .hint_text(i18n.t("settings-users-display-name-hint"))
                                .desired_width(220.0),
                        );
                        ui.end_row();

                        ui.label(i18n.t("settings-users-field-pin"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_user_pin)
                                .password(true)
                                .hint_text(i18n.t("settings-users-pin-hint"))
                                .desired_width(160.0),
                        );
                        ui.end_row();

                        ui.label(i18n.t("settings-users-field-role"));
                        egui::ComboBox::from_id_salt("settings_new_user_role")
                            .width(200.0)
                            .selected_text(&selected_role_label)
                            .show_ui(ui, |ui| {
                                for role in UserRole::ALL {
                                    let label = i18n.t(role.label_key());
                                    if ui
                                        .selectable_label(self.new_user_role == role, label)
                                        .clicked()
                                    {
                                        self.new_user_role = role;
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label(i18n.t("settings-users-field-max-slots"));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.new_user_max_slots)
                                    .hint_text(i18n.t("settings-display-max-lines-unlimited"))
                                    .desired_width(110.0),
                            )
                            .changed()
                        {
                            self.new_user_max_slots.retain(|ch| ch.is_ascii_digit());
                        }
                        ui.end_row();
                    });

                ui.add_space(10.0);
                if ui
                    .add(egui::Button::image_and_text(
                        icon_image("user-plus", 16.0, theme.accent),
                        i18n.t("settings-users-add-button"),
                    ))
                    .clicked()
                {
                    create_user = true;
                }

                if let Some(error) = &self.user_form_error {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(error).small().color(theme.danger));
                }
            });

        if create_user {
            self.add_user_account();
        }
    }

    fn draw_settings_plugins_section(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::ThemeConfig,
    ) {
        let i18n = self.i18n.clone();
        ui.horizontal(|ui| {
            ui.add(icon_image("layout-grid", 20.0, theme.accent));
            ui.label(
                egui::RichText::new(i18n.t("settings-plugins-title"))
                    .strong()
                    .size(17.0),
            );
        });
        ui.label(
            egui::RichText::new(i18n.t("settings-plugins-hint"))
                .color(theme.text_muted)
                .small(),
        );
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(10.0);

        let builtin_badge = i18n.t("settings-plugins-builtin-badge");
        let targets_label = i18n.t("settings-plugins-default-targets");
        let extensions_label = i18n.t("backstage-import-extensions-label");
        let by_author_prefix = i18n.t("settings-plugins-author-prefix");

        let mut toggle_requests: Vec<(PluginId, bool)> = Vec::new();
        let mut routing_requests: Vec<(PluginId, Vec<DisplayTarget>)> = Vec::new();
        let mut regie_name_draft = self.settings.regie_display_name.clone();
        let mut regie_name_changed = false;
        let mut pptx_mode_update: Option<PptxFirstSlideMode> = None;
        let regie_name_label = i18n.t("settings-chat-regie-name-label");
        let regie_name_hint = i18n.t("settings-chat-regie-name-hint");

        for kind in PluginKind::ALL {
            let mut entries = self.plugin_registry.entries_by_kind(kind);
            if entries.is_empty() {
                continue;
            }
            entries.sort_by_key(|entry| i18n.plugin_name(entry.manifest).to_lowercase());

            ui.label(
                egui::RichText::new(i18n.t(kind.label_key()))
                    .strong()
                    .size(14.5)
                    .color(theme.accent),
            );
            ui.add_space(6.0);

            for entry in entries {
                let manifest = entry.manifest;
                let plugin_name = i18n.plugin_name(manifest);
                let plugin_description = i18n.plugin_description(manifest);
                let mut enabled = entry.enabled;
                let mut routing = entry.routing.to_vec();
                let mut routing_changed = false;

                egui::Frame::new()
                    .fill(theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, theme.border))
                    .corner_radius(5.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if ui.checkbox(&mut enabled, "").changed() {
                                toggle_requests.push((manifest.id.clone(), enabled));
                            }
                            ui.label(
                                egui::RichText::new(&plugin_name)
                                    .strong()
                                    .color(if enabled {
                                        theme.text_primary
                                    } else {
                                        theme.text_muted
                                    }),
                            );
                            ui.label(
                                egui::RichText::new(format!("v{}", manifest.version))
                                    .small()
                                    .color(theme.text_muted),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "· {by_author_prefix} {}",
                                    manifest.author
                                ))
                                .small()
                                .color(theme.text_muted),
                            );
                            if manifest.builtin {
                                egui::Frame::new()
                                    .fill(theme.selection_fill)
                                    .corner_radius(4.0)
                                    .inner_margin(egui::Margin::symmetric(6, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(&builtin_badge)
                                                .small()
                                                .color(theme.accent),
                                        );
                                    });
                            }
                        });

                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(&plugin_description)
                                .small()
                                .color(theme.text_muted),
                        );

                        if !manifest.file_extensions.is_empty() {
                            let exts = manifest
                                .file_extensions
                                .iter()
                                .map(|ext| format!(".{ext}"))
                                .collect::<Vec<_>>()
                                .join(", ");
                            ui.add_space(3.0);
                            ui.label(
                                egui::RichText::new(format!("{extensions_label}: {exts}"))
                                    .small()
                                    .color(theme.text_muted),
                            );
                        }

                        if !manifest.supported_targets.is_empty() {
                            ui.add_space(6.0);
                            ui.add_enabled_ui(enabled, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{targets_label}:"))
                                            .small()
                                            .color(theme.text_muted),
                                    );
                                    for &target in &DisplayTarget::ALL {
                                        if !manifest.supported_targets.contains(&target) {
                                            continue;
                                        }
                                        let mut checked = routing.contains(&target);
                                        let label = i18n.t(target.label_key());
                                        if ui.checkbox(&mut checked, label).changed() {
                                            if checked {
                                                if !routing.contains(&target) {
                                                    routing.push(target);
                                                }
                                            } else {
                                                routing.retain(|existing| *existing != target);
                                            }
                                            routing_changed = true;
                                        }
                                    }
                                });
                            });
                        }

                        let mut pptx_mode_change: Option<PptxFirstSlideMode> = None;
                        if manifest.id.as_str() == BUILTIN_IMPORT_PPTX_ID {
                            let pptx_label = i18n.t("settings-pptx-first-slide-label");
                            let ask_text = i18n.t("settings-pptx-first-slide-ask");
                            let title_text = i18n.t("settings-pptx-first-slide-use-title");
                            let section_text = i18n.t("settings-pptx-first-slide-as-section");
                            let mut current_mode = self.settings.pptx_first_slide_mode;
                            let selected_label = match current_mode {
                                PptxFirstSlideMode::Ask => &ask_text,
                                PptxFirstSlideMode::UseAsTitle => &title_text,
                                PptxFirstSlideMode::ImportAsSection => &section_text,
                            };
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{pptx_label}:"))
                                        .small()
                                        .color(theme.text_muted),
                                );
                                egui::ComboBox::from_id_salt("pptx_first_slide_mode_combo")
                                    .selected_text(selected_label)
                                    .show_ui(ui, |ui| {
                                        if ui
                                            .selectable_value(
                                                &mut current_mode,
                                                PptxFirstSlideMode::Ask,
                                                &ask_text,
                                            )
                                            .changed()
                                        {
                                            pptx_mode_change = Some(current_mode);
                                        }
                                        if ui
                                            .selectable_value(
                                                &mut current_mode,
                                                PptxFirstSlideMode::UseAsTitle,
                                                &title_text,
                                            )
                                            .changed()
                                        {
                                            pptx_mode_change = Some(current_mode);
                                        }
                                        if ui
                                            .selectable_value(
                                                &mut current_mode,
                                                PptxFirstSlideMode::ImportAsSection,
                                                &section_text,
                                            )
                                            .changed()
                                        {
                                            pptx_mode_change = Some(current_mode);
                                        }
                                    });
                            });
                        }
                        if let Some(new_mode) = pptx_mode_change {
                            pptx_mode_update = Some(new_mode);
                        }

                        if manifest.id.as_str() == BUILTIN_ADDON_TEAM_CHAT_ID {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{regie_name_label}:"))
                                        .small()
                                        .color(theme.text_muted),
                                );
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut regie_name_draft)
                                            .hint_text(&regie_name_hint)
                                            .char_limit(40)
                                            .desired_width(180.0),
                                    )
                                    .changed()
                                {
                                    regie_name_changed = true;
                                }
                            });
                        }
                    });

                if routing_changed {
                    routing_requests.push((manifest.id.clone(), routing));
                }
                ui.add_space(6.0);
            }

            ui.add_space(8.0);
        }

        for (id, enabled) in toggle_requests {
            self.set_plugin_enabled(&id, enabled);
        }
        for (id, targets) in routing_requests {
            self.set_plugin_routing(&id, targets);
        }
        if regie_name_changed {
            self.set_regie_display_name(regie_name_draft);
        }
        if let Some(new_mode) = pptx_mode_update {
            self.set_pptx_first_slide_mode(new_mode);
        }
    }

    fn draw_presentation_style_editor(
        ui: &mut egui::Ui,
        i18n: &I18n,
        theme: &crate::theme::ThemeConfig,
        id_salt: impl egui::AsIdSalt + Copy,
        style: &mut PresentationStyle,
        favorite_languages: &[String],
        show_mode_and_layout: bool,
    ) -> bool {
        let mut changed = false;
        let light_label = i18n.t("settings-theming-mode-light");
        let dark_label = i18n.t("settings-theming-mode-dark");
        let unlimited_label = i18n.t("settings-display-max-lines-unlimited");
        let max_lines_label = i18n.t("settings-display-max-lines");
        let max_lines_hint = i18n.t("settings-display-max-lines-hint");
        let display_langs_label = i18n.t("settings-display-languages-label");
        let display_langs_hint = i18n.t("settings-display-languages-hint");
        let display_langs_active_only = i18n.t("settings-display-languages-active-only");
        let display_langs_add = i18n.t("settings-display-languages-add");
        let search_hint = i18n.t("song-language-search-hint");

        egui::Grid::new(id_salt)
            .num_columns(2)
            .min_col_width(260.0)
            .spacing([24.0, 8.0])
            .show(ui, |ui| {
                if show_mode_and_layout {
                    ui.label(i18n.t("settings-theming-mode-label"));
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!style.dark_mode, &light_label).clicked()
                            && style.dark_mode
                        {
                            style.apply_dark_mode_preset(false);
                            changed = true;
                        }
                        if ui.selectable_label(style.dark_mode, &dark_label).clicked()
                            && !style.dark_mode
                        {
                            style.apply_dark_mode_preset(true);
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label(i18n.t("settings-display-layout-label"));
                    ui.horizontal(|ui| {
                        for mode in DisplayLayoutMode::ALL {
                            let label = i18n.t(mode.label_key());
                            if ui
                                .selectable_label(style.layout_mode == mode, label)
                                .clicked()
                                && style.layout_mode != mode
                            {
                                style.layout_mode = mode;
                                changed = true;
                            }
                        }
                    });
                    ui.end_row();
                }

                ui.vertical(|ui| {
                    ui.set_min_width(260.0);
                    ui.label(&max_lines_label);
                    ui.label(
                        egui::RichText::new(&max_lines_hint)
                            .small()
                            .color(theme.text_muted),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    let mut value = style.max_lines_per_slide;
                    let drag = egui::DragValue::new(&mut value)
                        .range(0..=16)
                        .custom_formatter(|n, _| {
                            if n <= 0.5 {
                                unlimited_label.clone()
                            } else {
                                (n.round() as usize).to_string()
                            }
                        });
                    if ui.add(drag).changed() {
                        style.max_lines_per_slide = value;
                        changed = true;
                    }
                    ui.add_space(4.0);
                    for preset in [0usize, 2, 3, 4, 6, 8] {
                        let label = if preset == 0 {
                            unlimited_label.clone()
                        } else {
                            preset.to_string()
                        };
                        if ui
                            .selectable_label(style.max_lines_per_slide == preset, label)
                            .clicked()
                            && style.max_lines_per_slide != preset
                        {
                            style.max_lines_per_slide = preset;
                            changed = true;
                        }
                    }
                });
                ui.end_row();

                ui.vertical(|ui| {
                    ui.set_min_width(260.0);
                    ui.label(&display_langs_label);
                    ui.label(
                        egui::RichText::new(&display_langs_hint)
                            .small()
                            .color(theme.text_muted),
                    );
                });
                ui.vertical(|ui| {
                    if style.display_languages.is_empty() {
                        ui.label(
                            egui::RichText::new(&display_langs_active_only)
                                .small()
                                .color(theme.text_muted),
                        );
                    } else {
                        let mut move_up: Option<usize> = None;
                        let mut move_down: Option<usize> = None;
                        let mut remove_idx: Option<usize> = None;
                        let count = style.display_languages.len();

                        for (idx, code) in style.display_languages.iter().enumerate() {
                            egui::Frame::new()
                                .fill(theme.ribbon_fill)
                                .stroke(egui::Stroke::new(1.0, theme.border))
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{}.", idx + 1))
                                                .small()
                                                .strong()
                                                .color(theme.accent),
                                        );
                                        ui.label(language_display_name(code));
                                        if ui
                                            .add_enabled(idx > 0, egui::Button::new("↑").small())
                                            .clicked()
                                        {
                                            move_up = Some(idx);
                                        }
                                        if ui
                                            .add_enabled(
                                                idx + 1 < count,
                                                egui::Button::new("↓").small(),
                                            )
                                            .clicked()
                                        {
                                            move_down = Some(idx);
                                        }
                                        if ui.small_button("×").clicked() {
                                            remove_idx = Some(idx);
                                        }
                                    });
                                });
                            ui.add_space(3.0);
                        }

                        if let Some(idx) = move_up {
                            style.display_languages.swap(idx - 1, idx);
                            changed = true;
                        } else if let Some(idx) = move_down {
                            style.display_languages.swap(idx, idx + 1);
                            changed = true;
                        } else if let Some(idx) = remove_idx {
                            style.display_languages.remove(idx);
                            changed = true;
                        }
                    }

                    ui.add_space(4.0);
                    let excluded = style.display_languages.clone();
                    if let Some(code) = draw_language_add_picker(
                        ui,
                        (id_salt, "display_languages_add"),
                        &display_langs_add,
                        &excluded,
                        favorite_languages,
                        &search_hint,
                    ) {
                        if !style
                            .display_languages
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(&code))
                        {
                            style.display_languages.push(code);
                            changed = true;
                        }
                    }
                });
                ui.end_row();

                ui.label(i18n.t("settings-theming-pres-bg"));
                changed |= ui.color_edit_button_srgb(&mut style.background).changed();
                ui.end_row();

                ui.label(i18n.t("settings-theming-pres-lyrics"));
                changed |= ui.color_edit_button_srgb(&mut style.lyrics_color).changed();
                ui.end_row();

                ui.label(i18n.t("settings-theming-pres-chords"));
                changed |= ui.color_edit_button_srgb(&mut style.chord_color).changed();
                ui.end_row();

                ui.label(i18n.t("settings-theming-pres-accent"));
                changed |= ui
                    .color_edit_button_srgb(&mut style.highlight_color)
                    .changed();
                ui.end_row();

                ui.label(i18n.t("settings-theming-lyrics-size"));
                changed |= ui
                    .add(
                        egui::Slider::new(&mut style.lyrics_font_size, 11.0..=48.0)
                            .step_by(0.5)
                            .suffix(" pt"),
                    )
                    .changed();
                ui.end_row();

                ui.label(i18n.t("settings-theming-chords-size"));
                changed |= ui
                    .add(
                        egui::Slider::new(&mut style.chord_font_size, 10.0..=36.0)
                            .step_by(0.5)
                            .suffix(" pt"),
                    )
                    .changed();
                ui.end_row();

                ui.vertical(|ui| {
                    ui.set_min_width(260.0);
                    ui.label(i18n.t("settings-theming-text-outline"));
                    ui.label(
                        egui::RichText::new(i18n.t("settings-theming-text-outline-hint"))
                            .small()
                            .color(theme.text_muted),
                    );
                });
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui
                            .checkbox(
                                &mut style.text_outline_enabled,
                                i18n.t("settings-theming-text-outline-enable"),
                            )
                            .changed();
                        if style.text_outline_enabled {
                            ui.add_space(6.0);
                            changed |= ui
                                .color_edit_button_srgb(&mut style.text_outline_color)
                                .changed();
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut style.text_outline_width, 1.0..=6.0)
                                        .step_by(0.5)
                                        .suffix(" px"),
                                )
                                .changed();
                        }
                    });
                    // Split-contrast mini preview (light + dark halves) so outline legibility is immediately visible
                    if style.text_outline_enabled {
                        ui.add_space(4.0);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(170.0, 28.0),
                            egui::Sense::hover(),
                        );
                        let mid_x = rect.center().x;
                        let left_rect = egui::Rect::from_min_max(
                            rect.min,
                            egui::pos2(mid_x, rect.max.y),
                        );
                        let right_rect = egui::Rect::from_min_max(
                            egui::pos2(mid_x, rect.min.y),
                            rect.max,
                        );
                        ui.painter()
                            .rect_filled(left_rect, 4.0, egui::Color32::from_rgb(245, 247, 250));
                        ui.painter()
                            .rect_filled(right_rect, 4.0, egui::Color32::from_rgb(18, 22, 30));
                        ui.painter().rect_stroke(
                            rect,
                            4.0,
                            egui::Stroke::new(1.0, theme.border),
                            egui::StrokeKind::Inside,
                        );
                        let fg = PresentationStyle::color32(style.lyrics_color);
                        let outline = PresentationStyle::color32(style.text_outline_color);
                        super::paint_outlined_text_centered(
                            ui,
                            rect.center(),
                            "Abc · 123",
                            egui::FontId::proportional(16.0),
                            fg,
                            Some((outline, style.text_outline_width)),
                        );
                    }
                });
                ui.end_row();
            });

        changed
    }
}

/// Renders a crisp, vector-painted QR code card with label above and high-contrast quiet zone.
/// Clicking the QR code closes it and returns `true`.
fn draw_qr_code_card(
    ui: &mut egui::Ui,
    theme: &crate::theme::ThemeConfig,
    label: &str,
    url: &str,
) -> bool {
    let mut clicked_qr = false;
    let frame_response = egui::Frame::new()
        .fill(theme.worksheet_fill)
        .stroke(egui::Stroke::new(1.0, theme.border))
        .corner_radius(6.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(label).strong());
                ui.add_space(6.0);

                if let Ok(code) = QrCode::new(url.as_bytes()) {
                    let modules = code.width();
                    let quiet = 2usize;
                    let total_cells = modules + quiet * 2;
                    let target_px = 160.0_f32;
                    let cell_px = (target_px / total_cells as f32).floor().max(2.0);
                    let side_px = cell_px * total_cells as f32;

                    let (rect, qr_resp) =
                        ui.allocate_exact_size(egui::vec2(side_px, side_px), egui::Sense::click());
                    // QR codes require high-contrast dark modules on a white quiet zone regardless of theme.
                    ui.painter().rect_filled(rect, 4.0, egui::Color32::WHITE);
                    let origin = rect.min;
                    for y in 0..modules {
                        for x in 0..modules {
                            if code[(x, y)] == QrColor::Dark {
                                let cell_min = egui::pos2(
                                    origin.x + (x + quiet) as f32 * cell_px,
                                    origin.y + (y + quiet) as f32 * cell_px,
                                );
                                let cell_rect = egui::Rect::from_min_size(
                                    cell_min,
                                    egui::vec2(cell_px, cell_px),
                                );
                                ui.painter().rect_filled(cell_rect, 0.0, egui::Color32::BLACK);
                            }
                        }
                    }
                    if qr_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if qr_resp.clicked() {
                        clicked_qr = true;
                    }
                }
            });
        })
        .response
        .interact(egui::Sense::click());

    if frame_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked_qr || frame_response.clicked()
}
