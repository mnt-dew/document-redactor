//! Запись `.rdk` (ADR-0007 п. 1, 2, 5): детерминированная, до записи на диск проверяет то
//! же, что проверит чтение (NFR-3: нельзя сохранить файл, который потом не откроется).

use serde::Serialize;

use super::error::RdkError;
use super::read::sha256_hex;
use super::{ASSETS_DIR, PART_DOCUMENT, PART_META, PART_MIMETYPE, PART_STYLES, RdkFile};
use crate::container::{self, Limits, Method, WriteEntry};
use crate::validate::asset_id_valid;

/// Канонический JSON: UTF-8, без пробелов, поля в порядке объявления, словари отсортированы
/// (`BTreeMap`), значения по умолчанию опущены правилами `serde` самих типов.
fn canonical<T: Serialize>(v: &T) -> Result<Vec<u8>, RdkError> {
    serde_json::to_vec(v).map_err(|_| RdkError::Internal)
}

/// Пишет `.rdk` в память с лимитами по умолчанию (`Limits::default()`).
///
/// Вложения без ссылок из документа не записываются (как и при чтении они отбрасываются):
/// так запись канонична, а `read(write(x)) == x` для любого `x`, у которого нет вложений без
/// ссылок. Ссылки на отсутствующие вложения допустимы (при чтении — предупреждение).
///
/// # Errors
/// `InvalidModel` — модель не проходит `validate()`; `AssetMismatch` — имя вложения не
/// соответствует SHA-256 его содержимого; `Container(LimitsExceeded)` — файл не пройдёт
/// чтение с теми же лимитами; `Internal` — сбой сериализации.
pub fn write(file: &RdkFile) -> Result<Vec<u8>, RdkError> {
    write_with(file, &Limits::default())
}

/// То же, с явными лимитами.
///
/// # Errors
/// Как у [`write`].
pub fn write_with(file: &RdkFile, limits: &Limits) -> Result<Vec<u8>, RdkError> {
    file.check().map_err(RdkError::InvalidModel)?;
    for (id, asset) in &file.assets {
        let name_ok = asset_id_valid(id)
            && id
                .as_str()
                .split_once('.')
                .is_some_and(|(hash, _)| hash == sha256_hex(&asset.bytes));
        if !name_ok {
            return Err(RdkError::AssetMismatch);
        }
    }
    let document = canonical(&file.document)?;
    let meta = canonical(&file.card)?;
    let styles = canonical(&file.styles)?;
    // Только вложения, на которые ссылается документ; BTreeMap отсортирован по имени, поэтому
    // порядок записей фиксирован.
    let referenced = file.referenced_assets();
    let kept: Vec<(String, &[u8])> = file
        .assets
        .iter()
        .filter(|(id, _)| referenced.contains(id))
        .map(|(id, a)| (format!("{ASSETS_DIR}{}", id.as_str()), a.bytes.as_slice()))
        .collect();

    let mut entries = vec![
        WriteEntry {
            name: PART_MIMETYPE,
            data: container::RDK_MIMETYPE.as_bytes(),
            method: Method::Stored,
        },
        WriteEntry {
            name: PART_DOCUMENT,
            data: &document,
            method: Method::Deflated,
        },
        WriteEntry {
            name: PART_META,
            data: &meta,
            method: Method::Deflated,
        },
        WriteEntry {
            name: PART_STYLES,
            data: &styles,
            method: Method::Deflated,
        },
    ];
    for (name, data) in &kept {
        entries.push(WriteEntry {
            name,
            data,
            method: Method::Deflated,
        });
    }
    Ok(container::write(&entries, limits)?)
}
