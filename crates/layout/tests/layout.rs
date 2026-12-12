//! S0-21: перенос строк, выравнивание, страницы A4 по ГОСТ, корпус 100+ страниц
//! (RISK-1, ED-1, ED-2, ТЗ 9; ADR-0001).

// Интеграционный тест: вспомогательные функции вне #[test] тоже могут паниковать.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{paragraph_text, render, slice_utf16, summary};
use proptest::prelude::*;
use rdk_layout::corpus::{SECTIONS_100_PAGES, synthetic_contract};
use rdk_layout::{
    Align, LayoutCompat, LayoutError, LayoutRequest, LayoutResult, LineBox, PageGeometry,
    ParagraphInput, RunInput, font_set, layout, measure,
};

fn tnr(text: &str) -> RunInput {
    RunInput {
        text: text.to_owned(),
        font_family: "Times New Roman".to_owned(),
        size_half_pt: 28,
        bold: false,
        italic: false,
    }
}

fn para(id: &str, runs: Vec<RunInput>, align: Align) -> ParagraphInput {
    ParagraphInput {
        id: id.to_owned(),
        runs,
        align,
        first_line_indent_emu: 450_000,
        line_spacing240: 240,
        space_before_emu: 0,
        space_after_emu: 0,
    }
}

fn req(paragraphs: Vec<ParagraphInput>) -> LayoutRequest {
    LayoutRequest {
        geometry: PageGeometry::gost_a4(),
        paragraphs,
        compat: LayoutCompat::default(),
    }
}

fn lines_of<'a>(res: &'a LayoutResult, id: &str) -> Vec<&'a LineBox> {
    res.pages
        .iter()
        .flat_map(|p| p.lines.iter())
        .filter(|l| l.paragraph_id == id)
        .collect()
}

const LOREM: &str = "Исполнитель обязуется в срок не позднее 10 (десяти) рабочих дней со дня получения \
письменного уведомления Заказчика устранить выявленные недостатки за свой счёт, а Заказчик обязуется \
принять и оплатить результат работ в порядке, предусмотренном разделом 3 настоящего Договора.";

/// Общие инварианты: строки внутри поля (по ширине и по высоте), страница заполнена (первая
/// строка следующей страницы не помещалась на предыдущей), текст восстанавливается без потерь.
fn check_invariants(r: &LayoutRequest, res: &LayoutResult) {
    let g = r.geometry;
    let left = i64::from(g.margin_left_emu);
    let right = i64::from(g.width_emu - g.margin_right_emu);
    let top = i64::from(g.margin_top_emu);
    let bottom = i64::from(g.height_emu - g.margin_bottom_emu);
    let para_of = |id: &str| r.paragraphs.iter().find(|p| p.id == id).unwrap();
    let mut prev_last: Option<&LineBox> = None;
    for (i, page) in res.pages.iter().enumerate() {
        assert_eq!(page.index as usize, i);
        let mut prev_bottom = top;
        for (j, l) in page.lines.iter().enumerate() {
            let p = para_of(&l.paragraph_id);
            let min_left = left + i64::from(p.first_line_indent_emu.min(0));
            let x = i64::from(l.x_emu);
            let (t, h) = (i64::from(l.top_emu), i64::from(l.height_emu));
            assert!(x >= min_left, "строка левее поля: {l:?}");
            assert!(
                x + i64::from(l.width_emu) <= right,
                "строка шире поля: {l:?}"
            );
            assert!(t >= prev_bottom, "строки не перекрываются: {l:?}");
            assert!((t..=t + h).contains(&i64::from(l.baseline_emu)), "{l:?}");
            if j > 0 {
                assert!(t + h <= bottom, "строка ниже нижнего поля: {l:?}");
            }
            prev_bottom = t + h;
            assert!(l.extra_word_spacing_emu >= 0);
            // bodyEnd: внутри диапазона, после него — только висячие пробелы и разрывы.
            assert!(l.start <= l.body_end && l.body_end <= l.end, "{l:?}");
            let tail = slice_utf16(&paragraph_text(p), l.body_end, l.end);
            assert!(
                tail.chars().all(|c| c == ' '
                    || matches!(
                        c,
                        '\n' | '\r'
                            | '\u{000B}'
                            | '\u{000C}'
                            | '\u{0085}'
                            | '\u{2028}'
                            | '\u{2029}'
                    )),
                "{l:?}"
            );
            if l.hyphen {
                let text = paragraph_text(p);
                assert!(
                    slice_utf16(&text, l.start, l.end).ends_with('\u{00AD}'),
                    "{l:?}"
                );
            }
        }
        // Первая строка этой страницы не помещалась на предыдущей (как считает раскладка:
        // интервал после абзаца «съедается» у низа, интервал перед — добавляется).
        if let (Some(last), Some(first)) = (prev_last, page.lines.first()) {
            let mut y = i64::from(last.top_emu) + i64::from(last.height_emu);
            if first.paragraph_id != last.paragraph_id {
                y = (y + i64::from(para_of(&last.paragraph_id).space_after_emu)).min(bottom);
                y += i64::from(para_of(&first.paragraph_id).space_before_emu);
            }
            assert!(
                y + i64::from(first.height_emu) > bottom,
                "страница {i} недозаполнена"
            );
        }
        prev_last = page.lines.last().or(prev_last);
    }
    for p in &r.paragraphs {
        let text = paragraph_text(p);
        let lines = lines_of(res, &p.id);
        assert!(!lines.is_empty(), "у абзаца нет строк");
        let mut pos = 0u32;
        let mut joined = String::new();
        for l in &lines {
            assert_eq!(l.start, pos, "строки абзаца идут подряд");
            assert!(l.end >= l.start);
            joined.push_str(&slice_utf16(&text, l.start, l.end));
            pos = l.end;
        }
        assert_eq!(pos as usize, text.encode_utf16().count());
        assert_eq!(joined, text, "текст абзаца восстанавливается без потерь");
    }
}

