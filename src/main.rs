#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_assets;
mod app_banks;
mod app_files;
mod app_keyboard;
mod app_safety;
mod app_ui;
mod arrangement;
mod audio;
mod controls;
mod data_safety;
mod engine;
mod file_formats;
mod i18n;
mod lyrics_demo;
mod model;
mod piano;
mod platform;
mod render_hash;
mod single_instance;
mod syllables;
#[cfg(test)]
mod tests;
mod ui_settings;
mod updates;

use app_assets::save_cropped_bank_portrait;
use eframe::egui::{self, Align, Color32, Layout, Pos2, Rect, Sense, Stroke, Vec2};
use file_formats::{LoadedFile, export_for_extension, load_file};
#[cfg(test)]
use file_formats::{
    import_midi_bytes, parse_ust, parse_ust_bytes, parse_ustx, parse_ustx_at, parse_vsqx,
};
use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use model::{
    EngineTrackState, Note, PitchPointShape, Project, TICKS_PER_QUARTER, Track, UTAU_ENGINE_ID,
    VoicePart, default_lyric, new_id,
};
use single_instance::SingleInstance;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

const DEFAULT_DOCUMENT_FILE_NAME: &str = "New Project.loid";
const AUDIO_VIDEO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "mp1", "mp2", "mp3", "ogg", "oga", "flac", "aac", "m4a", "mp4", "aiff", "aif",
    "caf", "webm", "mkv", "mov", "m4v",
];
const RIGHT_PANEL_WIDTH: f32 = 320.0;

fn accent_primary() -> Color32 {
    Color32::from_rgb(0xE2, 0x2F, 0x4C)
}
fn accent_hover() -> Color32 {
    Color32::from_rgb(0xEA, 0x60, 0x7A)
}

fn track_color(index: usize) -> Color32 {
    [
        accent_primary(),
        accent_hover(),
        Color32::from_rgb(179, 48, 69),
        Color32::from_rgb(132, 59, 73),
        Color32::from_rgb(101, 53, 65),
    ][index % 5]
}

fn report_slow_ui_frame(
    enabled: bool,
    started: Instant,
    background: Duration,
    arrangement: Duration,
    piano: Duration,
    project: &Project,
) {
    let elapsed = started.elapsed();
    if !enabled || elapsed < Duration::from_millis(18) {
        return;
    }
    static LAST_REPORT: std::sync::OnceLock<std::sync::Mutex<Instant>> = std::sync::OnceLock::new();
    let last_report = LAST_REPORT.get_or_init(|| std::sync::Mutex::new(Instant::now()));
    let Ok(mut last_report) = last_report.lock() else {
        return;
    };
    if last_report.elapsed() < Duration::from_secs(1) {
        return;
    }
    *last_report = Instant::now();
    let (parts, notes) = project
        .tracks
        .iter()
        .fold((0usize, 0usize), |totals, track| {
            track
                .voice_parts
                .iter()
                .fold(totals, |(parts, notes), part| {
                    (parts + 1, notes + part.notes.len())
                })
        });
    let other = elapsed.saturating_sub(background + arrangement + piano);
    eprintln!(
        "Freeloid+ slow UI frame: total={:.1}ms background={:.1}ms arrangement={:.1}ms piano={:.1}ms other={:.1}ms tracks={} parts={} notes={}",
        elapsed.as_secs_f64() * 1000.,
        background.as_secs_f64() * 1000.,
        arrangement.as_secs_f64() * 1000.,
        piano.as_secs_f64() * 1000.,
        other.as_secs_f64() * 1000.,
        project.tracks.len(),
        parts,
        notes,
    );
}

fn is_empty_voice_track(track: &Track) -> bool {
    track.voicebank_path.is_none()
        && track.audio_parts.is_empty()
        && track.voice_parts.iter().all(|part| part.notes.is_empty())
}

fn is_unassigned_voice_track(track: &Track) -> bool {
    track.voicebank_path.as_deref().is_none_or(str::is_empty) && track.audio_parts.is_empty()
}

pub(crate) fn accent_checkbox(
    ui: &mut egui::Ui,
    checked: &mut bool,
    label: &str,
) -> egui::Response {
    ui.checkbox(checked, label)
}

#[derive(Clone, Debug)]
struct AccentCheckboxTheme;

impl egui::theme::StyleProvider<egui::widget_style::CheckboxStyle> for AccentCheckboxTheme {
    fn style(
        &mut self,
        args: &egui::widget_style::StyleArgs<'_>,
    ) -> egui::widget_style::CheckboxStyle {
        let mut default_theme = egui::theme::DefaultStyle;
        let mut checkbox_style: egui::widget_style::CheckboxStyle =
            egui::theme::StyleProvider::style(&mut default_theme, args);
        if args.state != egui::widget_style::WidgetState::Noninteractive {
            checkbox_style.check_stroke.color = accent_primary();
        }
        checkbox_style
    }
}

