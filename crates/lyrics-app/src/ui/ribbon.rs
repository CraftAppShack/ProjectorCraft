use eframe::egui;

use crate::app::{BackstageTab, ProjectorCraftApp, SettingsSection, SongViewMode};
use crate::i18n::AppLocale;
use crate::theme::{RibbonMode, ThemeConfig};

use super::icons::{icon_image, ribbon_icon};

const PRIMARY_BUTTON_WIDTH: f32 = 78.0;
const SECONDARY_BUTTON_WIDTH: f32 = 88.0;
const STACK_COLUMN_WIDTH: f32 = 122.0;
const VIEW_SWITCH_FULL_WIDTH: f32 = 156.0;
const VIEW_SWITCH_COMPACT_WIDTH: f32 = 34.0;
const COLLAPSED_GROUP_WIDTH: f32 = 88.0;
const GROUP_SEPARATOR_WIDTH: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RibbonCommand {
    NewSong,
    Open,
    Save,
    Undo,
    Redo,
    Delete,
    Properties,
    Transpose,
    Capo,
    Print,
    NewModule,
    DuplicateModule,
    SaveModule,
    DeleteModule,
    NewSet,
    AddSong,
    Remove,
    Reorder,
    Package,
    Pdf,
    Report,
    ServerSettings,
    Projector,
    Blackout,
    Previous,
    Next,
    Clear,
}

impl RibbonCommand {
    fn label_key(self) -> &'static str {
        match self {
            Self::NewSong => "cmd-new-song",
            Self::Open => "cmd-open",
            Self::Save => "cmd-save",
            Self::Undo => "cmd-undo",
            Self::Redo => "cmd-redo",
            Self::Delete => "cmd-delete",
            Self::Properties => "cmd-properties",
            Self::Transpose => "cmd-transpose",
            Self::Capo => "cmd-capo",
            Self::Print => "cmd-print",
            Self::NewModule => "module-cmd-new",
            Self::DuplicateModule => "module-cmd-duplicate",
            Self::SaveModule => "cmd-save",
            Self::DeleteModule => "cmd-delete",
            Self::NewSet => "cmd-new-set",
            Self::AddSong => "cmd-add-song",
            Self::Remove => "cmd-remove",
            Self::Reorder => "cmd-reorder",
            Self::Package => "cmd-package",
            Self::Pdf => "cmd-pdf",
            Self::Report => "cmd-report",
            Self::ServerSettings => "live-open-server-settings",
            Self::Projector => "cmd-projector",
            Self::Blackout => "cmd-blackout",
            Self::Previous => "cmd-previous",
            Self::Next => "cmd-next",
            Self::Clear => "cmd-clear",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::NewSong | Self::NewModule => "plus",
            Self::DuplicateModule => "file-plus",
            Self::Open => "folder-open",
            Self::Save | Self::SaveModule => "save",
            Self::Delete | Self::DeleteModule => "trash",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Properties => "file-sliders",
            Self::Transpose => "chevrons-up-down",
            Self::Capo => "guitar",
            Self::Print => "printer",
            Self::Projector => "monitor-play",
            Self::ServerSettings => "globe",
            Self::Previous | Self::Next => "chevrons-up-down",
            Self::Clear | Self::Blackout => "presentation",
            _ => "settings",
        }
    }

    fn is_primary(self) -> bool {
        matches!(
            self,
            Self::NewSong | Self::Open | Self::Save | Self::NewModule | Self::SaveModule | Self::Projector
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RibbonGroupLayout {
    Full,
    Compact,
    Collapsed,
}

#[derive(Clone, Copy)]
enum RibbonGroupKind {
    Commands(&'static [RibbonCommand]),
    SongViewSwitch,
}

#[derive(Clone, Copy)]
struct RibbonGroupSpec {
    id: &'static str,
    title_key: &'static str,
    collapsed_icon: &'static str,
    kind: RibbonGroupKind,
    /// Lower number compacts/collapses earlier when space gets tight.
    priority: u8,
}

impl RibbonGroupSpec {
    fn width(&self, layout: RibbonGroupLayout) -> f32 {
        match (self.kind, layout) {
            (RibbonGroupKind::Commands(commands), RibbonGroupLayout::Full) => {
                commands
                    .iter()
                    .map(|command| {
                        if command.is_primary() {
                            PRIMARY_BUTTON_WIDTH
                        } else {
                            SECONDARY_BUTTON_WIDTH
                        }
                    })
                    .sum::<f32>()
                    + (commands.len().saturating_sub(1) as f32 * 4.0)
            }
            (RibbonGroupKind::Commands(commands), RibbonGroupLayout::Compact) => {
                let columns = commands.len().div_ceil(3).max(1);
                (columns as f32 * STACK_COLUMN_WIDTH) + ((columns.saturating_sub(1)) as f32 * 4.0)
            }
            (RibbonGroupKind::Commands(_), RibbonGroupLayout::Collapsed) => COLLAPSED_GROUP_WIDTH,
            (RibbonGroupKind::SongViewSwitch, RibbonGroupLayout::Full) => VIEW_SWITCH_FULL_WIDTH,
            (RibbonGroupKind::SongViewSwitch, RibbonGroupLayout::Compact) => {
                VIEW_SWITCH_COMPACT_WIDTH
            }
            (RibbonGroupKind::SongViewSwitch, RibbonGroupLayout::Collapsed) => {
                COLLAPSED_GROUP_WIDTH
            }
        }
    }
}

const SONGS_EDIT_COMMANDS: &[RibbonCommand] = &[RibbonCommand::Undo, RibbonCommand::Redo];
const SONGS_MAIN_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::NewSong,
    RibbonCommand::Save,
    RibbonCommand::Delete,
    RibbonCommand::Properties,
    RibbonCommand::Transpose,
    RibbonCommand::Capo,
    RibbonCommand::Print,
];

const MODULES_MAIN_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::NewModule,
    RibbonCommand::DuplicateModule,
    RibbonCommand::SaveModule,
    RibbonCommand::DeleteModule,
];

const SESSION_MAIN_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::NewSet,
    RibbonCommand::Open,
    RibbonCommand::Save,
];
const SESSION_SETLIST_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::AddSong,
    RibbonCommand::Remove,
    RibbonCommand::Reorder,
];
const SESSION_EXPORT_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::Package,
    RibbonCommand::Pdf,
    RibbonCommand::Report,
];

