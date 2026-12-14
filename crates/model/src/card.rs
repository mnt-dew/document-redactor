//! Карточка документа — `meta.json` (MODEL-7; план этапа 1, раздел 3.3).

use serde::{Deserialize, Serialize};

use crate::ce::DocRef;
use crate::document::FORMAT_VERSION;
use crate::ids::CeId;

/// Вид документа.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DocKind {
    Dogovor,
    DopSoglashenie,
    Polozhenie,
    Reglament,
    Instrukciya,
    Pravila,
    Poryadok,
    Prikaz,
    Rasporyazhenie,
    Reshenie,
    Protokol,
    Ustav,
    #[default]
    Other,
}

/// Статус документа.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DocStatus {
    /// Проект.
    #[default]
    Draft,
    /// Подписан.
    Signed,
    /// Утратил силу.
    Repealed,
}

/// Связи документа.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardLinks {
    /// Что изменяет.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amends: Vec<DocRef>,
    /// Чем изменён.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amended_by: Vec<DocRef>,
    /// На что ссылается.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refers_to: Vec<DocRef>,
}

impl CardLinks {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Сторона: физическое лицо, организация или не определено.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartyKind {
    Person,
    Organization,
    #[default]
    Unknown,
}

/// Сторона, извлечённая из текста (PARSE-4). До этапа 5 хранится в карточке, а не
/// в справочнике (план этапа 1, раздел 8 п. 2). Поля пустые, если не найдены.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PartyExtract {
    /// Роль: «Продавец», «Покупатель».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub kind: PartyKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub representative: Option<String>,
    /// Основание полномочий представителя.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// Документ, удостоверяющий личность (серия, номер, кем и когда выдан).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_document: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ogrn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kpp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// СЕ, откуда извлечено (преамбула, реквизиты).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<CeId>,
}

/// Карточка документа (MODEL-7). Даты — ISO `yyyy-mm-dd`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentCard {
    pub format_version: u32,
    pub kind: DocKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub title: String,
    /// Место составления.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parties: Vec<PartyExtract>,
    pub status: DocStatus,
    /// Дата вступления в силу.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_force_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responsible: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Срок действия.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    #[serde(default, skip_serializing_if = "CardLinks::is_empty")]
    pub links: CardLinks,
}

impl DocumentCard {
    /// Пустая карточка текущей версии формата.
    pub fn new(kind: DocKind, title: impl Into<String>) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            kind,
            number: None,
            date: None,
            title: title.into(),
            place: None,
            parties: Vec::new(),
            status: DocStatus::Draft,
            in_force_from: None,
            responsible: None,
            tags: Vec::new(),
            valid_until: None,
            links: CardLinks::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_json() {
        let c = DocumentCard::new(DocKind::DopSoglashenie, "Дополнительное соглашение № 1");
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(
            json,
            r#"{"formatVersion":1,"kind":"dopSoglashenie","title":"Дополнительное соглашение № 1","status":"draft"}"#
        );
        assert_eq!(serde_json::from_str::<DocumentCard>(&json).unwrap(), c);
    }
}
