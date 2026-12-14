# Индекс архитектурных решений (ADR)

Новые ADR готовит `architect`; номер — следующий по порядку, файл `NNNN-тема.md`.

| ADR | Тема | Статус | Где в коде |
|---|---|---|---|
| [0001](0001-page-layout.md) | Раскладка страниц | принято частично: раскладку считает ядро, встраивание C1 (IPC) прошло K3/K5 на Windows; окончательно — после S0-25 (Linux); п. 2 (shaping) меняется ADR-0010 | `crates/layout`, `ui/src/proto/` |
| [0002](0002-bundled-fonts.md) | Поставляемые шрифты | принято (PT Astra Serif) | `assets/fonts/`, `tools/font-metrics` |
| [0003](0003-core-ui-contract.md) | Контракт ядро ↔ интерфейс | принято | `src-tauri/src`, `ui/src/core/generated/`, `src-tauri/capabilities` |
| [0004](0004-build-ci-packaging.md) | Сборка, CI, пакеты | принято; версии дистрибутивов — по S0-30; дополнено ADR-0005 (фаззинг, `deny.toml` для ZIP/XML), 0009 (`deny.toml` для `rfd`) | `scripts/`, `deny.toml`, `.github/workflows/check.yml`, `src-tauri/tauri.conf.json` |
| [0005](0005-zip-xml-input-safety.md) | Разбор ZIP/XML, лимиты, фаззинг | принято; числа лимитов уточняет S1-07 | `crates/model/src/container`, `crates/io_docx`, `fuzz/` |
| [0006](0006-document-model-ce-tree.md) | Модель документа: дерево СЕ | принято | `crates/model` |
| [0007](0007-rdk-file-format.md) | Формат `.rdk` | принято | `crates/model/src/rdk` |
| [0008](0008-docx-model-mapping.md) | Соответствие DOCX ↔ модель | принято (S1-03 пройден; закладка — подсказка, UUID восстанавливается по карте и соседним якорям) | `crates/io_docx`, `crates/parser` |
| [0009](0009-file-dialogs-doc-handles.md) | Диалоги выбора файлов, дескрипторы | принято; проверка на Astra/РЕД ОС отложена | `src-tauri/src`, `crates/storage/src/file` |
| [0010](0010-shaping-harfrust-skrifa.md) | `harfrust` + `skrifa` вместо `rustybuzz` + `ttf-parser` (меняет 0001 п. 2) | предложено; «принято» после S1-27 | `crates/layout`, `crates/io_pdf`, `tools/font-metrics` |
