//! Команды Tauri — тонкие обёртки: проверка аргументов, вызов crate ядра, преобразование
//! ошибки в [`crate::CoreError`] (ADR-0003 п. 4).
//!
//! При добавлении команды:
//! - внести её имя в `names.rs` (оттуда список берут `build.rs` и
//!   `ui/src/core/generated/commands.json`);
//! - зарегистрировать в `lib.rs` (`register_commands`, `generate_handler!`) — проверяет
//!   `tests/commands_registered.rs`;
//! - разрешить в `capabilities/default.json` и в белом списке теста
//!   `tests/security_config.rs` — проверяет `security_config.rs`;
//! - новые типы аргументов и ответа — добавить в `crate::contract::render` и
//!   перегенерировать типы TS (ADR-0003 п. 2);
//! - добавить обёртку в `ui/src/core/api.ts` — проверяет `ui/src/core/api.test.ts`.

pub mod app_info;
pub mod font_licenses;
pub mod names;
pub mod proto_layout;
pub mod proto_pdf;

pub use names::{APP_COMMANDS, COMMANDS, PROTO_COMMANDS};

use crate::CoreError;

/// Пишет в журнал имя команды и код ошибки, если команда завершилась ошибкой.
/// Сообщение и аргументы не логируются (NFR-5).
pub fn traced<T>(command: &'static str, result: Result<T, CoreError>) -> Result<T, CoreError> {
    if let Err(e) = &result {
        tracing::warn!(command, code = ?e.code, "команда завершилась ошибкой");
    }
    result
}
