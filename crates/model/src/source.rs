//! Вход распознавания структуры: «плоский» документ в порядке чтения (план этапа 1, 3.2; S1-13).
//!
//! `io_docx::read_docx` превращает `document.xml` в [`SourceDocument`]: абзацы и таблицы с
//! готовыми (отрисованными) номерами автонумерации, стилями и подсказками. Деревья СЕ из него
//! строит `parser`. Позже тот же вход дадут PDF и OCR. Типы не сериализуются: это
//! промежуточный результат в памяти, не формат файла.
//!
//! Здесь же — [`ImportWarning`]: предупреждения импорта без потерь (ADR-0008, «Что теряется»).

use crate::ce::{CeKind, NumberSeparator, VMerge};
use crate::document::{LayoutCompat, PageSetup};
use crate::ids::{CeId, StyleId};
use crate::inline::Inline;
use crate::props::{Emu, ParagraphProps, RunProps};
use serde::{Deserialize, Serialize};

/// Номер абзаца, как его показывает Word (автонумерация, ADR-0008, раздел 1): уже «отрисован».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoNumber {
    /// Текст номера, например «2.1.», «в)», «5(1).».
    pub label: String,
    /// `w:numId` экземпляра списка.
    pub num_id: u32,
    /// Уровень 0..=8.
    pub ilvl: u8,
    /// Что стоит после номера.
    pub suff: NumberSeparator,
    /// Оформление самого номера (`w:lvl/w:rPr`), если задано.
    pub run_props: Option<RunProps>,
}

/// Закладка `_rdk…` на абзаце (ADR-0008, раздел 3): UUID СЕ и, если закодирован, её вид.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RdkBookmark {
    /// UUID СЕ.
    pub id: CeId,
    /// Вид СЕ по коду закладки (`_rdk<k>_…`); `None` — прежний формат без кода (`_rdk_…`).
    pub kind: Option<CeKind>,
    /// UUID уже встречался на более раннем абзаце: СЕ получит новый UUID, `parser` выдаст находку
    /// `bookmarkDuplicate` (ADR-0008, раздел 3).
    pub duplicate: bool,
}

/// Абзац исходного документа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceParagraph {
    /// Порядковый номер блока в порядке документа (абзацы и таблицы вместе, содержимое ячеек
    /// идёт после самой таблицы); с 0.
    pub index: u32,
    /// Содержимое (каноническая форма, [`crate::canonicalize`]).
    pub content: Vec<Inline>,
    /// Стиль абзаца (профиль оформления); `None` — стиль по умолчанию.
    pub style: Option<StyleId>,
    /// Прямое форматирование абзаца. Маркер маркированного списка — в `list_marker`.
    pub props: ParagraphProps,
    /// Номер автонумерации (кроме маркеров: те в `props.list_marker`).
    pub auto_number: Option<AutoNumber>,
    /// UUID из закладки `_rdk…`: у абзаца с несколькими закладками — последней (внутренней СЕ).
    pub id_hint: Option<CeId>,
    /// Вид СЕ: по закладке (последней, если в ней есть код), иначе по стилю профиля.
    pub kind_hint: Option<CeKind>,
    /// Все закладки `_rdk…` абзаца, от внешней СЕ к внутренней (дубликаты UUID отброшены).
    pub bookmarks: Vec<RdkBookmark>,
    /// Итоговый `w:outlineLvl` абзаца (S1-15, PARSE-2): прямой, иначе из стиля по `basedOn`.
    /// 0..=8 — уровень структуры, 9 — явно «основной текст»; `None` — не задан нигде.
    pub outline_level: Option<u8>,
}

/// Ячейка таблицы.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCell {
    /// Сколько граф сетки занимает ячейка.
    pub grid_span: u16,
    /// Вертикальное объединение.
    pub v_merge: Option<VMerge>,
    /// Абзацы и вложенные таблицы.
    pub content: Vec<SourceBlock>,
}

/// Строка таблицы.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceRow {
    /// Ячейки; сумма `grid_span` не больше числа граф сетки.
    pub cells: Vec<SourceCell>,
}

