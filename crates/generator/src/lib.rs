//! `rdk-generator` — сборка изменяющих документов по шаблонам.
//!
//! Требования: ТЗ раздел 8, раздел 9 (ГОСТ Р 7.0.97-2025).
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "generator";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "generator");
        assert!(!VERSION.is_empty());
    }
}
