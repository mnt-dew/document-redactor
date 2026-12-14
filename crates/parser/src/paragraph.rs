//! Номер в начале содержимого абзаца: вырезание без потерь (S1-15).
//!
//! Содержимое абзаца — фрагменты с оформлением ([`Inline`]). Для разбора оно сводится к строке:
//! текст как есть, `Tab` — табуляция, `LineBreak` — перевод строки, цифры надстрочного
//! фрагмента — Unicode-надстрочные («5» + надстрочная «1» → «5¹»), любой другой элемент —
//! `U+FFFC` (на нём разбор останавливается). Соответствие «один символ — один символ» позволяет
//! вырезать номер из фрагментов, не теряя оформления: `removed` + `rest` = исходное содержимое.

use rdk_model::{Inline, VertAlign, canonicalize};

use crate::numbers::{HEAD_CHARS, ParsedNumber, split_number};

const SUPERSCRIPT: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

/// Результат [`split_paragraph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitParagraph {
    /// Номер, если он есть.
    pub number: Option<ParsedNumber>,
    /// Кандидат с пониженным доверием ([`ParsedNumber::low_confidence`]): из текста не вырезан.
    pub candidate: Option<ParsedNumber>,
    /// Вырезанное начало (номер, слово, пробелы, табуляция) с исходным оформлением; пусто без номера.
    pub removed: Vec<Inline>,
    /// Остальное содержимое; без номера — всё содержимое.
    pub rest: Vec<Inline>,
}

/// Строка для разбора: не больше [`HEAD_CHARS`] + 2 символов (на один больше, чем смотрит `Scan`: так видно, что начало обрезано) начала содержимого.
fn head_view(content: &[Inline]) -> String {
    let mut view = String::new();
    let mut n = 0usize;
    'outer: for inl in content {
        match inl {
            Inline::Text { text, marks, .. } => {
                let sup = marks.vert_align == Some(VertAlign::Superscript)
                    && !text.is_empty()
                    && text.chars().all(|c| c.is_ascii_digit());
                for c in text.chars() {
                    if n > HEAD_CHARS + 1 {
                        break 'outer;
                    }
                    view.push(if sup {
                        c.to_digit(10)
                            .and_then(|d| SUPERSCRIPT.get(d as usize).copied())
                            .unwrap_or(c)
                    } else {
                        c
                    });
                    n += 1;
                }
            }
            Inline::Tab => {
                view.push('\t');
                n += 1;
            }
            Inline::LineBreak => {
                view.push('\n');
                n += 1;
            }
            _ => {
                view.push('\u{FFFC}');
                break;
            }
        }
        if n > HEAD_CHARS + 1 {
            break;
        }
    }
    view
}

/// Отделяет номер, набранный вручную, от начала содержимого абзаца.
pub fn split_paragraph(content: &[Inline]) -> SplitParagraph {
    let view = head_view(content);
    let (sp, candidate) = match split_number(&view) {
        Some(s) if s.number.low_confidence => (None, Some(s.number)),
        Some(s) => (Some(s), None),
        None => (None, None),
    };
    let Some(sp) = sp else {
        return SplitParagraph {
            number: None,
            candidate,
            removed: Vec::new(),
            rest: content.to_vec(),
        };
    };
    let number = sp.number;
    let (removed, rest) = cut_prefix(content, number.raw.chars().count());
    SplitParagraph {
        number: Some(number),
        candidate: None,
        removed,
        rest,
    }
}

/// Отделяет первые `chars` символов содержимого вместе с оформлением: `(вырезанное, остаток)`.
/// Счёт как у разбора начала абзаца: табуляция и перевод строки — по одному символу, любой
/// другой элемент — один символ.
pub fn cut_prefix(content: &[Inline], chars: usize) -> (Vec<Inline>, Vec<Inline>) {
    let mut left = chars;
    let mut removed = Vec::new();
    let mut rest = Vec::new();
    for inl in content {
        if left == 0 {
            rest.push(inl.clone());
            continue;
        }
        match inl {
            Inline::Text {
                text,
                marks,
                style,
                link,
            } => {
                let len = text.chars().count();
                if len <= left {
                    left -= len;
                    removed.push(inl.clone());
                } else {
                    let cut = text.char_indices().nth(left).map_or(text.len(), |x| x.0);
                    let (a, b) = text.split_at(cut);
                    left = 0;
                    removed.push(Inline::Text {
                        text: a.to_owned(),
                        marks: marks.clone(),
                        style: style.clone(),
                        link: link.clone(),
                    });
                    rest.push(Inline::Text {
                        text: b.to_owned(),
                        marks: marks.clone(),
                        style: style.clone(),
                        link: link.clone(),
                    });
                }
            }
            // Табуляция и перевод строки занимают по одному символу.
            _ => {
                left -= 1;
                removed.push(inl.clone());
            }
        }
    }
    canonicalize(&mut removed);
    canonicalize(&mut rest);
    (removed, rest)
}