/// Таблица.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceTable {
    /// Порядковый номер блока (как у [`SourceParagraph::index`]).
    pub index: u32,
    /// Ширины граф сетки (`w:tblGrid`); `None` — ширина не задана.
    pub grid: Vec<Option<Emu>>,
    /// Строки.
    pub rows: Vec<SourceRow>,
}

/// Блок: абзац или таблица. Почти все блоки — абзацы, поэтому упаковка (Box) только добавила бы
/// косвенность (план этапа 1, 3.2: `Paragraph(SourceParagraph)`).
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceBlock {
    Paragraph(SourceParagraph),
    Table(SourceTable),
}

/// Как раздел начинается (`w:sectPr/w:type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SectionBreak {
    /// С новой страницы (по умолчанию).
    #[default]
    NextPage,
    /// На той же странице.
    Continuous,
    /// С чётной страницы.
    EvenPage,
    /// С нечётной страницы.
    OddPage,
    /// С новой колонки.
    NextColumn,
}

/// Раздел (`w:sectPr`): параметры страницы и первый блок раздела.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSection {
    /// Индекс первого блока раздела в `SourceDocument::blocks` (верхний уровень).
    pub first_block: u32,
    /// Размер, ориентация, поля и расстояния до колонтитулов; проходит `PageSetup::is_valid`.
    pub page: PageSetup,
    /// Особый колонтитул первой страницы (`w:titlePg`).
    pub title_page: bool,
    /// Как раздел начинается.
    pub break_kind: SectionBreak,
    /// Верхние колонтитулы раздела (S1-14); не заданные в разделе наследуются от предыдущего.
    pub headers: SourceHfRefs,
    /// Нижние колонтитулы раздела (S1-14).
    pub footers: SourceHfRefs,
}

/// Ссылки раздела на колонтитулы по видам страниц: индексы в
/// [`SourceDocument::headers_footers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceHfRefs {
    /// Обычные страницы (`w:type="default"`).
    pub default: Option<u32>,
    /// Первая страница (`first`; действует при `title_page`).
    pub first: Option<u32>,
    /// Чётные страницы (`even`; действует при `even_and_odd_headers`).
    pub even: Option<u32>,
}

/// Колонтитул: блоки верхнего уровня (абзацы и таблицы), поля `PAGE`/`NUMPAGES` — `Inline::Field`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceHeaderFooter {
    /// Блоки в порядке документа.
    pub blocks: Vec<SourceBlock>,
}

/// Сноска (S1-14). Обычные и концевые сноски — в одном списке (концевые стали обычными,
/// `endnotesAsFootnotes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFootnote {
    /// Идентификатор сноски; на неё указывает `Inline::FootnoteRef` в абзацах тела. Если у первого
    /// абзаца сноски есть закладка `_rdkf_…` — её UUID, иначе временный (`parser` назначит свой).
    pub id: CeId,
    /// `id` временный (нет закладки `_rdkf_…`): `parser` обязан заменить его на постоянный UUID
    /// сноски вместе со всеми `Inline::FootnoteRef` на неё.
    pub temporary: bool,
    /// Абзацы и таблицы сноски.
    pub blocks: Vec<SourceBlock>,
}

/// Исходный документ.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceDocument {
    /// Блоки верхнего уровня в порядке документа.
    pub blocks: Vec<SourceBlock>,
    /// Разделы по порядку; `first_block` строго возрастает, у первого — 0. Пусто, если у
    /// документа нет ни одного `w:sectPr`.
    pub sections: Vec<SourceSection>,
    /// Параметры совместимости с Word (`settings.xml`).
    pub compat: LayoutCompat,
    /// Сноски в порядке первой ссылки на них из тела (S1-14).
    pub footnotes: Vec<SourceFootnote>,
    /// Колонтитулы (S1-14); разделы ссылаются на них по индексу.
    pub headers_footers: Vec<SourceHeaderFooter>,
    /// Разные колонтитулы чётных и нечётных страниц (`w:evenAndOddHeaders`).
    pub even_and_odd_headers: bool,
}

