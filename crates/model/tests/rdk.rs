//! Формат `.rdk` (S1-08; MODEL-8; ADR-0007): запись, чтение, миграции, ошибки.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::treegen::{gen_card, gen_doc_with_asset, gen_profile};
use common::{B, bold, sections_from_first_leaf};
use proptest::prelude::*;
use rdk_model::container::{self, Limits, Method, RDK_MIMETYPE, SafeZip, WriteEntry};
use rdk_model::rdk::{
    self, Asset, Corruption, JsonProblem, MigrationError, Migrations, RdkError, RdkFile,
    RdkWarning, asset_id_for,
};
use rdk_model::{
    AssetId, Ce, CeKind, DocKind, Document, DocumentCard, Inline, LettersOverflow, NumberingRules,
    RunProps, RussianAlphabet, Style, StyleId, StyleKind, StyleProfile,
};
use serde_json::Value;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-test-image-";

fn png_id() -> AssetId {
    asset_id_for(PNG, "png").unwrap()
}

/// Маленький договор: данные обезличены (стороны — «Продавец», «Покупатель»).
fn small_contract() -> RdkFile {
    let mut b = B::new();
    let mut title_p = b.p("ДОГОВОР купли-продажи здания");
    title_p.props.align = Some(rdk_model::TextAlign::Center);
    let title = b.ce(CeKind::Title, vec![title_p]);
    let preamble_p = b.p("Продавец и Покупатель заключили настоящий Договор о нижеследующем.");
    let preamble = b.ce(CeKind::Preamble, vec![preamble_p]);
    let mut point1 = b.point("1.1");
    point1.style = Some(StyleId::new("point"));
    let mut p = b.p("");
    p.content = Some(vec![
        Inline::text("Продавец передаёт, а Покупатель принимает "),
        Inline::Text {
            text: "Объект".to_owned(),
            marks: RunProps::default(),
            style: Some(StyleId::new("strong")),
            link: None,
        },
        Inline::text("."),
    ]);
    point1.children = vec![p];
    let mut point2 = b.point("1.2");
    point2.style = Some(StyleId::new("point"));
    let sub = b.subpoint("а", vec![]);
    point2.children.push(sub);
    let sec = b.section(Some("Предмет Договора"), vec![point1, point2]);
    let sign_p = b.p("Продавец: ____________  Покупатель: ____________");
    let sign = b.ce(CeKind::Signatures, vec![sign_p]);
    let mut document = Document::new();
    document.body = vec![title, preamble, sec, sign];
    sections_from_first_leaf(&mut document);

    let mut styles = StyleProfile::gost_default();
    styles.styles.insert(
        StyleId::new("strong"),
        Style {
            name: "Выделение".to_owned(),
            kind: StyleKind::Character,
            based_on: None,
            paragraph: Default::default(),
            run: RunProps {
                bold: Some(true),
                ..RunProps::default()
            },
        },
    );
    let mut card = DocumentCard::new(DocKind::Dogovor, "Договор купли-продажи здания");
    card.number = Some("1".to_owned());
    card.date = Some("2026-01-15".to_owned());
    card.place = Some("г. Москва".to_owned());
    RdkFile {
        document,
        card,
        styles,
        assets: BTreeMap::new(),
    }
}

/// Файл с картинкой в первом абзаце.
fn with_image() -> RdkFile {
    let mut f = small_contract();
    let mut b = B::new();
    b.ids = rdk_model::SeqIds::starting_at(1000);
    let id = b.id();
    let p = Ce::paragraph(
        id,
        vec![
            bold("Схема: "),
            Inline::Image {
                asset: png_id(),
                width: 3_600_000,
                height: 1_800_000,
                alt: Some("схема".to_owned()),
            },
        ],
    );
    f.document.body.push(b.ce(CeKind::Other, vec![p]));
    f.assets.insert(png_id(), Asset::new(PNG.to_vec()));
    f
}

fn limits() -> Limits {
    Limits::default()
}

