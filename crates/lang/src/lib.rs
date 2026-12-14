//! `rdk-lang` — склонение терминов СЕ, порядковые числительные, даты.
//!
//! Требования: ТЗ 7.1 (GEN-4, GEN-6, GEN-7), DIR-4.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "lang";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "lang");
        assert!(!VERSION.is_empty());
    }
}
