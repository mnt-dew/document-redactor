//! Кандидаты в номера по ряду соседей, ложные номера, восстановление UUID (S1-16).
//! Все тексты вымышлены.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, id};
use rdk_model::{Ce, CeKind, SeqIds, SourceDocument};
use rdk_parser::{BuildOptions, Built, FindingCode, StructureMap, build_tree, outline};

fn build_with(src: &SourceDocument, map: Option<&StructureMap>) -> Built {
    let mut ids = SeqIds::starting_at(5000);
    let opts = BuildOptions {
        id_map: map,
        ..BuildOptions::default()
    };
    build_tree(src, &opts, &mut ids).expect("дерево проходит validate")
}

fn build(src: &SourceDocument) -> Built {
    build_with(src, None)
}

/// Положение с главами I–X: одиночные римские I, V, X принимаются по ряду соседей, а «Х. Харитонов»
/// (кириллическая «Х») посреди текста главы VII — нет.
fn regulation_i_to_x() -> SourceDocument {
    let mut b = B::new();
    b.head("ПОЛОЖЕНИЕ о порядке работы комиссии");
    b.p("I. Общие положения")
        .p("1. Комиссия создается приказом руководителя.")
        .p("II. Основные понятия")
        .p("2. Понятия применяются в значениях, установленных Положением.")
        .p("III. Состав комиссии")
        .p("3. В состав комиссии входит пять человек.")
        .p("IV. Полномочия комиссии")
        .p("4. Комиссия рассматривает обращения работников.")
        .p("V. Права и обязанности")
        .p("5. Члены комиссии вправе запрашивать документы.")
        .p("VI. Порядок заседаний")
        .p("6. Заседания проводятся ежемесячно.")
        .p("VII. Принятие решений")
        .p("7. Решения принимаются большинством голосов.")
        .p("Х. Харитонов, секретарь комиссии, ведет протокол заседания.")
        .p("VIII. Отчетность")
        .p("8. Комиссия отчитывается ежегодно.")
        .p("IX. Ответственность")
        .p("9. Члены комиссии несут ответственность по закону.")
        .p("X. Заключительные положения")
        .p("10. Положение вступает в силу со дня утверждения.");
    b.src()
}

#[test]
fn single_roman_chapters_by_neighbour_series() {
    let built = build(&regulation_i_to_x());
    let o = outline(&built.document);
    insta::assert_snapshot!("regulation_i_x", &o);
    for ch in ["I", "V", "X"] {
        assert!(
            o.contains(&format!("section {ch} «")),
            "нет главы {ch}:\n{o}"
        );
    }
    // «Х. Харитонов» — не глава: текст остался абзацем пункта 7.
    assert!(!o.contains("Харитонов"), "{o}");
    let ch7 = built
        .document
        .body
        .iter()
        .find(|c| c.number.as_ref().is_some_and(|n| n.text == "VII"))
        .expect("глава VII");
    let last = ch7.children.last().expect("потомки");
    let found = last.children.iter().any(|p| {
        p.content
            .as_ref()
            .is_some_and(|c| format!("{c:?}").contains("Харитонов"))
    });
    assert!(found, "текст «Х. Харитонов…» потерян");
}

#[test]
fn lone_roman_without_series_is_text() {
    // «I. Ivanov» и «Раздел 1 Договора изложить…» без ряда и без признаков заголовка — текст.
    let mut b = B::new();
    b.p("Автор: ")
        .p("I. Ivanov подписал акт.")
        .p("Раздел 1 Договора изложить в следующей редакции:")
        .p("1. Предмет.");
    let built = build(&b.src());
    let o = outline(&built.document);
    assert!(!o.contains("section I"), "{o}");
    assert!(!o.contains("section 1 «Договора"), "{o}");
}

#[test]
fn bold_lone_roman_is_chapter() {
    let mut b = B::new();
    b.bold("I. Общие положения")
        .p("1. Положение применяется всеми работниками.");
    let o = outline(&build(&b.src()).document);
    assert!(o.contains("section I «Общие положения»"), "{o}");
}

