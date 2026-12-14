//! `rdk-validate` — проверки документа (реквизиты, ссылки, нумерация).
//!
//! Требования: ТЗ 6.10, VAL-1…VAL-6.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "validate";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "validate");
        assert!(!VERSION.is_empty());
    }
}
