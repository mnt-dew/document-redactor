# План этапа 1 «Модель и импорт/экспорт DOCX»

- Дата: 12.12.2026 · Автор: architect · Основание: ТЗ v1.0, разделы 4.2, 4.4, 5, 6.3, 6.5, 9, 11, 12, 14
- Предыдущий этап: `docs/plans/stage-0.md` (на Windows завершён; Linux-задачи отложены до ВМ, `docs/STATUS.md`)
- ADR этапа (готовит architect в задачах S1-01 и S1-02, варианты и рекомендации — в разделе 2):
  - 0005 Разбор ZIP/XML и защита от вредоносных файлов
  - 0006 Модель документа: дерево СЕ
  - 0007 Формат файла `.rdk`
  - 0008 Соответствие DOCX ↔ модель (нумерация, идентичность СЕ, стили, потери)
  - 0009 Выбор файлов и дескрипторы документов в оболочке
  - 0010 `harfrust` + `skrifa` (меняет 0001 п. 2; «Принято» после S1-27)
  - Дополнения принятых ADR (решения не меняются, отметки в шапках): 0003 п. 4 → ADR-0009 (коды ошибок, S1-23), 0004 п. 1–3 → ADR-0005 п. 8 (фаззинг, S1-29) и ADR-0009 (`deny.toml`)

## 1. Цель

Получить в ядре настоящую модель документа (дерево СЕ с постоянными UUID), формат `.rdk`, импорт DOCX с распознаванием структуры, экран «Проверьте структуру» и экспорт в DOCX с нативной автонумерацией, причём так, чтобы повторный импорт собственного экспорта давал ту же структуру.

Состав по ТЗ 11: MODEL-1…8, PARSE-1…4 (в ТЗ 11 опечатка «PARSE-1…5», раздел 8 п. 1), IO-1, IO-5, IO-7.

### Критерии приёмки (ТЗ, раздел 11)
1. **Эталонный договор 12.1 импортируется в верное дерево СЕ:** все 8 разделов, пункты 1.1…7.5.1. Проверка: эталон `tests/golden/dkp-zdanie-ds1/` (обезличенный `before.docx` и ожидаемый `structure.txt`) побайтно, в `cargo test` (S1-04, S1-19).
2. **Round-trip docx → rdk → docx → rdk без потерь структуры.** Проверка: S1-22 на эталоне 12.1, корпусе и сгенерированных моделях (`proptest`). «Структура» определена в разделе 3.4: типы, номера, вложенность, статусы, текст СЕ, UUID.
3. Дополнительно (из состава этапа):
   - экран IO-5 показывает дерево СЕ рядом с исходником, отмечает неоднозначности (PARSE-3) и позволяет поправить структуру до сохранения;
   - экспортированный DOCX открывается в Microsoft Word без сообщений о повреждении (ручной чек-лист, S1-22);
   - `scripts/check.ps1` зелёный на Windows, `scripts/check.sh` зелёный в CI (ubuntu-latest);
   - разбор входных файлов ограничен по размеру и глубине, XML без DTD и внешних сущностей, есть фаззинг (SHELL-4).

**Linux.** Ядро этапа 1 платформенно-независимо, и все тесты ядра (эталоны, round-trip, свойства) идут в CI на ubuntu-latest. Ручные проверки на Astra и РЕД ОС (диалоги выбора файлов, экран IO-5 в WebKitGTK) **не блокируют** этап. Они добавляются в список «Отложено до появления ВМ Linux» в `docs/STATUS.md` (S1-31).

### Не входит в этап 1
- Редактор (ED-*). Документ после импорта показывается только для чтения: дерево и текст, без постраничного вида. Отображение модели в ProseMirror и раскладку модели делает этап 2.
- Библиотека, версии, блокировки (LIB-*, VER-*, STOR-*). `.rdk` сохраняется в файл, который выбирает пользователь.
- Справочник контрагентов (DIR-2). Стороны, извлечённые по PARSE-4, хранятся в карточке документа (раздел 8 п. 2).
- Редактирование карточки (LIB-4, этап 3). На экране IO-5 правятся только вид, номер, дата и название.
- Импорт `.doc`, PDF, сканов, новой редакции (IO-2…4, IO-6, этап 7). Модель и импорт закладывают под них основу: плоский «исходный документ» (раздел 3.2) и UUID в закладках DOCX.
- Рецензирование (ED-6). Входящие непринятые исправления при импорте принимаются или отклоняются по выбору пользователя (S1-14).
- Подсчёт абзацев для ссылок в формулировках (этап 4). В этапе 1 есть только функции модели с базовым правилом MODEL-6, а спорные случаи вынесены в раздел 8.

## 2. Архитектурные решения этапа (ADR)

Решения оформляются отдельными файлами `docs/adr/0005…0009` в задачах S1-01 и S1-02. Ниже — содержание, которое должно в них попасть.

### ADR-0005. Разбор ZIP/XML и защита от вредоносных файлов (SHELL-4, IO-1, MODEL-8)
ТЗ 4.2 уже выбрало `zip` и `quick-xml`, поэтому ADR фиксирует их настройку и защитные правила.
- **Варианты разбора XML:**
  - (а) поток событий `quick-xml::Reader` и собственное сопоставление элементов;
  - (б) `quick-xml` с serde (`serialize`): удобнее, но смешанное содержимое (runs, поля, закладки внутри абзаца) теряет порядок, а лимиты контролировать труднее;
  - (в) готовые crates для DOCX (`docx-rs` и подобные): противоречат ТЗ 4.2, зависимость от чужой модели, нет контроля над `numbering.xml`.
  
  **Рекомендация — (а).**
- **ZIP:** `zip` без функций по умолчанию. Только методы 0 (stored) и 8 (deflate), deflate — через `flate2` с бэкендом `miniz_oxide` (чистый Rust). Без bzip2, zstd, lzma, aes и time. Версия закреплена через `=`. Запасной вариант на случай проблем с цепочкой поставок `zip` — `rc-zip` (только чтение) плюс собственная запись stored/deflate. Этот же `miniz_oxide` используется для FlateDecode в PDF (S1-28): одна реализация deflate на весь проект.
- **Правила чтения** (общий модуль `rdk_model::container`, его использует и `io_docx`):
  - заявленным в архиве размерам не верить: распакованные байты считаются фактически;
  - лимиты по умолчанию (предварительные, уточняются в S1-07):
    | Что | Лимит |
    |---|---|
    | Размер файла | 64 МБ |
    | Записей в архиве | ≤ 4 096 |
    | Одна запись в распакованном виде | ≤ 64 МБ |
    | Сумма распакованного | ≤ 256 МБ |
    | Коэффициент сжатия записи | ≤ 200 (для записей > 1 МБ) |
  - повторяющиеся имена записей, шифрованные записи и неизвестные методы сжатия запрещены;
  - имена частей OPC сравниваются **без учёта регистра** (ECMA-376, часть 2).
- **XML:**
  - `<!DOCTYPE` — ошибка «файл повреждён или небезопасен» (защита от XXE и «миллиарда смехов»);
  - пользовательские сущности не раскрываются, только 5 стандартных и числовые;
  - глубина вложенности ≤ 256, атрибутов у элемента ≤ 128, абзацев в документе ≤ 200 000.
- **Запись** детерминирована: фиксированный порядок записей, время 1980-01-01 00:00, фиксированный уровень сжатия, без дополнительных полей.
- **Фаззинг:** `cargo-fuzz` в каталоге `fuzz/` (не член workspace, nightly) запускается в CI на ubuntu с ограничением по времени. Корпус и найденные падения прогоняются в обычном `cargo test` (stable). Требует правки ADR-0004.

### ADR-0006. Модель документа: дерево СЕ (MODEL-1…7)
- **Варианты:**
  - (A) плоский список абзацев, поверх которого размечена структура, как в OOXML. Импорт и экспорт проще, но MODEL-1 требует дерево, а сравнение по СЕ (DIFF-1) и ссылки на СЕ становятся сложнее;
  - (B) строго типизированное дерево (`Section { points }`, `Point { paragraphs, subpoints }`). Реальные документы нарушают жёсткую схему (абзац между пунктами, таблица внутри пункта), а смена типа СЕ (ED-9, IO-5) требует конвертации;
  - (C) единый узел СЕ: `kind`, общие поля (UUID, номер, статус, ссылка на изменяющий документ), упорядоченные дочерние узлы и данные, зависящие от вида (абзац — inline-содержимое, таблица — сетка). Допустимые сочетания родитель → потомок заданы таблицей инвариантов и проверяются `validate()` и `proptest`.
  
  **Рекомендация — (C):** узлы один к одному ложатся на узлы ProseMirror (этап 2), смена типа сводится к правке поля, а сравнение по UUID — к обходу дерева.
- **Абзац — тоже СЕ с UUID** (ТЗ 1.3, R8/R12 адресуют абзацы). Текст пункта — его первый дочерний абзац: «абзац первый» по п. 37 Приказа № 222 и MODEL-6. Наименование раздела, главы или приложения — отдельное поле `heading` (R18), в подсчёт абзацев оно не входит.
- **Номер — свойство СЕ** (MODEL-3, ED-3): `text` хранится как есть («2.3», «а», «5(1)», «IV»), отдельно — формат, суффикс («.», «)») и происхождение (автонумерация Word или набран вручную). В тексте абзаца номера нет.
- **Inline-содержимое:** плоские фрагменты текста с марками (жирный, курсив, подчёркивание, зачёркивание, верхний и нижний индекс, шрифт, кегль, цвет, выделение, ссылка) и атомарные узлы: сноска, разрыв строки, табуляция, изображение, поле, ссылка на СЕ (ED-10, тип заводится сразу, заполняется на этапе 2).
- **Оформление:** ссылка на стиль плюс прямое форматирование (как в OOXML). Итоговые свойства даёт `resolve()`. Так сохраняется round-trip в DOCX и смена профиля (ED-11).
- **Единицы — целые EMU, полупункты, 240-е доли интервала** (ADR-0001 п. 3). Чисел с плавающей точкой в модели нет.
- **Текст** при импорте нормализуется в Unicode NFC (`unicode-normalization`), иначе «й» из двух кодовых точек ломает сравнение и побайтовые эталоны. Неразрывный пробел, мягкий перенос, «№» и кавычки сохраняются как есть.
- **UUID v4** (`uuid` с `v4`). Генератор подставляется через `IdSource`: в тестах используются детерминированные последовательные UUID.
- Дерево не зависит от DOCX: плоский «исходный документ» (`model::source`, раздел 3.2) — общий вход распознавания для DOCX сейчас и для PDF и OCR на этапе 7. Поэтому `ocr` (может зависеть только от `model`) не нуждается в `parser`.

