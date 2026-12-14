//! `rdk-diff` — сравнение редакций на уровне СЕ и слов.
//!
//! Требования: ТЗ 6.6, DIFF-1…DIFF-5.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "diff";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "diff");
        assert!(!VERSION.is_empty());
    }
}
