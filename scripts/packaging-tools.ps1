# Gets the tools that scripts/package.ps1 needs, if they are missing:
# cargo-about, which lists the licenses, and Inno Setup 6, which makes the
# installer. GitHub's Windows machines usually have Inno Setup already.

$ErrorActionPreference = "Stop"

if (-not (Get-Command cargo-about -ErrorAction SilentlyContinue)) {
    cargo install cargo-about --version 0.9.3 --locked --features cli
    if ($LASTEXITCODE -ne 0) { throw "cargo-about could not be installed" }
}

$compiler = Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"
if (-not (Test-Path $compiler)) {
    choco install innosetup --no-progress -y
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup could not be installed" }
}
