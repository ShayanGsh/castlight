<#
.SYNOPSIS
  Run one fresh, standalone OpenCode worker on a brief.
.DESCRIPTION
  Always uses opencode-go/deepseek-v4.1-flash. Never continues a previous session.
  Full output goes to .workers/<name>.log; only the tail (the worker's report) is printed.
.EXAMPLE
  ./tools/worker.ps1 -Name fix-deprecation -BriefFile .workers/fix-deprecation.md
#>
param(
    [Parameter(Mandatory)] [string] $Name,
    [Parameter(Mandatory)] [string] $BriefFile,
    [int] $TailLines = 25
)
$ErrorActionPreference = 'Stop'
$Model = 'opencode-go/deepseek-v4.1-flash'   # the ONLY allowed model
$Root = Split-Path $PSScriptRoot -Parent
$OpenCode = 'D:\dev\opencode\opencode.exe'

$env:RUSTUP_HOME = 'D:\dev\rust\rustup'
$env:CARGO_HOME = 'D:\dev\rust\cargo'
$env:Path = "D:\dev\rust\cargo\bin;D:\dev\mingw64\bin;D:\dev\opencode;$env:Path"

# Stay out of the way of games: fewer parallel compile jobs and below-normal
# priority. Child processes inherit a below-normal priority class. Tool commands
# run inside the shared `opencode serve` process, so lower that one too.
$env:CARGO_BUILD_JOBS = '6'
try { (Get-Process -Id $PID).PriorityClass = 'BelowNormal' } catch {}
Get-Process opencode -ErrorAction SilentlyContinue | ForEach-Object { try { $_.PriorityClass = 'BelowNormal' } catch {} }

$logDir = Join-Path $Root '.workers'
New-Item -ItemType Directory -Force $logDir | Out-Null
$log = Join-Path $logDir "$Name.log"
$brief = Get-Content -Raw (Resolve-Path $BriefFile)

Push-Location $Root
try {
    $start = Get-Date
    # Windows PowerShell turns native stderr into errors; never let that kill the worker.
    $ErrorActionPreference = 'Continue'
    & $OpenCode run -m $Model $brief 2>&1 |
        ForEach-Object { "$_" -replace '\x1B\[[0-9;?]*[A-Za-z]', '' } |
        Set-Content -Path $log -Encoding utf8
    $code = $LASTEXITCODE
    $mins = [math]::Round(((Get-Date) - $start).TotalMinutes, 1)
    "=== worker '$Name' exit=$code time=${mins}m log=.workers/$Name.log ==="
    Get-Content $log -Tail $TailLines
} finally {
    Pop-Location
}
