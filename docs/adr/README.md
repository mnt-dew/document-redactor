# Индекс архитектурных решений (ADR)

Новые ADR готовит `architect`; номер — следующий по порядку, файл `NNNN-тема.md`.

| ADR | Тема | Статус | Где в коде |
|---|---|---|---|
| [0001](0001-page-layout.md) | Раскладка страниц | принято частично: раскладку считает ядро, встраивание C1 (IPC) прошло K3/K5 на Windows; окончательно — после S0-25 (Linux) | `crates/layout`, `ui/src/proto/` |
| [0002](0002-bundled-fonts.md) | Поставляемые шрифты | принято (PT Astra Serif) | `assets/fonts/`, `tools/font-metrics` |
| [0003](0003-core-ui-contract.md) | Контракт ядро ↔ интерфейс | принято | `src-tauri/src`, `ui/src/core/generated/`, `src-tauri/capabilities` |
| [0004](0004-build-ci-packaging.md) | Сборка, CI, пакеты | принято; версии дистрибутивов — по S0-30 | `scripts/`, `deny.toml`, `.github/workflows/check.yml`, `src-tauri/tauri.conf.json` |