### ADR-0007. Формат `.rdk` (MODEL-8)
- **Контейнер — ZIP по MODEL-8.** Первая запись — `mimetype` без сжатия (`application/vnd.redakcia.rdk+zip`), как в ODF и EPUB: так файл распознаётся без распаковки. Далее `document.json`, `meta.json`, `styles.json`, `assets/<sha256>.<ext>`.
- **Варианты сериализации:**
  - (а) один `document.json` в канонической компактной форме;
  - (б) отдельный JSON на каждую СЕ (удобно для дедупликации в хранилище, но тысячи записей в ZIP и медленное открытие);
  - (в) JSON с отступами (удобно читать глазами, но больше размер).
  
  **Рекомендация — (а):** UTF-8 без BOM, поля в порядке объявления, словари как `BTreeMap`, без чисел с плавающей точкой. Два сохранения одной модели дают одинаковые байты.
- **Версии:**
  - `formatVersion: 1` — в `document.json`, `meta.json`, `styles.json`;
  - миграции: цепочка `vN → vN+1` над `serde_json::Value`, затем строгая десериализация (`deny_unknown_fields`);
  - файл более новой версии получает ошибку `newer_format` («Файл создан более новой версией „Редакции“»).
- **Последствия для этапов 3 и 8:**
  - хэш объекта в хранилище (STOR-1) лучше считать по каноническому содержимому, а не по байтам ZIP: байты deflate могут измениться при обновлении `miniz_oxide`. Решается в ADR хранилища на этапе 3;
  - при шифровании (SEC-2, STOR-3) шифруется `.rdk` целиком, формат контейнера от этого не меняется.

### ADR-0008. Соответствие DOCX ↔ модель (IO-1, IO-7, MODEL-2, MODEL-3)
- **Импорт нумерации:**
  - собственный «отрисовщик» `numbering.xml` воспроизводит номера так, как их показывает Word: `abstractNum`/`num`, `lvlOverride`/`startOverride`, `numStyleLink`/`styleLink`, нумерация через стиль абзаца, `lvlRestart`, `isLgl`, `start`, `lvlText` с `%1…%9`, форматы `decimal`, `russianLower`/`russianUpper`, `lowerLetter`, `upperRoman`/`lowerRoman`, `bullet`;
  - номер, набранный вручную, распознаёт `parser`.
- **Экспорт нумерации — варианты:**
  - (а) только нативные многоуровневые списки: Word перенумерует их сам, «5(1)» выразить нельзя;
  - (б) всегда текстовые номера: теряется нативная автонумерация (нарушает IO-7);
  - (в) **гибрид (рекомендуется):** нативный многоуровневый список по схеме нумерации профиля. Экспортёр прогоняет получившийся `numbering.xml` через тот же отрисовщик и сверяет номера с моделью. Где номер не совпадает (вставки «5(1)», пропуски, нестандартный ряд букв), для СЕ создаётся отдельный экземпляр `w:num` с `startOverride` или постоянным `lvlText` (например, `5(1).`). Номер-вставка с надстрочным индексом (настройка ED-3) пишется текстом с надстрочным фрагментом.
- **Идентичность СЕ:**
  - при экспорте каждая СЕ получает скрытую закладку `_rdk<k>_<uuid без дефисов>` с кодом вида `<k>` (38 символов, Word допускает до 40; в спайке S1-03 — `_rdk_<uuid>`, 37 символов), плюс карта структуры в `customXml` (ADR-0008 п. 3). При импорте UUID, вид и вложенность восстанавливаются из закладок и карты. Это и round-trip (IO-7), и основа сопоставления новой редакции (IO-6, этап 7);
  - вид СЕ дополнительно передаётся именованными стилями профиля: «Заголовок раздела», «Пункт», «Подпункт», «Абзац» (ED-2). Для распознавания это сильный признак (PARSE-2);
  - живучесть закладок при пересохранении в Word проверяет спайк S1-03.
- **Что теряется** (без молчаливых потерь, каждый случай — предупреждение импорта):
  - неизвестные элементы OOXML не сохраняются (opaque-блоков нет);
  - примечания (comments) отбрасываются;
  - плавающие объекты становятся встроенными;
  - OLE-объекты и `altChunk` заменяются заглушкой;
  - макросы (`vbaProject`) не читаются никогда.
- **Непринятые исправления** (`w:ins`/`w:del`/`w:moveFrom`/`w:moveTo`): при импорте пользователь выбирает «принять все», «отклонить все» или «отменить импорт» (S1-14). Молча не принимаются (PARSE-3).
- **Strict OOXML** (пространства имён `purl.oclc.org`) поддерживается сопоставлением пространств имён. `.docm` не принимается.
- **Свойства файла при экспорте:** `docProps/app.xml` с `Application=Редакция`, без автора и без времени. `core.xml` не пишется (защита ПДн, детерминизм).

### ADR-0009. Выбор файлов и дескрипторы документов (SHELL-1, ADR-0003 п. 4)
- **Варианты:**
  - (1) `tauri-plugin-dialog`, вызываемый только из Rust. Плагин тянет `tauri-plugin-fs`, что противоречит ADR-0003 п. 5;
  - (2) **`rfd` напрямую в `src-tauri` (рекомендуется):** на Windows — системный IFileDialog, на Linux — GTK3 (уже есть в дереве через Tauri), без xdg-portal и D-Bus. Диалог вызывается в главном потоке через `run_on_main_thread`;
  - (3) собственный диалог в интерфейсе по списку файлов из ядра: плохой UX и расширение поверхности SHELL-1.
- **Дескрипторы:** интерфейс получает непрозрачный `DocHandle` или `sessionId`, пути не получает и не передаёт. Открытые документы хранятся в реестре оболочки (не больше 8).
- **Перетаскивание файлов в окно:** `dragDropEnabled: false`. Если понадобится — обработка в Rust с выдачей дескриптора, отдельным решением.
- Чтение файлов с лимитом размера и атомарная запись (временный файл, `fsync`, `rename`; NFR-3) — в `rdk-storage` (модуль `file`, не под `probe`). Оболочка вызывает его, сама с `std::fs` не работает.

## 3. Интерфейсы этапа 1

### 3.1. Связи crates
Таблица `docs/plans/stage-0.md` п. 2.1 **не меняется**. Задействуются уже разрешённые связи:

| Crate | Новые зависимости внутри ядра |
|---|---|
| `parser` | `model`, `lang` |
| `io_docx` | `model` (вход распознавания — `model::source`); `parser` — только в dev-dependencies для round-trip-тестов (S1-22) |
| `storage` | `model` (модуль `file`) |
| `src-tauri` | `model`, `parser`, `io_docx`, `storage` |

Номера и ряды (десятичные, римские, буквы русского алфавита, вставки `N(k)`) живут в `model::numbering`: они нужны и `io_docx` (которому `lang` недоступен), и редактору (ED-3), и NUM-2. В `lang` остаются слова: склонение и порядковые числительные (GEN-7).

Новые внешние зависимости (версии через `=`, проверка `cargo deny`): `uuid` (v4), `zip`, `flate2` (rust_backend) / `miniz_oxide`, `quick-xml`, `unicode-normalization`, `sha2` (имена вложений `.rdk`, ADR-0007), `rfd` (только `src-tauri`). Для S1-27 — `harfrust`, `skrifa` вместо `rustybuzz`, `ttf-parser`.

### 3.2. Rust: границы модулей

```rust
// rdk-model
pub struct RdkFile { pub document: Document, pub card: DocumentCard, pub styles: StyleProfile,
                     pub assets: BTreeMap<AssetId, Asset> }
pub mod rdk {
    pub fn write(file: &RdkFile) -> Result<Vec<u8>, RdkError>;              // детерминированно
    pub fn read(bytes: &[u8], limits: &container::Limits) -> Result<RdkRead, RdkError>; // миграции + validate()
    pub struct RdkRead { pub file: RdkFile, pub warnings: Vec<RdkWarning> } // assetUnreferenced, assetMissing (ADR-0007)
}
impl Document { pub fn validate(&self) -> Result<(), Vec<Invariant>>; }
pub trait IdSource { fn next_id(&mut self) -> CeId; }      // RandomIds (v4) / SeqIds (тесты)
pub mod numbering { /* NumberFormat, format_label(), parse_label(), next_insert("5") -> "5(1)" */ }
pub mod edit { pub fn apply(doc: &mut Document, op: &StructureEdit, ids: &mut dyn IdSource) -> Result<EditUndo, EditError>; }
pub mod source {                                            // вход распознавания (DOCX, позже PDF/OCR)
    pub struct SourceDocument { pub blocks: Vec<SourceBlock>, pub footnotes: Vec<SourceFootnote>,
                                pub sections: Vec<SectionSetup>, pub headers_footers: Vec<HeaderFooter> }
    pub enum SourceBlock { Paragraph(SourceParagraph), Table(SourceTable) }
    pub struct SourceParagraph {
        pub index: u32, pub content: Vec<Inline>, pub style: Option<StyleId>, pub props: ParagraphProps,
        pub auto_number: Option<AutoNumber>,               // { label: "2.1.", num_id, ilvl, suff, run_props } — уже «отрисован»
        pub id_hint: Option<CeId>,                         // из закладки _rdk_<uuid>
        pub kind_hint: Option<CeKind>,                     // из стиля профиля «Пункт» и т.п.
    }
}
pub mod container { pub struct Limits { /* ADR-0005 */ } pub struct SafeZip; /* чтение с лимитами */ }

// rdk-io-docx
pub fn read_docx(bytes: &[u8], opts: &DocxReadOptions) -> Result<DocxImport, DocxError>;
pub struct DocxReadOptions { pub limits: Limits, pub tracked_changes: TrackedChanges /* Fail|AcceptAll|RejectAll */ }
pub struct DocxImport { pub source: SourceDocument, pub styles: StyleProfile,
                        pub assets: BTreeMap<AssetId, Asset>, pub warnings: Vec<ImportWarning>,
                        pub tracked_changes_found: u32 }
pub fn write_docx(file: &RdkFile, opts: &DocxWriteOptions) -> Result<Vec<u8>, DocxError>; // детерминированно

// rdk-parser
pub fn recognize(src: &SourceDocument, opts: &ParseOptions, ids: &mut dyn IdSource) -> Recognized;
pub struct Recognized { pub document: Document, pub card: DocumentCard, pub findings: Vec<Finding>,
                        pub origin: BTreeMap<CeId, SourceSpan> }   // СЕ → абзацы исходника (для IO-5)
pub fn outline(doc: &Document) -> String;                 // формат structure.txt (S1-04), для тестов и отладки

// rdk-storage
pub mod file { pub fn read_limited(path: &Path, max: u64) -> io::Result<Vec<u8>>;
               pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()>; }
```

Функции ядра работают с байтами и не пишут логов с текстом документа (NFR-5). Файлы читает и пишет только `rdk-storage::file`, а вызывает его оболочка.

### 3.3. TypeScript-контракт (генерируется из Rust, ADR-0003)

