#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportFormatId {
    SongbookProV1,
    ChordPro,
    OpenLyrics,
    SongBeamer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportFormatDescriptor {
    pub id: ImportFormatId,
    pub name_key: &'static str,
    pub description_key: &'static str,
    pub extensions: &'static [&'static str],
    pub implemented: bool,
}

pub const IMPORT_FORMATS: &[ImportFormatDescriptor] = &[
    ImportFormatDescriptor {
        id: ImportFormatId::SongbookProV1,
        name_key: "import-format-songbookpro-name",
        description_key: "import-format-songbookpro-desc",
        extensions: &["sync", "sbpbackup", "json"],
        implemented: true,
    },
    ImportFormatDescriptor {
        id: ImportFormatId::ChordPro,
        name_key: "import-format-chordpro-name",
        description_key: "import-format-chordpro-desc",
        extensions: &["cho", "crd", "pro", "chordpro"],
        implemented: false,
    },
    ImportFormatDescriptor {
        id: ImportFormatId::OpenLyrics,
        name_key: "import-format-openlyrics-name",
        description_key: "import-format-openlyrics-desc",
        extensions: &["xml"],
        implemented: false,
    },
    ImportFormatDescriptor {
        id: ImportFormatId::SongBeamer,
        name_key: "import-format-songbeamer-name",
        description_key: "import-format-songbeamer-desc",
        extensions: &["sng"],
        implemented: false,
    },
];

pub fn find_import_format(id: ImportFormatId) -> &'static ImportFormatDescriptor {
    IMPORT_FORMATS
        .iter()
        .find(|format| format.id == id)
        .unwrap_or(&IMPORT_FORMATS[0])
}
