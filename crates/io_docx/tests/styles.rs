//! Стили и форматирование (S1-11): фикстуры собираются в тестах.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fmt::Write as _;

use rdk_io_docx::xml::{XmlEvent, XmlReader};
use rdk_io_docx::{
    ImportedStyles, Package, StyleWarningCode, Target, ThemeFonts, read_compat, read_ppr, read_rpr,
    read_styles, read_theme_fonts,
};
use rdk_model::container::Limits;
use rdk_model::{
    LayoutCompat, LineRule, LineSpacing, ParagraphProps, StyleId, StyleKind, TextAlign, Underline,
    VertAlign, mm,
};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn styles_xml(body: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><w:styles {NS}>{body}</w:styles>"#)
}

/// Типичный `styles.xml` Word: id переименованы, имена сохранены; есть latentStyles и стиль таблицы.
const WORD_LIKE: &str = r#"
<w:docDefaults>
  <w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:cs="Times New Roman"/><w:sz w:val="28"/><w:szCs w:val="28"/><w:lang w:val="ru-RU"/></w:rPr></w:rPrDefault>
  <w:pPrDefault><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/><w:jc w:val="both"/></w:pPr></w:pPrDefault>
</w:docDefaults>
<w:latentStyles w:defLockedState="0"><w:lsdException w:name="Normal" w:uiPriority="0"/></w:latentStyles>
<w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="character" w:default="1" w:styleId="a0"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/></w:style>
<w:style w:type="table" w:default="1" w:styleId="a1"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="paragraph" w:styleId="a4"><w:name w:val="Пункт"/><w:basedOn w:val="a"/>
  <w:pPr><w:keepNext/><w:ind w:firstLine="709" w:left="0" w:right="-10"/><w:spacing w:before="120" w:after="60" w:line="360" w:lineRule="auto"/></w:pPr>
  <w:rPr><w:b/><w:color w:val="1f497d"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="a5"><w:name w:val="Заголовок раздела"/><w:basedOn w:val="a4"/>
  <w:pPr><w:jc w:val="center"/><w:ind w:firstLine="0"/></w:pPr><w:rPr><w:b w:val="0"/><w:caps/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Custom"><w:name w:val="Моя врезка"/><w:basedOn w:val="a"/>
  <w:pPr><w:ind w:left="1134" w:hanging="567"/><w:spacing w:line="400" w:lineRule="exact"/></w:pPr>
  <w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/><w:sz w:val="20"/><w:i/><w:u w:val="single"/><w:vertAlign w:val="superscript"/><w:highlight w:val="yellow"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Strong1"><w:name w:val="Strong"/><w:basedOn w:val="a0"/><w:rPr><w:b/><w:strike/></w:rPr></w:style>
"#;

fn id(s: &str) -> StyleId {
    StyleId::new(s)
}

/// Итоговые свойства стиля — текстом для снимков.
fn describe(s: &rdk_io_docx::ImportedStyles, style: &str) -> String {
    let p = &s.profile;
    let sid = id(style);
    let rp = p.resolve_paragraph(Some(&sid), &ParagraphProps::default());
    let rr = p.resolve_run(Some(&sid), None, &rdk_model::RunProps::default());
    let mut o = String::new();
    writeln!(o, "{style}: {rp:?}").unwrap();
    writeln!(o, "{style}: {rr:?}").unwrap();
    o
}

