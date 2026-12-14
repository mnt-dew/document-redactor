// Единый список команд ядра (ADR-0003 п. 4–5, SHELL-1).
//
// Подключается в двух местах: как модуль `commands::names` (экспорт в
// `ui/src/core/generated/commands.json`) и через `include!` в `build.rs`
// (`AppManifest::commands` — разрешения `allow-<команда>`). Поэтому здесь только
// обычные комментарии, без `//!`. Feature `proto` видна и здесь, и в `build.rs`
// (Cargo передаёт feature пакета и build-скрипту).

/// Рабочие команды: есть во всех сборках. Порядок — алфавитный.
#[allow(dead_code)] // в build.rs используется только COMMANDS
pub const APP_COMMANDS: &[&str] = &["app_info", "font_licenses"];

/// Команды прототипов этапа 0: только в сборке с feature `proto` (`pnpm tauri dev`),
/// в `pnpm tauri build` их нет. Порядок — алфавитный.
#[allow(dead_code)] // в build.rs используется только COMMANDS
pub const PROTO_COMMANDS: &[&str] = &[
    "proto_export_pdf",
    "proto_layout_close",
    "proto_layout_open",
    "proto_layout_update",
];

/// Команды, зарегистрированные в этой сборке (`APP_COMMANDS`, а с feature `proto` — и
/// `PROTO_COMMANDS`). Порядок — алфавитный. Соответствие проверяет `contract.rs`.
#[cfg(not(feature = "proto"))]
pub const COMMANDS: &[&str] = APP_COMMANDS;
#[cfg(feature = "proto")]
pub const COMMANDS: &[&str] = &[
    "app_info",
    "font_licenses",
    "proto_export_pdf",
    "proto_layout_close",
    "proto_layout_open",
    "proto_layout_update",
];
