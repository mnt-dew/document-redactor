# E2E-смоук на Windows: WebdriverIO + tauri-driver + msedgedriver (план этапа 0, S0-11).
# Запуск из любого каталога: powershell -ExecutionPolicy Bypass -File scripts\e2e.ps1 [-NoBuild]
#   -NoBuild — не пересобирать приложение (взять готовое target\debug\redakcia.exe).
# Что делает:
#   1. определяет версию WebView2 на машине и ставит msedgedriver той же версии в
#      target\e2e\msedgedriver-<версия>\ (скачивание с msedgedriver.microsoft.com, проверка
#      подписи Authenticode Microsoft и версии файла);
#   2. собирает приложение для E2E: `pnpm tauri build --debug --no-bundle` — debug-сборка со
#      встроенным интерфейсом, без feature `proto` и без dev-сервера;
#   3. запускает тесты tests\e2e (pnpm test), tauri-driver поднимает сам тест.
# Нужен tauri-driver закреплённой версии в PATH:
#   cargo install --locked tauri-driver --version 2.2.0
# Код выхода 1 при ошибке.
param([switch]$NoBuild)
$ErrorActionPreference = 'Continue'
Set-Location (Join-Path $PSScriptRoot '..')
$root = Get-Location
# Закреплённая версия tauri-driver (менять вместе с tests\e2e\README.md).
$tauriDriverVersion = '2.2.0'

function Stop-E2E([string]$Message) {
    Write-Host "!!! УПАЛО: $Message" -ForegroundColor Red
    exit 1
}

# --- 1. Версия WebView2 (Evergreen Runtime): машинная установка, затем пользовательская.
$wv2Key = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$wv2Version = $null
foreach ($k in "HKLM:\SOFTWARE\WOW6432Node\$wv2Key", "HKLM:\SOFTWARE\$wv2Key", "HKCU:\Software\$wv2Key") {
    $pv = (Get-ItemProperty -Path $k -Name pv -ErrorAction SilentlyContinue).pv
    if ($pv -and $pv -ne '0.0.0.0') { $wv2Version = $pv; break }
}
if (-not $wv2Version) { Stop-E2E 'WebView2 Runtime не найден в реестре' }
Write-Host "=== WebView2 $wv2Version"

# Архитектура ОС, а не процесса: 32-битный PowerShell на 64-битной Windows видит x86 в
# PROCESSOR_ARCHITECTURE, а настоящую — в PROCESSOR_ARCHITEW6432.
$osArch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
$arch = switch ($osArch) { 'ARM64' { 'arm64' } 'x86' { 'win32' } default { 'win64' } }
$driverDir = Join-Path $root "target\e2e\msedgedriver-$wv2Version-$arch"
$driverExe = Join-Path $driverDir 'msedgedriver.exe'

# Подпись: действительна, подписант Microsoft Corporation, издатель — Microsoft (Windows) Code
# Signing PCA, корень цепочки — Microsoft Root Certificate Authority. На 12.12.2026 у
# msedgedriver 158: издатель «Microsoft Windows Code Signing PCA 2024», корень
# «Microsoft Root Certificate Authority 2010».
function Test-Driver([string]$Path) {
    $sig = Get-AuthenticodeSignature -FilePath $Path
    $cert = $sig.SignerCertificate
    $subject = if ($cert) { $cert.Subject } else { '' }
    $issuer = if ($cert) { $cert.Issuer } else { '' }
    $rootSubject = ''
    if ($cert) {
        $chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
        if ($chain.Build($cert)) {
            $rootSubject = $chain.ChainElements[$chain.ChainElements.Count - 1].Certificate.Subject
        }
    }
    $ver = (Get-Item -LiteralPath $Path).VersionInfo.ProductVersion
    Write-Host "  подпись: $($sig.Status); подписант: $subject"
    Write-Host "  издатель: $issuer; корень: $rootSubject; версия: $ver"
    return ($sig.Status -eq 'Valid' -and
        $subject -match '(^|,\s*)CN=Microsoft Corporation(,|$)' -and
        $issuer -match '^CN=Microsoft (Windows )?Code Signing PCA( \d{4})?, O=Microsoft Corporation(,|$)' -and
        $rootSubject -match '^CN=Microsoft Root Certificate Authority( \d{4})?, O=Microsoft Corporation(,|$)' -and
        $ver -eq $wv2Version)
}

