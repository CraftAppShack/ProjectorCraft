/// Preferred cross-platform sans-serif UI fonts, ordered by legibility.
pub const PREFERRED_UI_FONTS: &[&str] = &[
    "Inter",
    "Noto Sans",
    "Segoe UI",
    "Ubuntu",
    "Cantarell",
    "DejaVu Sans",
    "Liberation Sans",
    "Roboto",
    "Carlito",
    "Arial",
    "Helvetica Neue",
    "Verdana",
];

/// Substrings identifying icon/symbol font families excluded from the UI text font picker.
pub const EXCLUDED_UI_FONT_SUBSTRINGS: &[&str] = &[
    "awesome",
    "symbol",
    "emoji",
    "dingbat",
    "wingding",
    "webding",
    "opensymbol",
    "math",
];