```ts
// ui/src/core/generated/ — ts-rs
export type CeId = string;                      // UUID v4, нижний регистр, с дефисами
export type CeKind =
  | "title" | "header" | "preamble"             // заголовок документа, шапка (место, дата, номер), преамбула
  | "section"                                   // раздел, глава, статья, подраздел (слово — в CeNumber.word)
  | "point" | "subpoint" | "paragraph"
  | "table" | "tableRow" | "tableColumn"        // строка и графа — СЕ (ТЗ 1.3, R14)
  | "footnote" | "appendix" | "signatures"      // приложение; реквизиты и подписи
  | "other";                                    // не распознано (PARSE-3), всегда с Finding
export type CeStatus = "active" | "repealed" | "excluded";   // действует / утратил силу / исключён (MODEL-3, 4)

export interface CeNumber {
  text: string;                                 // как есть: "2.3", "а", "5(1)", "IV"
  format: "decimal" | "decimalMulti" | "russianLower" | "russianUpper" | "latinLower"
        | "romanUpper" | "romanLower" | "insert" | "other";
  suffix: "." | ")" | "";
  insertStyle: "brackets" | "superscript" | null; // только для format "insert" (п. 53); text всегда "5(1)"
  separator: "tab" | "space" | "none";          // что после номера (w:suff)
  runProps: RunProps | null;                    // оформление номера, если отличается от абзаца
  word: "razdel" | "glava" | "statya" | "podrazdel" | "punkt" | null; // «Глава I», «Статья 1»…
  source: "auto" | "manual";                    // автонумерация Word или набран вручную
}

export interface DocRef { docId: string; label: string }     // изменяющий документ (заполняется с этапа 3)

export interface DocumentCard {                 // meta.json (MODEL-7)
  formatVersion: number;
  kind: DocKind; number: string | null; date: string | null; // ISO yyyy-mm-dd
  title: string; place: string | null;
  parties: PartyExtract[];                      // до этапа 5 — в карточке, не в справочнике (раздел 8 п. 2)
  status: "draft" | "signed" | "repealed"; inForceFrom: string | null;
  responsible: string | null; tags: string[]; validUntil: string | null;
  links: { amends: DocRef[]; amendedBy: DocRef[]; refersTo: DocRef[] };
}
export type DocKind = "dogovor" | "dopSoglashenie" | "polozhenie" | "reglament" | "instrukciya"
  | "pravila" | "poryadok" | "prikaz" | "rasporyazhenie" | "reshenie" | "protokol" | "ustav" | "other";

export interface PartyExtract {                 // PARSE-4; поля пустые, если не найдены
  role: string | null;                          // «Продавец», «Покупатель»
  kind: "person" | "organization" | "unknown";
  name: string | null; representative: string | null; basis: string | null;
  idDocument: string | null;                    // паспорт (серия, номер, кем и когда выдан)
  ogrn: string | null; inn: string | null; kpp: string | null; address: string | null;
  sources: CeId[];                              // СЕ, откуда извлечено (преамбула, реквизиты)
}

// ---- Экран «Проверьте структуру» (IO-5) ----
export interface OutlineNode {
  id: CeId; kind: CeKind; number: CeNumber | null; status: CeStatus;
  heading: string | null;                       // наименование раздела, главы, приложения
  preview: string;                              // первые ~120 символов текста СЕ
  paragraphs: number;                           // число собственных абзацев (MODEL-6)
  source: { first: number; last: number };      // индексы абзацев исходника
  children: OutlineNode[];
}
export interface SourceParagraphView { index: number; label: string | null; text: string; isTable: boolean }
export type FindingCode =
  | "headingOrPoint" | "numberGap" | "numberDuplicate" | "levelJump" | "mixedNumbering"
  | "unknownBlock" | "preambleBoundary" | "signaturesBoundary" | "partiesNotFound"
  | "repealedText" | "titleNotFound"
  | "hiddenText" | "numberFormatUnsupported" | "bookmarkDuplicate" | "idNotRestored";   // ADR-0008
export interface Finding { id: string; ceId: CeId | null; code: FindingCode; resolved: boolean }
export type ImportWarningCode =
  | "trackedChangesAccepted" | "trackedChangesRejected" | "commentsDropped" | "floatingObjectInlined"
  | "objectDropped" | "unknownContentDropped" | "fieldResultOnly" | "fontSubstituted" | "strictOoxml"
  | "endnotesAsFootnotes" | "unsafeLinkDropped" | "invalidCharsRemoved";   // ADR-0005, ADR-0008
export interface ImportWarning { code: ImportWarningCode; count: number; ceId: CeId | null }

export type StructureEdit =                     // model::edit; ED-9 на этапе 2 использует те же операции
  | { op: "setKind"; id: CeId; kind: CeKind }
  | { op: "indent"; id: CeId } | { op: "outdent"; id: CeId }
  | { op: "mergeIntoPrevious"; id: CeId }       // СЕ становится абзацем(ами) предыдущей СЕ
  | { op: "splitOut"; id: CeId }                // абзац становится отдельной СЕ
  | { op: "setNumber"; id: CeId; text: string }
  | { op: "setCard"; kind: DocKind; number: string | null; date: string | null; title: string }
  | { op: "resolveFinding"; findingId: string };

export interface ImportReview {
  sessionId: string;
  card: DocumentCard;
  outline: OutlineNode[];
  source: SourceParagraphView[];
  findings: Finding[];
  warnings: ImportWarning[];
  canUndo: boolean;
}
export type TrackedChangesChoice = "acceptAll" | "rejectAll";
export type ImportStart =
  | { status: "review"; review: ImportReview }
  | { status: "needsTrackedChangesChoice"; count: number; pendingId: string }
  | { status: "cancelled" };                    // пользователь закрыл диалог

export interface DocumentView { handle: string; fileName: string | null; card: DocumentCard;
                                outline: OutlineNode[]; dirty: boolean }

export type ErrorCode = "invalid_argument" | "not_found" | "io" | "font" | "layout" | "internal"
  | "unsupported_format" | "limits_exceeded" | "corrupted" | "newer_format" | "cancelled"; // + ADR-0003
```

Команды (обёртки в `ui/src/core/api.ts`; пути не передаются, диалоги открывает ядро — ADR-0009):

```ts
importDocx(): Promise<ImportStart>                                         // диалог «Открыть» (*.docx)
importDocxContinue(pendingId: string, choice: TrackedChangesChoice): Promise<ImportStart>
importEdit(sessionId: string, edit: StructureEdit): Promise<ImportReview>  // весь вид заново (≈ 1–2 тыс. узлов)
importUndo(sessionId: string): Promise<ImportReview>
importCommit(sessionId: string): Promise<DocumentView>                     // сеанс закрывается
importCancel(sessionId: string): Promise<void>
documentOpen(): Promise<DocumentView | null>                               // диалог «Открыть» (*.rdk)
documentSave(handle: string): Promise<DocumentView>                        // в тот же файл; без файла — как saveAs
documentSaveAs(handle: string): Promise<DocumentView | null>               // диалог «Сохранить» (*.rdk)
documentExportDocx(handle: string): Promise<{ fileName: string } | null>   // диалог «Сохранить» (*.docx)
documentClose(handle: string): Promise<void>
```

Длительные операции (ТЗ 10) выполняются в фоновом потоке (`async`-команды), интерфейс показывает индикатор. Отмена импорта — `importCancel` до получения ответа (флаг проверяется между фазами разбора). Прогресс в процентах — этап 7 (OCR); для DOCX в пределах NFR-2 достаточно индикатора.

### 3.4. Что значит «без потерь структуры» (критерий 2)
Сравниваются две модели после `docx → rdk → docx → rdk`:
- одинаковый `outline()` (S1-04): типы, номера (`text`, `format`, `suffix`, `word`), вложенность, статусы, число абзацев, наименования;
- одинаковый текст каждой СЕ (inline-фрагменты с марками из поддерживаемого набора), таблицы (размер сетки, объединения), сноски с привязкой, колонтитулы;
- одинаковые UUID всех СЕ (закладки, ADR-0008);
- одинаковая карточка (`meta.json`) и профиль стилей.

Точное совпадение байтов DOCX не требуется. Совпадение байтов `.rdk` после второго круга проверяется (детерминизм, ADR-0007).

## 4. Задачи

Одна задача — примерно один коммит. Исполнитель по умолчанию — `implementer`, затем `tester` → `reviewer` (ТЗ 13). В коммите указываются ID задачи и требований, например `S1-12: нумерация Word (IO-1, MODEL-3)`.

### Блок A. Решения

**S1-01. ADR-0006 (модель) и ADR-0007 (формат `.rdk`).** MODEL-1…8.
- Исполнитель: `architect`. Зависит от: —.
- Сделать: оформить по разделу 2; таблица инвариантов «родитель → допустимые потомки»; пример `document.json` для договора из трёх пунктов.
- Приёмка: ADR в статусе «Принято», индекс `docs/adr/README.md` обновлён, reviewer согласовал.

**S1-02. ADR-0005 (ZIP/XML), ADR-0008 (DOCX ↔ модель), ADR-0009 (диалоги).** SHELL-1, SHELL-4, IO-1, IO-7.
- Исполнитель: `architect`. Зависит от: —. ADR-0008 переходит в «Принято» после S1-03.
- Сделать:
  - перечень лимитов, перечень поддерживаемых элементов OOXML (поддерживается / упрощается / отбрасывается с предупреждением);
  - правила гибридной нумерации;
  - правка `deny.toml` под `rfd` и новые crates (только план, правку делает реализация).
- Приёмка: ADR 0005, 0009 «Принято»; 0008 «Предложено» до S1-03.

### Блок B. Ранние проверки рисков

**S1-03. Спайк: наш DOCX в Word — нумерация и закладки.** IO-7, MODEL-2. Риски R-1, R-2, R-5.
- Зависит от: S1-02 (выбор `zip`).
- Сделать: одноразовый пример `crates/io_docx/examples/spike_docx.rs` (в поставку не входит) собирает DOCX из готовых XML-шаблонов:
  - многоуровневый список `1.` / `1.1.` / `1.1.1.`;
  - пункт-вставка с постоянным `lvlText` `5(1).`;
  - 30 подпунктов `russianLower` (какие буквы Word пропускает);
  - закладки `_rdk_<uuid>` на каждом абзаце;
  - сноска и колонтитул.
- Ручная проверка заказчиком в Word (порядок — в `docs/research/docx-p1.md`):
  - файл открывается без сообщений;
  - номера совпадают с ожидаемыми (снимок экрана или сохранение в PDF);
  - правка текста пункта, вставка нового пункта, сохранение;
  - тест читает закладки из пересохранённого файла.
- То же в LibreOffice или Р7-Офис, если доступны (вопрос 2).
- Приёмка: отчёт `docs/research/docx-p1.md`: какие закладки пережили пересохранение, какой ряд букв у Word `russianLower`; по итогам ADR-0008 «Принято» или изменён.