/// Части контейнера: имя → содержимое.
fn parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = SafeZip::open(bytes, &limits()).unwrap();
    let names: Vec<String> = z.entries().map(|e| e.name).collect();
    names
        .into_iter()
        .map(|n| {
            let d = z.read(&n).unwrap();
            (n, d)
        })
        .collect()
}

fn pack(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let entries: Vec<WriteEntry<'_>> = parts
        .iter()
        .map(|(n, d)| WriteEntry {
            name: n,
            data: d,
            method: if n == "mimetype" {
                Method::Stored
            } else {
                Method::Deflated
            },
        })
        .collect();
    container::write(&entries, &limits()).unwrap()
}

/// Перепаковывает `.rdk`, подменяя содержимое части.
fn tweak(bytes: &[u8], name: &str, f: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut p = parts(bytes);
    let e = p.iter_mut().find(|(n, _)| n == name).unwrap();
    e.1 = f(std::mem::take(&mut e.1));
    pack(&p)
}

fn json_edit(bytes: &[u8], name: &str, f: impl FnOnce(&mut Value)) -> Vec<u8> {
    tweak(bytes, name, |d| {
        let mut v: Value = serde_json::from_slice(&d).unwrap();
        f(&mut v);
        serde_json::to_vec(&v).unwrap()
    })
}

fn err(bytes: &[u8]) -> RdkError {
    rdk::read(bytes, &limits()).unwrap_err()
}

fn corrupted(e: &RdkError) -> Corruption {
    match e {
        RdkError::Corrupted { reason, .. } => *reason,
        other => panic!("ожидалась Corrupted, получено {other:?}"),
    }
}

// ---------- запись и чтение ----------

#[test]
fn roundtrip_small_contract() {
    let f = small_contract();
    let bytes = rdk::write(&f).unwrap();
    let r = rdk::read(&bytes, &limits()).unwrap();
    assert!(r.warnings.is_empty());
    assert_eq!(r.file, f);
    assert_eq!(rdk::write(&r.file).unwrap(), bytes);
}

#[test]
fn container_layout_is_fixed() {
    let f = with_image();
    let bytes = rdk::write(&f).unwrap();
    // mimetype — первой записью без сжатия, по смещению 30 имя, сразу за ним значение.
    assert_eq!(&bytes[0..4], b"PK\x03\x04");
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..38 + RDK_MIMETYPE.len()], RDK_MIMETYPE.as_bytes());
    let names: Vec<String> = parts(&bytes).into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        [
            "mimetype".to_owned(),
            "document.json".to_owned(),
            "meta.json".to_owned(),
            "styles.json".to_owned(),
            format!("assets/{}", png_id()),
        ]
    );
}

#[test]
fn canonical_json_is_compact_utf8() {
    let bytes = rdk::write(&small_contract()).unwrap();
    for (n, d) in parts(&bytes) {
        if n.ends_with(".json") {
            let s = std::str::from_utf8(&d).unwrap();
            assert!(!s.starts_with('\u{FEFF}'), "{n}: BOM");
            assert!(
                !s.contains('\n') && !s.contains("\": ") && !s.contains("{ "),
                "{n}"
            );
            assert!(s.contains("\"formatVersion\":1"), "{n}");
        }
    }
}

#[test]
fn snapshot_document_json() {
    let bytes = rdk::write(&small_contract()).unwrap();
    let p = parts(&bytes);
    let get = |name: &str| {
        let d = &p.iter().find(|(n, _)| n == name).unwrap().1;
        String::from_utf8(d.clone()).unwrap()
    };
    insta::assert_snapshot!("document_json", get("document.json"));
    insta::assert_snapshot!("meta_json", get("meta.json"));
}

#[test]
fn assets_roundtrip() {
    let f = with_image();
    let bytes = rdk::write(&f).unwrap();
    let r = rdk::read(&bytes, &limits()).unwrap();
    assert_eq!(r.file, f);
    assert!(r.warnings.is_empty());
}

// ---------- вложения ----------

