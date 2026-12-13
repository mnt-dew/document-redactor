//! Разбор абзацев документа: автономер и ручной номер, находки, ряд букв, признаки (S1-15).

use rdk_model::{
    AutoNumber, CeKind, Inline, NumberFormat, NumberSeparator, NumberSource, ParagraphProps,
    RunProps, RussianAlphabet, SourceBlock, SourceDocument, SourceParagraph, StyleId, TextAlign,
    VertAlign,
};
use rdk_parser::{FindingCode, analyze, analyze_paragraph, split_paragraph};

fn para(index: u32, content: Vec<Inline>) -> SourceParagraph {
    SourceParagraph {
        index,
        content,
        style: None,
        props: ParagraphProps::default(),
        auto_number: None,
        id_hint: None,
        kind_hint: None,
        bookmarks: Vec::new(),
        outline_level: None,
    }
}

fn text(s: &str) -> Inline {
    Inline::text(s)
}

fn marked(s: &str, marks: RunProps) -> Inline {
    Inline::Text {
        text: s.to_owned(),
        marks,
        style: None,
        link: None,
    }
}

fn doc(texts: &[&str]) -> SourceDocument {
    SourceDocument {
        blocks: texts
            .iter()
            .enumerate()
            .map(|(i, t)| SourceBlock::Paragraph(para(i as u32, vec![text(t)])))
            .collect(),
        ..SourceDocument::default()
    }
}

#[test]
fn superscript_run_number_is_cut_with_formatting() {
    let sup = RunProps {
        vert_align: Some(VertAlign::Superscript),
        ..RunProps::default()
    };
    let content = vec![text("5"), marked("1", sup.clone()), text(". Текст пункта")];
    let sp = split_paragraph(&content);
    let n = sp.number.expect("номер");
    assert_eq!(n.format, NumberFormat::Insert);
    assert_eq!(n.text, "5(1)");
    assert_eq!(n.raw, "5¹. ");
    assert_eq!(sp.rest, vec![text("Текст пункта")]);
    // Вырезанное сохраняет надстрочное оформление.
    assert_eq!(sp.removed, vec![text("5"), marked("1", sup), text(". ")]);
}

#[test]
fn tab_inline_after_number() {
    let sp = split_paragraph(&[text("2.1."), Inline::Tab, text("Цена")]);
    let n = sp.number.expect("номер");
    assert_eq!(n.separator, NumberSeparator::Tab);
    assert_eq!(sp.removed, vec![text("2.1."), Inline::Tab]);
    assert_eq!(sp.rest, vec![text("Цена")]);
}

#[test]
fn number_in_second_run_boundary() {
    let b = RunProps {
        bold: Some(true),
        ..RunProps::default()
    };
    let content = vec![marked("1.", b.clone()), text(" Предмет")];
    let sp = split_paragraph(&content);
    assert_eq!(sp.removed, vec![marked("1.", b), text(" ")]);
    assert_eq!(sp.rest, vec![text("Предмет")]);
}

#[test]
fn no_number_keeps_content() {
    let content = vec![text("Договор "), Inline::LineBreak];
    let sp = split_paragraph(&content);
    assert!(sp.number.is_none() && sp.removed.is_empty());
    assert_eq!(sp.rest, content);
}

#[test]
fn mixed_numbering_finding_keeps_text() {
    let mut p = para(3, vec![text("2.1. Цена")]);
    p.auto_number = Some(AutoNumber {
        label: "2.1.".to_owned(),
        num_id: 1,
        ilvl: 1,
        suff: NumberSeparator::Tab,
        run_props: None,
    });
    let (a, f) = analyze_paragraph(&p, false, None);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].code, FindingCode::MixedNumbering);
    assert_eq!(f[0].paragraph, Some(3));
    let n = a.number.expect("автономер");
    assert_eq!(n.source, NumberSource::Auto);
    assert_eq!(n.format, NumberFormat::DecimalMulti);
    assert_eq!(n.text, "2.1");
    // Текст не обрезан; ручной номер сохранён как кандидат.
    assert_eq!(a.text, vec![text("2.1. Цена")]);
    assert!(a.removed.is_empty());
    assert_eq!(a.manual_candidate.expect("ручной").text, "2.1");
}