**S1-04. Эталон 12.1: обезличенный `before.docx` и `structure.txt`.** ТЗ 12, 12.1; критерий 1.
- Исполнитель: `tester`. Зависит от: ответа на вопрос 1 (раздел 6).
- Сделать:
  - `tests/golden/dkp-zdanie-ds1/before.docx`, обезличенный по `tests/golden/README.md` раздел 4. Исходник лежит в `docs/client-samples/` и в git не попадает; таблица замен ПДн тоже не коммитится. Проверить `docProps/` и `word/` на ПДн;
  - `structure.txt` — ожидаемое дерево, формат (вывод `parser::outline`):
    - одна СЕ — одна строка, отступ — 2 пробела на уровень;
    - строка вида `section 1 «Предмет Договора»`, `point 2.1 ¶1`, `subpoint 4.1.4 ¶1`, `paragraph`, `table 3×4`, `signatures`;
    - статус — `[утратил силу]`;
    - UTF-8, LF;
  - `settings.json` с `"expect": ["structure"]`, `rule: ["PARSE-1", "PARSE-2", "MODEL-1"]`, `norm: ["222:15", "222:18", "222:19", "222:21"]`;
  - `expected.txt` с правками 12.1 добавить сразу (из ТЗ 12.1), но сверять его будет этап 4;
  - обновить `tests/golden/README.md`:
    - вид результата `structure` и файл `structure.txt`;
    - `after.rdk`/`edits.json` обязательны, только если `expect` содержит `edits` или `document`;
    - в `rule` допустимы `MODEL-*`, `PARSE-*`, `IO-*`.
- Приёмка: `structure.txt` вручную сверен с PDF договора (8 разделов, пункты 1.1…7.5.1). Поиск ФИО, паспорта и адресов из оригинала по распакованному `before.docx` ничего не находит.

### Блок C. Модель (`crates/model`)

**S1-05. Типы модели и инварианты.** MODEL-1, MODEL-2, MODEL-3, MODEL-7; ТЗ 9.
- Зависит от: S1-01.
- Сделать:
  - `Document`, `Ce`, `CeKind`, `CeNumber`, `CeStatus`, inline-содержимое, `ParagraphProps`/`RunProps`, таблицы (сетка, объединения, строки и графы как СЕ), сноски, колонтитулы, `SectionSetup` (размер, ориентация, поля);
  - `DocumentCard`, `PartyExtract`, `StyleProfile`: `gost_default()` по ТЗ 9 (A4, поля 30/10/20/20, Times New Roman 14, интервал 1,0, отступ 1,25 см, по ширине) и стили «Обычный», «Заголовок раздела», «Пункт», «Подпункт», «Абзац»;
  - `validate()` по таблице инвариантов ADR-0006, `IdSource` (`RandomIds`, `SeqIds`);
  - `resolve()` итоговых свойств абзаца и фрагмента (стиль → прямое форматирование);
  - derive `ts-rs` под feature `ts`.
- Приёмка:
  - unit-тесты инвариантов (по одному нарушению на правило);
  - `proptest`: случайное корректное дерево проходит `validate()`, а после случайной порчи — нет;
  - `cargo test` зелёный, `export_bindings` обновлён.

**S1-06. Номера и подсчёт абзацев.** MODEL-3…6, ED-3 (данные), NUM-2 (основа).
- Зависит от: S1-05.
- Сделать: `model::numbering`:
  - форматирование и разбор номеров: десятичные многоуровневые, римские, буквы русского алфавита, латинские, вставки `5(1)` / `5¹` (каноническая запись `5(1)`, `insertStyle`);
  - ряд букв — как у Word по итогам S1-03: 29 букв без ё, й, ъ, ь (ADR-0008 п. 2.4). `parse_label` понимает и удвоенные «аа», «бб» (так нумерует Word после «я»). `next_*` при 30-м подпункте сообщает о переполнении: по п. 19 Приказа № 222 подпункты такого пункта нумеруются цифрами (переход делает вызывающий);
  - `next_insert()`;
  - подсчёт абзацев СЕ: с первого абзаца самой СЕ (MODEL-6); преамбула не считается (MODEL-5); утратившие силу учитываются (MODEL-4).
- Приёмка:
  - `proptest`: `parse(format(n)) == n` для всех рядов, римские 1…3999;
  - тесты подсчёта на примерах п. 21 и п. 37 Приказа № 222.

**S1-07. Безопасный ZIP-контейнер.** SHELL-4, MODEL-8; ADR-0005.
- Зависит от: S1-02.
- Сделать:
  - `model::container`: чтение с лимитами (фактический подсчёт распакованных байтов, коэффициент сжатия, число записей, дубликаты имён, шифрованные записи, методы сжатия, имена без учёта регистра);
  - детерминированная запись;
  - тесты на сгенерированных «бомбах»: высокое сжатие, перекрывающиеся записи, 100 000 записей, ложные размеры в заголовках.
- Приёмка:
  - каждая атака даёт `limits_exceeded` или `corrupted` за ≤ 1 с и ≤ 100 МБ памяти;
  - две записи одного содержимого побайтно равны;
  - `cargo deny` зелёный с новыми crates.

**S1-08. Формат `.rdk`: запись, чтение, миграции.** MODEL-8; ADR-0007.
- Зависит от: S1-05, S1-07.
- Сделать:
  - `rdk::write`/`rdk::read`, `mimetype`, канонический JSON, `assets/<sha256>`;
  - `formatVersion`, механизм миграций с тестовой миграцией «v0 → v1» на фикстуре;
  - ошибка `newer_format`, `validate()` после чтения;
  - (перенос из ревью S1-05, п. 5) `StyleProfile::validate()` и `DocumentCard::validate()`: NFC и допустимые символы в строках, формат `color` (`RRGGBB`), даты `yyyy-mm-dd`, `based_on` — на существующий стиль, `Ce.style` и `Inline::Text.style` — на стиль нужного вида (абзаца / символа);
  - (перенос из ревью S1-05, п. 10) проверка `DocRef.doc_id`; `Field.instruction` — только у `FieldKind::Other`; ориентация страницы согласована с `width`/`height`.
- Приёмка:
  - `proptest`: `read(write(x)) == x`, `write(read(write(x))) == write(x)` побайтно;
  - испорченный JSON, лишнее поле, неверный хэш вложения дают понятные ошибки без паники;
  - снимок `insta` `document.json` маленького договора.

**S1-06a. Ряд букв подпунктов — настройка документа.** MODEL-3, ED-3 (данные), NUM-2 (основа); п. 19 Приказа № 222; решение заказчика 13.12.2026 (`docs/STATUS.md`, вопросы по нумерации, п. 1). Уточняет S1-06 (пункт о ряде букв) и ADR-0008 п. 2.4; ADR-0006, ADR-0007 и ADR-0008 — разделы «Уточнения S1-06a».
- Зависит от: S1-06, S1-08.
- Решения:
  - **Где хранится — `Document`** (`document.json`), не `StyleProfile` и не `DocumentCard`: настройка задаёт значение номеров документа (что идёт за «щ», что за «я»), а `Document::validate()` и `parse_number` не должны зависеть от других файлов. `StyleProfile` — оформление, `DocumentCard` — реестровые данные. В интерфейсе настройка может показываться рядом с профилем («Параметры документа»). Умолчание для новых документов — настройка приложения (этап 2), в `.rdk` не входит.
  - **Две независимые оси** (выбор юриста): алфавит и что после последней буквы. Действует на `russianLower` и `russianUpper`, включая основу вставки («в(1)»); латиница не меняется (после «z» — `Overflow`, как сейчас).
  - **Ряд Word — 29 букв: «ы» в него входит** (пропущены только ё, й, ъ, ь; проверено S1-03). Вариант «без ы» — 28 букв: …щ, э, ю, я.
  - **По умолчанию — как Word:** алфавит Word, после «я» — «аа», «бб»… до `MAX_LETTER_REPEAT` (дальше `OutOfRange`). Это меняет поведение S1-06 по умолчанию: `next_*` после «я» даёт «аа», `Overflow` — только при выборе «цифры» (п. 19: «используется цифровая нумерация»; переход делает вызывающий).
  - **`validate()` не зависит от настройки.** Барьер целостности (`NumberTextInvalid`) проверяет номер по объединению всех рядов — это ряд Word с удвоениями (каждый алфавит — подмножество ряда Word; правило для будущих вариантов). Несоответствие выбранному ряду («ы)» при «без ы», «аа)» при «цифры») — не порча файла, а мягкая проверка `rule_mismatches()` для интерфейса и VAL (этап 4). Иначе смена настройки или неаккуратный входящий DOCX делали бы документ несохраняемым.
  - **Значение номера зависит от настройки:** «э» — 27 в ряду Word и 26 без «ы». Буква вне ряда при разборе по настройке — `NumberError::NotInSeries` (новый вариант).
  - **Импорт.** Автонумерация Word (S1-12) отрисовывается рядом Word, настройка — по умолчанию. Ручные номера (S1-15) разбираются по объединению рядов, затем настройка выводится из документа `infer_letter_rules`: есть «ы» — Word; в каком-либо списке за «щ» сразу идёт «э» и «ы» нигде нет — «без ы»; `infer_letter_rules` всегда даёт `Doubled` (признак «аа» избыточен: умолчание уже «удвоенные»); признаки противоречат друг другу — умолчание и находка PARSE-3 `letterSeriesMixed`. «Цифры» из документа не выводятся (неотличимы), остаётся умолчание.
  - **Экспорт (S1-21)** без новых механизмов: ряд «без ы» расходится с `russianLower` Word после «щ», это «пропуск ряда» ADR-0008 п. 2.4 — сегмент `w:num` со `startOverride` (значение по ряду Word: «э» → 27, «аа» без «ы» → 30). Добавить фикстуру в S1-21.
  - **Формат `.rdk` — без миграции и без смены `formatVersion`:** поле с умолчанием, при умолчании не пишется; v1 наружу не выпускался, файлы без поля читаются как ряд Word. Снимок `insta` маленького договора не меняется. После выпуска v1 любое новое поле или вариант enum — `formatVersion + 1` и миграция (ADR-0007, «Уточнения S1-06a»).