#[test]
fn write_rejects_asset_with_wrong_name() {
    let mut f = with_image();
    f.assets
        .insert(png_id(), Asset::new(b"other bytes".to_vec()));
    assert_eq!(rdk::write(&f), Err(RdkError::AssetMismatch));
    let mut f = with_image();
    let bad = AssetId::new("не-вложение");
    f.assets.insert(bad, Asset::new(PNG.to_vec()));
    assert_eq!(rdk::write(&f), Err(RdkError::AssetMismatch));
}

#[test]
fn read_rejects_hash_mismatch() {
    let bytes = rdk::write(&with_image()).unwrap();
    let name = format!("assets/{}", png_id());
    let broken = tweak(&bytes, &name, |mut d| {
        d[0] ^= 1;
        d
    });
    let e = err(&broken);
    assert_eq!(corrupted(&e), Corruption::AssetHashMismatch);
    assert_eq!(e.code(), "corrupted");
    assert!(e.to_string().contains("не совпадает с хэшем"));
}

#[test]
fn read_rejects_bad_asset_name() {
    let bytes = rdk::write(&with_image()).unwrap();
    let mut p = parts(&bytes);
    p.push(("assets/picture.png".to_owned(), PNG.to_vec()));
    assert_eq!(corrupted(&err(&pack(&p))), Corruption::AssetNameInvalid);
}

#[test]
fn unreferenced_asset_is_dropped_on_write_and_on_read() {
    // Запись не пишет вложения без ссылок.
    let mut f = small_contract();
    f.assets.insert(png_id(), Asset::new(PNG.to_vec()));
    let bytes = rdk::write(&f).unwrap();
    assert_eq!(bytes, rdk::write(&small_contract()).unwrap());
    assert!(rdk::read(&bytes, &limits()).unwrap().warnings.is_empty());
    // Чужой файл с лишним вложением: при чтении отбрасывается с предупреждением.
    let mut p = parts(&bytes);
    p.push((format!("assets/{}", png_id()), PNG.to_vec()));
    let r = rdk::read(&pack(&p), &limits()).unwrap();
    assert!(r.file.assets.is_empty());
    assert_eq!(r.warnings, vec![RdkWarning::AssetUnreferenced(png_id())]);
}

#[test]
fn missing_asset_is_warning() {
    let mut f = with_image();
    f.assets.clear();
    let bytes = rdk::write(&f).unwrap();
    let r = rdk::read(&bytes, &limits()).unwrap();
    assert_eq!(r.warnings, vec![RdkWarning::AssetMissing(png_id())]);
    assert!(r.file.assets.is_empty());
}

// ---------- структура контейнера ----------

#[test]
fn not_a_zip() {
    let e = err("это не архив".as_bytes());
    assert_eq!(e.code(), "corrupted");
    let e = err(b"");
    assert_eq!(e.code(), "corrupted");
}

#[test]
fn mimetype_rules() {
    let bytes = rdk::write(&small_contract()).unwrap();
    // Другое содержимое.
    let b = tweak(&bytes, "mimetype", |_| b"application/zip".to_vec());
    assert_eq!(corrupted(&err(&b)), Corruption::BadMimetype);
    // Не первая запись.
    let mut p = parts(&bytes);
    let m = p.remove(0);
    p.push(m);
    assert_eq!(corrupted(&err(&pack(&p))), Corruption::BadMimetype);
    // Нет записи.
    let mut p = parts(&bytes);
    p.remove(0);
    assert_eq!(corrupted(&err(&pack(&p))), Corruption::BadMimetype);
}

#[test]
fn missing_part_and_unexpected_entry() {
    let bytes = rdk::write(&small_contract()).unwrap();
    for name in ["document.json", "meta.json", "styles.json"] {
        let mut p = parts(&bytes);
        p.retain(|(n, _)| n != name);
        assert_eq!(err(&pack(&p)).code(), "corrupted", "{name}");
    }
    let mut p = parts(&bytes);
    p.push(("readme.txt".to_owned(), b"x".to_vec()));
    assert_eq!(corrupted(&err(&pack(&p))), Corruption::UnexpectedEntry);
    let mut p = parts(&bytes);
    p.push(("word/document.xml".to_owned(), b"<a/>".to_vec()));
    assert_eq!(corrupted(&err(&pack(&p))), Corruption::UnexpectedEntry);
}

