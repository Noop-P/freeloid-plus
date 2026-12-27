//! Защита от потери данных: атомарная запись, автосохранение, lock-файл
//! сессии и восстановление после аварийного завершения.
//!
//! Все пути инъектируются через [`DataSafety::new`], поэтому модуль не зависит
//! от реального каталога `%LOCALAPPDATA%` / `~/.local/share` и легко тестируется
//! во временных каталогах.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const AUTOSAVE_INTERVAL_SECS: u64 = 20;

const RECOVERY_DIR: &str = "recovery";
const LOCK_FILE: &str = "session.lock";
const AUTOSAVE_FILE: &str = "autosave.loid";
const META_FILE: &str = "last_session.json";

/// Действие, которое нужно выполнить после ответа в диалоге несохранённых
/// изменений («Сохранить / Не сохранять / Отмена»).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PendingAction {
    CloseWindow,
    NewProject,
    OpenDialog,
    OpenPath(PathBuf),
    ApplyPendingImportNew,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DirtyPrompt {
    pub action: PendingAction,
}

/// Предложение на штатном старте: восстановить аварийное автосохранение или
/// быстро вернуться к последнему проекту.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StartupPrompt {
    Recovery {
        project_name: String,
        original_path: Option<String>,
        saved_at: u64,
    },
    Continue {
        project_name: String,
        path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LastSessionMeta {
    pub version: u32,
    pub project_name: String,
    pub original_path: Option<String>,
    pub saved_at: u64,
    pub clean_exit: bool,
}

impl Default for LastSessionMeta {
    fn default() -> Self {
        Self {
            version: 1,
            project_name: String::new(),
            original_path: None,
            saved_at: unix_secs(),
            clean_exit: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SessionLock {
    pid: u32,
    started_at: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct DataSafety {
    root: PathBuf,
}

pub(crate) fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Строго атомарная запись: `.tmp` рядом с файлом, сброс на диск, затем
/// `rename`/replace. При ошибке временный файл удаляется.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = temp_path(path);
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    Ok(())
}

impl DataSafety {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn recovery_dir(&self) -> PathBuf {
        self.root.join(RECOVERY_DIR)
    }

    pub(crate) fn lock_path(&self) -> PathBuf {
        self.recovery_dir().join(LOCK_FILE)
    }

    pub(crate) fn autosave_path(&self) -> PathBuf {
        self.recovery_dir().join(AUTOSAVE_FILE)
    }

    pub(crate) fn meta_path(&self) -> PathBuf {
        self.recovery_dir().join(META_FILE)
    }

    pub(crate) fn begin_session(&self) -> Result<(), String> {
        fs::create_dir_all(self.recovery_dir()).map_err(|error| error.to_string())?;
        let lock = SessionLock {
            pid: std::process::id(),
            started_at: unix_secs(),
        };
        let bytes = serde_json::to_vec(&lock).map_err(|error| error.to_string())?;
        atomic_write(&self.lock_path(), &bytes)
    }

    pub(crate) fn clear_lock(&self) {
        let _ = fs::remove_file(self.lock_path());
    }

    pub(crate) fn write_meta(&self, meta: &LastSessionMeta) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(meta).map_err(|error| error.to_string())?;
        atomic_write(&self.meta_path(), &bytes)
    }

    pub(crate) fn read_meta(&self) -> Option<LastSessionMeta> {
        let text = fs::read_to_string(self.meta_path()).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub(crate) fn write_autosave(
        &self,
        project_bytes: &[u8],
        meta: &LastSessionMeta,
    ) -> Result<LastSessionMeta, String> {
        let mut meta = meta.clone();
        meta.version = 1;
        meta.clean_exit = false;
        atomic_write(&self.autosave_path(), project_bytes)?;
        self.write_meta(&meta)?;
        Ok(meta)
    }

    pub(crate) fn read_autosave(&self) -> Result<Option<String>, String> {
        match fs::read_to_string(self.autosave_path()) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    pub(crate) fn remove_autosave(&self) {
        let path = self.autosave_path();
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(temp_path(&path));
    }

    /// Штатное завершение сессии: убираем автосохранение и lock-файл,
    /// записываем метаданные последней сессии для быстрого возврата.
    pub(crate) fn finish_clean_session(&self, mut meta: LastSessionMeta) -> Result<(), String> {
        self.remove_autosave();
        meta.version = 1;
        meta.saved_at = unix_secs();
        meta.clean_exit = true;
        let meta_result = self.write_meta(&meta);
        self.clear_lock();
        meta_result
    }

    /// Определяет, что предложить пользователю при запуске.
    pub(crate) fn inspect_startup(&self) -> Option<StartupPrompt> {
        let lock_exists = self.lock_path().exists();
        let autosave_exists = self.autosave_path().exists();
        let meta = self.read_meta();
        if autosave_exists && (lock_exists || meta.as_ref().is_some_and(|m| !m.clean_exit)) {
            let meta = meta.unwrap_or_default();
            return Some(StartupPrompt::Recovery {
                project_name: meta.project_name,
                original_path: meta.original_path,
                saved_at: meta.saved_at,
            });
        }
        if let Some(meta) = meta
            && let Some(path) = meta.original_path.as_ref().map(PathBuf::from)
            && path.is_file()
        {
            return Some(StartupPrompt::Continue {
                project_name: meta.project_name,
                path,
            });
        }
        None
    }
}

/// `true`, если с момента последней попытки автосохранения прошёл интервал.
pub(crate) fn autosave_due(elapsed: std::time::Duration) -> bool {
    elapsed >= std::time::Duration::from_secs(AUTOSAVE_INTERVAL_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "freeloid-data-safety-{label}-{}",
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_tmp() {
        let root = temp_root("atomic");
        let path = root.join("nested").join("project.loid");
        atomic_write(&path, b"first").unwrap();
        atomic_write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert!(!root.join("nested").join("project.loid.tmp").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn clean_session_is_not_treated_as_crash() {
        let root = temp_root("clean");
        let safety = DataSafety::new(root.clone());
        safety.begin_session().unwrap();
        let meta = LastSessionMeta {
            project_name: "Song".into(),
            ..Default::default()
        };
        let saved = safety.write_autosave(b"project", &meta).unwrap();
        assert!(saved.saved_at > 0);
        assert!(safety.lock_path().exists());
        assert!(safety.autosave_path().exists());
        safety.finish_clean_session(meta).unwrap();
        assert!(!safety.lock_path().exists());
        assert!(!safety.autosave_path().exists());
        let stored = safety.read_meta().unwrap();
        assert!(stored.clean_exit);
        assert_eq!(stored.project_name, "Song");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn leftover_lock_and_autosave_offer_recovery() {
        let root = temp_root("crash");
        let safety = DataSafety::new(root.clone());
        safety.begin_session().unwrap();
        let meta = LastSessionMeta {
            project_name: "Unfinished".into(),
            original_path: Some("C:/songs/unfinished.loid".into()),
            ..Default::default()
        };
        safety.write_autosave(b"autosaved", &meta).unwrap();
        let offer = safety.inspect_startup();
        assert_eq!(
            offer,
            Some(StartupPrompt::Recovery {
                project_name: "Unfinished".into(),
                original_path: Some("C:/songs/unfinished.loid".into()),
                saved_at: safety.read_meta().unwrap().saved_at,
            })
        );
        assert_eq!(safety.read_autosave().unwrap().as_deref(), Some("autosaved"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn clean_exit_then_restart_offers_continue_last_saved_file() {
        let root = temp_root("continue");
        let safety = DataSafety::new(root.clone());
        let project_file = root.join("song.loid");
        fs::create_dir_all(&root).unwrap();
        fs::write(&project_file, "project").unwrap();
        safety.begin_session().unwrap();
        safety
            .finish_clean_session(LastSessionMeta {
                project_name: "Song".into(),
                original_path: Some(project_file.to_string_lossy().into_owned()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            safety.inspect_startup(),
            Some(StartupPrompt::Continue {
                project_name: "Song".into(),
                path: project_file,
            })
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn autosave_interval_is_twenty_seconds() {
        assert!(!autosave_due(std::time::Duration::from_secs(19)));
        assert!(autosave_due(std::time::Duration::from_secs(20)));
    }
}
