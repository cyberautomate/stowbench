# Starts the release build, opens a model, makes the app write a crash report,
# and fails if the app touched the network at any time. Windows itself does the
# watching: its firewall writes down every connection and every opened port, and
# its name service writes down every address that is looked up.
#
# Run from the project folder as an administrator. It turns on two Windows logs
# and turns them off again.

$ErrorActionPreference = "Stop"

# "Filtering Platform Connection". The number is the same in every language.
$connections = "{0CCE9226-69AE-11D9-BED3-505054503030}"
$names = "Microsoft-Windows-DNS-Client/Operational"
$reports = "$env:APPDATA\StowBench\data\crash-reports"
$watched = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()

# Everything a program did on the network since the start of this script.
function Get-NetworkUse([System.Diagnostics.Process]$program) {
    # 5150 to 5159: connections and ports, allowed or blocked.
    Get-WinEvent -FilterHashtable @{ LogName = "Security"; Id = 5150..5159; StartTime = $start } -ErrorAction SilentlyContinue |
        Where-Object { ([xml]$_.ToXml()).Event.EventData.Data.Where({ $_.Name -in "ProcessID", "ProcessId" }).'#text' -eq "$($program.Id)" } |
        ForEach-Object { "event $($_.Id): " + (($_.Message -split "`r?`n" | Where-Object { $_ -match "\S" } | ForEach-Object { $_.Trim() }) -join " | ") }
    Get-WinEvent -FilterHashtable @{ LogName = $names; StartTime = $start } -ErrorAction SilentlyContinue |
        Where-Object ProcessId -eq $program.Id |
        ForEach-Object { "name lookup: " + ($_.Message -split "`r?`n")[0] }
}

function Start-App([string[]]$options) {
    $app = Start-Process "target/release/stowbench.exe" -ArgumentList $options -PassThru
    # Keeps the exit code and the number available after the app has stopped.
    $null = $app.Handle
    $watched.Add($app)
    $app
}

auditpol /set /subcategory:$connections /success:enable /failure:enable | Out-Null
if ($LASTEXITCODE) { throw "Run this as an administrator" }
wevtutil set-log $names /enabled:true /quiet:true
$start = Get-Date
try {
    # First a program that does go online, to show that the watching works.
    $control = Start-Process curl.exe -ArgumentList "--silent", "--max-time", "20", "--output", "NUL", "https://github.com" -PassThru -NoNewWindow
    $null = $control.Handle
    $control.WaitForExit()

    $sample = Resolve-Path "samples/problems.stl"
    $app = Start-App "`"$sample`""
    foreach ($attempt in 1..60) {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
        if ($app.HasExited) { throw "StowBench stopped with code $($app.ExitCode)" }
        if ($app.MainWindowTitle -like "problems.stl*") { break }
    }
    if ($app.MainWindowTitle -notlike "problems.stl*") { throw "The model did not open" }
    # Long enough for anything that waits before it connects.
    Start-Sleep -Seconds 20
    # Close it the way a person does, so that the settings are saved too.
    $null = $app.CloseMainWindow()
    if (-not $app.WaitForExit(10000)) { throw "StowBench did not close" }
    if ($app.ExitCode) { throw "StowBench closed with code $($app.ExitCode)" }
    if (Test-Path "$reports\crash-*.txt") { throw "There is a crash report, but nothing should have crashed yet" }

    $app = Start-App "--crash-test", "`"$sample`""
    foreach ($attempt in 1..60) {
        Start-Sleep -Milliseconds 500
        $report = Get-ChildItem "$reports\crash-*.txt" -ErrorAction SilentlyContinue
        if ($report) { break }
    }
    if (-not $report) { throw "The crash did not leave a report" }
    # The app now shows where the report is, and waits for the person.
    Start-Sleep -Seconds 3
    $app.Refresh()
    if ($app.HasExited) { throw "StowBench closed without saying where the report is" }
    $app.Kill()
    $app.WaitForExit()
    $text = Get-Content $report -Raw
    Write-Host $text
    if ($text -like "*problems*") { throw "The crash report has the name of the model in it" }

    # The logs can be a little behind.
    Start-Sleep -Seconds 5
    $seen = @(Get-NetworkUse $control)
    if (-not ($seen -like "event*") -or -not ($seen -like "name lookup*")) {
        throw "The watching does not work. It should have seen curl go online, but saw only: $seen"
    }
    Write-Host "As a test, curl went online, and $($seen.Count) traces of that were seen"
    $used = @($watched | ForEach-Object { Get-NetworkUse $_ })
    if ($used) { throw "StowBench used the network:`n$($used -join "`n")" }
    Write-Host "StowBench did not use the network"
}
finally {
    $watched | Where-Object { -not $_.HasExited } | ForEach-Object { $_.Kill() }
    auditpol /set /subcategory:$connections /success:disable /failure:disable | Out-Null
    wevtutil set-log $names /enabled:false /quiet:true
}
