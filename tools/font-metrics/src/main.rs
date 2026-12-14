//! `font-metrics` — утилита прототипа P-5 (RISK-5, ADR-0002, план этапа 0 S0-34).
//!
//! Команды:
//! - `extract --system-fonts <каталог> --out <каталог>` — извлечь из системных шрифтов Microsoft
//!   (Times New Roman, Arial, Courier New) таблицы ширин рабочего и расширенного набора
//!   в JSON. Сами файлы Microsoft никуда не копируются (лицензия).
//! - `compare --reference <каталог JSON> --candidates <каталог .ttf> [--report <файл.md>]` —
//!   сравнить шрифты-кандидаты с таблицами эталона; код выхода 1, если у пары
//!   PT Astra Serif / Liberation есть расхождения на рабочем наборе.
#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rdk_tool_font_metrics::{
    MetricsError, PAIRINGS, Style, StyleComparison, WidthTable, char_key, compare, embedding_info,
    extended_set, license_info, load_table, read_file, text_width_emu_14pt, width_table,
    working_set,
};

/// Обезличенная строка для оценки суммарного расхождения на строке (без кернинга).
const SAMPLE: &str = "Стороны договорились изложить пункт 3.1 Договора № 01-09/Д в следующей редакции: «Цена составляет 3 500 000 (три миллиона пятьсот тысяч) рублей» – без НДС.";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "ошибка: {e}");
            ExitCode::from(2)
        }
    }
}

fn arg_value(args: &[String], name: &str) -> Option<PathBuf> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
}

fn required(args: &[String], name: &str) -> Result<PathBuf, MetricsError> {
    arg_value(args, name).ok_or_else(|| MetricsError::Usage(format!("не указан параметр {name}")))
}

fn run() -> Result<ExitCode, MetricsError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("extract") => {
            extract(
                &required(&args, "--system-fonts")?,
                &required(&args, "--out")?,
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Some("compare") => compare_cmd(
            &required(&args, "--reference")?,
            &required(&args, "--candidates")?,
            arg_value(&args, "--report").as_deref(),
        ),
        _ => Err(MetricsError::Usage(
            "использование: font-metrics extract --system-fonts <dir> --out <dir> | \
             font-metrics compare --reference <dir> --candidates <dir> [--report <file.md>]"
                .to_owned(),
        )),
    }
}

fn all_chars() -> Vec<char> {
    let mut v = working_set();
    v.extend(extended_set());
    v.sort_unstable();
    v.dedup();
    v
}

fn reference_json_name(reference: &str, style: Style) -> String {
    format!(
        "{}-{}.json",
        reference.replace(' ', ""),
        style.file_suffix()
    )
}

fn write_file(path: &Path, data: &[u8]) -> Result<(), MetricsError> {
    std::fs::write(path, data).map_err(|source| MetricsError::Io {
        path: path.display().to_string(),
        source,
    })
}

fn extract(system: &Path, out: &Path) -> Result<(), MetricsError> {
    std::fs::create_dir_all(out).map_err(|source| MetricsError::Io {
        path: out.display().to_string(),
        source,
    })?;
    let chars = all_chars();
    let mut done = std::collections::BTreeSet::new();
    for p in PAIRINGS {
        for (i, style) in Style::ALL.into_iter().enumerate() {
            let file = p.reference_files[i];
            if !done.insert(file) {
                continue;
            }
            let data = read_file(&system.join(file))?;
            let table = width_table(p.reference, style, file, &data, &chars)?;
            let json = serde_json::to_vec_pretty(&table).map_err(|source| MetricsError::Json {
                path: file.to_owned(),
                source,
            })?;
            let target = out.join(reference_json_name(p.reference, style));
            write_file(&target, &json)?;
            let _ = writeln!(std::io::stdout(), "{} -> {}", file, target.display());
        }
    }
    Ok(())
}

struct PairResult {
    reference: &'static str,
    candidate: &'static str,
    refs: Vec<WidthTable>,
    cands: Vec<WidthTable>,
    working: Vec<StyleComparison>,
    extended: Vec<StyleComparison>,
}