const LIVE_OUTPUT_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::Projector,
    RibbonCommand::Blackout,
    RibbonCommand::Clear,
];
const LIVE_NAV_COMMANDS: &[RibbonCommand] = &[
    RibbonCommand::Previous,
    RibbonCommand::Next,
];
const LIVE_SERVER_COMMANDS: &[RibbonCommand] = &[RibbonCommand::ServerSettings];

const SONGS_GROUPS: &[RibbonGroupSpec] = &[
    RibbonGroupSpec {
        id: "songs_edit",
        title_key: "ribbon-group-edit",
        collapsed_icon: "undo",
        kind: RibbonGroupKind::Commands(SONGS_EDIT_COMMANDS),
        priority: 1,
    },
    RibbonGroupSpec {
        id: "songs_main",
        title_key: "ribbon-group-song",
        collapsed_icon: "file-plus",
        kind: RibbonGroupKind::Commands(SONGS_MAIN_COMMANDS),
        priority: 0,
    },
    RibbonGroupSpec {
        id: "songs_view",
        title_key: "ribbon-group-view",
        collapsed_icon: "presentation",
        kind: RibbonGroupKind::SongViewSwitch,
        priority: 2,
    },
];

const MODULES_GROUPS: &[RibbonGroupSpec] = &[RibbonGroupSpec {
    id: "modules_main",
    title_key: "mode-modules",
    collapsed_icon: "layout-grid",
    kind: RibbonGroupKind::Commands(MODULES_MAIN_COMMANDS),
    priority: 0,
}];

