//! S0-34, приёмка: у поставляемых шрифтов 0 расхождений ширин на рабочем наборе
//! с Times New Roman / Arial / Courier New (ADR-0002, п. 2). Работает на любой ОС: эталон —
//! таблицы ширин в `tools/font-metrics/reference/` (сами шрифты Microsoft не нужны).

// Интеграционный тест: вспомогательные функции вне #[test] тоже могут паниковать.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use rdk_tool_font_metrics::{Style, compare, load_table, read_file, width_table, working_set};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn check(reference: &str, candidate: &str) {
    let ws = working_set();
    for style in Style::ALL {
        let r = load_table(&root().join("tools/font-metrics/reference").join(format!(
            "{}-{}.json",
            reference.replace(' ', ""),
            style.file_suffix()
        )))
        .unwrap();
        let file = format!("{candidate}-{}.ttf", style.file_suffix());
        let data = read_file(&root().join("assets/fonts").join(&file)).unwrap();
        let c = width_table(candidate, style, &file, &data, &ws).unwrap();
        let cmp = compare(&r, &c, &ws);
        assert!(cmp.missing_in_reference.is_empty(), "{reference} {style:?}");
        assert!(
            cmp.is_exact(),
            "{candidate} {style:?}: нет {:?}, расхождения {:?}",
            cmp.missing_in_candidate,
            cmp.mismatches
        );
        assert_eq!(cmp.checked, ws.len());
        assert_eq!(
            r.vertical, c.vertical,
            "{candidate} {style:?}: вертикальные метрики"
        );
        assert_eq!(r.units_per_em, c.units_per_em);
    }
}

#[test]
fn pt_astra_serif_matches_times_new_roman() {
    check("Times New Roman", "PTAstraSerif");
}

#[test]
fn liberation_sans_matches_arial() {
    check("Arial", "LiberationSans");
}

#[test]
fn liberation_mono_matches_courier_new() {
    check("Courier New", "LiberationMono");
}
