use eframe::egui;
use lyrics_core::chordpro::{extract_chords, is_chord_tag};
use lyrics_core::data::music::{DIATONIC_KEY_CHORDS, MUSICAL_KEYS};

pub(crate) fn draw_quick_insert_row(
    ui: &mut egui::Ui,
    text: &str,
    key: &str,
    id: egui::Id,
) -> Option<String> {
    let chords = quick_chord_stock(text, key);
    let mut inserted = None;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            for chord in chords {
                if ui.small_button(&chord).clicked() {
                    inserted = Some(chord);
                }
            }
        });
    });
    inserted
}

fn quick_chord_stock(text: &str, key: &str) -> Vec<String> {
    let mut chords = base_chords_for_key(key);
    for chord in extract_chords(text) {
        if !chords.contains(&chord) {
            chords.push(chord);
        }
    }
    chords
}

fn base_chords_for_key(key: &str) -> Vec<String> {
    let key_index = MUSICAL_KEYS.iter().position(|note| *note == key).unwrap_or(0);
    DIATONIC_KEY_CHORDS
        .iter()
        .map(|&(semitones, minor)| {
            let note = MUSICAL_KEYS[(key_index + semitones) % MUSICAL_KEYS.len()];
            format!("[{note}{}]", if minor { "m" } else { "" })
        })
        .collect()
}

pub(crate) fn apply_quick_insert(
    ui: &egui::Ui,
    text: &mut String,
    output: &mut egui::text_edit::TextEditOutput,
    chord: &str,
    cursor_id: egui::Id,
) {
    let range = ui
        .ctx()
        .data(|data| data.get_temp::<egui::text::CCursorRange>(cursor_id))
        .or(output.cursor_range)
        .unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::end_of_str(text)));
    let (updated_text, cursor) = insert_chord_at_cursor(text, range, chord);
    *text = updated_text;
    output
        .state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(cursor),
        )));
    output.state.clone().store(ui.ctx(), output.response.id);
    output.response.request_focus();
    output.response.mark_changed();
}

pub(crate) fn remember_cursor_on_blur(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    cursor_id: egui::Id,
) {
    if (output.response.has_focus() || output.response.lost_focus())
        && let Some(range) = output.cursor_range
    {
        ui.ctx().data_mut(|data| data.insert_temp(cursor_id, range));
    }
}

fn insert_chord_at_cursor(
    text: &str,
    range: egui::text::CCursorRange,
    chord: &str,
) -> (String, usize) {
    let sorted = range.as_sorted_char_range();
    let selected = text
        .chars()
        .skip(sorted.start.0)
        .take(sorted.end.0.saturating_sub(sorted.start.0))
        .collect::<String>();
    let (start, end) = if !range.is_empty() && is_chord_tag(&selected) {
        (sorted.start.0, sorted.end.0)
    } else {
        let cursor = range.primary.index.0;
        (cursor, cursor)
    };

    let mut chars = text.chars().collect::<Vec<_>>();
    chars.splice(start..end, chord.chars());
    let cursor = start + chord.chars().count();
    (chars.into_iter().collect(), cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_at_cursor_and_clears_non_chord_selection() {
        let range =
            egui::text::CCursorRange::two(egui::text::CCursor::new(6), egui::text::CCursor::new(2));

        let (text, cursor) = insert_chord_at_cursor("A text", range, "[C]");

        assert_eq!(text, "A [C]text");
        assert_eq!(cursor, 5);
    }

    #[test]
    fn replaces_selected_chord_tag() {
        let range =
            egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(4));

        let (text, cursor) = insert_chord_at_cursor("[Am]text", range, "[C7]");

        assert_eq!(text, "[C7]text");
        assert_eq!(cursor, 4);
    }

    #[test]
    fn quick_chord_stock_starts_with_key_harmony() {
        assert_eq!(
            quick_chord_stock("", "C"),
            ["[C]", "[F]", "[G]", "[Am]", "[Em]", "[Dm]", "[B]"]
        );
        assert_eq!(
            quick_chord_stock("[C] [Am] [C7]", "C"),
            ["[C]", "[F]", "[G]", "[Am]", "[Em]", "[Dm]", "[B]", "[C7]"]
        );
    }
}
