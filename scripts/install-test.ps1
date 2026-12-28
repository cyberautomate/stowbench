# Installs StowBench from the installer in the dist folder, starts it with a
# sample model, and uninstalls it. Checks that the app, its Start menu entry and
# its entry in Apps are added and then removed, and that a model and the
# settings folder are left alone. Then does the same with the portable zip.
# Run from the project folder after scripts/package.ps1.

$ErrorActionPreference = "Stop"

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$setup = Resolve-Path "dist/StowBench-$version-setup.exe"
$folder = Join-Path $env:LOCALAPPDATA "Programs\StowBench"
$program = Join-Path $folder "stowbench.exe"
$shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\StowBench.lnk"
$entry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{52CD2593-138E-4C9D-9B0F-6F15BE732D7D}_is1"

# Something of the person's own, which uninstalling must not touch.
$model = Join-Path ([Environment]::GetFolderPath("MyDocuments")) "StowBench install test.stl"
Copy-Item samples/knot.stl $model
# Settings are written when the app closes, which the test doesn't wait for.
# A file of its own stands in for them.
$settings = Join-Path $env:APPDATA "StowBench\install-test.txt"
New-Item -ItemType Directory -Force -Path (Split-Path $settings) | Out-Null
Set-Content -Path $settings -Value "Stands in for the settings"

function Wait-For($process) {
    if (-not $process.WaitForExit(120000)) { throw "$($process.StartInfo.FileName) did not finish" }
    if ($process.ExitCode -ne 0) { throw "$($process.StartInfo.FileName) stopped with code $($process.ExitCode)" }
}

Write-Host "Installing"
Wait-For (Start-Process $setup -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru)
foreach ($path in $program, $shortcut, (Join-Path $folder "licenses.html"), (Join-Path $folder "LICENSE.txt")) {
    if (-not (Test-Path $path)) { throw "Not installed: $path" }
}
$installed = Get-ItemProperty $entry
if ($installed.DisplayVersion -ne $version) { throw "Apps lists version '$($installed.DisplayVersion)'" }
Write-Host "Installed in $folder, listed in Apps as $($installed.DisplayName) $($installed.DisplayVersion)"

./scripts/smoke-test.ps1 -Program $program -Picture "install-test.png"

Write-Host "Uninstalling"
$uninstaller = Join-Path $folder "unins000.exe"
Wait-For (Start-Process $uninstaller -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -PassThru)
# The uninstaller hands over to a copy of itself, which removes the folder.
foreach ($attempt in 1..60) {
    if (-not (Test-Path $folder)) { break }
    Start-Sleep -Milliseconds 500
}
foreach ($path in $folder, $shortcut, $entry) {
    if (Test-Path $path) { throw "Left behind after uninstalling: $path" }
}
if (-not (Test-Path $model)) { throw "Uninstalling removed a model: $model" }
if (-not (Test-Path $settings)) { throw "Uninstalling removed the settings: $settings" }
Remove-Item $model, $settings
Write-Host "Uninstalled. The model and the settings are still there."

Write-Host "Trying the portable zip"
$portable = Join-Path $env:TEMP "StowBench portable test"
if (Test-Path $portable) { Remove-Item $portable -Recurse -Force }
Expand-Archive -Path "dist/StowBench-$version-portable.zip" -DestinationPath $portable
./scripts/smoke-test.ps1 -Program (Join-Path $portable "StowBench\stowbench.exe") -Picture "portable-test.png"
Remove-Item $portable -Recurse -Force
Write-Host "The installer and the portable zip work"
