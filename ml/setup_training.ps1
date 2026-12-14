# AI-DRAFT: script written by an AI assistant. Review and understand it before use (rule A3.3).
<#
.SYNOPSIS
  Sets up the ParkSense ML folder on a training computer and checks that it works.

.DESCRIPTION
  Run it through setup_training.bat (double click) or from PowerShell inside ml/:
    powershell -ExecutionPolicy Bypass -File setup_training.ps1 [-Train] [-SisFallZip PATH]

  What it does, in order (each step prints OK or FAIL):
    1. checks Python 3.12 or newer;
    2. creates .venv and installs the packages (pip, from the internet);
    3. downloads the Kaggle FoG data from Zenodo (about 1 GB) and unpacks it;
    4. unpacks the SisFall archive if you pass -SisFallZip (it has to be downloaded by hand);
    5. runs the project tests and counts the data, and compares the counts with the laptop;
    6. writes ml/runs/environment.txt (versions) and ml/runs/setup_log.txt (everything printed).
  It never touches git and writes only inside ml/. It deletes nothing except a downloaded FoG archive that fails the MD5 check (download_fog.py does that).

  Switches: -Train also installs the 'train' extra (torch; see the warning printed in step 2),
  -SkipInstall and -SkipDownload skip steps 2-4 (for a re-check).
#>
param(
    [switch]$Train,
    [switch]$SkipInstall,
    [switch]$SkipDownload,
    [string]$SisFallZip = ""
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Set-Location -LiteralPath $PSScriptRoot

# Numbers measured on the development laptop on 2026-12-14 (see docs/research/dataset-inventory.md).
$ExpectedFogLines = @(
    "== tdcsfog: 62 subjects, 833 files",
    "== defog: 38 subjects, 91 files"
)
$ExpectedSisFallSha = "8a11930f6f0533a6ecda31f35a90d23de674686b7d6e5bc5deba8132e3817b04"
$ExpectedSisFallTrials = 4505

New-Item -ItemType Directory -Force -Path "runs" | Out-Null
$LogPath = Join-Path $PSScriptRoot "runs\setup_log.txt"
Start-Transcript -Path $LogPath -Force | Out-Null

$Failures = New-Object System.Collections.Generic.List[string]

function Write-Step($text) { Write-Host ""; Write-Host "=== $text" -ForegroundColor Cyan }
function Write-Ok($text) { Write-Host "OK   $text" -ForegroundColor Green }
function Write-Fail($text) { Write-Host "FAIL $text" -ForegroundColor Red; $Failures.Add($text) }

function Invoke-Native {
    # Run an external program; throw if its exit code is not 0. Output goes to the screen and the log.
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "'$Exe $($Arguments -join ' ')' exited with code $LASTEXITCODE" }
}

function Find-Python {
    # Returns @{ Exe = ...; Args = ... } for the first Python 3.12+ found, else $null.
    $candidates = @(
        @{ Exe = "py"; Args = @("-3.12") },
        @{ Exe = "python"; Args = @() },
        @{ Exe = "python3"; Args = @() }
    )
    foreach ($c in $candidates) {
        if (-not (Get-Command $c.Exe -ErrorAction SilentlyContinue)) { continue }
        try {
            & $c.Exe @($c.Args) -c "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)" 2>$null
            if ($LASTEXITCODE -eq 0) { return $c }
        } catch { continue }
    }
    return $null
}

