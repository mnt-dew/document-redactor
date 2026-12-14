//! Разбор абзацев исходного документа: номера, признаки, находки (S1-15).
//!
//! Один проход по `SourceDocument`: у каждого абзаца — номер (автонумерация Word либо набранный
//! вручную, вырезанный из текста без потерь) и признаки PARSE-2. Затем ряд букв подпунктов
//! выводится из ручных номеров (`model::numbering::infer_letter_rules`, S1-06a). Дерево СЕ
//! строит S1-16; находки здесь — собственный тип parser, S1-16/17 переводят их в `Finding`.

use rdk_model::numbering::{self, LetterRulesGuess};
use rdk_model::{
    Inline, NumberFormat, NumberSource, NumberSuffix, NumberingRules, SourceBlock, SourceDocument,
    SourceParagraph, StyleProfile,
};

use crate::features::{ParagraphFeatures, paragraph_features};
use crate::numbers::{ParsedNumber, parse_auto_label};
use crate::paragraph::split_paragraph;

/// Код находки уровня S1-15 (коды плана, раздел 3.3: `mixedNumbering`, `letterSeriesMixed`;
/// «исправлено» для кириллических римских — `romanCyrillicFixed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FindingCode {
    /// Автонумерация Word и номер, набранный вручную, у одного абзаца.
    MixedNumbering,
    /// Римский номер набран кириллицей и исправлен на латиницу.
    RomanCyrillicFixed,
    /// Признаки ряда букв противоречат друг другу (есть «ы», и за «щ» сразу «э»).
    LetterSeriesMixed,
    /// Закладка `_rdk…` с повторным UUID: СЕ получила новый UUID (ADR-0008, п. 3; S1-16).
    BookmarkDuplicate,
    /// UUID СЕ не восстановлен однозначно: в карте структуры остались записи такого же вида,
    /// которым нет пары (ADR-0008, п. 3; S1-16).
    IdNotRestored,
    /// Номер, набранный вручную, похож на ложный (текст после «12.1.» начинается со строчной
    /// и ряд не продолжается): абзац оставлен текстом без номера (S1-16; PARSE-2).
    FalseNumberSuspected,
}

/// Находка: код и абзац (`None` — документ в целом).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub code: FindingCode,
    /// `SourceParagraph::index`.
    pub paragraph: Option<u32>,
}

/// Разобранный абзац.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzedParagraph {
    /// `SourceParagraph::index`.
    pub index: u32,
    /// Абзац в ячейке таблицы.
    pub in_table: bool,
    /// Номер абзаца: автонумерация Word, иначе набранный вручную.
    pub number: Option<ParsedNumber>,
    /// Начало содержимого, вырезанное как номер (пусто у автономера и без номера).
    pub removed: Vec<Inline>,
    /// Содержимое без номера; при автономере — всё содержимое.
    pub text: Vec<Inline>,
    /// Номер, набранный вручную, у абзаца с автономером (`mixedNumbering`): из текста не
    /// вырезан, решение — за S1-16/17.
    pub manual_candidate: Option<ParsedNumber>,
    /// Похоже на номер, но с пониженным доверием (`ParsedNumber::low_confidence`): из текста не
    /// вырезан, решает S1-16 по признакам.
    pub weak_candidate: Option<ParsedNumber>,
    pub features: ParagraphFeatures,
}

/// Результат разбора документа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// Абзацы тела (и ячеек таблиц) в порядке документа.
    pub paragraphs: Vec<AnalyzedParagraph>,
    /// Ряд букв, выведенный из ручных номеров.
    pub rules: NumberingRules,
    pub findings: Vec<Finding>,
}

/// Разбирает абзацы тела документа. `profile` — стили для итоговых признаков (жирность,
/// выравнивание, отступы по стилю).
pub fn analyze(src: &SourceDocument, profile: Option<&StyleProfile>) -> Analysis {
    let mut out = Vec::new();
    let mut findings = Vec::new();
    for b in &src.blocks {
        walk(b, false, profile, &mut out, &mut findings);
    }
    let guess = infer_rules(&out);
    if guess.conflict {
        findings.push(Finding {
            code: FindingCode::LetterSeriesMixed,
            paragraph: None,
        });
    }
    Analysis {
        paragraphs: out,
        rules: guess.rules,
        findings,
    }
}

