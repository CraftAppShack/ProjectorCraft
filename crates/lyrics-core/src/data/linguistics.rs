use std::ops::RangeInclusive;

pub const NON_SYLLABIC_KANA_MARKS: &[char] = &['\u{3099}', '\u{309a}', '\u{30fc}'];

pub const SYLLABIC_SCRIPT_RANGES: &[RangeInclusive<char>] = &[
    '\u{3040}'..='\u{309f}',
    '\u{30a0}'..='\u{30ff}',
    '\u{31f0}'..='\u{31ff}',
    '\u{ac00}'..='\u{d7a3}',
    '\u{3400}'..='\u{4dbf}',
    '\u{4e00}'..='\u{9fff}',
    '\u{f900}'..='\u{faff}',
];

pub const VOWEL_CHARS: &[char] = &[
    'a', 'e', 'i', 'o', 'u', 'y', '\u{00e0}', '\u{00e1}', '\u{00e2}', '\u{00e3}', '\u{00e4}',
    '\u{00e5}', '\u{00e6}', '\u{00e8}', '\u{00e9}', '\u{00ea}', '\u{00eb}', '\u{00ec}', '\u{00ed}',
    '\u{00ee}', '\u{00ef}', '\u{00f2}', '\u{00f3}', '\u{00f4}', '\u{00f5}', '\u{00f6}', '\u{00f8}',
    '\u{00f9}', '\u{00fa}', '\u{00fb}', '\u{00fc}', '\u{00fd}', '\u{00ff}', '\u{0101}', '\u{0103}',
    '\u{0105}', '\u{0113}', '\u{0115}', '\u{0117}', '\u{0119}', '\u{011b}', '\u{0129}', '\u{012b}',
    '\u{012d}', '\u{012f}', '\u{0131}', '\u{014d}', '\u{014f}', '\u{0151}', '\u{0153}', '\u{0169}',
    '\u{016b}', '\u{016d}', '\u{016f}', '\u{0171}', '\u{0173}', '\u{0175}', '\u{0177}', '\u{0250}',
    '\u{0251}', '\u{0252}', '\u{0254}', '\u{0259}', '\u{025b}', '\u{0268}', '\u{026a}', '\u{028a}',
    '\u{028b}', '\u{0292}', '\u{0430}', '\u{0435}', '\u{0451}', '\u{0438}', '\u{0439}', '\u{043e}',
    '\u{0443}', '\u{044b}', '\u{044d}', '\u{044e}', '\u{044f}', '\u{0456}', '\u{0457}', '\u{0454}',
    '\u{03b1}', '\u{03b5}', '\u{03b7}', '\u{03b9}', '\u{03bf}', '\u{03c5}', '\u{03c9}',
];

pub fn is_syllabic_character(character: char) -> bool {
    if NON_SYLLABIC_KANA_MARKS.contains(&character) {
        return false;
    }
    SYLLABIC_SCRIPT_RANGES
        .iter()
        .any(|range| range.contains(&character))
}

pub fn is_vowel(character: char) -> bool {
    character
        .to_lowercase()
        .next()
        .is_some_and(|lower| VOWEL_CHARS.contains(&lower))
}
