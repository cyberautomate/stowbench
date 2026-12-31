# Makes what a release offers, in the dist folder: an installer, a portable zip,
# the licenses of every library that StowBench includes, and checksums. Run
# from the project folder after `cargo build --locked --release`. Needs
# cargo-about and Inno Setup 6; see docs/release.md.

$ErrorActionPreference = "Stop"

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "Packaging StowBench $version"

$dist = Join-Path $PWD "dist"
$folder = Join-Path $dist "StowBench"
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $folder "samples") | Out-Null

Copy-Item target/release/stowbench.exe $folder
Copy-Item LICENSE (Join-Path $folder "LICENSE.txt")
Copy-Item samples/*.stl (Join-Path $folder "samples")
Copy-Item installer/README.txt $folder
cargo about generate --locked --fail about.hbs -o (Join-Path $folder "licenses.html")
if ($LASTEXITCODE -ne 0) { throw "The list of licenses could not be made" }

# The portable zip holds the same folder.
$zip = Join-Path $dist "StowBench-$version-portable.zip"
Compress-Archive -Path $folder -DestinationPath $zip

$compiler = Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"
if (-not (Test-Path $compiler)) { throw "Inno Setup 6 is not installed: $compiler" }
& $compiler /Qp "/DVersion=$version" installer/stowbench.iss
if ($LASTEXITCODE -ne 0) { throw "The installer could not be made" }

# The checksums, in the form that sha256sum reads.
$files = Get-ChildItem $dist -File | Where-Object Name -ne "SHA256SUMS.txt"
$lines = foreach ($file in $files) {
    $hash = (Get-FileHash $file.FullName -Algorithm SHA256).Hash.ToLower()
    "$hash  $($file.Name)"
}
Set-Content -Path (Join-Path $dist "SHA256SUMS.txt") -Value $lines -Encoding ascii
Get-Content (Join-Path $dist "SHA256SUMS.txt")