- Интерфейсы (`crates/model`; ts-rs под feature `ts`):
  ```rust
  /// Document: новое последнее поле.
  #[serde(default, skip_serializing_if = "NumberingRules::is_default")]
  pub numbering: NumberingRules,

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase", deny_unknown_fields)]
  pub struct NumberingRules {
      #[serde(default, skip_serializing_if = …)] pub russian_alphabet: RussianAlphabet,
      #[serde(default, skip_serializing_if = …)] pub letters_overflow: LettersOverflow,
  }
  #[serde(rename_all = "camelCase")]
  pub enum RussianAlphabet { #[default] Word /* 29: без ё, й, ъ, ь */, WithoutYeru /* 28: и без ы */ }
  #[serde(rename_all = "camelCase")]
  pub enum LettersOverflow { #[default] Doubled /* «аа», как Word */, Digits /* п. 19 */ }
  impl NumberingRules {
      /// Объединение рядов для validate() и распознавания (= умолчание).
      pub const SUPERSET: Self;
      pub fn russian_len(self) -> u32; // 29 | 28
  }
  ```
  `model::numbering` — параметр `rules: NumberingRules` у всех функций, где участвуют русские буквы (вариантов без параметра не оставлять, чтобы ряд Word не подставлялся молча): `format_russian`, `parse_russian`, `format_label`, `parse_label`, `parse_number`, `next_label`, `next_text`, `next_insert`, `format_insert_of`, `parse_insert_with`, `parse_insert_any`. Новое:
  ```rust
  pub const RUSSIAN_LETTERS_WITHOUT_YERU: [char; 28];
  NumberError::NotInSeries
  /// СЕ, чьи номера не соответствуют doc.numbering (мягкая проверка).
  pub fn rule_mismatches(doc: &Document) -> Vec<CeId>;
  /// Для S1-15: siblings — номера соседних СЕ одного списка, по порядку.
  pub fn infer_letter_rules<'a>(lists: impl IntoIterator<Item = &'a [&'a str]>) -> LetterRulesGuess;
  pub struct LetterRulesGuess { pub rules: NumberingRules, pub conflict: bool }
  ```
  TS (генерируется): `Document` в контракт пока не экспортируется (поле `numbering` появится в его типе вместе с ним); экспортированы `NumberingRules` (оба поля необязательные), `RussianAlphabet = "word" | "withoutYeru"`, `LettersOverflow = "doubled" | "digits"`.
- Приёмка:
  - `proptest` для каждой из 4 комбинаций настроек: `parse(format(n)) == n` для `russianLower`/`russianUpper`, `n ∈ 1..=len·MAX_LETTER_REPEAT` (при «цифрах» — `1..=len`), и для вставок с буквенной основой;
  - «ы»: при Word `next("щ") = "ы"`, `parse("ы") = 26`; без «ы» — `next("щ") = "э"`, `parse("э") = 26`, `parse("ы") = NotInSeries`, `format(28) = "я"`;
  - после «я»: «аа» — `next("я") = "аа"`, `next("яя") = "ааа"` (без «ы» — тоже), предел повторов — `OutOfRange`; «цифры» — `next("я") = Overflow`, `parse("аа") = NotInSeries`;
  - `validate()` принимает «ы)» и «аа)» при любой настройке; `rule_mismatches` находит их при несовпадающей;
  - `infer_letter_rules`: «щ, э» → без «ы»; «щ, ы» → Word; оба признака → `conflict`; «я, аа» → `Doubled`;
  - `.rdk`: `read(write(x)) == x` для всех 4 комбинаций; `document.json` без поля читается как умолчание; при умолчании поле не пишется (снимок `insta` без изменений); неизвестное значение enum — `corrupted`;
  - `export_bindings` обновлён (снимок TS-типов); `cargo test --workspace` зелёный.
- Эталоны `tests/golden` не нужны (формулировки — этап 4); фикстура «щ) э)» с ручной нумерацией — в S1-15, экспорт «без ы» — в S1-21.

**S1-09. Структурные правки модели.** IO-5 (основа ED-9).
- Зависит от: S1-05.
- Сделать: `model::edit::apply` для `StructureEdit` (раздел 3.3), каждая операция возвращает данные для отмены. Правила:
  - `indent`/`outdent` меняют родителя по соседям;
  - `mergeIntoPrevious` переносит абзацы в предыдущую СЕ;
  - `splitOut` делает из абзаца СЕ вида «как у соседей» или `other` с находкой;
  - UUID сохраняются, новые выдаёт `IdSource`.
  - `outdent` — как в Word: следующие за СЕ соседи становятся её потомками; `mergeIntoPrevious` отказывает при ссылках `ceRef` на СЕ; `starts_at` первого раздела переносится на новый первый лист;
- Приёмка: `proptest`: после любой последовательности операций `validate()` проходит, текст документа (в порядке обхода) не меняется, `apply` + `undo` возвращают исходное дерево.

### Блок D. Импорт DOCX (`crates/io_docx`)

**S1-10. Пакет OPC и безопасное чтение XML.** IO-1, SHELL-4; ADR-0005.
- Зависит от: S1-07.
- Сделать:
  - `[Content_Types].xml`, `_rels/.rels` → основная часть по отношению `officeDocument` (а не по имени файла), отношения частей;
  - части без учёта регистра;
  - Strict OOXML (сопоставление пространств имён);
  - запрет DOCTYPE, лимиты глубины и атрибутов;
  - `.docm` и зашифрованные документы (OLE-контейнер вместо ZIP) — `unsupported_format` с понятным сообщением.
  - OLE-файл `.doc` оболочка направляет в конвертер (IO-2) до этого сообщения; сообщение остаётся для зашифрованных документов и случая, когда конвертера нет.
- Приёмка: фикстуры (минимальный DOCX Word, Strict, DOCTYPE с сущностями, глубина 10 000, `.docm`, OLE-файл) дают ожидаемый результат; паник нет.

**S1-11. Стили и форматирование.** IO-1, ED-2 (данные), MODEL-3.
- Зависит от: S1-10, S1-05.
- Сделать:
  - `styles.xml`: `docDefaults`, `basedOn` (с защитой от циклов), стили абзаца и символа, `latentStyles` пропускаются;
  - прямое форматирование `pPr`/`rPr` → `ParagraphProps`/`RunProps` (выравнивание, отступы, интервалы и `lineRule`, `keepNext`, шрифт, кегль, начертания, индексы, цвет, выделение);
  - перенос в `StyleProfile` документа; имена шрифтов — как в документе (ADR-0002 п. 4);
  - стили профиля распознаются по `w:name`, а не по `w:styleId` (Word переименовывает id: `Punkt` → `a4`, S1-03);
  - `w:compat` (`doNotExpandShiftReturn`, `compatibilityMode`) → `LayoutCompat`; `w:vanish` → марка `hidden` с находкой (ADR-0008).
- Приёмка: снимки `insta` итоговых свойств на фикстурах; цикл `basedOn` не зависает.
- Уточнения (ревью): ADR-0008, «Уточнения S1-11». Отложено: правила переключателей §17.7.3 — решить в `model::resolve_run` до S1-21; `caps`/`smallCaps` в модели — отдельная задача; недостающие стили профиля (`Пункт` и др.) документ получает при распознавании структуры — S1-25 (экран IO-5), до этого стили берутся как в файле.

**S1-12. Нумерация Word (`numbering.xml`).** IO-1, MODEL-3; ADR-0008. Риск R-1.
- Зависит от: S1-10, S1-11, S1-06; желательно S1-03 и S1-04 (реальный образец).
- Сделать: отрисовщик номеров по ADR-0008 (`abstractNum`/`num`, `lvlOverride`/`startOverride`, `numStyleLink`/`styleLink`, нумерация через стиль, `lvlRestart`, `isLgl`, `start`, `lvlText`, форматы). Результат — `AutoNumber { label, num_id, ilvl }` у каждого абзаца.
- Приёмка:
  - номера эталона 12.1 совпадают с тем, что показывает Word (сверка с PDF договора);
  - фикстуры на каждую особенность;
  - отрисовщик экспортирован для S1-21.

**S1-13. Содержимое: абзацы, фрагменты, таблицы, разделы.** IO-1, MODEL-1.
- Зависит от: S1-11, S1-12.
- Сделать: `document.xml` → `SourceDocument`:
  - тема (`theme1.xml`) ищется только по связи `/relationships/theme` от основной части; ошибка `read_theme_fonts` = «темы нет» (`ThemeFonts::default()` и предупреждение), не провал импорта;
  - фрагменты, `w:br` (в том числе разрыв страницы), `w:tab`, мягкий перенос, неразрывный дефис;
  - поля `fldSimple` и составные: текст результата и вид PAGE / NUMPAGES / прочее;
  - гиперссылки, `sdt` (раскрываются), закладки `_rdk_*` → `id_hint`, стили профиля → `kind_hint`;
  - таблицы (`gridSpan`, `vMerge`, вложенные таблицы до глубины 4);
  - `sectPr` (размер, ориентация, поля, `w:header`/`w:footer` — расстояния до колонтитулов, разрывы разделов);
  - нормализация NFC;
  - (перенос из ревью S1-05, п. 14) импорт сам ограничивает глубину вложенности (ADR-0005), так как `validate()` и `Document::walk()` рекурсивны без ограничения глубины.
  - (из повторного ревью S1-05) импорт приводит значения к допустимым для `validate()`, а не падает на нём: интервал-множитель > 10 строк (`MAX_LINE_AUTO`) ограничивается, `atLeast = 0` → одинарный, ссылка с недопустимой схемой (`tel:`, `file:`, UNC) отбрасывается с сохранением текста — каждое с `ImportWarning`.
- Приёмка:
  - `proptest` на сгенерированных `document.xml`: текст всех абзацев сохраняется без потерь;
  - снимки `insta` `SourceDocument` фикстур.

**S1-14. Сноски, колонтитулы, изображения, исправления, примечания.** IO-1, IO-7 (данные для экспорта), PARSE-3.
- Зависит от: S1-13.
- Сделать:
  - `footnotes.xml` (разделители пропускаются), колонтитулы по разделам (default/first/even);
  - изображения → `assets/` (PNG, JPEG, GIF, BMP, EMF, WMF хранятся как есть, с лимитом размера); плавающие становятся встроенными с предупреждением;
  - непринятые исправления — режим `TrackedChanges::Fail | AcceptAll | RejectAll`. В режиме `Fail` возвращается число исправлений, и оболочка спрашивает пользователя;
  - (перенос из S1-13) содержимое `ins`/`del` разобрано в S1-13; здесь — исправления метки абзаца (слияние/удаление абзацев), строк и ячеек таблиц, откат по `rPrChange`/`pPrChange`, `mc:MustUnderstand` (ADR-0008, «Уточнения S1-13»);
  - примечания и OLE отбрасываются с предупреждением.
- Приёмка: фикстуры на каждый случай; ни одна потеря не проходит без `ImportWarning`.

### Блок E. Распознавание структуры (`crates/parser`)

**S1-15. Номера, набранные вручную, и признаки абзаца.** PARSE-1, PARSE-2.
- Зависит от: S1-06, S1-13.
- Сделать:
  - разбор номеров в начале текста: `1.`, `1.1.`, `1.1.1.`, `а)`, `1)`, `I.`, `Глава I`, `Раздел 1`, `Статья 1`, `5(1).`, `5¹`, с неразрывными пробелами и табуляцией после номера;
  - согласование с автономером (оба сразу — находка `mixedNumbering`);
  - признаки абзаца: стиль, уровень структуры (`outlineLvl`), выравнивание, весь абзац жирный или прописными, точка в конце, длина, отступы;
  - (перенос из ревью S1-06, п. 3) римские номера, набранные кириллицей («ХІ»: «Х», «І», «С», «М» вместо латинских), — нормализация к латинице с находкой «исправлено»; `model::numbering::parse_roman` остаётся строгим.
  
  Без регулярных выражений с возвратами; если понадобится `regex` — только он (линейное время).
- Приёмка: таблица-тест на 100+ строк с номерами; номер вырезается из текста и не теряется.