struct FreeloidApp {
    audio: audio::AudioEngine,
    project: Project,
    file_path: Option<PathBuf>,
    window_file_name: String,
    pending_project_import: Option<(PathBuf, Project)>,
    single_instance: Option<SingleInstance>,
    status: String,
    playing: bool,
    playhead: f32,
    selected_track: usize,
    selected_part: usize,
    selected_audio: Option<usize>,
    selected_note: Option<Uuid>,
    selected_notes: Vec<Uuid>,
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    runtime_engine_states: HashMap<usize, BTreeMap<String, EngineTrackState>>,
    undo_captured_this_frame: bool,
    undo_gesture_active: bool,
    undo_gesture_snapshot: Option<Project>,
    piano_scroll: f32,
    arrangement_scroll: f32,
    pitch_scroll: f32,
    pitch_follow_target: Option<f32>,
    show_singer_picker: bool,
    show_export_picker: bool,
    creating_track_from_singer_picker: bool,
    engine_picker_notice: Option<String>,
    singer_target_track: Option<usize>,
    new_track_engine_id: String,
    last_selected_engine_id: String,
    assign_singer_to_all_tracks: bool,
    override_singer_engine: bool,
    voicebanks: Vec<freeloid_engine_utau::Voicebank>,
    voicebank_images: HashMap<PathBuf, egui::TextureHandle>,
    voicebank_image_requests: HashMap<PathBuf, Receiver<Option<(egui::ColorImage, Color32)>>>,
    voicebank_image_failures: HashSet<PathBuf>,
    voicebank_theme_colors: HashMap<PathBuf, Color32>,
    keyboard_voice_samples: HashMap<String, BTreeMap<i32, Arc<audio::KeyboardReference>>>,
    keyboard_sample_order: VecDeque<(String, i32)>,
    keyboard_sample_failures: HashSet<(String, i32)>,
    keyboard_sample_request: Option<(
        String,
        i32,
        Receiver<Result<Arc<audio::KeyboardReference>, String>>,
    )>,
    keyboard_requested_tone: Option<i32>,
    keyboard_preview_tone: Option<i32>,
    voicebank_import: Option<Receiver<VoicebankImportMessage>>,
    voicebank_install_started: Option<Instant>,
    voicebank_install_result: Option<Result<(freeloid_engine_utau::Voicebank, bool), String>>,
    voicebank_delete: Option<Receiver<(PathBuf, Result<(), String>)>>,
    voicebank_scan_warnings: Vec<String>,
    synthv_import: Option<Receiver<SynthVImportMessage>>,
    synthv_import_started: Option<Instant>,
    synthv_import_result: Option<Result<PathBuf, String>>,
    synthv_import_progress: f32,
    v6_import: Option<Receiver<V6ImportMessage>>,
    v6_import_started: Option<Instant>,
    v6_import_result: Option<Result<PathBuf, String>>,
    v6_import_progress: f32,
    synthv_render: Option<Receiver<SynthVRenderMessage>>,
    updates: updates::UpdateChecker,
    show_bounce: bool,
    bounce_path_text: String,
    bounce_track_selection: Vec<bool>,
    workspace_panel_order: Vec<WorkspacePanel>,
    bounce_progress: f32,
    bounce_export: Option<Receiver<BounceUpdate>>,
    file_load: Option<Receiver<(PathBuf, Result<LoadedFile, String>)>>,
    dropped_file_queue: VecDeque<PathBuf>,
    drop_queue_active: bool,
    pending_picker_engine: Option<String>,
    pending_synthv_playback: bool,
    synthv_render_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    rendered_waveforms: HashMap<Uuid, audio::RenderedNoteWaveform>,
    voicebank_import_progress: (f32, String),
    utau_logo: Option<egui::TextureHandle>,
    synthv_logo: Option<egui::TextureHandle>,
    vocaloid6_logo: Option<egui::TextureHandle>,
    fallback_logo: Option<egui::TextureHandle>,
    synthv_banks: Vec<SynthVBank>,
    synthv_banks_scanned: bool,
    synthv_bank_scan: Option<Receiver<Vec<SynthVBank>>>,
    v6_banks: Vec<V6Bank>,
    v6_banks_scanned: bool,
    v6_bank_scan: Option<Receiver<Vec<V6Bank>>>,
    voice_settings: HashMap<String, freeloid_engine_api::EngineVoiceSettings>,
    voice_settings_scan: Option<
        Receiver<(
            String,
            Result<freeloid_engine_api::EngineVoiceSettings, String>,
        )>,
    >,
    selected_voicebank: Option<usize>,
    voicebanks_scanned: bool,
    alias_filter: String,
    show_inspector: bool,
    editor: piano::Editor,
    phoneme_cache: Option<piano::PhonemeCache>,
    arrangement_view: arrangement::View,
    piano_tool: PianoTool,
    snap_ticks: i32,
    arrangement_ratio: f32,
    arrangement_resize_origin: Option<(f32, f32)>,
    piano_tick_width: f32,
    arrangement_tick_width: f32,
    row_height: f32,
    show_vibrato: bool,
    show_pitch: bool,
    show_final_pitch: bool,
    pitch_overwrite: bool,
    show_phonemes: bool,
    show_expressions: bool,
    show_ghost_notes: bool,
    loop_playback: bool,
    playback_follow_notes: bool,
    startup_traced: bool,
    beginner_hints: bool,
    /// EZ Auto-Assist: жёлтые питч-кривые автоматически следуют за нотами.
    pitch_assist: bool,
    ui_preferences: ui_settings::UiPreferences,
    preferences_path: PathBuf,
    preferences_load_error: Option<String>,
    data_safety: data_safety::DataSafety,
    dirty: bool,
    clean_project: Option<Project>,
    dirty_prompt: Option<data_safety::DirtyPrompt>,
    startup_prompt: Option<data_safety::StartupPrompt>,
    closing_approved: bool,
    autosave_last: Instant,
    autosave_in_flight: Option<
        Receiver<Result<Option<data_safety::LastSessionMeta>, String>>,
    >,
    autosave_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    deferred_startup_path: Option<PathBuf>,
    direct_open: bool,
    show_lyrics_demo: bool,
    lyrics_demo_source: String,
    lyrics_demo_latin: String,
    lyrics_demo_syllables: String,
    lyrics_demo_feedback: Option<String>,
}

type SynthVBank = freeloid_engine_synthv::VoiceBank;
type V6Bank = freeloid_engine_v6::VoiceBank;

enum BounceUpdate {
    Progress(f32),
    Finished(Result<PathBuf, String>),
}

fn bank_install_time(path: &Path) -> std::time::SystemTime {
    path.metadata()
        .and_then(|metadata| metadata.modified())
        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
}

fn sort_synthv_banks(banks: &mut [SynthVBank]) {
    banks.sort_by_key(|bank| bank_install_time(&bank.root));
}

fn sort_v6_banks(banks: &mut [V6Bank]) {
    banks.sort_by_key(|bank| bank_install_time(&bank.root));
}

fn open_folder_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return Err(crate::i18n::tr("Main.OpeningFoldersUnsupported").into());

    command
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