#[test]
fn alignments_and_first_line_indent() {
    let r = req(vec![
        para("left", vec![tnr(LOREM)], Align::Left),
        para("center", vec![tnr(LOREM)], Align::Center),
        para("right", vec![tnr(LOREM)], Align::Right),
        para("justify", vec![tnr(LOREM)], Align::Justify),
    ]);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    let g = r.geometry;
    let left = g.margin_left_emu;
    let right = g.width_emu - g.margin_right_emu;
    for id in ["left", "center", "right", "justify"] {
        let lines = lines_of(&res, id);
        assert!(lines.len() >= 3, "{id}");
        // Абзацный отступ 1,25 см на первой строке (ТЗ 9, ГОСТ 3.4).
        if id == "left" || id == "justify" {
            assert_eq!(lines[0].x_emu, left + 450_000);
            assert_eq!(lines[1].x_emu, left);
        }
        if id == "right" {
            for l in &lines {
                assert_eq!(l.x_emu + l.width_emu, right);
            }
        }
        if id == "center" {
            let l = lines[1];
            let free_left = l.x_emu - left;
            let free_right = right - (l.x_emu + l.width_emu);
            assert!((free_left - free_right).abs() <= 1);
        }
        if id == "justify" {
            let (last, rest) = lines.split_last().unwrap();
            for l in rest {
                assert!(l.extra_word_spacing_emu > 0);
                // Правый край ровный с точностью до остатка деления на число пробелов.
                assert!(right - (l.x_emu + l.width_emu) < 20, "{l:?}");
            }
            assert_eq!(
                last.extra_word_spacing_emu, 0,
                "последняя строка не растягивается"
            );
        }
    }
    // Переносы одинаковы при любом выравнивании.
    let ranges = |id: &str| {
        lines_of(&res, id)
            .iter()
            .map(|l| (l.start, l.end))
            .collect::<Vec<_>>()
    };
    assert_eq!(ranges("left"), ranges("justify"));
    assert_eq!(ranges("left"), ranges("center"));
}

