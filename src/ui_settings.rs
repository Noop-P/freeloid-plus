//! Пользовательские настройки интерфейса: режимы EZ/Pro и их независимые снимки.
//!
//! Настройки хранятся в `ui-settings.json` в каталоге данных Freeloid и не
//! записываются в файл проекта `.loid`, поэтому переключение режима не меняет
//! данные проекта и не затирает параметры Pro-режима.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiMode {
    Ez,
    #[default]
    Pro,
}

impl UiMode {
    pub fn is_ez(self) -> bool {
        self == Self::Ez
    }
}

/// Продвинутые параметры представления Pro-режима.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProModeSettings {
    pub show_vibrato: bool,
    pub show_pitch: bool,
    pub show_final_pitch: bool,
    pub pitch_overwrite: bool,
    pub show_phonemes: bool,
    pub show_expressions: bool,
    pub show_ghost_notes: bool,
    pub show_inspector: bool,
    pub loop_playback: bool,
    pub playback_follow_notes: bool,
    pub row_height: f32,
    pub snap_ticks: i32,
    pub piano_tick_width: f32,
    pub arrangement_tick_width: f32,
    pub arrangement_ratio: f32,
    pub piano_tool: String,
}

impl Default for ProModeSettings {
    fn default() -> Self {
        Self {
            show_vibrato: true,
            show_pitch: true,
            show_final_pitch: false,
            pitch_overwrite: false,
            show_phonemes: true,
            show_expressions: true,
            show_ghost_notes: false,
            show_inspector: false,
            loop_playback: false,
            playback_follow_notes: true,
            row_height: 24.0,
            snap_ticks: 120,
            piano_tick_width: 128.0 / 480.0,
            arrangement_tick_width: 24.0 / 480.0,
            arrangement_ratio: 0.28,
            piano_tool: "draw".into(),
        }
    }
}

/// Упрощённые параметры EZ-режима. Хранятся отдельно от Pro-снимка.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EzModeSettings {
    pub row_height: f32,
    pub snap_ticks: i32,
    pub show_phonemes: bool,
    pub beginner_hints: bool,
    /// Auto-Assist: автоматически совмещать жёлтые питч-кривые с нотами.
    pub pitch_assist: bool,
}

impl Default for EzModeSettings {
    fn default() -> Self {
        Self {
            row_height: 30.0,
            snap_ticks: 120,
            show_phonemes: true,
            beginner_hints: true,
            pitch_assist: false,
        }
    }
}

/// Выбор языка интерфейса. `Auto` определяется по языку системы при запуске:
/// русский — для русской локали, английский — для всех остальных.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePreference {
    #[default]
    Auto,
    Russian,
    English,
}

impl LanguagePreference {
    pub fn resolve(self, system_locale: Option<&str>) -> crate::i18n::Language {
        match self {
            Self::Auto => crate::i18n::language_from_locale(system_locale.unwrap_or_default()),
            Self::Russian => crate::i18n::Language::Russian,
            Self::English => crate::i18n::Language::English,
        }
    }

    pub fn language(self) -> crate::i18n::Language {
        self.resolve(crate::platform::system_locale().as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPreferences {
    pub mode: UiMode,
    pub language: LanguagePreference,
    pub ez: EzModeSettings,
    pub pro: ProModeSettings,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            mode: UiMode::Pro,
            language: LanguagePreference::Auto,
            ez: EzModeSettings::default(),
            pro: ProModeSettings::default(),
        }
    }
}

impl UiPreferences {
    /// Загружает настройки. Отсутствие файла — штатное состояние (значения по
    /// умолчанию), ошибка чтения/разбора возвращается вызывающему коду.
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        crate::data_safety::atomic_write(path, text.as_bytes())
    }

