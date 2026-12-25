# Installs Multidock, starts it, uninstalls it, and checks that account data stays.
# Usage: packaging/test.ps1 <setup.exe>
# Changes the computer it runs on, so use it only on a throwaway one.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = "Stop"

$folder = "$env:LOCALAPPDATA\Multidock"
$data = "$env:LOCALAPPDATA\multidock-data"
$shots = if ($env:SHOTS) { $env:SHOTS } else { $env:TEMP }
New-Item -ItemType Directory -Force $shots | Out-Null
if (Test-Path $data) { throw "$data already exists, so this isn't a throwaway computer" }

function Invoke-Setup([string]$Program, [string[]]$Options) {
    $process = Start-Process $Program -ArgumentList $Options -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$Program ended with $($process.ExitCode)" }
}

# The uninstaller copies itself and returns at once, so this waits for the result.
function Invoke-Uninstall([string[]]$Options) {
    Invoke-Setup "$folder\uninstall.exe" $Options
    foreach ($second in 1..60) {
        if (-not (Test-Path "$folder\uninstall.exe")) { break }
        Start-Sleep 1
    }
    Start-Sleep 5
    foreach ($name in "multidock-app.exe", "multidock.exe", "uninstall.exe") {
        if (Test-Path "$folder\$name") { throw "$name is still there" }
    }
}

# Saves a picture of the screen, and returns whether the window shows more than
# an empty page, which has only dark or only light parts.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Native -Name Window -MemberDefinition @"
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, int[] edges);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string kind, IntPtr title);
"@

# Counts the console windows on the screen, old and new style.
function Measure-Consoles {
    $count = 0
    foreach ($kind in "ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS") {
        $window = [IntPtr]::Zero
        while (($window = [Native.Window]::FindWindowEx([IntPtr]::Zero, $window, $kind, [IntPtr]::Zero)) -ne [IntPtr]::Zero) {
            if ([Native.Window]::IsWindowVisible($window)) { $count++ }
        }
    }
    $count
}

# Waits a second, and fails if the app opens a console window meanwhile.
function Wait-Second {
    $end = (Get-Date).AddSeconds(1)
    while ((Get-Date) -lt $end) {
        if ((Measure-Consoles) -gt $consoles) { throw "The app opened a console window" }
        Start-Sleep -Milliseconds 20
    }
}

function Test-Content([IntPtr]$Window, [string]$Path) {
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $canvas = [System.Drawing.Graphics]::FromImage($image)
    $canvas.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $canvas.Dispose()
    $image.Save($Path)
    $edges = New-Object int[] 4
    if (-not [Native.Window]::GetWindowRect($Window, $edges)) { throw "The window has no position" }
    $dark = $light = 0
    for ($y = $edges[1] + 50; $y -lt [Math]::Min($edges[1] + 350, $area.Height); $y += 5) {
        for ($x = $edges[0] + 20; $x -lt [Math]::Min($edges[2] - 20, $area.Width); $x += 5) {
            $brightness = $image.GetPixel($x, $y).GetBrightness()
            if ($brightness -lt 0.3) { $dark++ } elseif ($brightness -gt 0.7) { $light++ }
        }
    }
    $image.Dispose()
    $dark -gt 50 -and $light -gt 50
}

Invoke-Setup $Setup "/S"
& "$folder\multidock.exe" --version
if ($LASTEXITCODE -ne 0) { throw "The command doesn't start" }

$consoles = Measure-Consoles
$app = Start-Process "$folder\multidock-app.exe" -PassThru
foreach ($second in 1..60) {
    Wait-Second
    $app.Refresh()
    if ($app.HasExited) { throw "The app closed by itself" }
    if ($app.MainWindowTitle -eq "Multidock") { break }
}
if ($app.MainWindowTitle -ne "Multidock") { throw "No window opened" }
$shown = $false
foreach ($second in 1..60) {
    $shown = Test-Content $app.MainWindowHandle "$shots\windows.png"
    if ($shown) { break }
    Wait-Second
}
if (-not $shown) { throw "The window stayed empty" }
Write-Output "The page appeared after $second seconds"
Start-Sleep 5
$app.Refresh()
if ($app.HasExited) { throw "The app closed by itself" }
Stop-Process $app

if (-not (Test-Path "$data\accounts")) { throw "The app made no data folder" }
New-Item "$data\accounts\kept" | Out-Null
Invoke-Uninstall "/S"
if (-not (Test-Path "$data\accounts\kept")) { throw "Uninstalling deleted account data" }

# The user ticked the box that deletes the app's data.
Invoke-Setup $Setup "/S"
Invoke-Uninstall "/S", "/DELETEAPPDATA"
if (Test-Path $data) { throw "Account data is still there" }
Write-Output "PASSED: windows"
