# Starts the release build with a sample model, checks that the window says the
# model is open, and saves a picture of the screen. Run from the project folder.

$ErrorActionPreference = "Stop"

$sample = Resolve-Path "samples/knot.stl"
$app = Start-Process "target/release/stowbench.exe" -ArgumentList "`"$sample`"" -PassThru
try {
    $title = ""
    foreach ($attempt in 1..60) {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
        if ($app.HasExited) { throw "StowBench stopped with code $($app.ExitCode)" }
        $title = $app.MainWindowTitle
        if ($title -like "knot.stl*") { break }
    }
    # Give the model time to appear before taking the picture.
    Start-Sleep -Seconds 2

    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
    $graphics = [System.Drawing.Graphics]::FromImage($picture)
    $graphics.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
    $picture.Save("$PWD/smoke-test.png")

    if ($title -notlike "knot.stl*") { throw "The model did not open. The window title was '$title'" }
    $app.Refresh()
    if ($app.HasExited) { throw "StowBench stopped with code $($app.ExitCode)" }
    Write-Host "The model opened. The window title is '$title'"
}
finally {
    if (-not $app.HasExited) { $app.Kill() }
}
