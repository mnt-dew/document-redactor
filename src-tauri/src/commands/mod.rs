//! Команды Tauri — тонкие обёртки: проверка аргументов, вызов crate ядра, преобразование
//! ошибки в [`crate::CoreError`] (ADR-0003 п. 4).
//!
//! При добавлении команды: зарегистрировать её в `build.rs` (`AppManifest::commands`),
//! в `lib.rs` (`generate_handler!`), разрешить в `capabilities/default.json`
//! (и в белом списке теста `tests/security_config.rs`), добавить обёртку в
//! `ui/src/core/api.ts`.

pub mod app_info;

use crate::CoreError;

/// Пишет в журнал имя команды и код ошибки, если команда завершилась ошибкой.
/// Сообщение и аргументы не логируются (NFR-5).
pub fn traced<T>(command: &'static str, result: Result<T, CoreError>) -> Result<T, CoreError> {
    if let Err(e) = &result {
        tracing::warn!(command, code = ?e.code, "команда завершилась ошибкой");
    }
    result
}
