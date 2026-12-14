# Сборка установщиков Windows: NSIS (.exe) и MSI (ADR-0004 п. 6; план этапа 0, S0-09). Windows.
# Запуск из любого каталога: powershell -ExecutionPolicy Bypass -File scripts\bundle-windows.ps1
# Релиз собирается только через `pnpm tauri build` (обычный `cargo build --release` падает с
# compile_error, src-tauri/src/lib.rs). Сборки на этапе 0 не подписываются (ADR-0004 п. 7).
# При первом запуске CLI Tauri скачивает NSIS, WiX и bootstrapper WebView2 в
# %LOCALAPPDATA%\tauri — нужен доступ в интернет на машине сборки (не у пользователя).
# Оценка риска этих загрузок — docs/research/supply-chain.md, раздел о пакетах Windows.
# В конце печатает пути, размеры и SHA-256 .exe и .msi; код выхода 1 при ошибке.
$ErrorActionPreference = 'Continue'
Set-Location (Join-Path $PSScriptRoot '..')

function Stop-Bundle([string]$Message) {
    Write-Host "!!! УПАЛО: $Message" -ForegroundColor Red
    exit 1
}

$bundleDir = Join-Path (Get-Location) 'target\release\bundle'
# Старые установщики удаляются, чтобы в выводе были только файлы этой сборки.
foreach ($sub in 'nsis', 'msi') {
    $dir = Join-Path $bundleDir $sub
    if (Test-Path $dir) {
        try { Remove-Item -Recurse -Force $dir -ErrorAction Stop }
        catch { Stop-Bundle "не удалось удалить старые установщики ($dir): $_" }
    }
}

Write-Host '=== pnpm install'
pnpm -C ui install --frozen-lockfile
if ($LASTEXITCODE -ne 0) { Stop-Bundle 'pnpm install' }

Write-Host '=== pnpm tauri build (nsis, msi)'
# 'nsis,msi' в кавычках, иначе PowerShell передаст массив. '--' тоже в кавычках: без них
# PowerShell съедает его при вызове pnpm.ps1. Всё после '--' Tauri передаёт cargo
# (--locked, ADR-0004 п. 2); --verbose печатает команду cargo — в ней должен быть --locked.
pnpm -C ui tauri build --verbose --bundles 'nsis,msi' '--' '--locked'
if ($LASTEXITCODE -ne 0) { Stop-Bundle 'pnpm tauri build' }

# Цепочка поставок: bootstrapper WebView2 Tauri скачивает без закреплённого хэша (он
# меняется на стороне Microsoft), поэтому проверяется подпись Authenticode Microsoft.
Write-Host '=== подпись bootstrapper WebView2'
$bootstrapper = Join-Path $env:LOCALAPPDATA 'tauri\MicrosoftEdgeWebview2Setup.exe'
if (-not (Test-Path $bootstrapper)) { Stop-Bundle "нет файла $bootstrapper" }
$sig = Get-AuthenticodeSignature -FilePath $bootstrapper
$subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { '' }
Write-Host "  Status: $($sig.Status); подписант: $subject"
if ($sig.Status -ne 'Valid' -or $subject -notmatch '(^|,\s*)CN=Microsoft Corporation(,|$)') {
    Stop-Bundle 'подпись bootstrapper WebView2 недействительна или не Microsoft Corporation'
}

$files = @(
    Get-ChildItem -Path (Join-Path $bundleDir 'nsis') -Filter '*.exe' -ErrorAction SilentlyContinue
    Get-ChildItem -Path (Join-Path $bundleDir 'msi') -Filter '*.msi' -ErrorAction SilentlyContinue
)
$exe = @($files | Where-Object Extension -eq '.exe')
$msi = @($files | Where-Object Extension -eq '.msi')
if ($exe.Count -eq 0 -or $msi.Count -eq 0) { Stop-Bundle 'установщики не найдены в target\release\bundle' }

# NSIS ставит только для текущего пользователя и не должен запрашивать UAC (ADR-0004 п. 6,
# решение 12.12.2026): в манифесте .exe — requestedExecutionLevel asInvoker.
foreach ($f in $exe) {
    $text = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($f.FullName))
    $levels = @([regex]::Matches($text, 'requestedExecutionLevel level="(\w+)"') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
    Write-Host "  $($f.Name): requestedExecutionLevel = $($levels -join ', ')"
    if ($levels.Count -ne 1 -or $levels[0] -ne 'asInvoker') {
        Stop-Bundle "в манифесте $($f.Name) уровень не asInvoker — установщик запросит UAC"
    }
}

Write-Host ''
Write-Host 'УСТАНОВЩИКИ СОБРАНЫ' -ForegroundColor Green
foreach ($f in $files) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $f.FullName).Hash.ToLowerInvariant()
    Write-Host ("  {0}  ({1:N1} МБ)" -f $f.FullName, ($f.Length / 1MB))
    Write-Host "    SHA-256: $hash"
}
exit 0
