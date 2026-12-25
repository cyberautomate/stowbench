# Runs both speed tests and prints the results. The first measures the engine,
# and fails if a job takes longer than promised. The second starts the app and
# turns a large model. That one has no limit here, because the computers that
# run these checks have no graphics card.
#
# Run from the project folder, after building the release version.

$ErrorActionPreference = "Stop"

$engine = cargo bench --locked --quiet --package stowbench-engine --bench speed -- --limits
$engineCode = $LASTEXITCODE

$file = "speed-test.txt"
$app = Start-Process "target/release/stowbench.exe" -ArgumentList "--speed-test" -RedirectStandardOutput $file -PassThru
try {
    $window = ""
    foreach ($attempt in 1..240) {
        Start-Sleep -Milliseconds 500
        if ($app.HasExited) { throw "StowBench stopped with code $($app.ExitCode)" }
        $window = Get-Content $file -Raw
        if ($window -match "Graphics:") { break }
    }
    if ($window -notmatch "Graphics:") { throw "The speed test in the window did not finish" }
}
finally {
    if (-not $app.HasExited) { $app.Kill() }
}

$results = "## Speed`n`n$($engine -join "`n")`n`nIn the window, drawn without a graphics card:`n`n``````text`n$($window.Trim())`n``````"
Write-Host $results
if ($env:GITHUB_STEP_SUMMARY) { $results | Add-Content $env:GITHUB_STEP_SUMMARY }
if ($engineCode) { throw "Something took longer than promised" }
