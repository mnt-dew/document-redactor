# E2E-смоук (S0-11)

WebdriverIO + `tauri-driver` (ТЗ 4.2 «Тесты», план этапа 0, S0-11). Один сценарий —
`specs/smoke.test.ts`: окно приложения открылось, заголовок «Редакция», в строке состояния
показана версия (`Редакция <version>` из `[workspace.package]` корневого `Cargo.toml`).

Тест — обычный `node:test` (Node ≥ 24 запускает `.ts` без сборки), WebdriverIO подключается
как библиотека (`remote()`), без `@wdio/cli`. `tauri-driver` запускает сам тест.

## Windows

Один раз:

```powershell
cargo install --locked tauri-driver --version 2.2.0
```

Версия закреплена: `scripts\e2e.ps1` сверяет её по `~/.cargo/.crates2.json`
(`tauri-driver --version` в 2.2.0 нет) и падает при несовпадении. Меняется вместе с
`$tauriDriverVersion` в скрипте.

Прогон (из корня репозитория):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\e2e.ps1          # сборка + тест
powershell -ExecutionPolicy Bypass -File scripts\e2e.ps1 -NoBuild # тест готовой сборки
```

Скрипт:

1. читает версию WebView2 из реестра и ставит **msedgedriver той же версии** в
   `target\e2e\msedgedriver-<версия>-<арх>\` (скачивание с `msedgedriver.microsoft.com`,
   проверка подписи Authenticode: подписант «Microsoft Corporation», издатель «Microsoft
   (Windows) Code Signing PCA», корень «Microsoft Root Certificate Authority»; версия файла). WebView2 обновляется
   сам — тогда при следующем прогоне скачается новый драйвер;
2. собирает приложение для E2E: `pnpm tauri build --debug --no-bundle` — debug-сборка со
   встроенным интерфейсом (без dev-сервера), **без feature `proto`**. Результат —
   `target\debug\redakcia.exe` (тот же путь, что у `pnpm tauri dev`: во время сборки
   `pnpm tauri dev` должен быть закрыт, а после E2E он сам пересоберёт приложение с `proto`);
3. `pnpm -C tests/e2e install --frozen-lockfile` и `pnpm -C tests/e2e test`. После прогона
   завершает оставшиеся msedgedriver/tauri-driver и экземпляры `redakcia.exe` по точному пути,
   запущенные после начала тестов (открытый раньше `pnpm tauri dev` не трогается).

Тест: порт `tauri-driver` — любой свободный (или `E2E_PORT`; занятый порт — понятная
ошибка), создание сессии — до 60 с без повторов, весь прогон — до 180 с
(`--test-timeout`). В конце `tauri-driver` завершается вместе с дочерними процессами
(`taskkill /T /F` на Windows).

Ручной запуск без скрипта — переменные окружения `E2E_APP`, `E2E_NATIVE_DRIVER`,
`E2E_TAURI_DRIVER`, `E2E_PORT` (описаны в начале `specs/smoke.test.ts`).

Проверка типов: `pnpm -C tests/e2e typecheck`. Установка зависимостей и проверка типов входят
в `scripts/check.*` (шаги `e2e: …`); сам прогон — нет: ему нужны окно и драйверы.

## Версии (проверено 12.12.2026, Windows 11)

| Компонент | Версия |
|---|---|
| tauri-driver | 2.2.0 (`cargo install --locked`) |
| WebView2 Runtime / msedgedriver | 158.0.4370.61 / 158.0.4370.61 |
| webdriverio | 10.2.0 |
| typescript / @types/node | 6.0.3 / 26.6.12 |
| Node / pnpm | 26.15.0 / 12.29.0 |

## Цепочка поставок

- Отдельный пакет со своим `pnpm-lock.yaml`; все зависимости — dev, точные версии.
  Зависимости `ui/` и поставка приложения не меняются.
- Install-скрипты запрещены (`pnpm-workspace.yaml`): `edgedriver` и `geckodriver`
  (транзитивные зависимости webdriverio) в них скачивают драйверы — нам это не нужно.
- `pnpm audit --prod` — чисто (prod-зависимостей нет). `pnpm audit` на 12.12.2026: 5 moderate
  в транзитивных dev-зависимостях webdriverio (`minimatch` через `archiver`, `css-what` через
  `cheerio`; ReDoS/переполнение стека на недоверенных шаблонах и селекторах). Тест передаёт
  только свои селекторы — риск не применим; обновить при выходе новой webdriverio.

## Linux (отложено до ВМ)

Нужно: `webkit2gtk-driver` (`WebKitWebDriver`), `tauri-driver`, Xvfb в CI. Тест
кроссплатформенный (путь приложения без `.exe`, `E2E_NATIVE_DRIVER` можно не задавать —
`tauri-driver` ищет `WebKitWebDriver` в PATH). Скрипт `scripts/e2e.sh` и задание CI — не сделаны.