#[test]
fn auto_number_without_manual_prefix_has_no_finding() {
    let mut p = para(0, vec![text("Цена здания")]);
    p.auto_number = Some(AutoNumber {
        label: "в)".to_owned(),
        num_id: 1,
        ilvl: 2,
        suff: NumberSeparator::Space,
        run_props: None,
    });
    let (a, f) = analyze_paragraph(&p, false, None);
    assert!(f.is_empty());
    assert_eq!(a.number.expect("номер").format, NumberFormat::RussianLower);
}

#[test]
fn unparsed_auto_label_is_other() {
    let mut p = para(0, vec![text("Текст")]);
    p.auto_number = Some(AutoNumber {
        label: "§ 1".to_owned(),
        num_id: 1,
        ilvl: 0,
        suff: NumberSeparator::Space,
        run_props: None,
    });
    let (a, _) = analyze_paragraph(&p, false, None);
    let n = a.number.expect("номер");
    assert_eq!(n.format, NumberFormat::Other);
    assert_eq!(n.text, "§ 1");
    assert!(n.label.is_none());
}

#[test]
fn cyrillic_roman_is_fixed_with_finding() {
    let src = doc(&["ХІ. Заключительные положения"]);
    let r = analyze(&src, None);
    let n = r.paragraphs[0].number.as_ref().expect("номер");
    assert_eq!(n.text, "XI");
    assert!(n.cyrillic_fixed);
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == FindingCode::RomanCyrillicFixed && f.paragraph == Some(0))
    );
    // Исходное написание сохранено в `raw`.
    assert_eq!(n.raw, "ХІ. ");
}

#[test]
fn letter_series_without_yeru() {
    let r = analyze(&doc(&["щ) один", "э) два", "ю) три"]), None);
    assert_eq!(r.rules.russian_alphabet, RussianAlphabet::WithoutYeru);
    assert!(r.findings.is_empty());
}

#[test]
fn letter_series_word_with_yeru() {
    let r = analyze(&doc(&["щ) один", "ы) два", "э) три"]), None);
    assert_eq!(r.rules.russian_alphabet, RussianAlphabet::Word);
    assert!(r.findings.is_empty());
}

#[test]
fn letter_series_conflict_is_a_finding() {
    // Первый список без «ы» («щ, э»), второй — с «ы»: противоречие; список разделён «а)».
    let r = analyze(
        &doc(&["а) х", "щ) x", "э) x", "1.1. Пункт", "а) x", "ы) x"]),
        None,
    );
    assert_eq!(r.rules.russian_alphabet, RussianAlphabet::Word);
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == FindingCode::LetterSeriesMixed && f.paragraph.is_none())
    );
}

#[test]
fn features_heading_like_paragraph() {
    let bold = RunProps {
        bold: Some(true),
        ..RunProps::default()
    };
    let mut p = para(0, vec![marked("1. ПРЕДМЕТ ДОГОВОРА", bold)]);
    p.style = Some(StyleId::new("Heading1"));
    p.kind_hint = Some(CeKind::Section);
    p.outline_level = Some(0);
    p.props.align = Some(TextAlign::Center);
    let (a, _) = analyze_paragraph(&p, false, None);
    assert_eq!(a.number.as_ref().expect("номер").text, "1");
    let f = &a.features;
    assert!(f.all_bold && f.all_caps && !f.ends_with_dot);
    assert_eq!(f.outline_level, Some(0));
    assert_eq!(f.align, Some(TextAlign::Center));
    assert_eq!(f.kind_hint, Some(CeKind::Section));
    assert_eq!(f.char_len, 16);
    assert_eq!(f.word_count, 2);
}

#[test]
fn features_point_like_paragraph() {
    let p = para(
        0,
        vec![text(
            "1.1. Продавец передает Покупателю здание в течение пяти дней.",
        )],
    );
    let (a, _) = analyze_paragraph(&p, false, None);
    let f = &a.features;
    assert!(!f.all_bold && !f.all_caps && f.ends_with_dot && !f.starts_lowercase);
    assert_eq!(f.word_count, 8);
    assert!(!f.is_empty);
}