enum VoicebankImportMessage {
    Progress(usize, usize, String),
    Finished(Result<(freeloid_engine_utau::Voicebank, bool), String>),
    Scanned(Vec<freeloid_engine_utau::Voicebank>, Vec<String>),
    Loaded(
        Result<freeloid_engine_utau::Voicebank, String>,
        Uuid,
        Option<Track>,
    ),
}

enum SynthVRenderMessage {
    Update(audio::SynthVRenderUpdate),
    Finished(Result<(), String>, render_hash::RenderKey),
}

enum SynthVImportMessage {
    Finished(Result<PathBuf, String>),
}

enum V6ImportMessage {
    Finished(Result<PathBuf, String>),
}

enum VoicebankContextAction {
    OpenFolder(PathBuf),
    Delete(PathBuf),
}

fn accept_synthv_phrase(pending: bool, playing: bool) -> bool {
    pending && playing
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PianoTool {
    Select,
    Draw,
    Erase,
    Knife,
    PitchPoint,
    DrawPitch,
    PitchLine,
    PitchSCurve,
    PitchSineWave,
    PitchSmoothen,
    DrawPlus,
}

fn piano_tool_key(tool: PianoTool) -> &'static str {
    match tool {
        PianoTool::Select => "select",
        PianoTool::Draw => "draw",
        PianoTool::Erase => "erase",
        PianoTool::Knife => "knife",
        PianoTool::PitchPoint => "pitch_point",
        PianoTool::DrawPitch => "draw_pitch",
        PianoTool::PitchLine => "pitch_line",
        PianoTool::PitchSCurve => "pitch_s_curve",
        PianoTool::PitchSineWave => "pitch_sine_wave",
        PianoTool::PitchSmoothen => "pitch_smooth",
        PianoTool::DrawPlus => "draw_plus",
    }
}