#[test]
fn word_like_styles_map_by_name_and_resolve() {
    let s = read(&styles_xml(WORD_LIKE));
    // Стили профиля распознаны по w:name, а не по styleId (a4 → point, a → normal).
    assert_eq!(s.ids["a4"], id("point"));
    assert_eq!(s.ids["a"], id("normal"));
    assert_eq!(s.ids["a5"], id("sectionHeading"));
    assert_eq!(s.ids["Custom"], id("Custom"));
    assert_eq!(s.default_paragraph, Some(id("normal")));
    assert_eq!(s.default_character, Some(id("a0")));
    // Стиль таблицы пропущен, latentStyles пропущены.
    assert!(!s.ids.contains_key("a1"));
    assert_eq!(s.profile.styles.len(), 6);
    assert_eq!(s.profile.styles[&id("point")].based_on, Some(id("normal")));
    assert_eq!(
        s.profile.styles[&id("sectionHeading")].based_on,
        Some(id("point"))
    );
    assert_eq!(s.profile.styles[&id("Strong1")].kind, StyleKind::Character);
    // В фикстуре есть `w:caps`: его нет в модели.
    assert_eq!(
        s.warnings,
        vec![rdk_io_docx::StyleWarning {
            code: StyleWarningCode::FormatDropped,
            count: 1
        }]
    );

    let mut out = String::new();
    writeln!(out, "defaults p: {:?}", s.profile.paragraph_defaults).unwrap();
    writeln!(out, "defaults r: {:?}", s.profile.run_defaults).unwrap();
    for st in ["normal", "point", "sectionHeading", "Custom"] {
        out.push_str(&describe(&s, st));
    }
    insta::assert_snapshot!("word_like_resolved", out);
}

#[test]
fn units_and_rules() {
    let s = read(&styles_xml(WORD_LIKE));
    let rp = s
        .profile
        .resolve_paragraph(Some(&id("point")), &ParagraphProps::default());
    // 709 твип = 450 215 EMU (1,25 см ≈ 450 000); 120 твип = 6 pt.
    assert_eq!(rp.first_line, 709 * 635);
    assert_eq!(rp.indent_right, -10 * 635);
    assert_eq!(rp.space_before, 120 * 635);
    assert_eq!(
        rp.line_spacing,
        LineSpacing {
            rule: LineRule::Auto,
            value: 360
        }
    );
    assert!(rp.keep_next);
    assert_eq!(rp.align, TextAlign::Justify);
    let rc = s
        .profile
        .resolve_paragraph(Some(&id("Custom")), &ParagraphProps::default());
    // hanging → отрицательный первый отступ.
    assert_eq!(rc.indent_left, 1134 * 635);
    assert_eq!(rc.first_line, -567 * 635);
    assert_eq!(
        rc.line_spacing,
        LineSpacing {
            rule: LineRule::Exact,
            value: 400 * 635
        }
    );
    let rr = s
        .profile
        .resolve_run(Some(&id("Custom")), None, &rdk_model::RunProps::default());
    assert_eq!(rr.font, "Arial");
    assert_eq!(rr.size, 20);
    assert!(rr.italic);
    assert_eq!(rr.underline, Underline::Single);
    assert_eq!(rr.vert_align, VertAlign::Superscript);
    // Цвет — верхним регистром; `w:b w:val="0"` отключает наследованный жирный.
    let rh = s
        .profile
        .resolve_run(Some(&id("point")), None, &rdk_model::RunProps::default());
    assert_eq!(rh.color.as_deref(), Some("1F497D"));
    assert!(rh.bold);
    let rs = s.profile.resolve_run(
        Some(&id("sectionHeading")),
        None,
        &rdk_model::RunProps::default(),
    );
    assert!(!rs.bold);
    // Стиль символа поверх стиля абзаца.
    let rch = s.profile.resolve_run(
        Some(&id("point")),
        Some(&id("Strong1")),
        &rdk_model::RunProps::default(),
    );
    assert!(rch.strike);
    let _ = mm(1);
}

