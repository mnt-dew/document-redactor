//! Inline-содержимое абзаца (ADR-0006 п. 4): фрагменты текста с марками и атомы.
//! В JSON — объект с явным тегом `t` (`{"t":"text",…}`), без нетегированных enum (ADR-0007 п. 2).

use serde::{Deserialize, Serialize};
use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::ids::{AssetId, CeId, StyleId};
use crate::props::{Emu, RunProps};

/// Вид поля (`w:fldSimple`/`w:fldChar`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    /// Номер страницы (`PAGE`).
    Page,
    /// Число страниц (`NUMPAGES`).
    NumPages,
    /// Прочее: сохраняется код поля и текст результата.
    Other,
}

/// Элемент inline-содержимого.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", deny_unknown_fields)]
pub enum Inline {
    /// Фрагмент текста. Соседние фрагменты с одинаковыми `marks`, `style` и `link` всегда
    /// слиты, пустых фрагментов нет (каноническая форма, [`canonicalize`]).
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "RunProps::is_empty")]
        marks: RunProps,
        /// Стиль символа.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<StyleId>,
        /// Адрес гиперссылки.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<String>,
    },
    /// Ссылка на сноску из `Document.footnotes` (ADR-0006 п. 9).
    #[serde(rename_all = "camelCase")]
    FootnoteRef { id: CeId },
    /// Разрыв строки (Shift+Enter, `w:br`).
    LineBreak,
    /// Разрыв страницы внутри абзаца (`w:br w:type="page"`).
    PageBreak,
    /// Табуляция.
    Tab,
    /// Встроенное изображение.
    #[serde(rename_all = "camelCase")]
    Image {
        asset: AssetId,
        width: Emu,
        height: Emu,
        /// Замещающий текст.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
    },
    /// Поле.
    #[serde(rename_all = "camelCase")]
    Field {
        kind: FieldKind,
        /// Код поля — только для `other` (для `page`/`numPages` он известен).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instruction: Option<String>,
        /// Текст результата, как его показывал исходный документ.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        result: String,
    },
    /// Ссылка на СЕ (ED-10; заполняется с этапа 2).
    #[serde(rename_all = "camelCase")]
    CeRef { id: CeId },
}

impl Inline {
    /// Фрагмент текста без оформления.
    pub fn text(s: impl Into<String>) -> Self {
        Self::Text {
            text: s.into(),
            marks: RunProps::default(),
            style: None,
            link: None,
        }
    }
}

/// Приводит содержимое к канонической форме: убирает пустые фрагменты текста и сливает
/// соседние фрагменты с одинаковым оформлением (ADR-0006 п. 4).
pub fn canonicalize(content: &mut Vec<Inline>) {
    // После склейки на стыке могут оказаться комбинируемые символы («и» + U+0306): чтобы
    // результат остался в NFC (ADR-0006 п. 7), склеенный фрагмент нормализуется, когда он
    // закончен (один раз на фрагмент, а не на каждую склейку).
    fn renorm(last: Option<&mut Inline>) {
        if let Some(Inline::Text { text, .. }) = last
            && !is_nfc(text)
        {
            *text = text.as_str().nfc().collect();
        }
    }
    let mut out: Vec<Inline> = Vec::with_capacity(content.len());
    let mut dirty = false;
    for item in content.drain(..) {
        if let Inline::Text { text, .. } = &item
            && text.is_empty()
        {
            continue;
        }
        if let (Some(prev), Inline::Text { text, .. }) = (out.last_mut(), &item)
            && same_format(prev, &item)
            && let Inline::Text {
                text: prev_text, ..
            } = prev
        {
            prev_text.push_str(text);
            dirty = true;
            continue;
        }
        if dirty {
            renorm(out.last_mut());
            dirty = false;
        }
        out.push(item);
    }
    if dirty {
        renorm(out.last_mut());
    }
    *content = out;
}

/// Два фрагмента текста с одинаковым оформлением (должны быть слиты).
pub(crate) fn same_format(a: &Inline, b: &Inline) -> bool {
    match (a, b) {
        (
            Inline::Text {
                marks: ma,
                style: sa,
                link: la,
                ..
            },
            Inline::Text {
                marks: mb,
                style: sb,
                link: lb,
                ..
            },
        ) => ma == mb && sa == sb && la == lb,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(s: &str) -> Inline {
        Inline::Text {
            text: s.to_owned(),
            marks: RunProps {
                bold: Some(true),
                ..RunProps::default()
            },
            style: None,
            link: None,
        }
    }

    #[test]
    fn tagged_json() {
        let items = vec![
            Inline::text("а"),
            bold("б"),
            Inline::Tab,
            Inline::FootnoteRef {
                id: crate::CeId::parse("00000000-0000-4000-8000-000000000009").unwrap(),
            },
        ];
        let json = serde_json::to_string(&items).unwrap();
        assert_eq!(
            json,
            r#"[{"t":"text","text":"а"},{"t":"text","text":"б","marks":{"b":true}},{"t":"tab"},{"t":"footnoteRef","id":"00000000-0000-4000-8000-000000000009"}]"#
        );
        assert_eq!(serde_json::from_str::<Vec<Inline>>(&json).unwrap(), items);
        assert!(serde_json::from_str::<Inline>(r#"{"t":"text","text":"а","x":1}"#).is_err());
        assert!(serde_json::from_str::<Inline>(r#"{"t":"bold"}"#).is_err());
    }

    #[test]
    fn canonicalize_renormalizes_nfc_after_merge() {
        let mut c = vec![Inline::text("и"), Inline::text("\u{0306}"), Inline::Tab];
        canonicalize(&mut c);
        assert_eq!(c, vec![Inline::text("й"), Inline::Tab]);
    }

    #[test]
    fn canonicalize_merges_and_drops_empty() {
        let mut c = vec![
            Inline::text("Про"),
            Inline::text(""),
            Inline::text("давец"),
            bold("Объект"),
            bold(""),
            Inline::text("."),
            Inline::LineBreak,
            Inline::text("x"),
        ];
        canonicalize(&mut c);
        assert_eq!(
            c,
            vec![
                Inline::text("Продавец"),
                bold("Объект"),
                Inline::text("."),
                Inline::LineBreak,
                Inline::text("x"),
            ]
        );
    }
}
