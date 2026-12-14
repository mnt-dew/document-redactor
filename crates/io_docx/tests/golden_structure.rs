//! Эталон 12.1 (`tests/golden/dkp-zdanie-ds1`): `before.docx` → `read_docx` → `parser::build_tree`
//! → `outline()` совпадает с `structure.txt` побайтно (S1-16; сквозная проверка S1-19 сверит
//! это же в составе `import`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rdk_io_docx::{DocxReadOptions, read_docx};
use rdk_model::SeqIds;
use rdk_parser::{BuildOptions, build_tree, outline};

#[test]
fn golden_12_1_structure() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/dkp-zdanie-ds1");
    let bytes = std::fs::read(dir.join("before.docx")).unwrap();
    let want = std::fs::read_to_string(dir.join("structure.txt")).unwrap();
    let imp = read_docx(&bytes, &DocxReadOptions::default()).unwrap();
    let opts = BuildOptions {
        profile: Some(&imp.styles),
        ..BuildOptions::default()
    };
    let built = build_tree(&imp.source, &opts, &mut SeqIds::new()).unwrap();
    assert_eq!(outline(&built.document), want);
}
