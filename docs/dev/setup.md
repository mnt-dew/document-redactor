# Установка окружения разработчика

Команды сборки и проверок — в `CLAUDE.md`, раздел «Команды». Здесь — что поставить один раз.
Обоснование версий и CI — ADR-0004; цепочка поставок — `docs/research/supply-chain.md`.

## Windows 10/11 x64 (проверено 12.12.2026, Windows 11)

| Компонент | Версия | Откуда |
|---|---|---|
| Git | 2.45.1 (нужна поддержка репозиториев SHA-256) | git-scm.com |
| Visual Studio Build Tools 2022 | нагрузка «Разработка классических приложений на C++» (MSVC + Windows SDK) | visualstudio.microsoft.com |
| Rust | 1.100.1, ставится сам по `rust-toolchain.toml` (+ rustfmt, clippy) | rustup.rs, `stable-x86_64-pc-windows-msvc` |
| cargo-deny / cargo-audit | 0.22.3 / 0.23.0 (как в CI) | `cargo install` |
| Node.js | 26 (минимум 24 — `ui/package.json`, `engines`) | nodejs.org |
| pnpm | 12.29.0 (закреплено в `ui/package.json`) | `npm install -g`, **без corepack** |
| tauri-driver | 2.2.0 (только для E2E) | `cargo install` |
| WebView2 Runtime | встроен в Windows 11; msedgedriver под его версию скрипт E2E ставит сам | — |

Порядок:

```powershell
# 1. Git, VS Build Tools (C++), rustup, Node.js — обычными установщиками.
# 2. Открыть НОВЫЙ терминал PowerShell (или обновить PATH), чтобы появились cargo, node, npm.
npm install -g pnpm@12.29.0
cargo install --locked cargo-deny --version 0.22.3
cargo install --locked cargo-audit --version 0.23.0
cargo install --locked tauri-driver --version 2.2.0   # для scripts\e2e.ps1
# 3. Снова новый терминал (pnpm и ~/.cargo/bin в PATH).

git clone <репозиторий> ; cd document-redactor ; git switch develop
cd ui ; pnpm install --frozen-lockfile ; pnpm tauri dev      # первый запуск собирает ядро
cd .. ; powershell -ExecutionPolicy Bypass -File scripts\check.ps1
```

Обновить `PATH` в уже открытом PowerShell без перезапуска:

```powershell
$env:Path = [Environment]::GetEnvironmentVariable('Path','Machine') + ';' + [Environment]::GetEnvironmentVariable('Path','User')
```

Замечания:

- Rust-версию отдельно ставить не нужно: при первом `cargo` в корне rustup сам установит
  1.100.1 из `rust-toolchain.toml`.
- Скрипты `.ps1` запускаются через `powershell -ExecutionPolicy Bypass -File …` (политику
  выполнения системы не меняем).
- `scripts\bundle-windows.ps1` при первом запуске скачивает через CLI Tauri NSIS, WiX и
  bootstrapper WebView2 в `%LOCALAPPDATA%\tauri` — нужен интернет на машине сборки.
- `scripts\e2e.ps1` скачивает msedgedriver с `msedgedriver.microsoft.com` и проверяет подпись
  Microsoft; подробности — `tests/e2e/README.md`.
- `docs/client-samples/` — персональные данные, в git не попадают.

## Linux (не проверено на дистрибутивах заказчика — ждёт S0-30)

Известно только то, что работает в CI на `ubuntu-latest` (`.github/workflows/check.yml`,
`scripts/check.sh`). Пакеты и версии для Astra, РЕД ОС и Альт будут определены в S0-30
(ADR-0004 п. 5); пакеты `.deb`/`.rpm` — S0-10, E2E на Linux — S0-11 (`tests/e2e/README.md`,
раздел «Linux»).

Системные библиотеки (Ubuntu / Debian, имена как в CI):

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
  libayatana-appindicator3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev
```

Плюс компилятор C и `pkg-config` (в образе CI уже есть; на чистой системе —
`build-essential pkg-config`). Обязателен WebKitGTK API 4.1 (`webkit2gtk-4.1`); если его нет
в репозитории ОС — риск R-3, решение по S0-30.

Дальше — как на Windows: rustup (версия из `rust-toolchain.toml`), cargo-deny 0.22.3,
cargo-audit 0.23.0, Node.js 26, `npm install -g pnpm@12.29.0`, затем из корня
`scripts/check.sh`.
