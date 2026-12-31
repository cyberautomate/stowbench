# Starts the release build with a sample model, checks that the window says the
# model is open and that the model can be seen, and saves a picture of the
# screen. Run from the project folder. -Program names another copy of the app,
# such as an installed one, and -Shot where the picture goes.

param(
    [string]$Program = "target/release/stowbench.exe",
    [string]$Shot = "smoke-test.png"
)

$ErrorActionPreference = "Stop"

$sample = Resolve-Path "samples/knot.stl"
$app = Start-Process $Program -ArgumentList "`"$sample`"" -PassThru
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
    $picture.Save((Join-Path $PWD $Shot))

    if ($title -notlike "knot.stl*") { throw "The model did not open. The window title was '$title'" }
    $app.Refresh()
    if ($app.HasExited) { throw "StowBench stopped with code $($app.ExitCode)" }

    # The model is a strong blue that covers a good part of the window. Look only
    # inside the window, because the Windows desktop can be blue too.
    Add-Type -Namespace StowBench -Name Window -MemberDefinition @"
[StructLayout(LayoutKind.Sequential)] public struct Edges { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Edges edges);
"@
    $edges = New-Object StowBench.Window+Edges
    if (-not [StowBench.Window]::GetWindowRect($app.MainWindowHandle, [ref]$edges)) { throw "The window has no position" }
    $right = [math]::Min($edges.Right, $picture.Width)
    $bottom = [math]::Min($edges.Bottom, $picture.Height)
    # Looking at every fourth dot in each direction is enough to find it.
    $seen = 0
    $blue = 0
    for ($x = [math]::Max($edges.Left, 0); $x -lt $right; $x += 4) {
        for ($y = [math]::Max($edges.Top, 0); $y -lt $bottom; $y += 4) {
            $dot = $picture.GetPixel($x, $y)
            $seen++
            # The blue of the model, at any brightness: more blue than green,
            # and more green than red, in roughly fixed proportions.
            if ($dot.B -gt 60 -and $dot.G -gt 0.6 * $dot.B -and $dot.G -lt 0.8 * $dot.B -and
                $dot.R -gt 0.3 * $dot.B -and $dot.R -lt 0.5 * $dot.B) { $blue++ }
        }
    }
    $share = [math]::Round(100 * $blue / $seen, 1)
    Write-Host "The model covers $share% of the window"
    if ($share -lt 2) { throw "The window opened, but the model cannot be seen in it" }

    Write-Host "The model opened. The window title is '$title'"
}
finally {
    # Wait until it has gone, so that its folder can be removed straight away.
    if (-not $app.HasExited) { $app.Kill(); $app.WaitForExit(10000) | Out-Null }
}
