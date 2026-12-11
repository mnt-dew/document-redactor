//! Журнал приложения через `tracing` в файл каталога логов (NFR-5).
//!
//! Правило: в журнал пишутся только события и коды ошибок. Текст документов, имена
//! файлов, пути и персональные данные не логируются.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime};

/// Имя файла журнала в каталоге логов приложения.
pub const LOG_FILE_NAME: &str = "redakcia.log";
/// Предельный размер одного файла журнала.
pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// Сколько файлов журнала хранится: `redakcia.log`, `redakcia.1.log`, `redakcia.2.log`.
pub const MAX_LOG_FILES: usize = 3;

/// Включает запись журнала в `<каталог логов приложения>/redakcia.log`.
/// Если каталог недоступен, приложение работает без журнала.
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    let Ok(dir) = app.path().app_log_dir() else {
        return;
    };
    let Ok(writer) = RotatingFile::open(&dir, LOG_FILE_NAME, MAX_LOG_BYTES, MAX_LOG_FILES) else {
        return;
    };
    let level = if cfg!(debug_assertions) {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    // Повторная инициализация (например, в тестах) не считается ошибкой.
    let _ = tracing_subscriber::fmt()
        .with_writer(Mutex::new(writer))
        .with_ansi(false)
        .with_target(false)
        .with_max_level(level)
        .try_init();
}

/// Пишет в журнал место паники (файл и строку). Сообщение паники не пишется: в нём
/// могут оказаться данные документа (NFR-5). Поведение `panic = "abort"` не меняется.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| match info.location() {
        Some(loc) => tracing::error!(file = loc.file(), line = loc.line(), "паника"),
        None => tracing::error!("паника в неизвестном месте"),
    }));
}

/// Файл журнала с ротацией по размеру: при превышении лимита `name` переименовывается
/// в `name.1`, `name.1` — в `name.2` и т.д.; самый старый удаляется.
pub struct RotatingFile {
    dir: PathBuf,
    name: String,
    max_bytes: u64,
    max_files: usize,
    file: File,
    written: u64,
}

impl RotatingFile {
    pub fn open(dir: &Path, name: &str, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = open_append(&dir.join(name))?;
        let written = file.metadata()?.len();
        let mut this = Self {
            dir: dir.to_path_buf(),
            name: name.to_owned(),
            max_bytes,
            max_files: max_files.max(1),
            file,
            written,
        };
        if this.written >= this.max_bytes {
            this.rotate()?;
        }
        Ok(this)
    }

    /// Путь к файлу с номером `index` (0 — текущий): `redakcia.log`, `redakcia.1.log`…
    pub fn path(&self, index: usize) -> PathBuf {
        if index == 0 {
            return self.dir.join(&self.name);
        }
        let p = Path::new(&self.name);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("log");
        match p.extension().and_then(|e| e.to_str()) {
            Some(ext) => self.dir.join(format!("{stem}.{index}.{ext}")),
            None => self.dir.join(format!("{stem}.{index}")),
        }
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        let last = self.max_files - 1;
        if last == 0 {
            self.file = File::create(self.path(0))?;
            self.written = 0;
            return Ok(());
        }
        let _ = fs::remove_file(self.path(last));
        for i in (0..last).rev() {
            let from = self.path(i);
            if from.exists() {
                fs::rename(&from, self.path(i + 1))?;
            }
        }
        self.file = open_append(&self.path(0))?;
        self.written = 0;
        Ok(())
    }
}

fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written + buf.len() as u64 > self.max_bytes {
            self.rotate()?;
        }
        let n = self.file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("redakcia-log-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn rotates_by_size_and_keeps_limited_files() {
        let dir = temp_dir("rotate");
        let mut log = RotatingFile::open(&dir, "app.log", 10, 3).unwrap();
        for _ in 0..10 {
            log.write_all(b"0123456\n").unwrap();
        }
        log.flush().unwrap();

        assert!(dir.join("app.log").exists());
        assert!(dir.join("app.1.log").exists());
        assert!(dir.join("app.2.log").exists());
        assert!(!dir.join("app.3.log").exists());
        for name in ["app.log", "app.1.log", "app.2.log"] {
            assert!(fs::metadata(dir.join(name)).unwrap().len() <= 10, "{name}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotates_oversized_file_on_open() {
        let dir = temp_dir("open");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("app.log"), vec![b'x'; 20]).unwrap();
        let log = RotatingFile::open(&dir, "app.log", 10, 3).unwrap();
        assert_eq!(log.written, 0);
        assert_eq!(fs::metadata(dir.join("app.1.log")).unwrap().len(), 20);
        let _ = fs::remove_dir_all(&dir);
    }
}
