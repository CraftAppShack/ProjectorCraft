pub struct SectionTypeMeta {
    pub section_type: &'static str,
    pub default_label: &'static str,
    pub id_prefix: &'static str,
}

pub const SECTION_TYPE_METADATA: &[SectionTypeMeta] = &[
    SectionTypeMeta {
        section_type: "verse",
        default_label: "Verse",
        id_prefix: "v",
    },
    SectionTypeMeta {
        section_type: "chorus",
        default_label: "Chorus",
        id_prefix: "c",
    },
    SectionTypeMeta {
        section_type: "refrain",
        default_label: "Refrain",
        id_prefix: "r",
    },
    SectionTypeMeta {
        section_type: "pre_chorus",
        default_label: "Pre-Chorus",
        id_prefix: "pc",
    },
    SectionTypeMeta {
        section_type: "post_chorus",
        default_label: "Post-Chorus",
        id_prefix: "poc",
    },
    SectionTypeMeta {
        section_type: "bridge",
        default_label: "Bridge",
        id_prefix: "b",
    },
    SectionTypeMeta {
        section_type: "intro",
        default_label: "Intro",
        id_prefix: "i",
    },
    SectionTypeMeta {
        section_type: "outro",
        default_label: "Outro",
        id_prefix: "o",
    },
    SectionTypeMeta {
        section_type: "coda",
        default_label: "Coda",
        id_prefix: "co",
    },
    SectionTypeMeta {
        section_type: "interlude",
        default_label: "Interlude",
        id_prefix: "in",
    },
    SectionTypeMeta {
        section_type: "break",
        default_label: "Break",
        id_prefix: "br",
    },
];

pub const SECTION_TYPES: &[&str] = &[
    "verse",
    "chorus",
    "refrain",
    "pre_chorus",
    "post_chorus",
    "bridge",
    "intro",
    "outro",
    "coda",
    "interlude",
    "break",
];

pub const ARRANGEMENT_SECTION_TYPES: &[&str] = &[
    "verse",
    "chorus",
    "refrain",
    "pre_chorus",
    "post_chorus",
    "bridge",
    "intro",
    "outro",
    "coda",
    "instrumental",
    "interlude",
    "break",
];

pub const START_DIRECTIVES: &[(&str, &str)] = &[
    ("sov", "verse"),
    ("startofverse", "verse"),
    ("soc", "chorus"),
    ("startofchorus", "chorus"),
    ("sor", "refrain"),
    ("startofrefrain", "refrain"),
    ("sob", "bridge"),
    ("startofbridge", "bridge"),
    ("startofprechorus", "pre_chorus"),
    ("startofpostchorus", "post_chorus"),
    ("startofintro", "intro"),
    ("startofoutro", "outro"),
    ("startofcoda", "coda"),
    ("startofinterlude", "interlude"),
    ("startofbreak", "break"),
    ("startofpart", "custom"),
];

pub const END_DIRECTIVES: &[&str] = &[
    "eov",
    "endofverse",
    "eoc",
    "endofchorus",
    "eor",
    "endofrefrain",
    "eob",
    "endofbridge",
    "endofprechorus",
    "endofpostchorus",
    "endofintro",
    "endofoutro",
    "endofcoda",
    "endofinterlude",
    "endofbreak",
    "endofpart",
];

/// Ordered prefix-to-section-type mapping (more specific prefixes like `pre-chorus` first).
pub const HEADING_PREFIXES: &[(&str, &str)] = &[
    ("pre-chorus", "pre_chorus"),
    ("pre chorus", "pre_chorus"),
    ("pre-refrain", "pre_chorus"),
    ("pre refrain", "pre_chorus"),
    ("post-chorus", "post_chorus"),
    ("post chorus", "post_chorus"),
    ("post-refrain", "post_chorus"),
    ("post refrain", "post_chorus"),
    ("verse", "verse"),
    ("strophe", "verse"),
    ("chorus", "chorus"),
    ("refrain", "refrain"),
    ("bridge", "bridge"),
    ("intro", "intro"),
    ("outro", "outro"),
    ("coda", "coda"),
    ("interlude", "interlude"),
    ("zwischenspiel", "interlude"),
    ("break", "break"),
];

/// ChordPro metadata directives omitted from the songbook lyrics view.
pub const METADATA_DIRECTIVES: &[&str] = &[
    "t",
    "title",
    "st",
    "subtitle",
    "artist",
    "composer",
    "lyricist",
    "copyright",
    "key",
    "tempo",
    "time",
    "capo",
    "meta",
];
