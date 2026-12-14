//! Миграции формата `.rdk` (ADR-0007 п. 3): цепочка `vN → vN+1` над `serde_json::Value`
//! до строгой десериализации. Правило для reviewer: любое изменение типов модели, меняющее
//! JSON, требует шага миграции и фикстуры старой версии.

use serde_json::Value;

use super::error::{Corruption, RdkError};
use crate::document::FORMAT_VERSION;

/// Миграция не смогла преобразовать данные.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationError;

/// Шаг миграции: преобразует JSON версии `from` в JSON версии `from + 1` (поле
/// `formatVersion` обновляет сам механизм).
pub type MigrationStep = fn(&mut Value) -> Result<(), MigrationError>;

/// Таблицы миграций трёх JSON-частей: пары `(from, шаг)`.
#[derive(Debug, Clone, Copy)]
pub struct Migrations<'a> {
    /// `document.json`.
    pub document: &'a [(u32, MigrationStep)],
    /// `meta.json`.
    pub meta: &'a [(u32, MigrationStep)],
    /// `styles.json`.
    pub styles: &'a [(u32, MigrationStep)],
}

impl Migrations<'static> {
    /// Рабочая таблица: версия 1 — первая версия формата, миграций пока нет. Новая версия
    /// добавляет сюда шаг `(1, …)` для каждой изменившейся части (и фикстуру в `tests/`).
    pub const CURRENT: Self = Self {
        document: &[],
        meta: &[],
        styles: &[],
    };
}

/// Доводит `value` версии `from` до [`FORMAT_VERSION`].
pub(crate) fn migrate(
    value: &mut Value,
    from: u32,
    steps: &[(u32, MigrationStep)],
    part: &str,
) -> Result<(), RdkError> {
    let mut v = from;
    while v < FORMAT_VERSION {
        let Some((_, step)) = steps.iter().find(|(f, _)| *f == v) else {
            return Err(RdkError::corrupted(Corruption::UnsupportedVersion, part));
        };
        step(value)
            .map_err(|MigrationError| RdkError::corrupted(Corruption::MigrationFailed, part))?;
        v += 1;
        match value.as_object_mut() {
            Some(o) => {
                o.insert("formatVersion".to_owned(), Value::from(v));
            }
            None => return Err(RdkError::corrupted(Corruption::MigrationFailed, part)),
        }
    }
    Ok(())
}