// ---------- JSON ----------

#[test]
fn broken_json_gives_error_without_panic() {
    let bytes = rdk::write(&small_contract()).unwrap();
    for name in ["document.json", "meta.json", "styles.json"] {
        // Обрыв.
        let b = tweak(&bytes, name, |d| d[..d.len() / 2].to_vec());
        assert_eq!(
            corrupted(&err(&b)),
            Corruption::Json(JsonProblem::UnexpectedEnd),
            "{name}"
        );
        // Мусор.
        let b = tweak(&bytes, name, |_| b"{\"formatVersion\":1,]".to_vec());
        assert_eq!(corrupted(&err(&b)), Corruption::Json(JsonProblem::Syntax));
        // Не объект, пусто, BOM.
        for junk in [
            &b"[]"[..],
            b"",
            b"\xEF\xBB\xBF{\"formatVersion\":1}",
            b"null",
        ] {
            let b = tweak(&bytes, name, |_| junk.to_vec());
            assert_eq!(err(&b).code(), "corrupted", "{name}");
        }
    }
}

#[test]
fn unknown_field_is_an_error() {
    let bytes = rdk::write(&small_contract()).unwrap();
    for name in ["document.json", "meta.json", "styles.json"] {
        let b = json_edit(&bytes, name, |v| {
            v.as_object_mut()
                .unwrap()
                .insert("zzz_extra".into(), Value::Null);
        });
        let e = err(&b);
        assert_eq!(corrupted(&e), Corruption::Json(JsonProblem::UnknownField));
        // Имя поля и значения в сообщение не попадают.
        assert!(!e.to_string().contains("zzz_extra"));
    }
    // Лишнее поле в глубине дерева.
    let b = json_edit(&bytes, "document.json", |v| {
        v["body"][0]["children"][0]["x"] = Value::Bool(true);
    });
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::UnknownField)
    );
}

#[test]
fn wrong_types_and_missing_fields() {
    let bytes = rdk::write(&small_contract()).unwrap();
    let b = json_edit(&bytes, "meta.json", |v| {
        v.as_object_mut().unwrap().remove("title");
    });
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::MissingField)
    );
    let b = json_edit(&bytes, "meta.json", |v| v["title"] = Value::from(5));
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::InvalidValue)
    );
    let b = json_edit(&bytes, "document.json", |v| {
        v["body"][0]["id"] = Value::from("НЕ-UUID");
    });
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::InvalidValue)
    );
    // Нет formatVersion.
    let b = json_edit(&bytes, "document.json", |v| {
        v.as_object_mut().unwrap().remove("formatVersion");
    });
    assert_eq!(err(&b).code(), "corrupted");
}

#[test]
fn deeply_nested_json_does_not_overflow_stack() {
    let bytes = rdk::write(&small_contract()).unwrap();
    let deep = format!(
        "{{\"formatVersion\":1,\"x\":{}{}}}",
        "[".repeat(100_000),
        "]".repeat(100_000)
    );
    let b = tweak(&bytes, "document.json", |_| deep.into_bytes());
    assert_eq!(err(&b).code(), "corrupted");
}

// ---------- инварианты после чтения ----------

#[test]
fn validate_runs_after_read() {
    let bytes = rdk::write(&small_contract()).unwrap();
    // Повторяющийся UUID.
    let b = json_edit(&bytes, "document.json", |v| {
        let id = v["body"][0]["id"].clone();
        v["body"][1]["id"] = id;
    });
    let e = err(&b);
    assert!(matches!(e, RdkError::Invalid(_)), "{e:?}");
    assert_eq!(e.code(), "corrupted");
    // Ссылка на несуществующий стиль.
    let b = json_edit(&bytes, "styles.json", |v| {
        v["styles"].as_object_mut().unwrap().remove("point");
    });
    assert!(matches!(err(&b), RdkError::Invalid(_)));
    // Дата в карточке.
    let b = json_edit(&bytes, "meta.json", |v| {
        v["date"] = Value::from("2026-02-30")
    });
    match err(&b) {
        RdkError::Invalid(v) => assert_eq!(v.part, "meta.json"),
        e => panic!("{e:?}"),
    }
}