#[test]
fn nbsp_never_breaks_and_soft_hyphen_breaks_with_hyphen() {
    let fonts = font_set().unwrap();
    // Длинный текст с числами через неразрывный пробел: «3 500 000» не разрывается.
    let mut text = String::new();
    for i in 0..60 {
        text.push_str(&format!("сумма {i}\u{00A0}500\u{00A0}000 рублей "));
    }
    let r = req(vec![para(
        "nbsp",
        vec![tnr(text.trim_end())],
        Align::Justify,
    )]);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    let t = paragraph_text(&r.paragraphs[0]);
    for l in lines_of(&res, "nbsp") {
        let s = slice_utf16(&t, l.start, l.end);
        assert!(!s.ends_with('\u{00A0}'));
        assert!(!s.starts_with("500") && !s.starts_with("000"), "{s}");
    }

    // Мягкий перенос: слово переносится по U+00AD, ширина строки включает дефис.
    let word = "пред\u{00AD}усмот\u{00AD}рен\u{00AD}ных";
    let mut found = false;
    for n in 1..40 {
        let text = format!("{} {word} конец", "ааа ".repeat(n).trim_end());
        let r = req(vec![para("shy", vec![tnr(&text)], Align::Left)]);
        let res = layout(&r).unwrap();
        check_invariants(&r, &res);
        let lines = lines_of(&res, "shy");
        let first = slice_utf16(&text, lines[0].start, lines[0].end);
        if lines.len() > 1 && first.ends_with('\u{00AD}') {
            assert!(lines[0].hyphen, "разрыв на мягком переносе помечен");
            let visible = first.replace('\u{00AD}', "") + "-";
            let m = measure(fonts, &visible, "Times New Roman", 28, false, false).unwrap();
            assert_eq!(i64::from(lines[0].width_emu), m.width_emu);
            assert!(lines[1..].iter().all(|l| !l.hyphen));
            found = true;
            break;
        }
        assert!(
            lines.iter().all(|l| !l.hyphen),
            "дефис только при разрыве на U+00AD"
        );
    }
    assert!(found, "перенос по мягкому переносу не встретился");
}

/// Мягкий перенос в конце абзаца, перед `\n` и перед пробелом: дефиса нет, ширина без него.
#[test]
fn soft_hyphen_without_break_has_no_hyphen() {
    let fonts = font_set().unwrap();
    for text in [
        "слово\u{00AD}",
        "слово\u{00AD}\nдалее",
        "слово\u{00AD} далее",
    ] {
        let r = req(vec![para("s", vec![tnr(text)], Align::Left)]);
        let res = layout(&r).unwrap();
        check_invariants(&r, &res);
        let first = lines_of(&res, "s")[0];
        assert!(!first.hyphen, "{text:?}");
        let m = measure(fonts, "слово", "Times New Roman", 28, false, false).unwrap();
        if !text.contains(' ') {
            assert_eq!(i64::from(first.width_emu), m.width_emu, "{text:?}");
        }
    }
}

#[test]
fn forced_break_and_empty_paragraph() {
    let r = req(vec![
        para(
            "br",
            vec![tnr("первая строка\nвторая строка")],
            Align::Justify,
        ),
        para("empty", vec![], Align::Left),
        para("tail", vec![tnr("строка\n")], Align::Left),
        para("only", vec![tnr("\n")], Align::Left),
    ]);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    let br = lines_of(&res, "br");
    assert_eq!(br.len(), 2);
    // Как в Word по умолчанию: строка перед Shift+Enter растягивается по ширине.
    assert!(br[0].extra_word_spacing_emu > 0);
    assert_eq!(br[0].x_emu + br[0].width_emu, 7_200_000);
    assert_eq!(
        br[1].extra_word_spacing_emu, 0,
        "последняя строка не растягивается"
    );
    let empty = lines_of(&res, "empty");
    assert_eq!(empty.len(), 1);
    assert_eq!((empty[0].start, empty[0].end), (0, 0));
    // Высота пустой строки — по Times New Roman 14 (2355/2048 × 177 800).
    assert_eq!(empty[0].height_emu, 2355 * 177_800 / 2048);
    // `\n` в конце абзаца даёт дополнительную пустую строку [len..len), как <w:br/> в Word.
    let tail: Vec<_> = lines_of(&res, "tail")
        .iter()
        .map(|l| (l.start, l.end))
        .collect();
    assert_eq!(tail, [(0, 7), (7, 7)]);
    let only: Vec<_> = lines_of(&res, "only")
        .iter()
        .map(|l| (l.start, l.end))
        .collect();
    assert_eq!(only, [(0, 1), (1, 1)]);
}

