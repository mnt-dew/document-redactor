//! `rdk-ai` — необязательный ИИ-помощник — единственный модуль с сетевым доступом.
//!
//! Требования: ТЗ 6.14, AI-1…AI-3, SHELL-3, SEC-5.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "ai";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "ai");
        assert!(!VERSION.is_empty());
    }
}
