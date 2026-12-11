//! `rdk-io-docx` — импорт и экспорт .docx.
//!
//! Требования: IO-1, IO-2, IO-6, IO-7, SHELL-4.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "io_docx";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "io_docx");
        assert!(!VERSION.is_empty());
    }
}
