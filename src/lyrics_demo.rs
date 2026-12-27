use super::*;

impl FreeloidApp {
    pub(super) fn open_lyrics_demo(&mut self) {
        if self.lyrics_demo_source.trim().is_empty() {
            self.lyrics_demo_source = "Kasane Teto".into();
            self.lyrics_demo_latin = syllables::transliterate_cyrillic(&self.lyrics_demo_source);
            self.lyrics_demo_syllables = syllables::format_syllables(&self.lyrics_demo_source);
        }
        self.lyrics_demo_feedback = None;
        self.show_lyrics_demo = true;
    }

    fn refresh_lyrics_demo_preview(&mut self) {
        if self.lyrics_demo_source.trim().is_empty() {
            self.lyrics_demo_feedback = Some(crate::i18n::tr("Lyrics.EmptyInput").to_owned());
            return;
        }
        self.lyrics_demo_latin = syllables::transliterate_cyrillic(&self.lyrics_demo_source);
        let result = syllables::format_syllables(&self.lyrics_demo_source);
        if result.is_empty() {
            self.lyrics_demo_feedback = Some(crate::i18n::tr("Lyrics.NoSyllables").to_owned());
            return;
        }
        self.lyrics_demo_syllables = result;
        let count = syllables::parse_edited_syllables(&self.lyrics_demo_syllables).len();
        self.lyrics_demo_feedback = Some(crate::i18n::trf(
            "Lyrics.SyllableCount",
            &[&count.to_string()],
        ));
    }

    pub(super) fn apply_lyrics_demo(&mut self, only_selected: bool) {
        let edited = syllables::parse_edited_syllables(&self.lyrics_demo_syllables);
        if edited.is_empty() {
            self.lyrics_demo_feedback = Some(crate::i18n::tr("Lyrics.NoSyllables").to_owned());
            return;
        }
        let targets = {
            let Some(part) = self.part() else {
                self.lyrics_demo_feedback = Some(crate::i18n::tr("Lyrics.NoNotes").to_owned());
                return;
            };
            let selected = &self.selected_notes;
            let mut indices = part
                .notes
                .iter()
                .enumerate()
                .filter(|(_, note)| !only_selected || selected.contains(&note.id))
                .map(|(index, note)| (note.position, index))
                .collect::<Vec<_>>();
            indices.sort_unstable();
            indices
                .into_iter()
                .map(|(_, index)| index)
                .collect::<Vec<_>>()
        };
        if targets.is_empty() {
            self.lyrics_demo_feedback = Some(crate::i18n::tr("Lyrics.NoNotes").to_owned());
            return;
        }
        self.snapshot();
        let applied = targets.len().min(edited.len());
        if let Some(part) = self.part_mut() {
            for (index, syllable) in targets.iter().zip(edited.iter()).take(applied) {
                if let Some(note) = part.notes.get_mut(*index) {
                    note.lyric = syllable.clone();
                }
            }
        }
        let feedback = if edited.len() > targets.len() {
            crate::i18n::trf(
                "Lyrics.MoreThanNotes",
                &[
                    &edited.len().to_string(),
                    &targets.len().to_string(),
                    &applied.to_string(),
                ],
            )
        } else {
            crate::i18n::trf(
                "Lyrics.Applied",
                &[&applied.to_string(), &targets.len().to_string()],
            )
        };
        self.lyrics_demo_feedback = Some(feedback.clone());
        self.status = feedback;
    }

    pub(super) fn show_lyrics_demo_window(&mut self, ctx: &egui::Context) {
        if !self.show_lyrics_demo {
            return;
        }
        let mut open = self.show_lyrics_demo;
        let selected_count = self.selected_notes.len();
        egui::Window::new(crate::i18n::tr("Lyrics.WindowTitle"))
            .id(egui::Id::unique("lyrics_demo_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.)
            .show(ctx, |ui| {
                ui.set_min_width(500.);
                ui.label(crate::i18n::tr("Lyrics.InputLabel"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.lyrics_demo_source)
                        .hint_text(crate::i18n::tr("Lyrics.InputHint"))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Lyrics.SplitButton")).clicked() {
                        self.refresh_lyrics_demo_preview();
                    }
                    if ui
                        .button(crate::i18n::tr("Lyrics.TransliterateButton"))
                        .clicked()
                    {
                        if self.lyrics_demo_source.trim().is_empty() {
                            self.lyrics_demo_feedback =
                                Some(crate::i18n::tr("Lyrics.EmptyInput").to_owned());
                        } else {
                            self.lyrics_demo_latin =
                                syllables::transliterate_cyrillic(&self.lyrics_demo_source);
                        }
                    }
                });
                ui.add_space(8.);
                ui.label(crate::i18n::tr("Lyrics.TransliterationLabel"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.lyrics_demo_latin)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.);
                ui.label(crate::i18n::tr("Lyrics.SyllablesLabel"));
                ui.add(
                    egui::TextEdit::multiline(&mut self.lyrics_demo_syllables)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
                let count = syllables::parse_edited_syllables(&self.lyrics_demo_syllables).len();
                ui.small(crate::i18n::trf(
                    "Lyrics.SyllableCount",
                    &[&count.to_string()],
                ));
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            selected_count > 0,
                            egui::Button::new(crate::i18n::tr("Lyrics.ApplySelected")),
                        )
                        .clicked()
                    {
                        self.apply_lyrics_demo(true);
                    }
                    if ui.button(crate::i18n::tr("Lyrics.ApplyAll")).clicked() {
                        self.apply_lyrics_demo(false);
                    }
                });
                if let Some(feedback) = &self.lyrics_demo_feedback {
                    ui.add_space(4.);
                    ui.label(feedback);
                }
                ui.add_space(6.);
                ui.small(crate::i18n::tr("Lyrics.ApplyHint"));
                ui.small(crate::i18n::tr("Lyrics.ManualNote"));
                ui.separator();
                ui.small(crate::i18n::tr("Lyrics.Limitations"));
            });
        self.show_lyrics_demo = open;
    }
}
