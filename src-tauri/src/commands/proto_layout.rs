//! Команда `proto_layout_open` (прототип P-1, S0-22; ADR-0001, RISK-1, ED-1): раскладка
//! синтетического обезличенного документа для постраничного вида только для чтения и
//! геометрической самопроверки в интерфейсе.
//!
//! Интерфейс выбирает документ из фиксированного списка ([`ProtoDocument`]); путей к файлам
//! команда не принимает и файлов не читает (SHELL-1). Прототипная команда: на этапе 2 её
//! заменят рабочие команды открытия документа и раскладки.
//!
//! Сама команда и синтетический корпус собираются только с feature `proto` (её включает
//! `pnpm tauri dev`; в `pnpm tauri build` её нет). Типы ответа компилируются всегда: они
//! входят в сгенерированный контракт TS, который не зависит от набора feature.

#[cfg(feature = "proto")]
use rdk_layout::corpus::{SECTIONS_100_PAGES, synthetic_contract};
#[cfg(feature = "proto")]
use rdk_layout::{FontSet, LayoutError, LayoutRequest, font_set, layout, paragraph_strut};
use rdk_layout::{LayoutResult, PageGeometry};
use serde::{Deserialize, Serialize};

#[cfg(feature = "proto")]
use crate::{CoreError, ErrorCode};

/// Какой синтетический документ разложить.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum ProtoDocument {
    /// Договор на 100+ страниц (корпус замера K4 и снимков раскладки).
    Contract100,
    /// Короткий договор на 1–2 страницы.
    ContractShort,
}

/// Фрагмент текста с гарнитурой, которой его измерила раскладка.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoRun {
    pub text: String,
    /// Поставляемая гарнитура после подстановки (ADR-0002 п. 3), например «PT Astra Serif».
    pub layout_family: String,
    /// Кегль в полупунктах (28 = 14 пт).
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
}

/// Шрифт после подстановки: поставляемая гарнитура, кегль и начертание выбранного файла.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoFont {
    pub layout_family: String,
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
}

/// Абзац: идентификатор и фрагменты. Смещения строк `LineBox.start`/`end` — в UTF-16
/// по склеенному тексту фрагментов.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoParagraph {
    pub id: String,
    pub runs: Vec<ProtoRun>,
    /// Шрифт строки по умолчанию («strut», `rdk_layout::paragraph_strut`): по нему ядро
    /// считает высоту и базовую линию пустой строки. Интерфейс ставит его на блок строки.
    pub strut: ProtoFont,
}

/// Документ для постраничного вида: геометрия, абзацы и результат раскладки ядра.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoLayoutDocument {
    pub geometry: PageGeometry,
    pub paragraphs: Vec<ProtoParagraph>,
    pub layout: LayoutResult,
}

/// Раскладка — тяжёлая синхронная работа (сотни миллисекунд в debug), поэтому идёт в пуле
/// блокирующих задач, а не в потоке асинхронного рантайма.
#[cfg(feature = "proto")]
#[tauri::command]
pub async fn proto_layout_open(document: ProtoDocument) -> Result<ProtoLayoutDocument, CoreError> {
    let result = tauri::async_runtime::spawn_blocking(move || open(document))
        .await
        .unwrap_or_else(|_| Err(join_error()));
    super::traced("proto_layout_open", result)
}

/// Задача раскладки завершилась паникой или отменена.
#[cfg(feature = "proto")]
fn join_error() -> CoreError {
    CoreError::new(ErrorCode::Layout, "Внутренняя ошибка раскладки")
}

/// Синтетический запрос раскладки. Параметры корпуса те же, что у замера K4 и снимков
/// `crates/layout/tests` (детерминированы).
#[cfg(feature = "proto")]
pub fn request(document: ProtoDocument) -> LayoutRequest {
    match document {
        ProtoDocument::Contract100 => synthetic_contract(SECTIONS_100_PAGES, 2026),
        ProtoDocument::ContractShort => synthetic_contract(2, 7),
    }
}

/// Раскладывает выбранный документ.
#[cfg(feature = "proto")]
pub fn open(document: ProtoDocument) -> Result<ProtoLayoutDocument, CoreError> {
    let req = request(document);
    let fonts = font_set().map_err(layout_error)?;
    let mut paragraphs = Vec::with_capacity(req.paragraphs.len());
    for p in &req.paragraphs {
        let mut runs = Vec::with_capacity(p.runs.len());
        for r in &p.runs {
            let font = resolve_font(fonts, &r.font_family, r.size_half_pt, r.bold, r.italic)?;
            runs.push(ProtoRun {
                text: r.text.clone(),
                layout_family: font.layout_family,
                size_half_pt: font.size_half_pt,
                bold: font.bold,
                italic: font.italic,
            });
        }
        let s = paragraph_strut(p);
        let strut = resolve_font(fonts, s.font_family, s.size_half_pt, s.bold, s.italic)?;
        paragraphs.push(ProtoParagraph {
            id: p.id.clone(),
            runs,
            strut,
        });
    }
    let result = layout(&req).map_err(layout_error)?;
    Ok(ProtoLayoutDocument {
        geometry: req.geometry,
        paragraphs,
        layout: result,
    })
}