#[test]
fn based_on_cycle_does_not_hang() {
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="A"><w:name w:val="A"/><w:basedOn w:val="B"/><w:rPr><w:sz w:val="30"/></w:rPr></w:style>
           <w:style w:type="paragraph" w:styleId="B"><w:name w:val="B"/><w:basedOn w:val="C"/></w:style>
           <w:style w:type="paragraph" w:styleId="C"><w:name w:val="C"/><w:basedOn w:val="A"/></w:style>
           <w:style w:type="paragraph" w:styleId="S"><w:name w:val="S"/><w:basedOn w:val="S"/></w:style>
           <w:style w:type="paragraph" w:styleId="M"><w:name w:val="M"/><w:basedOn w:val="нет"/></w:style>"#,
    );
    let s = read(&xml);
    assert!(
        s.warnings
            .iter()
            .any(|w| w.code == StyleWarningCode::StyleCycle)
    );
    // Цепочки конечны, resolve завершается.
    for (sid, st) in &s.profile.styles {
        let mut cur = st.based_on.as_ref();
        let mut n = 0;
        while let Some(c) = cur {
            n += 1;
            assert!(n < 10, "{sid}");
            cur = s.profile.styles[c].based_on.as_ref();
        }
    }
    let rr = s
        .profile
        .resolve_run(Some(&id("A")), None, &rdk_model::RunProps::default());
    assert_eq!(rr.size, 30);
    assert_eq!(s.profile.styles[&id("M")].based_on, None);
    assert_eq!(s.profile.styles[&id("S")].based_on, None);
}

#[test]
fn values_clamped_with_warning() {
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="X"><w:name w:val="X"/>
        <w:pPr><w:spacing w:before="-5" w:line="99999" w:lineRule="auto"/><w:ind w:left="999999999"/></w:pPr>
        <w:rPr><w:sz w:val="0"/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="Y"><w:name w:val="Y"/><w:pPr><w:spacing w:line="0" w:lineRule="atLeast"/></w:pPr><w:rPr><w:sz w:val="40000"/></w:rPr></w:style>"#,
    );
    let s = read(&xml);
    let x = &s.profile.styles[&id("X")];
    assert_eq!(x.paragraph.space_before, Some(0));
    assert_eq!(
        x.paragraph.line_spacing,
        Some(LineSpacing {
            rule: LineRule::Auto,
            value: 2400
        })
    );
    assert_eq!(x.paragraph.indent_left, Some(rdk_model::MAX_PAGE_SIDE));
    assert_eq!(x.run.size, Some(1));
    let y = &s.profile.styles[&id("Y")];
    assert_eq!(y.paragraph.line_spacing, Some(LineSpacing::SINGLE));
    assert_eq!(y.run.size, Some(3276));
    let w = s
        .warnings
        .iter()
        .find(|w| w.code == StyleWarningCode::PropsClamped)
        .unwrap();
    assert_eq!(w.count, 6);
}

#[test]
fn vanish_maps_to_hidden_with_warning() {
    let xml = styles_xml(
        r#"<w:docDefaults><w:rPrDefault><w:rPr><w:vanish/></w:rPr></w:rPrDefault></w:docDefaults>
        <w:style w:type="paragraph" w:styleId="H"><w:name w:val="H"/><w:rPr><w:vanish w:val="1"/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="V"><w:name w:val="V"/><w:rPr><w:specVanish/></w:rPr></w:style>"#,
    );
    let s = read(&xml);
    assert_eq!(s.profile.styles[&id("H")].run.hidden, Some(true));
    assert_eq!(s.profile.styles[&id("V")].run.hidden, Some(true));
    assert_eq!(s.profile.run_defaults.hidden, Some(true));
    // `hiddenText` по стилям не выдаётся: находка по содержимому (S1-13).
    assert!(s.warnings.is_empty());
}

#[test]
fn style_ids_do_not_collide_and_duplicates_ignored() {
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="point"><w:name w:val="Чужой"/></w:style>
        <w:style w:type="paragraph" w:styleId="a4"><w:name w:val="Пункт"/></w:style>
        <w:style w:type="paragraph" w:styleId="a4"><w:name w:val="Дубль"/></w:style>"#,
    );
    let s = read(&xml);
    // Стиль профиля получает свой id; чужой `point` не вытесняет его.
    assert_eq!(s.ids["a4"], id("point"));
    assert_ne!(s.ids["point"], id("point"));
    assert!(
        s.warnings
            .iter()
            .any(|w| w.code == StyleWarningCode::StyleDuplicate)
    );
    assert_eq!(s.profile.styles.len(), 2);
}

