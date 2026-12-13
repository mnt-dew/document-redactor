//! Формат файла `.rdk` (S1-08; MODEL-7, MODEL-8, NFR-3; ADR-0007).
//!
//! `.rdk` — ZIP: `mimetype` (без сжатия, первая запись), `document.json`, `meta.json`,
//! `styles.json`, `assets/<sha256>.<ext>`. JSON — канонический (UTF-8, без пробелов, поля в
//! порядке объявления структур, словари отсортированы): одна и та же модель всегда даёт одни
//! и те же байты ([`write`]).
//!
//! Чтение ([`read`]) идёт через `container::SafeZip` с лимитами ADR-0005: сначала разбирается
//! только `formatVersion`; текущая версия — строгая десериализация (`deny_unknown_fields`),
//! старая — цепочка миграций ([`Migrations`]), новая — ошибка `newer_format`; затем
//! [`RdkFile::validate`]. Файлов не касается: байты принимает и отдаёт вызывающий
//! (`rdk-storage::file`, ADR-0009). Логов нет, сообщения об ошибках без текста документа.

mod error;
mod migrate;
mod read;
mod write;

use std::collections::{BTreeMap, BTreeSet};

use crate::card::DocumentCard;
use crate::document::{Document, FORMAT_VERSION};
use crate::ids::AssetId;
use crate::inline::Inline;
use crate::style::StyleProfile;

pub use error::{Corruption, JsonProblem, MAX_VIOLATIONS, RdkError, RdkWarning, Violations};
pub use migrate::{MigrationError, MigrationStep, Migrations};
pub use read::{read, read_with};
pub use write::{write, write_with};

/// Вложение: содержимое файла. Имя в `assets/` — [`AssetId`] — это SHA-256 содержимого и
/// расширение (ADR-0007 п. 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// Содержимое файла.
    pub bytes: Vec<u8>,
}

impl Asset {
    /// Вложение из байтов.
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }
}

/// Идентификатор вложения для содержимого `bytes` и расширения `ext`: `<sha256>.<ext>`.
/// Расширение — 1–5 символов `[a-z0-9]`, иначе `None`.
pub fn asset_id_for(bytes: &[u8], ext: &str) -> Option<AssetId> {
    let id = AssetId::new(format!("{}.{ext}", read::sha256_hex(bytes)));
    crate::validate::asset_id_valid(&id).then_some(id)
}

/// Содержимое `.rdk` в памяти (план этапа 1, раздел 3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RdkFile {
    /// `document.json`.
    pub document: Document,
    /// `meta.json`.
    pub card: DocumentCard,
    /// `styles.json`.
    pub styles: StyleProfile,
    /// `assets/`.
    pub assets: BTreeMap<AssetId, Asset>,
}

impl RdkFile {
    /// Проверка всех частей: инварианты дерева, карточки и профиля, ссылки на стили, версия
    /// формата (ADR-0007 п. 3.5). Содержимое вложений здесь не проверяется (хэш — в
    /// [`read`] и [`write`]).
    ///
    /// # Errors
    /// `RdkError::Invalid` — первая часть, не прошедшая проверку.
    pub fn validate(&self) -> Result<(), RdkError> {
        self.check().map_err(RdkError::Invalid)
    }

    pub(crate) fn check(&self) -> Result<(), Violations> {
        let version_ok = |v: u32| v == FORMAT_VERSION;
        let bad_version = |part| {
            Violations::new(
                part,
                vec![crate::validate::Invariant {
                    rule: crate::validate::Rule::FormatVersionInvalid,
                    ce: None,
                }],
            )
        };
        if !version_ok(self.document.format_version) {
            return Err(bad_version("document.json"));
        }
        if !version_ok(self.card.format_version) {
            return Err(bad_version("meta.json"));
        }
        if !version_ok(self.styles.format_version) {
            return Err(bad_version("styles.json"));
        }
        self.document
            .validate()
            .map_err(|e| Violations::new("document.json", e))?;
        self.document
            .validate_styles(&self.styles)
            .map_err(|e| Violations::new("document.json", e))?;
        self.card
            .validate()
            .map_err(|e| Violations::new("meta.json", e))?;
        self.styles
            .validate()
            .map_err(|e| Violations::new("styles.json", e))
    }

    /// Вложения, на которые ссылается документ (изображения в тексте, сносках и колонтитулах).
    pub fn referenced_assets(&self) -> BTreeSet<&AssetId> {
        let mut out = BTreeSet::new();
        self.document.walk(&mut |ce, _| {
            for inl in ce.heading.iter().chain(ce.content.iter()).flatten() {
                if let Inline::Image { asset, .. } = inl {
                    out.insert(asset);
                }
            }
        });
        out
    }
}

/// Результат чтения: файл и предупреждения (ADR-0007 п. 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RdkRead {
    /// Прочитанный и проверенный файл (без неиспользуемых вложений).
    pub file: RdkFile,
    /// Предупреждения: порядок детерминирован (сначала `assetUnreferenced`, затем
    /// `assetMissing`, внутри — по возрастанию имени).
    pub warnings: Vec<RdkWarning>,
}

pub(crate) const PART_MIMETYPE: &str = "mimetype";
pub(crate) const PART_DOCUMENT: &str = "document.json";
pub(crate) const PART_META: &str = "meta.json";
pub(crate) const PART_STYLES: &str = "styles.json";
pub(crate) const ASSETS_DIR: &str = "assets/";
