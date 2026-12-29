use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RibbonMode {
    Songs,
    Modules,
    Session,
    Live,
}

impl RibbonMode {
    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Self::Songs => "mode-songs",
            Self::Modules => "mode-modules",
            Self::Session => "mode-session",
            Self::Live => "mode-live",
        }
    }
}

/// Static pale light-blue palette for the File Backstage navigation rail.
const BACKSTAGE_RAIL_FILL: egui::Color32 = egui::Color32::from_rgb(185, 215, 234);
const BACKSTAGE_RAIL_HOVER: egui::Color32 = egui::Color32::from_rgb(164, 202, 226);
const BACKSTAGE_RAIL_ACTIVE: egui::Color32 = egui::Color32::from_rgb(142, 188, 218);
const BACKSTAGE_RAIL_TEXT: egui::Color32 = egui::Color32::from_rgb(23, 47, 74);
const BACKSTAGE_RAIL_TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(102, 132, 158);
const BACKSTAGE_RAIL_ACCENT: egui::Color32 = egui::Color32::from_rgb(38, 103, 177);
const BACKSTAGE_RAIL_BORDER: egui::Color32 = egui::Color32::from_rgb(156, 191, 214);

#[derive(Clone)]
pub(crate) struct ThemeConfig {
    pub(crate) window_fill: egui::Color32,
    pub(crate) panel_fill: egui::Color32,
    pub(crate) ribbon_fill: egui::Color32,
    pub(crate) selection_fill: egui::Color32,
    pub(crate) text_primary: egui::Color32,
    pub(crate) text_muted: egui::Color32,
    pub(crate) accent: egui::Color32,
    pub(crate) border: egui::Color32,
    pub(crate) danger: egui::Color32,
    pub(crate) sidebar_fill: egui::Color32,
    pub(crate) toolbar_fill: egui::Color32,
    pub(crate) worksheet_fill: egui::Color32,
    pub(crate) hover_fill: egui::Color32,
    pub(crate) accent_tint: egui::Color32,
    pub(crate) backstage_rail_fill: egui::Color32,
    pub(crate) backstage_rail_hover: egui::Color32,
    pub(crate) backstage_rail_active: egui::Color32,
    pub(crate) backstage_rail_text: egui::Color32,
    pub(crate) backstage_rail_text_muted: egui::Color32,
    pub(crate) backstage_rail_accent: egui::Color32,
    pub(crate) backstage_rail_border: egui::Color32,
}

impl ThemeConfig {
    pub(crate) fn light() -> Self {
        Self {
            window_fill: egui::Color32::from_rgb(245, 247, 250),
            panel_fill: egui::Color32::from_rgb(255, 255, 255),
            ribbon_fill: egui::Color32::from_rgb(239, 242, 247),
            selection_fill: egui::Color32::from_rgb(220, 232, 246),
            text_primary: egui::Color32::from_rgb(32, 41, 55),
            text_muted: egui::Color32::from_rgb(90, 103, 120),
            accent: egui::Color32::from_rgb(38, 103, 177),
            border: egui::Color32::from_rgb(204, 211, 220),
            danger: egui::Color32::from_rgb(190, 45, 45),
            sidebar_fill: egui::Color32::from_rgb(248, 250, 253),
            toolbar_fill: egui::Color32::from_rgb(255, 255, 255),
            worksheet_fill: egui::Color32::from_rgb(253, 253, 254),
            hover_fill: egui::Color32::from_rgb(218, 234, 250),
            accent_tint: egui::Color32::from_rgb(46, 189, 255),
            backstage_rail_fill: BACKSTAGE_RAIL_FILL,
            backstage_rail_hover: BACKSTAGE_RAIL_HOVER,
            backstage_rail_active: BACKSTAGE_RAIL_ACTIVE,
            backstage_rail_text: BACKSTAGE_RAIL_TEXT,
            backstage_rail_text_muted: BACKSTAGE_RAIL_TEXT_MUTED,
            backstage_rail_accent: BACKSTAGE_RAIL_ACCENT,
            backstage_rail_border: BACKSTAGE_RAIL_BORDER,
        }
    }

