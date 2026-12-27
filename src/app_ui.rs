use super::*;

const ENGINE_PICKER_TILE_HEIGHT: f32 = 196.0;
const ENGINE_PICKER_TILE_GAP: f32 = 2.0;

fn engine_picker_tile(
    ui: &mut egui::Ui,
    label: &str,
    texture: Option<&egui::TextureHandle>,
    selected: bool,
    size: egui::Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let fill = if selected {
            accent_primary().linear_multiply(0.32)
        } else if hovered {
            Color32::from_gray(55)
        } else {
            Color32::from_gray(34)
        };
        let border = if selected || hovered {
            accent_hover()
        } else {
            Color32::from_gray(75)
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 14., fill);
        painter.rect_stroke(
            rect,
            14.,
            Stroke::new(if selected { 2. } else { 1. }, border),
            egui::StrokeKind::Inside,
        );
        let padding = 6.;
        let label_height = 16.;
        let label_y = rect.bottom() - padding - label_height / 2.;
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + padding, rect.top() + padding),
            Pos2::new(
                rect.right() - padding,
                rect.bottom() - padding - label_height - 2.,
            ),
        );
        let image_size = content.width().min(content.height());
        let image_rect = Rect::from_center_size(content.center(), Vec2::splat(image_size));
        if let Some(texture) = texture {
            egui::Image::new((texture.id(), image_rect.size()))
                .fit_to_exact_size(image_rect.size())
                .corner_radius(10)
                .paint_at(ui, image_rect);
        }
        painter.text(
            Pos2::new(rect.center().x, label_y),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(15.),
            if selected {
                Color32::WHITE
            } else {
                Color32::from_gray(215)
            },
        );
    }
    response
}

