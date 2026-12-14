//! Построение дерева СЕ: синтетический корпус, снимки `outline()`, правила PARSE-1/PARSE-2 (S1-16).
//! Все тексты вымышлены.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, bold, id, para};
use rdk_model::{
    CeKind, CeStatus, Document, Inline, SeqIds, SourceBlock, SourceDocument, SourceFootnote,
    StyleProfile,
};
use rdk_parser::{BuildOptions, Built, build_tree, outline};

fn build(src: &SourceDocument) -> Built {
    let mut ids = SeqIds::starting_at(1000);
    build_tree(src, &BuildOptions::default(), &mut ids).expect("дерево проходит validate")
}

fn out(src: &SourceDocument) -> String {
    outline(&build(src).document)
}

fn contract() -> SourceDocument {
    let mut b = B::new();
    b.head("ДОГОВОР купли-продажи здания № 01/Д")
        .p("г. Новоградск\t\t\t\t24.09.2026")
        .p("Общество с ограниченной ответственностью «Ромашка», именуемое в дальнейшем «Продавец», с одной стороны, и Иванов Иван Иванович, именуемый в дальнейшем «Покупатель», с другой стороны, заключили настоящий Договор о нижеследующем:")
        .p("Стороны вместе именуются «Стороны».")
        .p("1. Предмет Договора")
        .p("1.1. Продавец обязуется передать в собственность Покупателя здание, а Покупатель обязуется принять и оплатить его.")
        .p("1.2. Здание принадлежит Продавцу на праве собственности.")
        .p("2. Цена и порядок расчетов")
        .p("2.1. Цена здания составляет 5 000 000 рублей.")
        .p("2.2. Покупатель оплачивает здание в следующем порядке:")
        .p("а) аванс – в течение трех дней;")
        .p("б) остаток – в течение десяти дней.")
        .p("Просрочка оплаты влечет начисление пени.")
        .p("3. Права и обязанности Сторон")
        .p("3.1. Продавец обязан:")
        .p("3.1.1. передать здание по акту;")
        .p("3.1.2. передать документы на здание.")
        .p("3.2. Покупатель обязан принять здание.")
        .p("4. Адреса и реквизиты Сторон")
        .table(&[&["Продавец", "Покупатель"], &["ООО «Ромашка»", "Иванов И.И."]])
        .p("Подписи Сторон")
        .table(&[&["Директор ____________ / П.П. Петров /", "____________ / И.И. Иванов /"]])
        .p("Приложение № 1")
        .bold("Акт приема-передачи")
        .p("1. Продавец передал, а Покупатель принял здание.")
        .p("2. Претензий нет.");
    b.src()
}

#[test]
fn contract_outline() {
    insta::assert_snapshot!("contract", out(&contract()));
}

#[test]
fn contract_sections_points_and_zones() {
    let built = build(&contract());
    let d = &built.document;
    assert_eq!(built.kind, rdk_model::DocKind::Dogovor);
    let kinds: Vec<CeKind> = d.body.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [
            CeKind::Title,
            CeKind::Header,
            CeKind::Preamble,
            CeKind::Section,
            CeKind::Section,
            CeKind::Section,
            CeKind::Section,
            CeKind::Signatures,
            CeKind::Appendix
        ]
    );
    // Пункт 2.2 с подпунктами а), б); абзац без номера после них — абзац последней СЕ.
    let sec2 = &d.body[4];
    assert_eq!(sec2.children[1].kind, CeKind::Point);
    assert_eq!(sec2.children[1].children.len(), 3);
    // Номер — свойство СЕ, в тексте абзаца его нет.
    let Some(text) = sec2.children[0].children[0].content.as_ref() else {
        panic!("нет содержимого")
    };
    assert_eq!(
        text,
        &vec![Inline::text("Цена здания составляет 5 000 000 рублей.")]
    );
    assert_eq!(
        sec2.heading,
        Some(vec![Inline::text("Цена и порядок расчетов")])
    );
}

