// Единый список команд ядра (ADR-0003 п. 4–5, SHELL-1).
//
// Подключается в двух местах: как модуль `commands::names` (экспорт в
// `ui/src/core/generated/commands.json`) и через `include!` в `build.rs`
// (`AppManifest::commands` — разрешения `allow-<команда>`). Поэтому здесь только
// обычные комментарии, без `//!`.

/// Имена команд Tauri, доступных интерфейсу. Порядок — алфавитный.
pub const COMMANDS: &[&str] = &["app_info"];