#[test]
fn features_empty_and_objects() {
    let (a, _) = analyze_paragraph(&para(0, vec![text("  ")]), false, None);
    assert!(a.features.is_empty && a.number.is_none());
    let (b, _) = analyze_paragraph(&para(0, vec![Inline::PageBreak]), false, None);
    assert!(!b.features.is_empty && b.features.has_objects);
}

#[test]
fn features_use_profile_for_bold_and_alignment() {
    use rdk_model::StyleProfile;
    let profile = StyleProfile::gost_default();
    // Без профиля прямых свойств нет; с профилем выравнивание стиля по умолчанию — по ширине.
    let p = para(0, vec![text("Текст")]);
    let (a, _) = analyze_paragraph(&p, false, None);
    assert_eq!(a.features.align, None);
    let (b, _) = analyze_paragraph(&p, false, Some(&profile));
    assert_eq!(b.features.align, Some(TextAlign::Justify));
    assert!(b.features.first_line.is_some());
}

fn auto(label: &str) -> Option<AutoNumber> {
    Some(AutoNumber {
        label: label.to_owned(),
        num_id: 1,
        ilvl: 0,
        suff: NumberSeparator::Space,
        run_props: None,
    })
}

#[test]
fn empty_auto_label_is_no_auto_number() {
    // `numFmt=none` или пустой `lvlText`: автономера нет, номер берётся из текста, без находки.
    for label in ["", "  ", "\t"] {
        let mut p = para(0, vec![text("2.1. Цена")]);
        p.auto_number = auto(label);
        let (a, f) = analyze_paragraph(&p, false, None);
        assert!(f.is_empty(), "{label:?}");
        let n = a.number.expect("номер из текста");
        assert_eq!(n.source, NumberSource::Manual);
        assert_eq!(n.text, "2.1");
        assert_eq!(a.text, vec![text("Цена")]);
        assert!(a.manual_candidate.is_none());
    }
}

#[test]
fn weak_candidate_is_not_cut() {
    let p = para(0, vec![text("Глава 1 Общие положения")]);
    let (a, f) = analyze_paragraph(&p, false, None);
    assert!(a.number.is_none() && f.is_empty());
    assert_eq!(a.text, p.content);
    let c = a.weak_candidate.expect("кандидат");
    assert!(c.low_confidence);
    assert_eq!(c.word, Some(rdk_model::NumberWord::Glava));
    let (b, _) = analyze_paragraph(&para(1, vec![text("I. Ivanov")]), false, None);
    assert!(b.number.is_none() && b.weak_candidate.is_some());
}

#[test]
fn lowercase_after_number_is_a_feature() {
    let (a, _) = analyze_paragraph(
        &para(0, vec![text("12.1. настоящего договора")]),
        false,
        None,
    );
    assert!(a.number.is_some());
    assert!(a.features.starts_lowercase);
}

#[test]
fn letter_series_sees_inserts_and_uppercase() {
    // «ы¹)» — вставка с основой «ы»: признак Word.
    let r = analyze(&doc(&["щ) один", "э) два", "ы¹) вставка"]), None);
    assert_eq!(r.rules.russian_alphabet, RussianAlphabet::Word);
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == FindingCode::LetterSeriesMixed)
    );
    // Прописные «Щ) Э)» — тоже ряд без «ы»; вставка «щ¹)» его не ломает.
    let r = analyze(&doc(&["Щ) один", "Щ¹) вставка", "Э) два"]), None);
    assert_eq!(r.rules.russian_alphabet, RussianAlphabet::WithoutYeru);
    assert!(r.findings.is_empty());
}

#[test]
fn invisible_chars_before_number_are_skipped() {
    let sp = split_paragraph(&[text("\u{feff}1.1. Текст")]);
    assert_eq!(sp.number.expect("номер").text, "1.1");
    assert_eq!(sp.rest, vec![text("Текст")]);
}