const SESSION_GROUPS: &[RibbonGroupSpec] = &[
    RibbonGroupSpec {
        id: "session_main",
        title_key: "ribbon-group-session",
        collapsed_icon: "folder-open",
        kind: RibbonGroupKind::Commands(SESSION_MAIN_COMMANDS),
        priority: 2,
    },
    RibbonGroupSpec {
        id: "session_setlist",
        title_key: "ribbon-group-setlist",
        collapsed_icon: "list-music",
        kind: RibbonGroupKind::Commands(SESSION_SETLIST_COMMANDS),
        priority: 1,
    },
    RibbonGroupSpec {
        id: "session_export",
        title_key: "ribbon-group-export",
        collapsed_icon: "save",
        kind: RibbonGroupKind::Commands(SESSION_EXPORT_COMMANDS),
        priority: 0,
    },
];

const LIVE_GROUPS: &[RibbonGroupSpec] = &[
    RibbonGroupSpec {
        id: "live_output",
        title_key: "ribbon-group-output",
        collapsed_icon: "monitor-play",
        kind: RibbonGroupKind::Commands(LIVE_OUTPUT_COMMANDS),
        priority: 2,
    },
    RibbonGroupSpec {
        id: "live_nav",
        title_key: "ribbon-group-navigation",
        collapsed_icon: "chevrons-up-down",
        kind: RibbonGroupKind::Commands(LIVE_NAV_COMMANDS),
        priority: 1,
    },
    RibbonGroupSpec {
        id: "live_server",
        title_key: "ribbon-group-server",
        collapsed_icon: "globe",
        kind: RibbonGroupKind::Commands(LIVE_SERVER_COMMANDS),
        priority: 0,
    },
];

fn compute_group_layouts(
    groups: &[RibbonGroupSpec],
    available_width: f32,
) -> Vec<RibbonGroupLayout> {
    let mut layouts = vec![RibbonGroupLayout::Full; groups.len()];
    let total_width = |layouts: &[RibbonGroupLayout]| -> f32 {
        groups
            .iter()
            .zip(layouts.iter())
            .map(|(group, layout)| group.width(*layout))
            .sum::<f32>()
            + (groups.len() as f32 * GROUP_SEPARATOR_WIDTH)
    };

    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|&index| (groups[index].priority, usize::MAX - index));

    for &index in &order {
        if total_width(&layouts) <= available_width {
            return layouts;
        }
        layouts[index] = RibbonGroupLayout::Compact;
    }

    for &index in &order {
        if total_width(&layouts) <= available_width {
            return layouts;
        }
        if matches!(groups[index].kind, RibbonGroupKind::Commands(_)) {
            layouts[index] = RibbonGroupLayout::Collapsed;
        }
    }

    layouts
}

impl ProjectorCraftApp {
    pub(crate) fn draw_ribbon(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, theme.toolbar_fill);

