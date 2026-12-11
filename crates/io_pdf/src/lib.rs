//! `rdk-io-pdf` — импорт текстового PDF и экспорт в PDF.
//!
//! Требования: IO-3, IO-8, CONS-3, SHELL-4.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "io_pdf";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "io_pdf");
        assert!(!VERSION.is_empty());
    }
}
