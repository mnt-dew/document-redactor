# Полная проверка проекта (ADR-0004 п. 1; план этапа 0, S0-07). Windows.
# Запуск из любого каталога: powershell -ExecutionPolicy Bypass -File scripts\check.ps1
# Выполняет все проверки, в конце печатает упавшие; код выхода 1, если упала хоть одна.
$ErrorActionPreference = 'Continue'
Set-Location (Join-Path $PSScriptRoot '..')
$failed = New-Object System.Collections.Generic.List[string]

function Invoke-Step([string]$Name, [scriptblock]$Cmd) {
    Write-Host "=== $Name"
    $global:LASTEXITCODE = 0
    try { & $Cmd } catch { Write-Host $_; $global:LASTEXITCODE = 1 }
    if ($LASTEXITCODE -ne 0) { $failed.Add($Name); Write-Host "!!! УПАЛО: $Name" -ForegroundColor Red }
}

Invoke-Step 'rustfmt'             { cargo fmt --all --check }
Invoke-Step 'clippy'              { cargo clippy --workspace --all-targets --locked -- -D warnings }
Invoke-Step 'clippy (feature ts)' { cargo clippy -p redakcia-app --all-targets --features ts --locked -- -D warnings }
Invoke-Step 'clippy (feature proto)' { cargo clippy -p redakcia-app --all-targets --features proto --locked -- -D warnings }
Invoke-Step 'cargo test'          { cargo test --workspace --locked }
Invoke-Step 'cargo test (feature proto)' { cargo test -p redakcia-app --features proto --locked }
Invoke-Step 'архитектура'         { cargo run -q --locked -p rdk-tool-check-arch --bin check-arch }
Invoke-Step 'cargo deny'          { cargo deny --locked check }
Invoke-Step 'cargo audit'         { cargo audit }
Invoke-Step 'pnpm install'        { pnpm -C ui install --frozen-lockfile }
Invoke-Step 'pnpm lint'           { pnpm -C ui lint }
Invoke-Step 'pnpm typecheck'      { pnpm -C ui typecheck }
Invoke-Step 'pnpm test'           { pnpm -C ui test }
Invoke-Step 'pnpm audit'          { pnpm -C ui audit --prod }
# E2E (S0-11): сам прогон требует окна и драйверов — scripts\e2e.ps1; здесь только зависимости и типы.
Invoke-Step 'e2e: pnpm install'   { pnpm -C tests/e2e install --frozen-lockfile }
Invoke-Step 'e2e: typecheck'      { pnpm -C tests/e2e typecheck }

Write-Host ''
if ($failed.Count -eq 0) {
    Write-Host 'ВСЕ ПРОВЕРКИ ПРОЙДЕНЫ' -ForegroundColor Green
    exit 0
}
Write-Host "УПАЛИ ПРОВЕРКИ ($($failed.Count)):" -ForegroundColor Red
$failed | ForEach-Object { Write-Host "  - $_" }
exit 1