**S1-16. Построение дерева СЕ.** PARSE-1, PARSE-2, MODEL-1…4.
- Зависит от: S1-15, S1-09.
- Сделать:
  - зоны документа: заголовок, шапка (место, дата, номер), преамбула, основная часть, приложения, блок реквизитов и подписей;
  - уровни по глубине номера и виду документа. Договор: `1.` с заголовком → раздел, `1.1` → пункт, `1.1.1` → подпункт. Положение: римские → глава, `1.` → пункт (сквозная нумерация, п. 22), `1)` / `а)` → подпункт;
  - заголовок раздела и пункт различаются по PARSE-2;
  - абзацы без номера относятся к текущей СЕ, таблицы — к СЕ, в которой стоят;
  - сноски привязываются;
  - «Утратил силу.» → статус `repealed` с сохранением текста;
  - `id_hint` и `kind_hint` (свой экспорт) имеют приоритет;
  - восстановление UUID по ADR-0008 п. 3: якоря-закладки → промежутки между якорями по карте `customXml` (вид и номер, иначе порядок) → новый UUID, при неоднозначности находка `idNotRestored`. Тест: фикстура «текст пункта заменён целиком, закладка удалена» (как в S1-03) — UUID восстановлен.
  - (перенос из S1-15) вход от `parser::analyze`: кандидаты `weak_candidate` (`low_confidence`: «I. Общие положения» и «I. Ivanov», «Раздел 1 Договора изложить…») из текста не вырезаны — решать по признакам абзаца (жирный, прописные, длина, стиль, `outlineLvl`) и по ряду соседей: кандидат принимается, если продолжает ряд (I перед II, V после IV, X после IX); признак `starts_lowercase` после номера («12.1. настоящего договора», «2.1. руб.») — подозрение на ложный номер; `all_caps` не видит `w:caps` (в модели нет, известное ограничение); `outline_level` 9 — явно «основной текст».
- Приёмка:
  - `proptest` «сохранение текста»: текст всех СЕ в порядке обхода плюс номера равен тексту исходника;
  - снимки `outline()` на синтетическом корпусе: договор, положение с главами I–V, приказ, документ без нумерации.
  - фикстура «положение с главами I–X»: главы I, V, X (одиночные римские) принимаются по ряду соседей, «Х. Харитонов» — нет;

**S1-17. Неоднозначности.** PARSE-3, IO-5.
- Зависит от: S1-16.
- Сделать: находки `Finding` по кодам раздела 3.3 (пропуски и повторы номеров, скачок уровня, «заголовок или пункт», граница преамбулы и реквизитов, нераспознанные блоки → `other`). Правило: где признаки противоречат друг другу, ставится находка, а не молчаливый выбор.
- Приёмка:
  - на каждый код — фикстура, где он возникает, и фикстура, где не возникает;
  - на эталоне 12.1 нет ложных находок (или каждая обоснована в `NOTES.md`).

**S1-18. Карточка и стороны.** PARSE-1 (шапка), PARSE-4, MODEL-7.
- Зависит от: S1-16.
- Сделать:
  - вид документа по заголовку («ДОГОВОР купли-продажи…» → `dogovor`, «ПОЛОЖЕНИЕ о…» → `polozhenie`…), номер, дата, место → `DocumentCard`;
  - стороны из преамбулы («именуемый в дальнейшем «…»», «в лице …», «действующего на основании …», паспорт, ОГРН, ИНН/КПП, адрес) и из блока реквизитов → `PartyExtract` со ссылками на СЕ;
  - если сторон нет — находка `partiesNotFound`.
- Приёмка: на эталоне 12.1 (обезличенном) обе стороны извлечены со всеми полями. Тесты на 10+ вариантах преамбулы (физ. лицо, юр. лицо, ИП, с представителем). ПДн в тестах — только вымышленные.

**S1-19. Эталон 12.1 и корпус распознавания.** Критерий 1; ТЗ 12.
- Исполнитель: `tester`. Зависит от: S1-04, S1-16…S1-18.
- Сделать:
  - тест-обходчик `crates/parser/tests/golden_structure.rs`: проходит `tests/golden/*/` с `expect` ⊇ `structure`, проверяет состав файлов и `settings.json` (README), сверяет `outline()` с `structure.txt` побайтно и печатает построчный diff;
  - дополнительные эталоны: синтетическое положение с главами I–V (основа для ТЗ 12.2 «положение → приказ»), договор с ручной нумерацией, документ с таблицей реквизитов.
- Приёмка: `cargo test` зелёный на Windows и в CI на ubuntu; отчёт о покрытии PARSE-1…4.
- Открытый вопрос R-1 (из S1-12, ADR-0008 «Уточнения S1-12»): собрать синтетический DOCX с общим счётчиком нескольких `w:num` одного `abstractNum`, отдельным счётчиком при `startOverride`, «не начатым уровнем → start» и `isLgl` на текущем уровне; пересохранить в Word и сверить номера с PDF. Приёмка S1-12 «номера эталона 12.1» невыполнима (в эталоне нет `w:numPr`) и заменена сверкой со спайком S1-03.

### Блок F. Экспорт DOCX

**S1-20. Запись DOCX: пакет, стили, содержимое.** IO-7; ADR-0008.
- Зависит от: S1-05, S1-07, S1-11 (общие сопоставления свойств).
- Сделать:
  - `write_docx`: `[Content_Types]`, отношения, `styles.xml` из `StyleProfile` (именованные стили видов СЕ), `document.xml` (абзацы, фрагменты, таблицы, разрывы, поля), `footnotes.xml`, колонтитулы, `sectPr`, изображения;
  - `docProps/app.xml` без автора и без времени;
  - детерминированная запись.
- Приёмка:
  - экспорт синтетического договора побайтно одинаков при повторе;
  - файл проходит собственное чтение (S1-10…S1-14) без предупреждений.

**S1-21. Экспорт нумерации и закладок.** IO-7, MODEL-2, ED-3 (вывод), NUM-2 (вывод); ADR-0008.
- Зависит от: S1-20, S1-12, S1-03.
- Сделать:
  - гибридная нумерация по ADR-0008 со сверкой через отрисовщик S1-12;
  - отдельные `w:num` / `abstractNum` для несовпадений, вставки `5(1)` и `5¹`, ≤ 9 уровней на список, отдельные списки для приложений и строк таблиц;
  - фикстура сквозной нумерации пунктов положения (п. 22) с `<w:lvlRestart w:val="0"/>`;
  - ручные номера (образец 12.1) → нативные с сохранением `w:suff`, оформления номера и отступов;
  - карта структуры в `customXml`, `w:compat` в `settings.xml`, фильтр символов вне XML 1.0 (`proptest`);
  - закладки `_rdk_<uuid>` на каждой СЕ.
- Приёмка: `proptest`: для случайного дерева с вставками, утратившими силу СЕ и пропусками номера после экспорта и отрисовки совпадают с моделью.

**S1-22. Round-trip и проверка в Word.** Критерий 2; IO-7.
- Исполнитель: `tester`. Зависит от: S1-08, S1-19, S1-21.
- Сделать:
  - тест `crates/io_docx/tests/roundtrip.rs`: `docx → recognize → rdk → docx → recognize → rdk` на эталоне 12.1 и корпусе S1-19, сравнение по разделу 3.4; второй `.rdk` побайтно равен первому;
  - `proptest` на сгенерированных моделях;
  - ручной чек-лист заказчику в `docs/research/docx-p1.md`: открыть экспорт эталона в Word, нет сообщений о повреждении, номера и сноски на месте; поправить пункт в Word, заменить текст другого пункта целиком, вставить новый пункт, сохранить, импортировать заново — UUID неизменённых и заменённого пункта сохранились, у нового пункта новый UUID; часть `customXml` с картой структуры осталась в файле.
- Приёмка: тест зелёный на Windows и в CI на ubuntu; чек-лист пройден или дефекты оформлены задачами.

### Блок G. Оболочка и интерфейс

**S1-23. Команды документа, диалоги, файлы.** SHELL-1, IO-1, IO-7, MODEL-8, NFR-3, NFR-5; ADR-0009, ADR-0003.
- Зависит от: S1-08, S1-20, S1-02.
- Сделать:
  - `rdk-storage::file` (`read_limited`, `write_atomic`);
  - `rfd` в `src-tauri`, диалоги в главном потоке;
  - реестр документов (дескрипторы, не больше 8);
  - команды `documentOpen`, `documentSave`, `documentSaveAs`, `documentExportDocx`, `documentClose`;
  - новые `ErrorCode`, правка ADR-0003 п. 3–4;
  - capabilities, `security_config.rs`, `dragDropEnabled: false`, `deny.toml` под `rfd`;
  - логи — только коды ошибок и размеры, без имён файлов с ПДн и текста (NFR-5);
  - правило в `tools/check-arch`: `std::fs` в `src-tauri` не используется (файлы — только через `rdk-storage::file`, ADR-0009 п. 6);
  - `write_atomic`: файл занят Word, «только чтение», временные `.~rdk-*.tmp`, ошибка `fsync` каталога на CIFS — по ADR-0009 п. 6, на каждый случай тест.
- Приёмка:
  - тесты команд без диалога (подмена выбора файла в тестах);
  - атомарная запись не оставляет частичного файла при ошибке;
  - `check.ps1` зелёный.

**S1-24. Сеанс импорта (IO-5) в ядре.** IO-1, IO-5, PARSE-3.
- Зависит от: S1-23, S1-17, S1-18, S1-14.
- Сделать:
  - команды `importDocx`, `importDocxContinue`, `importEdit`, `importUndo`, `importCommit`, `importCancel`;
  - сеанс хранит исходник, модель, находки, `origin`, стек отмены;
  - построение `OutlineNode` и `SourceParagraphView`;
  - после `indent` у подпункта остаётся номер вида «2.» (`apply` номера не пересчитывает, S1-09): ставить находку «номер не соответствует уровню» и/или перенумеровывать (ED-3);
  - стек отмены ограничить по глубине (каждая запись `EditUndo` хранит копии потомков контейнера); `undo` отказывает (`Stale`), если контейнер изменён другой правкой; текстовые правки ED-9 этот механизм не покрывает;
  - для `splitOut` вида `other` (`EditUndo.unrecognized`) создавать находку PARSE-3;
  - разбор в фоновом потоке с флагом отмены между фазами.
- Приёмка: тест полного сценария на эталоне 12.1 без UI (с подменой диалога); правки и отмена через команды дают ожидаемый `outline()`.

