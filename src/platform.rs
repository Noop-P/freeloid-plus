//! Платформенные адаптеры.
//!
//! Всё, что относится к оптимизации холодного старта и устойчивости Windows
//! 10/11 (приоритеты потоков, подавление системных диалогов ошибок, защита
//! фоновых задач от паник, отложенная проверка обновлений), находится в
//! `platform::windows` и не используется в Linux-ветке. Общий код вызывает
//! только тонкие обёртки ниже.

#[cfg(target_os = "windows")]
mod windows {
    use std::io::Write;
    use std::sync::OnceLock;
    use std::time::Instant;

    const SEM_FAILCRITICALERRORS: u32 = 0x0001;
    const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
    const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;
    const THREAD_PRIORITY_ABOVE_NORMAL: i32 = 1;
    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetErrorMode(mode: u32) -> u32;
        fn GetCurrentThread() -> *mut core::ffi::c_void;
        fn SetThreadPriority(thread: *mut core::ffi::c_void, priority: i32) -> i32;
        fn GetUserDefaultLocaleName(locale_name: *mut u16, locale_name_length: i32) -> i32;
    }

    /// Язык (локаль) текущего пользователя Windows, например `ru-RU` или `en-US`.
    pub(crate) fn system_locale() -> Option<String> {
        let mut buffer = [0u16; 85];
        let length = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
        if length <= 0 {
            return None;
        }
        let length = (length as usize - 1).min(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..length]))
    }

    pub(crate) fn configure_startup() {
        // Убираем системные модальные окна о недостающих необязательных DLL:
        // приложение должно показать понятную ошибку само, а не зависнуть.
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
    }

    /// Фоновый работник Windows: пониженный приоритет и перехват паник, чтобы
    /// сбой рендера/импорта не приводил к аварийному завершению приложения.
    pub(crate) fn spawn_worker<F>(_name: &'static str, work: F) -> std::thread::JoinHandle<()>
    where
        F: FnOnce() + Send + 'static,
    {
        std::thread::spawn(move || {
            unsafe {
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            if result.is_err() {
                // Диагностика уходит в stderr (в release-сборке Windows без консоли
                // сообщение увидит отладчик/логгер); поток просто завершается, а
                // UI получает Disconnected канала и показывает русскую ошибку.
                eprintln!("Freeloid+: фоновая задача завершилась с паникой");
            }
        })
    }

    pub(crate) fn delay_automatic_update_check(manual: bool) {
        if !manual {
            // Не конкурируем с первой отрисовкой за TLS/сеть на холодном старте.
            std::thread::sleep(std::time::Duration::from_millis(1800));
        }
    }

    /// Запись меток времени старта в файл `FREELOID_START_TRACE_FILE`.
    /// Включается только явной переменной окружения и ничего не пишет в обычном режиме.
    pub(crate) fn trace_startup(stage: &str) {
        static START: OnceLock<Instant> = OnceLock::new();
        let start = START.get_or_init(Instant::now);
        let Some(path) = std::env::var_os("FREELOID_START_TRACE_FILE") else {
            return;
        };
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(
                file,
                "{stage}\t{:.3}",
                start.elapsed().as_secs_f64() * 1000.
            );
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod other {
    pub(crate) fn configure_startup() {}

    pub(crate) fn spawn_worker<F>(_name: &'static str, work: F) -> std::thread::JoinHandle<()>
    where
        F: FnOnce() + Send + 'static,
    {
        // Linux/прочие платформы сохраняют прежнее поведение без Windows-адаптера.
        std::thread::spawn(work)
    }

    pub(crate) fn delay_automatic_update_check(_manual: bool) {}

    pub(crate) fn trace_startup(_stage: &str) {}

    /// Локаль пользователя из стандартных переменных окружения Unix.
    pub(crate) fn system_locale() -> Option<String> {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Some(value) = std::env::var_os(key) {
                let value = value.to_string_lossy();
                if !value.is_empty() {
                    return Some(value.into_owned());
                }
            }
        }
        None
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) use other::*;
#[cfg(target_os = "windows")]
pub(crate) use windows::*;