#[test]
fn write_rejects_invalid_model() {
    let mut f = small_contract();
    f.card.date = Some("вчера".to_owned());
    let e = rdk::write(&f).unwrap_err();
    assert!(matches!(e, RdkError::InvalidModel(_)));
    assert_eq!(e.code(), "invalid_argument");

    let mut f = small_contract();
    f.document.format_version = 2;
    assert!(matches!(
        rdk::write(&f).unwrap_err(),
        RdkError::InvalidModel(_)
    ));
}

#[test]
fn write_respects_limits() {
    let f = with_image();
    let tiny = Limits {
        max_entries: 3,
        ..Limits::default()
    };
    let e = rdk::write_with(&f, &tiny).unwrap_err();
    assert_eq!(e.code(), "limits_exceeded");
    let tiny = Limits {
        max_entry_size: 100,
        ..Limits::default()
    };
    assert_eq!(
        rdk::write_with(&f, &tiny).unwrap_err().code(),
        "limits_exceeded"
    );
}

#[test]
fn read_respects_limits() {
    let bytes = rdk::write(&small_contract()).unwrap();
    let tiny = Limits {
        max_structured_total: 100,
        ..Limits::default()
    };
    assert_eq!(
        rdk::read(&bytes, &tiny).unwrap_err().code(),
        "limits_exceeded"
    );
}

// ---------- версии и миграции ----------

#[test]
fn newer_format() {
    let bytes = rdk::write(&small_contract()).unwrap();
    for name in ["document.json", "meta.json", "styles.json"] {
        let b = json_edit(&bytes, name, |v| v["formatVersion"] = Value::from(2));
        let e = err(&b);
        assert_eq!(
            e,
            RdkError::NewerFormat {
                found: 2,
                supported: 1
            },
            "{name}"
        );
        assert_eq!(e.code(), "newer_format");
    }
    // Новая версия важнее лишних полей будущего формата: разбор остального не начинается.
    let b = json_edit(&bytes, "document.json", |v| {
        v["formatVersion"] = Value::from(7);
        v["будущее"] = Value::Null;
    });
    assert!(matches!(err(&b), RdkError::NewerFormat { found: 7, .. }));
}

#[test]
fn version_mismatch_between_parts() {
    let bytes = rdk::write(&small_contract()).unwrap();
    let b = json_edit(&bytes, "meta.json", |v| v["formatVersion"] = Value::from(0));
    assert_eq!(corrupted(&err(&b)), Corruption::VersionMismatch);
}

fn v0_parts() -> Vec<(String, Vec<u8>)> {
    vec![
        ("mimetype".to_owned(), RDK_MIMETYPE.as_bytes().to_vec()),
        (
            "document.json".to_owned(),
            include_bytes!("fixtures/rdk-v0/document.json").to_vec(),
        ),
        (
            "meta.json".to_owned(),
            include_bytes!("fixtures/rdk-v0/meta.json").to_vec(),
        ),
        (
            "styles.json".to_owned(),
            include_bytes!("fixtures/rdk-v0/styles.json").to_vec(),
        ),
    ]
}

fn rename(v: &mut Value, from: &str, to: &str) -> Result<(), MigrationError> {
    let o = v.as_object_mut().ok_or(MigrationError)?;
    let x = o.remove(from).ok_or(MigrationError)?;
    o.insert(to.to_owned(), x);
    Ok(())
}

fn document_v0_to_v1(v: &mut Value) -> Result<(), MigrationError> {
    rename(v, "blocks", "body")
}

fn meta_v0_to_v1(v: &mut Value) -> Result<(), MigrationError> {
    rename(v, "name", "title")?;
    v.as_object_mut()
        .ok_or(MigrationError)?
        .insert("status".to_owned(), Value::from("draft"));
    Ok(())
}

