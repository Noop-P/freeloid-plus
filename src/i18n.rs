//! Единый словарь интерфейса Freeloid+: русский и английский языки.
//!
//! Все пользовательские строки UI берутся из сгенерированных таблиц `i18n_ru.rs`
//! и `i18n_en.rs` через ключи. Компоненты не содержат готовых подписей: они
//! вызывают `tr("Ключ")` или `trf("Ключ", &[...])`. Плейсхолдеры `{}` в шаблоне
//! заменяются аргументами по порядку. Активный язык хранится в атомарной
//! переменной и выбирается при старте по языку системы; пользователь может
//! переопределить его в настройках. `error_text` переводит частые технические
//! ошибки движков/файлов на активный язык, сохраняя нераспознанный
//! диагностический текст как деталь.

use std::sync::atomic::{AtomicU8, Ordering};

include!("i18n_ru.rs");
include!("i18n_en.rs");

/// Язык интерфейса приложения.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Russian,
    English,
}

impl Language {
    const fn as_u8(self) -> u8 {
        match self {
            Self::Russian => 0,
            Self::English => 1,
        }
    }

    const fn from_u8(value: u8) -> Self {
        if value == 1 {
            Self::English
        } else {
            Self::Russian
        }
    }
}

static ACTIVE_LANGUAGE: AtomicU8 = AtomicU8::new(Language::Russian.as_u8());

/// Устанавливает активный язык интерфейса.
pub fn set_language(language: Language) {
    ACTIVE_LANGUAGE.store(language.as_u8(), Ordering::Relaxed);
}

/// Возвращает текущий активный язык интерфейса.
pub fn language() -> Language {
    Language::from_u8(ACTIVE_LANGUAGE.load(Ordering::Relaxed))
}

/// Определяет язык по тегу локали: русский только для `ru*`, всё остальное —
/// английский (например, `en-US`, `de-DE`, `uk-UA`).
pub fn language_from_locale(locale: &str) -> Language {
    let tag = locale.trim().to_ascii_lowercase().replace('_', "-");
    let base = tag.split(['-', '.', '@']).next().unwrap_or("");
    if base == "ru" {
        Language::Russian
    } else {
        Language::English
    }
}

/// Возвращает перевод ключа для указанного языка.
pub fn translation_in(language: Language, key: &str) -> Option<&'static str> {
    match language {
        Language::Russian => translation_ru(key),
        Language::English => translation_en(key),
    }
}

/// Возвращает текст на активном языке по ключу. Неизвестный ключ возвращает сам
/// ключ, что позволяет тесту полноты словаря обнаружить пропуск.
pub fn tr(key: &str) -> &'static str {
    translation_in(language(), key).unwrap_or_else(|| {
        // Утечка ограничена числом неизвестных ключей (только ошибка разработчика).
        Box::leak(format!("[{}]", key).into_boxed_str())
    })
}

/// Подставляет аргументы в шаблон словаря вместо `{}`.
pub fn trf(key: &str, args: &[&str]) -> String {
    format_template(tr(key), args)
}

fn format_template(template: &str, args: &[&str]) -> String {
    let mut result =
        String::with_capacity(template.len() + args.iter().map(|a| a.len()).sum::<usize>());
    let mut rest = template;
    let mut index = 0;
    while let Some(position) = rest.find("{}") {
        result.push_str(&rest[..position]);
        if let Some(argument) = args.get(index) {
            result.push_str(argument);
        } else {
            result.push_str("{}");
        }
        index += 1;
        rest = &rest[position + 2..];
    }
    result.push_str(rest);
    result
}

/// Переводит сообщения об ошибках, которые приходят из audio/file_formats/engine.
/// Шаблон содержит `{}`-плейсхолдеры; точные сообщения без плейсхолдеров
/// сравниваются целиком. Нераспознанный текст остаётся как техническая деталь
/// (его обрамляет русская формулировка в месте показа).
pub fn error_text(error: &str) -> String {
    let trimmed = error.trim();
    for (template, key) in ERROR_TEMPLATES {
        let Some(captures) = match_template(template, trimmed) else {
            continue;
        };
        if captures.is_empty() {
            return tr(key).to_owned();
        }
        let args: Vec<&str> = captures.iter().map(String::as_str).collect();
        return trf(key, &args);
    }
    trimmed.to_owned()
}