/// Разбор одного абзаца.
pub fn analyze_paragraph(
    p: &SourceParagraph,
    in_table: bool,
    profile: Option<&StyleProfile>,
) -> (AnalyzedParagraph, Vec<Finding>) {
    let mut findings = Vec::new();
    let split = split_paragraph(&p.content);
    // Пустая метка (`numFmt=none`, пустой `lvlText`) — автономера нет: номер из текста.
    let auto = p
        .auto_number
        .as_ref()
        .filter(|a| !a.label.trim().is_empty());
    let (number, removed, text, manual_candidate) = match (auto, split.number) {
        (Some(a), manual) => {
            let n = parse_auto_label(&a.label, a.suff, a.run_props.clone());
            if manual.is_some() {
                findings.push(Finding {
                    code: FindingCode::MixedNumbering,
                    paragraph: Some(p.index),
                });
            }
            (Some(n), Vec::new(), p.content.clone(), manual)
        }
        (None, Some(m)) => (Some(m), split.removed, split.rest, None),
        (None, None) => (None, Vec::new(), p.content.clone(), None),
    };
    if number.as_ref().is_some_and(|n| n.cyrillic_fixed) {
        findings.push(Finding {
            code: FindingCode::RomanCyrillicFixed,
            paragraph: Some(p.index),
        });
    }
    let features = paragraph_features(p, &text, profile);
    (
        AnalyzedParagraph {
            index: p.index,
            in_table,
            number,
            removed,
            text,
            manual_candidate,
            weak_candidate: split.candidate,
            features,
        },
        findings,
    )
}

fn walk(
    b: &SourceBlock,
    in_table: bool,
    profile: Option<&StyleProfile>,
    out: &mut Vec<AnalyzedParagraph>,
    findings: &mut Vec<Finding>,
) {
    match b {
        SourceBlock::Paragraph(p) => {
            let (a, f) = analyze_paragraph(p, in_table, profile);
            out.push(a);
            findings.extend(f);
        }
        SourceBlock::Table(t) => {
            for row in &t.rows {
                for cell in &row.cells {
                    for inner in &cell.content {
                        walk(inner, true, profile, out, findings);
                    }
                }
            }
        }
    }
}

/// Буква русского ряда у ручного номера: «а)», «А)» и основа вставки «в¹)»; прочее — `None`.
/// Второй элемент — прописная ли буква.
fn series_letter(n: &ParsedNumber) -> Option<(&str, bool)> {
    if n.source != NumberSource::Manual {
        return None;
    }
    let upper = |f| match f {
        NumberFormat::RussianLower => Some(false),
        NumberFormat::RussianUpper => Some(true),
        _ => None,
    };
    match n.format {
        NumberFormat::Insert => {
            let up = upper(n.insert_base_format?)?;
            Some((n.text.split('(').next()?, up))
        }
        f if n.suffix == NumberSuffix::Paren => Some((n.text.as_str(), upper(f)?)),
        _ => None,
    }
}

/// Ряд букв по ручным номерам вида «а)», «б)», «в¹)»: списки — подряд идущие буквенные номера;
/// список прерывает любой другой номер (автономер, цифровой, римский), смена регистра и
/// возврат к «а». Вставка добавляет букву основы (признак «ы» или «щ, э» виден и в ней).
fn infer_rules(paras: &[AnalyzedParagraph]) -> LetterRulesGuess {
    let mut lists: Vec<Vec<&str>> = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    let mut cur_upper = false;
    for p in paras.iter().filter(|p| !p.in_table) {
        let Some(n) = p.number.as_ref() else {
            continue;
        };
        let Some((letter, up)) = series_letter(n) else {
            if !cur.is_empty() {
                lists.push(std::mem::take(&mut cur));
            }
            continue;
        };
        let is_insert = n.format == NumberFormat::Insert;
        if !cur.is_empty() && (up != cur_upper || (!is_insert && letter.to_lowercase() == "а")) {
            lists.push(std::mem::take(&mut cur));
        }
        cur_upper = up;
        if cur.last() != Some(&letter) {
            cur.push(letter);
        }
    }
    if !cur.is_empty() {
        lists.push(cur);
    }
    numbering::infer_letter_rules(lists.iter().map(Vec::as_slice))
}