        ui.horizontal(|ui| {
            ui.add_space(10.0);
            if Self::flat_icon_button(ui, "save", &self.i18n.t("ribbon-tooltip-save"), 26.0, &theme)
                .clicked()
            {
                self.handle_ribbon_command(RibbonCommand::Save);
            }
            if Self::flat_icon_button(ui, "undo", &self.i18n.t("ribbon-tooltip-undo"), 26.0, &theme)
                .clicked()
            {
                self.handle_ribbon_command(RibbonCommand::Undo);
            }
            if Self::flat_icon_button(ui, "redo", &self.i18n.t("ribbon-tooltip-redo"), 26.0, &theme)
                .clicked()
            {
                self.handle_ribbon_command(RibbonCommand::Redo);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let icon = if self.dark_mode { "sun" } else { "moon" };
                if Self::flat_icon_button(
                    ui,
                    icon,
                    &self.i18n.t("ribbon-tooltip-dark-mode"),
                    26.0,
                    &theme,
                )
                .clicked()
                {
                    self.set_dark_mode(!self.dark_mode, ctx);
                }

                let mut selected_locale = None;
                let current_locale = self.i18n.locale();
                let language_response = Self::flat_icon_button(
                    ui,
                    "globe",
                    &self.i18n.t("ribbon-tooltip-language"),
                    26.0,
                    &theme,
                );
                egui::Popup::menu(&language_response).show(|ui| {
                    for locale in AppLocale::ALL {
                        let label = format!("{} ({})", locale.native_name(), locale.code());
                        if ui
                            .selectable_label(current_locale == locale, label)
                            .clicked()
                        {
                            selected_locale = Some(locale);
                            ui.close();
                        }
                    }
                });
                if let Some(locale) = selected_locale {
                    self.set_language(locale);
                }
            });
        });

        ui.painter().hline(
            ui.available_rect_before_wrap().x_range(),
            ui.available_rect_before_wrap().bottom(),
            egui::Stroke::new(1.0, theme.border),
        );

        ui.horizontal(|ui| {
            ui.add_space(10.0);
            let file_label = self.i18n.t("ribbon-tab-file");
            let (file_rect, file_response) =
                ui.allocate_exact_size(egui::vec2(86.0, 32.0), egui::Sense::click());
            let file_fill = if file_response.is_pointer_button_down_on() {
                theme.backstage_rail_active
            } else if file_response.hovered() {
                theme.backstage_rail_hover
            } else {
                theme.backstage_rail_fill
            };
            let file_stroke_color = if file_response.hovered() {
                theme.backstage_rail_accent
            } else {
                theme.backstage_rail_border
            };
            let file_rounding = egui::CornerRadius {
                nw: 5,
                ne: 5,
                sw: 0,
                se: 0,
            };
            ui.painter().rect_filled(file_rect, file_rounding, file_fill);
            ui.painter().rect_stroke(
                file_rect,
                file_rounding,
                egui::Stroke::new(1.0, file_stroke_color),
                egui::StrokeKind::Inside,
            );
            let mut file_child = ui.new_child(egui::UiBuilder::new().max_rect(file_rect));
            file_child.centered_and_justified(|ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&file_label)
                            .strong()
                            .color(theme.backstage_rail_text),
                    )
                    .selectable(false),
                );
            });
            if file_response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if file_response.clicked() {
                self.open_backstage(BackstageTab::Start);
            }
            ui.add_space(6.0);

            for mode in [
                RibbonMode::Songs,
                RibbonMode::Modules,
                RibbonMode::Session,
                RibbonMode::Live,
            ] {
                let selected = self.active_mode == mode;
                let mode_label = self.i18n.t(mode.label_key());
                let (tab_rect, response) =
                    ui.allocate_exact_size(egui::vec2(128.0, 34.0), egui::Sense::click());
                let tab_rounding = egui::CornerRadius {
                    nw: 5,
                    ne: 5,
                    sw: 0,
                    se: 0,
                };
                if response.is_pointer_button_down_on() {
                    ui.painter()
                        .rect_filled(tab_rect, tab_rounding, theme.selection_fill);
                } else if response.hovered() {
                    ui.painter()
                        .rect_filled(tab_rect, tab_rounding, theme.hover_fill);
                }
                let mut tab_text = egui::RichText::new(&mode_label).color(
                    if selected || response.hovered() {
                        theme.accent
                    } else {
                        theme.text_primary
                    },
                );
                if selected {
                    tab_text = tab_text.strong();
                }
                let mut tab_child = ui.new_child(egui::UiBuilder::new().max_rect(tab_rect));
                tab_child.centered_and_justified(|ui| {
                    ui.add(egui::Label::new(tab_text).selectable(false));
                });
                if selected {
                    ui.painter().line_segment(
                        [
                            egui::pos2(tab_rect.left() + 8.0, tab_rect.bottom() - 2.0),
                            egui::pos2(tab_rect.right() - 8.0, tab_rect.bottom() - 2.0),
                        ],
                        egui::Stroke::new(3.0, theme.accent),
                    );
                } else if response.hovered() {
                    ui.painter().line_segment(
                        [
                            egui::pos2(tab_rect.left() + 14.0, tab_rect.bottom() - 2.0),
                            egui::pos2(tab_rect.right() - 14.0, tab_rect.bottom() - 2.0),
                        ],
                        egui::Stroke::new(2.0, theme.accent.gamma_multiply(0.45)),
                    );
                }
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    self.active_mode = mode;
                    self.status_message = self.i18n.t_one("status-view-selected", "view", mode_label);
                }
            }
        });

        let toolbar_width = ui.available_width();
        let inner_width = (toolbar_width - 20.0).max(100.0);
        ui.allocate_ui(egui::vec2(toolbar_width, 92.0), |ui| {
            ui.set_min_width(toolbar_width);
            egui::Frame::new()
                .fill(theme.toolbar_fill)
                .stroke(egui::Stroke::new(1.0, theme.border))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_min_width(inner_width);
                    ui.horizontal(|ui| {
                        self.draw_ribbon_commands(ui, inner_width);
                    });
                });
        });
    }

    fn draw_ribbon_commands(&mut self, ui: &mut egui::Ui, available_width: f32) {
        let groups = match self.active_mode {
            RibbonMode::Songs => SONGS_GROUPS,
            RibbonMode::Modules => MODULES_GROUPS,
            RibbonMode::Session => SESSION_GROUPS,
            RibbonMode::Live => LIVE_GROUPS,
        };
        let layouts = compute_group_layouts(groups, available_width);
        for (group, layout) in groups.iter().zip(layouts) {
            self.draw_ribbon_group(ui, group, layout);
        }
    }

    fn draw_ribbon_group(
        &mut self,
        ui: &mut egui::Ui,
        group: &RibbonGroupSpec,
        layout: RibbonGroupLayout,
    ) {
        let theme = self.theme.clone();
        let group_title = self.i18n.t(group.title_key);
        let group_width = group.width(layout);

        ui.allocate_ui(egui::vec2(group_width, 82.0), |ui| {
            ui.vertical(|ui| {
                match (group.kind, layout) {
                    (RibbonGroupKind::Commands(commands), RibbonGroupLayout::Full) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for &command in commands {
                                self.draw_large_ribbon_command(ui, command, &theme);
                            }
                        });
                    }
                    (RibbonGroupKind::Commands(commands), RibbonGroupLayout::Compact) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for chunk in commands.chunks(3) {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for &command in chunk {
                                        self.draw_compact_ribbon_command(ui, command, &theme);
                                    }
                                });
                            }
                        });
                    }
                    (RibbonGroupKind::Commands(commands), RibbonGroupLayout::Collapsed) => {
                        self.draw_collapsed_command_group(
                            ui,
                            group.id,
                            group.collapsed_icon,
                            &group_title,
                            commands,
                            &theme,
                        );
                    }
                    (RibbonGroupKind::SongViewSwitch, RibbonGroupLayout::Full) => {
                        self.draw_song_view_radio_stack(ui, false, &theme);
                    }
                    (RibbonGroupKind::SongViewSwitch, RibbonGroupLayout::Compact) => {
                        self.draw_song_view_radio_stack(ui, true, &theme);
                    }
                    (RibbonGroupKind::SongViewSwitch, RibbonGroupLayout::Collapsed) => {
                        self.draw_song_view_radio_stack(ui, true, &theme);
                    }
                }

                ui.vertical_centered(|ui| {
                    let footer = if layout == RibbonGroupLayout::Compact
                        && matches!(group.kind, RibbonGroupKind::SongViewSwitch)
                    {
                        String::new()
                    } else {
                        group_title
                    };
                    ui.label(egui::RichText::new(footer).color(theme.text_muted).small());
                });
            });
        });
        ui.separator();
    }

    fn is_command_active(&self, command: RibbonCommand) -> bool {
        match command {
            RibbonCommand::Properties => {
                self.active_mode == RibbonMode::Songs && self.properties_visible
            }
            RibbonCommand::Projector => self.beamer_window_open,
            RibbonCommand::Blackout => self.live_state.blackout,
            RibbonCommand::Clear => self.live_state.clear_text,
            _ => false,
        }
    }

    fn draw_large_ribbon_command(
        &mut self,
        ui: &mut egui::Ui,
        command: RibbonCommand,
        theme: &ThemeConfig,
    ) {
        let label = self.i18n.t(command.label_key());
        let width = if command.is_primary() {
            PRIMARY_BUTTON_WIDTH
        } else {
            SECONDARY_BUTTON_WIDTH
        };
        let selected = self.is_command_active(command);
        let response = Self::large_ribbon_button(
            ui,
            command.icon(),
            &label,
            width,
            command.is_primary(),
            selected,
            theme,
        );
        if response.clicked() {
            self.handle_ribbon_command(command);
        }
    }

    fn draw_compact_ribbon_command(
        &mut self,
        ui: &mut egui::Ui,
        command: RibbonCommand,
        theme: &ThemeConfig,
    ) {
        let label = self.i18n.t(command.label_key());
        let selected = self.is_command_active(command);
        let response = Self::stacked_ribbon_row_button(
            ui,
            command.icon(),
            &label,
            STACK_COLUMN_WIDTH,
            selected,
            false,
            theme,
        );
        if response.clicked() {
            self.handle_ribbon_command(command);
        }
    }

    fn draw_collapsed_command_group(
        &mut self,
        ui: &mut egui::Ui,
        _group_id: &str,
        icon: &str,
        group_title: &str,
        commands: &[RibbonCommand],
        theme: &ThemeConfig,
    ) {
        let dropdown_label = format!("{group_title} ▾");
        let response = Self::large_ribbon_button(
            ui,
            icon,
            &dropdown_label,
            COLLAPSED_GROUP_WIDTH,
            false,
            false,
            theme,
        );
        let mut clicked_command = None;
        egui::Popup::menu(&response).show(|ui| {
            for &command in commands {
                let label = self.i18n.t(command.label_key());
                if ui
                    .add(egui::Button::image_and_text(
                        icon_image(command.icon(), 16.0, theme.text_primary),
                        &label,
                    ))
                    .clicked()
                {
                    clicked_command = Some(command);
                    ui.close();
                }
            }
        });
        if let Some(command) = clicked_command {
            self.handle_ribbon_command(command);
        }
    }

    fn draw_song_view_radio_stack(
        &mut self,
        ui: &mut egui::Ui,
        icon_only: bool,
        theme: &ThemeConfig,
    ) {
        let items = [
            (
                SongViewMode::SongView,
                "presentation",
                self.i18n.t("cmd-song-view"),
            ),
            (
                SongViewMode::ChordProEditor,
                "square-pen",
                self.i18n.t("cmd-chordpro-editor"),
            ),
            (
                SongViewMode::ArrangementEditor,
                "list-music",
                self.i18n.t("cmd-arrangement-editor"),
            ),
        ];
        let row_width = if icon_only {
            VIEW_SWITCH_COMPACT_WIDTH
        } else {
            VIEW_SWITCH_FULL_WIDTH
        };
        let mut selected_mode = None;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (mode, icon, label) in items {
                let selected = self.song_view_mode == mode;
                let response = Self::stacked_ribbon_row_button(
                    ui, icon, &label, row_width, selected, icon_only, theme,
                );
                if response.clicked() {
                    selected_mode = Some(mode);
                }
            }
        });
        if let Some(mode) = selected_mode {
            self.set_song_view_mode(mode);
        }
    }

    fn stacked_ribbon_row_button(
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        width: f32,
        selected: bool,
        icon_only: bool,
        theme: &ThemeConfig,
    ) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::click());
        if selected || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4.0, theme.selection_fill);
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0, theme.accent),
                egui::StrokeKind::Inside,
            );
            if selected {
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left() + 2.0, rect.top() + 3.0),
                        egui::pos2(rect.left() + 2.0, rect.bottom() - 3.0),
                    ],
                    egui::Stroke::new(2.5, theme.accent),
                );
            }
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 4.0, theme.hover_fill);
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
        }

        let icon_tint = if selected || response.hovered() {
            theme.accent
        } else {
            theme.text_primary
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        if icon_only {
            child.centered_and_justified(|ui| {
                ribbon_icon(ui, icon, 14.0, icon_tint);
            });
        } else {
            child.horizontal_centered(|ui| {
                ui.add_space(7.0);
                ribbon_icon(ui, icon, 14.0, icon_tint);
                ui.add_space(2.0);
                let mut text = egui::RichText::new(label)
                    .size(11.5)
                    .color(theme.text_primary);
                if selected {
                    text = text.strong();
                }
                ui.add(egui::Label::new(text).truncate().selectable(false));
            });
        }

        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if icon_only {
            response.on_hover_text(label)
        } else {
            response
        }
    }

    fn flat_icon_button(
        ui: &mut egui::Ui,
        icon: &str,
        tooltip: &str,
        size: f32,
        theme: &ThemeConfig,
    ) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
        if response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4.0, theme.selection_fill);
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0, theme.accent),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 4.0, theme.hover_fill);
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
        }
        let icon_tint = if response.hovered() {
            theme.accent
        } else {
            theme.text_primary
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.centered_and_justified(|ui| {
            ribbon_icon(ui, icon, size * 0.55, icon_tint);
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.on_hover_text(tooltip)
    }

    fn large_ribbon_button(
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        width: f32,
        primary: bool,
        selected: bool,
        theme: &ThemeConfig,
    ) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 64.0), egui::Sense::click());
        let radius = if primary { 5.0 } else { 4.0 };
        if selected || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, radius, theme.selection_fill);
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.0, theme.accent),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(rect, radius, theme.hover_fill);
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.0, theme.accent.gamma_multiply(0.6)),
                egui::StrokeKind::Inside,
            );
        }
        let icon_tint = if selected || response.hovered() {
            theme.accent
        } else {
            theme.text_primary
        };
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(3.0, 5.0)))
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        child.vertical_centered(|ui| {
            ribbon_icon(ui, icon, 24.0, icon_tint);
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(label)
                        .color(theme.text_primary)
                        .size(11.0),
                )
                .selectable(false),
            );
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response
    }

    fn handle_ribbon_command(&mut self, command: RibbonCommand) {
        let command_label = self.i18n.t(command.label_key());
        if self.active_mode == RibbonMode::Modules {
            match command {
                RibbonCommand::NewModule => self.create_new_module(),
                RibbonCommand::DuplicateModule => self.duplicate_selected_module(),
                RibbonCommand::SaveModule => self.save_selected_module(),
                RibbonCommand::DeleteModule => self.delete_selected_module(),
                _ => {}
            }
            return;
        }
        if self.active_mode == RibbonMode::Live {
            match command {
                RibbonCommand::ServerSettings => {
                    self.active_settings_section = SettingsSection::DisplaySetup;
                    self.open_backstage(BackstageTab::Options);
                }
                RibbonCommand::Projector => {
                    self.beamer_window_open = !self.beamer_window_open;
                }
                RibbonCommand::Blackout => self.toggle_live_blackout(),
                RibbonCommand::Previous => self.live_previous_section(),
                RibbonCommand::Next => self.live_next_section(),
                RibbonCommand::Clear => self.toggle_live_clear_text(),
                _ => {
                    self.status_message =
                        self.i18n
                            .t_one("status-command-selected", "command", command_label);
                }
            }
            return;
        }
        if self.active_mode != RibbonMode::Songs {
            self.status_message =
                self.i18n
                    .t_one("status-command-selected", "command", command_label);
            return;
        }

        match command {
            RibbonCommand::Properties => {
                self.properties_visible = !self.properties_visible;
                self.status_message = if self.properties_visible {
                    self.i18n.t("status-properties-shown")
                } else {
                    self.i18n.t("status-properties-hidden")
                };
            }
            RibbonCommand::NewSong => self.new_song(),
            RibbonCommand::Open => self.open_song(),
            RibbonCommand::Save => self.save_song(false),
            RibbonCommand::Delete => self.request_song_delete(),
            RibbonCommand::Print => self.export_current_song_as_pdf(),
            _ => {
                self.status_message =
                    self.i18n
                        .t_one("status-command-selected", "command", command_label);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total_ribbon_width(groups: &[RibbonGroupSpec], layouts: &[RibbonGroupLayout]) -> f32 {
        groups
            .iter()
            .zip(layouts)
            .map(|(group, layout)| group.width(*layout))
            .sum::<f32>()
            + (groups.len() as f32 * GROUP_SEPARATOR_WIDTH)
    }

    #[test]
    fn responsive_ribbon_compacts_and_collapses_gracefully() {
        let wide = compute_group_layouts(SONGS_GROUPS, 1400.0);
        assert!(wide.iter().all(|layout| *layout == RibbonGroupLayout::Full));

        let medium = compute_group_layouts(SONGS_GROUPS, 760.0);
        assert!(total_ribbon_width(SONGS_GROUPS, &medium) <= 760.0);
        // Song view switch stays readable with labels at medium width.
        assert_eq!(medium[2], RibbonGroupLayout::Full);

        let narrow = compute_group_layouts(SONGS_GROUPS, 420.0);
        assert!(total_ribbon_width(SONGS_GROUPS, &narrow) <= 420.0);
        assert!(narrow.contains(&RibbonGroupLayout::Collapsed));
    }

    #[test]
    fn ribbon_buttons_highlight_with_pointer_cursor_on_hover_and_clear_on_mouseout() {
        let ctx = egui::Context::default();
        let theme = ThemeConfig::light();
        theme.apply(&ctx);

        let mut large_rect = egui::Rect::NOTHING;
        let mut flat_rect = egui::Rect::NOTHING;

        // Pass 1: discover rendered button rects without pointer interaction.
        let mut out_init = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        large_rect = ProjectorCraftApp::large_ribbon_button(
                            ui, "save", "Save", 60.0, false, false, &theme,
                        )
                        .rect;
                        flat_rect =
                            ProjectorCraftApp::flat_icon_button(ui, "undo", "Undo", 16.0, &theme)
                                .rect;
                    });
                });
            },
        );
        out_init.textures_delta.clear();

        // Pass 2: hover over the large ribbon button.
        let mut large_hovered = false;
        let mut out_large = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 200.0),
                )),
                events: vec![egui::Event::PointerMoved(large_rect.center())],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        large_hovered = ProjectorCraftApp::large_ribbon_button(
                            ui, "save", "Save", 60.0, false, false, &theme,
                        )
                        .hovered();
                        let _ =
                            ProjectorCraftApp::flat_icon_button(ui, "undo", "Undo", 16.0, &theme);
                    });
                });
            },
        );
        out_large.textures_delta.clear();
        assert!(
            large_hovered,
            "large_ribbon_button must detect hover instead of losing it to inner widgets"
        );
        assert_eq!(
            out_large.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "hovering a ribbon button must switch cursor to PointingHand"
        );

        // Pass 3: hover over the quick-access flat icon button.
        let mut flat_hovered = false;
        let mut out_flat = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 200.0),
                )),
                events: vec![egui::Event::PointerMoved(flat_rect.center())],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let _ = ProjectorCraftApp::large_ribbon_button(
                            ui, "save", "Save", 60.0, false, false, &theme,
                        );
                        flat_hovered =
                            ProjectorCraftApp::flat_icon_button(ui, "undo", "Undo", 16.0, &theme)
                                .hovered();
                    });
                });
            },
        );
        out_flat.textures_delta.clear();
        assert!(
            flat_hovered,
            "flat_icon_button must detect hover instead of losing it to inner widgets"
        );
        assert_eq!(
            out_flat.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "hovering a quick-access icon button must switch cursor to PointingHand"
        );

        // Pass 4: move pointer away (mouseout) -> hover clears and cursor returns to default.
        let mut still_hovered = true;
        let mut out_away = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 200.0),
                )),
                events: vec![egui::Event::PointerMoved(egui::pos2(900.0, 180.0))],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let a = ProjectorCraftApp::large_ribbon_button(
                            ui, "save", "Save", 60.0, false, false, &theme,
                        )
                        .hovered();
                        let b =
                            ProjectorCraftApp::flat_icon_button(ui, "undo", "Undo", 16.0, &theme)
                                .hovered();
                        still_hovered = a || b;
                    });
                });
            },
        );
        out_away.textures_delta.clear();
        assert!(
            !still_hovered,
            "hover state must clear cleanly when pointer leaves buttons"
        );
        assert_ne!(
            out_away.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "cursor must reset when pointer moves off clickable elements"
        );
    }
}