#[test]
fn regulation_with_chapters() {
    let mut b = B::new();
    b.head("ПОЛОЖЕНИЕ об отпусках работников")
        .p("I. Общие положения")
        .p("1. Настоящее Положение определяет порядок предоставления отпусков.")
        .p("2. Отпуск предоставляется ежегодно.")
        .p("II. Порядок предоставления")
        .p("3. Отпуск предоставляется по графику.")
        .p("1) график утверждается до 15 декабря;")
        .p("а) приказом руководителя;")
        .p("б) с учетом мнения работников;")
        .p("2) график доводится до сведения работников.")
        .p("4. Отпуск может быть разделен на части.")
        .p("III. Заключительные положения")
        .p("5. Положение вступает в силу со дня утверждения.")
        .p("IV. Ответственность")
        .p("6. Ответственность определяется законом.")
        .p("V. Контроль")
        .p("7. Контроль осуществляет заместитель руководителя.");
    insta::assert_snapshot!("regulation", out(&b.src()));
}

#[test]
fn order() {
    let mut b = B::new();
    b.head("ПРИКАЗ № 5")
        .p("г. Москва\t\t05.10.2026")
        .p("Об утверждении Положения об отпусках")
        .p("ПРИКАЗЫВАЮ:")
        .p("1. Утвердить Положение об отпусках согласно приложению.")
        .p("2. Признать утратившим силу приказ от 01.02.2020 № 3.")
        .p("3. Контроль за исполнением приказа оставляю за собой.")
        .p("Директор ____________ П.П. Петров");
    insta::assert_snapshot!("order", out(&b.src()));
}

#[test]
fn order_points_never_sections() {
    // «1. Утвердить Положение» коротко и без точки, но в приказе это пункт, а не раздел.
    let mut b = B::new();
    b.head("ПРИКАЗ № 7")
        .p("1. Утвердить Положение")
        .p("2. Создать комиссию")
        .p("3. Контроль оставляю за собой");
    let o = out(&b.src());
    assert!(!o.contains("section"), "{o}");
    assert!(o.contains("point 3 ¶1"), "{o}");
}

#[test]
fn document_without_numbering() {
    let mut b = B::new();
    b.head("СПРАВКА")
        .p("Настоящая справка выдана Иванову Ивану Ивановичу в том, что он работает в организации.")
        .p("Справка выдана для предъявления по месту требования.")
        .table(&[&["Должность", "Оклад"], &["Инженер", "100 000"]])
        .p("Конец документа.");
    insta::assert_snapshot!("no_numbering", out(&b.src()));
}

#[test]
fn heading_vs_point_by_features() {
    // PARSE-2: «2. Цена и порядок расчетов» — заголовок (коротко, без точки);
    // «2.1. Цена здания…» — пункт (точка, длинный текст).
    let o = out(&contract());
    assert!(
        o.contains("section 2 «Цена и порядок расчетов» ¶0")
            || o.contains("section 2 «Цена и порядок расчетов»\n")
    );
    assert!(o.contains("point 2.1 ¶1"));
}

#[test]
fn contract_with_dotted_first_level_points_has_no_sections() {
    let mut b = B::new();
    b.head("ДОГОВОР № 3")
        .p("1. Продавец обязуется передать товар Покупателю в срок до 01.12.2026.")
        .p("2. Покупатель обязуется оплатить товар в течение пяти дней после передачи.")
        .p("3. Договор вступает в силу с момента подписания Сторонами.");
    let o = out(&b.src());
    assert!(!o.contains("section"), "{o}");
}

#[test]
fn word_numbers_make_sections() {
    let mut b = B::new();
    b.head("ПОЛОЖЕНИЕ о комиссии")
        .p("Глава 1. Общие положения")
        .p("1. Комиссия создается приказом руководителя.")
        .p("Статья 2")
        .bold("Состав комиссии")
        .p("2. Комиссия состоит из пяти человек.");
    let o = out(&b.src());
    assert!(o.contains("section 1 «Общие положения»"), "{o}");
    // «Статья 2» и наименование отдельным абзацем — одна СЕ.
    assert!(o.contains("section 2 «Состав комиссии»"), "{o}");
}

#[test]
fn repealed_text_is_kept() {
    let mut b = B::new();
    b.head("ПОЛОЖЕНИЕ о комиссии")
        .p("I. Общие положения")
        .p("1. Утратил силу.")
        .p("2. Комиссия создается приказом.")
        .p("Утратил силу.")
        .p("II. Порядок работы")
        .p("3. Исключен.");
    let built = build(&b.src());
    let o = outline(&built.document);
    assert!(o.contains("point 1 ¶1 [утратил силу]"), "{o}");
    assert!(o.contains("point 3 ¶1 [исключён]"), "{o}");
    let p1 = &built.document.body[1].children[0];
    assert_eq!(p1.status, CeStatus::Repealed);
    // Текст сохранён.
    assert_eq!(
        p1.children[0].content,
        Some(vec![Inline::text("Утратил силу.")])
    );
    // Неномерованный абзац «Утратил силу.» — тоже статус.
    let sec = &built.document.body[1];
    assert_eq!(sec.children[1].children[1].status, CeStatus::Repealed);
}

