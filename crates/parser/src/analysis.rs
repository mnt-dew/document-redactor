//! Разбор абзацев исходного документа: номера, признаки, находки (S1-15).
//!
//! Один проход по `SourceDocument`: у каждого абзаца — номер (автонумерация Word либо набранный
//! вручную, вырезанный из текста без потерь) и признаки PARSE-2. Затем ряд букв подпунктов
//! выводится из ручных номеров (`model::numbering::infer_letter_rules`, S1-06a). Дерево СЕ
//! строит S1-16; находки здесь — собственный тип parser, S1-16/17 переводят их в `Finding`.

use rdk_model::numbering::{self, LetterRulesGuess};
use rdk_model::{
    Inline, NumberFormat, NumberSuffix, NumberingRules, SourceBlock, SourceDocument,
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
    let (number, removed, text, manual_candidate) = match (&p.auto_number, split.number) {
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

/// Ряд букв по ручным номерам вида «а)», «б)»: списки — подряд идущие буквенные номера;
/// список прерывает любой другой номер (автономер, цифровой, римский) и возврат к «а».
fn infer_rules(paras: &[AnalyzedParagraph]) -> LetterRulesGuess {
    let mut lists: Vec<Vec<&str>> = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for p in paras.iter().filter(|p| !p.in_table) {
        let Some(n) = p.number.as_ref() else {
            continue;
        };
        let letter = n.source == rdk_model::NumberSource::Manual
            && n.format == NumberFormat::RussianLower
            && n.suffix == NumberSuffix::Paren;
        if !letter {
            if !cur.is_empty() {
                lists.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if n.text.chars().count() == 1 && n.text == "а" && !cur.is_empty() {
            lists.push(std::mem::take(&mut cur));
        }
        cur.push(n.text.as_str());
    }
    if !cur.is_empty() {
        lists.push(cur);
    }
    numbering::infer_letter_rules(lists.iter().map(Vec::as_slice))
}