/// Параметр совместимости `doNotExpandShiftReturn`: строка перед `\n` не растягивается.
#[test]
fn compat_do_not_expand_shift_return() {
    let mut r = req(vec![para(
        "br",
        vec![tnr("первая строка\nвторая строка")],
        Align::Justify,
    )]);
    r.compat.do_not_expand_shift_return = true;
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    assert_eq!(lines_of(&res, "br")[0].extra_word_spacing_emu, 0);
}

/// Ведущие пробелы перед длинным словом не выносятся на отдельную пустую строку.
#[test]
fn leading_spaces_stay_with_long_word() {
    let text = format!("   {}", "а".repeat(200));
    let mut p = para("lead", vec![tnr(&text)], Align::Left);
    p.first_line_indent_emu = 0;
    let r = req(vec![p]);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    let lines = lines_of(&res, "lead");
    assert!(lines[0].end > 3, "первая строка содержит начало слова");
}
#[test]
fn long_word_is_cut_by_clusters() {
    let word = "а".repeat(200);
    let r = req(vec![para("long", vec![tnr(&word)], Align::Justify)]);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    assert!(lines_of(&res, "long").len() >= 2);
}

#[test]
fn line_height_and_pages_follow_gost_geometry() {
    // 1,0 / 1,5 при 14 пт: высота строки = 16,1 пт × множитель.
    let mut p = para("p", vec![tnr(&LOREM.repeat(40))], Align::Justify);
    p.line_spacing240 = 360;
    let r = req(vec![p]);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    let single = 2355 * 177_800 / 2048;
    let l = &res.pages[0].lines[0];
    assert_eq!(i64::from(l.height_emu), single * 360 / 240);
    // Первая строка начинается от верхнего поля 20 мм.
    let half_leading = (i64::from(l.height_emu) - (1825 + 443) * 177_800 / 2048) / 2;
    assert!(
        (i64::from(l.baseline_emu) - (720_000 + half_leading + 1825 * 177_800 / 2048)).abs() <= 1
    );
    assert!(res.pages.len() >= 2);
    // Страница заполнена: следующая строка не помещалась бы над нижним полем 20 мм.
    let bottom = i64::from(r.geometry.height_emu - r.geometry.margin_bottom_emu);
    let page0 = &res.pages[0];
    let n = page0.lines.len() as i64;
    assert_eq!(n, (bottom - 720_000) / i64::from(l.height_emu));
}

#[test]
fn space_before_is_suppressed_at_top_of_next_page() {
    let mut paragraphs = Vec::new();
    for i in 0..80 {
        let mut p = para(&format!("p{i}"), vec![tnr("Короткий абзац.")], Align::Left);
        p.space_before_emu = 152_400; // 12 пт
        paragraphs.push(p);
    }
    let r = req(paragraphs);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    assert!(res.pages.len() >= 2);
    let first0 = &res.pages[0].lines[0];
    let first1 = &res.pages[1].lines[0];
    assert_eq!(first1.baseline_emu + 152_400, first0.baseline_emu);
}

#[test]
fn rejects_invalid_arguments() {
    let mut r = req(vec![para("x", vec![tnr("текст")], Align::Left)]);
    r.paragraphs[0].runs[0].size_half_pt = 0;
    assert!(matches!(layout(&r), Err(LayoutError::InvalidArgument(_))));
    let mut r = req(vec![para("x", vec![tnr("секретный текст")], Align::Left)]);
    r.geometry.margin_left_emu = r.geometry.width_emu;
    let err = layout(&r).unwrap_err().to_string();
    assert!(
        !err.contains("секретный"),
        "в сообщении нет текста документа (NFR-5)"
    );
    let r = req(vec![para("", vec![tnr("т")], Align::Left)]);
    assert!(layout(&r).is_err());
    // Выступ не левее края листа: -30 мм допустимо, -30 мм - 1 EMU — нет.
    let mut r = req(vec![para("x", vec![tnr("т")], Align::Left)]);
    r.paragraphs[0].first_line_indent_emu = -r.geometry.margin_left_emu;
    assert!(layout(&r).is_ok());
    r.paragraphs[0].first_line_indent_emu -= 1;
    assert!(layout(&r).is_err());
    // Общий лимит числа абзацев запроса.
    let many: Vec<_> = (0..=rdk_layout::types::MAX_PARAGRAPHS)
        .map(|i| para(&i.to_string(), vec![], Align::Left))
        .collect();
    assert!(matches!(
        layout(&req(many)),
        Err(LayoutError::InvalidArgument(_))
    ));
}