**S1-25. Интерфейс: «Файл», «Проверьте структуру», просмотр.** IO-5, ТЗ 10.
- Зависит от: S1-24.
- Сделать:
  - вкладка ленты «Файл»: Импорт DOCX…, Открыть…, Сохранить, Сохранить как…, Экспорт в DOCX…;
  - диалог выбора режима для непринятых исправлений;
  - экран IO-5 (`ui/src/features/import/`):
    - слева дерево СЕ (тип, номер, наименование, значок находки);
    - справа исходник с подсветкой абзацев выбранной СЕ (синхронная прокрутка);
    - панель находок с переходом к месту;
    - действия `StructureEdit` (контекстное меню и клавиши: Tab/Shift+Tab — уровень);
    - отмена, карточка (вид, номер, дата, название, стороны — только просмотр);
    - «Сохранить структуру» с предупреждением о непроверенных находках;
  - просмотр документа только для чтения (дерево и текст);
  - индикатор длительной операции и «Отменить»;
  - светлая и тёмная темы.
- Приёмка: Vitest на компоненты и сценарии (подмена `api.ts`); `pnpm lint`/`typecheck`/`test` зелёные; ручная проверка экрана заказчиком на эталоне 12.1 (короткий чек-лист в `docs/research/docx-p1.md`).

**S1-26. E2E: импорт эталона.** IO-1, IO-5.
- Исполнитель: `tester`. Зависит от: S1-25. Не блокирует приёмку.
- Сделать: под feature `e2e` (не попадает в релиз, проверка в `security_config.rs`) диалог выбора файла подменяется путём из переменной окружения. Сценарий: импорт `before.docx` эталона 12.1 → экран IO-5 → в дереве 8 разделов → сохранить `.rdk`.
- Приёмка: `scripts/e2e.ps1` зелёный на Windows; Linux — по общему списку отложенного.

### Блок H. Перенесено из этапа 0

**S1-27. Замена `rustybuzz`/`ttf-parser` на `harfrust` + `skrifa`.** RISK-1, ТЗ 4.2 («Цепочка поставок»); ADR-0001 п. 2.
- Зависит от: —. **Вне критического пути:** выполняется, пока ждём ответа заказчика (S1-04), но до конца этапа 1, чтобы этап 2 начался без заброшенных crates.
- Сделать:
  - сначала `cargo tree -i ttf-parser` (не тянет ли его `subsetter`);
  - `crates/layout` (shaping, метрики), `crates/io_pdf` (`sfnt`, `fonts`), `tools/font-metrics`;
  - снять исключения `RUSTSEC-2026-0206`/`-0192` из `deny.toml`, перевести ADR-0010 в «Принято».
- Приёмка:
  - снимки `insta` раскладки не изменились (или каждое изменение объяснено и согласовано reviewer);
  - K4 ≤ 500 мс; K7 зелёный; `cargo test -p rdk-tool-font-metrics` зелёный;
  - `cargo audit` без исключений по этим ID.

**S1-28. PDF: сжатие потоков и замечания ревью S0-24 п. 8 и 10.** IO-8.
- Зависит от: S1-07 (общий `miniz_oxide`), желательно после S1-27.
- Сделать:
  - FlateDecode для потоков содержимого, шрифтов и ToUnicode с фиксированным уровнем (детерминизм);
  - тестовый разборщик K7 (`crates/io_pdf/tests/common/pdf.rs`) распаковывает Flate;
  - замечания 8 и 10 ревью S0-24 — текст в `docs/` не найден, перед началом взять из отчёта ревью (раздел 8 п. 6).
- Приёмка: K7 зелёный; размер PDF корпуса на 100 страниц уменьшился (цифры — в `docs/research/layout-p1.md`, раздел 6); два экспорта побайтно равны.

### Блок I. Безопасность и производительность

**S1-29. Фаззинг разбора.** SHELL-4; ADR-0005, правка ADR-0004.
- Исполнитель: `implementer`, затем `reviewer` (аудит безопасности разбора входных файлов целиком).
- Зависит от: S1-08, S1-14.
- Сделать:
  - `fuzz/` (не член workspace): цели `read_docx`, `rdk::read`, `container`, `mc:AlternateContent`, отрисовщик нумерации; начальный корпус — фикстуры, **только синтетические или обезличенные** (не из `docs/client-samples/`);
  - задание `fuzz` в `.github/workflows/check.yml` (ubuntu, закреплённый nightly): 60 с на цель при push в `develop` с изменениями разборщиков; 5 минут на цель — вручную (`workflow_dispatch`) и по расписанию (только `main`), ADR-0005 п. 8;
  - stable-тест в `cargo test`, прогоняющий корпус и `fuzz/regressions/`;
  - `CLAUDE.md` — команда запуска.
- Приёмка: 30 минут на цель без падений (отчёт); найденные падения исправлены и добавлены в регрессии; отчёт reviewer без критичных замечаний.

**S1-30. Производительность импорта, открытия и экспорта.** NFR-2.
- Зависит от: S1-22.
- Сделать: пример `crates/io_docx/examples/bench.rs` генерирует синтетический договор на 100 страниц (через `write_docx`) и замеряет `read_docx` + `recognize`, `rdk::write`/`read`, `write_docx`.
- Приёмка (release, ПК разработчика; запас под раскладку ~35 мс и IPC в пределах NFR-2 «открытие ≤ 2 с»):
  | Операция | Порог |
  |---|---|
  | импорт и распознавание | ≤ 1 000 мс |
  | открытие `.rdk` | ≤ 300 мс |
  | экспорт DOCX | ≤ 1 000 мс |
  
  Цифры — в `docs/research/docx-p1.md`.
- Кандидат на оптимизацию (ревью S1-08): `rdk::read` разбирает `document.json` дважды — сначала только `formatVersion`, затем целиком. Если открытие `.rdk` не укладывается в 300 мс, объединить в один разбор (например, `serde_json::value::RawValue` или проверка версии по префиксу).

### Блок J. Завершение

**S1-31. Документация и статус.** ТЗ 13.
- Исполнитель: `docs-keeper`. Зависит от: остальных задач.
- Сделать:
  - `docs/STATUS.md`: этап 1, новые отложенные Linux-проверки (диалоги `rfd` на GTK в Astra и РЕД ОС, экран IO-5 в WebKitGTK, E2E импорта на Linux);
  - индекс ADR;
  - `CLAUDE.md` (фаззинг, bench);
  - краткая инструкция пользователя «Импорт и проверка структуры» (`docs/user/import.md`);
  - внести «Предложения к ТЗ» (раздел 8) в список на согласование.
- Приёмка: новый агент по `CLAUDE.md` запускает импорт эталона, тесты и фаззинг без дополнительных вопросов.

### 4.1. Порядок и критический путь

```
S1-01 ─► S1-05 ─┬─► S1-06 ─────────────────────┐
                ├─► S1-09 ─────────────────────┤
S1-02 ─► S1-07 ─┼─► S1-08 ─────────────────────┼──────────────► S1-22 ─► S1-30
        S1-03 ──┤                              │                  ▲
                └─► S1-10 ─► S1-11 ─► S1-12 ─► S1-13 ─► S1-14     │
                                         │       └─► S1-15 ─► S1-16 ─► S1-17, S1-18 ─► S1-19
                                         └────────────► S1-20 ─► S1-21 ──────────────────┘
вопрос 1 ─► S1-04 ─────────────────────────────────────────────────► S1-19
S1-23 (после S1-08, S1-20) ─► S1-24 (после S1-17/18) ─► S1-25 ─► S1-26
S1-29 (после S1-08, S1-14);  S1-27, S1-28 — в паузах;  S1-31 — в конце
S1-06a (после S1-06, S1-08) — до S1-15 и S1-21
```

**Критический путь:**

S1-01 → S1-05 → S1-10 → S1-11 → S1-12 → S1-13 → S1-15 → S1-16 → S1-19 → S1-21 → S1-22

Внешняя зависимость пути: **ответ на вопрос 1** (образец DOCX для S1-04). Самое рискованное звено — S1-12 (нумерация Word).

Рекомендуемая очерёдность для одного исполнителя:
1. **Сразу:** задать заказчику вопрос 1. Затем S1-01, S1-02.
2. S1-03 (спайк в Word: результат нужен до S1-12 и S1-21), S1-07.
3. S1-05, S1-06, S1-08, S1-06a, S1-09.
4. S1-04, как только придёт образец. Пока ждём — S1-27, S1-28.
5. S1-10 → S1-14.
6. S1-15 → S1-19 (первый критерий приёмки).
7. S1-20 → S1-22 (второй критерий приёмки).
8. S1-23 → S1-25 (экран IO-5), S1-26.
9. S1-29, S1-30, S1-31.

## 5. Тесты и эталоны этапа

| Вид | Где | Что проверяет |
|---|---|---|
| Unit | `crates/model`, `io_docx`, `parser`, `storage` | инварианты, номера, лимиты, OPC, стили, нумерация, зоны, находки |
| Снимки `insta` | `model` (`document.json`), `io_docx` (`SourceDocument`, свойства), `parser` (`outline()` корпуса) | детерминизм и регрессия разбора; одинаковы на Windows и ubuntu |
| `proptest` | `model` (`validate`, номера, `.rdk` туда-обратно, правки + отмена), `io_docx` (текст без потерь, нумерация экспорта), `parser` (сохранение текста) | свойства из задач S1-05…S1-21 |
| **Эталоны `tests/golden`** | `dkp-zdanie-ds1` (`expect: ["structure"]`), синтетические `polozhenie-glavy`, `dogovor-ruchnaya-numeraciya`, `rekvizity-tablica` (S1-19) | **критерий 1**: дерево СЕ побайтно по `structure.txt`; на этапе 4 к `dkp-zdanie-ds1` добавляется `edits` |
| Round-trip | `crates/io_docx/tests/roundtrip.rs` | **критерий 2** (раздел 3.4) |
| Фаззинг | `fuzz/` (CI ubuntu, nightly) + прогон корпуса в `cargo test` | SHELL-4: нет паник, зависаний, перерасхода памяти |
| Производительность | `examples/bench.rs` (release, вручную) | NFR-2 |
| Регрессия этапа 0 | `crates/layout`, `crates/io_pdf` | после S1-27/S1-28: снимки раскладки, K4, K7 |
| Vitest | `ui/` | экран IO-5, лента «Файл», сверка команд с `commands.json` |
| E2E | `tests/e2e` (S1-26) | импорт эталона до сохранения `.rdk` (Windows) |
| Ручные чек-листы | `docs/research/docx-p1.md` | S1-03 (спайк в Word), S1-22 (экспорт в Word), S1-25 (экран IO-5) |

## 6. Что нужно от заказчика

Задавать **по одному**.

1. **(Блокирует S1-04 и приёмку этапа.)** Есть ли у вас договор купли-продажи здания (тот, что в ТЗ, пример 12.1) в формате Word — файл `.docx`, а не только PDF? Если есть, положите его, пожалуйста, в папку `docs/client-samples` (она не попадает в общий доступ). Персональные данные из него мы заменим на вымышленные сами, оригинал никуда не уйдёт.
   - *Если файла Word нет:* откройте PDF в Word (Файл → Открыть, Word сам предложит преобразовать) и сохраните как `.docx`. Нумерация тогда будет «ручной», а проверку автонумерации Word дополним синтетическими документами. Это слабее, поэтому лучше оригинал.
   - **Ответ (12.12.2026):** `.docx` предоставлен (`docs/client-samples/`, сохранён в Microsoft Word). Текст совпадает с PDF: 8 разделов, пункты 1.1…7.5.1, все места правок 12.1 на месте. **Нумерация во всём файле набрана вручную** (нет ни одного `w:numPr`), есть 2 таблицы, колонтитул, сноски/концевые сноски пустые. Следствие: образец 12.1 проверяет распознавание ручных номеров (S1-15), а автонумерацию Word (S1-12, риск R-1) проверяем только на синтетических документах из S1-03/S1-19.
