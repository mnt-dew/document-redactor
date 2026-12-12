# Цепочка поставок: отчёт по S0-06

- Дата: 12.12.2026 · Задача: S0-06 (план этапа 0) · ТЗ 4.2 «Цепочка поставок», SHELL-3, SEC-5 · ADR-0004 п. 3
- Инструменты: cargo-deny 0.22.3, cargo-audit 0.23.0, pnpm 12.29 (`pnpm audit --prod`)
- Конфигурация: [`deny.toml`](../../deny.toml)

## Итог

| Проверка | Команда (из корня / `ui/`) | Результат |
|---|---|---|
| Лицензии, источники, запреты, RustSec | `cargo deny --locked check` | ok (6 предупреждений о дубликатах версий) |
| RustSec по `Cargo.lock` | `cargo audit` | ok, уязвимостей нет; 3 предупреждения «unmaintained» |
| npm, только поставляемые пакеты | `pnpm audit --prod` | уязвимостей нет |

## Что проверяет `deny.toml`

- **Платформы** — только `x86_64-pc-windows-msvc` и `x86_64-unknown-linux-gnu` (М-13).
- **Лицензии** — белый список ADR-0004 п. 3; копилефт запрещён. Собственные crates (`publish = false`) не проверяются.
- **Источники** — только crates.io, git-зависимости запрещены.
- **Tauri** — `tauri` и `tauri-build` разрешены только как прямые зависимости `redakcia-app`; внутренние crates Tauri (`tauri-runtime*`, `tauri-utils`, `tauri-macros`, `tauri-codegen`, `wry`, `tao`, `muda`) и веб-движки (`webview2-com`, `webkit2gtk`, `soup3`) — только внутри самого Tauri (ТЗ 4.4). Плагины `tauri-plugin-*` запрещены сознательно (ADR-0003 п. 5): любой плагин требует правки `wrappers` и ревью.
- **Сеть** — HTTP/TLS/WebSocket/DNS-клиенты, сокеты и асинхронные рантаймы с сетью запрещены во всём дереве; у `tokio` запрещён модуль `net`, у `mio` — `net` и `os-ext`.

**Чёрный список — эвристика, а не гарантия.** Он ловит известные сетевые crates, но не неизвестные и не `std::net` в собственном коде. Прямые сетевые вызовы вне `crates/ai` проверяет `scripts/check-deps.*` (S0-07). Сеть самого WebView ограничивают CSP и capabilities (ADR-0003 п. 5), а не cargo-deny.

### Отклонение от ADR-0004: сеть пока запрещена везде
ADR разрешает сетевые клиенты в `rdk-ai`. Сейчас их нет нигде, а `wrappers = ["rdk-ai"]` для отсутствующих crates cargo-deny считает лишними и предупреждает. Поэтому до этапа 9 сеть запрещена полностью — это строже ADR. Когда в `rdk-ai` появится HTTP-клиент, в `deny.toml` добавляются `wrappers` по фактическому дереву и снимается запрет `net` для `tokio` (с проверкой reviewer).

### Чего cargo-deny проверить не может
Запрет features `Win32_Networking_*` (WinSock, WinHTTP, WinINet) у `windows-sys` невозможен: Linux-crates `dbus` и `gio-sys` объявляют WinSock для своей Windows-сборки, а cargo-deny объединяет граф обеих платформ и даёт ложное срабатывание. Фактически в сборке под Windows ни одной из этих features нет: `cargo tree -e features,normal,build --target x86_64-pc-windows-msvc` — 113 features `windows-sys`, из них `Networking` — 0.

## Сетевые crates через Tauri (риск R-7)

Проверено `cargo tree -e normal,build` для обеих целевых платформ.

**Windows (WebView2).** Сетевых клиентов нет:
- `http` — только типы (запрос, ответ, заголовки), без сетевого кода; используется для протокола `tauri://` / IPC;
- `url` — разбор адресов;
- `tokio` — с модулями `rt`, `rt-multi-thread`, `sync`, `fs`, `io-util`, **без `net`**;
- `webview2-com` — привязки к системному WebView2.

**Linux (WebKitGTK).** Кроме перечисленного:
- `soup3` / `soup3-sys` 0.9.0 — привязки к **libsoup3, HTTP-клиенту WebKitGTK** (путь: `webkit2gtk` → `wry` → `tauri-runtime-wry` → `tauri`). wry использует его для своего протокола (custom protocol);
- `gio` / `glib` — в GIO есть сетевые API (GSocketClient, GResolver, прокси); приходят через GTK и WebKitGTK.

Это системные библиотеки веб-движка: сам WebView способен ходить в сеть на любой платформе. Ограничение для WebView — CSP и capabilities (ADR-0003 п. 5), для нашего кода — запрет прямых зависимостей: `soup3`, `soup3-sys`, `webkit2gtk` и `webview2-com` в `deny.toml` разрешены только внутри Tauri. Для `gio`/`glib` отдельного запрета нет: это основа GTK, а их сетевые API ловит проверка прямых вызовов (S0-07).

