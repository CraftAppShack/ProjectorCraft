pub mod ai_lyrics;
pub mod audio_tags;
pub mod categories;
pub mod chat;
pub mod chordpro;
pub mod data;
pub mod export;
pub mod genres;
pub mod guitarpro;
pub mod import_reconcile;
pub mod karaoke_midi;
pub mod library;
pub mod lilypond;
pub mod live;
pub mod lrc;
pub mod lyricsfile;
pub mod media;
pub mod model;
pub mod module;
pub mod musicxml;
pub mod onsong;
pub mod openlp;
pub mod openlyrics;
pub mod opensong;
pub mod plugin;
pub mod powerpraise;
pub mod pptx;
pub mod propresenter;
pub mod quelea;
pub mod rtf;
pub mod sbom;
pub mod session;
pub mod songbeamer;
pub mod songbookpro;
pub mod songselect;
pub mod subtitles;
pub mod ultrastar;
pub mod users;

pub fn add(left: u64, right: u64) -> u64 {
    left + right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_works() {
        let result = add(2, 2);
        assert_eq!(result, 4);
    }
}
