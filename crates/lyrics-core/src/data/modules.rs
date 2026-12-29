use crate::plugin::DisplayTarget;

/// Supported preset positions per display target.
pub const MODULE_POSITION_PRESETS: &[&str] = &[
    "top",
    "top-10",
    "center",
    "bottom",
    "bottom-10",
];

/// Displays with configurable position presets in the Module editor.
pub const MODULE_POSITION_DISPLAYS: &[DisplayTarget] = &[
    DisplayTarget::Beamer,
    DisplayTarget::Stream,
    DisplayTarget::Musician,
    DisplayTarget::Audience,
];