#[test]
fn empty_and_bad_root() {
    let s = read(&styles_xml(""));
    assert!(s.profile.styles.is_empty());
    assert!(read_styles("<w:other xmlns:w=\"x\"/>", &ThemeFonts::default()).is_err());
}

fn first_child_ppr(xml: &str) -> rdk_io_docx::ParsedPPr {
    let mut r = XmlReader::new(xml);
    while let Some(ev) = r.next_event().unwrap() {
        if let XmlEvent::Start(e) = ev
            && e.name.local == "pPr"
        {
            return read_ppr(&mut r).unwrap();
        }
    }
    panic!("нет pPr");
}

#[test]
fn direct_ppr_and_rpr() {
    let p = first_child_ppr(&format!(
        r#"<w:p {NS}><w:pPr><w:pStyle w:val="a4"/><w:keepNext w:val="0"/><w:keepLines/><w:pageBreakBefore/><w:widowControl w:val="false"/>
        <w:numPr><w:ilvl w:val="1"/><w:numId w:val="7"/></w:numPr><w:jc w:val="right"/>
        <w:ind w:start="100" w:end="200" w:hanging="50" w:firstLine="999"/><w:rPr><w:b/><w:sz w:val="99"/></w:rPr></w:pPr></w:p>"#
    ));
    assert_eq!(p.style.as_deref(), Some("a4"));
    assert_eq!(p.props.keep_next, Some(false));
    assert_eq!(p.props.keep_lines, Some(true));
    assert_eq!(p.props.page_break_before, Some(true));
    assert_eq!(p.props.widow_control, Some(false));
    assert_eq!(p.props.align, Some(TextAlign::Right));
    assert_eq!(p.props.indent_left, Some(100 * 635));
    assert_eq!(p.props.indent_right, Some(200 * 635));
    // hanging перекрывает firstLine.
    assert_eq!(p.props.first_line, Some(-50 * 635));
    let n = p.num.unwrap();
    assert_eq!((n.num_id, n.ilvl), (Some(7), Some(1)));

    let xml = format!(
        r#"<w:r {NS}><w:rPr><w:rStyle w:val="Strong1"/><w:rFonts w:ascii="Cambria" w:hAnsi="Calibri"/><w:b/><w:i w:val="off"/><w:u/><w:color w:val="auto"/><w:vertAlign w:val="subscript"/><w:highlight w:val="darkGray"/><w:sz w:val="24"/></w:rPr></w:r>"#
    );
    let mut r = XmlReader::new(&xml);
    r.next_event().unwrap();
    r.next_event().unwrap();
    let rp = read_rpr(&mut r, &ThemeFonts::default()).unwrap();
    assert_eq!(rp.style.as_deref(), Some("Strong1"));
    assert_eq!(rp.props.font.as_deref(), Some("Calibri"));
    assert_eq!(rp.props.bold, Some(true));
    assert_eq!(rp.props.italic, Some(false));
    assert_eq!(rp.props.underline, Some(Underline::Single));
    assert_eq!(rp.props.color, None);
    assert_eq!(rp.props.vert_align, Some(VertAlign::Subscript));
    assert_eq!(rp.props.highlight, Some(rdk_model::Highlight::DarkGray));
    assert_eq!(rp.props.size, Some(24));
}

#[test]
fn compat_from_settings() {
    let xml = format!(
        r#"<w:settings {NS}><w:zoom w:percent="100"/><w:compat><w:doNotExpandShiftReturn/><w:spaceForUL/>
        <w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/>
        <w:compatSetting w:name="other" w:uri="x" w:val="1"/></w:compat></w:settings>"#
    );
    assert_eq!(
        read_compat(&xml).unwrap(),
        LayoutCompat {
            do_not_expand_shift_return: true,
            compatibility_mode: Some(15)
        }
    );
    let off = format!(
        r#"<w:settings {NS}><w:compat><w:doNotExpandShiftReturn w:val="0"/></w:compat></w:settings>"#
    );
    assert_eq!(read_compat(&off).unwrap(), LayoutCompat::default());
    assert_eq!(
        read_compat(&format!("<w:settings {NS}/>")).unwrap(),
        LayoutCompat::default()
    );
}

