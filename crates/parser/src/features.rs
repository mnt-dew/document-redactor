//! Признаки абзаца для различения заголовка и пункта (S1-15; PARSE-2): стиль, уровень
//! структуры, выравнивание, жирный или прописной абзац целиком, точка в конце, длина, отступы.
//!
//! Признаки только описывают абзац; решение («заголовок раздела» или «пункт») принимает
//! построение дерева (S1-16), а при противоречии признаков — находка (S1-17).

use rdk_model::{
    CeKind, Emu, Inline, SourceParagraph, StyleId, StyleProfile, TextAlign, VertAlign,
};

/// Признаки одного абзаца (после вырезания номера).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParagraphFeatures {
    /// Стиль абзаца (имя стиля профиля).
    pub style: Option<StyleId>,
    /// Вид СЕ по закладке или стилю (`kind_hint`).
    pub kind_hint: Option<CeKind>,
    /// Прямой `w:outlineLvl` (0 — уровень 1).
    pub outline_level: Option<u8>,
    /// Выравнивание: с профилем — итоговое, без него — прямое (`None` — не задано).
    pub align: Option<TextAlign>,
    pub indent_left: Option<Emu>,
    pub indent_right: Option<Emu>,
    pub first_line: Option<Emu>,
    /// Весь текст жирный (с профилем — с учётом стилей).
    pub all_bold: bool,
    /// Все буквы прописные (не меньше двух букв).
    pub all_caps: bool,
    /// Последний значимый символ — точка.
    pub ends_with_dot: bool,
    /// Последний значимый символ — двоеточие.
    pub ends_with_colon: bool,
    /// Последний значимый символ — точка с запятой.
    pub ends_with_semicolon: bool,
    /// Первая буква строчная (продолжение предложения).
    pub starts_lowercase: bool,
    /// Символов в тексте без начальных и конечных пробелов.
    pub char_len: u32,
    /// Слов.
    pub word_count: u32,
    /// Нет значимого текста и нет изображений и полей.
    pub is_empty: bool,
    /// В абзаце есть изображение, поле, сноска или разрыв страницы.
    pub has_objects: bool,
    /// Маркер маркированного списка.
    pub has_list_marker: bool,
    /// Есть автонумерация Word.
    pub has_auto_number: bool,
}

/// Признаки абзаца `p`, текст — `text` (содержимое после номера). `profile` — итоговые
/// свойства стилей; без него берутся только прямые.
pub fn paragraph_features(
    p: &SourceParagraph,
    text: &[Inline],
    profile: Option<&StyleProfile>,
) -> ParagraphFeatures {
    let mut plain = String::new();
    let mut bold_all = true;
    let mut seen_text = false;
    let mut has_objects = false;
    for inl in text {
        match inl {
            Inline::Text {
                text: t,
                marks,
                style,
                ..
            } => {
                plain.push_str(t);
                if t.chars().any(|c| !c.is_whitespace()) {
                    seen_text = true;
                    let b = match profile {
                        Some(pr) => pr.resolve_run(p.style.as_ref(), style.as_ref(), marks).bold,
                        None => marks.bold == Some(true),
                    };
                    // Надстрочный и подстрочный текст (индексы, ссылки) жирность не определяет.
                    if !b && marks.vert_align.is_none_or(|v| v == VertAlign::Baseline) {
                        bold_all = false;
                    }
                }
            }
            Inline::Tab | Inline::LineBreak => plain.push(' '),
            _ => has_objects = true,
        }
    }
    let trimmed = plain.trim();
    let mut letters = trimmed.chars().filter(|c| c.is_alphabetic()).peekable();
    let first_letter = letters.peek().copied();
    let letter_count = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    let all_caps = letter_count >= 2
        && trimmed
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase);
    // Последний символ без закрывающих кавычек и скобок.
    let last = trimmed
        .chars()
        .rev()
        .find(|c| !matches!(c, '»' | '"' | ')' | '”' | '\'' | ' '));
    let (align, indent_left, indent_right, first_line) = match profile {
        Some(pr) => {
            let r = pr.resolve_paragraph(p.style.as_ref(), &p.props);
            (
                Some(r.align),
                Some(r.indent_left),
                Some(r.indent_right),
                Some(r.first_line),
            )
        }
        None => (
            p.props.align,
            p.props.indent_left,
            p.props.indent_right,
            p.props.first_line,
        ),
    };
    ParagraphFeatures {
        style: p.style.clone(),
        kind_hint: p.kind_hint,
        outline_level: p.outline_level,
        align,
        indent_left,
        indent_right,
        first_line,
        all_bold: seen_text && bold_all,
        all_caps,
        ends_with_dot: last == Some('.'),
        ends_with_colon: last == Some(':'),
        ends_with_semicolon: last == Some(';'),
        starts_lowercase: first_letter.is_some_and(char::is_lowercase),
        char_len: u32::try_from(trimmed.chars().count()).unwrap_or(u32::MAX),
        word_count: u32::try_from(trimmed.split_whitespace().count()).unwrap_or(u32::MAX),
        is_empty: !seen_text && !has_objects,
        has_objects,
        has_list_marker: p.props.list_marker.is_some(),
        has_auto_number: p.auto_number.is_some(),
    }
}