fn piano_tool_from_key(key: &str) -> PianoTool {
    match key {
        "select" => PianoTool::Select,
        "erase" => PianoTool::Erase,
        "knife" => PianoTool::Knife,
        "pitch_point" => PianoTool::PitchPoint,
        "draw_pitch" => PianoTool::DrawPitch,
        "pitch_line" => PianoTool::PitchLine,
        "pitch_s_curve" => PianoTool::PitchSCurve,
        "pitch_sine_wave" => PianoTool::PitchSineWave,
        "pitch_smooth" => PianoTool::PitchSmoothen,
        "draw_plus" => PianoTool::DrawPlus,
        _ => PianoTool::Draw,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkspacePanel {
    Inspector,
    Bounce,
}

impl Default for FreeloidApp {
    fn default() -> Self {
        let demo_project = Project::demo();
        let app = Self {
            audio: audio::AudioEngine::default(),
            project: demo_project.clone(),
            file_path: None,
            window_file_name: crate::i18n::tr("Main.DefaultDocumentName").into(),
            pending_project_import: None,
            single_instance: None,
            status: crate::i18n::tr("Main.DefaultStatus").into(),
            playing: false,
            playhead: 0.0,
            selected_track: 0,
            selected_part: 0,
            selected_audio: None,
            selected_note: None,
            selected_notes: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            runtime_engine_states: HashMap::new(),
            undo_captured_this_frame: false,
            undo_gesture_active: false,
            undo_gesture_snapshot: None,
            piano_scroll: 0.0,
            arrangement_scroll: 0.0,
            pitch_scroll: 71.,
            pitch_follow_target: None,
            show_singer_picker: false,
            show_export_picker: false,
            creating_track_from_singer_picker: false,
            engine_picker_notice: None,
            singer_target_track: None,
            new_track_engine_id: UTAU_ENGINE_ID.into(),
            last_selected_engine_id: UTAU_ENGINE_ID.into(),
            assign_singer_to_all_tracks: false,
            override_singer_engine: false,
            voicebanks: Vec::new(),
            voicebank_images: HashMap::new(),
            voicebank_image_requests: HashMap::new(),
            voicebank_image_failures: HashSet::new(),
            voicebank_theme_colors: HashMap::new(),
            keyboard_voice_samples: HashMap::new(),
            keyboard_sample_order: VecDeque::new(),
            keyboard_sample_failures: HashSet::new(),
            keyboard_sample_request: None,
            keyboard_requested_tone: None,
            keyboard_preview_tone: None,
            voicebank_import: None,
            voicebank_install_started: None,
            voicebank_install_result: None,
            voicebank_delete: None,
            synthv_import: None,
            synthv_import_started: None,
            synthv_import_result: None,
            synthv_import_progress: 0.,
            v6_import: None,
            v6_import_started: None,
            v6_import_result: None,
            v6_import_progress: 0.,
            synthv_render: None,
            updates: updates::UpdateChecker::default(),
            show_bounce: false,
            bounce_path_text: String::new(),
            bounce_track_selection: Vec::new(),
            workspace_panel_order: vec![WorkspacePanel::Inspector, WorkspacePanel::Bounce],
            bounce_progress: 0.,
            bounce_export: None,
            file_load: None,
            dropped_file_queue: VecDeque::new(),
            drop_queue_active: false,
            pending_picker_engine: None,
            pending_synthv_playback: false,
            synthv_render_cancel: None,
            rendered_waveforms: HashMap::new(),
            voicebank_import_progress: (0., String::new()),
            utau_logo: None,
            synthv_logo: None,
            vocaloid6_logo: None,
            fallback_logo: None,
            synthv_banks: Vec::new(),
            synthv_banks_scanned: false,
            synthv_bank_scan: None,
            v6_banks: Vec::new(),
            v6_banks_scanned: false,
            v6_bank_scan: None,
            voice_settings: HashMap::new(),
            voice_settings_scan: None,
            selected_voicebank: None,
            voicebank_scan_warnings: Vec::new(),
            voicebanks_scanned: false,
            alias_filter: String::new(),
            show_inspector: false,
            editor: Default::default(),
            phoneme_cache: None,
            arrangement_view: Default::default(),
            piano_tool: PianoTool::Draw,
            snap_ticks: 120,
            arrangement_ratio: 0.28,
            arrangement_resize_origin: None,
            piano_tick_width: 128.0 / 480.0,
            arrangement_tick_width: 24.0 / 480.0,
            row_height: 24.0,
            show_vibrato: true,
            show_pitch: true,
            show_final_pitch: false,
            pitch_overwrite: false,
            show_phonemes: true,
            show_expressions: true,
            show_ghost_notes: false,
            loop_playback: false,
            playback_follow_notes: true,
            startup_traced: false,
            beginner_hints: true,
            pitch_assist: false,
            ui_preferences: ui_settings::UiPreferences::default(),
            preferences_path: ui_settings::preferences_path(),
            preferences_load_error: None,
            data_safety: data_safety::DataSafety::new(app_assets::freeloid_data_dir()),
            dirty: false,
            clean_project: Some(demo_project),
            dirty_prompt: None,
            startup_prompt: None,
            closing_approved: false,
            autosave_last: Instant::now(),
            autosave_in_flight: None,
            autosave_cancel: None,
            deferred_startup_path: None,
            direct_open: false,
            show_lyrics_demo: false,
            lyrics_demo_source: String::new(),
            lyrics_demo_latin: String::new(),
            lyrics_demo_syllables: String::new(),
            lyrics_demo_feedback: None,
        };
        #[cfg(not(test))]
        let app = {
            let mut app = app;
            app.restore_preferences();
            if let Some(notice) = app.preferences_load_error.take() {
                app.status = notice;
            }
            app.init_data_safety_startup();
            app
        };
        app
    }
}

impl FreeloidApp {
    fn is_ez_mode(&self) -> bool {
        self.ui_preferences.mode.is_ez()
    }

    fn pro_settings_snapshot(&self) -> ui_settings::ProModeSettings {
        ui_settings::ProModeSettings {
            show_vibrato: self.show_vibrato,
            show_pitch: self.show_pitch,
            show_final_pitch: self.show_final_pitch,
            pitch_overwrite: self.pitch_overwrite,
            show_phonemes: self.show_phonemes,
            show_expressions: self.show_expressions,
            show_ghost_notes: self.show_ghost_notes,
            show_inspector: self.show_inspector,
            loop_playback: self.loop_playback,
            playback_follow_notes: self.playback_follow_notes,
            row_height: self.row_height,
            snap_ticks: self.snap_ticks,
            piano_tick_width: self.piano_tick_width,
            arrangement_tick_width: self.arrangement_tick_width,
            arrangement_ratio: self.arrangement_ratio,
            piano_tool: crate::piano_tool_key(self.piano_tool).to_owned(),
        }
    }

    fn ez_settings_snapshot(&self) -> ui_settings::EzModeSettings {
        ui_settings::EzModeSettings {
            row_height: self.row_height,
            snap_ticks: self.snap_ticks,
            show_phonemes: self.show_phonemes,
            beginner_hints: self.beginner_hints,
            pitch_assist: self.pitch_assist,
        }
    }

    /// Применяет Auto-Assist (если включён в EZ-режиме) ко всем партиям
    /// проекта. Возвращает число выровненных нот.
    pub(crate) fn apply_pitch_assist_if_enabled(&mut self, record_undo: bool) -> usize {
        if !(self.is_ez_mode() && self.pitch_assist) {
            return 0;
        }
        let before = record_undo.then(|| self.project.clone());
        let changed = self.project.align_pitch_curves_to_notes();
        if changed > 0 {
            if let Some(before) = before {
                self.undo_stack.push(before);
                if self.undo_stack.len() > 100 {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
                self.undo_captured_this_frame = true;
            }
            self.refresh_dirty();
        }
        changed
    }

    pub(crate) fn set_pitch_assist(&mut self, enabled: bool) {
        if self.pitch_assist == enabled {
            return;
        }
        self.pitch_assist = enabled;
        if enabled {
            let changed = self.apply_pitch_assist_if_enabled(true);
            self.status = if changed > 0 {
                crate::i18n::trf("Mode.PitchAssistApplied", &[&changed.to_string()])
            } else {
                crate::i18n::tr("Mode.PitchAssistNothing").to_owned()
            };
        } else {
            self.status = crate::i18n::tr("Mode.PitchAssistDisabled").to_owned();
        }
        self.snapshot_active_mode();
        self.save_preferences();
    }

    fn apply_pro_settings(&mut self, settings: &ui_settings::ProModeSettings) {
        self.show_vibrato = settings.show_vibrato;
        self.show_pitch = settings.show_pitch;
        self.show_final_pitch = settings.show_final_pitch;
        self.pitch_overwrite = settings.pitch_overwrite;
        self.show_phonemes = settings.show_phonemes;
        self.show_expressions = settings.show_expressions;
        self.show_ghost_notes = settings.show_ghost_notes;
        self.show_inspector = settings.show_inspector;
        self.loop_playback = settings.loop_playback;
        self.playback_follow_notes = settings.playback_follow_notes;
        self.row_height = settings.row_height;
        self.snap_ticks = settings.snap_ticks;
        self.piano_tick_width = settings.piano_tick_width;
        self.arrangement_tick_width = settings.arrangement_tick_width;
        self.arrangement_ratio = settings.arrangement_ratio;
        self.piano_tool = crate::piano_tool_from_key(&settings.piano_tool);
    }

    fn apply_ez_settings(&mut self, settings: &ui_settings::EzModeSettings) {
        self.row_height = settings.row_height;
        self.snap_ticks = settings.snap_ticks;
        self.show_phonemes = settings.show_phonemes;
        self.beginner_hints = settings.beginner_hints;
        self.pitch_assist = settings.pitch_assist;
        self.show_vibrato = false;
        self.show_pitch = false;
        self.show_final_pitch = false;
        self.show_expressions = false;
        self.show_ghost_notes = false;
        self.pitch_overwrite = false;
        self.piano_tool = PianoTool::Draw;
    }

    /// Переключение EZ/Pro: каждый режим хранит собственный снимок настроек,
    /// поэтому вход в EZ и возврат в Pro не затирают продвинутые параметры.
    fn set_ui_mode(&mut self, mode: ui_settings::UiMode) {
        if self.ui_preferences.mode == mode {
            return;
        }
        self.snapshot_active_mode();
        self.ui_preferences.mode = mode;
        match mode {
            ui_settings::UiMode::Ez => {
                let ez = self.ui_preferences.ez.clone();
                self.apply_ez_settings(&ez);
                self.apply_pitch_assist_if_enabled(true);
                self.status = crate::i18n::tr("Mode.EzEnabledStatus").into();
            }
            ui_settings::UiMode::Pro => {
                let pro = self.ui_preferences.pro.clone();
                self.apply_pro_settings(&pro);
                self.status = crate::i18n::tr("Mode.ProEnabledStatus").into();
            }
        }
        self.save_preferences();
    }

    /// Сохраняет параметры текущего режима в его собственный снимок.
    fn snapshot_active_mode(&mut self) {
        if self.ui_preferences.mode.is_ez() {
            self.ui_preferences.ez = self.ez_settings_snapshot();
        } else {
            self.ui_preferences.pro = self.pro_settings_snapshot();
        }
    }

    fn toggle_ui_mode(&mut self) {
        let target = if self.ui_preferences.mode.is_ez() {
            ui_settings::UiMode::Pro
        } else {
            ui_settings::UiMode::Ez
        };
        self.set_ui_mode(target);
    }

    /// Переключает язык интерфейса, обновляет заголовок окна и сохраняет выбор.
    fn set_language_preference(
        &mut self,
        preference: ui_settings::LanguagePreference,
        ctx: &egui::Context,
    ) {
        if self.ui_preferences.language == preference {
            return;
        }
        let old_default = crate::i18n::tr("Main.DefaultDocumentName");
        self.ui_preferences.language = preference;
        crate::i18n::set_language(preference.language());
        if self.file_path.is_none() && self.window_file_name.as_str() == old_default {
            self.window_file_name = crate::i18n::tr("Main.DefaultDocumentName").into();
        }
        self.update_window_title(ctx);
        self.status = crate::i18n::tr("Settings.LanguageChanged").into();
        self.snapshot_active_mode();
        self.save_preferences();
        ctx.request_repaint();
    }

    fn save_preferences(&mut self) {
        if let Err(error) = self.ui_preferences.save(&self.preferences_path) {
            let detail = crate::i18n::error_text(&error);
            self.status = crate::i18n::trf("Mode.SaveFailed", &[&detail]);
        }
    }

    fn restore_preferences(&mut self) {
        match ui_settings::UiPreferences::load(&self.preferences_path) {
            Ok(Some(mut preferences)) => {
                preferences.sanitize();
                self.ui_preferences = preferences;
                #[cfg(not(test))]
                crate::i18n::set_language(self.ui_preferences.language.language());
                let pro = self.ui_preferences.pro.clone();
                self.apply_pro_settings(&pro);
                if self.ui_preferences.mode.is_ez() {
                    let ez = self.ui_preferences.ez.clone();
                    self.apply_ez_settings(&ez);
                } else {
                    self.beginner_hints = self.ui_preferences.ez.beginner_hints;
                }
            }
            Ok(None) => {}
            Err(error) => {
                let detail = crate::i18n::error_text(&error);
                self.preferences_load_error = Some(crate::i18n::trf("Mode.LoadFailed", &[&detail]));
            }
        }
    }

    fn resolve_scanned_singers_for_engine(&mut self, engine_id: &str) {
        match engine::backend(engine_id) {
            Ok(engine::Backend::Utau) if self.voicebanks_scanned => {
                self.resolve_project_singers();
            }
            Ok(engine::Backend::SynthV) if self.synthv_banks_scanned => {
                self.resolve_project_synthv();
            }
            Ok(engine::Backend::V6) if self.v6_banks_scanned => {
                self.resolve_project_v6();
            }
            _ => {}
        }
    }

    fn reset_document(&mut self) {
        self.audio.stop();
        self.playing = false;
        self.playhead = 0.;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_captured_this_frame = true;
        self.undo_gesture_active = false;
        self.undo_gesture_snapshot = None;
        self.editor = Default::default();
        self.arrangement_view = Default::default();
        self.arrangement_scroll = 0.;
        self.piano_scroll = 0.;
        self.open_part(0, 0);
    }
    fn new_project(&mut self) {
        self.project = Project::default();
        self.runtime_engine_states.clear();
        self.file_path = None;
        self.window_file_name = crate::i18n::tr("Main.DefaultDocumentName").into();
        self.reset_document();
        self.apply_pitch_assist_if_enabled(false);
        self.set_clean_baseline();
        self.data_safety.remove_autosave();
        self.autosave_last = Instant::now();
        self.status = crate::i18n::tr("Main.NewProject").into();
    }

    fn window_title(&self) -> String {
        let title = crate::i18n::trf("Main.WindowTitle", &[&self.window_file_name]);
        if self.dirty {
            format!("{title} *")
        } else {
            title
        }
    }

    fn update_window_title(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.window_title()));
    }

    fn poll_single_instance_messages(&mut self, ctx: &egui::Context) {
        let messages = match self.single_instance.as_mut() {
            Some(single_instance) => single_instance.drain_messages(),
            None => return,
        };
        if messages.is_empty() {
            return;
        }
        let mut activation_token = None;
        for message in messages {
            if activation_token.is_none() {
                activation_token = message.activation_token;
            }
            if let Some(path) = message.path {
                self.open_or_import_path(&path);
            }
        }
        single_instance::set_pending_activation_token(activation_token);
        single_instance::activate_window();
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn seek(&mut self, tick: f32) {
        self.playhead = tick;
        self.arrangement_view.follow_suspended = false;
        if self.playing && self.audio.is_playing() {
            self.audio.seek(tick);
        }
    }
    fn snapshot(&mut self) {
        self.undo_stack.push(self.project.clone());
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        self.undo_captured_this_frame = true;
    }

    fn select_engine_for_track(
        &mut self,
        track_index: usize,
        engine_id: &str,
    ) -> Result<(), String> {
        let Some(track) = self.project.tracks.get(track_index) else {
            return Err(crate::i18n::tr("Main.TrackNotAvailable").into());
        };
        if track.engine_id == engine_id {
            self.resolve_scanned_singers_for_engine(engine_id);
            return Ok(());
        }
        let old_engine_id = track.engine_id.clone();
        let old_state = track.engine_state();
        let restored_state = self
            .runtime_engine_states
            .get(&track_index)
            .and_then(|states| states.get(engine_id))
            .cloned();
        let track = self
            .project
            .tracks
            .get_mut(track_index)
            .ok_or_else(|| crate::i18n::tr("Main.TrackNotAvailable").to_owned())?;
        engine::select(track, engine_id)?;
        self.runtime_engine_states
            .entry(track_index)
            .or_default()
            .insert(old_engine_id, old_state);
        if let Some(state) = restored_state {
            track.restore_engine_state(&state);
        }
        self.resolve_scanned_singers_for_engine(engine_id);
        Ok(())
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo_stack.pop() {
            self.redo_stack.push(self.project.clone());
            self.project = previous;
            self.selected_note = None;
            self.selected_notes.clear();
            self.status = crate::i18n::tr("Main.Undo").into();
            self.undo_captured_this_frame = true;
            self.refresh_dirty();
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.project.clone());
            self.project = next;
            self.selected_note = None;
            self.selected_notes.clear();
            self.status = crate::i18n::tr("Main.Redo").into();
            self.undo_captured_this_frame = true;
            self.refresh_dirty();
        }
    }

    #[cfg(test)]
    fn create_track_with_part(&mut self, part_position: Option<(i32, i32)>) {
        let engine_id = if part_position.is_some() {
            self.last_selected_engine_id.clone()
        } else {
            self.new_track_engine_id.clone()
        };
        let Some(engine) = engine::find(&engine_id) else {
            self.status = crate::i18n::trf("Main.EngineNotInstalled", &[&engine_id]);
            return;
        };
        let mut track = Track::new(
            crate::i18n::trf(
                "App.TrackDefaultName",
                &[&(self.project.tracks.len() + 1).to_string()],
            ),
            vec![VoicePart {
                name: crate::i18n::tr("App.VoicePartDefault").into(),
                position: part_position.map_or(0, |(position, _)| position),
                duration: part_position.map_or(0, |(_, duration)| duration),
                notes: Vec::new(),
                ..Default::default()
            }],
        );
        if let Err(error) = engine::select(&mut track, &engine_id) {
            self.status = crate::i18n::error_text(&error);
            return;
        }
        self.snapshot();
        self.project.tracks.push(track);
        self.open_part(self.project.tracks.len() - 1, 0);
        self.status = crate::i18n::trf("Main.TrackCreated", &[engine.name]);
    }

    fn start_new_track_flow(&mut self) {
        self.singer_target_track = None;
        self.creating_track_from_singer_picker = true;
        self.new_track_engine_id = self.last_selected_engine_id.clone();
        self.assign_singer_to_all_tracks = false;
        self.override_singer_engine = false;
        self.engine_picker_notice = None;
        self.refresh_voicebanks();
        self.show_singer_picker = true;
    }

    fn create_track_with_voice(&mut self, voice: &freeloid_engine_api::VoiceChoice) {
        let Some(engine) = engine::find(&voice.engine_id) else {
            self.status = crate::i18n::trf("Main.EngineNotInstalled", &[&voice.engine_id]);
            return;
        };
        let mut track = Track::new(
            crate::i18n::trf(
                "App.TrackDefaultName",
                &[&(self.project.tracks.len() + 1).to_string()],
            ),
            vec![VoicePart {
                name: crate::i18n::tr("App.VoicePartDefault").into(),
                ..Default::default()
            }],
        );
        if let Err(error) = engine::select(&mut track, &voice.engine_id) {
            self.status = crate::i18n::error_text(&error);
            return;
        }
        if let Err(error) = engine::assign_voice(
            &mut track,
            engine::VoiceAssignment {
                path: &voice.voice_path.to_string_lossy(),
                name: &voice.name,
                default_phonemizer: voice.default_phonemizer.as_deref(),
            },
        ) {
            self.status = crate::i18n::error_text(&error);
            return;
        }
        self.snapshot();
        self.project.tracks.push(track);
        self.open_part(self.project.tracks.len() - 1, 0);
        self.creating_track_from_singer_picker = false;
        self.show_singer_picker = false;
        self.status = crate::i18n::trf("Main.TrackCreated", &[engine.name]);
    }

    fn apply_voice_choice(&mut self, voice: &freeloid_engine_api::VoiceChoice) {
        let Some(engine) = engine::find(&voice.engine_id) else {
            self.status = crate::i18n::trf("Main.EngineNotInstalled", &[&voice.engine_id]);
            return;
        };
        let selected_track = self.singer_target_track.unwrap_or(self.selected_track);
        let Some(track) = self.project.tracks.get(selected_track) else {
            self.status = crate::i18n::tr("Main.TrackNotAvailable").into();
            return;
        };
        if !track.audio_parts.is_empty() {
            self.status = crate::i18n::tr("Main.AudioTrackNoVoice").into();
            return;
        }
        let targets = if self.assign_singer_to_all_tracks {
            self.project
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(index, track)| {
                    (track.audio_parts.is_empty()
                        && (self.override_singer_engine
                            || engine::backend(&track.engine_id) == Ok(engine.backend)
                            || engine::may_replace_unassigned_track(&voice.engine_id, track)))
                    .then_some(index)
                })
                .collect::<Vec<_>>()
        } else {
            vec![selected_track]
        };
        let target_count = targets.len();
        self.assign_voice_to_tracks(
            targets,
            &voice.engine_id,
            &voice.voice_path.to_string_lossy(),
            &voice.name,
            voice.default_phonemizer.as_deref(),
        );
        self.status = if self.assign_singer_to_all_tracks {
            crate::i18n::trf(
                "Main.AssignedAll",
                &[&voice.name, &target_count.to_string()],
            )
        } else {
            crate::i18n::trf("Main.AssignedSelected", &[&voice.name])
        };
    }

    fn assign_voice_to_tracks(
        &mut self,
        track_indices: impl IntoIterator<Item = usize>,
        engine_id: &str,
        path: &str,
        name: &str,
        default_phonemizer: Option<&str>,
    ) {
        let track_indices = track_indices.into_iter().collect::<Vec<_>>();
        if track_indices.is_empty() {
            return;
        }
        self.snapshot();
        for index in track_indices {
            if self
                .project
                .tracks
                .get(index)
                .is_none_or(|track| !track.audio_parts.is_empty())
            {
                continue;
            }
            if self
                .project
                .tracks
                .get(index)
                .is_some_and(|track| track.engine_id != engine_id)
                && let Err(error) = self.select_engine_for_track(index, engine_id)
            {
                self.status = crate::i18n::error_text(&error);
                continue;
            }
            let Some(track) = self.project.tracks.get_mut(index) else {
                continue;
            };
            if let Err(error) = engine::assign_voice(
                track,
                engine::VoiceAssignment {
                    path,
                    name,
                    default_phonemizer,
                },
            ) {
                self.status = crate::i18n::error_text(&error);
            }
        }
    }

    fn add_note(&mut self) {
        self.snapshot();
        if let Some(part) = self
            .project
            .tracks
            .get_mut(self.selected_track)
            .and_then(|track| track.voice_parts.get_mut(self.selected_part))
        {
            let position = part.notes.iter().map(Note::end).max().unwrap_or_default();
            let note = Note::new(position, 480, 60, default_lyric());
            let id = note.id;
            part.notes.push(note);
            part.notes.sort_by_key(|note| note.position);
            self.select_notes(vec![id]);
        }
    }

    fn delete_selected_note(&mut self) {
        if self.selected_note.is_none() && self.selected_notes.is_empty() {
            return;
        }
        self.snapshot();
        if let Some(track) = self.project.tracks.get_mut(self.selected_track) {
            for part in &mut track.voice_parts {
                part.notes.retain(|note| {
                    !self.selected_notes.contains(&note.id) && Some(note.id) != self.selected_note
                });
            }
        }
        self.selected_note = None;
        self.selected_notes.clear();
    }

    fn toggle_playback(&mut self) {
        if self.playing {
            self.playhead = self.audio.position();
            self.audio.stop();
            self.playing = false;
            self.pending_synthv_playback = false;
            self.status = crate::i18n::tr("Main.PlaybackStopped").into();
        } else if self.synthv_render.is_some() {
            if self
                .synthv_render_cancel
                .as_ref()
                .is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Relaxed))
            {
                self.status = crate::i18n::tr("Main.StoppingOutdatedVoiceRender").into();
                return;
            }
            self.start_audio_playback();
            self.pending_synthv_playback = self.playing;
        } else if self.project.tracks.iter().any(|track| {
            matches!(
                engine::backend(&track.engine_id),
                Ok(engine::Backend::SynthV | engine::Backend::V6)
            ) && track.voicebank_path.is_some()
        }) {
            let project = self.project.clone();
            let signature = audio::project_render_signature(&project);
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_cancel = Arc::clone(&cancel);
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let (updates_sender, updates_receiver) = mpsc::channel();
                let render_project = project.clone();
                let render_cancel = Arc::clone(&worker_cancel);
                let render_thread = std::thread::spawn(move || {
                    audio::render_native_phrases(&render_project, &render_cancel, updates_sender)
                });
                for update in updates_receiver {
                    if sender.send(SynthVRenderMessage::Update(update)).is_err() {
                        break;
                    }
                }
                let result = render_thread
                    .join()
                    .map_err(|_| crate::i18n::tr("Main.VoiceRenderWorkerPanicked").to_owned())
                    .and_then(|result| result);
                let _ = sender.send(SynthVRenderMessage::Finished(result, signature));
            });
            self.synthv_render = Some(receiver);
            self.synthv_render_cancel = Some(cancel);
            self.start_audio_playback();
            if !self.playing {
                if let Some(cancel) = &self.synthv_render_cancel {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.synthv_render = None;
                self.synthv_render_cancel = None;
                return;
            }
            self.pending_synthv_playback = true;
            self.status = crate::i18n::tr("Main.RenderingVoicePhrases").into();
        } else {
            self.start_audio_playback();
        }
    }

    fn start_audio_playback(&mut self) {
        if self.playhead >= self.project.end() as f32 {
            self.playhead = 0.;
        }
        self.arrangement_view.follow_suspended = false;
        match self.audio.play(&self.project, self.playhead) {
            Ok(report) => {
                self.playing = true;
                self.status = if report.unresolved_aliases == 0 {
                    crate::i18n::trf("Main.PlayingSamples", &[&report.bank_samples.to_string()])
                } else {
                    let detail = if report.failed_samples > 0 {
                        let first_error = report
                            .sample_errors
                            .first()
                            .map(String::as_str)
                            .unwrap_or(crate::i18n::tr("Main.CheckWavFiles"));
                        let first_error = crate::i18n::error_text(first_error);
                        crate::i18n::trf(
                            "Main.SampleReadErrors",
                            &[&report.failed_samples.to_string(), &first_error],
                        )
                    } else {
                        crate::i18n::trf(
                            "Main.UnmatchedLyric",
                            &[&report.unresolved_lyrics.join(", ")],
                        )
                    };
                    crate::i18n::trf(
                        "Main.PlayingDetail",
                        &[
                            &report.bank_samples.to_string(),
                            &detail,
                            &report.unresolved_aliases.to_string(),
                        ],
                    )
                };
            }
            Err(error) => {
                self.playing = false;
                self.status = crate::i18n::error_text(&error);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn show_startup_error(message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            box_type: u32,
        ) -> i32;
    }

    let text: Vec<u16> = OsStr::new(message)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let caption: Vec<u16> = OsStr::new("Freeloid+")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            0x10 | 0x10000,
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn show_startup_error(_message: &str) {}

#[cfg(target_os = "windows")]
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        show_startup_error(&crate::i18n::trf("Main.Crash", &[&info.to_string()]));
    }));
}

