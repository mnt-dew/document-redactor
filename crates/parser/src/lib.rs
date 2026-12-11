//! `rdk-parser` — распознавание структуры документа (нумерация, разделы, абзацы).
//!
//! Требования: ТЗ 6.5, PARSE-1…PARSE-4.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "parser";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "parser");
        assert!(!VERSION.is_empty());
    }
}