fn styles_v0_to_v1(v: &mut Value) -> Result<(), MigrationError> {
    rename(v, "pageSetup", "page")
}

const V0_TO_V1: Migrations<'static> = Migrations {
    document: &[(0, document_v0_to_v1)],
    meta: &[(0, meta_v0_to_v1)],
    styles: &[(0, styles_v0_to_v1)],
};

#[test]
fn migration_v0_to_v1_on_fixture() {
    let bytes = pack(&v0_parts());
    let r = rdk::read_with(&bytes, &limits(), &V0_TO_V1).unwrap();
    assert!(r.warnings.is_empty());
    assert_eq!(r.file.document.format_version, 1);
    assert_eq!(r.file.card.title, "Договор (старый формат)");
    assert_eq!(r.file.card.kind, DocKind::Dogovor);
    assert_eq!(r.file.document.body.len(), 1);
    assert_eq!(r.file.styles.page.width, 7_560_000);
    // Запись — всегда текущей версией; результат читается рабочей таблицей без миграций.
    let out = rdk::write(&r.file).unwrap();
    let again = rdk::read(&out, &limits()).unwrap();
    assert_eq!(again.file, r.file);
    assert!(
        parts(&out)
            .iter()
            .filter(|(n, _)| n.ends_with(".json"))
            .all(|(_, d)| std::str::from_utf8(d)
                .unwrap()
                .contains("\"formatVersion\":1"))
    );
}

#[test]
fn old_version_without_migration_is_corrupted() {
    let bytes = pack(&v0_parts());
    assert_eq!(corrupted(&err(&bytes)), Corruption::UnsupportedVersion);
}

#[test]
fn failed_migration_is_corrupted() {
    let mut p = v0_parts();
    // В документе нет поля `blocks`: шаг переименования не применим.
    p[1].1 = r#"{"formatVersion":0,"body":[]}"#.as_bytes().to_vec();
    let e = rdk::read_with(&pack(&p), &limits(), &V0_TO_V1).unwrap_err();
    assert_eq!(corrupted(&e), Corruption::MigrationFailed);
}

#[test]
fn migrated_data_is_still_strict_and_validated() {
    // Лишнее поле после миграции — ошибка, как и в текущей версии.
    let mut p = v0_parts();
    p[1].1 = r#"{"formatVersion":0,"blocks":[],"лишнее":1}"#.as_bytes().to_vec();
    let e = rdk::read_with(&pack(&p), &limits(), &V0_TO_V1).unwrap_err();
    assert_eq!(corrupted(&e), Corruption::Json(JsonProblem::UnknownField));
    // Миграция не отменяет validate().
    let mut p = v0_parts();
    p[1].1 = r#"{"formatVersion":0,"blocks":[],"sections":[]}"#.as_bytes().to_vec();
    p[2].1 = r#"{"formatVersion":0,"name":"","kind":"dogovor","date":"32.01.2026"}"#
        .as_bytes()
        .to_vec();
    let e = rdk::read_with(&pack(&p), &limits(), &V0_TO_V1).unwrap_err();
    assert!(matches!(e, RdkError::Invalid(_)), "{e:?}");
}

// ---------- свойства ----------

