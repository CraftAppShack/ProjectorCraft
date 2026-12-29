use eframe::egui;
use lyrics_core::chordpro::{SongViewLine, SongViewSection, build_song_view};

use crate::app::ProjectorCraftApp;
use crate::settings::PresentationStyle;

impl ProjectorCraftApp {
    pub(crate) fn draw_song_view(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        let style = self.active_presentation_style();
        let bg_color = PresentationStyle::color32(style.background);
        let lyrics_color = PresentationStyle::color32(style.lyrics_color);
        let chord_color = PresentationStyle::color32(style.chord_color);
        let highlight_color = PresentationStyle::color32(style.highlight_color);
        let muted_color = if style.dark_mode {
            egui::Color32::from_rgb(169, 180, 194)
        } else {
            egui::Color32::from_rgb(90, 103, 120)
        };
        let badge_fill = if style.dark_mode {
            egui::Color32::from_rgb(43, 49, 59)
        } else {
            egui::Color32::from_rgb(239, 242, 247)
        };

        let active_lang = self.ensure_active_song_language();
        let sections = build_song_view(&self.editor_text);

        let title = if self.song_title.trim().is_empty() {
            self.i18n.t("song-view-untitled")
        } else {
            self.song_title.clone()
        };
        let (subtitle, layer_copyright) = self
            .song
            .languages
            .get(&active_lang)
            .map(|layer| {
                (
                    (!layer.subtitle.trim().is_empty()).then(|| layer.subtitle.trim().to_owned()),
                    (!layer.copyright.trim().is_empty()).then(|| layer.copyright.trim().to_owned()),
                )
            })
            .unwrap_or((None, None));

        let visible_credits: Vec<String> = self
            .song
            .metadata
            .credits
            .iter()
            .filter(|credit| {
                !credit.name.trim().is_empty()
                    && credit.role != "artist"
                    && credit
                        .language
                        .as_deref()
                        .is_none_or(|lang| lang.eq_ignore_ascii_case(&active_lang))
            })
            .map(|credit| format!("{}: {}", credit.role, credit.name.trim()))
            .collect();

        let copyright_line = match (
            (!self.song.metadata.copyright.trim().is_empty())
                .then(|| self.song.metadata.copyright.trim()),
            layer_copyright.as_deref(),
        ) {
            (Some(base), Some(lang_copy)) if base != lang_copy => {
                Some(format!("{base} · {lang_copy}"))
            }
            (_, Some(lang_copy)) => Some(lang_copy.to_owned()),
            (Some(base), None) => Some(base.to_owned()),
            (None, None) => None,
        };

        let mut meta_badges = Vec::new();
        if !self.song_key.trim().is_empty() {
            meta_badges.push(format!("{}: {}", self.i18n.t("song-key"), self.song_key));
        }
        if !self.song.musical.capo.trim().is_empty() && self.song.musical.capo.trim() != "0" {
            meta_badges.push(format!(
                "{}: {}",
                self.i18n.t("properties-capo"),
                self.song.musical.capo.trim()
            ));
        }
        if !self.song.musical.bpm.trim().is_empty() {
            meta_badges.push(format!(
                "{}: {}",
                self.i18n.t("properties-bpm"),
                self.song.musical.bpm.trim()
            ));
        }
        if !self.song.musical.time_signature.trim().is_empty() {
            meta_badges.push(self.song.musical.time_signature.trim().to_owned());
        }

        let empty_hint = self.i18n.t("song-view-empty");
        let artist = self.artist.trim().to_owned();

        egui::Frame::new()
            .fill(bg_color)
            .stroke(egui::Stroke::new(1.0, theme.border))
            .inner_margin(24.0)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&title)
                            .strong()
                            .size((style.lyrics_font_size + 6.0).clamp(18.0, 36.0))
                            .color(lyrics_color),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.draw_song_language_switcher(ui, false);
                    });
                });

                if let Some(subtitle) = subtitle {
                    ui.label(
                        egui::RichText::new(subtitle)
                            .italics()
                            .size(14.0)
                            .color(muted_color),
                    );
                }
                if !artist.is_empty() {
                    ui.label(
                        egui::RichText::new(&artist)
                            .size(14.0)
                            .color(muted_color),
                    );
                }
                if !visible_credits.is_empty() {
                    ui.label(
                        egui::RichText::new(visible_credits.join(" · "))
                            .size(12.5)
                            .color(muted_color),
                    );
                }
                if !meta_badges.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for badge in &meta_badges {
                            egui::Frame::new()
                                .fill(badge_fill)
                                .stroke(egui::Stroke::new(1.0, theme.border))
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(badge)
                                            .size(12.0)
                                            .color(lyrics_color),
                                    );
                                });
                        }
                    });
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(12.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let has_content = sections
                            .iter()
                            .any(|section| !section.lines.is_empty() || section.label.is_some());
                        if !has_content {
                            ui.label(egui::RichText::new(&empty_hint).color(muted_color));
                        } else {
                            for section in &sections {
                                Self::draw_song_view_section(
                                    ui,
                                    section,
                                    &style,
                                    lyrics_color,
                                    chord_color,
                                    highlight_color,
                                    muted_color,
                                );
                                ui.add_space(14.0);
                            }
                        }

                        if let Some(copyright) = copyright_line {
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(copyright)
                                    .size(11.5)
                                    .color(muted_color),
                            );
                        }
                    });
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_song_view_section(
        ui: &mut egui::Ui,
        section: &SongViewSection,
        style: &PresentationStyle,
        lyrics_color: egui::Color32,
        chord_color: egui::Color32,
        highlight_color: egui::Color32,
        muted_color: egui::Color32,
    ) {
        let is_chorus = section.section_type == "chorus";
        let indent = if is_chorus { 14.0 } else { 0.0 };
        let section_response = ui.horizontal(|ui| {
            if indent > 0.0 {
                ui.add_space(indent);
            }
            ui.vertical(|ui| {
                if let Some(label) = &section.label {
                    ui.label(
                        egui::RichText::new(label)
                            .strong()
                            .size((style.chord_font_size).clamp(12.0, 22.0))
                            .color(highlight_color),
                    );
                    ui.add_space(4.0);
                }

                for line in &section.lines {
                    Self::draw_song_view_line(
                        ui,
                        line,
                        style,
                        lyrics_color,
                        chord_color,
                        muted_color,
                    );
                }
            });
        });

        if is_chorus {
            let rect = section_response.response.rect;
            ui.painter().line_segment(
                [
                    egui::pos2(rect.left() + 4.0, rect.top() + 2.0),
                    egui::pos2(rect.left() + 4.0, rect.bottom() - 2.0),
                ],
                egui::Stroke::new(3.0, highlight_color),
            );
        }
    }

    fn draw_song_view_line(
        ui: &mut egui::Ui,
        line: &SongViewLine,
        style: &PresentationStyle,
        lyrics_color: egui::Color32,
        chord_color: egui::Color32,
        muted_color: egui::Color32,
    ) {
        match line {
            SongViewLine::Empty => {
                ui.add_space(10.0);
            }
            SongViewLine::Comment(comment) => {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(comment)
                        .italics()
                        .strong()
                        .size((style.chord_font_size).clamp(12.0, 24.0))
                        .color(muted_color),
                );
                ui.add_space(2.0);
            }
            SongViewLine::Lyrics {
                has_chords,
                segments,
            } => {
                if !has_chords {
                    let full_line = segments
                        .iter()
                        .map(|segment| segment.lyrics.as_str())
                        .collect::<String>();
                    ui.label(
                        egui::RichText::new(full_line)
                            .size(style.lyrics_font_size)
                            .color(lyrics_color),
                    );
                    ui.add_space(2.0);
                    return;
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
                    for segment in segments {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                            if let Some(chord) = &segment.chord {
                                ui.label(
                                    egui::RichText::new(format!("{chord} "))
                                        .strong()
                                        .size(style.chord_font_size)
                                        .color(chord_color),
                                );
                            } else {
                                ui.label(egui::RichText::new(" ").size(style.chord_font_size));
                            }

                            let lyric_text = if segment.lyrics.is_empty() {
                                " "
                            } else {
                                segment.lyrics.as_str()
                            };
                            ui.label(
                                egui::RichText::new(lyric_text)
                                    .size(style.lyrics_font_size)
                                    .color(lyrics_color),
                            );
                        });
                    }
                });
                ui.add_space(4.0);
            }
        }
    }
}
