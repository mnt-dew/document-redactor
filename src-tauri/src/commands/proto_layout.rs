//! Команды прототипа P-1 (ADR-0001, RISK-1, ED-1, NFR-2):
//! - `proto_layout_open` (S0-22, S0-23) — раскладка синтетического обезличенного документа
//!   и открытие сеанса раскладки;
//! - `proto_layout_update` (S0-23, вариант C1) — инкрементальный пересчёт изменённых абзацев;
//! - `proto_layout_close` (S0-23) — закрытие сеанса.
//!
//! Интерфейс выбирает документ из фиксированного списка ([`ProtoDocument`]); путей к файлам
//! команды не принимают и файлов не читают (SHELL-1). Прототипные команды: на этапе 2 их
//! заменят рабочие команды открытия документа и раскладки.
//!
//! Сами команды и синтетический корпус собираются только с feature `proto` (её включает
//! `pnpm tauri dev`; в `pnpm tauri build` её нет). Типы компилируются всегда: они входят в
//! сгенерированный контракт TS, который не зависит от набора feature.

#[cfg(feature = "proto")]
use std::sync::{Arc, Mutex};

#[cfg(feature = "proto")]
use rdk_layout::corpus::{SECTIONS_100_PAGES, synthetic_contract};
use rdk_layout::{Align, LayoutResult, PageGeometry};
#[cfg(feature = "proto")]
use rdk_layout::{
    FontSet, LayoutDelta, LayoutError, LayoutPatch, LayoutRequest, LayoutSession, font_set,
    paragraph_strut,
};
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
    /// Имя шрифта из документа (как в `RunInput.fontFamily`), например «Times New Roman».
    pub font_family: String,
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
    /// Имя шрифта из документа (до подстановки).
    pub font_family: String,
    pub layout_family: String,
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
}

/// Абзац: идентификатор, фрагменты и свойства абзаца (для редактора S0-23: из них интерфейс
/// собирает `ParagraphInput` изменённого абзаца). Смещения строк `LineBox.start`/`end` — в
/// UTF-16 по склеенному тексту фрагментов.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoParagraph {
    pub id: String,
    pub runs: Vec<ProtoRun>,
    /// Шрифт строки по умолчанию («strut», `rdk_layout::paragraph_strut`): по нему ядро
    /// считает высоту и базовую линию пустой строки. Интерфейс ставит его на блок строки.
    pub strut: ProtoFont,
    pub align: Align,
    pub first_line_indent_emu: i32,
    pub line_spacing240: u16,
    pub space_before_emu: i32,
    pub space_after_emu: i32,
}

/// Документ для постраничного вида: сеанс раскладки, геометрия, абзацы и результат
/// раскладки ядра.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ProtoLayoutDocument {
    /// Сеанс для `proto_layout_update`/`proto_layout_close` (S0-23). Открыто не больше
    /// [`MAX_SESSIONS`] сеансов: при открытии сверх лимита закрывается самый давний.
    pub session_id: String,
    pub geometry: PageGeometry,
    pub paragraphs: Vec<ProtoParagraph>,
    pub layout: LayoutResult,
}

/// Наибольшее число открытых сеансов раскладки (ограничение памяти: сеанс 100 страниц —
/// единицы мегабайт).
pub const MAX_SESSIONS: usize = 4;

/// Наибольшая длина идентификатора сеанса, байты.
pub const MAX_SESSION_ID_BYTES: usize = 64;

/// Открытые сеансы раскладки (состояние Tauri). Порядок — от давно использованного к
/// недавнему: при переполнении закрывается первый.
#[cfg(feature = "proto")]
#[derive(Default)]
pub struct ProtoSessions {
    inner: Mutex<Registry>,
}

#[cfg(feature = "proto")]
#[derive(Default)]
struct Registry {
    next: u64,
    sessions: Vec<(String, LayoutSession)>,
}

#[cfg(feature = "proto")]
fn session_not_found() -> CoreError {
    CoreError::new(ErrorCode::NotFound, "Сеанс раскладки не найден")
}

#[cfg(feature = "proto")]
impl ProtoSessions {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Registry>, CoreError> {
        // Отравленный мьютекс (паника в другом потоке) — ошибка команды, а не паника.
        self.inner.lock().map_err(|_| join_error())
    }

    /// Регистрирует сеанс и возвращает его идентификатор.
    pub fn insert(&self, session: LayoutSession) -> Result<String, CoreError> {
        let mut reg = self.lock()?;
        reg.next = reg.next.wrapping_add(1);
        let id = format!("layout-{}", reg.next);
        if reg.sessions.len() >= MAX_SESSIONS {
            reg.sessions.remove(0);
        }
        reg.sessions.push((id.clone(), session));
        Ok(id)
    }

