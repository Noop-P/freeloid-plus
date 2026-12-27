//! Интеграция защиты от потери данных в приложение: dirty-state, диалоги
//! сохранения, фоновое автосохранение, восстановление после сбоя и перехват
//! закрытия окна штатными средствами eframe/egui.

use super::*;
use data_safety::{DirtyPrompt, LastSessionMeta, PendingAction, StartupPrompt};
use std::sync::atomic::{AtomicBool, Ordering};

impl FreeloidApp {
    pub(crate) fn session_meta(&self) -> LastSessionMeta {
        let project_name = if self.project.name.trim().is_empty() {
            self.window_file_name.clone()
        } else {
            self.project.name.clone()
        };
        LastSessionMeta {
            version: 1,
            project_name,
            original_path: self
                .file_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            saved_at: data_safety::unix_secs(),
            clean_exit: false,
        }
    }

    pub(crate) fn refresh_dirty(&mut self) {
        self.dirty = match &self.clean_project {
            Some(clean) => *clean != self.project,
            None => true,
        };
    }

    pub(crate) fn set_clean_baseline(&mut self) {
        self.clean_project = Some(self.project.clone());
        self.dirty = false;
    }

    /// Запуск сессии: проверяем оставшийся lock-файл/автосохранение и создаём
    /// новый lock текущего процесса.
    pub(crate) fn init_data_safety_startup(&mut self) {
        let offer = self.data_safety.inspect_startup();
        if let Err(error) = self.data_safety.begin_session() {
            self.status = crate::i18n::trf(
                "DataSafety.AutosaveFailed",
                &[&crate::i18n::error_text(&error)],
            );
        }
        match offer {
            Some(prompt) => {
                if !matches!(prompt, StartupPrompt::Recovery { .. }) {
                    self.data_safety.remove_autosave();
                }
                self.startup_prompt = Some(prompt);
            }
            None => self.data_safety.remove_autosave(),
        }
    }

    /// Обработка пути, переданного в командной строке.
    pub(crate) fn handle_startup_path(&mut self, path: Option<PathBuf>) {
        if let Some(path) = path {
            if self
                .startup_prompt
                .as_ref()
                .is_some_and(|prompt| matches!(prompt, StartupPrompt::Recovery { .. }))
            {
                // Сначала предлагаем восстановить аварийное автосохранение,
                // а путь из командной строки откроем после решения.
                self.deferred_startup_path = Some(path);
                return;
            }
            self.startup_prompt = None;
            self.open_or_import_path_now(&path);
        }
    }

    pub(crate) fn spawn_autosave(&mut self) {
        if self.autosave_in_flight.is_some() {
            return;
        }
        let project = self.project.clone();
        let meta = self.session_meta();
        let safety = self.data_safety.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (sender, receiver) = mpsc::channel();
        crate::platform::spawn_worker("autosave", move || {
            if worker_cancel.load(Ordering::Relaxed) {
                let _ = sender.send(Ok(None));
                return;
            }
            let result = export_for_extension("loid", &project).and_then(|bytes| {
                if worker_cancel.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                safety.write_autosave(&bytes, &meta).map(Some)
            });
            let _ = sender.send(result);
        });
        self.autosave_cancel = Some(cancel);
        self.autosave_in_flight = Some(receiver);
        self.autosave_last = Instant::now();
    }

    pub(crate) fn poll_autosave(&mut self, ctx: &egui::Context) {
        let mut completed: Option<Result<Option<LastSessionMeta>, String>> = None;
        if let Some(receiver) = self.autosave_in_flight.as_ref() {
            match receiver.try_recv() {
                Ok(result) => completed = Some(result),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => {
                    completed = Some(Err("autosave worker stopped".into()));
                }
            }
        }
        if let Some(result) = completed {
            self.autosave_in_flight = None;
            self.autosave_cancel = None;
            match result {
                Ok(_) => {}
                Err(error) => {
                    if !self.closing_approved {
                        self.status = crate::i18n::trf(
                            "DataSafety.AutosaveFailed",
                            &[&crate::i18n::error_text(&error)],
                        );
                    }
                }
            }
        }
        let blocked = self.dirty_prompt.is_some()
            || self.startup_prompt.is_some()
            || self.closing_approved;
        if self.dirty && !blocked && self.autosave_in_flight.is_none() {
            let elapsed = self.autosave_last.elapsed();
            if data_safety::autosave_due(elapsed) {
                self.spawn_autosave();
            } else {
                let remaining = Duration::from_secs(data_safety::AUTOSAVE_INTERVAL_SECS)
                    .saturating_sub(elapsed);
                ctx.request_repaint_after(remaining.max(Duration::from_millis(100)));
            }
        }
    }

