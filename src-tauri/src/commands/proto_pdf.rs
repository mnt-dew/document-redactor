//! Команда прототипа P-1 `proto_export_pdf` (S0-24; RISK-1, IO-8; ADR-0001): экспорт
//! открытого сеанса раскладки в PDF (`rdk_io_pdf::export_pdf`) и запись файла в каталог
//! данных приложения (подкаталог `proto-pdf`). Путь к файлу команда не принимает (SHELL-1):
//! имя файла — идентификатор сеанса, выданный ядром.
//!
//! Команда собирается только с feature `proto` (`pnpm tauri dev`); тип ответа — всегда
//! (входит в сгенерированный контракт TS).

use serde::Serialize;

#[cfg(feature = "proto")]
use std::path::{Path, PathBuf};

#[cfg(feature = "proto")]
use super::proto_layout::{ProtoSessions, SessionsState, join_error, layout_error};
#[cfg(feature = "proto")]
use crate::{CoreError, ErrorCode};

/// Результат экспорта в PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoPdfExport {
    /// Полный путь к записанному файлу в каталоге данных приложения.
    pub path: String,
    pub page_count: u32,
    pub size_bytes: u32,
}

/// Подкаталог каталога данных приложения для PDF прототипа.
#[cfg(feature = "proto")]
pub const PDF_DIR: &str = "proto-pdf";

/// Ошибка экспорта → ошибка команды (без подробностей и текста документа, NFR-5).
#[cfg(feature = "proto")]
fn pdf_error(e: rdk_io_pdf::PdfError) -> CoreError {
    match e {
        rdk_io_pdf::PdfError::Layout(l) => layout_error(l),
        rdk_io_pdf::PdfError::Font(_) => {
            CoreError::new(ErrorCode::Font, "Ошибка встраивания шрифта в PDF")
        }
        rdk_io_pdf::PdfError::Mismatch(_) => {
            CoreError::new(ErrorCode::Internal, "Не удалось сформировать PDF")
        }
    }
}

/// Имя файла по идентификатору сеанса: только `[a-z0-9-]` (идентификаторы выдаёт ядро,
/// проверка — на случай их изменения).
#[cfg(feature = "proto")]
fn file_name(session_id: &str) -> Result<String, CoreError> {
    if session_id.is_empty()
        || !session_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(CoreError::invalid_argument(
            "Неверный идентификатор сеанса раскладки",
        ));
    }
    Ok(format!("{session_id}.pdf"))
}

/// Экспорт сеанса в PDF и запись в каталог `dir` (тело команды без Tauri — для тестов).
#[cfg(feature = "proto")]
pub fn export(
    sessions: &ProtoSessions,
    session_id: &str,
    dir: &Path,
) -> Result<ProtoPdfExport, CoreError> {
    // Имя файла — до тяжёлой работы: неверный идентификатор отклоняется сразу.
    let name = file_name(session_id)?;
    // Под замком реестра — только копия данных сеанса; экспорт идёт без замка, чтобы не
    // задерживать правки (`proto_layout_update`) других окон и сеансов.
    let (geometry, paragraphs, pages) = sessions.with_session(session_id, |s| {
        (
            s.geometry(),
            s.paragraphs().cloned().collect::<Vec<_>>(),
            s.pages().to_vec(),
        )
    })?;
    let bytes = rdk_io_pdf::export_pdf(&geometry, &paragraphs, &pages).map_err(pdf_error)?;
    let io_error = |_| CoreError::new(ErrorCode::Io, "Не удалось записать файл PDF");
    std::fs::create_dir_all(dir).map_err(io_error)?;
    let path: PathBuf = dir.join(&name);
    // Запись во временный файл того же каталога и переименование: открытый в просмотрщике
    // прежний файл не остаётся недописанным, при ошибке записи он не портится.
    let tmp: PathBuf = dir.join(format!("{name}.tmp"));
    let written = std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(io_error(e));
    }
    Ok(ProtoPdfExport {
        path: path.to_string_lossy().into_owned(),
        page_count: u32::try_from(pages.len()).unwrap_or(u32::MAX),
        size_bytes: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
    })
}

/// Экспорт открытого сеанса раскладки в PDF. Работа тяжёлая (подмножества шрифтов, сотни
/// страниц) — в пуле блокирующих задач.
#[cfg(feature = "proto")]
#[tauri::command]
pub async fn proto_export_pdf<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    sessions: tauri::State<'_, SessionsState>,
    session_id: String,
) -> Result<ProtoPdfExport, CoreError> {
    use tauri::Manager;
    let result = async {
        let dir = app
            .path()
            .app_data_dir()
            .map_err(|_| CoreError::new(ErrorCode::Io, "Нет каталога данных приложения"))?
            .join(PDF_DIR);
        let sessions = std::sync::Arc::clone(&sessions);
        tauri::async_runtime::spawn_blocking(move || export(&sessions, &session_id, &dir))
            .await
            .unwrap_or_else(|_| Err(join_error()))
    }
    .await;
    super::traced("proto_export_pdf", result)
}

#[cfg(test)]
#[cfg(feature = "proto")]
mod tests {
    use super::*;
    use crate::commands::proto_layout::{ProtoDocument, open};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rdk-proto-pdf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn exports_open_session_to_file() {
        let sessions = ProtoSessions::default();
        let doc = open(&sessions, ProtoDocument::ContractShort).unwrap();
        let dir = temp_dir("ok");
        let out = export(&sessions, &doc.session_id, &dir).unwrap();
        let bytes = std::fs::read(&out.path).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.7"));
        assert_eq!(out.size_bytes as usize, bytes.len());
        assert_eq!(out.page_count as usize, doc.layout.pages.len());
        assert!(out.path.ends_with(&format!("{}.pdf", doc.session_id)));
        // Повторный экспорт заменяет файл; временных файлов не остаётся.
        let again = export(&sessions, &doc.session_id, &dir).unwrap();
        assert_eq!(again.path, out.path);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_session_is_error() {
        let sessions = ProtoSessions::default();
        let dir = temp_dir("bad");
        assert_eq!(
            export(&sessions, "layout-1", &dir).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            export(&sessions, "", &dir).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        // Путь вместо идентификатора не принимается.
        assert!(file_name("../x").is_err());
        assert!(file_name("C:\\x").is_err());
        assert!(!dir.exists());
    }
}