impl eframe::App for FreeloidApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let frame_started = Instant::now();
        let profile_ui = std::env::var_os("FREELOID_PROFILE_UI").is_some();
        let mut arrangement_elapsed = Duration::ZERO;
        let mut piano_elapsed = Duration::ZERO;
        let ctx = ui.ctx().clone();
        self.handle_close_request(&ctx);
        self.update_window_title(&ctx);
        self.poll_single_instance_messages(&ctx);
        self.poll_voicebank_import(&ctx);
        self.poll_voicebank_delete();
        self.poll_synthv_import(&ctx);
        self.poll_synthv_banks(&ctx);
        self.poll_v6_import(&ctx);
        self.poll_v6_banks(&ctx);
        self.poll_synthv_render(&ctx);
        self.poll_voice_settings(&ctx);
        self.ensure_keyboard_sample();
        self.poll_keyboard_sample(&ctx);
        self.poll_bounce_export(&ctx);
        self.poll_file_load(&ctx);
        self.poll_autosave(&ctx);
        self.updates.poll(&ctx, &mut self.status);
        if let Some(error) = self.audio.take_render_error() {
            let detail = crate::i18n::error_text(&error);
            self.status = crate::i18n::trf("App.PhraseRenderFailed", &[&detail]);
        }
        let background_elapsed = frame_started.elapsed();
        let viewport_width = ui.max_rect().width();
        let capture_project = ctx.input(|input| {
            input.pointer.any_pressed()
                || input.pointer.any_released()
                || input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key { pressed: true, .. }
                            | egui::Event::Text(_)
                            | egui::Event::Paste(_)
                    )
                })
        });
        if capture_project && !self.undo_gesture_active && self.undo_gesture_snapshot.is_none() {
            self.undo_gesture_snapshot = Some(self.project.clone());
        }
        let mut inspector_solo_change = None;
        self.undo_captured_this_frame = false;
        if !self.voicebanks_scanned {
            self.refresh_voicebanks();
        }
        if !self.synthv_banks_scanned {
            self.scan_synthv_banks();
        }
        if !self.v6_banks_scanned {
            self.scan_v6_banks();
        }
        let voice_settings_target =
            self.project
                .tracks
                .get(self.selected_track)
                .and_then(|track| {
                    engine::find(&track.engine_id)
                        .and_then(|descriptor| descriptor.voice_settings)
                        .is_some()
                        .then(|| Some((track.engine_id.clone(), track.voicebank_path.clone()?)))
                        .flatten()
                });
        let voice_settings_path = voice_settings_target.as_ref().map(|(_, path)| path.clone());
        if let Some((engine_id, path)) = voice_settings_target.as_ref() {
            self.scan_voice_settings(engine_id.clone(), path.clone());
        }
        let voice_settings = voice_settings_path
            .as_ref()
            .and_then(|path| self.voice_settings.get(path))
            .cloned()
            .unwrap_or_default();
        let language_choices = voice_settings.languages;
        let style_choices = voice_settings.styles;
        let voice_choices = voice_settings.voices;
        let voice_model_version = voice_settings.model_version;
        let voice_settings_scan_done = voice_settings_path
            .as_ref()
            .is_some_and(|path| self.voice_settings.contains_key(path));
        let dropped_files = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        self.enqueue_dropped_files(dropped_files);
        if self.pending_project_import.is_none()
            && self.dirty_prompt.is_none()
            && self.startup_prompt.is_none()
            && !ctx.text_edit_focused()
        {
            let (save, open, play, delete, undo, redo, key_tool) = ctx.input(|input| {
                let key_tool = [
                    egui::Key::Num1,
                    egui::Key::Num2,
                    egui::Key::Num3,
                    egui::Key::Num4,
                    egui::Key::Num5,
                ]
                .iter()
                .position(|key| input.key_pressed(*key));
                (
                    input.modifiers.command && input.key_pressed(egui::Key::S),
                    input.modifiers.command && input.key_pressed(egui::Key::O),
                    input.key_pressed(egui::Key::Space),
                    input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace),
                    input.modifiers.command
                        && input.key_pressed(egui::Key::Z)
                        && !input.modifiers.shift,
                    (input.modifiers.command && input.key_pressed(egui::Key::Y))
                        || (input.modifiers.command
                            && input.modifiers.shift
                            && input.key_pressed(egui::Key::Z)),
                    key_tool
                        .filter(|_| !input.modifiers.command && !input.modifiers.alt)
                        .map(|index| (index, input.modifiers.shift)),
                )
            });
            if save {
                self.save();
            }
            if open {
                self.request_open();
            }
            if play {
                self.toggle_playback();
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::N)) {
                self.request_new_project();
            }
            if !self.arrangement_view.focused {
                self.note_keys(&ctx);
            }
            if delete && self.arrangement_view.focused {
                if self.selected_audio.is_some() {
                    self.delete_audio_part();
                } else {
                    self.delete_part();
                }
            }
            if undo {
                self.undo();
            }
            if redo {
                self.redo();
            }
            if let Some((index, shifted)) = key_tool {
                self.piano_tool = match (shifted, index) {
                    (false, 0) => PianoTool::Select,
                    (false, 1) => PianoTool::Draw,
                    (false, 2) => PianoTool::Erase,
                    (false, 3) => PianoTool::Knife,
                    (false, 4) => PianoTool::PitchPoint,
                    (true, 0) => PianoTool::DrawPitch,
                    (true, 1) => PianoTool::PitchLine,
                    (true, 2) => PianoTool::PitchSCurve,
                    (true, 3) => PianoTool::PitchSineWave,
                    _ => PianoTool::PitchSmoothen,
                };
            }
        }
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(31, 32, 37);
        visuals.window_fill = Color32::from_rgb(39, 40, 46);
        visuals.selection.bg_fill = accent_primary();
        visuals.widgets.active.bg_fill = accent_primary();
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.widgets.hovered.bg_fill = accent_hover();
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        ctx.set_visuals(visuals);
        egui::Panel::top("toolbar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(crate::i18n::tr("App.File"), |ui| {
                    if ui.button(crate::i18n::tr("App.NewProjectMenu")).clicked() {
                        self.request_new_project();
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("App.OpenProjectMenu")).clicked() {
                        self.request_open();
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("App.SaveProjectMenu")).clicked() {
                        self.save();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("App.ImportVocalMenu")).clicked() {
                        self.request_open();
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("App.ExportVocalMenu")).clicked() {
                        self.show_export_picker = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("App.ImportAudioMenu")).clicked() {
                        self.import_audio();
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::tr("App.Edit"), |ui| {
                    if ui
                        .add_enabled(
                            !self.undo_stack.is_empty(),
                            egui::Button::new(crate::i18n::tr("App.UndoMenu")),
                        )
                        .clicked()
                    {
                        self.undo();
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.redo_stack.is_empty(),
                            egui::Button::new(crate::i18n::tr("App.RedoMenu")),
                        )
                        .clicked()
                    {
                        self.redo();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.selected_note.is_some() || !self.selected_notes.is_empty(),
                            egui::Button::new(crate::i18n::tr("App.DeleteNotesMenu")),
                        )
                        .clicked()
                    {
                        self.delete_selected_note();
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::tr("App.Project"), |ui| {
                    ui.label(&self.project.name);
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("App.Tempo"));
                        ui.add(
                            egui::DragValue::new(self.project.bpm_mut(self.playhead as i32))
                                .range(30.0..=300.0)
                                .speed(0.5)
                                .suffix(crate::i18n::tr("App.BpmSuffix")),
                        );
                    });
                });
                ui.menu_button(crate::i18n::tr("App.Lyrics"), |ui| {
                    if ui
                        .button(crate::i18n::tr("Lyrics.MenuDemo"))
                        .on_hover_text(crate::i18n::tr("App.MenuLyricsTip"))
                        .clicked()
                    {
                        self.open_lyrics_demo();
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::tr("App.Tools"), |ui| {
                    if ui.button(crate::i18n::tr("App.VoicebanksMenu")).clicked() {
                        self.start_new_track_flow();
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::tr("App.Help"), |ui| {
                    ui.label(crate::i18n::trf(
                        "App.Version",
                        &[&updates::app_version().to_string()],
                    ));
                    ui.label(crate::i18n::tr("App.FreeEditor"));
                    ui.separator();
                    if ui.button(crate::i18n::tr("App.CheckUpdatesMenu")).clicked() {
                        self.updates.open_window();
                        ui.close();
                    }
                });
                ui.separator();
                let (mode_label, mode_tip) = if self.is_ez_mode() {
                    (
                        crate::i18n::tr("Mode.Pro"),
                        crate::i18n::tr("Mode.SwitchToProTip"),
                    )
                } else {
                    (
                        crate::i18n::tr("Mode.Ez"),
                        crate::i18n::tr("Mode.SwitchToEzTip"),
                    )
                };
                if ui
                    .button(egui::RichText::new(mode_label).strong())
                    .on_hover_text(mode_tip)
                    .clicked()
                {
                    self.toggle_ui_mode();
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if controls::icon(ui, 11, false, crate::i18n::tr("App.SeekStart")).clicked() {
                    self.seek(0.);
                    self.piano_scroll = 0.;
                    self.arrangement_scroll = 0.;
                }
                if controls::icon(
                    ui,
                    if self.playing { 13 } else { 12 },
                    self.playing,
                    crate::i18n::tr("App.PlayPauseTip"),
                )
                .clicked()
                {
                    self.toggle_playback();
                }
                if ui
                    .button("■")
                    .on_hover_text(crate::i18n::tr("App.StopTip"))
                    .clicked()
                {
                    self.audio.stop();
                    self.playing = false;
                    self.playhead = 0.;
                }
                if controls::icon(ui, 14, false, crate::i18n::tr("App.SeekEnd")).clicked() {
                    self.seek(self.project.end() as f32);
                }
                ui.separator();
                if controls::icon(ui, 15, self.loop_playback, crate::i18n::tr("App.LoopTip"))
                    .clicked()
                {
                    self.loop_playback = !self.loop_playback;
                }
                if controls::icon(
                    ui,
                    16,
                    self.project.metronome,
                    crate::i18n::tr("App.MetronomeTip"),
                )
                .clicked()
                {
                    self.project.metronome = !self.project.metronome;
                }
                accent_checkbox(
                    ui,
                    &mut self.playback_follow_notes,
                    crate::i18n::tr("App.FollowNotes"),
                )
                .on_hover_text(crate::i18n::tr("App.FollowNotesTip"));
                ui.separator();
                ui.label(crate::i18n::tr("App.Position"));
                ui.label(format!(
                    "{}",
                    self.project
                        .axis()
                        .meter(self.playhead as i32)
                        .at(self.playhead as i32)
                        .0
                        + 1
                ));
                ui.separator();
                ui.label(crate::i18n::tr("App.Tempo"));
                ui.add(
                    egui::DragValue::new(self.project.bpm_mut(self.playhead as i32))
                        .range(30.0..=300.0)
                        .speed(0.5)
                        .suffix(crate::i18n::tr("App.BpmSuffix")),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(&self.status);
                });
            });
        });
        egui::Panel::right("workspace_tool_rail")
            .default_size(48.0)
            .min_size(48.0)
            .max_size(48.0)
            .resizable(false)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if controls::rail_icon(
                        ui,
                        controls::RailGlyph::Settings,
                        self.show_inspector,
                        true,
                        crate::i18n::tr("App.TrackSettingsTip"),
                    )
                    .clicked()
                    {
                        let opening = !self.show_inspector;
                        self.show_inspector = opening;
                        if opening {
                            self.bring_workspace_panel_to_front(WorkspacePanel::Inspector);
                        }
                    }
                    if controls::rail_icon(
                        ui,
                        controls::RailGlyph::Bounce,
                        self.show_bounce,
                        true,
                        crate::i18n::tr("App.BounceTip"),
                    )
                    .clicked()
                    {
                        let opening = !self.show_bounce;
                        self.show_bounce = opening;
                        if opening {
                            self.bring_workspace_panel_to_front(WorkspacePanel::Bounce);
                            self.bounce_track_selection = vec![true; self.project.tracks.len()];
                        }
                    }
                });
            });
        let mut open_singer_picker = false;
        for panel in self.workspace_panel_order.clone() {
            match panel {
                WorkspacePanel::Inspector => self.show_inspector_panel(
                    ui,
                    &language_choices,
                    &style_choices,
                    &voice_choices,
                    voice_model_version,
                    voice_settings_path.is_some(),
                    voice_settings_scan_done,
                    &mut open_singer_picker,
                    &mut inspector_solo_change,
                ),
                WorkspacePanel::Bounce => self.show_bounce_panel_if_open(ui),
            }
        }
        if open_singer_picker {
            if self
                .project
                .tracks
                .get(self.selected_track)
                .is_some_and(|track| !track.audio_parts.is_empty())
            {
                self.status = crate::i18n::tr("App.AudioTrackNoSinger").into();
            } else {
                self.creating_track_from_singer_picker = false;
                self.singer_target_track = Some(self.selected_track);
            }
            if let Some(track) = self.project.tracks.get(self.selected_track)
                && track.audio_parts.is_empty()
            {
                self.new_track_engine_id = track.engine_id.clone();
                self.refresh_voicebanks();
                self.show_singer_picker = true;
            }
        }
        if let Some((selected, solo)) = inspector_solo_change {
            self.project.set_track_solo(selected, solo, false);
        }
        egui::CentralPanel::default_margins().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            let available_height = ui.available_height();
            let arrangement_height = (available_height * self.arrangement_ratio)
                .clamp(110.0, (available_height - 200.0).max(110.0));
            let (_, arrangement_rect) =
                ui.allocate_space(Vec2::new(ui.available_width(), arrangement_height));
            let mut arrangement_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(arrangement_rect)
                    .layout(*ui.layout()),
            );
            arrangement_ui.set_clip_rect(arrangement_ui.clip_rect().intersect(arrangement_rect));
            let started = Instant::now();
            self.arrangement(&mut arrangement_ui);
            arrangement_elapsed = started.elapsed();
            let splitter = ui
                .allocate_response(
                    Vec2::new(ui.available_width(), 5.0),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeVertical);
            ui.painter().rect_filled(
                splitter.rect,
                1.0,
                if splitter.hovered() || splitter.dragged() {
                    accent_primary()
                } else {
                    Color32::from_gray(57)
                },
            );
            if splitter.drag_started() {
                self.arrangement_resize_origin = ui.input(|input| {
                    input
                        .pointer
                        .press_origin()
                        .map(|pos| (pos.y, arrangement_height))
                });
            }
            if splitter.dragged()
                && let (Some((start_y, start_height)), Some(pos)) = (
                    self.arrangement_resize_origin,
                    ui.input(|input| input.pointer.interact_pos()),
                )
            {
                let max_height = (available_height - 200.0).max(110.0);
                let height = (start_height + pos.y - start_y).clamp(110.0, max_height);
                self.arrangement_ratio = height / available_height.max(1.0);
            }
            if splitter.drag_stopped() {
                self.arrangement_resize_origin = None;
            }
            if ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|pos| ui.available_rect_before_wrap().contains(pos))
            }) {
                self.arrangement_view.focused = false;
            }
            self.piano_toolbar(ui);
            let started = Instant::now();
            self.piano_roll(ui);
            piano_elapsed = started.elapsed();
        });
        if self.show_singer_picker {
            let mut singer_picker_open = self.show_singer_picker;
            let engine_logo = self.engine_texture(&ctx);
            let synthv_logo = self.synthv_texture(&ctx);
            let vocaloid6_logo = self.vocaloid6_texture(&ctx);
            let fallback_logo = self.fallback_logo_texture(&ctx);
            let mut selected_voice_choice: Option<freeloid_engine_api::VoiceChoice> = None;
            let picker_voice_choices = match engine::backend(&self.new_track_engine_id) {
                Ok(engine::Backend::Utau) => self
                    .voicebanks
                    .iter()
                    .map(|bank| {
                        let artwork_path = bank.info.image.as_ref().map(|image| {
                            if image.is_absolute() {
                                image.clone()
                            } else {
                                bank.root.join(image)
                            }
                        });
                        freeloid_engine_api::VoiceChoice {
                            engine_id: self.new_track_engine_id.clone(),
                            name: bank.info.name.clone(),
                            root_path: bank.root.clone(),
                            voice_path: bank.root.clone(),
                            subtitle: bank.info.display_name().to_owned(),
                            artwork_path,
                            default_phonemizer: bank.info.default_phonemizer.clone(),
                        }
                    })
                    .collect::<Vec<_>>(),
                Ok(engine::Backend::SynthV) => self
                    .synthv_banks
                    .iter()
                    .map(|bank| freeloid_engine_api::VoiceChoice {
                        engine_id: self.new_track_engine_id.clone(),
                        name: bank.name.clone(),
                        root_path: bank.root.clone(),
                        voice_path: bank.voice_path.clone(),
                        subtitle: crate::i18n::tr("App.SynthVVoiceModel").into(),
                        artwork_path: bank.profile.clone().or(bank.portrait.clone()),
                        default_phonemizer: None,
                    })
                    .collect::<Vec<_>>(),
                Ok(engine::Backend::V6) => self
                    .v6_banks
                    .iter()
                    .map(|bank| freeloid_engine_api::VoiceChoice {
                        engine_id: self.new_track_engine_id.clone(),
                        name: bank.name.clone(),
                        root_path: bank.root.clone(),
                        voice_path: bank.voice_path.clone(),
                        subtitle: crate::i18n::tr("App.V6Voicebank").into(),
                        artwork_path: bank.profile.clone().or(bank.portrait.clone()),
                        default_phonemizer: None,
                    })
                    .collect::<Vec<_>>(),
                Err(_) => Vec::new(),
            };
            let mut voicebank_context_action = None;
            let mut close_singer_picker = false;
            egui::Window::new(crate::i18n::tr("App.SelectSinger"))
                .id(egui::Id::unique("select_singer_modal"))
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .title_bar(false)
                .open(&mut singer_picker_open)
                .collapsible(false)
                .resizable(false)
                .default_width(460.)
                .show(&ctx, |ui| {
                    ui.set_min_width(440.);
                    ui.horizontal(|ui| {
                        ui.heading(crate::i18n::tr("App.SelectSinger"));
                        let button_size = egui::vec2(32., 32.);
                        ui.add_space((ui.available_width() - button_size.x).max(0.));
                        if ui
                            .add_sized(
                                button_size,
                                egui::Button::new(egui::RichText::new("×").size(24.))
                                    .corner_radius(egui::CornerRadius::same(7)),
                            )
                            .on_hover_text(crate::i18n::tr("App.Close"))
                            .clicked()
                        {
                            close_singer_picker = true;
                        }
                    });
                    ui.separator();
                    ui.heading(crate::i18n::tr("App.ChooseEngine"));
                    ui.add_space(12.);
                    let engine_buttons: [(&str, Option<&str>, Option<&egui::TextureHandle>); 3] = [
                        (
                            "UTAU",
                            Some(UTAU_ENGINE_ID),
                            engine_logo.as_ref().or(fallback_logo.as_ref()),
                        ),
                        (
                            "Synthesizer V",
                            Some(model::SYNTHV_ENGINE_ID),
                            synthv_logo.as_ref().or(fallback_logo.as_ref()),
                        ),
                        (
                            "VOCALOID6",
                            Some(model::V6_ENGINE_ID),
                            vocaloid6_logo.as_ref().or(fallback_logo.as_ref()),
                        ),
                    ];
                    let available_width = ui.available_width();
                    let tile_size = egui::vec2(
                        (available_width - ENGINE_PICKER_TILE_GAP * 2.) / 3.,
                        ENGINE_PICKER_TILE_HEIGHT,
                    );
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = ENGINE_PICKER_TILE_GAP;
                        ui.horizontal(|ui| {
                            for (label, engine_id, texture) in engine_buttons {
                                let selected =
                                    engine_id.is_some_and(|id| self.new_track_engine_id == id);
                                let response =
                                    engine_picker_tile(ui, label, texture, selected, tile_size);
                                if response.clicked() {
                                    if let Some(id) = engine_id {
                                        self.engine_picker_notice = None;
                                        self.new_track_engine_id = id.to_owned();
                                        self.last_selected_engine_id = id.to_owned();
                                        if !self.creating_track_from_singer_picker
                                            && self
                                                .singer_target_track
                                                .and_then(|index| self.project.tracks.get(index))
                                                .is_some_and(|track| track.engine_id != id)
                                        {
                                            self.snapshot();
                                            if let Err(error) = self.select_engine_for_track(
                                                self.singer_target_track.unwrap(),
                                                id,
                                            ) {
                                                self.status = crate::i18n::error_text(&error);
                                            }
                                        }
                                    } else {
                                        let message =
                                            crate::i18n::trf("App.EngineNotReady", &[label]);
                                        self.status = message.clone();
                                        self.engine_picker_notice = Some(message);
                                    }
                                }
                            }
                        });
                    });
                    if let Some(notice) = &self.engine_picker_notice {
                        ui.add_space(8.);
                        ui.colored_label(Color32::from_rgb(0xF2, 0xC9, 0x4C), notice);
                    }
                    ui.add_space(8.);
                    if !self.creating_track_from_singer_picker {
                        ui.separator();
                        ui.heading(crate::i18n::tr("App.Selection"));
                        ui.horizontal(|ui| {
                            let all_tracks = accent_checkbox(
                                ui,
                                &mut self.assign_singer_to_all_tracks,
                                crate::i18n::tr("App.AllTracks"),
                            );
                            let all_tracks_changed = all_tracks.changed();
                            all_tracks.on_hover_text(crate::i18n::tr("App.AllTracksTip"));
                            if all_tracks_changed && !self.assign_singer_to_all_tracks {
                                self.override_singer_engine = false;
                            }
                            if self.assign_singer_to_all_tracks {
                                accent_checkbox(
                                    ui,
                                    &mut self.override_singer_engine,
                                    crate::i18n::tr("App.OverrideEngine"),
                                )
                                .on_hover_text(crate::i18n::tr("App.OverrideEngineTip"));
                            }
                        });
                        ui.separator();
                    }
                    if engine::find(&self.new_track_engine_id)
                        .is_some_and(|item| item.backend == engine::Backend::Utau)
                    {
                        ui.heading(crate::i18n::tr("App.InstalledVoicebanks"));
                        ui.label(crate::i18n::tr("App.DropZipHere"));
                        let fallback_logo = self.fallback_logo_texture(ui.ctx());
                        egui::ScrollArea::vertical().max_height(230.).show_rows(
                            ui,
                            70.,
                            self.voicebanks.len(),
                            |ui, rows| {
                                for index in rows {
                                    let image_path = {
                                        let bank = &self.voicebanks[index];
                                        bank.info.image.as_ref().map(|image| {
                                            if image.is_absolute() {
                                                image.clone()
                                            } else {
                                                bank.root.join(image)
                                            }
                                        })
                                    };
                                    let texture = image_path
                                        .as_deref()
                                        .and_then(|path| self.texture_for_path(ui.ctx(), path));
                                    let bank = &self.voicebanks[index];
                                    let selected = self
                                        .singer_target_track
                                        .and_then(|track| self.project.tracks.get(track))
                                        .is_some_and(|track| {
                                            track.voicebank_path.as_deref() == bank.root.to_str()
                                        });
                                    let response = egui::Frame::group(ui.style())
                                        .fill(if selected {
                                            accent_primary().linear_multiply(0.30)
                                        } else {
                                            Color32::from_gray(37)
                                        })
                                        .stroke(Stroke::new(
                                            if selected { 2. } else { 1. },
                                            if selected {
                                                accent_hover()
                                            } else {
                                                Color32::from_gray(75)
                                            },
                                        ))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.set_min_height(62.);
                                            ui.set_max_height(62.);
                                            ui.horizontal(|ui| {
                                                ui.allocate_ui(egui::vec2(68., 62.), |ui| {
                                                    if let Some(texture) = texture.as_ref() {
                                                        ui.add_sized(
                                                                [58., 58.],
                                                                egui::Image::new((
                                                                    texture.id(),
                                                                    egui::vec2(58., 58.),
                                                                ))
                                                                .fit_to_exact_size(egui::vec2(
                                                                    58., 58.,
                                                                )),
                                                            );
                                                    } else if let Some(texture) =
                                                        fallback_logo.as_ref()
                                                    {
                                                        ui.add_sized(
                                                            [58., 58.],
                                                            egui::Image::new((
                                                                texture.id(),
                                                                egui::vec2(58., 58.),
                                                            ))
                                                            .fit_to_exact_size(egui::vec2(
                                                                58., 58.,
                                                            )),
                                                        );
                                                    } else {
                                                        ui.painter().circle_filled(
                                                            ui.max_rect().center(),
                                                            25.,
                                                            if selected {
                                                                accent_primary()
                                                            } else {
                                                                Color32::from_gray(67)
                                                            },
                                                        );
                                                        ui.painter().text(
                                                            ui.max_rect().center(),
                                                            egui::Align2::CENTER_CENTER,
                                                            bank.info
                                                                .name
                                                                .chars()
                                                                .next()
                                                                .unwrap_or('?'),
                                                            egui::FontId::proportional(24.),
                                                            Color32::WHITE,
                                                        );
                                                    }
                                                });
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(
                                                        (ui.available_width() - 72.).max(96.),
                                                        58.,
                                                    ),
                                                    egui::Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(ui.available_width());
                                                        ui.label(
                                                            egui::RichText::new(
                                                                bank.info.display_name(),
                                                            )
                                                            .size(17.)
                                                            .strong(),
                                                        );
                                                        ui.label(
                                                            bank.info.voice.as_deref().unwrap_or(
                                                                crate::i18n::tr(
                                                                    "App.SingerFallback",
                                                                ),
                                                            ),
                                                        );
                                                    },
                                                );
                                            });
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if response.hovered() {
                                        ui.painter().rect_stroke(
                                            response.rect,
                                            4.,
                                            Stroke::new(1.5, accent_hover()),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    if response.clicked() {
                                        selected_voice_choice =
                                            picker_voice_choices.get(index).cloned();
                                    }
                                    let folder = self.utau_bank_storage_root(&bank.root);
                                    response.context_menu(|ui| {
                                        if ui.button(crate::i18n::tr("App.OpenFolder")).clicked() {
                                            voicebank_context_action = Some(
                                                VoicebankContextAction::OpenFolder(folder.clone()),
                                            );
                                            ui.close();
                                        }
                                        if ui.button(crate::i18n::tr("App.Delete")).clicked() {
                                            voicebank_context_action = Some(
                                                VoicebankContextAction::Delete(folder.clone()),
                                            );
                                            ui.close();
                                        }
                                    });
                                    ui.add_space(4.);
                                }
                            },
                        );
                    } else if engine::find(&self.new_track_engine_id)
                        .is_some_and(|item| item.backend == engine::Backend::SynthV)
                    {
                        ui.heading(crate::i18n::tr("App.SynthVVoice"));
                        ui.label(crate::i18n::tr("App.SynthVVoicesNote"));
                        let fallback_logo = self.fallback_logo_texture(ui.ctx());
                        egui::ScrollArea::vertical().max_height(230.).show_rows(
                            ui,
                            70.,
                            self.synthv_banks.len(),
                            |ui, rows| {
                                for index in rows {
                                    let bank = self.synthv_banks[index].clone();
                                    let selected = self
                                        .singer_target_track
                                        .and_then(|i| self.project.tracks.get(i))
                                        .is_some_and(|track| {
                                            track.voicebank_path.as_deref()
                                                == Some(bank.voice_path.to_string_lossy().as_ref())
                                        });
                                    let response = egui::Frame::group(ui.style())
                                        .fill(if selected {
                                            accent_primary().linear_multiply(0.30)
                                        } else {
                                            Color32::from_gray(37)
                                        })
                                        .stroke(Stroke::new(
                                            if selected { 2. } else { 1. },
                                            if selected {
                                                accent_hover()
                                            } else {
                                                Color32::from_gray(75)
                                            },
                                        ))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.set_min_height(62.);
                                            ui.set_max_height(62.);
                                            ui.horizontal(|ui| {
                                                ui.allocate_ui(egui::vec2(68., 62.), |ui| {
                                                    if let Some(texture) =
                                                        self.synthv_bank_texture(ui.ctx(), index)
                                                    {
                                                        ui.image((
                                                            texture.id(),
                                                            egui::vec2(58., 58.),
                                                        ));
                                                    } else if let Some(texture) =
                                                        fallback_logo.as_ref()
                                                    {
                                                        ui.image((
                                                            texture.id(),
                                                            egui::vec2(58., 58.),
                                                        ));
                                                    } else {
                                                        ui.allocate_space(egui::vec2(58., 58.));
                                                    }
                                                });
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(&bank.name)
                                                            .size(17.)
                                                            .strong(),
                                                    );
                                                    ui.small(crate::i18n::tr(
                                                        "App.SynthVVoiceModel",
                                                    ));
                                                });
                                            });
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if response.clicked() {
                                        selected_voice_choice =
                                            picker_voice_choices.get(index).cloned();
                                    }
                                    if response.hovered() {
                                        ui.painter().rect_stroke(
                                            response.rect,
                                            4.,
                                            Stroke::new(1.5, accent_hover()),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    let folder = bank.root.clone();
                                    response.context_menu(|ui| {
                                        if ui.button(crate::i18n::tr("App.OpenFolder")).clicked() {
                                            voicebank_context_action = Some(
                                                VoicebankContextAction::OpenFolder(folder.clone()),
                                            );
                                            ui.close();
                                        }
                                        if ui.button(crate::i18n::tr("App.Delete")).clicked() {
                                            voicebank_context_action = Some(
                                                VoicebankContextAction::Delete(folder.clone()),
                                            );
                                            ui.close();
                                        }
                                    });
                                }
                            },
                        );
                    } else if engine::find(&self.new_track_engine_id)
                        .is_some_and(|item| item.backend == engine::Backend::V6)
                    {
                        ui.heading(crate::i18n::tr("App.V6Voice"));
                        ui.label(crate::i18n::tr("App.V6VoicesNote"));
                        let fallback_logo = self.fallback_logo_texture(ui.ctx());
                        egui::ScrollArea::vertical().max_height(230.).show_rows(
                            ui,
                            70.,
                            self.v6_banks.len(),
                            |ui, rows| {
                                for index in rows {
                                    let bank = self.v6_banks[index].clone();
                                    let selected = self
                                        .singer_target_track
                                        .and_then(|i| self.project.tracks.get(i))
                                        .is_some_and(|track| {
                                            track.voicebank_path.as_deref()
                                                == Some(bank.voice_path.to_string_lossy().as_ref())
                                        });
                                    let response = egui::Frame::group(ui.style())
                                        .fill(if selected {
                                            accent_primary().linear_multiply(0.30)
                                        } else {
                                            Color32::from_gray(37)
                                        })
                                        .stroke(Stroke::new(
                                            if selected { 2. } else { 1. },
                                            if selected {
                                                accent_hover()
                                            } else {
                                                Color32::from_gray(75)
                                            },
                                        ))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.set_min_height(62.);
                                            ui.set_max_height(62.);
                                            ui.horizontal(|ui| {
                                                ui.allocate_ui(egui::vec2(68., 62.), |ui| {
                                                    if let Some(texture) =
                                                        self.v6_bank_texture(ui.ctx(), index)
                                                    {
                                                        ui.image((
                                                            texture.id(),
                                                            egui::vec2(58., 58.),
                                                        ));
                                                    } else if let Some(texture) =
                                                        fallback_logo.as_ref()
                                                    {
                                                        ui.image((
                                                            texture.id(),
                                                            egui::vec2(58., 58.),
                                                        ));
                                                    } else {
                                                        ui.allocate_space(egui::vec2(58., 58.));
                                                    }
                                                });
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(&bank.name)
                                                            .size(17.)
                                                            .strong(),
                                                    );
                                                    ui.small(crate::i18n::tr("App.V6Voicebank"));
                                                });
                                            });
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if response.clicked() {
                                        selected_voice_choice =
                                            picker_voice_choices.get(index).cloned();
                                    }
                                    if response.hovered() {
                                        ui.painter().rect_stroke(
                                            response.rect,
                                            4.,
                                            Stroke::new(1.5, accent_hover()),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    let folder = bank.root.clone();
                                    response.context_menu(|ui| {
                                        if ui.button(crate::i18n::tr("App.OpenFolder")).clicked() {
                                            voicebank_context_action = Some(
                                                VoicebankContextAction::OpenFolder(folder.clone()),
                                            );
                                            ui.close();
                                        }
                                        if ui.button(crate::i18n::tr("App.Delete")).clicked() {
                                            voicebank_context_action = Some(
                                                VoicebankContextAction::Delete(folder.clone()),
                                            );
                                            ui.close();
                                        }
                                    });
                                }
                            },
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        match engine::find(&self.new_track_engine_id).map(|item| item.backend) {
                            Some(engine::Backend::Utau) => {
                                if ui
                                    .add_sized(
                                        [190., 38.],
                                        egui::Button::new(crate::i18n::tr(
                                            "App.InstallVoicebankZip",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.import_voicebank_zip();
                                }
                            }
                            Some(engine::Backend::SynthV) => {
                                if ui
                                    .add_sized(
                                        [190., 38.],
                                        egui::Button::new(crate::i18n::tr(
                                            "App.InstallVoicebankSvpk",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.import_synthv_voice();
                                }
                            }
                            Some(engine::Backend::V6) => {
                                if ui
                                    .add_sized(
                                        [190., 38.],
                                        egui::Button::new(crate::i18n::tr(
                                            "App.InstallVoicebankZip",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.import_v6_voice();
                                }
                            }
                            None => {}
                        }
                    });
                });
            if close_singer_picker {
                singer_picker_open = false;
            }
            self.show_singer_picker = singer_picker_open;
            if let Some(voice) = selected_voice_choice {
                self.last_selected_engine_id = voice.engine_id.clone();
                if self.creating_track_from_singer_picker {
                    self.create_track_with_voice(&voice);
                } else {
                    if voice.engine_id == UTAU_ENGINE_ID
                        && let Some(index) = self
                            .voicebanks
                            .iter()
                            .position(|bank| bank.root == voice.root_path)
                    {
                        self.preload_voicebank_portrait(&ctx, index);
                    } else if voice.engine_id == model::SYNTHV_ENGINE_ID {
                        self.preload_synthv_portrait(&ctx, &voice.voice_path);
                    } else if voice.engine_id == model::V6_ENGINE_ID {
                        self.preload_v6_portrait(&ctx, &voice.voice_path);
                    }
                    self.apply_voice_choice(&voice);
                }
                self.show_singer_picker = false;
            }
            if !self.show_singer_picker {
                self.creating_track_from_singer_picker = false;
                self.engine_picker_notice = None;
            }
            if let Some(action) = voicebank_context_action {
                match action {
                    VoicebankContextAction::OpenFolder(folder) => {
                        self.status = open_folder_in_file_manager(&folder).map_or_else(
                            |error| crate::i18n::trf("App.CouldNotOpenFolder", &[&error]),
                            |_| {
                                crate::i18n::trf(
                                    "App.OpenedFolder",
                                    &[&folder.display().to_string()],
                                )
                            },
                        );
                    }
                    VoicebankContextAction::Delete(folder) => {
                        self.delete_voicebank_folder(folder);
                    }
                }
            }
        }
        if self.show_export_picker {
            let mut export_picker_open = self.show_export_picker;
            let mut close_export_picker = false;
            let mut selected_extension = None;
            let popular = ["ustx", "ust", "vsqx", "svp", "mid", "vpr", "s5p", "ccs"];
            let other = [
                "vsq", "musicxml", "ufdata", "tlp", "ppsf", "vspx", "tssln", "dv",
            ];
            let mut export_button = |ui: &mut egui::Ui, extension: &'static str| {
                if let Some(format) = file_formats::format_for_extension(extension) {
                    let extensions = format
                        .extensions
                        .iter()
                        .map(|extension| format!(".{extension}"))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    let label =
                        format!("{}\n{extensions}", file_formats::display_name(format.name));
                    if ui
                        .add_sized(
                            egui::vec2(158., 76.),
                            egui::Button::new(egui::RichText::new(label).size(15.)),
                        )
                        .clicked()
                    {
                        selected_extension = Some(extension);
                    }
                }
            };
            egui::Window::new(crate::i18n::tr("App.ExportFormat"))
                .id(egui::Id::unique("export_format_modal"))
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .title_bar(false)
                .open(&mut export_picker_open)
                .collapsible(false)
                .resizable(false)
                .default_width(700.)
                .show(&ctx, |ui| {
                    ui.set_min_width(680.);
                    ui.horizontal(|ui| {
                        ui.heading(crate::i18n::tr("App.ExportToFormat"));
                        let button_size = egui::vec2(32., 32.);
                        ui.add_space((ui.available_width() - button_size.x).max(0.));
                        if ui
                            .add_sized(
                                button_size,
                                egui::Button::new(egui::RichText::new("×").size(24.))
                                    .corner_radius(egui::CornerRadius::same(7)),
                            )
                            .on_hover_text(crate::i18n::tr("App.Close"))
                            .clicked()
                        {
                            close_export_picker = true;
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(520.)
                        .show(ui, |ui| {
                            ui.heading(crate::i18n::tr("App.PopularFormats"));
                            ui.add_space(8.);
                            ui.horizontal_wrapped(|ui| {
                                for extension in popular {
                                    export_button(ui, extension);
                                }
                            });
                            ui.add_space(18.);
                            ui.heading(crate::i18n::tr("App.OtherFormats"));
                            ui.add_space(8.);
                            ui.horizontal_wrapped(|ui| {
                                for extension in other {
                                    export_button(ui, extension);
                                }
                            });
                        });
                });
            drop(export_button);
            if close_export_picker {
                export_picker_open = false;
            }
            self.show_export_picker = export_picker_open;
            if let Some(extension) = selected_extension {
                self.show_export_picker = false;
                self.export_format(extension);
            }
        }
        if self.v6_import.is_some() {
            egui::Window::new(crate::i18n::tr("App.InstallingV6"))
                .id(egui::Id::unique("v6_voice_install_progress"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.set_min_width(340.);
                    ui.label(crate::i18n::tr("App.InstallingV6Note"));
                    ui.add(
                        egui::ProgressBar::new(self.v6_import_progress)
                            .desired_width(ui.available_width()),
                    );
                });
        }
        if self.synthv_import.is_some() {
            egui::Window::new(crate::i18n::tr("App.InstallingSynthV"))
                .id(egui::Id::unique("synthv_voice_install_progress"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.set_min_width(340.);
                    ui.label(crate::i18n::tr("App.InstallingSynthVNote"));
                    ui.add(
                        egui::ProgressBar::new(self.synthv_import_progress)
                            .desired_width(ui.available_width()),
                    );
                });
        }
        if self.voicebank_import.is_some() {
            egui::Window::new(crate::i18n::tr("App.InstallingVoicebank"))
                .id(egui::Id::unique("utau_voice_install_progress"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.set_min_width(340.);
                    ui.label(&self.voicebank_import_progress.1);
                    ui.add(
                        egui::ProgressBar::new(self.voicebank_import_progress.0)
                            .desired_width(ui.available_width()),
                    );
                });
        }
        let has_dragged_files = ctx.input(|input| !input.raw.hovered_files.is_empty());
        if has_dragged_files {
            let viewport = ctx.viewport_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("voicebank-drop-overlay"),
            ));
            painter.rect_filled(viewport, 0.0, Color32::from_black_alpha(180));
            painter.rect_stroke(
                viewport.shrink(24.0),
                12.0,
                Stroke::new(2.0, accent_primary()),
                egui::StrokeKind::Inside,
            );
            painter.text(
                viewport.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tr("App.DropFilesOverlay"),
                egui::FontId::proportional(24.0),
                Color32::WHITE,
            );
        }
        if self.dirty_prompt.is_none()
            && self.startup_prompt.is_none()
            && let Some((path, _)) = self.pending_project_import.as_ref()
        {
            let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
            let is_midi =
                extension.eq_ignore_ascii_case("mid") || extension.eq_ignore_ascii_case("midi");
            let source = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut add_tracks = false;
            let mut open_new = false;
            let mut cancel = false;
            let response =
                egui::Modal::new(egui::Id::unique("project-import-choice")).show(&ctx, |ui| {
                    ui.heading(if is_midi {
                        crate::i18n::tr("App.ImportMidi")
                    } else {
                        crate::i18n::tr("App.ImportProjectFile")
                    });
                    ui.label(source);
                    ui.label(if is_midi {
                        crate::i18n::tr("App.HowImportMidi")
                    } else {
                        crate::i18n::tr("App.HowUseFile")
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("App.CreateNewTracks")).clicked() {
                            add_tracks = true;
                        }
                        if ui.button(crate::i18n::tr("App.OpenAsNewProject")).clicked() {
                            open_new = true;
                        }
                        if ui.button(crate::i18n::tr("App.Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            if add_tracks {
                self.apply_pending_project_import(false);
            } else if open_new {
                self.request_apply_pending_import_new();
            } else if cancel || response.should_close() {
                self.pending_project_import = None;
                self.status = crate::i18n::tr("App.ProjectImportCancelled").into();
            }
        }
        self.show_data_safety_modals(&ctx);
        self.advance_drop_queue();
        if self.playing && self.audio.is_waiting_for_render() {
            let panel = Rect::from_center_size(ctx.viewport_rect().center(), egui::vec2(188., 48.));
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("audio-rendering-overlay"),
            ));
            painter.rect_filled(panel, 6., Color32::from_black_alpha(220));
            painter.text(
                panel.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tr("App.RenderingAudio"),
                egui::FontId::proportional(18.),
                Color32::WHITE,
            );
        }
        if self.playing {
            let project_end = self.project.end() as f32;
            let position = self.audio.position();
            let reached_end =
                self.audio.is_playing() && project_end > 0. && position >= project_end;
            if self.audio.is_playing() && !reached_end {
                self.playhead = position;
                if self.playback_follow_notes {
                    let piano_width = self.piano_viewport_width().max(1.);
                    let visible_ticks = piano_width / self.piano_tick_width;
                    let camera_delta = self.playhead - self.piano_scroll;
                    let frame_seconds = ctx.input(|input| input.stable_dt).clamp(1. / 240., 0.1);
                    let camera_blend = 1. - (-frame_seconds / 0.16).exp();
                    if camera_delta.abs() > visible_ticks * 0.75 {
                        self.piano_scroll = self.playhead.max(0.);
                    } else {
                        self.piano_scroll += camera_delta * camera_blend;
                    }
                    let rows = self.piano_visible_rows();
                    if let Some(target) = self.playback_pitch_target(visible_ticks, rows) {
                        let filtered_target = self
                            .pitch_follow_target
                            .map_or(target, |previous| previous + (target - previous) * 0.12);
                        self.pitch_follow_target = Some(filtered_target);
                        let delta = filtered_target - self.pitch_scroll;
                        if delta.abs() > 0.1 {
                            self.pitch_scroll += (delta * 0.11).clamp(-0.22, 0.22);
                        }
                    }
                    self.follow_arrangement_scroll(viewport_width);
                } else {
                    self.follow_legacy_scroll(viewport_width);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                self.pitch_follow_target = None;
                self.playing = false;
                self.playhead = 0.;
                self.piano_scroll = 0.;
                self.arrangement_scroll = 0.;
                if self.pending_synthv_playback {
                    self.pending_synthv_playback = false;
                    if let Some(cancel) = &self.synthv_render_cancel {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                self.audio.stop();
                if self.loop_playback {
                    self.toggle_playback();
                } else {
                    self.status = crate::i18n::tr("App.PreviewFinished").into();
                }
            }
        } else {
            self.pitch_follow_target = None;
        }
        let project_changed = self
            .undo_gesture_snapshot
            .as_ref()
            .is_some_and(|snapshot| self.project != *snapshot);
        if project_changed {
            self.project.validate();
            if self.is_ez_mode() && self.pitch_assist {
                self.apply_pitch_assist_if_enabled(false);
            }
            self.refresh_dirty();
            let frame_project = self.undo_gesture_snapshot.as_ref().unwrap();
            self.audio.update_track_mix(&self.project);
            let render_changed = audio::project_render_signature(&self.project)
                != audio::project_render_signature(frame_project);
            if render_changed {
                if self.playing {
                    self.playhead = self.audio.position();
                    self.audio.stop();
                    self.playing = false;
                }
                if self.synthv_render.is_some() {
                    self.playing = false;
                    if let Some(cancel) = &self.synthv_render_cancel {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.pending_synthv_playback = false;
                }
            }
            if !self.undo_captured_this_frame && !self.undo_gesture_active {
                let frame_project = self.undo_gesture_snapshot.take().unwrap();
                self.undo_stack.push(frame_project);
                if self.undo_stack.len() > 100 {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
            } else {
                self.undo_gesture_snapshot = None;
            }
        }
        let pointer_down = ctx.input(|input| input.pointer.any_down());
        if pointer_down {
            if self.undo_captured_this_frame || project_changed {
                self.undo_gesture_active = true;
            }
        } else {
            self.undo_gesture_active = false;
            self.undo_gesture_snapshot = None;
        }
        // Любое действие пользователя (клик, клавиша, вставка) могло изменить
        // проект в обход undo-жеста — обновляем dirty-флаг по эталону.
        if capture_project && self.clean_project.is_some() {
            self.refresh_dirty();
        }
        self.show_lyrics_demo_window(&ctx);
        self.updates.show_window(&ctx, &mut self.status);
        if !self.startup_traced {
            self.startup_traced = true;
            platform::trace_startup("first-frame");
        }
        report_slow_ui_frame(
            profile_ui,
            frame_started,
            background_elapsed,
            arrangement_elapsed,
            piano_elapsed,
            &self.project,
        );
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.snapshot_active_mode();
        if let Err(error) = self.ui_preferences.save(&self.preferences_path) {
            eprintln!(
                "{}",
                crate::i18n::trf("Mode.SaveFailed", &[&crate::i18n::error_text(&error)])
            );
        }
        // При чистом выходе убираем lock/автосохранение и запоминаем сессию.
        // Если изменения почему-то остались неразрешёнными, оставляем
        // автосохранение и lock для восстановления при следующем запуске.
        if !self.dirty && self.startup_prompt.is_none() {
            self.finish_clean_exit();
        }
    }
}

impl FreeloidApp {
    fn bring_workspace_panel_to_front(&mut self, panel: WorkspacePanel) {
        self.workspace_panel_order.retain(|item| *item != panel);
        self.workspace_panel_order.push(panel);
    }

    pub(super) fn playback_pitch_target(&self, visible_ticks: f32, rows: f32) -> Option<f32> {
        let part = self.part()?;
        let window_start = self.playhead;
        let window_end = self.playhead + visible_ticks * 0.25;
        let part_start = part.position as f32;
        let mut tones = part
            .notes
            .iter()
            .filter_map(|note| {
                let start = part_start + note.position as f32;
                let end = start + note.duration as f32;
                (end >= window_start && start <= window_end).then_some(note.tone as f32)
            })
            .collect::<Vec<_>>();
        if tones.is_empty() {
            return None;
        }
        tones.sort_by(f32::total_cmp);
        let median = tones[tones.len() / 2];
        Some((median + rows * 0.5).clamp(rows - 1., 131.))
    }

    fn arrangement_follow_blocked(&mut self, span: f32, margin: f32) -> bool {
        if !self.arrangement_view.follow_suspended {
            return false;
        }
        if self.playhead >= self.arrangement_scroll
            && self.playhead <= self.arrangement_scroll + span * margin
        {
            self.arrangement_view.follow_suspended = false;
            return false;
        }
        true
    }

    fn follow_arrangement_scroll(&mut self, viewport_width: f32) {
        let viewport = if self.arrangement_view.timeline_width > 0. {
            self.arrangement_view.timeline_width
        } else {
            (viewport_width - 324.).max(1.)
        };
        let span = viewport / self.arrangement_tick_width;
        if self.arrangement_follow_blocked(span, 0.76) {
            return;
        }
        if self.playhead < self.arrangement_scroll
            || self.playhead > self.arrangement_scroll + span * 0.76
        {
            self.arrangement_scroll = (self.playhead - span * 0.76).max(0.);
        }
    }

    fn follow_legacy_scroll(&mut self, viewport_width: f32) {
        let arrangement_width = if self.arrangement_view.timeline_width > 0. {
            self.arrangement_view.timeline_width
        } else {
            (viewport_width - 324.).max(1.)
        };
        let arrangement_span = arrangement_width.max(1.) / self.arrangement_tick_width;
        let arrangement_blocked = self.arrangement_follow_blocked(arrangement_span, 0.9);
        let piano_width = self.piano_viewport_width().max(1.);
        let piano_span = piano_width.max(1.) / self.piano_tick_width;
        if self.playhead < self.piano_scroll || self.playhead > self.piano_scroll + piano_span * 0.9
        {
            self.piano_scroll = (self.playhead - piano_span * 0.1).max(0.);
        }
        if !arrangement_blocked
            && (self.playhead < self.arrangement_scroll
                || self.playhead > self.arrangement_scroll + arrangement_span * 0.9)
        {
            self.arrangement_scroll = (self.playhead - arrangement_span * 0.1).max(0.);
        }
    }
}

impl FreeloidApp {
    fn show_bounce_panel_if_open(&mut self, ui: &mut egui::Ui) {
        if self.show_bounce {
            self.show_bounce_panel(ui);
        }
    }

    fn show_inspector_panel(
        &mut self,
        ui: &mut egui::Ui,
        language_choices: &[String],
        style_choices: &[String],
        voice_choices: &[String],
        model_version: Option<u8>,
        voice_settings_path_available: bool,
        voice_settings_scan_done: bool,
        open_singer_picker: &mut bool,
        inspector_solo_change: &mut Option<(usize, bool)>,
    ) {
        if self.show_inspector {
            let ez_mode = self.is_ez_mode();
            let current_language = self.ui_preferences.language;
            let mut language_request = None;
            let mut request_pro_mode = false;
            let mut pitch_assist_request = None;
            let mut close_inspector = false;
            let mut synthv_settings_before = None;
            let mut synthv_settings_changed = false;
            egui::Panel::right("track_settings_panel")
                .default_size(RIGHT_PANEL_WIDTH)
                .min_size(RIGHT_PANEL_WIDTH)
                .resizable(false)
                .show(ui, |ui| {
                    ui.set_width(RIGHT_PANEL_WIDTH);
                    ui.horizontal(|ui| {
                        ui.heading(crate::i18n::tr("App.TrackSettingsTip"));
                        if ui.small_button("×").on_hover_text(crate::i18n::tr("App.ClosePanelTip")).clicked() {
                            close_inspector = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Settings.Language"));
                        let selected_label = match current_language {
                            ui_settings::LanguagePreference::Auto => {
                                crate::i18n::tr("Settings.LanguageAuto")
                            }
                            ui_settings::LanguagePreference::Russian => {
                                crate::i18n::tr("Settings.LanguageRussian")
                            }
                            ui_settings::LanguagePreference::English => {
                                crate::i18n::tr("Settings.LanguageEnglish")
                            }
                        };
                        egui::ComboBox::from_id_salt("interface_language_combo")
                            .selected_text(selected_label)
                            .width(140.0)
                            .show_ui(ui, |ui| {
                                for (value, label) in [
                                    (
                                        ui_settings::LanguagePreference::Auto,
                                        crate::i18n::tr("Settings.LanguageAuto"),
                                    ),
                                    (
                                        ui_settings::LanguagePreference::Russian,
                                        crate::i18n::tr("Settings.LanguageRussian"),
                                    ),
                                    (
                                        ui_settings::LanguagePreference::English,
                                        crate::i18n::tr("Settings.LanguageEnglish"),
                                    ),
                                ] {
                                    if ui.selectable_label(current_language == value, label).clicked()
                                    {
                                        language_request = Some(value);
                                    }
                                }
                            });
                    });
                    if ez_mode {
                        ui.add_space(4.);
                        ui.small(crate::i18n::tr("Mode.EzInspectorHint"));
                        ui.checkbox(&mut self.beginner_hints, crate::i18n::tr("Mode.HintsToggle"));
                        let mut pitch_assist = self.pitch_assist;
                        if ui
                            .checkbox(&mut pitch_assist, crate::i18n::tr("Mode.PitchAssistToggle"))
                            .on_hover_text(crate::i18n::tr("Mode.PitchAssistTip"))
                            .changed()
                        {
                            pitch_assist_request = Some(pitch_assist);
                        }
                        if ui
                            .button(crate::i18n::tr("Mode.GoPro"))
                            .on_hover_text(crate::i18n::tr("Mode.SwitchToProTip"))
                            .clicked()
                        {
                            request_pro_mode = true;
                        }
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let generated_phones = self
                            .project
                            .tracks
                            .get(self.selected_track)
                            .and_then(|track| {
                                let part = track.voice_parts.get(self.selected_part)?;
                                let bank = self.voicebanks.iter().find(|bank| {
                                    track.voicebank_path.as_deref() == bank.root.to_str()
                                });
                                Some(track.phonemes(
                                    part,
                                    bank,
                                    &self.project.axis(),
                                    &self.project.expression_descriptors,
                                ))
                            })
                            .unwrap_or_default();
                        let selected_part_note_ids: Vec<_> = self
                            .project
                            .tracks
                            .get(self.selected_track)
                            .and_then(|track| track.voice_parts.get(self.selected_part))
                            .map(|part| part.notes.iter().map(|note| note.id).collect())
                            .unwrap_or_default();
                        let inspector_axis = self.project.axis();
                        if let Some(track) = self.project.tracks.get_mut(self.selected_track) {
                            ui.heading(crate::i18n::tr("App.GeneralSettings"));
                            ui.text_edit_singleline(&mut track.name);
                            ui.horizontal(|ui| {
                                accent_checkbox(ui, &mut track.mute, crate::i18n::tr("App.Mute"));
                                if accent_checkbox(ui, &mut track.solo, crate::i18n::tr("App.Solo")).changed() {
                                    *inspector_solo_change =
                                        Some((self.selected_track, track.solo));
                                }
                            });
                            ui.label(crate::i18n::tr("App.Level"));
                            ui.add(
                                egui::Slider::new(&mut track.volume, 0.0..=2.0).show_value(true),
                            );
                            ui.label(crate::i18n::tr("App.Pan"));
                            ui.add(egui::Slider::new(&mut track.pan, -1.0..=1.0).show_value(true));
                            if self.selected_audio.is_none()
                                && let Some(part) = track.voice_parts.get_mut(self.selected_part)
                            {
                                ui.heading(crate::i18n::tr("App.SelectedPart"));
                                ui.label(crate::i18n::tr("App.Name"));
                                ui.text_edit_singleline(&mut part.name);
                                let bar_length = inspector_axis.meter(part.position).length();
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.Start"));
                                    ui.add(
                                        egui::DragValue::new(&mut part.position)
                                            .range(i32::MIN..=i32::MAX)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                let mut auto_length = part.duration <= 0;
                                if ui
                                    .checkbox(&mut auto_length, crate::i18n::tr("App.FitLengthToBars"))
                                    .changed()
                                {
                                    part.duration = if auto_length {
                                        0
                                    } else {
                                        part.length(bar_length)
                                    };
                                }
                                if auto_length {
                                    ui.small(crate::i18n::trf(
                                        "App.AutoLength",
                                        &[&part.length(bar_length).to_string()],
                                    ));
                                } else {
                                    let minimum_length = part.min_length();
                                    ui.horizontal(|ui| {
                                        ui.label(crate::i18n::tr("App.Length"));
                                        ui.add(
                                            egui::DragValue::new(&mut part.duration)
                                                .range(minimum_length..=i32::MAX)
                                                .suffix(crate::i18n::tr("App.TicksSuffix")),
                                        );
                                    });
                                }
                            }
                            if track.audio_parts.is_empty() {
                                ui.separator();
                                ui.heading(crate::i18n::tr("Mode.EzShowAdvanced"));
                                let voice_label = track
                                    .singer_name
                                    .as_deref()
                                    .map(|name| {
                                        let engine_name = engine::find(&track.engine_id)
                                            .map_or(track.engine_id.as_str(), |item| item.name);
                                        format!("{name} • {engine_name}")
                                    })
                                    .unwrap_or_else(|| crate::i18n::tr("App.SelectVoice").to_owned());
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 38.],
                                        egui::Button::new(
                                            egui::RichText::new(voice_label).strong(),
                                        ),
                                    )
                                    .clicked()
                                {
                                    *open_singer_picker = true;
                                }
                                if !track.engine_is_selected() {
                                    ui.small(crate::i18n::tr("App.ChooseEngineForVoice"));
                                } else if !ez_mode
                                    && let Some(voice_engine) = engine::find(&track.engine_id)
                                {
                                    let settings_context = freeloid_engine_api::EngineSettingsContext {
                                        languages: language_choices.to_vec(),
                                        styles: style_choices.to_vec(),
                                        voices: voice_choices.to_vec(),
                                        model_version,
                                        scan_pending: voice_settings_path_available
                                            && !voice_settings_scan_done,
                                    };
                                    for setting in engine::describe_settings(
                                        &track.engine_id,
                                        track,
                                        &settings_context,
                                    ) {
                                        let mut value = setting.value;
                                        let mut changed = false;
                                        match &mut value {
                                            freeloid_engine_api::EngineSettingValue::Choice {
                                                selected,
                                                options,
                                            } => {
                                                let selected_label = options
                                                    .iter()
                                                    .find(|(option, _)| option == selected)
                                                    .map_or(crate::i18n::tr("App.SelectOption"), |(_, label)| label.as_str());
                                                egui::ComboBox::from_id_salt((
                                                    "engine_setting",
                                                    &track.engine_id,
                                                    &setting.id,
                                                ))
                                                .selected_text(selected_label)
                                                .width(ui.available_width())
                                                .show_ui(ui, |ui| {
                                                    for (option, label) in options {
                                                        changed |= ui
                                                            .selectable_value(
                                                                selected,
                                                                option.clone(),
                                                                label.as_str(),
                                                            )
                                                            .changed();
                                                    }
                                                });
                                            }
                                            freeloid_engine_api::EngineSettingValue::Unsigned(number) => {
                                                ui.horizontal(|ui| {
                                                    ui.label(&setting.label);
                                                    changed = ui
                                                        .add(
                                                            egui::DragValue::new(number)
                                                                .range(0..=u32::MAX),
                                                        )
                                                        .changed();
                                                });
                                            }
                                            freeloid_engine_api::EngineSettingValue::Text(text) => {
                                                ui.horizontal(|ui| {
                                                    ui.label(&setting.label);
                                                    let mut text_value = text.clone().unwrap_or_default();
                                                    changed |= ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut text_value)
                                                                .hint_text(setting.placeholder.as_deref().unwrap_or(crate::i18n::tr("App.EnterValue")))
                                                                .desired_width(150.0),
                                                        )
                                                        .changed();
                                                    if changed {
                                                        *text = (!text_value.is_empty()).then_some(text_value);
                                                    }
                                                    if text.is_some() && ui.small_button(crate::i18n::tr("App.Clear")).clicked() {
                                                        *text = None;
                                                        changed = true;
                                                    }
                                                });
                                            }
                                            freeloid_engine_api::EngineSettingValue::Slider {
                                                value,
                                                minimum,
                                                maximum,
                                            } => {
                                                ui.horizontal(|ui| {
                                                    if !setting.label.is_empty() {
                                                        ui.label(&setting.label);
                                                    }
                                                    changed = ui
                                                        .add(
                                                            egui::Slider::new(value, *minimum..=*maximum)
                                                                .show_value(true),
                                                        )
                                                        .changed();
                                                });
                                            }
                                            freeloid_engine_api::EngineSettingValue::Information(text) => {
                                                ui.small(text);
                                            }
                                        }
                                        if changed {
                                            if synthv_settings_before.is_none() {
                                                synthv_settings_before = Some(track.engine_settings.clone());
                                            }
                                            synthv_settings_changed |=
                                                engine::apply_setting(track, &setting.id, value);
                                        }
                                        if let Some(help) = setting.help {
                                            ui.small(help);
                                        }
                                    }
                                    let phonemizers = voice_engine.phonemizers();
                                    let selected = phonemizers
                                        .iter()
                                        .find(|kind| kind.id == track.phonemizer)
                                        .map_or(crate::i18n::tr("App.CustomPhonemizer"), |kind| kind.name);
                                    egui::ComboBox::from_id_salt("track_phonemizer")
                                        .selected_text(selected)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            for kind in phonemizers {
                                                ui.selectable_value(
                                                    &mut track.phonemizer,
                                                    kind.id.to_owned(),
                                                    kind.name,
                                                );
                                            }
                                        });
                                }
                            }
                            if let Some(audio) = self
                                .selected_audio
                                .and_then(|index| track.audio_parts.get_mut(index))
                            {
                                ui.heading(crate::i18n::tr("App.SelectedAudioPart"));
                                ui.label(crate::i18n::tr("App.Name"));
                                ui.text_edit_singleline(&mut audio.name);
                                if !ez_mode && let Some(file_name) = std::path::Path::new(&audio.path)
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                {
                                    ui.small(crate::i18n::trf("App.SourceLabel", &[file_name]));
                                }
                                let source_exists = std::path::Path::new(&audio.path).is_file();
                                ui.colored_label(
                                    if source_exists {
                                        Color32::from_rgb(112, 190, 137)
                                    } else {
                                        Color32::from_rgb(235, 104, 112)
                                    },
                                    if source_exists {
                                        crate::i18n::tr("App.SourceAvailable")
                                    } else {
                                        crate::i18n::tr("App.SourceMissing")
                                    },
                                );
                                ui.add(egui::Label::new(audio.path.clone()).wrap());
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.Start"));
                                    ui.add(
                                        egui::DragValue::new(&mut audio.position)
                                            .range(0..=i32::MAX)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.Length"));
                                    ui.add(
                                        egui::DragValue::new(&mut audio.duration)
                                            .range(1..=i32::MAX)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                if !ez_mode {
                                let source_length = audio.source_duration_ms;
                                let source_length_known =
                                    source_length.is_finite() && source_length > 0.;
                                let source_length = if source_length_known {
                                    source_length
                                } else {
                                    1_000_000_000.
                                };
                                if source_length_known {
                                    audio.source_offset_ms =
                                        audio.source_offset_ms.clamp(0., source_length);
                                }
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.SourceOffset"));
                                    ui.add(
                                        egui::DragValue::new(&mut audio.source_offset_ms)
                                            .range(0.0..=source_length)
                                            .speed(1.0)
                                            .suffix(crate::i18n::tr("App.MillisecondsSuffix")),
                                    );
                                });
                                if !source_length_known {
                                    ui.small(
                                        crate::i18n::tr("App.SourceDurationUnknown"),
                                    );
                                }
                                let max_trim = if source_length_known {
                                    (source_length - audio.source_offset_ms).max(0.)
                                } else {
                                    1_000_000_000.
                                };
                                if source_length_known {
                                    audio.trim_end_ms = audio.trim_end_ms.clamp(0., max_trim);
                                }
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.TrimFromEnd"));
                                    ui.add(
                                        egui::DragValue::new(&mut audio.trim_end_ms)
                                            .range(0.0..=max_trim)
                                            .speed(1.0)
                                            .suffix(crate::i18n::tr("App.MillisecondsSuffix")),
                                    );
                                });
                                let fade_in_limit = (audio.duration - audio.fade_out - 120).max(0);
                                audio.fade_in = audio.fade_in.clamp(0, fade_in_limit);
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.FadeIn"));
                                    ui.add(
                                        egui::DragValue::new(&mut audio.fade_in)
                                            .range(0..=fade_in_limit)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                let fade_out_limit = (audio.duration - audio.fade_in - 120).max(0);
                                audio.fade_out = audio.fade_out.clamp(0, fade_out_limit);
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.FadeOut"));
                                    ui.add(
                                        egui::DragValue::new(&mut audio.fade_out)
                                            .range(0..=fade_out_limit)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                }
                            }
                            ui.add_space(18.0);
                            if let Some(note) = track
                                .voice_parts
                                .iter_mut()
                                .flat_map(|part| part.notes.iter_mut())
                                .find(|note| Some(note.id) == self.selected_note)
                            {
                                ui.heading(crate::i18n::tr("App.SelectedNote"));
                                ui.label(crate::i18n::tr("App.Lyric"));
                                ui.text_edit_singleline(&mut note.lyric)
                                    .on_hover_text(crate::i18n::tr("Piano.EditLyricHint"));
                                if let Some(preview) = syllables::first_syllable_preview(&note.lyric) {
                                    ui.small(crate::i18n::trf("Piano.PreviewSyllable", &[&preview]));
                                }
                                if track.engine_id == UTAU_ENGINE_ID && !ez_mode {
                                ui.label(crate::i18n::tr("App.PhonemeAliasOverride"));
                                let mut phoneme_alias = note
                                    .phoneme_overrides
                                    .get(&0)
                                    .and_then(|override_| override_.phoneme.clone())
                                    .unwrap_or_default();
                                if ui.text_edit_singleline(&mut phoneme_alias).changed() {
                                    note.phoneme_overrides.entry(0).or_default().phoneme =
                                        (!phoneme_alias.trim().is_empty()).then_some(phoneme_alias);
                                }
                                {
                                    let selected = note
                                        .phonemizer
                                        .as_deref()
                                        .and_then(|id| {
                                            engine::phonemizer_name(&track.engine_id, id)
                                        })
                                        .unwrap_or_else(|| crate::i18n::tr("App.UseTrackPhonemizer").into());
                                    egui::ComboBox::from_id_salt(("note_phonemizer", note.id))
                                        .selected_text(selected)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut note.phonemizer,
                                                None,
                                                crate::i18n::tr("App.UseTrackPhonemizer"),
                                            );
                                            for kind in engine::phonemizers(&track.engine_id) {
                                                ui.selectable_value(
                                                    &mut note.phonemizer,
                                                    Some(kind.id.to_owned()),
                                                    kind.name,
                                                );
                                            }
                                        });
                                }
                                ui.collapsing(crate::i18n::tr("App.FirstPhonemeAttributes"), |ui| {
                                    for (abbr, label, default, min, max) in [
                                        ("vel", crate::i18n::tr("App.Consonant"), 100, 0, 200),
                                        ("vol", crate::i18n::tr("App.Volume"), 100, 0, 200),
                                        ("alt", crate::i18n::tr("App.Alternate"), 0, 0, 99),
                                        ("shft", crate::i18n::tr("App.ToneShift"), 0, -48, 48),
                                    ] {
                                        let mut value =
                                            note.phoneme_expression(0, abbr).unwrap_or(default);
                                        ui.horizontal(|ui| {
                                            ui.label(label);
                                            if ui
                                                .add(
                                                    egui::DragValue::new(&mut value)
                                                        .range(min..=max),
                                                )
                                                .changed()
                                            {
                                                note.expressions.insert(abbr.to_owned(), value);
                                                note.phoneme_expressions
                                                    .entry(0)
                                                    .or_default()
                                                    .insert(abbr.to_owned(), value);
                                            }
                                        });
                                    }
                                });
                                let voice_colors = self
                                    .voicebanks
                                    .iter()
                                    .find(|bank| {
                                        track.voicebank_path.as_deref() == bank.root.to_str()
                                    })
                                    .map(|bank| bank.info.voice_colors.clone())
                                    .unwrap_or_default();
                                if !voice_colors.is_empty() {
                                    let selected = note.phoneme_expression(0, "clr").unwrap_or(0);
                                    egui::ComboBox::from_id_salt(("note_phoneme_color", note.id))
                                        .selected_text(
                                            voice_colors
                                                .get(selected.max(0) as usize)
                                                .map(String::as_str)
                                                .unwrap_or(crate::i18n::tr("App.DefaultVoice")),
                                        )
                                        .show_ui(ui, |ui| {
                                            for (index, color) in voice_colors.iter().enumerate() {
                                                if ui
                                                    .selectable_label(
                                                        selected == index as i32,
                                                        color,
                                                    )
                                                    .clicked()
                                                {
                                                    note.expressions
                                                        .insert("clr".into(), index as i32);
                                                    note.phoneme_expressions
                                                        .entry(0)
                                                        .or_default()
                                                        .insert("clr".into(), index as i32);
                                                }
                                            }
                                        });
                                }
                                ui.collapsing(crate::i18n::tr("App.PhonemeTiming"), |ui| {
                                    let mut override_ =
                                        note.phoneme_overrides.get(&0).cloned().unwrap_or_default();
                                    let mut changed = false;
                                    let mut offset = override_.offset.unwrap_or(0);
                                    ui.horizontal(|ui| {
                                        ui.label(crate::i18n::tr("App.Offset"));
                                        changed |= ui
                                            .add(egui::DragValue::new(&mut offset).suffix(crate::i18n::tr("App.TicksSuffix")))
                                            .changed();
                                    });
                                    if changed {
                                        override_.offset = Some(offset);
                                    }
                                    for (label, field) in [
                                        (crate::i18n::tr("App.Preutterance"), &mut override_.preutter_delta),
                                        (crate::i18n::tr("App.Overlap"), &mut override_.overlap_delta),
                                        (crate::i18n::tr("App.Attack"), &mut override_.attack_time_delta),
                                        (crate::i18n::tr("App.Release"), &mut override_.release_time_delta),
                                    ] {
                                        let mut value = field.unwrap_or(0.);
                                        ui.horizontal(|ui| {
                                            ui.label(label);
                                            if ui
                                                .add(egui::DragValue::new(&mut value).suffix(crate::i18n::tr("App.MillisecondsSuffix")))
                                                .changed()
                                            {
                                                *field = Some(value);
                                                changed = true;
                                            }
                                        });
                                    }
                                    if changed {
                                        note.phoneme_overrides.insert(0, override_);
                                    }
                                });
                                let additional: Vec<_> = generated_phones
                                    .iter()
                                    .filter(|phone| {
                                        phone.phoneme_index > 0
                                            && selected_part_note_ids
                                                .get(phone.notes.start)
                                                .is_some_and(|parent_id| *parent_id == note.id)
                                    })
                                    .cloned()
                                    .collect();
                                for phone in additional {
                                    ui.collapsing(
                                        crate::i18n::trf(
                                            "App.PhonemeDots",
                                            &[
                                                &phone.phoneme_index.to_string(),
                                                &phone.alias,
                                            ],
                                        ),
                                        |ui| {
                                            let index = phone.phoneme_index;
                                            let mut override_ = note
                                                .phoneme_overrides
                                                .get(&index)
                                                .cloned()
                                                .unwrap_or_default();
                                            let mut changed = false;
                                            let mut alias = override_
                                                .phoneme
                                                .clone()
                                                .unwrap_or_else(|| phone.alias.clone());
                                            ui.horizontal(|ui| {
                                                ui.label(crate::i18n::tr("App.Alias"));
                                                if ui.text_edit_singleline(&mut alias).changed() {
                                                    override_.phoneme = if alias.trim().is_empty()
                                                        || alias == phone.alias
                                                    {
                                                        None
                                                    } else {
                                                        Some(alias.clone())
                                                    };
                                                    changed = true;
                                                }
                                            });
                                            let base_offset =
                                                phone.offset - override_.offset.unwrap_or(0);
                                            let mut offset = phone.offset;
                                            ui.horizontal(|ui| {
                                                ui.label(crate::i18n::tr("App.Position"));
                                                if ui
                                                    .add(
                                                        egui::DragValue::new(&mut offset)
                                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                                    )
                                                    .changed()
                                                {
                                                    override_.offset = Some(offset - base_offset);
                                                    changed = true;
                                                }
                                            });
                                            ui.collapsing(crate::i18n::tr("App.PhonemeAttributes"), |ui| {
                                                if !voice_colors.is_empty() {
                                                    let selected = note
                                                        .phoneme_expression(index, "clr")
                                                        .unwrap_or(0);
                                                    egui::ComboBox::from_id_salt((
                                                        "indexed_phoneme_color",
                                                        note.id,
                                                        index,
                                                    ))
                                                    .selected_text(
                                                        voice_colors
                                                            .get(selected.max(0) as usize)
                                                            .map(String::as_str)
                                                            .unwrap_or(crate::i18n::tr("App.DefaultVoice")),
                                                    )
                                                    .show_ui(ui, |ui| {
                                                        for (color_index, color) in
                                                            voice_colors.iter().enumerate()
                                                        {
                                                            if ui
                                                                .selectable_label(
                                                                    selected == color_index as i32,
                                                                    color,
                                                                )
                                                                .clicked()
                                                            {
                                                                note.set_phoneme_expression(
                                                                    index,
                                                                    "clr",
                                                                    Some(color_index as i32),
                                                                );
                                                            }
                                                        }
                                                    });
                                                }
                                                for (abbr, label, default, min, max) in [
                                                    ("vel", crate::i18n::tr("App.Consonant"), 100, 0, 200),
                                                    ("vol", crate::i18n::tr("App.Volume"), 100, 0, 200),
                                                    ("atk", crate::i18n::tr("App.Attack"), 100, 0, 200),
                                                    ("dec", "Decay", 0, 0, 100),
                                                    ("mod", "Modulation", 0, 0, 100),
                                                    ("alt", crate::i18n::tr("App.Alternate"), 0, 0, 16),
                                                    ("shft", crate::i18n::tr("App.ToneShift"), 0, -36, 36),
                                                ] {
                                                    let mut value = note
                                                        .phoneme_expression(index, abbr)
                                                        .unwrap_or(default);
                                                    ui.horizontal(|ui| {
                                                        ui.label(label);
                                                        if ui
                                                            .add(
                                                                egui::DragValue::new(&mut value)
                                                                    .range(min..=max),
                                                            )
                                                            .changed()
                                                        {
                                                            note.set_phoneme_expression(
                                                                index,
                                                                abbr,
                                                                Some(value),
                                                            );
                                                        }
                                                    });
                                                }
                                            });
                                            for (label, field) in [
                                                (crate::i18n::tr("App.Preutterance"), &mut override_.preutter_delta),
                                                (crate::i18n::tr("App.Overlap"), &mut override_.overlap_delta),
                                                (crate::i18n::tr("App.Attack"), &mut override_.attack_time_delta),
                                                (crate::i18n::tr("App.Release"), &mut override_.release_time_delta),
                                            ] {
                                                let mut value = field.unwrap_or(0.);
                                                ui.horizontal(|ui| {
                                                    ui.label(label);
                                                    if ui
                                                        .add(
                                                            egui::DragValue::new(&mut value)
                                                                .suffix(crate::i18n::tr("App.MillisecondsSuffix")),
                                                        )
                                                        .changed()
                                                    {
                                                        *field = Some(value);
                                                        changed = true;
                                                    }
                                                });
                                            }
                                            if changed {
                                                note.phoneme_overrides.insert(index, override_);
                                            }
                                        },
                                    );
                                }
                                if let Some(bank) = self.voicebanks.iter().find(|bank| {
                                    track.voicebank_path.as_deref() == bank.root.to_str()
                                }) {
                                    ui.menu_button(crate::i18n::tr("App.BrowseVoicebankAliases"), |ui| {
                                        ui.set_max_height(300.0);
                                        ui.text_edit_singleline(&mut self.alias_filter);
                                        let filter = self.alias_filter.to_lowercase();
                                        egui::ScrollArea::vertical().max_height(280.0).show(
                                            ui,
                                            |ui| {
                                                for sample in bank
                                                    .samples
                                                    .iter()
                                                    .filter(|sample| {
                                                        sample
                                                            .alias
                                                            .to_lowercase()
                                                            .contains(&filter)
                                                    })
                                                    .take(150)
                                                {
                                                    if ui
                                                        .selectable_label(
                                                            note.lyric == sample.alias,
                                                            &sample.alias,
                                                        )
                                                        .clicked()
                                                    {
                                                        note.lyric = sample.alias.clone();
                                                        ui.close();
                                                    }
                                                }
                                            },
                                        );
                                    });
                                }
                                }
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.Pitch"));
                                    ui.add(egui::DragValue::new(&mut note.tone).range(0..=127));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.StartInPart"));
                                    ui.add(
                                        egui::DragValue::new(&mut note.position)
                                            .range(i32::MIN..=i32::MAX)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("App.Length"));
                                    ui.add(
                                        egui::DragValue::new(&mut note.duration)
                                            .range(30..=i32::MAX)
                                            .suffix(crate::i18n::tr("App.TicksSuffix")),
                                    );
                                });
                                if !ez_mode {
                                    ui.horizontal(|ui| {
                                        ui.label(crate::i18n::tr("App.FinePitch"));
                                        ui.add(
                                            egui::DragValue::new(&mut note.tuning)
                                                .range(-1200..=1200)
                                                .suffix(crate::i18n::tr("App.CentsSuffix")),
                                        );
                                    });
                                }
                            } else {
                                ui.label(
                                    crate::i18n::tr("App.SelectNoteHint"),
                                );
                            }
                        }
                    });
                });
            if let Some(preference) = language_request {
                let ctx = ui.ctx().clone();
                self.set_language_preference(preference, &ctx);
            }
            if let Some(enabled) = pitch_assist_request {
                self.set_pitch_assist(enabled);
            }
            if request_pro_mode {
                self.set_ui_mode(ui_settings::UiMode::Pro);
            }
            if synthv_settings_changed
                && !self.undo_captured_this_frame
                && let Some(previous_settings) = synthv_settings_before
            {
                let mut previous_project = self.project.clone();
                if let Some(track) = previous_project.tracks.get_mut(self.selected_track) {
                    track.engine_settings = previous_settings;
                }
                self.undo_stack.push(previous_project);
                if self.undo_stack.len() > 100 {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
                self.undo_captured_this_frame = true;
            }
            if close_inspector {
                self.show_inspector = false;
            }
        }
    }
}