try {
    Write-Step "1/6 Python"
    $py = Find-Python
    if ($null -eq $py) {
        Write-Fail "Python 3.12 или новее не найден. Установите его с python.org (галочка 'Add python.exe to PATH'), закройте окно и запустите скрипт снова."
        throw "no python"
    }
    $pyExe = $py.Exe; $pyArgs = @($py.Args)
    & $pyExe @pyArgs --version
    Write-Ok "Python найден"

    $venvPy = Join-Path $PSScriptRoot ".venv\Scripts\python.exe"

    if (-not $SkipInstall) {
        Write-Step "2/6 Окружение и пакеты"
        if (-not (Test-Path $venvPy)) {
            Invoke-Native $pyExe ($pyArgs + @("-m", "venv", ".venv"))
        }
        Invoke-Native $venvPy @("-m", "pip", "install", "-e", ".[dev]")
        if ($Train) {
            Write-Host "ВНИМАНИЕ: torch ставится стандартной командой pip. На Windows это обычно версия без видеокарты." -ForegroundColor Yellow
            Write-Host "Для видеокарты ставьте torch по инструкции на pytorch.org (это решает команда)." -ForegroundColor Yellow
            Invoke-Native $venvPy @("-m", "pip", "install", "-e", ".[train]")
        }
        Write-Ok "пакеты установлены"
    } else {
        Write-Step "2/6 Окружение: пропущено (-SkipInstall)"
    }
    if (-not (Test-Path $venvPy)) { Write-Fail ".venv не найден: запустите без -SkipInstall"; throw "no venv" }

    if (-not $SkipDownload) {
        Write-Step "3/6 Данные Kaggle FoG (около 1 ГБ, это может занять время)"
        Invoke-Native $venvPy @("data/download_fog.py")
        $unpacked = "data/raw/competition/Competition Dataset/train"
        if (-not (Test-Path $unpacked)) {
            Write-Host "Распаковка..."
            Invoke-Native $venvPy @("-m", "zipfile", "-e", "data/raw/Competition Dataset.zip", "data/raw/competition")
        }
        Write-Ok "данные FoG на месте"
    } else {
        Write-Step "3/6 Данные FoG: пропущено (-SkipDownload)"
    }

    Write-Step "4/6 Данные SisFall"
    if ($SisFallZip -ne "" -and -not $SkipDownload) {
        Invoke-Native $venvPy @("data/prepare_sisfall.py", $SisFallZip)
    } elseif ($SisFallZip -eq "") {
        Write-Host "Архив SisFall не указан: шаг пропущен. Скачайте его (ссылка в docs/research/licenses.md) и запустите с -SisFallZip ПУТЬ."
    }

    Write-Step "5/6 Проверки"
    & $venvPy -m pytest -q
    if ($LASTEXITCODE -eq 0) { Write-Ok "тесты проекта прошли" } else { Write-Fail "тесты проекта упали (код $LASTEXITCODE)" }

    $fogRoot = "data/raw/competition/Competition Dataset"
    if (Test-Path $fogRoot) {
        $inventory = (& $venvPy data/inventory_fog.py | Out-String)
        foreach ($line in $ExpectedFogLines) {
            if ($inventory.Contains($line)) { Write-Ok "данные FoG совпадают с ноутбуком: $line" }
            else { Write-Fail "данные FoG отличаются от ноутбука, ожидалось: $line" }
        }
    } else {
        Write-Fail "данные FoG не найдены в $fogRoot"
    }

    if (Test-Path "data/raw/sisfall/SisFall_dataset") {
        $n = @(Get-ChildItem "data/raw/sisfall/SisFall_dataset" -Recurse -Filter "*_R*.txt").Count
        if ($n -eq $ExpectedSisFallTrials) { Write-Ok "SisFall: $n файлов, как на ноутбуке" }
        else { Write-Fail "SisFall: $n файлов, на ноутбуке было $ExpectedSisFallTrials" }
    } else {
        Write-Host "SisFall не распакован: проверка пропущена."
    }
    if ($SisFallZip -ne "" -and (Test-Path $SisFallZip)) {
        $sha = (& $venvPy -c "import sys; sys.path.insert(0, 'src'); from pathlib import Path; from sisfall_archive import sha256_of; print(sha256_of(Path(sys.argv[1])))" $SisFallZip | Out-String).Trim()
        if ($sha -eq $ExpectedSisFallSha) { Write-Ok "SHA-256 архива SisFall совпадает с ноутбуком" }
        else { Write-Fail "SHA-256 архива SisFall другой ($sha): это другая копия данных" }
    }

    Write-Step "6/6 Запись версий"
    $envFile = Join-Path $PSScriptRoot "runs\environment.txt"
    $lines = @("date: $(Get-Date -Format s)", "python: $(& $venvPy --version 2>&1)", "pip freeze:")
    $lines += (& $venvPy -m pip freeze)
    Set-Content -LiteralPath $envFile -Value $lines -Encoding UTF8
    Write-Ok "версии записаны в runs/environment.txt"
}
catch {
    if ($Failures.Count -eq 0) { Write-Fail $_.Exception.Message }
}
finally {
    Write-Host ""
    if ($Failures.Count -eq 0) {
        Write-Host "ИТОГ: всё в порядке." -ForegroundColor Green
    } else {
        Write-Host "ИТОГ: есть проблемы ($($Failures.Count)):" -ForegroundColor Red
        $Failures | ForEach-Object { Write-Host " - $_" -ForegroundColor Red }
    }
    Write-Host "Отправьте команде файл: $LogPath"
    Stop-Transcript | Out-Null
}
if ($Failures.Count -gt 0) { exit 1 }