#[test]
fn footnotes_are_attached_and_temporary_ids_replaced() {
    let mut b = B::new();
    let tmp = id(900);
    let mut p = para(vec![
        Inline::text("1. Пункт со сноской."),
        Inline::FootnoteRef { id: tmp },
    ]);
    p.index = 0;
    b.raw(p);
    let mut f = B::new();
    f.p("Текст сноски.");
    b.footnotes.push(SourceFootnote {
        id: tmp,
        temporary: true,
        blocks: f.blocks.clone(),
    });
    let mut src = b.src();
    // Сноска не может делить номер блока с абзацем тела.
    if let Some(SourceBlock::Paragraph(p)) = src.footnotes[0].blocks.first_mut() {
        p.index = 100;
    }
    let built = build(&src);
    let d = &built.document;
    assert_eq!(d.footnotes.len(), 1);
    assert_ne!(d.footnotes[0].id, tmp);
    let text = d.body[0].children[0].content.as_ref().expect("абзац");
    assert!(text.contains(&Inline::FootnoteRef {
        id: d.footnotes[0].id
    }));
}

#[test]
fn tables_belong_to_current_ce() {
    let mut b = B::new();
    b.p("1. Условия поставки:")
        .table(&[&["Товар", "Цена"], &["Стол", "100"]])
        .p("2. Прочие условия.");
    let o = out(&b.src());
    assert_eq!(o, "point 1 ¶1\n  table 2×2\npoint 2 ¶1\n");
}

#[test]
fn bookmark_kind_hint_beats_features() {
    // По признакам «3.» — раздел (коротко, без точки), но закладка вида «пункт» главнее.
    let mut b = B::new();
    b.head("ДОГОВОР № 1")
        .pb("1. Предмет", &[(1, Some(CeKind::Section))])
        .pb(
            "1.1. Текст пункта.",
            &[(2, Some(CeKind::Point)), (3, Some(CeKind::Paragraph))],
        )
        .pb(
            "2. Цена",
            &[(4, Some(CeKind::Point)), (5, Some(CeKind::Paragraph))],
        );
    let built = build(&b.src());
    let o = outline(&built.document);
    assert!(o.contains("section 1 «Предмет»"), "{o}");
    assert!(o.contains("point 2 ¶1"), "{o}");
    // Идентификаторы — из закладок.
    let sec = &built.document.body[1];
    assert_eq!(sec.id, id(1));
    assert_eq!(sec.children[0].id, id(2));
    assert_eq!(sec.children[0].children[0].id, id(3));
}

#[test]
fn style_profile_features_are_used() {
    // Профиль передаётся в признаки; без жирности и без точки короткое «1.» — заголовок.
    let profile = StyleProfile::gost_default();
    let mut ids = SeqIds::new();
    let mut b = B::new();
    b.head("ДОГОВОР № 1")
        .p("1. Предмет")
        .p("1.1. Продавец передает товар.");
    let opts = BuildOptions {
        profile: Some(&profile),
        ..BuildOptions::default()
    };
    let built = build_tree(&b.src(), &opts, &mut ids).expect("ok");
    assert!(outline(&built.document).contains("section 1 «Предмет»"));
}

#[test]
fn numbered_title_in_table_header() {
    // Шапка таблицей «место, дата».
    let mut b = B::new();
    b.head("ДОГОВОР № 12")
        .table(&[&["г. Новоградск", "24.09.2026"]])
        .p("1.1. Текст пункта.");
    let o = out(&b.src());
    assert!(
        o.starts_with("title\n  paragraph\nheader\n  table 1×2\n"),
        "{o}"
    );
}

#[test]
fn doc_with_only_bold_para_has_title() {
    let mut b = B::new();
    b.raw(para(vec![bold("ПРАВИЛА внутреннего распорядка")]))
        .p("Правила обязательны для всех работников.");
    let d = build(&b.src()).document;
    assert_eq!(d.body[0].kind, CeKind::Title);
}

#[allow(dead_code)]
fn _doc(_: &Document) {}
