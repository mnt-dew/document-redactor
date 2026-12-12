# Сборка установщиков Windows: NSIS (.exe) и MSI (ADR-0004 п. 6; план этапа 0, S0-09). Windows.
# Запуск из любого каталога: powershell -ExecutionPolicy Bypass -File scripts\bundle-windows.ps1
# Релиз собирается только через `pnpm tauri build` (обычный `cargo build --release` падает с
# compile_error, src-tauri/src/lib.rs). Сборки на этапе 0 не подписываются (ADR-0004 п. 7).
# При первом запуске CLI Tauri скачивает NSIS, WiX и bootstrapper WebView2 в
# %LOCALAPPDATA%\tauri — нужен доступ в интернет на машине сборки (не у пользователя).
# В конце печатает пути и размеры .exe и .msi; код выхода 1 при ошибке.
$ErrorActionPreference = 'Continue'
Set-Location (Join-Path $PSScriptRoot '..')

$bundleDir = Join-Path (Get-Location) 'target\release\bundle'
# Старые установщики удаляются, чтобы в выводе были только файлы этой сборки.
foreach ($sub in 'nsis', 'msi') {
    $dir = Join-Path $bundleDir $sub
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
}

Write-Host '=== pnpm install'
pnpm -C ui install --frozen-lockfile
if ($LASTEXITCODE -ne 0) { Write-Host '!!! УПАЛО: pnpm install' -ForegroundColor Red; exit 1 }

Write-Host '=== pnpm tauri build (nsis, msi)'
# 'nsis,msi' в кавычках: иначе PowerShell передаст массив. Первый '--' съедает pnpm, второй
# отделяет аргументы cargo (--locked, ADR-0004 п. 2).
pnpm -C ui tauri build --bundles 'nsis,msi' -- -- --locked
if ($LASTEXITCODE -ne 0) { Write-Host '!!! УПАЛО: pnpm tauri build' -ForegroundColor Red; exit 1 }

$files = @(
    Get-ChildItem -Path (Join-Path $bundleDir 'nsis') -Filter '*.exe' -ErrorAction SilentlyContinue
    Get-ChildItem -Path (Join-Path $bundleDir 'msi') -Filter '*.msi' -ErrorAction SilentlyContinue
)
$exe = @($files | Where-Object Extension -eq '.exe')
$msi = @($files | Where-Object Extension -eq '.msi')
if ($exe.Count -eq 0 -or $msi.Count -eq 0) {
    Write-Host '!!! Установщики не найдены в target\release\bundle' -ForegroundColor Red
    exit 1
}

Write-Host ''
Write-Host 'УСТАНОВЩИКИ СОБРАНЫ' -ForegroundColor Green
foreach ($f in $files) {
    Write-Host ("  {0}  ({1:N1} МБ)" -f $f.FullName, ($f.Length / 1MB))
}
exit 0
