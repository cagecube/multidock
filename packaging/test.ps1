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

function Save-Screenshot([string]$Path) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save($Path)
}

Invoke-Setup $Setup "/S"
& "$folder\multidock.exe" --version
if ($LASTEXITCODE -ne 0) { throw "The command doesn't start" }

$app = Start-Process "$folder\multidock-app.exe" -PassThru
foreach ($second in 1..60) {
    Start-Sleep 1
    $app.Refresh()
    if ($app.HasExited) { throw "The app closed by itself" }
    if ($app.MainWindowTitle -eq "Multidock") { break }
}
if ($app.MainWindowTitle -ne "Multidock") { throw "No window opened" }
Start-Sleep 5
Save-Screenshot "$shots\windows.png"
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