fn compare_cmd(
    reference_dir: &Path,
    candidates: &Path,
    report: Option<&Path>,
) -> Result<ExitCode, MetricsError> {
    let ws = working_set();
    let es = extended_set();
    let chars = all_chars();
    let mut results = Vec::new();
    for p in PAIRINGS {
        // Кандидата нет в каталоге (например, в assets/fonts лежит только выбранный шрифт).
        if !candidates
            .join(format!("{}-Regular.ttf", p.candidate))
            .is_file()
        {
            continue;
        }
        let mut pr = PairResult {
            reference: p.reference,
            candidate: p.candidate,
            refs: Vec::new(),
            cands: Vec::new(),
            working: Vec::new(),
            extended: Vec::new(),
        };
        for style in Style::ALL {
            let r = load_table(&reference_dir.join(reference_json_name(p.reference, style)))?;
            let file = format!("{}-{}.ttf", p.candidate, style.file_suffix());
            let data = read_file(&candidates.join(&file))?;
            let c = width_table(p.candidate, style, &file, &data, &chars)?;
            pr.working.push(compare(&r, &c, &ws));
            pr.extended.push(compare(&r, &c, &es));
            pr.refs.push(r);
            pr.cands.push(c);
        }
        results.push(pr);
    }
    let mut md = render_report(&results, ws.len());
    let _ = writeln!(
        md,
        "\n### Права (таблица `name` кандидатов, начертание «обычный»)\n"
    );
    let _ = writeln!(
        md,
        "| Кандидат | Copyright (ID 0) | License (ID 13) | URL (ID 14) |"
    );
    let _ = writeln!(md, "|---|---|---|---|");
    for r in &results {
        let file = format!("{}-Regular.ttf", r.candidate);
        let (c, l, u) = license_info(&read_file(&candidates.join(&file))?)?;
        let clean = |s: &str| s.replace(['\r', '\n'], " ").replace('|', "\\|");
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} |",
            r.candidate,
            clean(&c),
            clean(&l),
            clean(&u)
        );
    }
    let _ = writeln!(md, "\n### Права встраивания (OS/2 fsType)\n");
    let _ = writeln!(md, "| Файл | fsType | Значение |");
    let _ = writeln!(md, "|---|---:|---|");
    for r in &results {
        for style in Style::ALL {
            let file = format!("{}-{}.ttf", r.candidate, style.file_suffix());
            let (v, d) = embedding_info(&read_file(&candidates.join(&file))?)?;
            let _ = writeln!(md, "| {file} | 0x{v:04X} | {d} |");
        }
    }
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(md.as_bytes());
    if let Some(path) = report {
        write_file(path, md.as_bytes())?;
    }
    let any_exact_serif = results
        .iter()
        .filter(|r| r.reference == "Times New Roman")
        .any(|r| r.working.iter().all(StyleComparison::is_exact));
    Ok(if any_exact_serif {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn show(c: char) -> String {
    match c {
        '\u{00A0}' => "NBSP".to_owned(),
        '\u{00AD}' => "SHY".to_owned(),
        '\u{202F}' => "NNBSP".to_owned(),
        '\u{2009}' => "THSP".to_owned(),
        '\u{2011}' => "NBHY".to_owned(),
        ' ' => "пробел".to_owned(),
        '|' => "\\|".to_owned(),
        '`' => "` ` `".to_owned(),
        c => c.to_string(),
    }
}

fn chars_list(v: &[char]) -> String {
    if v.is_empty() {
        return "—".to_owned();
    }
    v.iter()
        .map(|&c| format!("{} ({})", show(c), char_key(c)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn render_report(results: &[PairResult], ws_len: usize) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "<!-- Сгенерировано: cargo run -p rdk-tool-font-metrics -- compare … -->\n"
    );
    let _ = writeln!(s, "### Сводка (рабочий набор: {ws_len} символов)\n");
    let _ = writeln!(
        s,
        "| Эталон | Кандидат | Начертание | Проверено | Нет в кандидате | Расхождений ширин | Макс. |Δ| при 14 пт, EMU | Строка-образец: Δ при 14 пт, EMU |"
    );
    let _ = writeln!(s, "|---|---|---|---:|---:|---:|---:|---:|");
    for r in results {
        for (i, c) in r.working.iter().enumerate() {
            let (Some(rt), Some(ct)) = (r.refs.get(i), r.cands.get(i)) else {
                continue;
            };
            let delta = text_width_emu_14pt(ct, SAMPLE) - text_width_emu_14pt(rt, SAMPLE);
            let _ = writeln!(
                s,
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                r.reference,
                r.candidate,
                c.style.title_ru(),
                c.checked,
                c.missing_in_candidate.len(),
                c.mismatches.len(),
                c.max_abs_diff_emu_14pt,
                delta
            );
        }
    }

    let _ = writeln!(
        s,
        "\n### Вертикальные метрики (в долях кегля ×1000; влияют на высоту строки)\n"
    );
    let _ = writeln!(
        s,
        "| Шрифт | Начертание | UPM | hhea asc/desc/gap | win asc/desc | typo asc/desc/gap |"
    );
    let _ = writeln!(s, "|---|---|---:|---|---|---|");
    let per_mille = |v: i64, upm: u16| v * 1000 / i64::from(upm.max(1));
    let mut seen = std::collections::BTreeSet::new();
    for r in results {
        for t in r.refs.iter().chain(r.cands.iter()) {
            if !seen.insert(t.file.clone()) {
                continue;
            }
            let v = t.vertical;
            let u = t.units_per_em;
            let _ = writeln!(
                s,
                "| {} | {} | {} | {}/{}/{} | {}/{} | {}/{}/{} |",
                t.family,
                t.style.title_ru(),
                u,
                per_mille(v.hhea_ascender.into(), u),
                per_mille(v.hhea_descender.into(), u),
                per_mille(v.hhea_line_gap.into(), u),
                per_mille(v.win_ascent.into(), u),
                per_mille(v.win_descent.into(), u),
                per_mille(v.typo_ascender.into(), u),
                per_mille(v.typo_descender.into(), u),
                per_mille(v.typo_line_gap.into(), u),
            );
        }
    }

    let _ = writeln!(s, "\n### Расхождения по символам (рабочий набор)\n");
    for r in results {
        for c in &r.working {
            if c.is_exact() && c.missing_in_reference.is_empty() {
                continue;
            }
            let _ = writeln!(
                s,
                "**{} → {}, {}.** Нет в эталоне: {}. Нет в кандидате: {}.\n",
                r.reference,
                r.candidate,
                c.style.title_ru(),
                chars_list(&c.missing_in_reference),
                chars_list(&c.missing_in_candidate)
            );
            if !c.mismatches.is_empty() {
                let _ = writeln!(
                    s,
                    "| Символ | Код | Эталон (ед.) | Кандидат (ед.) | Δ при 14 пт, EMU |"
                );
                let _ = writeln!(s, "|---|---|---:|---:|---:|");
                for m in &c.mismatches {
                    let _ = writeln!(
                        s,
                        "| {} | {} | {} | {} | {} |",
                        show(m.ch),
                        m.key,
                        m.reference,
                        m.candidate,
                        m.diff_emu_14pt
                    );
                }
                let _ = writeln!(s);
            }
        }
    }

    let _ = writeln!(
        s,
        "\n### Расширенный набор (для сведения, не критерий приёмки)\n"
    );
    let _ = writeln!(
        s,
        "| Эталон | Кандидат | Начертание | Нет в эталоне | Нет в кандидате | Расхождения ширин |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|");
    for r in results {
        for c in &r.extended {
            let mism = if c.mismatches.is_empty() {
                "—".to_owned()
            } else {
                c.mismatches
                    .iter()
                    .map(|m| {
                        format!(
                            "{} ({}): {} → {} ед.",
                            show(m.ch),
                            m.key,
                            m.reference,
                            m.candidate
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let _ = writeln!(
                s,
                "| {} | {} | {} | {} | {} | {} |",
                r.reference,
                r.candidate,
                c.style.title_ru(),
                chars_list(&c.missing_in_reference),
                chars_list(&c.missing_in_candidate),
                mism
            );
        }
    }

    let _ = writeln!(s, "\n### Файлы и SHA-256\n");
    let _ = writeln!(s, "| Файл | Версия (name ID 5) | UPM | SHA-256 |");
    let _ = writeln!(s, "|---|---|---:|---|");
    let mut seen = std::collections::BTreeSet::new();
    for r in results {
        for t in r.refs.iter().chain(r.cands.iter()) {
            if !seen.insert(t.file.clone()) {
                continue;
            }
            let _ = writeln!(
                s,
                "| {} | {} | {} | `{}` |",
                t.file, t.version, t.units_per_em, t.sha256
            );
        }
    }
    s
}
