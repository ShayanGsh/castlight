<#
.SYNOPSIS
  Run a command in the Linux build container, with this repo mounted at /src.
.DESCRIPTION
  Builds tools/linux/Dockerfile once (tag castlight-linux-dev), then runs each
  command with named volumes for the cargo registry (/cargo) and Linux build
  output (/target), so Linux artifacts never land in the Windows target/ folder.
.EXAMPLE
  ./tools/linux.ps1 cargo clippy -p castlight-core -p castlight-cli --all-targets -- -D warnings
#>
param()
$ErrorActionPreference = 'Stop'
# Raw arguments, so cargo flags like `-p` are not mistaken for PowerShell
# common parameters (`-PipelineVariable`). PowerShell also drops a bare `--`
# before a script runs, but cargo needs it for rustc flags; restore it from the
# raw invocation line.
$Arguments = @($args)
$line = $MyInvocation.Line
if ($line) {
    $parseErrors = @()
    $tokens = [System.Management.Automation.PSParser]::Tokenize($line, [ref]$parseErrors)
    $position = 0
    $first = $true
    foreach ($token in $tokens) {
        if ($token.Type -eq 'Operator' -and $token.Content -eq '--') {
            $position = [Math]::Min($position, $Arguments.Count)
            $before = if ($position -gt 0) { @($Arguments[0..($position - 1)]) } else { @() }
            $after = if ($position -lt $Arguments.Count) { @($Arguments[$position..($Arguments.Count - 1)]) } else { @() }
            $Arguments = @($before + '--' + $after)
            break
        }
        if (-not $first -and $token.Type -in 'CommandArgument', 'CommandParameter') {
            $position++
        }
        $first = $false
    }
}
$Root = Split-Path $PSScriptRoot -Parent
$Image = 'castlight-linux-dev'
$Dockerfile = Join-Path $PSScriptRoot 'linux\Dockerfile'

if (-not $Arguments -or $Arguments.Count -eq 0) {
    Write-Host 'usage: ./tools/linux.ps1 <command> [args...]'
    Write-Host 'example: ./tools/linux.ps1 cargo test -p castlight-core -p castlight-cli'
    exit 2
}

# Stay out of the way of games, like tools/worker.ps1.
try { (Get-Process -Id $PID).PriorityClass = 'BelowNormal' } catch {}

& podman image exists $Image 2>$null
if ($LASTEXITCODE -ne 0) {
    Write-Host "building $Image (first run only)..."
    & podman build -t $Image -f $Dockerfile (Split-Path $Dockerfile -Parent)
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

& podman run --rm `
    -v "${Root}:/src" `
    -v 'castlight-linux-cargo:/cargo' `
    -v 'castlight-linux-target:/target' `
    -e 'CARGO_HOME=/cargo' `
    -e 'CARGO_TARGET_DIR=/target' `
    -e 'CARGO_BUILD_JOBS=6' `
    -w '/src' `
    $Image @Arguments
exit $LASTEXITCODE