## Приёмка: нарушения ловятся

Проверено на временных правках (после проверки откачены, `Cargo.lock` восстановлен):

1. `reqwest` (с `rustls-tls`) в `crates/model` → `cargo deny check bans`, код выхода 2:
   ```
   error[banned]: crate 'reqwest = 0.12.28' is explicitly banned
   error[banned]: crate 'hyper = 1.13.1' is explicitly banned
   error[banned]: crate 'hyper-util = 0.1.22' is explicitly banned
   error[banned]: crate 'rustls = 0.23.49' is explicitly banned
   error[banned]: crate 'tokio-rustls = 0.26.6' is explicitly banned
   error[banned]: crate 'socket2 = 0.6.7' is explicitly banned
   error[feature-banned]: feature 'net' for crate 'tokio = 1.54.1' is explicitly denied
   bans FAILED
   ```
2. `tauri` в `crates/layout` → код выхода 2:
   ```
   error[banned]: crate 'tauri = 2.13.0' is explicitly banned
   bans FAILED
   ```
3. `soup3` и `minreq` (HTTP-клиент без hyper/rustls) в `crates/layout` → код выхода 2:
   ```
   error[banned]: crate 'minreq = 2.14.1' is explicitly banned
   error[banned]: crate 'soup3 = 0.9.0' is explicitly banned
   bans FAILED
   ```

## Найдено: заброшенные библиотеки шрифтов

| Crate | Где | RUSTSEC | Замена |
|---|---|---|---|
| `rustybuzz` 0.20.1 | `rdk-layout` (шейпинг) | 2026-0206 | `harfrust` (проект HarfBuzz) |
| `ttf-parser` 0.25.1 | `rdk-layout` через rustybuzz, `tools/font-metrics` | 2026-0192 | `skrifa` (Google Fonts, fontations) |

Уязвимостей нет — авторы прекратили поддержку. Оба crate используются в прототипе раскладки (S0-20/21) и утилите. В `deny.toml` они временно добавлены в `advisories.ignore`. **Замена — до начала этапа 2**, когда раскладка становится рабочим модулем; при замене перепроверить K4 и снимки `insta` (метрики и переносы не должны измениться), затем удалить исключения.

`cargo audit` дополнительно показывает `chrono` (RUSTSEC-2026-0543, unmaintained). Он есть только в `Cargo.lock` как необязательная зависимость `serde_with` и не активируется ни на одной платформе (`cargo tree -i chrono --target all -e all` — пусто); cargo-deny проверяет фактический граф и его не видит.

## Дубликаты версий (предупреждения)

`getrandom`, `miniz_oxide`, `syn`, `system-deps`, `windows-link`, `windows-sys` — по две версии, приходят через Tauri и его зависимости. Не ошибка; пересматривать при обновлении Tauri.

## Загрузки при сборке пакетов Windows (S0-09)

При сборке установщиков (`scripts/bundle-windows.ps1`) CLI Tauri скачивает инструменты в `%LOCALAPPDATA%\tauri`. Сеть нужна только машине сборки; в установщик и приложение сетевой код не добавляется.

| Что | Откуда | Чем защищено |
|---|---|---|
| NSIS 3.13 | github.com/tauri-apps/binary-releases | хэш SHA-1 зашит в `@tauri-apps/cli` 2.13.0 (проверено в бинарнике CLI: `DB14F8AF…5E09B8E`), версия CLI закреплена `pnpm-lock.yaml` |
| nsis_tauri_utils 0.6.1 | github.com/tauri-apps/nsis-tauri-utils | хэш зашит в CLI (`83AEDE92…D94DB96`), то же закрепление |
| WiX 3.14.1 | github.com/wixtoolset/wix3 | SHA-256 зашит в CLI (`6ac824e1…2ff43d31`), то же закрепление |
| Bootstrapper WebView2 (`MicrosoftEdgeWebview2Setup.exe`, встраивается в .exe и .msi) | go.microsoft.com/fwlink/p/?LinkId=2124703 | хэша нет (файл обновляется Microsoft). `bundle-windows.ps1` после сборки проверяет подпись Authenticode: `Status = Valid`, подписант `CN=Microsoft Corporation`, иначе сборка считается упавшей |

Оценка риска: для NSIS, nsis_tauri_utils и WiX подмена файла на сервере ловится хэшем; обновление хэшей возможно только вместе со сменой версии `@tauri-apps/cli` (видно в diff lock-файла). Для bootstrapper WebView2 остаточный риск — подписанный Microsoft, но другой файл (например, новая версия); приемлемо, так как bootstrapper только скачивает и ставит WebView2 Runtime от Microsoft. При сборке 12.12.2026 SHA-256 bootstrapper — `aa0d34bc63ae42c4f6164c2ee6ecfdf573004a2d073234ef23394a8d8ada2577`. Готовые установщики не подписываются (ADR-0004 п. 7); скрипт печатает их SHA-256 для сверки при передаче заказчику.
