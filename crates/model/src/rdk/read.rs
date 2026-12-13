//! Чтение `.rdk` (ADR-0007 п. 3–4): только через `SafeZip`, версия — до разбора остального.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::error::{Corruption, JsonProblem, RdkError, RdkWarning};
use super::migrate::{Migrations, migrate};
use super::{
    ASSETS_DIR, Asset, PART_DOCUMENT, PART_META, PART_MIMETYPE, PART_STYLES, RdkFile, RdkRead,
};
use crate::card::DocumentCard;
use crate::container::{Limits, RDK_MIMETYPE, SafeZip};
use crate::document::{Document, FORMAT_VERSION};
use crate::ids::AssetId;
use crate::style::StyleProfile;
use crate::validate::asset_id_valid;

/// SHA-256 в нижнем регистре, 64 шестнадцатеричные цифры.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest {
        // Запись в String не может завершиться ошибкой.
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Только `formatVersion`: остальные поля пропускаются.
#[derive(Deserialize)]
struct Peek {
    #[serde(rename = "formatVersion")]
    format_version: u32,
}

fn problem(e: &serde_json::Error) -> JsonProblem {
    use serde_json::error::Category;
    match e.classify() {
        Category::Eof => JsonProblem::UnexpectedEnd,
        Category::Syntax | Category::Io => JsonProblem::Syntax,
        Category::Data => {
            let m = e.to_string();
            if m.starts_with("unknown field") {
                JsonProblem::UnknownField
            } else if m.starts_with("missing field") {
                JsonProblem::MissingField
            } else {
                JsonProblem::InvalidValue
            }
        }
    }
}

fn json_err(e: &serde_json::Error, part: &str) -> RdkError {
    RdkError::corrupted(Corruption::Json(problem(e)), part)
}

/// Часть: имя, байты, версия, таблица миграций.
struct Raw<'m> {
    part: &'static str,
    bytes: Vec<u8>,
    version: u32,
    steps: &'m [(u32, super::migrate::MigrationStep)],
}

impl Raw<'_> {
    /// Строгая десериализация текущей версии либо миграция старой.
    fn decode<T: DeserializeOwned>(&self) -> Result<T, RdkError> {
        if self.version == FORMAT_VERSION {
            return serde_json::from_slice(&self.bytes).map_err(|e| json_err(&e, self.part));
        }
        let mut value: Value =
            serde_json::from_slice(&self.bytes).map_err(|e| json_err(&e, self.part))?;
        migrate(&mut value, self.version, self.steps, self.part)?;
        serde_json::from_value(value).map_err(|e| json_err(&e, self.part))
    }
}

/// Читает `.rdk` с рабочей таблицей миграций ([`Migrations::CURRENT`]).
///
/// # Errors
/// `Container` — лимиты и структура ZIP (`limits_exceeded`, `corrupted`); `Corrupted` — нет
/// обязательной части, посторонняя запись, неверный JSON, лишнее поле, разные версии частей,
/// несовпадение SHA-256 вложения; `NewerFormat` — файл создан более новой версией; `Invalid`
/// — не прошёл `validate()`.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<RdkRead, RdkError> {
    read_with(bytes, limits, &Migrations::CURRENT)
}

/// То же, с явной таблицей миграций (тесты механизма миграций).
///
/// # Errors
/// Как у [`read`].
pub fn read_with(
    bytes: &[u8],
    limits: &Limits,
    migrations: &Migrations<'_>,
) -> Result<RdkRead, RdkError> {
    let mut zip = SafeZip::open(bytes, limits)?;

    // Состав контейнера (ADR-0007 п. 1, 4).
    let entries: Vec<_> = zip.entries().collect();
    if entries.first().map(|e| e.name.as_str()) != Some(PART_MIMETYPE) {
        return Err(RdkError::corrupted(Corruption::BadMimetype, PART_MIMETYPE));
    }
    let mut asset_names = Vec::new();
    for e in &entries {
        let n = e.name.as_str();
        if e.is_dir {
            return Err(RdkError::corrupted(Corruption::UnexpectedEntry, n));
        }
        if let Some(id) = n.strip_prefix(ASSETS_DIR) {
            asset_names.push((n.to_owned(), id.to_owned()));
        } else if ![PART_MIMETYPE, PART_DOCUMENT, PART_META, PART_STYLES].contains(&n) {
            return Err(RdkError::corrupted(Corruption::UnexpectedEntry, n));
        }
    }
    if zip.read(PART_MIMETYPE)? != RDK_MIMETYPE.as_bytes() {
        return Err(RdkError::corrupted(Corruption::BadMimetype, PART_MIMETYPE));
    }

    // Версии трёх JSON — до разбора остального.
    let mut raws = Vec::with_capacity(3);
    for (part, steps) in [
        (PART_DOCUMENT, migrations.document),
        (PART_META, migrations.meta),
        (PART_STYLES, migrations.styles),
    ] {
        let data = zip.read_structured(part)?;
        let peek: Peek = serde_json::from_slice(&data).map_err(|e| json_err(&e, part))?;
        raws.push(Raw {
            part,
            bytes: data,
            version: peek.format_version,
            steps,
        });
    }
    if let Some(found) = raws.iter().map(|r| r.version).max()
        && found > FORMAT_VERSION
    {
        return Err(RdkError::NewerFormat {
            found,
            supported: FORMAT_VERSION,
        });
    }
    if raws.iter().any(|r| r.version != raws[0].version) {
        return Err(RdkError::Corrupted {
            reason: Corruption::VersionMismatch,
            part: None,
        });
    }
    let [doc, meta, styles] = &raws[..] else {
        return Err(RdkError::Internal);
    };
    let document: Document = doc.decode()?;
    let card: DocumentCard = meta.decode()?;
    let profile: StyleProfile = styles.decode()?;

    // Вложения: имя — SHA-256 содержимого.
    let mut assets: BTreeMap<AssetId, Asset> = BTreeMap::new();
    for (entry, id) in asset_names {
        let id = AssetId::new(id);
        if !asset_id_valid(&id) {
            return Err(RdkError::corrupted(Corruption::AssetNameInvalid, &entry));
        }
        let data = zip.read(&entry)?;
        let hash_ok = id
            .as_str()
            .split_once('.')
            .is_some_and(|(h, _)| h == sha256_hex(&data));
        if !hash_ok {
            return Err(RdkError::corrupted(Corruption::AssetHashMismatch, &entry));
        }
        assets.insert(id, Asset::new(data));
    }

    let mut file = RdkFile {
        document,
        card,
        styles: profile,
        assets,
    };
    file.validate()?;

    // Вложения без ссылок отбрасываются, ссылки на отсутствующие — предупреждение.
    let referenced: std::collections::BTreeSet<AssetId> =
        file.referenced_assets().into_iter().cloned().collect();
    let mut warnings = Vec::new();
    let unreferenced: Vec<AssetId> = file
        .assets
        .keys()
        .filter(|k| !referenced.contains(*k))
        .cloned()
        .collect();
    for id in unreferenced {
        file.assets.remove(&id);
        warnings.push(RdkWarning::AssetUnreferenced(id));
    }
    for id in &referenced {
        if !file.assets.contains_key(id) {
            warnings.push(RdkWarning::AssetMissing(id.clone()));
        }
    }
    Ok(RdkRead { file, warnings })
}
