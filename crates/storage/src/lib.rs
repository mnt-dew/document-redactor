//! `rdk-storage` — библиотека, объектное хранилище версий, блокировки, журнал.
//!
//! Требования: ТЗ 5.3, STOR-1…STOR-3, LIB-1…LIB-7, VER-1…VER-8, COL-1…COL-3, NFR-3.
//!
//! Этап 0: заглушка (план этапа 0, S0-02). Модуль не зависит от Tauri и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

#[cfg(feature = "probe")]
pub mod probe;

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "storage";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "storage");
        assert!(!VERSION.is_empty());
    }
}
