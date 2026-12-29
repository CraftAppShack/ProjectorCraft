pub const MUSICAL_KEYS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

pub const SONGBOOKPRO_KEYS: [&str; 12] = [
    "A", "A#", "B", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#",
];

/// Semitone offset from tonic and whether the triad is minor (I, IV, V, vi, iii, ii, vii).
pub const DIATONIC_KEY_CHORDS: [(usize, bool); 7] = [
    (0, false),
    (5, false),
    (7, false),
    (9, true),
    (4, true),
    (2, true),
    (11, false),
];

/// Valid chord root/bass letters including German `H`.
pub const CHORD_ROOT_NOTES: &[char] = &['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'];

pub const CHORD_MODIFIERS: &[&str] = &[
    "maj", "min", "dim", "aug", "sus", "add", "alt", "dom", "no3", "no5", "m", "M",
];