/// Сопоставляет английский шаблон с `{}`-плейсхолдерами и возвращает
/// захваченные фрагменты. Шаблон без плейсхолдеров требует точного совпадения.
fn match_template(template: &str, text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = template.split("{}").collect();
    if parts.len() == 1 {
        return (template == text).then(Vec::new);
    }
    let mut rest = text.strip_prefix(parts[0])?;
    let mut captures = Vec::with_capacity(parts.len() - 1);
    let last = parts[parts.len() - 1];
    for part in &parts[1..parts.len() - 1] {
        let position = rest.find(part)?;
        captures.push(rest[..position].to_owned());
        rest = &rest[position + part.len()..];
    }
    if last.is_empty() {
        captures.push(rest.to_owned());
    } else {
        captures.push(rest.strip_suffix(last)?.to_owned());
    }
    Some(captures)
}

/// Этапы фоновых импортов приходят из движков по-английски; показываем их по-русски.
pub fn translate_stage(stage: &str) -> String {
    let trimmed = stage.trim();
    for (source, key) in STAGE_MAP {
        if trimmed == *source {
            return tr(key).to_owned();
        }
    }
    trimmed.to_owned()
}

const STAGE_MAP: &[(&str, &str)] = &[
    (
        "Indexing samples and voicebank metadata",
        "Stage.IndexingSamples",
    ),
    ("Indexing voicebanks", "Stage.IndexingVoicebanks"),
    ("Voicebank already installed", "Stage.AlreadyInstalled"),
    ("Voicebank installed", "Stage.VoicebankInstalled"),
    ("Indexing SynthV voices", "Stage.IndexingSynthV"),
    ("Installing SynthV voice", "Stage.InstallingSynthV"),
    ("Indexing VOCALOID6 voices", "Stage.IndexingV6"),
    ("Installing VOCALOID6 voicebank", "Stage.InstallingV6"),
];