/// Эталон `dkp-zdanie-ds1` (обезличенный, S1-04): стили и совместимость читаются целиком.
#[test]
fn golden_dkp_styles() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/dkp-zdanie-ds1/before.docx"
    );
    let bytes = std::fs::read(path).expect("эталон dkp-zdanie-ds1 должен быть в репозитории");
    let mut pkg = Package::open(&bytes, &Limits::default()).unwrap();
    let main = pkg.main_part().to_owned();
    let rel = |pkg: &mut Package<'_>, suffix: &str| {
        pkg.relationships(&main)
            .unwrap()
            .into_iter()
            .find(|r| r.rel_type.ends_with(suffix))
            .and_then(|r| match r.target {
                Target::Internal(n) => Some(n),
                Target::External(_) => None,
            })
    };
    let styles_part = rel(&mut pkg, "/relationships/styles").expect("styles.xml");
    let theme = rel(&mut pkg, "/relationships/theme")
        .map(|n| read_theme_fonts(&pkg.read_xml_part(&n).unwrap()).unwrap())
        .unwrap_or_default();
    let s = read_styles(&pkg.read_xml_part(&styles_part).unwrap(), &theme).unwrap();
    s.profile.validate().unwrap();
    let compat = rel(&mut pkg, "/relationships/settings")
        .map(|n| read_compat(&pkg.read_xml_part(&n).unwrap()).unwrap());

    let mut out = String::new();
    writeln!(out, "defaults p: {:?}", s.profile.paragraph_defaults).unwrap();
    writeln!(out, "defaults r: {:?}", s.profile.run_defaults).unwrap();
    writeln!(out, "default paragraph: {:?}", s.default_paragraph).unwrap();
    writeln!(out, "compat: {compat:?}").unwrap();
    writeln!(out, "warnings: {:?}", s.warnings).unwrap();
    for (sid, st) in &s.profile.styles {
        writeln!(
            out,
            "{sid} [{}] {:?} basedOn={:?} p={:?} r={:?}",
            st.name, st.kind, st.based_on, st.paragraph, st.run
        )
        .unwrap();
    }
    insta::assert_snapshot!("golden_dkp_styles", out);
}

/// Читает стили без темы и проверяет инвариант: профиль проходит `validate()`.
fn read(xml: &str) -> ImportedStyles {
    read_with(xml, &ThemeFonts::default())
}

fn read_with(xml: &str, theme: &ThemeFonts) -> ImportedStyles {
    let s = read_styles(xml, theme).unwrap();
    s.profile.validate().unwrap();
    s
}

fn rpr_of(inner: &str, theme: &ThemeFonts) -> rdk_io_docx::ParsedRPr {
    let xml = format!("<w:r {NS}><w:rPr>{inner}</w:rPr></w:r>");
    let mut r = XmlReader::new(&xml);
    r.next_event().unwrap();
    r.next_event().unwrap();
    read_rpr(&mut r, theme).unwrap()
}