#[cfg(not(target_os = "windows"))]
fn install_panic_hook() {}

fn main() -> eframe::Result<()> {
    platform::configure_startup();
    let startup_language = ui_settings::UiPreferences::load(&ui_settings::preferences_path())
        .ok()
        .flatten()
        .unwrap_or_default()
        .language
        .language();
    crate::i18n::set_language(startup_language);
    platform::trace_startup("main-entry");
    install_panic_hook();
    let headless_render = matches!(
        std::env::args().nth(1).as_deref(),
        Some("--render") | Some("--render-ustx")
    );
    if headless_render {
        if let Err(error) = render_project_cli() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let startup_path = std::env::args_os().nth(1).map(PathBuf::from);
    platform::trace_startup("cli-scan-done");
    let activation_token = single_instance::launch_activation_token();
    let single_instance = match single_instance::try_create_single_instance() {
        Some(single_instance) => Some(single_instance),
        None => {
            if single_instance::send_to_existing_instance(
                startup_path.as_deref(),
                activation_token.as_deref(),
            ) {
                return Ok(());
            }
            None
        }
    };
    let decoded_logo =
        image::load_from_memory(include_bytes!("../assets/freeloid-logo-cropped.png"))
            .expect("cropped logo image should decode")
            .into_rgba8();
    let app_icon = egui::IconData {
        width: decoded_logo.width(),
        height: decoded_logo.height(),
        rgba: decoded_logo.into_raw(),
    };
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_app_id("Freeloid+")
            .with_title(crate::i18n::trf(
                "Main.WindowTitle",
                &[crate::i18n::tr("Main.DefaultDocumentName")],
            ))
            .with_icon(app_icon)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Freeloid+",
        options,
        Box::new(move |cc| {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "freeloid-inter".into(),
                Arc::new(egui::FontData::from_static(include_bytes!(
                    "../assets/fonts/InterVariable.ttf"
                ))),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "freeloid-inter".into());
            cc.egui_ctx.set_fonts(fonts);
            cc.egui_ctx
                .replace_widget_theme::<egui::widget_style::CheckboxStyle>(AccentCheckboxTheme);
            cc.egui_ctx.all_styles_mut(|style| {
                style.interaction.selectable_labels = false;
            });
            platform::trace_startup("fonts-ready");
            let mut app = FreeloidApp::default();
            app.updates.start(false);
            app.single_instance = single_instance;
            let had_startup_path = startup_path.is_some();
            app.handle_startup_path(startup_path);
            if !had_startup_path
                && app.startup_prompt.is_none()
                && app.pitch_assist
                && app.is_ez_mode()
            {
                app.apply_pitch_assist_if_enabled(false);
                app.set_clean_baseline();
            }
            platform::trace_startup("app-constructed");
            Ok(Box::new(app))
        }),
    );
    platform::trace_startup("run-native-returned");
    if let Err(error) = &result {
        let detail = crate::i18n::error_text(&error.to_string());
        eprintln!("{}", crate::i18n::trf("Main.StartupFailedLog", &[&detail]));
        show_startup_error(&crate::i18n::trf("Main.StartupFailed", &[&detail]));
    }
    result
}

