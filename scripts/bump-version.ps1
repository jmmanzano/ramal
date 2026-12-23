$ErrorActionPreference = 'Stop'
if (Get-Command py -ErrorAction SilentlyContinue) {
    & py -3 (Join-Path $PSScriptRoot 'bump-version.py') @args
} else {
    & python (Join-Path $PSScriptRoot 'bump-version.py') @args
}
exit $LASTEXITCODE