    pub fn sanitize(&mut self) {
        self.pro.row_height = clamp_finite(self.pro.row_height, 8., 128., 24.);
        self.pro.snap_ticks = if self.pro.snap_ticks <= 1 {
            120
        } else {
            self.pro.snap_ticks
        };
        self.pro.piano_tick_width = clamp_finite(
            self.pro.piano_tick_width,
            4. / 480.,
            640. / 480.,
            128. / 480.,
        );
        self.pro.arrangement_tick_width = clamp_finite(
            self.pro.arrangement_tick_width,
            4. / 480.,
            256. / 480.,
            24. / 480.,
        );
        self.pro.arrangement_ratio = clamp_finite(self.pro.arrangement_ratio, 0.1, 0.8, 0.28);
        self.ez.row_height = clamp_finite(self.ez.row_height, 8., 128., 30.);
        self.ez.snap_ticks = if self.ez.snap_ticks <= 1 {
            120
        } else {
            self.ez.snap_ticks
        };
    }
}

fn clamp_finite(value: f32, minimum: f32, maximum: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

pub fn preferences_path() -> PathBuf {
    crate::app_assets::freeloid_data_dir().join("ui-settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip_keeps_ez_and_pro_independent() {
        let mut preferences = UiPreferences::default();
        preferences.mode = UiMode::Ez;
        preferences.language = LanguagePreference::English;
        preferences.ez.beginner_hints = false;
        preferences.ez.row_height = 34.;
        preferences.ez.pitch_assist = true;
        preferences.pro.show_pitch = true;
        preferences.pro.show_expressions = true;
        preferences.pro.piano_tool = "pitch_line".into();
        let text = serde_json::to_string(&preferences).unwrap();
        let decoded: UiPreferences = serde_json::from_str(&text).unwrap();
        assert_eq!(decoded.mode, UiMode::Ez);
        assert_eq!(decoded.language, LanguagePreference::English);
        assert!(!decoded.ez.beginner_hints);
        assert_eq!(decoded.ez.row_height, 34.);
        assert!(decoded.ez.pitch_assist);
        assert!(decoded.pro.show_pitch);
        assert_eq!(decoded.pro.piano_tool, "pitch_line");
        assert!(decoded.pro.show_expressions);
    }

    #[test]
    fn language_preference_resolves_auto_and_explicit_choices() {
        use crate::i18n::Language;
        assert_eq!(
            LanguagePreference::Auto.resolve(Some("ru-RU")),
            Language::Russian
        );
        assert_eq!(
            LanguagePreference::Auto.resolve(Some("en-US")),
            Language::English
        );
        assert_eq!(LanguagePreference::Auto.resolve(Some("uk-UA")), Language::English);
        assert_eq!(LanguagePreference::Auto.resolve(None), Language::English);
        assert_eq!(LanguagePreference::Russian.resolve(Some("en-US")), Language::Russian);
        assert_eq!(LanguagePreference::English.resolve(Some("ru-RU")), Language::English);
        let older_json = r#"{"mode":"pro"}"#;
        let decoded: UiPreferences = serde_json::from_str(older_json).unwrap();
        assert_eq!(decoded.language, LanguagePreference::Auto);
    }

    #[test]
    fn missing_file_is_not_an_error_and_broken_file_is_reported() {
        let root =
            std::env::temp_dir().join(format!("freeloid-ui-settings-{}", uuid::Uuid::new_v4()));
        let path = root.join("ui-settings.json");
        assert_eq!(UiPreferences::load(&path).unwrap(), None);
        preferences_for_test_write(&path, "{broken");
        assert!(UiPreferences::load(&path).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    fn preferences_for_test_write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn sanitize_repairs_invalid_geometry() {
        let mut preferences = UiPreferences::default();
        preferences.pro.row_height = f32::NAN;
        preferences.pro.arrangement_ratio = 3.;
        preferences.ez.row_height = -10.;
        preferences.sanitize();
        assert_eq!(preferences.pro.row_height, 24.);
        assert_eq!(preferences.pro.arrangement_ratio, 0.8);
        assert_eq!(preferences.ez.row_height, 8.);
    }
}