    /// Штатное завершение: дожидаемся фоновой записи (если идёт), убираем
    /// автосохранение и lock-файл, записываем метаданные последней сессии.
    pub(crate) fn finish_clean_exit(&mut self) {
        if let Some(cancel) = self.autosave_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(receiver) = self.autosave_in_flight.take() {
            let _ = receiver.recv_timeout(Duration::from_millis(1500));
        }
        let meta = self.session_meta();
        if let Err(error) = self.data_safety.finish_clean_session(meta) {
            eprintln!(
                "{}",
                crate::i18n::trf(
                    "DataSafety.AutosaveFailed",
                    &[&crate::i18n::error_text(&error)]
                )
            );
        }
        self.dirty = false;
        self.clean_project = Some(self.project.clone());
    }

    pub(crate) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if !ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        if self.closing_approved {
            return;
        }
        if self.dirty_prompt.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            return;
        }
        if self.startup_prompt.is_some() {
            // Закрытие во время стартового диалога: не трогаем lock и
            // автосохранение, чтобы восстановление осталось доступным.
            self.closing_approved = true;
            return;
        }
        if self.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dirty_prompt = Some(DirtyPrompt {
                action: PendingAction::CloseWindow,
            });
        } else {
            self.closing_approved = true;
            self.finish_clean_exit();
        }
    }

    pub(crate) fn request_new_project(&mut self) {
        if self.dirty && self.dirty_prompt.is_none() {
            self.dirty_prompt = Some(DirtyPrompt {
                action: PendingAction::NewProject,
            });
        } else if !self.dirty {
            self.new_project();
        }
    }

    pub(crate) fn request_open(&mut self) {
        if self.dirty && self.dirty_prompt.is_none() {
            self.dirty_prompt = Some(DirtyPrompt {
                action: PendingAction::OpenDialog,
            });
        } else if !self.dirty {
            self.open_dialog_now();
        }
    }

    pub(crate) fn request_apply_pending_import_new(&mut self) {
        if self.pending_project_import.is_none() {
            return;
        }
        if self.dirty && self.dirty_prompt.is_none() {
            self.dirty_prompt = Some(DirtyPrompt {
                action: PendingAction::ApplyPendingImportNew,
            });
        } else if !self.dirty {
            self.apply_pending_project_import(true);
        }
    }

    pub(crate) fn execute_pending_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        match action {
            PendingAction::CloseWindow => {
                self.closing_approved = true;
                self.finish_clean_exit();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            PendingAction::NewProject => self.new_project(),
            PendingAction::OpenDialog => self.open_dialog_now(),
            PendingAction::OpenPath(path) => self.open_or_import_path_now(&path),
            PendingAction::ApplyPendingImportNew => self.apply_pending_project_import(true),
        }
    }

    pub(crate) fn restore_recovery(&mut self) {
        match self.data_safety.read_autosave() {
            Ok(Some(text)) => match Project::from_loid(&text) {
                Ok(project) => {
                    let meta = self.data_safety.read_meta().unwrap_or_default();
                    self.adopt_recovered_project(project, meta);
                    self.status = crate::i18n::trf(
                        "DataSafety.RestoredStatus",
                        &[&self.window_file_name.clone()],
                    );
                }
                Err(error) => {
                    self.status = crate::i18n::trf(
                        "DataSafety.RecoveryFailed",
                        &[&crate::i18n::error_text(&error)],
                    );
                }
            },
            Ok(None) => {
                self.status = crate::i18n::trf(
                    "DataSafety.RecoveryFailed",
                    &[crate::i18n::tr("DataSafety.Untitled")],
                );
            }
            Err(error) => {
                self.status = crate::i18n::trf(
                    "DataSafety.RecoveryFailed",
                    &[&crate::i18n::error_text(&error)],
                );
            }
        }
    }

    fn adopt_recovered_project(&mut self, project: Project, meta: LastSessionMeta) {
        self.audio.stop();
        self.playing = false;
        self.runtime_engine_states.clear();
        self.project = project;
        self.file_path = meta.original_path.as_ref().map(PathBuf::from);
        self.window_file_name = self
            .file_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .or_else(|| {
                (!meta.project_name.trim().is_empty()).then(|| meta.project_name.clone())
            })
            .unwrap_or_else(|| crate::i18n::tr("Main.DefaultDocumentName").into());
        self.project.validate();
        self.apply_pitch_assist_if_enabled(false);
        self.reset_document();
        self.refresh_voicebanks();
        self.scan_synthv_banks();
        self.scan_v6_banks();
        self.selected_track = 0;
        self.selected_part = 0;
        self.selected_note = None;
        self.playhead = 0.;
        if self.voicebanks_scanned {
            self.resolve_project_singers();
        }
        if self.synthv_banks_scanned {
            self.resolve_project_synthv();
        }
        if self.v6_banks_scanned {
            self.resolve_project_v6();
        }
        // Восстановленные изменения не записаны в исходный файл — проект
        // считается изменённым, а автосохранение перезаписываем сразу.
        self.clean_project = None;
        self.dirty = true;
        self.spawn_autosave();
    }

    pub(crate) fn show_data_safety_modals(&mut self, ctx: &egui::Context) {
        if let Some(prompt) = self.dirty_prompt.clone() {
            let name = self.window_file_name.clone();
            let mut choice: Option<u8> = None;
            let response = egui::Modal::new(egui::Id::unique("unsaved-changes")).show(ctx, |ui| {
                ui.set_min_width(380.);
                ui.heading(crate::i18n::tr("DataSafety.UnsavedTitle"));
                ui.label(crate::i18n::trf("DataSafety.UnsavedBody", &[&name]));
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    if ui
                        .button(crate::i18n::tr("DataSafety.Save"))
                        .on_hover_text(crate::i18n::tr("App.SaveProjectMenu"))
                        .clicked()
                    {
                        choice = Some(1);
                    }
                    if ui.button(crate::i18n::tr("DataSafety.Discard")).clicked() {
                        choice = Some(2);
                    }
                    if ui.button(crate::i18n::tr("App.Cancel")).clicked() {
                        choice = Some(3);
                    }
                });
            });
            if choice.is_none() && response.should_close() {
                choice = Some(3);
            }
            match choice {
                Some(1) => {
                    if self.save() {
                        self.dirty_prompt = None;
                        self.execute_pending_action(prompt.action, ctx);
                    }
                }
                Some(2) => {
                    self.dirty_prompt = None;
                    self.execute_pending_action(prompt.action, ctx);
                }
                Some(3) => {
                    self.dirty_prompt = None;
                }
                _ => {}
            }
        }
        if let Some(prompt) = self.startup_prompt.clone() {
            let mut decision: Option<u8> = None;
            match &prompt {
                StartupPrompt::Recovery {
                    project_name,
                    original_path,
                    ..
                } => {
                    let name = if project_name.trim().is_empty() {
                        crate::i18n::tr("DataSafety.Untitled").to_owned()
                    } else {
                        project_name.clone()
                    };
                    egui::Modal::new(egui::Id::unique("startup-recovery")).show(ctx, |ui| {
                        ui.set_min_width(420.);
                        ui.heading(crate::i18n::tr("DataSafety.RecoveryTitle"));
                        ui.label(crate::i18n::trf("DataSafety.RecoveryBody", &[&name]));
                        if let Some(path) = original_path {
                            ui.small(crate::i18n::trf("DataSafety.LastSavedPath", &[path]));
                        }
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::tr("DataSafety.Restore")).clicked() {
                                decision = Some(1);
                            }
                            if ui.button(crate::i18n::tr("DataSafety.StartNew")).clicked() {
                                decision = Some(2);
                            }
                        });
                    });
                }
                StartupPrompt::Continue { project_name, path } => {
                    let name = if project_name.trim().is_empty() {
                        crate::i18n::tr("DataSafety.Untitled").to_owned()
                    } else {
                        project_name.clone()
                    };
                    egui::Modal::new(egui::Id::unique("startup-continue")).show(ctx, |ui| {
                        ui.set_min_width(420.);
                        ui.heading(crate::i18n::tr("DataSafety.ContinueTitle"));
                        ui.label(crate::i18n::trf("DataSafety.ContinueBody", &[&name]));
                        ui.small(crate::i18n::trf(
                            "DataSafety.LastSavedPath",
                            &[&path.display().to_string()],
                        ));
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::tr("DataSafety.Continue")).clicked() {
                                decision = Some(1);
                            }
                            if ui.button(crate::i18n::tr("DataSafety.StartNew")).clicked() {
                                decision = Some(2);
                            }
                        });
                    });
                }
            }
            match decision {
                Some(1) => {
                    self.startup_prompt = None;
                    self.deferred_startup_path = None;
                    match prompt {
                        StartupPrompt::Recovery { .. } => self.restore_recovery(),
                        StartupPrompt::Continue { path, .. } => {
                            self.open_directly(&path);
                        }
                    }
                }
                Some(2) => {
                    self.startup_prompt = None;
                    self.data_safety.remove_autosave();
                    self.new_project();
                    if let Some(path) = self.deferred_startup_path.take() {
                        self.open_or_import_path_now(&path);
                    }
                }
                _ => {}
            }
        }
    }
}
