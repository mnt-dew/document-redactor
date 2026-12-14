//! Ошибка, которую команды ядра возвращают интерфейсу (ADR-0003 п. 4).
//!
//! `message` пишется по-русски для пользователя и не содержит текста документа,
//! путей к файлам и персональных данных (NFR-5).

use serde::Serialize;

/// Код ошибки для интерфейса.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidArgument,
    NotFound,
    Io,
    Font,
    Layout,
    Internal,
}

/// Ошибка команды ядра: `{ code, message }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[error("{message}")]
pub struct CoreError {
    pub code: ErrorCode,
    /// По-русски, для пользователя; без текста документа, путей и персональных данных (NFR-5).
    pub message: String,
}

impl CoreError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Аргумент команды не прошёл проверку в ядре (SHELL-1).
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, message)
    }

    pub fn internal() -> Self {
        Self::new(ErrorCode::Internal, "Внутренняя ошибка приложения")
    }
}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        // Сообщение std::io::Error может содержать путь — в интерфейс его не передаём.
        // Журналирование — в слое команд (commands::traced), только код ошибки.
        match e.kind() {
            std::io::ErrorKind::NotFound => Self::new(ErrorCode::NotFound, "Файл не найден"),
            _ => Self::new(ErrorCode::Io, "Ошибка чтения или записи файла"),
        }
    }
}

impl From<tauri::Error> for CoreError {
    fn from(_: tauri::Error) -> Self {
        Self::internal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_as_code_and_message() {
        let e = CoreError::invalid_argument("Неверный аргумент");
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "code": "invalid_argument", "message": "Неверный аргумент" })
        );
    }

    #[test]
    fn all_codes_match_contract() {
        // Контракт из плана этапа 0, раздел 3.
        let codes = [
            (ErrorCode::InvalidArgument, "invalid_argument"),
            (ErrorCode::NotFound, "not_found"),
            (ErrorCode::Io, "io"),
            (ErrorCode::Font, "font"),
            (ErrorCode::Layout, "layout"),
            (ErrorCode::Internal, "internal"),
        ];
        for (code, name) in codes {
            assert_eq!(serde_json::to_value(code).unwrap(), serde_json::json!(name));
        }
    }

    #[test]
    fn io_error_does_not_leak_path() {
        let io = std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "C:\\Users\\Иванов\\Договор.docx",
        );
        let e = CoreError::from(io);
        assert_eq!(e.code, ErrorCode::Io);
        assert!(!e.message.contains("Иванов"));
        assert!(!e.message.contains("docx"));

        let nf = CoreError::from(std::io::Error::new(std::io::ErrorKind::NotFound, "secret"));
        assert_eq!(nf.code, ErrorCode::NotFound);
        assert!(!nf.message.contains("secret"));
    }
}