2. *(Не срочно, влияет на тестирование, S1-03.)* В каких программах вы и ваши контрагенты обычно готовите документы: Microsoft Word, Р7-Офис, LibreOffice, МойОфис? Если не только в Word — можно ли получить пару обезличенных документов, сохранённых в этих программах?
3. *(Не срочно, не блокирует этап 1; задать до этапа 4.)* Пп. 52–53 Приказа № 222 касаются изображения номеров структурных единиц (в том числе вставок «5(1)»/«5¹») в тексте изменяющего акта. Нужна ли при экспорте в Word опция «номера обычным текстом» (без автонумерации Word — так номера не «поедут» у контрагента), или достаточно автонумерации по IO-7? По умолчанию — автонумерация (ADR-0008).

Ручные проверки (выполняет заказчик по готовым инструкциям, это не вопросы): спайк в Word (S1-03), открытие экспорта в Word (S1-22), экран «Проверьте структуру» (S1-25).

## 7. Риски этапа и ранняя проверка

| № | Риск | Как проверяем раньше всего | Мера, если подтвердится |
|---|---|---|---|
| R-1 | Номера, которые мы считаем по `numbering.xml`, расходятся с тем, что показывает Word (стили-списки, переопределения, `isLgl`, ряд `russianLower`) | **S1-03 (12.12.2026): номера спайка совпали, ряд `russianLower` — 29 букв;** дальше — S1-03 (ряд букв в Word), S1-12 на синтетических документах с автонумерацией, сохранённых в Word (в образце 12.1 нумерация ручная) | фикстуры на каждый расхождение; где Word неоднозначен — находка PARSE-3 вместо догадки |
| R-2 | Закладки `_rdk_*` теряются или дублируются при пересохранении и копировании в Word, и UUID не переживают round-trip через Word | **подтверждён частично 12.12.2026 (S1-03):** 46/47 — Word удалил закладку при замене всего текста пункта; дубликатов нет | закладка — подсказка; штатно UUID восстанавливается по карте `customXml` и соседним якорям (ADR-0008 п. 3), иначе — новый UUID с находкой; на этапе 7 — сверка по тексту (IO-6). На критерий 2 не влияет: там round-trip без Word |
| R-3 | Нет `.docx` эталона 12.1, приёмку по критерию 1 проверить нечем | **снят 12.12.2026:** `.docx` получен; нумерация в нём ручная, поэтому для R-1 нужны синтетические документы с автонумерацией | PDF → DOCX через Word (ручная нумерация) + синтетические документы с автонумерацией |
| R-4 | Распознавание на реальных документах хуже, чем на эталоне (мало образцов: у нас 2 документа заказчика) | S1-19 с разнообразным синтетическим корпусом; вопрос 2 | находки PARSE-3 вместо молчаливых ошибок; экран IO-5 позволяет исправить; пополнение корпуса по мере поступления образцов |
| R-5 | Наш DOCX Word считает повреждённым (порядок элементов схемы, обязательные части) | **минимальный файл S1-03 открылся без сообщений (12.12.2026);** S1-03 — минимальный файл в Word на первой неделе; S1-22 — полный | порядок элементов по схеме ECMA-376 в тестах-снимках; сверка с файлом, пересохранённым Word |
| R-6 | Цепочка поставок `zip` (смена сопровождающих, отозванные версии в прошлом) | S1-07: `cargo deny`/`cargo audit`, минимальные функции | `rc-zip` для чтения + собственная запись stored/deflate (ADR-0005) |
| R-7 | Зип-бомбы и тяжёлый XML обходят лимиты (перекрывающиеся записи, ложные размеры) | S1-07 — тесты атак; S1-29 — фаззинг | фактический подсчёт байтов, лимиты по времени и памяти на сеанс импорта |
| R-8 | `harfrust`/`skrifa` дают другие ширины или переносы, снимки раскладки меняются | S1-27: начать с `cargo tree` и прогона снимков на ветке | откат на `rustybuzz` с продлением исключения до этапа 2 (решение reviewer) |
| R-9 | Диалоги `rfd` на GTK в Astra/РЕД ОС ведут себя иначе (главный поток, ЗПС) — RISK-2 | Linux CI собирает и тестирует без диалогов; ручная проверка — на ВМ (отложено) | вариант xdg-portal в `rfd` или `tauri-plugin-dialog` с отдельным ADR |
| R-10 | Неясные правила подсчёта абзацев (MODEL-6) заложатся в модель неверно | функции подсчёта отделены от хранения (S1-06); модель хранит порядок, а не номера абзацев | уточнение правила на этапе 4 без миграции формата |

## 8. Открытые вопросы и предложения к ТЗ

ТЗ не меняется. Пункты ниже — на согласование через `docs-keeper`, решения по умолчанию приняты в этом плане.

1. **Опечатка ТЗ 11, этап 1:** `PARSE-1…5`, а в 6.5 есть только PARSE-1…4 (уже в `docs/STATUS.md`). План охватывает PARSE-1…4. Предложение: исправить на `PARSE-1…4`.
2. **PARSE-4 ссылается на справочник DIR-2, а он появляется на этапе 5.** Решение по умолчанию: на этапе 1 извлечённые стороны хранятся в карточке (`meta.json`, `PartyExtract`), на этапе 5 переносятся в справочник с заменой на ссылки (MODEL-7: «стороны (ссылки на справочник)»). Предложение: уточнить в ТЗ 11, что PARSE-4 на этапе 1 — извлечение без справочника.
3. **«Без потерь структуры» (ТЗ 11, этап 1) не определено.** Предложение: записать определение из раздела 3.4. Оформление (шрифты, отступы) входит в сравнение в пределах поддерживаемого набора свойств, точного совпадения байтов DOCX нет.
4. **IO-7 требует экспорт сносок и колонтитулов, а их редактирование (ED-5) — этап 2.** На этапе 1 экспортируется то, что пришло при импорте. Противоречия нет, фиксируется для ясности.
5. **MODEL-6 и п. 37 Приказа № 222 — подсчёт абзацев при наличии подпунктов.** Пример п. 37 («абзац двадцать пятый части 1 статьи 1») допускает толкование, что абзацы вложенных СЕ тоже считаются. Как считать абзацы пункта, если между ними подпункты? Вопрос к этапу 4 (движок формулировок). На этап 1 не влияет (R-10), но его стоит задать заказчику до этапа 4.
6. **Замечания ревью S0-24 п. 8 и 10** перенесены в этап 1 (`docs/STATUS.md`), но их текста в `docs/` нет. Перед S1-28 `docs-keeper` восстанавливает их из отчёта ревью (история коммитов 94bd9b9/7bfa9a0) и записывает в `docs/research/layout-p1.md`, раздел 6.
7. **Формат эталонов расширяется** видом результата `structure` и файлом `structure.txt` (S1-04). Это правка `tests/golden/README.md`, а не ТЗ 12. Отмечается, что ТЗ 12 перечисляет только `expected.txt`.
8. **MODEL-8 перечисляет состав `.rdk`.** План добавляет служебную запись `mimetype` (ADR-0007). Предложение: дописать её в MODEL-8 при следующей правке ТЗ.
9. **Шрифт Calibri/Aptos во входящих DOCX** (ADR-0002 п. 3: Carlito «на этапе 1, если нужен для импорта»). На этапе 1 имена шрифтов только сохраняются, раскладки импортированных документов нет, поэтому Carlito переносится на этап 2. Для Aptos (шрифт Word по умолчанию с 2024 года) метрически совместимой свободной замены нет — риск для этапа 2.
10. **Непринятые исправления во входящем DOCX** до этапа 2 (ED-6) не сохраняются как исправления: пользователь при импорте выбирает «принять все» или «отклонить все» (S1-14, S1-25). На этапе 2 — импорт с сохранением исправлений.
11. **Ряд букв подпунктов (п. 19 Приказа № 222).** Приказ говорит о «строчных буквах русского алфавита» без перечня исключений, а Word (S1-03) пропускает ё, й, ъ, ь и после «я» переходит на «аа», хотя по п. 19 при нехватке букв нужны цифры. Решение по умолчанию: ряд Word из 29 букв, переход на цифры при 30-м подпункте делает генерация (ADR-0008 п. 2.4). Если в практике заказчика пропускаются другие буквы (например, ещё «ы»), правка — только в `model::numbering`. Уточнить вместе с вопросом 3 раздела 6. **Решено заказчиком 13.12.2026:** настройка документа — алфавит (Word / без «ы») и что после «я» («аа» / цифры), по умолчанию как Word; задача S1-06a.
12. **Опция экспорта «номера текстом»** (пп. 52–53 Приказа № 222) — вопрос 3 раздела 6, не решается на этапе 1.
13. **Вставка абзаца в середину СЕ (п. 47 пп. 1–2, п. 52 абз. 2 Приказа № 222).** Подсчёт абзацев в `model::numbering` позиционный и верен, пока новые абзацы добавляются только в конец СЕ. Редактор (этап 2) позволит вставить абзац куда угодно, и номера последующих абзацев сдвинутся. Перенос из ревью S1-06, п. 4: на этапе 4 (формулировки, VAL-*) такая правка должна давать новую редакцию СЕ — проверка или подсказка.
14. **Исключённые абзацы (п. 47 пп. 3 Приказа № 222)** в подсчёт не входят, последующие пересчитываются; утратившие силу — входят (ревью S1-06, п. 1).
15. **S1-06a: переход на цифры (п. 19) — как именно.** При настройке «цифры» и 30-м подпункте: перенумеровать цифрами все подпункты пункта (буквальное прочтение п. 19) или продолжить «30)»? В изменяющих документах перенумерация затрагивает существующие подпункты. На этап 1 не влияет (`next_*` отдаёт `Overflow`, решает вызывающий); вопрос заказчику — до ED-3 (этап 2) и этапа 4.
16. **S1-06a: другие исключаемые буквы.** Встречаются методики, исключающие из ряда подпунктов и другие буквы (по памяти — методические рекомендации Госдумы по юридико-техническому оформлению законопроектов: з, о, ч и др.; в `docs/norms/` их нет, перечень не проверен). Заказчик просил только «ы». `RussianAlphabet` расширяется новым вариантом (подмножество ряда Word — условие `validate()`), если заказчик попросит.
17. **S1-06a: ряд букв в изменяющем документе (этап 4).** Наследует настройку изменяемого документа или берёт умолчание приложения? Предложение по умолчанию: подпункты в тексте изменений нумеруются по настройке изменяемого документа.
