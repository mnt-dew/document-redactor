//! Настройки пакетов (план этапа 0, S0-09; ADR-0004 пп. 6–7; NFR-4): NSIS «для текущего
//! пользователя» без UAC, MSI для всех, WebView2 через bootstrapper, тексты лицензий шрифтов в
//! ресурсах пакета — там, где их ищет команда `font_licenses`.

// Интеграционный тест: вспомогательные функции вне #[test] тоже могут паниковать.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;

use redakcia_app::commands::font_licenses::{FONT_LICENSES, RESOURCE_DIR};
use serde_json::Value;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn tauri_conf() -> Value {
    let text = fs::read_to_string(manifest_dir().join("tauri.conf.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn identifier_is_permanent() {
    // М-14: идентификатор утверждён заказчиком; смена ломает обновление установленных копий.
    assert_eq!(tauri_conf()["identifier"], "ru.redakcia.desktop");
}

#[test]
fn windows_targets_and_installers() {
    let conf = tauri_conf();
    let bundle = &conf["bundle"];
    assert_eq!(bundle["active"], true);
    let targets: Vec<&str> = bundle["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // Базовая конфигурация — только Windows; пакеты Linux задаются в
    // `tauri.<distro>.conf.json` (ADR-0004 п. 5, S0-10).
    assert_eq!(targets, ["nsis", "msi"]);

    let windows = &bundle["windows"];
    // NFR-4, ADR-0004 п. 6 (решение 12.12.2026): NSIS только для текущего пользователя —
    // `asInvoker`, без запроса UAC даже у администраторов; установка для всех — MSI.
    assert_eq!(windows["nsis"]["installMode"], "currentUser");
    // ADR-0004 п. 6: WebView2 через bootstrapper.
    let mode = windows["webviewInstallMode"]["type"].as_str().unwrap();
    assert!(
        mode == "embedBootstrapper" || mode == "downloadBootstrapper",
        "WebView2: {mode}"
    );
    // ADR-0004 п. 7: на этапе 0 без подписи — и без команд подписи в конфигурации.
    assert!(windows.get("signCommand").is_none());
    assert!(windows.get("certificateThumbprint").is_none());
}

/// Каждый файл лицензии, который читает `font_licenses`, и `LICENSES.md` лежат в ресурсах
/// пакета в каталоге `RESOURCE_DIR`, а исходные файлы существуют.
#[test]
fn font_licenses_are_bundled() {
    let conf = tauri_conf();
    let resources = conf["bundle"]["resources"].as_object().unwrap();
    let mut expected: Vec<&str> = FONT_LICENSES.iter().map(|s| s.file_name).collect();
    expected.push("LICENSES.md");
    for name in expected {
        let source = format!("../assets/fonts/{name}");
        assert_eq!(
            resources.get(&source).and_then(Value::as_str),
            Some(format!("{RESOURCE_DIR}/{name}").as_str()),
            "{source} нет в bundle.resources"
        );
        assert!(manifest_dir().join(&source).is_file(), "{source}");
    }
}
