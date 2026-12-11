//! `rdk-drafting` — движок формулировок (правила Приказа Минюста № 222).
//!
//! Требования: ТЗ 6.7, раздел 7: GEN-1…GEN-14, NUM-1, NUM-2.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "drafting";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "drafting");
        assert!(!VERSION.is_empty());
    }
}