fn render_project_cli() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let Some(mode) = args.next() else {
        return Ok(());
    };
    if mode != "--render" && mode != "--render-ustx" {
        return Ok(());
    }
    let usage = crate::i18n::tr("Main.Usage");
    let project_path = args.next().map(PathBuf::from).ok_or(usage)?;
    let voicebank_path = args.next().map(PathBuf::from).ok_or(usage)?;
    let output_path = args.next().map(PathBuf::from).ok_or(usage)?;
    let track_number = args
        .next()
        .map(|value| {
            value
                .to_str()
                .ok_or_else(|| format!("{usage}"))?
                .parse::<usize>()
                .map_err(|_| {
                    crate::i18n::trf("Main.InvalidTrackNumber", &[&value.to_string_lossy()])
                })
        })
        .transpose()?;
    if args.next().is_some() {
        return Err(usage.into());
    }
    let mut project = match file_formats::load_file(&project_path)? {
        LoadedFile::Project(project) => project,
        LoadedFile::Audio { .. } => return Err(crate::i18n::tr("Main.InputMustBeProject").into()),
    };
    if project.tracks.is_empty() {
        return Err(crate::i18n::tr("Main.ProjectHasNoTracks").into());
    }
    if let Some(track_number) = track_number {
        if track_number == 0 || track_number > project.tracks.len() {
            return Err(crate::i18n::trf(
                "Main.TrackNumberRange",
                &[&project.tracks.len().to_string()],
            ));
        }
        let selected = project.tracks.remove(track_number - 1);
        project.tracks = vec![selected];
    }
    let voicebank = freeloid_engine_utau::load_installed_voicebank(&voicebank_path)
        .map_err(|error| crate::i18n::error_text(&error.to_string()))?;
    let default_phonemizer = voicebank.info.default_phonemizer.clone();
    let generic_phonemizer = freeloid_engine_utau::phonemizer::Phonemizer::Default.id();
    for track in &mut project.tracks {
        track.engine_id = model::UTAU_ENGINE_ID.into();
        track.voicebank_path = Some(voicebank_path.to_string_lossy().into_owned());
        if track.phonemizer == generic_phonemizer
            && let Some(phonemizer) = default_phonemizer.as_deref()
        {
            track.phonemizer = phonemizer.into();
        }
        track.mute = false;
        track.solo = false;
    }
    audio::export_wav_with_progress(&project, &output_path, |_| {})
}