/// Код предупреждения импорта (план этапа 1, 3.3 и ADR-0008). Предупреждение — потеря или
/// изменение, о которых надо сказать пользователю; молчаливых потерь нет.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportWarningCode {
    /// Исправления приняты (все).
    TrackedChangesAccepted,
    /// Исправления отклонены (все).
    TrackedChangesRejected,
    /// Примечания отброшены.
    CommentsDropped,
    /// Плавающий объект стал встроенным.
    FloatingObjectInlined,
    /// Объект (изображение, OLE, формула, `altChunk`) отброшен или заменён заглушкой.
    ObjectDropped,
    /// Неизвестное или ещё не поддерживаемое содержимое отброшено.
    UnknownContentDropped,
    /// Поле заменено текстом результата.
    FieldResultOnly,
    /// Шрифт заменён.
    FontSubstituted,
    /// Файл в Strict OOXML.
    StrictOoxml,
    /// Концевые сноски стали обычными.
    EndnotesAsFootnotes,
    /// Ссылка с недопустимой схемой отброшена, текст сохранён.
    UnsafeLinkDropped,
    /// Из текста удалены недопустимые символы XML.
    InvalidCharsRemoved,
    /// Некорректная связь пакета пропущена (S1-10).
    RelationshipSkipped,
    /// Значения свойств приведены к допустимым (S1-11, S1-13).
    PropsClamped,
    /// Значение не число: свойство пропущено (S1-11).
    BadValue,
    /// Цикл `basedOn` разорван (S1-11).
    StyleCycle,
    /// Повтор `styleId` проигнорирован (S1-11).
    StyleDuplicate,
    /// Стилей больше предела (S1-11).
    StyleLimit,
    /// Стиль без годного `styleId` отброшен (S1-11).
    StyleIdInvalid,
    /// `basedOn` на несуществующий стиль или стиль другого вида (S1-11).
    BasedOnInvalid,
    /// Темы документа нет или она не читается: шрифты темы не раскрыты (S1-11, S1-13).
    ThemeMissing,
    /// Форматирование, которого нет в модели (`caps`, `smallCaps`), отброшено (S1-11).
    FormatDropped,
    /// Формат номера не поддерживается: отрисован как `decimal` (S1-12).
    NumberFormatUnsupported,
    /// Число не помещается в формат номера: отрисовано цифрами (S1-12).
    NumberFallback,
    /// `abstractNum`/`num` больше предела (S1-12).
    NumberingLimit,
    /// Цикл `numStyleLink` (S1-12).
    NumStyleLinkCycle,
    /// `numStyleLink` ведёт в пустоту (S1-12).
    NumStyleLinkMissing,
    /// Повтор определения нумерации (S1-12).
    NumberingDuplicate,
    /// Абзац ссылается на несуществующий `w:num` (S1-12).
    NumMissing,
    /// У списка нет нужного уровня (S1-12).
    LevelMissing,
    /// `ilvl` вне 0..8 (S1-12).
    IlvlOutOfRange,
    /// Часть пакета не прочитана, взяты значения по умолчанию (S1-13).
    PartUnreadable,
    /// Повтор UUID в закладках `_rdk…`: первая закладка сохранена, остальные не учтены (ADR-0008).
    BookmarkDuplicate,
    /// Вложенность таблиц глубже предела: текст ячеек вынесен в родительскую (ADR-0005).
    NestingTooDeep,
    /// Пустая таблица или строка без ячеек пропущена.
    EmptyTableDropped,
    /// Строка таблицы шире сетки или граф больше предела: подрезано (ADR-0005).
    TableGridTrimmed,
    /// Закладка `_rdk…` без абзаца (в конце тела, ячейки, сноски, колонтитула) отброшена (S1-14).
    BookmarkOrphaned,
}

/// Предупреждение импорта: код, сколько случаев и (если есть) СЕ.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportWarning {
    pub code: ImportWarningCode,
    pub count: u32,
    /// СЕ, к которой относится предупреждение; при импорте DOCX — `None`.
    pub ce_id: Option<CeId>,
}
