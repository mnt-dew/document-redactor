//! `rdk-layout` — раскладка страниц (пагинация).
//!
//! Требования: ТЗ 9, ED-1, ED-2, RISK-1, RISK-5; ADR-0001, ADR-0002.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "layout";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "layout");
        assert!(!VERSION.is_empty());
    }
}
