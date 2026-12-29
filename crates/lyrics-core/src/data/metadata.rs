pub const CREDIT_ROLES: [&str; 8] = [
    "artist",
    "composer",
    "lyricist",
    "translator",
    "arranger",
    "publisher",
    "copyright_owner",
    "encoder",
];

/// Suggested external link and media types for `metadata.links[].type`.
/// Custom free-text types are always allowed in addition to these presets.
pub const LINK_TYPES: [&str; 13] = [
    "audiofile",
    "videofile",
    "youtube",
    "spotify",
    "soundcloud",
    "applemusic",
    "deezer",
    "amazonmusic",
    "dmx",
    "musicsheet",
    "background",
    "internet",
    "image",
];

/// Internationally established rights and registration identifier schemes for `metadata.legal_refs[].scheme`.
/// Custom free-text schemes are always allowed in addition to these presets.
pub const LEGAL_REF_SCHEMES: [&str; 14] = [
    "CCLI",
    "ISWC",
    "ISRC",
    "GEMA",
    "AKM",
    "SUISA",
    "ASCAP",
    "BMI",
    "PRS",
    "SACEM",
    "SIAE",
    "SGAE",
    "IPI",
    "EAN/UPC",
];
