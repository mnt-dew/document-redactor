//! `redakcia-app` — оболочка Tauri 2 «Редакции»: команды ядра, разрешения, связывание
//! ядра с интерфейсом.
//!
//! Требования: SHELL-1, SHELL-2, SHELL-3, SEC-5, NFR-5; ADR-0003.
//! Единственный пакет рабочего пространства, который зависит от `tauri` (ТЗ 4.4).
#![forbid(unsafe_code)]

// `cfg(dev)` выставляет tauri-build, когда приложение собрано без встроенного интерфейса
// (без `tauri/custom-protocol`): такая сборка грузит страницу с `devUrl`. В release это
// недопустимо (SHELL-2: никакого внешнего содержимого) — релиз собирается только через
// `pnpm tauri build`.
#[cfg(all(dev, not(debug_assertions)))]
compile_error!(
    "Релизная сборка без встроенного интерфейса загружала бы devUrl. \
     Собирайте релиз командой `pnpm tauri build` (из каталога ui/)."
);

pub mod commands;
#[cfg(any(test, feature = "ts"))]
pub mod contract;
pub mod error;
pub mod logging;
pub mod navigation;

use tauri::webview::NewWindowResponse;
use tauri::{Manager, WebviewWindowBuilder};

pub use error::{CoreError, ErrorCode};

/// Метка главного окна (совпадает с `app.windows[0].label` и capabilities).
pub const MAIN_WINDOW: &str = "main";

/// Запускает приложение. Возвращает ошибку, если окно или среда Tauri не поднялись.
pub fn run() -> Result<(), tauri::Error> {
    let builder = tauri::Builder::default().setup(|app| {
        logging::init(app.handle());
        logging::install_panic_hook();
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            os = std::env::consts::OS,
            "приложение запущено"
        );
        create_main_window(app)?;
        Ok(())
    });
    register_commands(builder).run(tauri::generate_context!())
}

/// Регистрирует обработчики всех команд из [`commands::COMMANDS`] (ADR-0003 п. 4).
/// Отдельная функция — чтобы тест `tests/commands_registered.rs` проверял тот же
/// `generate_handler!` на mock-среде Tauri.
pub fn register_commands<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.invoke_handler(tauri::generate_handler![commands::app_info::app_info])
}

/// Создаёт главное окно из конфигурации (`create: false`) и вешает белый список навигации:
/// интерфейс не может перейти на внешний адрес или открыть новое окно (SHELL-2).
fn create_main_window(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
        .cloned()
        .ok_or("в tauri.conf.json нет описания главного окна")?;

    // devUrl допустим только в debug-сборке (`pnpm tauri dev`).
    let dev_url = if cfg!(debug_assertions) {
        app.config().build.dev_url.clone()
    } else {
        None
    };

    WebviewWindowBuilder::from_config(app.handle(), &config)?
        .on_navigation(move |url| {
            let allowed = navigation::is_allowed(url, dev_url.as_ref());
            if !allowed {
                // Адрес не пишем: он может содержать данные документа (NFR-5).
                tracing::warn!(scheme = url.scheme(), "навигация запрещена");
            }
            allowed
        })
        .on_new_window(|url, _features| {
            tracing::warn!(scheme = url.scheme(), "открытие нового окна запрещено");
            NewWindowResponse::Deny
        })
        .build()?;

    if app.get_webview_window(MAIN_WINDOW).is_none() {
        return Err("главное окно не создано".into());
    }
    Ok(())
}
