//! Идентификаторы модели: UUID СЕ (MODEL-2), ссылки на стили, колонтитулы и вложения,
//! источник новых UUID `IdSource` (ADR-0006 п. 8).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// Постоянный идентификатор СЕ (MODEL-2): UUID v4, строковая форма — нижний регистр
/// с дефисами (ADR-0006 п. 8). При чтении другие записи UUID (верхний регистр, без дефисов,
/// в фигурных скобках) не принимаются: форма `document.json` каноническая (ADR-0007 п. 2).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(type = "string"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CeId(Uuid);

impl CeId {
    /// Разбор канонической строки; `None`, если строка не UUID или записана не канонически.
    pub fn parse(s: &str) -> Option<Self> {
        let id = Uuid::try_parse(s).ok()?;
        // Nil UUID недопустим; версии кроме v4 допустимы: UUID могут прийти из закладок
        // DOCX (ADR-0006 п. 8).
        if id.is_nil() {
            return None;
        }
        let canonical = id.hyphenated().to_string();
        (canonical == s).then_some(Self(id))
    }

    /// UUID как есть.
    pub const fn as_uuid(&self) -> &Uuid {
        &self.0
    }

    /// Идентификатор из готового UUID (например, восстановленного из закладки DOCX).
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }
}

impl fmt::Display for CeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.hyphenated(), f)
    }
}

impl Serialize for CeId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut buf = Uuid::encode_buffer();
        s.serialize_str(self.0.hyphenated().encode_lower(&mut buf))
    }
}

impl<'de> Deserialize<'de> for CeId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        Self::parse(&s).ok_or_else(|| {
            serde::de::Error::custom(
                "идентификатор СЕ — UUID в нижнем регистре с дефисами (ADR-0006 п. 8)",
            )
        })
    }
}

macro_rules! string_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[cfg_attr(feature = "ts", derive(ts_rs::TS))]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name(pub String);

        impl $name {
            /// Идентификатор из строки.
            pub fn new(s: impl Into<String>) -> Self {
                Self(s.into())
            }

            /// Строковая форма.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

string_id!(
    /// Идентификатор стиля профиля оформления (`StyleProfile.styles`, ADR-0006 п. 5).
    StyleId
);
string_id!(
    /// Идентификатор колонтитула в `Document.headers_footers` (ADR-0006 п. 10).
    HfId
);
string_id!(
    /// Идентификатор вложения: имя файла в `assets/` контейнера `.rdk`
    /// (`<sha256>.<ext>`, ADR-0007 п. 1).
    AssetId
);

/// Источник новых UUID СЕ (ADR-0006 п. 8). В приложении — [`RandomIds`], в тестах —
/// детерминированный [`SeqIds`].
pub trait IdSource {
    /// Следующий идентификатор.
    fn next_id(&mut self) -> CeId;
}

/// Случайные UUID v4.
#[derive(Debug, Default, Clone, Copy)]
pub struct RandomIds;

impl IdSource for RandomIds {
    fn next_id(&mut self) -> CeId {
        CeId(Uuid::new_v4())
    }
}

/// Последовательные UUID для тестов: `00000000-0000-4000-8000-000000000001`, `…002` и т.д.
/// (форма UUID v4: версия 4, вариант RFC 4122; ADR-0006 п. 8).
#[derive(Debug, Clone)]
pub struct SeqIds {
    next: u64,
}

impl SeqIds {
    /// Нумерация с 1.
    pub const fn new() -> Self {
        Self { next: 1 }
    }

    /// Нумерация с заданного числа.
    pub const fn starting_at(next: u64) -> Self {
        Self { next }
    }
}

impl Default for SeqIds {
    fn default() -> Self {
        Self::new()
    }
}

impl IdSource for SeqIds {
    fn next_id(&mut self) -> CeId {
        // Последние 48 бит — номер; старшие биты заданы так, чтобы UUID был формы v4.
        // Номер 0 (nil UUID) и переполнение 48 бит — ошибка тестовой оснастки: паника, а не
        // молчаливый повтор идентификаторов.
        #[allow(clippy::panic)]
        let (n, next) = match self.next.checked_add(1) {
            Some(next) if (1..=0xFFFF_FFFF_FFFF).contains(&self.next) => (self.next, next),
            _ => panic!("SeqIds: номер вне 1..=2^48-1"),
        };
        self.next = next;
        CeId(Uuid::from_u128(0x4000_8000_0000_0000_0000 | u128::from(n)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seq_ids_are_v4_shaped() {
        let mut ids = SeqIds::new();
        let a = ids.next_id();
        let b = ids.next_id();
        assert_eq!(a.to_string(), "00000000-0000-4000-8000-000000000001");
        assert_eq!(b.to_string(), "00000000-0000-4000-8000-000000000002");
        assert_eq!(a.as_uuid().get_version_num(), 4);
        let mut ids = SeqIds::starting_at(10);
        assert_eq!(
            ids.next_id().to_string(),
            "00000000-0000-4000-8000-00000000000a"
        );
    }

    #[test]
    #[should_panic(expected = "SeqIds")]
    fn seq_ids_overflow_panics() {
        let mut ids = SeqIds::starting_at(0xFFFF_FFFF_FFFF);
        let _ = ids.next_id();
        let _ = ids.next_id();
    }

    #[test]
    fn nil_uuid_is_rejected_other_versions_ok() {
        assert!(CeId::parse("00000000-0000-0000-0000-000000000000").is_none());
        assert!(CeId::parse("00000000-0000-1000-8000-000000000001").is_some());
    }

    #[test]
    fn random_ids_are_v4_and_distinct() {
        let mut ids = RandomIds;
        let a = ids.next_id();
        let b = ids.next_id();
        assert_ne!(a, b);
        assert_eq!(a.as_uuid().get_version_num(), 4);
    }

    #[test]
    fn ce_id_serde_is_canonical() {
        let id = SeqIds::starting_at(0xab).next_id();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"00000000-0000-4000-8000-0000000000ab\"");
        assert_eq!(serde_json::from_str::<CeId>(&json).unwrap(), id);
        for bad in [
            "\"00000000-0000-4000-8000-0000000000AB\"",
            "\"000000000000400080000000000000ab\"",
            "\"{00000000-0000-4000-8000-0000000000ab}\"",
            "\"не uuid\"",
            "17",
        ] {
            assert!(serde_json::from_str::<CeId>(bad).is_err(), "{bad}");
        }
    }
}
