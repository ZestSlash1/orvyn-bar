# Installs Orvyn Bar the way a person does, looks at it while it runs, and removes it again. It fails if anything is
# missing or left behind. It is for GitHub's computers: on your own it would replace the bar you use.
#   packaging/windows/check.ps1 <orvyn-bar.exe> <folder for pictures> [the program built with the demo]
param([string]$Exe, [string]$Out, [string]$Demo)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$Exe = (Resolve-Path $Exe).Path
$folder = "$env:LOCALAPPDATA\Programs\Orvyn Bar"
$installed = "$folder\Orvyn Bar.exe"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Orvyn Bar.lnk"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$listed = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Orvyn Bar"

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -Namespace Win -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, uint x, uint y, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint what, UIntPtr extra);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string kind, string title);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
'@
[Win.User]::SetProcessDPIAware() | Out-Null
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force } catch { Write-Host "The display keeps its size: $_" }

function Save-Screen($name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($picture)
    $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $picture.Save((Join-Path (Resolve-Path $Out) $name)); $g.Dispose(); $picture.Dispose()
}
function Test-That($what, $ok) { if ($ok) { Write-Host "ok    $what" } else { throw "Not so: $what" } }
# Not -Wait: that would also wait for the bar that the installer starts.
function Install-Bar { if (-not (Start-Process $Exe "--install" -PassThru).WaitForExit(20000)) { throw "Installing did not end" } }
function Invoke-Click($x, $y) {
    [Win.User]::SetCursorPos($x, $y) | Out-Null
    Start-Sleep -Milliseconds 200
    foreach ($what in 2, 4) { [Win.User]::mouse_event($what, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60 }
}
function Invoke-Key($key) { foreach ($what in 0, 2) { [Win.User]::keybd_event($key, 0, $what, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40 } }
function Test-Panel { [Win.User]::IsWindowVisible([Win.User]::FindWindowW("OrvynBar", "Orvyn Bar panel")) }
function Get-Bar { Get-Process "Orvyn Bar" -ErrorAction SilentlyContinue }
function Get-Top { [System.Windows.Forms.SystemInformation]::WorkingArea.Top }

$before = Get-Top
# As after a download: open the file, and press the button on the card.
$card = Start-Process $Exe -PassThru
Start-Sleep 4
Test-That "a downloaded copy offers to install itself" ([Win.User]::IsWindowVisible([Win.User]::FindWindowW("OrvynBar", "Orvyn Bar Setup")) -and -not (Test-Path $folder))
Save-Screen "setup.png"
Invoke-Key 0x0D
Test-That "the button ends the card" $card.WaitForExit(20000)
Start-Sleep 12
$bar = Get-Bar
Test-That "the installed bar runs, once" (@($bar).Count -eq 1)
Test-That "it opens at login" ((Get-ItemProperty $run)."Orvyn Bar" -eq "`"$installed`"")
Test-That "it is in the Start menu" (Test-Path $link)
Test-That "it is listed under Installed apps as $((Get-ItemProperty $listed).DisplayVersion)" ((Get-ItemProperty $listed).UninstallString -like "*--uninstall")
Test-That "other windows keep clear of it ($before, now $(Get-Top))" ((Get-Top) -gt $before)
Save-Screen "windows.png"

$cpu = $bar.TotalProcessorTime
Start-Sleep 15
$bar.Refresh()
Test-That "it still runs" (-not $bar.HasExited)
$private = (Get-Counter "\Process(Orvyn Bar)\Working Set - Private").CounterSamples[0].CookedValue
"Memory, as Task Manager shows it: {0:N1} MB" -f ($private / 1MB)
"Processor: {0:N2}% of one core over 15 seconds" -f (($bar.TotalProcessorTime - $cpu).TotalSeconds / 15 * 100)

# Open the first panel with the pointer, then go through the others with the arrow key, as a person would.
Invoke-Click 16 16
Start-Sleep 1
Test-That "a click on the Orb opens its panel" (Test-Panel)
foreach ($i in 1..16) {
    Save-Screen ("panel-{0:00}.png" -f $i)
    Invoke-Key 0x27
    Start-Sleep -Milliseconds 700
    if (-not (Test-Panel)) { throw "Panel $($i + 1) did not open" }
}
Test-That "the arrow key goes through the panels" (-not $bar.HasExited)
Invoke-Key 0x1B
Start-Sleep 1
Test-That "Esc closes the panel" (-not (Test-Panel))

# The settings, with the keyboard alone: the control centre is two panels to the left of the Orb, and its last button
# leads there. Then Servers, its last button, and a whole address.
Invoke-Click 16 16
Start-Sleep 1
foreach ($key in 0x25, 0x25) { Invoke-Key $key; Start-Sleep -Milliseconds 700 }
foreach ($key in 0x26, 0x0D) { Invoke-Key $key; Start-Sleep -Milliseconds 700 }
Save-Screen "settings-general.png"
foreach ($key in 0x09, 0x09, 0x0D) { Invoke-Key $key; Start-Sleep -Milliseconds 400 }
Save-Screen "settings-apps.png"
foreach ($key in 0x26, 0x0D) { Invoke-Key $key; Start-Sleep -Milliseconds 400 }
Start-Sleep 6
Save-Screen "settings-find.png"
Invoke-Key 0x1B
Start-Sleep -Milliseconds 400
foreach ($key in 0x09, 0x09, 0x09, 0x0D) { Invoke-Key $key; Start-Sleep -Milliseconds 400 }
foreach ($key in 0x26, 0x0D) { Invoke-Key $key; Start-Sleep -Milliseconds 400 }
[System.Windows.Forms.SendKeys]::SendWait("Website{ENTER}")
Start-Sleep -Milliseconds 400
[System.Windows.Forms.SendKeys]::SendWait("https://example.com:8443/status")
Start-Sleep -Milliseconds 400
Save-Screen "settings-writing.png"
Invoke-Key 0x0D
Start-Sleep 1
Save-Screen "settings-servers.png"
$servers = (Get-Content "$env:APPDATA\Orvyn Bar\config.json" -Raw | ConvertFrom-Json).servers
Test-That "a server written into the settings is in the file ($($servers | ConvertTo-Json -Compress))" (@($servers).Count -eq 1 -and $servers[0].name -eq "Website" -and $servers[0].host -eq "example.com" -and $servers[0].port -eq 8443)
Invoke-Key 0x1B
Start-Sleep 1
Test-That "Esc closes the settings" (-not (Test-Panel) -and -not $bar.HasExited)

Start-Process $installed
Start-Sleep 2
Test-That "a second start changes nothing" (@(Get-Bar).Count -eq 1 -and (Get-Bar).Id -eq $bar.Id)
Install-Bar
Start-Sleep 5
Test-That "installing over it replaces it" (@(Get-Bar).Count -eq 1 -and (Get-Bar).Id -ne $bar.Id)

Start-Process $installed "--uninstall" -Wait
Start-Sleep 6
Test-That "removing ends it" (-not (Get-Bar))
Test-That "its folder is gone" (-not (Test-Path $folder))
Test-That "its entries are gone" (-not (Test-Path $link) -and -not (Test-Path $listed) -and -not (Get-ItemProperty $run)."Orvyn Bar")
Test-That "the space at the top is free again" ((Get-Top) -eq $before)

if ($Demo) {
    foreach ($material in "frosted", "clear", "obsidian") {
        $show = Start-Process (Resolve-Path $Demo).Path "--demo 0,0,1600,640,1 8 --material=$material" -PassThru
        Start-Sleep 5
        Save-Screen "demo-$material.png"
        if (-not $show.WaitForExit(15000)) { $show.Kill(); throw "The demo did not end" }
        Test-That "the demo in $material ends by itself" ($show.ExitCode -eq 0)
    }
}
