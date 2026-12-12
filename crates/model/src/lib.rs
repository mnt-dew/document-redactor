//! `rdk-model` — модель документа (дерево СЕ), сериализация .rdk.
//!
//! Требования: ТЗ 5.1–5.2, MODEL-1…MODEL-8.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

pub mod container;

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "model";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "model");
        assert!(!VERSION.is_empty());
    }
}