#[test]
fn font_slots_hansi_then_ascii_cs_ignored() {
    let t = ThemeFonts::default();
    let p = rpr_of(r#"<w:rFonts w:cs="Arial" w:eastAsia="MS Mincho"/>"#, &t);
    assert_eq!(p.props.font, None);
    let p = rpr_of(r#"<w:rFonts w:ascii="A" w:hAnsi="B" w:cs="C"/>"#, &t);
    assert_eq!(p.props.font.as_deref(), Some("B"));
    let p = rpr_of(r#"<w:rFonts w:ascii="A" w:cs="C"/>"#, &t);
    assert_eq!(p.props.font.as_deref(), Some("A"));
}

const THEME_XML: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;

#[test]
fn theme_fonts_beat_explicit_and_resolve() {
    let theme = read_theme_fonts(THEME_XML).unwrap();
    assert_eq!(theme.major.as_deref(), Some("Calibri Light"));
    assert_eq!(theme.minor.as_deref(), Some("Calibri"));
    // Word 2013+: docDefaults с minorHAnsi, заголовок с majorHAnsi; тема главнее явного имени.
    let xml = styles_xml(
        r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>
        <w:style w:type="paragraph" w:styleId="H1"><w:name w:val="heading 1"/><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi" w:ascii="Arial" w:hAnsi="Arial"/></w:rPr></w:style>"#,
    );
    let s = read_with(&xml, &theme);
    assert_eq!(s.profile.run_defaults.font.as_deref(), Some("Calibri"));
    assert_eq!(
        s.profile.styles[&id("H1")].run.font.as_deref(),
        Some("Calibri Light")
    );
    assert!(s.warnings.is_empty());
    // Темы нет: предупреждение, шрифт не задан (база).
    let s = read(&xml);
    assert_eq!(s.profile.run_defaults.font, None);
    let w = s
        .warnings
        .iter()
        .find(|w| w.code == StyleWarningCode::ThemeMissing)
        .unwrap();
    assert_eq!(w.count, 2);
    assert!(read_theme_fonts("<x/>").is_err());
}

#[test]
fn numbering_data_is_kept() {
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="L1"><w:name w:val="List 1"/><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="5"/></w:numPr></w:pPr></w:style>
        <w:style w:type="numbering" w:styleId="NS"><w:name w:val="Моя нумерация"/><w:pPr><w:numPr><w:numId w:val="9"/></w:numPr></w:pPr></w:style>"#,
    );
    let s = read(&xml);
    let n = s.style_num[&id("L1")];
    assert_eq!((n.num_id, n.ilvl), (Some(5), Some(1)));
    assert_eq!(s.numbering_styles["NS"].num.unwrap().num_id, Some(9));
    // Стиль нумерации в профиль не попадает.
    assert!(!s.profile.styles.contains_key(&id("NS")));
}

#[test]
fn style_id_normalized_and_invalid_dropped() {
    let xml = styles_xml(
        "<w:style w:type=\"paragraph\" w:styleId=\"e\u{301}\u{1}x\"><w:name w:val=\"A\"/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"\"><w:name w:val=\"B\"/></w:style>\
         <w:style w:type=\"paragraph\"><w:name w:val=\"C\"/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"D\"><w:name w:val=\"D\"/><w:basedOn w:val=\"нет\"/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"E\"><w:name w:val=\"E\"/><w:basedOn w:val=\"Ch\"/></w:style>\
         <w:style w:type=\"character\" w:styleId=\"Ch\"><w:name w:val=\"Ch\"/></w:style>",
    );
    let s = read(&xml);
    assert!(s.ids.contains_key("éx"), "{:?}", s.ids.keys());
    let count = |c| s.warnings.iter().find(|w| w.code == c).map(|w| w.count);
    assert_eq!(count(StyleWarningCode::StyleIdInvalid), Some(2));
    assert_eq!(count(StyleWarningCode::BasedOnInvalid), Some(2));
    assert_eq!(s.profile.styles[&id("E")].based_on, None);
}

#[test]
fn aliases_fallback_and_whitespace() {
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="X1"><w:name w:val="Мой  стиль"/><w:aliases w:val="Foo, Пункт  "/></w:style>
        <w:style w:type="paragraph" w:styleId="X2"><w:name w:val="Заголовок   раздела"/></w:style>"#,
    );
    let s = read(&xml);
    assert_eq!(s.ids["X1"], id("point"));
    assert_eq!(s.ids["X2"], id("sectionHeading"));
    assert_eq!(s.profile.styles[&id("point")].name, "Мой стиль");
}

#[test]
fn collision_suffix_underscore() {
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="point"><w:name w:val="Чужой"/></w:style>
        <w:style w:type="paragraph" w:styleId="a4"><w:name w:val="Пункт"/></w:style>"#,
    );
    let s = read(&xml);
    assert_eq!(s.ids["point"], id("point_2"));
}

