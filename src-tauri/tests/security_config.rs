//! Проверки безопасности конфигурации оболочки (план этапа 0, S0-03):
//! CSP по ADR-0003 п. 6 (SHELL-2), минимальные capabilities без запрещённых плагинов
//! (ADR-0003 п. 5, SHELL-1), отсутствие внешних URL и devtools в релизе.

// Интеграционный тест: вспомогательные функции вне #[test] тоже могут паниковать.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// CSP из ADR-0003 п. 6.
const ADR_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
font-src 'self'; img-src 'self' data: blob:; connect-src ipc: http://ipc.localhost; \
object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

/// Плагины, которые запрещено подключать без отдельного ADR.
const FORBIDDEN_PLUGINS: [&str; 4] = ["fs", "shell", "http", "process"];

/// Явный белый список разрешений capabilities (ADR-0003 п. 5). Новое разрешение — только
/// с правкой этого списка, которую видит reviewer; `core:*` добавляются поштучно.
const ALLOWED_PERMISSIONS: [&str; 2] = ["allow-app-info", "allow-font-licenses"];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn tauri_conf() -> Value {
    read_json(&manifest_dir().join("tauri.conf.json"))
}

fn capabilities() -> Vec<(String, Value)> {
    let dir = manifest_dir().join("capabilities");
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push((path.display().to_string(), read_json(&path)));
        }
    }
    assert!(!out.is_empty(), "нет файлов в capabilities/");
    out
}

fn csp_values(conf: &Value) -> Vec<String> {
    let security = &conf["app"]["security"];
    ["csp", "devCsp"]
        .iter()
        .filter_map(|k| security.get(*k))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .collect()
}

#[test]
fn csp_matches_adr_0003() {
    let conf = tauri_conf();
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    assert_eq!(csp, ADR_CSP);
}

#[test]
fn csp_has_no_eval() {
    let conf = tauri_conf();
    let values = csp_values(&conf);
    assert!(!values.is_empty(), "CSP не задана");
    for csp in values {
        assert!(
            // Подстрока покрывает и 'wasm-unsafe-eval'.
            !csp.contains("unsafe-eval"),
            "CSP содержит unsafe-eval: {csp}"
        );
        assert!(
            !csp.contains('*'),
            "CSP содержит подстановочный источник: {csp}"
        );
    }
}

#[test]
fn security_switches_are_safe() {
    let conf = tauri_conf();
    let security = &conf["app"]["security"];
    // Любое значение, кроме отсутствия или false (в том числе список директив), — провал.
    assert!(
        security
            .get("dangerousDisableAssetCspModification")
            .is_none_or(|v| *v == Value::Bool(false)),
        "dangerousDisableAssetCspModification должен отсутствовать или быть false"
    );
    assert_ne!(
        security["assetProtocol"]["enable"],
        Value::Bool(true),
        "assetProtocol открывает интерфейсу файлы с диска (SHELL-1)"
    );
    assert!(security.get("dangerousRemoteDomainIpcAccess").is_none());
    assert_ne!(conf["app"]["withGlobalTauri"], Value::Bool(true));
    assert!(
        conf.get("plugins")
            .is_none_or(|p| p.as_object().is_none_or(|o| o.is_empty()))
    );
}

#[test]
fn windows_load_no_external_urls() {
    let conf = tauri_conf();
    for window in conf["app"]["windows"].as_array().unwrap() {
        if let Some(url) = window.get("url").and_then(Value::as_str) {
            assert!(!url.contains("://"), "окно загружает внешний URL: {url}");
        }
        assert_ne!(window.get("devtools"), Some(&Value::Bool(true)));
    }
    let dev_url = conf["build"]["devUrl"].as_str().unwrap();
    assert!(
        dev_url.starts_with("http://127.0.0.1:") || dev_url.starts_with("http://localhost:"),
        "devUrl должен указывать на локальный сервер: {dev_url}"
    );
}

#[test]
fn capabilities_are_minimal() {
    for (file, cap) in capabilities() {
        assert!(
            cap.get("remote").is_none(),
            "{file}: удалённый доступ к IPC запрещён"
        );
        for perm in cap["permissions"].as_array().unwrap() {
            let id = match perm {
                Value::String(s) => s.as_str(),
                other => other["identifier"].as_str().unwrap(),
            };
            assert!(
                ALLOWED_PERMISSIONS.contains(&id),
                "{file}: разрешение {id} не в белом списке (ADR-0003 п. 5)"
            );
        }
    }
}

/// Идентификаторы разрешений из всех файлов capabilities.
fn permission_ids() -> Vec<String> {
    let mut ids = Vec::new();
    for (_, cap) in capabilities() {
        for perm in cap["permissions"].as_array().unwrap() {
            let id = match perm {
                Value::String(s) => s.clone(),
                other => other["identifier"].as_str().unwrap().to_owned(),
            };
            ids.push(id);
        }
    }
    ids
}

/// Каждая рабочая команда ядра разрешена как `allow-<имя-через-дефис>`, и нет разрешений
/// `allow-*` для команд вне списка (ADR-0003 п. 5, SHELL-1). Команды прототипов
/// (`PROTO_COMMANDS`) в файлах capabilities не разрешаются: только при запуске сборки с
/// feature `proto` (`redakcia_app::proto_capability`).
#[test]
fn capabilities_match_commands() {
    let ids = permission_ids();
    let expected: Vec<String> = redakcia_app::commands::APP_COMMANDS
        .iter()
        .map(|c| format!("allow-{}", c.replace('_', "-")))
        .collect();
    for id in &expected {
        assert!(
            ids.contains(id),
            "команда не разрешена в capabilities: {id}"
        );
    }
    for id in ids.iter().filter(|id| id.starts_with("allow-")) {
        assert!(
            expected.contains(id),
            "разрешение {id} для команды вне commands::APP_COMMANDS"
        );
    }
}

#[test]
fn no_forbidden_plugins_or_devtools_in_dependencies() {
    let text = fs::read_to_string(manifest_dir().join("Cargo.toml")).unwrap();
    let manifest: toml::Table = toml::from_str(&text).unwrap();

    // Все таблицы зависимостей, включая платформенные `[target.*.dependencies]`.
    let mut tables: Vec<&toml::Table> = Vec::new();
    for key in ["dependencies", "build-dependencies", "dev-dependencies"] {
        tables.extend(manifest.get(key).and_then(toml::Value::as_table));
    }
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        for target in targets.values().filter_map(toml::Value::as_table) {
            tables.extend(target.get("dependencies").and_then(toml::Value::as_table));
        }
    }

    for table in &tables {
        for name in table.keys() {
            for plugin in FORBIDDEN_PLUGINS {
                assert_ne!(
                    name,
                    &format!("tauri-plugin-{plugin}"),
                    "подключён запрещённый плагин"
                );
            }
        }
    }

    let tauri = &manifest["dependencies"]["tauri"];
    let features: Vec<&str> = tauri
        .get("features")
        .and_then(toml::Value::as_array)
        .map(|a| a.iter().filter_map(toml::Value::as_str).collect())
        .unwrap_or_default();
    assert!(
        !features.contains(&"devtools"),
        "фича tauri/devtools включает инструменты разработчика в релизе"
    );
}
