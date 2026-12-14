//! Ручная проверка PDF из раскладки (S0-24, приёмка K7: файл открывается в стандартных
//! просмотрщиках Windows и Linux). Пишет PDF синтетического обезличенного договора.
//!
//! ```text
//! cargo run -p rdk-io-pdf --features corpus --example export_corpus -- <путь.pdf> [short|100]
//! ```
//!
//! `short` (по умолчанию) — короткий договор на 1–2 страницы, `100` — договор на 100+ страниц
//! (корпус замера K4). Документы те же, что в прототипе интерфейса.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use rdk_layout::corpus::{SECTIONS_100_PAGES, synthetic_contract};

// Пример — консольная утилита: вывод в stdout ожидаем.
#[allow(clippy::print_stdout)]
fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("использование: export_corpus <путь.pdf> [short|100]");
        return ExitCode::FAILURE;
    };
    let req = match args.next().as_deref() {
        None | Some("short") => synthetic_contract(2, 7),
        Some("100") => synthetic_contract(SECTIONS_100_PAGES, 2026),
        Some(_) => {
            eprintln!("документ: short или 100");
            return ExitCode::FAILURE;
        }
    };
    let result = match rdk_layout::layout(&req) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("раскладка: {e}");
            return ExitCode::FAILURE;
        }
    };
    let pdf = match rdk_io_pdf::export_pdf(&req.geometry, &req.paragraphs, &result.pages) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("экспорт: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::write(&path, &pdf) {
        eprintln!("запись файла: {e}");
        return ExitCode::FAILURE;
    }
    println!("{path}: страниц {}, {} байт", result.pages.len(), pdf.len());
    ExitCode::SUCCESS
}