    /// Применяет изменение к сеансу `patch.session_id`.
    pub fn update(&self, patch: &LayoutPatch) -> Result<LayoutDelta, CoreError> {
        check_session_id(&patch.session_id)?;
        let mut reg = self.lock()?;
        let pos = reg
            .sessions
            .iter()
            .position(|(id, _)| *id == patch.session_id)
            .ok_or_else(session_not_found)?;
        // Недавно использованный — в конец.
        let entry = reg.sessions.remove(pos);
        reg.sessions.push(entry);
        let (_, session) = reg.sessions.last_mut().ok_or_else(CoreError::internal)?;
        session.update(patch).map_err(layout_error)
    }

    /// Выполняет `f` над сеансом `session_id` (только чтение; например, экспорт в PDF, S0-24).
    pub fn with_session<T>(
        &self,
        session_id: &str,
        f: impl FnOnce(&LayoutSession) -> T,
    ) -> Result<T, CoreError> {
        check_session_id(session_id)?;
        let reg = self.lock()?;
        let (_, session) = reg
            .sessions
            .iter()
            .find(|(id, _)| id == session_id)
            .ok_or_else(session_not_found)?;
        Ok(f(session))
    }

    /// Закрывает сеанс.
    pub fn close(&self, session_id: &str) -> Result<(), CoreError> {
        check_session_id(session_id)?;
        let mut reg = self.lock()?;
        let pos = reg
            .sessions
            .iter()
            .position(|(id, _)| id == session_id)
            .ok_or_else(session_not_found)?;
        reg.sessions.remove(pos);
        Ok(())
    }