#[test]
fn lowercase_after_number_is_suspicious() {
    let mut b = B::new();
    b.p("1. Первый пункт договора.")
        .p("12.1. настоящего договора, а также иных документов.")
        .p("2. Второй пункт договора.")
        .p("2.1. в течение пяти дней Покупатель обязан принять товар.");
    let built = build(&b.src());
    let o = outline(&built.document);
    // «12.1.» — не продолжение ряда: остался текстом абзаца пункта 1; «2.1.» начинает ряд — номер.
    assert!(!o.contains("point 12.1"), "{o}");
    assert!(o.contains("point 2.1"), "{o}");
    let f: Vec<_> = built
        .findings
        .iter()
        .filter(|f| f.code == FindingCode::FalseNumberSuspected)
        .collect();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].paragraph, Some(1));
    assert!(f[0].ce.is_some());
}

/// Все идентификаторы дерева в порядке обхода: (вид, номер, id).
fn flat(doc: &rdk_model::Document) -> Vec<(CeKind, String, rdk_model::CeId)> {
    let mut v = Vec::new();
    doc.walk(&mut |ce: &Ce, _| {
        v.push((
            ce.kind,
            ce.number
                .as_ref()
                .map(|n| n.text.clone())
                .unwrap_or_default(),
            ce.id,
        ));
    });
    v
}

/// Договор из двух разделов; `ids` — UUID закладок по порядку обхода дерева `first`
/// (раздел 1, пункт 1.1 + его абзац, пункт 1.2 + абзац, раздел 2, пункт 2.1 + абзац);
/// `lost` — у пункта 1.1 закладки нет, а текст заменён целиком (S1-03).
fn contract_with_ids(first: &Built, lost: bool) -> SourceDocument {
    let by = |k: CeKind, num: &str| {
        let all = flat(&first.document);
        let pos = all
            .iter()
            .position(|x| x.0 == k && x.1 == num)
            .expect("СЕ в первом импорте");
        (all[pos].2, all.get(pos + 1).map(|x| x.2))
    };
    let mut b = B::new();
    let (s1, _) = by(CeKind::Section, "1");
    let (p11, a11) = by(CeKind::Point, "1.1");
    let (p12, a12) = by(CeKind::Point, "1.2");
    let (s2, _) = by(CeKind::Section, "2");
    let (p21, a21) = by(CeKind::Point, "2.1");
    let pt = |p, a: Option<rdk_model::CeId>| {
        vec![
            (p, Some(CeKind::Point)),
            (a.expect("абзац"), Some(CeKind::Paragraph)),
        ]
    };
    b.head("ДОГОВОР № 1");
    b.pbi("1. Предмет", &[(s1, Some(CeKind::Section))]);
    if lost {
        b.p("1.1. Совершенно новый текст пункта, заменивший прежний целиком.");
    } else {
        b.pbi("1.1. Продавец передает здание.", &pt(p11, a11));
    }
    b.pbi("1.2. Покупатель принимает здание.", &pt(p12, a12));
    b.pbi("2. Цена", &[(s2, Some(CeKind::Section))]);
    b.pbi("2.1. Цена здания составляет 1 рубль.", &pt(p21, a21));
    b.src()
}

#[test]
fn text_replaced_whole_bookmark_lost_uuid_restored_by_map() {
    // Первый импорт даёт карту; затем «Word» заменил текст пункта 1.1 целиком и удалил закладку.
    let first = build(&contract_with_ids_plain());
    let map = StructureMap::from_document(&first.document);
    let edited = contract_with_ids(&first, true);
    let built = build_with(&edited, Some(&map));
    assert_eq!(
        flat(&built.document),
        flat(&first.document),
        "UUID, в том числе пункта 1.1"
    );
    assert!(
        built
            .findings
            .iter()
            .all(|f| f.code != FindingCode::IdNotRestored),
        "{:?}",
        built.findings
    );
    // Без карты тот же документ получает для пункта 1.1 новые UUID.
    let no_map = build_tree(
        &edited,
        &BuildOptions::default(),
        &mut SeqIds::starting_at(9000),
    )
    .expect("ok");
    let (a, b) = (flat(&no_map.document), flat(&first.document));
    let differ = a.iter().zip(&b).filter(|(x, y)| x.2 != y.2).count();
    // Заголовок и его абзац в этом документе без закладок; плюс пункт 1.1 и его абзац.
    assert_eq!(differ, 4);
}