/// Английский шаблон (с `{}` для подстановки) → ключ словаря.
const ERROR_TEMPLATES: &[(&str, &str)] = &[
    (
        "Voice engine is not installed: {}",
        "Err.EngineNotInstalled",
    ),
    ("No audio output device is available", "Err.NoAudioDevice"),
    ("No audio after this position", "Err.NoAudioAfterPosition"),
    (
        "Unsupported audio sample format: {}",
        "Err.UnsupportedSampleFormat",
    ),
    ("WAV export is limited to ten minutes", "Err.WavLimit"),
    (
        "There are no audible notes in the arrangement",
        "Err.NoAudibleNotes",
    ),
    ("Unsupported file type .{}: {}", "Err.UnsupportedFileType"),
    ("Invalid audio file: {}", "Err.InvalidAudio"),
    ("Could not open audio: {}", "Err.CouldNotOpenAudio"),
    ("Could not probe audio: {}", "Err.CouldNotProbeAudio"),
    (
        "Could not create audio decoder: {}",
        "Err.CouldNotCreateDecoder",
    ),
    (
        "Could not decode audio packet: {}",
        "Err.CouldNotDecodeAudio",
    ),
    (
        "Could not read audio packet: {}",
        "Err.CouldNotReadAudioPacket",
    ),
    ("Could not read audio: {}", "Err.CouldNotReadAudio"),
    ("Audio file contains no samples", "Err.AudioNoSamples"),
    ("Audio file contains no audio track", "Err.AudioNoTrack"),
    ("Audio track has no codec parameters", "Err.AudioNoCodec"),
    ("Audio track has no sample rate", "Err.AudioNoSampleRate"),
    ("Audio track has no channel layout", "Err.AudioNoChannels"),
    ("Update check failed", "Err.UpdateCheckFailed"),
    ("Could not open download page: {}", "Err.OpenDownloadPage"),
    ("No container registered for .{}", "Err.NoContainer"),
    ("Unterminated XML comment", "Err.XmlUnterminatedComment"),
    ("Unterminated XML CDATA section", "Err.XmlUnterminatedCdata"),
    ("Unterminated XML tag", "Err.XmlUnterminatedTag"),
    ("Unexpected XML closing tag", "Err.XmlUnexpectedClosingTag"),
    (
        "Mismatched XML closing tag: {}",
        "Err.XmlMismatchedClosingTag",
    ),
    ("Empty XML element name", "Err.XmlEmptyElementName"),
    ("Unclosed XML element", "Err.XmlUnclosedElement"),
    (
        "Project contains no notes to export as {}",
        "Err.NoNotesToExport",
    ),
    (
        "MusicXML notes overlap in track '{}'",
        "Err.MusicXmlOverlap",
    ),
    ("CCS could not resolve meter at bar {}", "Err.CcsMeter"),
    ("PPSF archive has no ppsf.json: {}", "Err.PpsfMissing"),
    ("UFData file contains no notes", "Err.UfdataNoNotes"),
    ("VPR file contains no notes", "Err.VprNoNotes"),
    ("S5P file contains no notes", "Err.S5pNoNotes"),
    ("Corrupt VoiSona ValueTree", "Err.VoisonaValueTree"),
    ("Corrupt VoiSona integer", "Err.VoisonaInteger"),
    ("Corrupt VoiSona property", "Err.VoisonaProperty"),
    ("Corrupt VoiSona int", "Err.VoisonaInt"),
    ("Corrupt VoiSona double", "Err.VoisonaDouble"),
    ("Corrupt VoiSona int64", "Err.VoisonaInt64"),
    ("Corrupt VoiSona property count", "Err.VoisonaPropertyCount"),
    ("Corrupt VoiSona child count", "Err.VoisonaChildCount"),
    ("Not a VoiSona .tssln project", "Err.NotVoisonaProject"),
    (
        "Invalid VoiSona plugin data",
        "Err.InvalidVoisonaPluginData",
    ),
    ("Project not found in .vspx file", "Err.VspxProjectNotFound"),
    ("No voicebank selected", "Err.NoVoicebankSelected"),
    (
        "{} does not support keyboard preview",
        "Err.KeyboardPreviewUnsupported",
    ),
    ("{} does not expose voice settings", "Err.NoVoiceSettings"),
    ("SynthV note {}: {}", "Err.SynthVNote"),
    ("Worldline phrase: {}", "Err.WorldlinePhrase"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_russian_key_is_translated_and_has_russian_text() {
        let keys = ALL_KEYS;
        assert!(!keys.is_empty());
        for key in keys {
            let value = translation_ru(key).unwrap_or_else(|| panic!("нет перевода для ключа {key}"));
            if matches!(*key, "App.MidiLabel" | "Settings.LanguageEnglish") {
                assert!(!value.is_empty());
                continue;
            }
            assert!(
                value
                    .chars()
                    .any(|c| ('А'..='я').contains(&c) || c == 'Ё' || c == 'ё'),
                "ключ {key} не содержит русского текста: {value}"
            );
            assert!(!value.contains("[key"), "ключ {key} не найден");
        }
    }

    #[test]
    fn every_english_key_is_translated() {
        for key in ALL_KEYS {
            let value = translation_en(key).unwrap_or_else(|| panic!("missing English key {key}"));
            assert!(!value.is_empty(), "empty English text for {key}");
            assert!(!value.contains("[key"), "English key {key} not found");
        }
        assert_eq!(
            translation_in(Language::English, "Main.WindowTitle"),
            Some("Freeloid+ — {}")
        );
    }

    #[test]
    fn system_locale_detection_maps_russian_and_everything_else() {
        for russian in ["ru", "ru-RU", "ru_RU.UTF-8", "RU", "ru-BY", "ru@petr1708"] {
            assert_eq!(language_from_locale(russian), Language::Russian, "{russian}");
        }
        for other in ["", "en-US", "en_GB.UTF-8", "de-DE", "uk-UA", "be-BY", "rux"] {
            assert_eq!(language_from_locale(other), Language::English, "{other}");
        }
    }

    #[test]
    fn template_substitution_preserves_order_and_missing_arguments() {
        assert_eq!(
            format_template("Не удалось загрузить {}: {}", &["файл.loid", "нет доступа"]),
            "Не удалось загрузить файл.loid: нет доступа"
        );
        assert_eq!(format_template("Значение {}", &[]), "Значение {}");
    }

    #[test]
    fn common_engine_errors_are_translated() {
        assert_eq!(
            error_text("Voice engine is not installed: missing-engine"),
            "Голосовой движок не установлен: missing-engine"
        );
        assert_eq!(
            error_text("No audio output device is available"),
            "Нет доступного устройства вывода звука"
        );
        assert_eq!(
            error_text("Project contains no notes to export as VSQX"),
            "В проекте нет нот для экспорта в формат VSQX"
        );
        assert_eq!(
            error_text("MusicXML notes overlap in track 'Lead'"),
            "Ноты MusicXML перекрываются в дорожке «Lead»"
        );
        assert_eq!(
            error_text("Twilight does not support keyboard preview"),
            "Twilight не поддерживает предпросмотр с клавиатуры"
        );
        assert_eq!(
            error_text("SynthV note 7: bad timing"),
            "Ошибка параметров ноты SynthV 7: bad timing"
        );
        assert_eq!(
            error_text("Unsupported file type .xyz: broken header"),
            "Неподдерживаемый тип файла .xyz: broken header"
        );
        assert_eq!(
            error_text("Audio file contains no audio track"),
            "В аудиофайле нет звуковой дорожки"
        );
        assert_eq!(error_text("Something unknown"), "Something unknown");
        assert!(match_template("a {} b {}", "a 1 b 2").is_some());
        assert!(match_template("a {} b", "a 1").is_none());
    }
}
