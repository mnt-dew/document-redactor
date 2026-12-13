//! Импорт реальных образцов (S1-13): эталон `tests/golden/dkp-zdanie-ds1/before.docx` и
//! обезличенная копия файла, сохранённого Word (`s1-03-word-anon.docx`). Снимки `SourceDocument`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::fmt::Write as _;
use std::path::PathBuf;

use common::{dump, texts};
use rdk_io_docx::{DocxReadOptions, read_docx};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn summary(path: PathBuf) -> (String, usize) {
    let bytes = std::fs::read(path).unwrap();
    let i = read_docx(&bytes, &DocxReadOptions::default()).unwrap();
    let mut out = dump(&i.source);
    out.push_str("WARNINGS\n");
    for w in &i.warnings {
        let _ = writeln!(out, "  {:?} x{}", w.code, w.count);
    }
    let _ = writeln!(out, "tracked={}", i.tracked_changes_found);
    (out, texts(&i.source).len())
}

#[test]
fn golden_before_docx() {
    let (s, n) = summary(root().join("../../tests/golden/dkp-zdanie-ds1/before.docx"));
    assert!(n > 50, "абзацев: {n}");
    insta::assert_snapshot!("golden_dkp_before", s);
}

#[test]
fn word_saved_spike() {
    let (s, n) = summary(root().join("tests/fixtures/s1-03-word-anon.docx"));
    assert!(n > 5, "абзацев: {n}");
    insta::assert_snapshot!("word_anon_spike", s);
}
