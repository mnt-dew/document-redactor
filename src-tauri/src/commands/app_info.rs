//! Команда `app_info`: версии приложения и ядра, ОС и WebView (план этапа 0, S0-03).

use serde::Serialize;

use crate::CoreError;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("Целевые платформы — Windows и Linux (ТЗ 4.1)");

/// Семейство ОС.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum OsKind {
    Windows,
    Linux,
}

/// Движок WebView.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum WebviewEngine {
    Webview2,
    Webkitgtk,
}

/// Движок и версия WebView.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
pub struct WebviewInfo {
    pub engine: WebviewEngine,
    pub version: String,
}

/// Сведения о приложении для строки состояния и диагностики.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub app_version: String,
    pub core_version: String,
    pub os: OsKind,
    /// Например, «Windows 11 Pro (10.0.26100)», «Astra Linux 1.8», «RED OS 8».
    pub os_release: String,
    pub webview: WebviewInfo,
    /// Хэш набора поставляемых шрифтов (ADR-0002 п. 5); пустая строка, если набор шрифтов
    /// не загрузился (ошибку покажет команда раскладки).
    pub font_set_hash: String,
}

#[tauri::command]
pub fn app_info() -> Result<AppInfo, CoreError> {
    super::traced("app_info", Ok(collect()))
}

/// Собирает сведения о среде выполнения.
pub fn collect() -> AppInfo {
    let webview_version = tauri::webview_version().unwrap_or_else(|_| {
        tracing::warn!("не удалось определить версию WebView");
        String::from("версия не определена")
    });
    AppInfo {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        core_version: rdk_model::VERSION.to_owned(),
        os: current_os(),
        os_release: os_release(),
        webview: WebviewInfo {
            engine: current_engine(),
            version: webview_version,
        },
        font_set_hash: rdk_layout::font_set()
            .map(|f| f.hash().to_owned())
            .unwrap_or_default(),
    }
}

fn current_os() -> OsKind {
    if cfg!(windows) {
        OsKind::Windows
    } else {
        OsKind::Linux
    }
}

fn current_engine() -> WebviewEngine {
    if cfg!(windows) {
        WebviewEngine::Webview2
    } else {
        WebviewEngine::Webkitgtk
    }
}

#[cfg(windows)]
fn os_release() -> String {
    let info = os_info::get();
    match info.edition() {
        Some(edition) => format!("{edition} ({})", info.version()),
        None => format!("Windows {}", info.version()),
    }
}

#[cfg(target_os = "linux")]
fn os_release() -> String {
    let os_release = ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok());
    let astra_version = std::fs::read_to_string("/etc/astra_version").ok();
    os_release
        .and_then(|content| describe_linux(&content, astra_version.as_deref()))
        .unwrap_or_else(|| String::from("Linux"))
}