#[test]
fn strict_units_strike_and_dropped_formats() {
    let t = ThemeFonts::default();
    let p = rpr_of(r#"<w:sz w:val="12pt"/>"#, &t);
    assert_eq!(p.props.size, None);
    assert_eq!(p.report.bad_values, 1);
    let p = rpr_of(r#"<w:dstrike/><w:strike w:val="0"/>"#, &t);
    assert_eq!(p.props.strike, Some(true));
    let p = rpr_of(r#"<w:strike/><w:dstrike w:val="0"/>"#, &t);
    assert_eq!(p.props.strike, Some(true));
    let p = rpr_of(r#"<w:caps/><w:smallCaps w:val="0"/>"#, &t);
    assert_eq!(p.report.dropped, 1);
    let xml = styles_xml(
        r#"<w:style w:type="paragraph" w:styleId="S"><w:name w:val="S"/><w:pPr><w:ind w:left="1cm"/></w:pPr><w:rPr><w:caps/></w:rPr></w:style>"#,
    );
    let s = read(&xml);
    let codes: Vec<_> = s.warnings.iter().map(|w| w.code).collect();
    assert!(codes.contains(&StyleWarningCode::BadValue));
    assert!(codes.contains(&StyleWarningCode::FormatDropped));
}

mod garbage {
    use super::*;
    use proptest::prelude::*;

    fn pick(items: &'static [&'static str]) -> impl Strategy<Value = &'static str> {
        prop::sample::select(items)
    }

    prop_compose! {
        fn style()(
            ty in pick(&["paragraph", "character", "numbering", "table", "x"]),
            sid in pick(&["a", "b", "c", "", "e\u{301}", "x  y", "point", "a4", "a&#9;b", "&#xA;"]),
            name in pick(&["Пункт", "Normal", "  Пункт ", "Подпункт", "", "Заголовок   раздела", "q"]),
            based in pick(&["a", "b", "c", "zz", "point", ""]),
            left in any::<i64>(),
            line in any::<i64>(),
            rule in pick(&["auto", "exact", "atLeast", "bad"]),
            sz in any::<i64>(),
            color in pick(&["auto", "1f497d", "zzz", "12345", "FFFFFF"]),
            font in pick(&["Arial", "", "A\u{301}&#9;b"]),
        ) -> String {
            format!(
                r#"<w:style w:type="{ty}" w:styleId="{sid}"><w:name w:val="{name}"/><w:basedOn w:val="{based}"/><w:pPr><w:numPr><w:numId w:val="{left}"/></w:numPr><w:ind w:left="{left}" w:hanging="{line}"/><w:spacing w:line="{line}" w:lineRule="{rule}" w:before="{sz}"/></w:pPr><w:rPr><w:sz w:val="{sz}"/><w:color w:val="{color}"/><w:rFonts w:ascii="{font}"/></w:rPr></w:style>"#
            )
        }
    }

    proptest! {
        /// Любой разобранный `styles.xml` даёт профиль, проходящий `validate()`.
        #[test]
        fn imported_profile_always_validates(styles in prop::collection::vec(style(), 0..12)) {
            let xml = styles_xml(&styles.concat());
            let s = read_styles(&xml, &ThemeFonts::default())
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert!(s.profile.validate().is_ok());
        }
    }
}

#[test]
fn unresolved_theme_falls_back_to_explicit_name() {
    let p = rpr_of(
        r#"<w:rFonts w:hAnsiTheme="majorHAnsi" w:hAnsi="Arial"/>"#,
        &ThemeFonts::default(),
    );
    assert_eq!(p.props.font.as_deref(), Some("Arial"));
    assert_eq!(p.report.theme_missing, 1);
    // Элементы темы чужого пространства имён не принимаются.
    let bad = THEME_XML.replace(
        "<a:latin typeface=\"Calibri\"/>",
        "<x:latin xmlns:x=\"urn:x\" typeface=\"Zzz\"/>",
    );
    assert_eq!(read_theme_fonts(&bad).unwrap().minor, None);
}