/// Подробный снимок небольшого документа: перенос, выравнивания, стили, страницы (K2).
#[test]
fn snapshot_small_document() {
    let r = synthetic_contract(2, 7);
    let res = layout(&r).unwrap();
    check_invariants(&r, &res);
    insta::assert_snapshot!(render(&r, &res));
}

/// Корпус 100+ страниц: сводка по страницам и хэш всей геометрии (K2).
#[test]
fn snapshot_corpus_100_pages() {
    let r = synthetic_contract(SECTIONS_100_PAGES, 2026);
    let res = layout(&r).unwrap();
    assert!(res.pages.len() >= 100, "страниц: {}", res.pages.len());
    check_invariants(&r, &res);
    // Детерминизм: повторная раскладка даёт ту же геометрию.
    let again = layout(&r).unwrap();
    assert_eq!(res.pages, again.pages);
    insta::assert_snapshot!(summary(&res));
}

/// K4: полная раскладка 100 страниц ≤ 500 мс. Порог проверяется только в release
/// (`cargo test --release -p rdk-layout --test layout -- --ignored k4`).
#[test]
#[ignore = "замер K4, запускать в release"]
fn k4_layout_100_pages_under_500ms() {
    let r = synthetic_contract(SECTIONS_100_PAGES, 2026);
    let _ = layout(&r).unwrap(); // прогрев: загрузка шрифтов
    let mut best = u32::MAX;
    for _ in 0..5 {
        let res = layout(&r).unwrap();
        best = best.min(res.timings.total_us);
    }
    if !cfg!(debug_assertions) {
        assert!(best <= 500_000, "K4: {best} мкс");
    }
}

fn arb_run() -> impl Strategy<Value = RunInput> {
    let word = prop::sample::select(vec![
        "Договор",
        "сторон",
        "3\u{00A0}500\u{00A0}000",
        "«Цена»",
        "–",
        "—",
        "№\u{00A0}01-09/Д",
        "пред\u{00AD}усмот\u{00AD}рен",
        "административно-хозяйственной",
        "a",
        "WWWWWWWWWW",
        "ё",
        "\n",
        "  ",
        "(1,5\u{00A0}%)",
        "ааааааааааааааааааааааааааааааааааааааааааааааааааа",
    ]);
    (
        prop::collection::vec(word, 0..40),
        prop::sample::select(vec!["Times New Roman", "Arial", "Courier New", "Calibri"]),
        prop::sample::select(vec![16u16, 24, 26, 28, 40]),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(words, family, size, bold, italic)| RunInput {
            text: words.join(" "),
            font_family: family.to_owned(),
            size_half_pt: size,
            bold,
            italic,
        })
}

fn arb_paragraph() -> impl Strategy<Value = ParagraphInput> {
    (
        prop::collection::vec(arb_run(), 0..4),
        prop::sample::select(vec![
            Align::Left,
            Align::Center,
            Align::Right,
            Align::Justify,
        ]),
        prop::sample::select(vec![0, 450_000, -360_000, -1_080_000, 1_000_000]),
        prop::sample::select(vec![240u16, 276, 360]),
        0..300_000i32,
        0..300_000i32,
    )
        .prop_map(
            |(runs, align, indent, spacing, before, after)| ParagraphInput {
                id: String::new(),
                runs,
                align,
                first_line_indent_emu: indent,
                line_spacing240: spacing,
                space_before_emu: before,
                space_after_emu: after,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Ни одна строка не выходит за ширину поля; текст абзаца восстанавливается из строк.
    #[test]
    fn lines_fit_and_text_is_lossless(paragraphs in prop::collection::vec(arb_paragraph(), 1..12)) {
        let paragraphs = paragraphs
            .into_iter()
            .enumerate()
            .map(|(i, mut p)| { p.id = format!("p{i}"); p })
            .collect();
        let r = req(paragraphs);
        let res = layout(&r).unwrap();
        check_invariants(&r, &res);
    }
}