/// Название Linux для строки состояния по содержимому `os-release` и (для Astra)
/// `/etc/astra_version`.
///
/// Берётся `PRETTY_NAME` (иначе `NAME`). Если в названии нет номера версии, дописывается
/// версия: для Astra — из `/etc/astra_version` (точнее, например «1.7.5»), иначе из
/// `VERSION_ID` без архитектурного суффикса («1.8_x86-64» → «1.8»).
pub fn describe_linux(os_release: &str, astra_version: Option<&str>) -> Option<String> {
    let field = |key: &str| -> Option<String> {
        os_release.lines().find_map(|line| {
            let (k, v) = line.trim().split_once('=')?;
            if k != key {
                return None;
            }
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            (!v.is_empty()).then(|| v.to_owned())
        })
    };
    let name = field("PRETTY_NAME").or_else(|| field("NAME"))?;
    let is_astra = field("ID").is_some_and(|id| id == "astra");
    let astra = astra_version
        .filter(|_| is_astra)
        .and_then(|v| v.lines().next())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    let version = astra.or_else(|| {
        field("VERSION_ID").map(|v| v.split('_').next().unwrap_or_default().to_owned())
    });
    Some(match version {
        Some(v) if !v.is_empty() && !name.contains(&v) => format!("{name} {v}"),
        _ => name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_in_contract_shape() {
        let info = AppInfo {
            app_version: "0.1.0".into(),
            core_version: "0.1.0".into(),
            os: OsKind::Linux,
            os_release: "Astra Linux 1.8".into(),
            webview: WebviewInfo {
                engine: WebviewEngine::Webkitgtk,
                version: "2.44.0".into(),
            },
            font_set_hash: String::new(),
        };
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "appVersion": "0.1.0",
                "coreVersion": "0.1.0",
                "os": "linux",
                "osRelease": "Astra Linux 1.8",
                "webview": { "engine": "webkitgtk", "version": "2.44.0" },
                "fontSetHash": ""
            })
        );
    }

    #[test]
    fn windows_engine_names() {
        assert_eq!(
            serde_json::to_value(OsKind::Windows).unwrap(),
            serde_json::json!("windows")
        );
        assert_eq!(
            serde_json::to_value(WebviewEngine::Webview2).unwrap(),
            serde_json::json!("webview2")
        );
    }

    // Образцы os-release ниже восстановлены по памяти, а не сняты с реальных систем.
    // Их нужно сверить на ВМ в S0-30 (docs/platforms.md) и при расхождении поправить.

    /// Astra Linux SE 1.7 (по памяти).
    const ASTRA_1_7: &str = "PRETTY_NAME=\"Astra Linux\"\nNAME=\"Astra Linux\"\nID=astra\n\
        ID_LIKE=debian\nANSI_COLOR=\"1;31\"\nHOME_URL=\"https://astralinux.ru\"\n\
        SUPPORT_URL=\"https://astralinux.ru/support\"\nLOGO=astra\n\
        VERSION_ID=1.7_x86-64\nVERSION_CODENAME=1.7_x86-64\n";

    /// Astra Linux SE 1.8 (по памяти).
    const ASTRA_1_8: &str = "PRETTY_NAME=\"Astra Linux\"\nNAME=\"Astra Linux\"\nID=astra\n\
        ID_LIKE=debian\nHOME_URL=\"https://astralinux.ru\"\nVERSION_ID=1.8_x86-64\n\
        VERSION_CODENAME=1.8_x86-64\n";

    /// РЕД ОС 7.3 (по памяти).
    const REDOS_7_3: &str = "NAME=\"RED OS\"\nVERSION=\"7.3 (МУРОМ)\"\nID=\"redos\"\n\
        ID_LIKE=\"rhel fedora\"\nVERSION_ID=\"7.3\"\nPRETTY_NAME=\"RED OS MUROM (7.3.4)\"\n\
        ANSI_COLOR=\"0;31\"\nHOME_URL=\"https://redos.red-soft.ru/\"\n";

    /// РЕД ОС 8 (по памяти).
    const REDOS_8: &str = "NAME=\"RED OS\"\nVERSION=\"8.0\"\nID=\"redos\"\n\
        ID_LIKE=\"rhel fedora\"\nVERSION_ID=\"8.0\"\nPRETTY_NAME=\"RED OS\"\n\
        HOME_URL=\"https://redos.red-soft.ru/\"\n";

    /// Альт Рабочая станция 10 (по памяти).
    const ALT_10: &str = "NAME=\"ALT Workstation\"\nVERSION=\"10.1 (Mendelevium)\"\nID=altlinux\n\
        VERSION_ID=10.1\nPRETTY_NAME=\"ALT Workstation 10.1 (Mendelevium)\"\n\
        ANSI_COLOR=\"1;33\"\nHOME_URL=\"https://basealt.ru/\"\n";

    #[test]
    fn astra_without_astra_version_uses_version_id() {
        assert_eq!(
            describe_linux(ASTRA_1_7, None).as_deref(),
            Some("Astra Linux 1.7")
        );
        assert_eq!(
            describe_linux(ASTRA_1_8, None).as_deref(),
            Some("Astra Linux 1.8")
        );
    }

    #[test]
    fn astra_prefers_astra_version_file() {
        assert_eq!(
            describe_linux(ASTRA_1_7, Some("1.7.5\n")).as_deref(),
            Some("Astra Linux 1.7.5")
        );
        assert_eq!(
            describe_linux(ASTRA_1_8, Some("1.8.1.6\n")).as_deref(),
            Some("Astra Linux 1.8.1.6")
        );
        // Пустой файл не мешает.
        assert_eq!(
            describe_linux(ASTRA_1_8, Some("\n")).as_deref(),
            Some("Astra Linux 1.8")
        );
    }

    #[test]
    fn astra_version_ignored_for_other_distros() {
        assert_eq!(
            describe_linux(REDOS_7_3, Some("1.7.5")).as_deref(),
            Some("RED OS MUROM (7.3.4)")
        );
    }

    #[test]
    fn redos_and_alt() {
        assert_eq!(
            describe_linux(REDOS_7_3, None).as_deref(),
            Some("RED OS MUROM (7.3.4)")
        );
        assert_eq!(describe_linux(REDOS_8, None).as_deref(), Some("RED OS 8.0"));
        assert_eq!(
            describe_linux(ALT_10, None).as_deref(),
            Some("ALT Workstation 10.1 (Mendelevium)")
        );
    }

    #[test]
    fn minimal_and_empty() {
        assert_eq!(describe_linux("NAME=Alt\n", None).as_deref(), Some("Alt"));
        assert_eq!(
            describe_linux("NAME=x\nVERSION_ID=2\n", None).as_deref(),
            Some("x 2")
        );
        assert_eq!(describe_linux("ID=x\n", None), None);
    }

    #[test]
    fn collect_reports_current_platform() {
        let info = collect();
        assert_eq!(info.app_version, env!("CARGO_PKG_VERSION"));
        assert!(!info.os_release.is_empty());
        assert_eq!(
            info.font_set_hash.len(),
            64,
            "SHA-256 набора шрифтов (ADR-0002 п. 5)"
        );
        if cfg!(windows) {
            assert_eq!(info.os, OsKind::Windows);
            assert_eq!(info.webview.engine, WebviewEngine::Webview2);
        } else {
            assert_eq!(info.os, OsKind::Linux);
            assert_eq!(info.webview.engine, WebviewEngine::Webkitgtk);
        }
    }
}
