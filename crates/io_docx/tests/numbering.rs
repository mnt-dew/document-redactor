//! Отрисовщик номеров Word (S1-12): фикстуры собираются в тестах; сверка с образцами S1-03.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fmt::Write as _;

use rdk_io_docx::xml::{XmlEvent, XmlReader};
use rdk_io_docx::{
    ImportedStyles, NumRef, Numbering, NumberingWarning, NumberingWarningCode, Package,
    ParagraphNum, Suff, Target, ThemeFonts, read_numbering, read_ppr, read_styles,
};
use rdk_model::container::Limits;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn doc(body: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><w:numbering {NS}>{body}</w:numbering>"#)
}

fn lvl(i: u32, fmt: &str, text: &str, extra: &str) -> String {
    format!(
        r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/>{extra}<w:lvlText w:val="{text}"/></w:lvl>"#
    )
}

fn abs(id: u32, levels: &str) -> String {
    format!(r#"<w:abstractNum w:abstractNumId="{id}">{levels}</w:abstractNum>"#)
}

fn num(id: u32, abs_id: u32, extra: &str) -> String {
    format!(r#"<w:num w:numId="{id}"><w:abstractNumId w:val="{abs_id}"/>{extra}</w:num>"#)
}

fn read(body: &str) -> Numbering {
    read_numbering(
        &doc(body),
        &ImportedStyles::default(),
        &ThemeFonts::default(),
    )
    .unwrap()
}

fn nr(id: u32, ilvl: u8) -> NumRef {
    NumRef {
        num_id: Some(id),
        ilvl: Some(ilvl),
    }
}

/// Прогоняет `(numId, ilvl)` и собирает метки (`-` — без номера) и предупреждения отрисовщика.
fn run_w(n: &Numbering, paras: &[(u32, u8)]) -> (Vec<String>, Vec<NumberingWarning>) {
    let mut r = n.renderer();
    let labels = paras
        .iter()
        .map(|&(id, l)| {
            let d = nr(id, l);
            r.next(ParagraphNum {
                direct: Some(&d),
                ..Default::default()
            })
            .map_or_else(|| "-".to_owned(), |a| a.label)
        })
        .collect();
    (labels, r.warnings())
}

fn run(n: &Numbering, paras: &[(u32, u8)]) -> Vec<String> {
    run_w(n, paras).0
}

fn multilevel() -> String {
    abs(
        0,
        &(lvl(0, "decimal", "%1.", "")
            + &lvl(1, "decimal", "%1.%2.", "")
            + &lvl(2, "decimal", "%1.%2.%3.", "")),
    )
}

#[test]
fn multilevel_restart_and_shared_abstract() {
    let n = read(&(multilevel() + &num(1, 0, "") + &num(2, 0, "")));
    let got = run(
        &n,
        &[
            (1, 0),
            (1, 1),
            (1, 2),
            (1, 2),
            (1, 1),
            (1, 0),
            (1, 1),
            (2, 0),
            (1, 2),
        ],
    );
    // num 2 продолжает список num 1 (общий abstractNum, без startOverride).
    assert_eq!(
        got,
        [
            "1.", "1.1.", "1.1.1.", "1.1.2.", "1.2.", "2.", "2.1.", "3.", "3.1.1."
        ]
    );
}

#[test]
fn deeper_level_before_parent_shows_start() {
    let n = read(&(multilevel() + &num(1, 0, "")));
    assert_eq!(
        run(&n, &[(1, 1), (1, 1), (1, 0), (1, 1)]),
        ["1.1.", "1.2.", "1.", "1.1."]
    );
}

#[test]
fn russian_letters_word_series_and_doubling() {
    // S1-03: 29 букв, 30-й подпункт — «аа)».
    let n = read(&(abs(0, &lvl(0, "russianLower", "%1)", "")) + &num(1, 0, "")));
    let got = run(&n, &[(1, 0); 30]);
    assert_eq!(got[0], "а)");
    assert_eq!(got[8], "и)");
    assert_eq!(got[9], "к)");
    assert_eq!(got[25], "ы)");
    assert_eq!(got[28], "я)");
    assert_eq!(got[29], "аа)");
}

#[test]
fn constant_insert_text_and_formats() {
    // S1-03: вариант «в» — отдельный w:num с постоянным lvlText «5(1).».
    let n = read(
        &(abs(0, &lvl(0, "decimal", "%1.", ""))
            + &abs(1, &lvl(0, "decimal", "5(1).", ""))
            + &abs(2, &lvl(0, "upperRoman", "%1.", ""))
            + &abs(3, &lvl(0, "lowerRoman", "%1)", ""))
            + &abs(4, &lvl(0, "upperLetter", "%1)", ""))
            + &abs(5, &lvl(0, "lowerLetter", "%1)", ""))
            + &abs(6, &lvl(0, "russianUpper", "%1.", ""))
            + &num(1, 0, "")
            + &num(2, 1, "")
            + &num(3, 2, "")
            + &num(4, 3, "")
            + &num(5, 4, "")
            + &num(6, 5, "")
            + &num(7, 6, "")),
    );
    let got = run(
        &n,
        &[
            (1, 0),
            (1, 0),
            (2, 0),
            (1, 0),
            (3, 0),
            (3, 0),
            (3, 0),
            (3, 0),
            (4, 0),
            (4, 0),
            (5, 0),
            (6, 0),
            (7, 0),
            (7, 0),
        ],
    );
    assert_eq!(
        got,
        [
            "1.", "2.", "5(1).", "3.", "I.", "II.", "III.", "IV.", "i)", "ii)", "A)", "a)", "А.",
            "Б."
        ]
    );
}

#[test]
fn latin_doubles_after_z() {
    let n = read(&(abs(0, &lvl(0, "lowerLetter", "%1", "")) + &num(1, 0, "")));
    let got = run(&n, &[(1, 0); 27]);
    assert_eq!(got[25], "z");
    assert_eq!(got[26], "aa");
}

#[test]
fn bullet_none_and_unknown_format() {
    let n = read(
        &(abs(0, &lvl(0, "bullet", "\u{f0b7}", ""))
            + &abs(1, &lvl(0, "none", "%1", ""))
            + &abs(2, &lvl(0, "decimalZero", "%1.", ""))
            + &num(1, 0, "")
            + &num(2, 1, "")
            + &num(3, 2, "")),
    );
    assert_eq!(run(&n, &[(1, 0), (2, 0), (3, 0)]), ["\u{f0b7}", "", "1."]);
    assert!(
        n.warnings()
            .iter()
            .any(|w| w.code == NumberingWarningCode::NumberFormatUnsupported && w.count == 1)
    );
}

#[test]
fn start_value_and_zero() {
    let l = r#"<w:lvl w:ilvl="0"><w:start w:val="5"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>"#;
    let z = r#"<w:lvl w:ilvl="0"><w:start w:val="0"/><w:numFmt w:val="russianLower"/><w:lvlText w:val="%1)"/></w:lvl>"#;
    let n = read(&(abs(0, l) + &abs(1, z) + &num(1, 0, "") + &num(2, 1, "")));
    assert_eq!(
        run(&n, &[(1, 0), (1, 0), (2, 0), (2, 0)]),
        ["5.", "6.", "0)", "а)"]
    );
}

#[test]
fn start_override_restarts_instance() {
    let ov = r#"<w:lvlOverride w:ilvl="0"><w:startOverride w:val="7"/></w:lvlOverride>"#;
    let n = read(&(multilevel() + &num(1, 0, "") + &num(2, 0, ov)));
    assert_eq!(
        run(&n, &[(1, 0), (1, 0), (2, 0), (2, 1), (2, 0), (1, 0)]),
        ["1.", "2.", "7.", "7.1.", "8.", "3."]
    );
}

#[test]
fn lvl_override_replaces_definition() {
    let ov = format!(
        r#"<w:lvlOverride w:ilvl="0"><w:startOverride w:val="3"/>{}</w:lvlOverride>"#,
        lvl(0, "upperRoman", "Глава %1.", "<w:suff w:val=\"space\"/>")
    );
    let n = read(&(multilevel() + &num(1, 0, &ov)));
    let mut r = n.renderer();
    let d = nr(1, 0);
    let a = r
        .next(ParagraphNum {
            direct: Some(&d),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(a.label, "Глава III.");
    assert_eq!(a.suff, Suff::Space);
    assert_eq!((a.num_id, a.ilvl), (1, 0));
}

#[test]
fn lvl_restart_zero_and_k() {
    // Уровень 1 не перезапускается (lvlRestart 0): сквозной счёт пунктов положения.
    let l0 = lvl(0, "decimal", "%1.", "");
    let l1 = lvl(1, "decimal", "%1.%2.", "<w:lvlRestart w:val=\"0\"/>");
    let l2 = lvl(2, "decimal", "%3)", "<w:lvlRestart w:val=\"1\"/>");
    let n = read(&(abs(0, &(l0 + &l1 + &l2)) + &num(1, 0, "")));
    assert_eq!(
        run(
            &n,
            &[
                (1, 0),
                (1, 1),
                (1, 2),
                (1, 1),
                (1, 2),
                (1, 0),
                (1, 1),
                (1, 2),
                (1, 2)
            ]
        ),
        ["1.", "1.1.", "1)", "1.2.", "2)", "2.", "2.3.", "1)", "2)"]
    );
}

#[test]
fn lvl_restart_after_level_two() {
    // lvlRestart=2: уровень 3 сбрасывается только на уровнях 1 и 2, не на 3 его же.
    let l0 = lvl(0, "decimal", "%1.", "");
    let l1 = lvl(1, "decimal", "%2.", "");
    let l2 = lvl(2, "decimal", "%3)", "<w:lvlRestart w:val=\"2\"/>");
    let n = read(&(abs(0, &(l0 + &l1 + &l2)) + &num(1, 0, "")));
    assert_eq!(
        run(
            &n,
            &[
                (1, 0),
                (1, 1),
                (1, 2),
                (1, 2),
                (1, 1),
                (1, 2),
                (1, 0),
                (1, 2)
            ]
        ),
        ["1.", "1.", "1)", "2)", "2.", "1)", "2.", "1)"]
    );
}

#[test]
fn is_lgl_forces_decimal() {
    let l0 = lvl(0, "upperRoman", "%1.", "");
    let l1 = lvl(1, "upperRoman", "%1.%2.", "<w:isLgl/>");
    let l2 = lvl(2, "upperRoman", "%1.%2.", "<w:isLgl w:val=\"0\"/>");
    let n = read(&(abs(0, &(l0 + &l1 + &l2)) + &num(1, 0, "")));
    assert_eq!(run(&n, &[(1, 0), (1, 1), (1, 2)]), ["I.", "1.1.", "I.I."]);
}

#[test]
fn run_props_and_suff_from_level() {
    let extra = r#"<w:suff w:val="nothing"/><w:rPr><w:b/><w:sz w:val="28"/></w:rPr>"#;
    let n = read(&(abs(0, &lvl(0, "decimal", "%1.", extra)) + &num(1, 0, "")));
    let d = nr(1, 0);
    let a = n
        .renderer()
        .next(ParagraphNum {
            direct: Some(&d),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(a.suff, Suff::Nothing);
    let rp = a.run_props.unwrap();
    assert_eq!(rp.bold, Some(true));
}

fn styles_with_numbering_style() -> ImportedStyles {
    let xml = format!(
        r#"<?xml version="1.0"?><w:styles {NS}>
<w:style w:type="numbering" w:styleId="List1"><w:name w:val="MyList"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
<w:style w:type="numbering" w:styleId="LoopA"><w:name w:val="LoopA"/><w:pPr><w:numPr><w:numId w:val="11"/></w:numPr></w:pPr></w:style>
<w:style w:type="numbering" w:styleId="LoopB"><w:name w:val="LoopB"/><w:pPr><w:numPr><w:numId w:val="10"/></w:numPr></w:pPr></w:style>
</w:styles>"#
    );
    read_styles(&xml, &ThemeFonts::default()).unwrap()
}

#[test]
fn num_style_link_follows_numbering_style() {
    // num 1 -> abstract 0 (numStyleLink List1) -> стиль List1 -> num 2 -> abstract 1 (styleLink List1).
    let a0 =
        r#"<w:abstractNum w:abstractNumId="0"><w:numStyleLink w:val="List1"/></w:abstractNum>"#;
    let a1 = format!(
        r#"<w:abstractNum w:abstractNumId="1"><w:styleLink w:val="List1"/>{}</w:abstractNum>"#,
        lvl(0, "russianLower", "%1)", "")
    );
    let xml = doc(&(a0.to_owned() + &a1 + &num(1, 0, "") + &num(2, 1, "")));
    let n = read_numbering(&xml, &styles_with_numbering_style(), &ThemeFonts::default()).unwrap();
    assert_eq!(run(&n, &[(1, 0), (1, 0), (2, 0)]), ["а)", "б)", "в)"]);
    assert!(n.warnings().is_empty());
}

#[test]
fn num_style_link_cycle_is_broken() {
    let a0 =
        r#"<w:abstractNum w:abstractNumId="0"><w:numStyleLink w:val="LoopA"/></w:abstractNum>"#;
    let a1 =
        r#"<w:abstractNum w:abstractNumId="1"><w:numStyleLink w:val="LoopB"/></w:abstractNum>"#;
    let xml = doc(&(a0.to_owned() + a1 + &num(10, 0, "") + &num(11, 1, "")));
    let n = read_numbering(&xml, &styles_with_numbering_style(), &ThemeFonts::default()).unwrap();
    assert_eq!(run(&n, &[(10, 0), (11, 0)]), ["-", "-"]);
    assert!(
        n.warnings()
            .iter()
            .any(|w| w.code == NumberingWarningCode::NumStyleLinkCycle)
    );
}

#[test]
fn style_numbering_with_pstyle_level() {
    // Абзацы со стилями «Пункт»/«Подпункт»: numPr только в стиле, уровень — по lvl/pStyle.
    let l0 = lvl(0, "decimal", "%1.", "<w:pStyle w:val=\"Punkt\"/>");
    let l1 = lvl(1, "russianLower", "%2)", "<w:pStyle w:val=\"Podpunkt\"/>");
    let n = read(&(abs(0, &(l0 + &l1)) + &num(4, 0, "")));
    let st = NumRef {
        num_id: Some(4),
        ilvl: None,
    };
    let mut r = n.renderer();
    let mut one = |sid: &str| {
        r.next(ParagraphNum {
            direct: None,
            style: Some(&st),
            style_id: Some(sid),
        })
        .map(|a| a.label)
    };
    assert_eq!(one("Punkt").as_deref(), Some("1."));
    assert_eq!(one("Podpunkt").as_deref(), Some("а)"));
    assert_eq!(one("Podpunkt").as_deref(), Some("б)"));
    assert_eq!(one("Punkt").as_deref(), Some("2."));
    assert_eq!(one("Podpunkt").as_deref(), Some("а)"));
}

#[test]
fn direct_num_id_zero_removes_style_numbering() {
    let n = read(&(abs(0, &lvl(0, "decimal", "%1.", "")) + &num(4, 0, "")));
    let st = nr(4, 0);
    let off = NumRef {
        num_id: Some(0),
        ilvl: None,
    };
    let mut r = n.renderer();
    let a = r.next(ParagraphNum {
        direct: Some(&off),
        style: Some(&st),
        style_id: None,
    });
    assert!(a.is_none());
    // Прямой ilvl без numId берёт numId стиля.
    let only_lvl = NumRef {
        num_id: None,
        ilvl: Some(0),
    };
    let a = r
        .next(ParagraphNum {
            direct: Some(&only_lvl),
            style: Some(&st),
            style_id: None,
        })
        .unwrap();
    assert_eq!(a.label, "1.");
}

#[test]
fn hostile_inputs_do_not_panic() {
    let n = read(&(multilevel() + &num(1, 0, "") + &num(2, 99, "")));
    // ilvl вне 0..8 -> 8, уровня нет -> без номера; нет num; num на отсутствующий abstract.
    let (labels, w) = run_w(&n, &[(1, 200), (3, 0), (2, 0), (0, 0)]);
    assert_eq!(labels, ["-", "-", "-", "-"]);
    let has = |c| w.iter().any(|w| w.code == c);
    assert!(has(NumberingWarningCode::IlvlOutOfRange));
    assert!(has(NumberingWarningCode::LevelMissing));
    assert!(has(NumberingWarningCode::NumMissing));
}

#[test]
fn ilvl_out_of_u8_range_is_clamped_like_9_to_255() {
    let n = read(&(multilevel() + &num(1, 0, "")));
    for v in ["9", "255", "256", "100000", "-1"] {
        let xml = format!(
            r#"<w:pPr {NS}><w:numPr><w:ilvl w:val="{v}"/><w:numId w:val="1"/></w:numPr></w:pPr>"#
        );
        let mut rd = XmlReader::new(&xml);
        let Some(XmlEvent::Start(_)) = rd.next_event().unwrap() else {
            panic!()
        };
        let p = read_ppr(&mut rd).unwrap();
        let mut r = n.renderer();
        // На 8-м уровне у multilevel() определения нет, поэтому номера нет, но находка — есть.
        let a = r.next(ParagraphNum {
            direct: p.num.as_ref(),
            ..Default::default()
        });
        assert!(a.is_none(), "{v}");
        assert!(
            r.warnings()
                .iter()
                .any(|w| w.code == NumberingWarningCode::IlvlOutOfRange),
            "{v}"
        );
    }
}

#[test]
fn duplicates_are_reported() {
    let dup_lvl = abs(
        0,
        &(lvl(0, "decimal", "%1.", "") + &lvl(0, "decimal", "%1)", "")),
    );
    let ov = r#"<w:lvlOverride w:ilvl="0"><w:startOverride w:val="3"/></w:lvlOverride><w:lvlOverride w:ilvl="0"><w:startOverride w:val="4"/></w:lvlOverride>"#;
    let n =
        read(&(dup_lvl + &abs(0, &lvl(0, "decimal", "x", "")) + &num(1, 0, ov) + &num(1, 0, "")));
    // Первые определения сохранены.
    assert_eq!(run(&n, &[(1, 0)]), ["3."]);
    let w = n
        .warnings()
        .iter()
        .find(|w| w.code == NumberingWarningCode::NumberingDuplicate)
        .unwrap();
    assert_eq!(w.count, 4);
}

#[test]
fn alternate_content_in_lvl_choice_and_fallback() {
    const MC: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:x="urn:unknown""#;
    let mk = |requires: &str| {
        format!(
            r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><mc:AlternateContent {MC}><mc:Choice Requires="{requires}"><w:numFmt w:val="custom" w:format="001, 002"/></mc:Choice><mc:Fallback><w:numFmt w:val="decimalZero"/></mc:Fallback></mc:AlternateContent><w:lvlText w:val="%1)"/></w:lvl></w:abstractNum>{}"#,
            num(1, 0, "")
        )
    };
    let count = |n: &Numbering| {
        n.warnings()
            .iter()
            .find(|w| w.code == NumberingWarningCode::NumberFormatUnsupported)
            .map(|w| w.count)
    };
    // Choice понятен (w14): прочитан `custom` (одна находка), Fallback пропущен (не вторая).
    let n = read(&mk("w14"));
    assert_eq!(run(&n, &[(1, 0), (1, 0)]), ["1)", "2)"]);
    assert_eq!(count(&n), Some(1));
    // Choice непонятен: берётся Fallback (`decimalZero`), тоже одна находка.
    let n = read(&mk("x"));
    assert_eq!(run(&n, &[(1, 0)]), ["1)"]);
    assert_eq!(count(&n), Some(1));
}

#[test]
fn alternate_content_keeps_other_lvl_children() {
    const MC: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;
    let x = format!(
        r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><mc:AlternateContent {MC}><mc:Choice Requires="w"><w:numFmt w:val="upperRoman"/></mc:Choice></mc:AlternateContent><w:lvlText w:val="%1."/></w:lvl></w:abstractNum>{}"#,
        num(1, 0, "")
    );
    let n = read(&x);
    assert_eq!(run(&n, &[(1, 0)]), ["I."]);
}

#[test]
fn num_style_link_missing_is_separate_from_cycle() {
    let a0 = r#"<w:abstractNum w:abstractNumId="0"><w:numStyleLink w:val="NoSuchStyle"/></w:abstractNum>"#;
    let xml = doc(&(a0.to_owned() + &num(1, 0, "")));
    let n = read_numbering(&xml, &styles_with_numbering_style(), &ThemeFonts::default()).unwrap();
    let codes: Vec<_> = n.warnings().iter().map(|w| w.code).collect();
    assert_eq!(codes, [NumberingWarningCode::NumStyleLinkMissing]);
    assert_eq!(run(&n, &[(1, 0)]), ["-"]);
}

#[test]
fn style_numbering_through_based_on_resolved_by_caller() {
    // Как будет в S1-13: numPr берётся у ближайшего предка по basedOn; ilvl — из уровня по pStyle.
    let styles = read_styles(
        &format!(
            r#"<?xml version="1.0"?><w:styles {NS}>
<w:style w:type="paragraph" w:styleId="Base"><w:name w:val="Base"/><w:pPr><w:numPr><w:numId w:val="4"/></w:numPr></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Child"><w:name w:val="Child"/><w:basedOn w:val="Base"/></w:style>
</w:styles>"#
        ),
        &ThemeFonts::default(),
    )
    .unwrap();
    // Раскрытие по basedOn на стороне вызывающего: у `Child` своего numPr нет, берём у `Base`.
    let base_num = styles.style_num.get(&rdk_model::StyleId::new("Base"));
    let child_num = styles.style_num.get(&rdk_model::StyleId::new("Child"));
    assert!(child_num.is_none());
    let inherited = child_num.or(base_num).unwrap();
    let l0 = lvl(0, "decimal", "%1.", "");
    let l1 = lvl(1, "decimal", "%1.%2.", "<w:pStyle w:val=\"Child\"/>");
    let n = read(&(abs(0, &(l0 + &l1)) + &num(4, 0, "")));
    let mut r = n.renderer();
    let mut one = || {
        r.next(ParagraphNum {
            direct: None,
            style: Some(inherited),
            style_id: Some("Child"),
        })
        .map(|a| (a.label, a.ilvl))
    };
    assert_eq!(one(), Some(("1.1.".to_owned(), 1)));
    assert_eq!(one(), Some(("1.2.".to_owned(), 1)));
}

#[test]
fn lvl_override_without_start_override_keeps_shared_counter() {
    // lvlOverride только с w:lvl не даёт отдельного счётчика, но меняет вид уровня.
    let ov = format!(
        r#"<w:lvlOverride w:ilvl="0">{}</w:lvlOverride>"#,
        lvl(0, "upperLetter", "%1)", "")
    );
    let n = read(&(multilevel() + &num(1, 0, "") + &num(2, 0, &ov)));
    assert_eq!(run(&n, &[(1, 0), (2, 0), (1, 0)]), ["1.", "B)", "3."]);
}

#[test]
fn reference_to_none_and_bullet_levels_is_empty() {
    let l0 = lvl(0, "none", "%1", "");
    let l1 = lvl(1, "bullet", "o", "");
    let l2 = lvl(2, "decimal", "[%1|%2|%3]", "");
    let n = read(&(abs(0, &(l0 + &l1 + &l2)) + &num(1, 0, "")));
    assert_eq!(run(&n, &[(1, 0), (1, 1), (1, 2)]), ["", "o", "[||1]"]);
}

#[test]
fn huge_start_and_roman_overflow_fall_back_to_digits() {
    let l = r#"<w:lvl w:ilvl="0"><w:start w:val="99999999999"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/></w:lvl>"#;
    let n = read(&(abs(0, l) + &num(1, 0, "")));
    let mut r = n.renderer();
    let d = nr(1, 0);
    let a = r
        .next(ParagraphNum {
            direct: Some(&d),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(a.label, "1000000.");
    assert!(
        r.warnings()
            .iter()
            .any(|w| w.code == NumberingWarningCode::NumberFallback)
    );
}

#[test]
fn limits_on_abstract_nums_and_nums() {
    let mut body = String::new();
    for i in 0..5000 {
        let _ = write!(body, r#"<w:abstractNum w:abstractNumId="{i}"/>"#);
    }
    for i in 0..9000 {
        let _ = write!(
            body,
            r#"<w:num w:numId="{i}"><w:abstractNumId w:val="0"/></w:num>"#
        );
    }
    let n = read(&body);
    assert!(n.has_num(8191));
    assert!(!n.has_num(8192));
    assert!(
        n.warnings()
            .iter()
            .any(|w| w.code == NumberingWarningCode::NumberingLimit && w.count == 904 + 808)
    );
}

#[test]
fn wrong_root_is_malformed() {
    let r = read_numbering("<a/>", &ImportedStyles::default(), &ThemeFonts::default());
    assert!(r.is_err());
}

// ---------- образцы S1-03 ----------

/// Метки абзацев `document.xml` (по порядку) для DOCX из репозитория; `-` — без номера.
fn labels_of(path: &str) -> Vec<String> {
    let full = format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(full).expect("образец S1-03 должен быть в репозитории");
    let mut pkg = Package::open(&bytes, &Limits::default()).unwrap();
    let main = pkg.main_part().to_owned();
    let mut part = |suffix: &str| {
        pkg.relationships(&main)
            .unwrap()
            .into_iter()
            .find(|r| r.rel_type.ends_with(suffix))
            .and_then(|r| match r.target {
                Target::Internal(n) => Some(n),
                Target::External(_) => None,
            })
    };
    let styles_name = part("/styles").unwrap();
    let numbering_name = part("/numbering").unwrap();
    let styles = read_styles(
        &pkg.read_xml_part(&styles_name).unwrap(),
        &ThemeFonts::default(),
    )
    .unwrap();
    let numbering = read_numbering(
        &pkg.read_xml_part(&numbering_name).unwrap(),
        &styles,
        &ThemeFonts::default(),
    )
    .unwrap();
    assert!(
        numbering.warnings().is_empty(),
        "{:?}",
        numbering.warnings()
    );
    let xml = pkg.read_xml_part(&main).unwrap();
    let mut r = XmlReader::new(&xml);
    let mut renderer = numbering.renderer();
    let mut out = Vec::new();
    let mut open = false;
    let mut direct: Option<rdk_io_docx::ParsedPPr> = None;
    let flush = |direct: &mut Option<rdk_io_docx::ParsedPPr>,
                 renderer: &mut rdk_io_docx::NumberingRenderer<'_>,
                 out: &mut Vec<String>| {
        let p = direct.take().unwrap_or_default();
        out.push(
            renderer
                .next(ParagraphNum {
                    direct: p.num.as_ref(),
                    ..Default::default()
                })
                .map_or_else(|| "-".to_owned(), |a| a.label),
        );
    };
    while let Some(ev) = r.next_event().unwrap() {
        if let XmlEvent::Start(e) = ev {
            if e.is(rdk_io_docx::props::W_NS, "p") {
                if open {
                    flush(&mut direct, &mut renderer, &mut out);
                }
                open = true;
            } else if open && e.is(rdk_io_docx::props::W_NS, "pPr") {
                direct = Some(read_ppr(&mut r).unwrap());
            }
        }
    }
    if open {
        flush(&mut direct, &mut renderer, &mut out);
    }
    out
}

fn numbered(v: Vec<String>) -> Vec<String> {
    v.into_iter().filter(|s| s != "-").collect()
}

fn letters() -> Vec<String> {
    let l = "абвгдежзиклмнопрстуфхцчшщыэюя";
    let mut v: Vec<String> = l.chars().map(|c| format!("{c})")).collect();
    v.push("аа)".to_owned());
    v
}

#[test]
fn s1_03_spike_file_numbers() {
    let mut want: Vec<String> = [
        "1.", "1.1.", "1.1.1.", "1.1.2.", "1.2.", "2.", "2.1.", "2.2.", "3.",
    ]
    .map(str::to_owned)
    .to_vec();
    want.extend(letters());
    want.extend(["4.", "5.", "5(1).", "6.", "6.1."].map(str::to_owned));
    assert_eq!(
        numbered(labels_of("docs/research/docx-p1/s1-03-spike.docx")),
        want
    );
}

#[test]
fn s1_03_word_file_numbers() {
    // Файл, сохранённый Word после правок заказчика (S1-03), обезличенный (core.xml без автора): «2.3.» после 2.2 и копия «6.2.».
    let got = numbered(labels_of(
        "crates/io_docx/tests/fixtures/s1-03-word-anon.docx",
    ));
    let mut want: Vec<String> = [
        "1.", "1.1.", "1.1.1.", "1.1.2.", "1.2.", "2.", "2.1.", "2.2.", "2.3.", "3.",
    ]
    .map(str::to_owned)
    .to_vec();
    want.extend(letters());
    want.extend(["4.", "5.", "5(1).", "6.", "6.1.", "6.2."].map(str::to_owned));
    assert_eq!(got, want);
}
