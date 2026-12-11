//! Точка входа приложения «Редакция».
#![forbid(unsafe_code)]
// В релизной сборке Windows не открывает консольное окно.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    match redakcia_app::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => {
            // Текст ошибки не пишем: в нём могут оказаться пути и данные (NFR-5).
            tracing::error!("приложение завершилось с ошибкой запуска оболочки");
            std::process::ExitCode::FAILURE
        }
    }
}