fn contract_with_ids_plain() -> SourceDocument {
    let mut b = B::new();
    b.head("ДОГОВОР № 1")
        .p("1. Предмет")
        .p("1.1. Продавец передает здание.")
        .p("1.2. Покупатель принимает здание.")
        .p("2. Цена")
        .p("2.1. Цена здания составляет 1 рубль.");
    b.src()
}

#[test]
fn all_bookmarks_present_need_no_map() {
    let first = build(&contract_with_ids_plain());
    let all = build(&contract_with_ids(&first, false));
    assert_eq!(flat(&all.document), flat(&first.document));
}

#[test]
fn no_map_means_new_uuid_without_findings() {
    let first = build(&contract_with_ids_plain());
    let built = build(&contract_with_ids(&first, true));
    assert!(
        built
            .findings
            .iter()
            .all(|f| f.code != FindingCode::IdNotRestored)
    );
}

#[test]
fn ambiguous_gap_gives_finding() {
    // В карте между якорями два пункта, в документе — один без закладки и с другим номером.
    let first = build(&contract_with_ids_plain());
    let map = StructureMap::from_document(&first.document);
    let ids = flat(&first.document);
    let sec = |n: &str| {
        ids.iter()
            .find(|x| x.0 == CeKind::Section && x.1 == n)
            .expect("раздел")
            .2
    };
    let mut b = B::new();
    b.head("ДОГОВОР № 1")
        .pbi("1. Предмет", &[(sec("1"), Some(CeKind::Section))])
        .p("1.7. Единственный пункт раздела после правки.")
        .pbi("2. Цена", &[(sec("2"), Some(CeKind::Section))])
        .p("2.1. Цена здания составляет 1 рубль.");
    let built = build_with(&b.src(), Some(&map));
    assert!(
        built
            .findings
            .iter()
            .any(|f| f.code == FindingCode::IdNotRestored),
        "{:?}",
        built.findings
    );
}

#[test]
fn duplicate_bookmark_gives_finding_and_new_uuid() {
    let mut b = B::new();
    b.pb(
        "1. Пункт договора.",
        &[(7, Some(CeKind::Point)), (8, Some(CeKind::Paragraph))],
    );
    let mut src = b.src();
    if let rdk_model::SourceBlock::Paragraph(p) = &mut src.blocks[0] {
        p.bookmarks[0].duplicate = true;
    }
    let built = build(&src);
    assert!(
        built
            .findings
            .iter()
            .any(|f| f.code == FindingCode::BookmarkDuplicate)
    );
    assert_ne!(built.document.body[0].id, id(7));
    assert_eq!(built.document.body[0].children[0].id, id(8));
}

#[test]
fn anchor_with_other_kind_in_map_is_not_accepted() {
    // Закладка вида «раздел» на пункте по карте — пункт: идентификатор не берётся из закладки.
    let mut a = B::new();
    a.p("1. Пункт договора.");
    let first = build(&a.src());
    let mut map = StructureMap::from_document(&first.document);
    // В карте: id(7) — пункт. В документе закладка с id(7) вида «раздел» — не якорь.
    map.entries[0].id = id(7);
    let mut b = B::new();
    b.pb("1. Предмет", &[(7, Some(CeKind::Section))]);
    let built = build_with(&b.src(), Some(&map));
    assert_ne!(built.document.body[0].id, id(7));
}