/// Подстановка шрифта (ADR-0002 п. 3). Начертание — выбранного файла, а не запрошенное:
/// интерфейс должен рисовать тем же файлом, которым мерила раскладка.
#[cfg(feature = "proto")]
fn resolve_font(
    fonts: &FontSet,
    family: &str,
    size_half_pt: u16,
    bold: bool,
    italic: bool,
) -> Result<ProtoFont, CoreError> {
    let no_font = || CoreError::new(ErrorCode::Font, "Нет поставляемого шрифта");
    let face = fonts.resolve(family, bold, italic).face;
    let layout_family = fonts.family_name(face).ok_or_else(no_font)?.to_owned();
    let (bold, italic) = fonts.face_style(face).ok_or_else(no_font)?;
    Ok(ProtoFont {
        layout_family,
        size_half_pt,
        bold,
        italic,
    })
}

/// Ошибка раскладки → ошибка команды. Сообщения `LayoutError` не содержат текста
/// документа (NFR-5), но в интерфейс передаём только общие формулировки.
#[cfg(feature = "proto")]
fn layout_error(e: LayoutError) -> CoreError {
    match e {
        LayoutError::InvalidArgument(_) => {
            CoreError::invalid_argument("Неверные параметры раскладки")
        }
        LayoutError::Font(_) => CoreError::new(ErrorCode::Font, "Ошибка поставляемого шрифта"),
        LayoutError::Internal(_) => {
            CoreError::new(ErrorCode::Layout, "Внутренняя ошибка раскладки")
        }
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    #[test]
    fn document_names_in_contract() {
        assert_eq!(
            serde_json::to_value(ProtoDocument::Contract100).unwrap(),
            serde_json::json!("contract100")
        );
        let short: ProtoDocument = serde_json::from_str("\"contractShort\"").unwrap();
        assert_eq!(short, ProtoDocument::ContractShort);
        // Произвольное значение (например, путь к файлу) не принимается (SHELL-1).
        assert!(serde_json::from_str::<ProtoDocument>("\"C:/secret.docx\"").is_err());
    }
}

#[cfg(all(test, feature = "proto"))]
mod tests {
    use super::*;

    #[test]
    fn opens_100_page_contract() {
        let doc = open(ProtoDocument::Contract100).unwrap();
        assert!(doc.layout.pages.len() >= 100);
        assert_eq!(doc.geometry, PageGeometry::gost_a4());
        assert_eq!(doc.layout.font_set_hash, font_set().unwrap().hash());
    }

    #[test]
    fn runs_match_request_and_lines_reference_paragraphs() {
        let doc = open(ProtoDocument::ContractShort).unwrap();
        let req = request(ProtoDocument::ContractShort);
        assert_eq!(doc.paragraphs.len(), req.paragraphs.len());
        for (p, q) in doc.paragraphs.iter().zip(&req.paragraphs) {
            assert_eq!(p.id, q.id);
            let texts: Vec<&str> = p.runs.iter().map(|r| r.text.as_str()).collect();
            let expected: Vec<&str> = q.runs.iter().map(|r| r.text.as_str()).collect();
            assert_eq!(texts, expected);
        }
        // Times New Roman → PT Astra Serif, Arial → Liberation Sans (ADR-0002).
        let families: std::collections::BTreeSet<&str> = doc
            .paragraphs
            .iter()
            .flat_map(|p| p.runs.iter().map(|r| r.layout_family.as_str()))
            .collect();
        assert!(families.contains("PT Astra Serif"));
        // Strut пустого абзаца — шрифт по умолчанию после подстановки (Times New Roman 14).
        let empty = doc.paragraphs.iter().find(|p| p.runs.is_empty());
        if let Some(p) = empty {
            assert_eq!(
                p.strut,
                ProtoFont {
                    layout_family: "PT Astra Serif".into(),
                    size_half_pt: 28,
                    bold: false,
                    italic: false
                }
            );
        }
        // Strut непустого абзаца — шрифт первого фрагмента с текстом.
        let p = &doc.paragraphs[0];
        assert_eq!(p.strut.size_half_pt, p.runs[0].size_half_pt);
        assert_eq!(p.strut.bold, p.runs[0].bold);
        for line in doc.layout.pages.iter().flat_map(|p| &p.lines) {
            let p = doc
                .paragraphs
                .iter()
                .find(|p| p.id == line.paragraph_id)
                .unwrap();
            let len: usize = p.runs.iter().map(|r| r.text.encode_utf16().count()).sum();
            assert!(line.start <= line.end && line.end as usize <= len);
        }
    }

    #[test]
    fn serializes_in_contract_shape() {
        let doc = open(ProtoDocument::ContractShort).unwrap();
        let json = serde_json::to_value(&doc).unwrap();
        assert!(json["geometry"]["widthEmu"].is_number());
        assert!(json["paragraphs"][0]["runs"][0]["layoutFamily"].is_string());
        assert!(json["layout"]["pages"][0]["lines"][0]["extraWordSpacingEmu"].is_number());
    }

    #[test]
    fn join_error_is_generic() {
        let e = join_error();
        assert_eq!(e.code, ErrorCode::Layout);
    }

    #[test]
    fn command_runs_on_blocking_pool() {
        let doc = tauri::async_runtime::block_on(proto_layout_open(ProtoDocument::ContractShort))
            .unwrap();
        assert!(!doc.layout.pages.is_empty());
    }

    #[test]
    fn layout_errors_are_generic() {
        let e = layout_error(LayoutError::InvalidArgument(
            "абзац № 3: подробности".into(),
        ));
        assert_eq!(e.code, ErrorCode::InvalidArgument);
        assert!(!e.message.contains("абзац"));
        assert_eq!(
            layout_error(LayoutError::Font(String::new())).code,
            ErrorCode::Font
        );
        assert_eq!(
            layout_error(LayoutError::Internal(String::new())).code,
            ErrorCode::Layout
        );
    }
}
