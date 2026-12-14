# Редакция — контекст проекта

Desktop-приложение для юристов: редактор в стиле Word + библиотека с историей версий + автоматическое формирование изменяющих документов (доп. соглашений, приказов) по Приказу Минюста № 222 с оформлением по ГОСТ Р 7.0.97-2025.

## Начало каждой сессии
1. Прочитай `docs/STATUS.md` — текущий этап и задачи.
2. Требования — `docs/TZ.md` (источник истины, требования с ID: `GEN-8`, `MODEL-2`…). Не копируй ТЗ сюда — ссылайся.
3. Нормативы — `docs/norms/`.

## Стек (ТЗ, раздел 4)
Tauri 2. Ядро на Rust (`crates/*`, `#![forbid(unsafe_code)]`) — вся работа с файлами, сетью, криптографией. Интерфейс: TypeScript + React + ProseMirror (`ui/`), доступ к системе только через команды ядра. Платформы: Windows 10/11 и отечественный Linux (Astra, РЕД ОС, Альт).

## Процесс
Агенты в `.claude/agents/`: `architect` → `implementer` → `tester` → `reviewer` → `docs-keeper` (ТЗ, раздел 13). Планы — `docs/plans/`, решения — `docs/adr/`.

## Договорённости с заказчиком
- Заказчик — юрист, не разработчик. Общение на русском. Уточняющие вопросы — по одному.
- Работать непрерывно, задача за задачей, без ожидания «продолжаем» и `/clear` от заказчика (решение 13.12.2026): состояние держать актуальным в `docs/STATUS.md`, о значимых шагах — краткие сводки в Telegram; заказчик отвечает только на уточняющие вопросы.
- `docs/client-samples/` содержит персональные данные — не коммитить, в тесты только обезличенное.

## Команды
Разработка — на Windows. Установка окружения — `docs/dev/setup.md`.

Из `ui/`:
- `pnpm install --frozen-lockfile`
- `pnpm tauri dev` — запуск приложения (с прототипами этапа 0, feature `proto`)
- `pnpm tauri build --no-bundle` — сборка без установщика
- `pnpm lint`, `pnpm typecheck`, `pnpm test`

Из корня (`.ps1` — через `powershell -ExecutionPolicy Bypass -File …`):
- Все проверки: `scripts\check.ps1` (Windows) / `scripts/check.sh` (Linux); в конце — список упавших
- Установщики NSIS и MSI: `scripts\bundle-windows.ps1` → `target\release\bundle\`
- E2E-смоук: `scripts\e2e.ps1 [-NoBuild]` — нужен `tauri-driver` 2.2.0, на время сборки закрыть `pnpm tauri dev` (`tests/e2e/README.md`)
- Точечно: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --locked`; `cargo deny --locked check`; `cargo audit`; из `ui/` — `pnpm audit --prod`
- Замер K4: `cargo run --release -p rdk-layout --features corpus --example k4 -- 30`

Релиз — только через `pnpm tauri build`: обычный `cargo build --release` намеренно падает (`compile_error`).