    pub(crate) fn dark() -> Self {
        Self {
            window_fill: egui::Color32::from_rgb(27, 31, 38),
            panel_fill: egui::Color32::from_rgb(35, 40, 49),
            ribbon_fill: egui::Color32::from_rgb(43, 49, 59),
            selection_fill: egui::Color32::from_rgb(48, 76, 112),
            text_primary: egui::Color32::from_rgb(236, 240, 245),
            text_muted: egui::Color32::from_rgb(169, 180, 194),
            accent: egui::Color32::from_rgb(100, 163, 231),
            border: egui::Color32::from_rgb(75, 84, 98),
            danger: egui::Color32::from_rgb(255, 112, 112),
            sidebar_fill: egui::Color32::from_rgb(31, 36, 44),
            toolbar_fill: egui::Color32::from_rgb(39, 44, 53),
            worksheet_fill: egui::Color32::from_rgb(32, 37, 45),
            hover_fill: egui::Color32::from_rgb(54, 76, 102),
            accent_tint: egui::Color32::from_rgb(46, 189, 255),
            backstage_rail_fill: BACKSTAGE_RAIL_FILL,
            backstage_rail_hover: BACKSTAGE_RAIL_HOVER,
            backstage_rail_active: BACKSTAGE_RAIL_ACTIVE,
            backstage_rail_text: BACKSTAGE_RAIL_TEXT,
            backstage_rail_text_muted: BACKSTAGE_RAIL_TEXT_MUTED,
            backstage_rail_accent: BACKSTAGE_RAIL_ACCENT,
            backstage_rail_border: BACKSTAGE_RAIL_BORDER,
        }
    }

    pub(crate) fn for_mode(dark_mode: bool, custom_accent: Option<[u8; 3]>) -> Self {
        let mut theme = if dark_mode {
            Self::dark()
        } else {
            Self::light()
        };
        if let Some([r, g, b]) = custom_accent {
            let accent = egui::Color32::from_rgb(r, g, b);
            theme.accent = accent;
            theme.accent_tint = accent;
        }
        theme
    }

    pub(crate) fn apply(&self, ctx: &egui::Context) {
        let mut visuals = if self.window_fill == Self::light().window_fill {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };

        visuals.window_fill = self.window_fill;
        visuals.panel_fill = self.panel_fill;
        visuals.extreme_bg_color = self.panel_fill;
        visuals.faint_bg_color = self.ribbon_fill;
        visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);

        visuals.widgets.noninteractive.bg_fill = self.panel_fill;
        visuals.widgets.noninteractive.fg_stroke.color = self.text_primary;

        visuals.widgets.inactive.bg_fill = self.ribbon_fill;
        visuals.widgets.inactive.weak_bg_fill = self.ribbon_fill;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, self.border);
        visuals.widgets.inactive.fg_stroke.color = self.text_primary;

        visuals.widgets.hovered.bg_fill = self.hover_fill;
        visuals.widgets.hovered.weak_bg_fill = self.hover_fill;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, self.accent);
        visuals.widgets.hovered.fg_stroke.color = self.text_primary;
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = self.selection_fill;
        visuals.widgets.active.weak_bg_fill = self.selection_fill;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, self.accent);
        visuals.widgets.active.fg_stroke.color = self.text_primary;
        visuals.widgets.active.expansion = 0.0;

        visuals.widgets.open.bg_fill = self.selection_fill;
        visuals.widgets.open.weak_bg_fill = self.selection_fill;
        visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, self.accent);
        visuals.widgets.open.fg_stroke.color = self.text_primary;

        visuals.selection.bg_fill = self.selection_fill;
        visuals.selection.stroke.color = self.accent;
        visuals.window_stroke.color = self.border;
        visuals.error_fg_color = self.danger;
        ctx.set_visuals(visuals);
    }
}
