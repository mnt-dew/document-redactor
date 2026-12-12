//! Замер K4 (ADR-0001): полная раскладка синтетического договора на 100+ страниц.
//!
//! `cargo run --release -p rdk-layout --example k4 [повторов]`

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::time::Instant;

use rdk_layout::corpus::{SECTIONS_100_PAGES, synthetic_contract};
use rdk_layout::{LayoutError, layout};

fn main() -> Result<(), LayoutError> {
    let runs: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(20);
    let req = synthetic_contract(SECTIONS_100_PAGES, 2026);
    let chars: usize = req
        .paragraphs
        .iter()
        .flat_map(|p| p.runs.iter())
        .map(|r| r.text.chars().count())
        .sum();

    let cold = Instant::now();
    let first = layout(&req)?;
    let cold_us = cold.elapsed().as_micros();

    let mut totals = Vec::with_capacity(runs);
    let mut shaping = Vec::with_capacity(runs);
    let mut breaking = Vec::with_capacity(runs);
    for _ in 0..runs {
        let r = layout(&req)?;
        totals.push(r.timings.total_us);
        shaping.push(r.timings.shaping_us);
        breaking.push(r.timings.breaking_us);
    }
    totals.sort_unstable();
    shaping.sort_unstable();
    breaking.sort_unstable();
    let med = |v: &[u32]| v.get(v.len() / 2).copied().unwrap_or(0);
    let lines: usize = first.pages.iter().map(|p| p.lines.len()).sum();

    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "K4: страниц {}, абзацев {}, строк {lines}, символов {chars}",
        first.pages.len(),
        req.paragraphs.len()
    );
    let _ = writeln!(
        out,
        "холодный запуск (с загрузкой шрифтов): {} мс",
        cold_us / 1000
    );
    let _ = writeln!(
        out,
        "повторов {runs}: total min {} / медиана {} / max {} мкс; shaping медиана {} мкс; перенос и страницы медиана {} мкс",
        totals.first().copied().unwrap_or(0),
        med(&totals),
        totals.last().copied().unwrap_or(0),
        med(&shaping),
        med(&breaking)
    );
    let _ = writeln!(
        out,
        "порог K4 ≤ 500 000 мкс: {}",
        if totals.last().copied().unwrap_or(u32::MAX) <= 500_000 {
            "выполнен"
        } else {
            "НЕ выполнен"
        }
    );
    Ok(())
}