if (-not (Test-Path $driverExe)) {
    Write-Host "=== скачивание msedgedriver $wv2Version ($arch)"
    $tmp = Join-Path $root "target\e2e\download-$PID"
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    $zip = Join-Path $tmp 'edgedriver.zip'
    $url = "https://msedgedriver.microsoft.com/$wv2Version/edgedriver_$arch.zip"
    try {
        $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing -ErrorAction Stop
        Expand-Archive -LiteralPath $zip -DestinationPath $tmp -Force -ErrorAction Stop
    } catch {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
        Stop-E2E "не удалось скачать $url : $_"
    }
    $got = Join-Path $tmp 'msedgedriver.exe'
    if (-not (Test-Path $got) -or -not (Test-Driver $got)) {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
        Stop-E2E 'msedgedriver: нет файла, подпись или цепочка не Microsoft, либо версия не совпадает с WebView2'
    }
    New-Item -ItemType Directory -Force -Path $driverDir | Out-Null
    Move-Item -LiteralPath $got -Destination $driverExe -Force
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
} else {
    Write-Host "=== msedgedriver из кэша: $driverExe"
    if (-not (Test-Driver $driverExe)) { Stop-E2E "msedgedriver в кэше не прошёл проверку — удалите $driverDir" }
}

# --- tauri-driver
$tauriDriver = (Get-Command tauri-driver -ErrorAction SilentlyContinue).Source
$tauriDriverInstall = "cargo install --locked tauri-driver --version $tauriDriverVersion"
if (-not $tauriDriver) { Stop-E2E "tauri-driver не найден в PATH: $tauriDriverInstall" }
# `tauri-driver --version` нет (2.2.0) — версию берём из учёта cargo install.
$crates2 = Join-Path $(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }) '.crates2.json'
$installed = $null
if (Test-Path $crates2) {
    $installs = (Get-Content -Raw -LiteralPath $crates2 | ConvertFrom-Json).installs
    foreach ($p in $installs.PSObject.Properties) {
        if ($p.Name -match '^tauri-driver (\S+) ') { $installed = $Matches[1] }
    }
}
Write-Host "=== tauri-driver $installed`: $tauriDriver"
if ($installed -ne $tauriDriverVersion) {
    Stop-E2E "нужен tauri-driver $tauriDriverVersion, установлен: $(if ($installed) { $installed } else { 'неизвестно' }). $tauriDriverInstall"
}

# --- 2. Сборка приложения
if (-not $NoBuild) {
    Write-Host '=== pnpm install (ui)'
    pnpm -C ui install --frozen-lockfile
    if ($LASTEXITCODE -ne 0) { Stop-E2E 'pnpm install (ui)' }
    Write-Host '=== pnpm tauri build --debug --no-bundle'
    # '--' в кавычках, иначе PowerShell съедает его при вызове pnpm.ps1 (как в bundle-windows.ps1).
    pnpm -C ui tauri build --debug --no-bundle '--' '--locked'
    if ($LASTEXITCODE -ne 0) { Stop-E2E 'pnpm tauri build --debug' }
}
$app = Join-Path $root 'target\debug\redakcia.exe'
if (-not (Test-Path $app)) { Stop-E2E "нет приложения $app" }

# --- 3. Тесты
Write-Host '=== pnpm install (tests\e2e)'
pnpm -C tests/e2e install --frozen-lockfile
if ($LASTEXITCODE -ne 0) { Stop-E2E 'pnpm install (tests\e2e)' }

Write-Host '=== E2E'
$env:E2E_APP = $app
$env:E2E_NATIVE_DRIVER = $driverExe
$env:E2E_TAURI_DRIVER = $tauriDriver
# Начало прогона: после тестов завершаются только экземпляры приложения, запущенные позже.
$t0 = Get-Date
pnpm -C tests/e2e test
$code = $LASTEXITCODE
# Страховка: драйверы и приложение не должны остаться висеть после прогона. Приложение —
# только по точному пути и запущенное после $t0: `pnpm tauri dev`, открытый раньше, не трогаем.
Get-Process -Name msedgedriver, tauri-driver -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -in @($driverExe, $tauriDriver) } | Stop-Process -Force -ErrorAction SilentlyContinue
$leftover = @(Get-Process -Name redakcia -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $app -and $_.StartTime -gt $t0 })
if ($leftover.Count -gt 0) {
    Write-Host "  завершаю оставшиеся экземпляры приложения: $($leftover.Id -join ', ')"
    $leftover | Stop-Process -Force -ErrorAction SilentlyContinue
}
if ($code -ne 0) { Stop-E2E 'E2E-тесты' }
Write-Host ''
Write-Host 'E2E ПРОЙДЕН' -ForegroundColor Green
exit 0
