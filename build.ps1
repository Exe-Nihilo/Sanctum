# Builds while the program is running. Windows locks the file of a running
# program, but it can be renamed. The running shell notices its new build and
# restarts itself within a few seconds; the others use it when opened again.
#
#   -All   also builds the programs next to this folder that use its libraries
param([switch]$All)
$ErrorActionPreference = 'Stop'
$name = (Split-Path $PSScriptRoot -Leaf).ToLower()
$dir = Join-Path $PSScriptRoot 'target\release'
$exe = Join-Path $dir "$name.exe"
# Leftovers of earlier builds that nothing uses any more.
Get-ChildItem $dir -Filter "$name-old*.exe" -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName } catch {} }
$old = $null
if (Test-Path $exe) {
    $old = Join-Path $dir "$name-old-$([DateTime]::Now.ToString('HHmmss')).exe"
    Move-Item $exe $old
}
$ErrorActionPreference = 'Continue'
& (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe') build --release --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
$ok = $LASTEXITCODE -eq 0
# A failed build leaves everything as it was.
if ($old -and -not (Test-Path $exe)) { Move-Item $old $exe }
if (-not $ok) { Write-Host "$name could not be built. The version from before stays."; exit 1 }
Write-Host "$name is built."
if ($All) {
    foreach ($other in 'Satchel', 'Script') {
        $script = Join-Path (Split-Path $PSScriptRoot) "$other\build.ps1"
        if (Test-Path $script) { & $script }
    }
}