    /// Число открытых сеансов.
    pub fn len(&self) -> usize {
        self.inner.lock().map_or(0, |r| r.sessions.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(feature = "proto")]
pub(crate) fn check_session_id(id: &str) -> Result<(), CoreError> {
    if id.is_empty() || id.len() > MAX_SESSION_ID_BYTES {
        return Err(CoreError::invalid_argument(
            "Неверный идентификатор сеанса раскладки",
        ));
    }
    Ok(())
}

/// Состояние Tauri: сеансы под `Arc`, чтобы передавать их в пул блокирующих задач.
#[cfg(feature = "proto")]
pub type SessionsState = Arc<ProtoSessions>;

/// Раскладка — тяжёлая синхронная работа (сотни миллисекунд в debug), поэтому идёт в пуле
/// блокирующих задач, а не в потоке асинхронного рантайма.
#[cfg(feature = "proto")]
#[tauri::command]
pub async fn proto_layout_open(
    sessions: tauri::State<'_, SessionsState>,
    document: ProtoDocument,
) -> Result<ProtoLayoutDocument, CoreError> {
    super::traced(
        "proto_layout_open",
        open_on_pool(Arc::clone(&sessions), document).await,
    )
}

/// Открытие в пуле блокирующих задач (тело команды `proto_layout_open`).
#[cfg(feature = "proto")]
pub async fn open_on_pool(
    sessions: SessionsState,
    document: ProtoDocument,
) -> Result<ProtoLayoutDocument, CoreError> {
    tauri::async_runtime::spawn_blocking(move || open(&sessions, document))
        .await
        .unwrap_or_else(|_| Err(join_error()))
}

/// Пересчёт в пуле блокирующих задач (тело команды `proto_layout_update`).
#[cfg(feature = "proto")]
pub async fn update_on_pool(
    sessions: SessionsState,
    patch: LayoutPatch,
) -> Result<LayoutDelta, CoreError> {
    tauri::async_runtime::spawn_blocking(move || sessions.update(&patch))
        .await
        .unwrap_or_else(|_| Err(join_error()))
}

/// Инкрементальный пересчёт (вариант C1).
#[cfg(feature = "proto")]
#[tauri::command]
pub async fn proto_layout_update(
    sessions: tauri::State<'_, SessionsState>,
    patch: LayoutPatch,
) -> Result<LayoutDelta, CoreError> {
    super::traced(
        "proto_layout_update",
        update_on_pool(Arc::clone(&sessions), patch).await,
    )
}

/// Закрытие сеанса: только удаление из списка, без тяжёлой работы — пул блокирующих задач
/// не нужен.
#[cfg(feature = "proto")]
#[tauri::command]
pub async fn proto_layout_close(
    sessions: tauri::State<'_, SessionsState>,
    session_id: String,
) -> Result<(), CoreError> {
    super::traced("proto_layout_close", sessions.close(&session_id))
}

/// Задача раскладки завершилась паникой или отменена.
#[cfg(feature = "proto")]
pub(crate) fn join_error() -> CoreError {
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

/// Раскладывает выбранный документ и открывает сеанс.
#[cfg(feature = "proto")]
pub fn open(
    sessions: &ProtoSessions,
    document: ProtoDocument,
) -> Result<ProtoLayoutDocument, CoreError> {
    let req = request(document);
    let fonts = font_set().map_err(layout_error)?;
    let mut paragraphs = Vec::with_capacity(req.paragraphs.len());
    for p in &req.paragraphs {
        let mut runs = Vec::with_capacity(p.runs.len());
        for r in &p.runs {
            let font = resolve_font(fonts, &r.font_family, r.size_half_pt, r.bold, r.italic)?;
            runs.push(ProtoRun {
                text: r.text.clone(),
                font_family: font.font_family,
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
            align: p.align,
            first_line_indent_emu: p.first_line_indent_emu,
            line_spacing240: p.line_spacing240,
            space_before_emu: p.space_before_emu,
            space_after_emu: p.space_after_emu,
        });
    }
    let geometry = req.geometry;
    let (session, layout) = LayoutSession::open(req).map_err(layout_error)?;
    let session_id = sessions.insert(session)?;
    Ok(ProtoLayoutDocument {
        session_id,
        geometry,
        paragraphs,
        layout,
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
        font_family: family.to_owned(),
        layout_family,
        size_half_pt,
        bold,
        italic,
    })
}

/// Ошибка раскладки → ошибка команды. Сообщения `LayoutError` не содержат текста
/// документа (NFR-5), но в интерфейс передаём только общие формулировки.
#[cfg(feature = "proto")]
pub(crate) fn layout_error(e: LayoutError) -> CoreError {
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

    /// Форма `LayoutPatch` в JSON — как в контракте TS (camelCase, `order` может быть null).
    #[test]
    fn patch_shape_in_contract() {
        let json = serde_json::json!({
            "sessionId": "layout-1",
            "upsert": [{
                "id": "p1",
                "runs": [{ "text": "а", "fontFamily": "Times New Roman", "sizeHalfPt": 28,
                           "bold": false, "italic": true }],
                "align": "justify", "firstLineIndentEmu": 450000, "lineSpacing240": 360,
                "spaceBeforeEmu": 0, "spaceAfterEmu": 0
            }],
            "remove": [],
            "order": null
        });
        let patch: rdk_layout::LayoutPatch = serde_json::from_value(json).unwrap();
        assert_eq!(patch.upsert[0].runs[0].text, "а");
        assert!(patch.order.is_none());
    }
}

#[cfg(test)]
#[cfg(feature = "proto")]
mod tests {
    use super::*;

    fn open_doc(document: ProtoDocument) -> (ProtoSessions, ProtoLayoutDocument) {
        let sessions = ProtoSessions::default();
        let doc = open(&sessions, document).unwrap();
        (sessions, doc)
    }

    #[test]
    fn opens_100_page_contract() {
        let (sessions, doc) = open_doc(ProtoDocument::Contract100);
        assert!(doc.layout.pages.len() >= 100);
        assert_eq!(doc.geometry, PageGeometry::gost_a4());
        assert_eq!(doc.layout.font_set_hash, font_set().unwrap().hash());
        assert_eq!(sessions.len(), 1);
        // Результат сеанса совпадает с полной раскладкой.
        let full = rdk_layout::layout(&request(ProtoDocument::Contract100)).unwrap();
        assert_eq!(doc.layout.pages, full.pages);
    }

    #[test]
    fn runs_match_request_and_lines_reference_paragraphs() {
        let (_s, doc) = open_doc(ProtoDocument::ContractShort);
        let req = request(ProtoDocument::ContractShort);
        assert_eq!(doc.paragraphs.len(), req.paragraphs.len());
        for (p, q) in doc.paragraphs.iter().zip(&req.paragraphs) {
            assert_eq!(p.id, q.id);
            assert_eq!(p.align, q.align);
            assert_eq!(p.first_line_indent_emu, q.first_line_indent_emu);
            assert_eq!(p.line_spacing240, q.line_spacing240);
            let texts: Vec<&str> = p.runs.iter().map(|r| r.text.as_str()).collect();
            let expected: Vec<&str> = q.runs.iter().map(|r| r.text.as_str()).collect();
            assert_eq!(texts, expected);
            for (r, s) in p.runs.iter().zip(&q.runs) {
                assert_eq!(r.font_family, s.font_family);
            }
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
                    font_family: "Times New Roman".into(),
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
        let (_s, doc) = open_doc(ProtoDocument::ContractShort);
        let json = serde_json::to_value(&doc).unwrap();
        assert!(json["sessionId"].is_string());
        assert!(json["geometry"]["widthEmu"].is_number());
        assert!(json["paragraphs"][0]["runs"][0]["layoutFamily"].is_string());
        assert!(json["paragraphs"][0]["runs"][0]["fontFamily"].is_string());
        assert_eq!(json["paragraphs"][0]["align"], "center");
        assert!(json["layout"]["pages"][0]["lines"][0]["extraWordSpacingEmu"].is_number());
        // У непустой строки поля emptyFont нет.
        assert!(
            json["layout"]["pages"][0]["lines"][0]
                .get("emptyFont")
                .is_none()
        );
    }

    fn edit_patch(doc: &ProtoLayoutDocument, text: &str) -> LayoutPatch {
        let req = request(ProtoDocument::ContractShort);
        let mut p = req.paragraphs[2].clone();
        p.runs[0].text.push_str(text);
        LayoutPatch {
            session_id: doc.session_id.clone(),
            upsert: vec![p],
            remove: Vec::new(),
            order: None,
        }
    }

    #[test]
    fn update_and_close_session() {
        let (sessions, doc) = open_doc(ProtoDocument::ContractShort);
        let delta = sessions
            .update(&edit_patch(&doc, " дополнительный текст"))
            .unwrap();
        assert_eq!(delta.shaped_paragraphs, 1);
        assert!(!delta.changed_pages.is_empty());
        sessions.close(&doc.session_id).unwrap();
        assert!(sessions.is_empty());
        // Закрытый сеанс — ошибка «не найден», а не паника.
        let e = sessions.update(&edit_patch(&doc, "x")).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert_eq!(
            sessions.close(&doc.session_id).unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn bad_session_ids_and_patches_are_errors() {
        let (sessions, doc) = open_doc(ProtoDocument::ContractShort);
        let mut patch = edit_patch(&doc, "x");
        patch.session_id = String::new();
        assert_eq!(
            sessions.update(&patch).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        patch.session_id = "x".repeat(65);
        assert_eq!(
            sessions.update(&patch).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        patch.session_id = "layout-999".to_owned();
        assert_eq!(
            sessions.update(&patch).unwrap_err().code,
            ErrorCode::NotFound
        );
        // Неверный абзац в изменении — invalid_argument без подробностей.
        let mut patch = edit_patch(&doc, "x");
        patch.upsert[0].line_spacing240 = 0;
        let e = sessions.update(&patch).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidArgument);
        assert_eq!(e.message, "Неверные параметры раскладки");
    }

    #[test]
    fn sessions_are_limited() {
        let sessions = ProtoSessions::default();
        let first = open(&sessions, ProtoDocument::ContractShort).unwrap();
        let second = open(&sessions, ProtoDocument::ContractShort).unwrap();
        // Обращение ко второму... первый становится самым давним только после него.
        sessions.update(&edit_patch(&first, "")).unwrap();
        for _ in 0..MAX_SESSIONS - 1 {
            open(&sessions, ProtoDocument::ContractShort).unwrap();
        }
        assert_eq!(sessions.len(), MAX_SESSIONS);
        // Вытеснен самый давно использованный — второй, а не первый.
        assert_eq!(
            sessions.update(&edit_patch(&second, "")).unwrap_err().code,
            ErrorCode::NotFound
        );
        sessions.update(&edit_patch(&first, "")).unwrap();
    }

    /// Команды open/update выполняются в пуле блокирующих задач и работают через общий
    /// `Arc` состояния.
    #[test]
    fn commands_run_on_blocking_pool() {
        let sessions = SessionsState::default();
        let doc = tauri::async_runtime::block_on(open_on_pool(
            Arc::clone(&sessions),
            ProtoDocument::ContractShort,
        ))
        .unwrap();
        assert!(!doc.layout.pages.is_empty());
        let delta = tauri::async_runtime::block_on(update_on_pool(
            Arc::clone(&sessions),
            edit_patch(&doc, " текст"),
        ))
        .unwrap();
        assert_eq!(delta.shaped_paragraphs, 1);
        sessions.close(&doc.session_id).unwrap();
        let e = tauri::async_runtime::block_on(update_on_pool(sessions, edit_patch(&doc, "x")))
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }

    #[test]
    fn join_error_is_generic() {
        let e = join_error();
        assert_eq!(e.code, ErrorCode::Layout);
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
