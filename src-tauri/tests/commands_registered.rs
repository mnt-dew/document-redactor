//! Каждая команда из `commands::COMMANDS` зарегистрирована в `generate_handler!`
//! (`redakcia_app::register_commands`, ADR-0003 п. 4). Проверка на mock-среде Tauri
//! (`tauri::test`): незарегистрированная команда отвечает «Command <имя> not found».

// Интеграционный тест: вспомогательные функции вне #[test] тоже могут паниковать.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context};
use tauri::webview::InvokeRequest;
use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

fn webview() -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = redakcia_app::register_commands(mock_builder())
        .build(mock_context(tauri::test::noop_assets()))
        .unwrap();
    let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
        .build()
        .unwrap();
    (app, webview)
}

fn request(cmd: &str) -> InvokeRequest {
    let url = if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    InvokeRequest {
        cmd: cmd.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: url.parse().unwrap(),
        body: InvokeBody::default(),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    }
}

/// Ответ «команда не найдена». Аргументы не передаются: команда с обязательными
/// аргументами ответит ошибкой разбора — это тоже признак регистрации.
fn is_not_found(webview: &WebviewWindow<MockRuntime>, cmd: &str) -> bool {
    match get_ipc_response(webview, request(cmd)) {
        Ok(_) => false,
        Err(e) => e.as_str() == Some(&format!("Command {cmd} not found")),
    }
}

#[test]
fn all_commands_are_registered() {
    let (_app, webview) = webview();
    for cmd in redakcia_app::commands::COMMANDS {
        assert!(
            !is_not_found(&webview, cmd),
            "команда {cmd} не зарегистрирована в register_commands (generate_handler!)"
        );
    }
}

/// Сборка без feature `proto` (релиз) не содержит команд прототипов.
#[test]
fn proto_commands_absent_without_feature() {
    let (_app, webview) = webview();
    for cmd in redakcia_app::commands::PROTO_COMMANDS {
        assert_eq!(
            is_not_found(&webview, cmd),
            !cfg!(feature = "proto"),
            "команда прототипа {cmd}"
        );
    }
}

/// Контроль самого способа проверки: неизвестная команда действительно «не найдена».
#[test]
fn unknown_command_is_not_found() {
    let (_app, webview) = webview();
    assert!(is_not_found(&webview, "no_such_command"));
}