fn gen_file(seed: &[u8], card_seed: &[u8], profile_seed: &[u8]) -> RdkFile {
    let id = png_id();
    let document = gen_doc_with_asset(seed, id.clone());
    let mut f = RdkFile {
        document,
        card: gen_card(card_seed),
        styles: gen_profile(profile_seed),
        assets: BTreeMap::new(),
    };
    assert_eq!(f.card.validate(), Ok(()));
    assert_eq!(f.styles.validate(), Ok(()));
    if f.referenced_assets().contains(&id) {
        f.assets.insert(id, Asset::new(PNG.to_vec()));
    }
    f
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn read_write_roundtrip(
        seed in proptest::collection::vec(any::<u8>(), 0..400),
        card_seed in proptest::collection::vec(any::<u8>(), 0..64),
        profile_seed in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let f = gen_file(&seed, &card_seed, &profile_seed);
        let bytes = rdk::write(&f).unwrap();
        let r = rdk::read(&bytes, &limits()).unwrap();
        prop_assert!(r.warnings.is_empty());
        prop_assert_eq!(&r.file, &f);
        // Побайтовый детерминизм.
        prop_assert_eq!(rdk::write(&r.file).unwrap(), bytes.clone());
        // Вложение без ссылок запись нормализует: байты те же.
        let mut extra = f.clone();
        let other = asset_id_for(b"other", "bin").unwrap();
        extra.assets.insert(other, Asset::new(b"other".to_vec()));
        prop_assert_eq!(rdk::write(&extra).unwrap(), bytes.clone());
        prop_assert_eq!(rdk::write(&f).unwrap(), bytes);
    }
}

// ---------- ряд букв подпунктов (S1-06a) ----------

const ALL_RULES: [NumberingRules; 4] = [
    NumberingRules {
        russian_alphabet: RussianAlphabet::Word,
        letters_overflow: LettersOverflow::Doubled,
    },
    NumberingRules {
        russian_alphabet: RussianAlphabet::WithoutYeru,
        letters_overflow: LettersOverflow::Doubled,
    },
    NumberingRules {
        russian_alphabet: RussianAlphabet::Word,
        letters_overflow: LettersOverflow::Digits,
    },
    NumberingRules {
        russian_alphabet: RussianAlphabet::WithoutYeru,
        letters_overflow: LettersOverflow::Digits,
    },
];

#[test]
fn numbering_rules_roundtrip_all_combinations() {
    for rules in ALL_RULES {
        let mut f = small_contract();
        f.document.numbering = rules;
        let bytes = rdk::write(&f).unwrap();
        let r = rdk::read(&bytes, &limits()).unwrap();
        assert_eq!(r.file, f, "{rules:?}");
        assert_eq!(r.file.document.numbering, rules);
        assert_eq!(rdk::write(&r.file).unwrap(), bytes);
    }
}

#[test]
fn numbering_default_is_not_written_and_missing_field_is_default() {
    let f = small_contract();
    assert!(f.document.numbering.is_default());
    let bytes = rdk::write(&f).unwrap();
    let doc: Value = serde_json::from_slice(
        &parts(&bytes)
            .into_iter()
            .find(|(n, _)| n == "document.json")
            .unwrap()
            .1,
    )
    .unwrap();
    assert!(doc.get("numbering").is_none());
    // Одно из значений умолчания — пишется только отличающееся.
    let mut g = small_contract();
    g.document.numbering.letters_overflow = LettersOverflow::Digits;
    let bytes = rdk::write(&g).unwrap();
    let doc: Value = serde_json::from_slice(
        &parts(&bytes)
            .into_iter()
            .find(|(n, _)| n == "document.json")
            .unwrap()
            .1,
    )
    .unwrap();
    assert_eq!(
        doc["numbering"],
        serde_json::json!({"lettersOverflow":"digits"})
    );
    // Файл без поля читается как умолчание.
    let plain = rdk::write(&f).unwrap();
    let r = rdk::read(&plain, &limits()).unwrap();
    assert_eq!(r.file.document.numbering, NumberingRules::default());
}

#[test]
fn numbering_unknown_value_or_field_is_corrupted() {
    let bytes = rdk::write(&small_contract()).unwrap();
    let b = json_edit(&bytes, "document.json", |v| {
        v["numbering"] = serde_json::json!({"russianAlphabet":"latin"});
    });
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::InvalidValue)
    );
    let b = json_edit(&bytes, "document.json", |v| {
        v["numbering"] = serde_json::json!({"lettersOverflow":"tripled"});
    });
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::InvalidValue)
    );
    let b = json_edit(&bytes, "document.json", |v| {
        v["numbering"] = serde_json::json!({"extra":1});
    });
    assert_eq!(
        corrupted(&err(&b)),
        Corruption::Json(JsonProblem::UnknownField)
    );
}
