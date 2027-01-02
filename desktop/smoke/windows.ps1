# As linux.sh, on the desktop of the computer it runs on. For CI: it types into the window in front.
param($Program = "$PSScriptRoot/../target/debug/Karas.exe")
$ErrorActionPreference = "Stop"
$Program = (Resolve-Path $Program).Path
Set-Location "$PSScriptRoot/.."
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win {
  public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
}
"@
[void][Win]::SetProcessDPIAware()

$out = "$PWD/target/smoke"
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$out/config", "$out/bin" | Out-Null
$env:HC_SESSION = "karas-smoke"
$env:KARAS_CONFIG_HOME = "$out/config"
$settings = "$out/config/settings.jsonc"
'{ "language": "zh", "appearance": "dark" }' | Set-Content $settings
# The way npm puts programs on the PATH.
Copy-Item smoke/omp.js "$out/bin/omp.js"
"@ECHO off`r`nnode `"%~dp0omp.js`" %*" | Set-Content "$out/bin/omp.cmd"
$env:Path = "$out\bin;$env:Path"
# The core goes by what the user has set.
$path = [Environment]::GetEnvironmentVariable("Path", "User")
[Environment]::SetEnvironmentVariable("Path", "$out\bin;$path", "User")
$hc = (Get-Command herdr-core).Source
$sessions = "$HOME/.omp/agent/sessions"

function Save-Screen($name) {
  Start-Sleep -Milliseconds 1500
  $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $picture = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
  [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
  $picture.Save("$out/$name.png")
}
function Wait-Until($what, $test) {
  foreach ($n in 1..150) {
    if (& $test) { return }
    Start-Sleep -Milliseconds 200
  }
  throw "no $what within 30 seconds"
}
function Send-Keys($keys) { [System.Windows.Forms.SendKeys]::SendWait($keys) }
function Move-Mouse($fromRight, $fromTop) {
  $rect = New-Object Win+Rect
  [void][Win]::GetWindowRect($karas.MainWindowHandle, [ref]$rect)
  [void][Win]::SetCursorPos($rect.Right - $fromRight, $rect.Top + $fromTop)
  Start-Sleep -Milliseconds 300
}
function Click-Mouse { [Win]::mouse_event(2, 0, 0, 0, 0); [Win]::mouse_event(4, 0, 0, 0, 0) }
function Get-Session { & $hc get t1 --json 2>$null | Out-String }
function Get-Width {
  $rect = New-Object Win+Rect
  [void][Win]::GetWindowRect($karas.MainWindowHandle, [ref]$rect)
  $rect.Right - $rect.Left
}

$karas = Start-Process $Program -PassThru -RedirectStandardOutput "$out/karas.txt" -RedirectStandardError "$out/karas.log"
try {
  Wait-Until "window" { $karas.Refresh(); $karas.MainWindowHandle -ne 0 }
  Wait-Until "herdr-core started by Karas" { & $hc ls *>$null; $LASTEXITCODE -eq 0 }
  # A click brings it to the front, which a program in the background may not.
  Move-Mouse 400 16
  Click-Mouse
  Save-Screen "empty"

  Send-Keys "^n"
  Save-Screen "new-session"
  Send-Keys "{ENTER}"
  Wait-Until "session" { (Get-Session).Contains("karas.session") }
  Save-Screen "session"

  Set-Clipboard "你好，Karas on Windows"
  Send-Keys "^v"
  Save-Screen "draft"
  Send-Keys "{ENTER}"
  Wait-Until "answer" {
    (Get-ChildItem -Recurse $sessions -Filter *.jsonl | Select-String -Quiet -SimpleMatch '"role":"assistant"')
  }
  if (-not (Get-ChildItem -Recurse $sessions -Filter *.jsonl | Select-String -Quiet -SimpleMatch "你好，Karas on Windows")) {
    throw "the message came changed"
  }
  Save-Screen "conversation"

  # Its own buttons: the middle one makes it large and small again.
  $before = Get-Width
  Move-Mouse 69 16
  Click-Mouse
  Save-Screen "large"
  if ((Get-Width) -le $before) { throw "the button didn't make the window larger" }
  Move-Mouse 75 20
  Click-Mouse
  Start-Sleep 1
  if ((Get-Width) -ne $before) { throw "the button didn't make the window smaller again" }

  '{ "language": "zh", "appearance": "light" }' | Set-Content $settings
  Save-Screen "conversation-light"
  Send-Keys "^,"
  Save-Screen "settings"
  Send-Keys "{ESC}"
  Start-Sleep -Milliseconds 500

  # Started again, it only tells the window that is open.
  $second = Start-Process $Program -PassThru
  if (-not $second.WaitForExit(20000)) { Stop-Process -Id $second.Id; throw "a second start doesn't end" }
  & (Join-Path (Split-Path $Program) "karas-cli.exe") app split-view
  if ($LASTEXITCODE) { throw "the window can't be told what to do" }
  Save-Screen "split"

  $picture = New-Object System.Drawing.Bitmap 320, 180
  [System.Drawing.Graphics]::FromImage($picture).Clear([System.Drawing.Color]::SteelBlue)
  [System.Windows.Forms.Clipboard]::SetImage($picture)
  Send-Keys "^v"
  Start-Sleep 1
  Send-Keys "keep on"
  Save-Screen "picture-draft"
  Send-Keys "{ENTER}"
  Wait-Until "message with the picture" {
    Get-ChildItem -Recurse $sessions -Filter *.jsonl | Select-String -Quiet '"role":"user".*\.png.*keep on|"role":"user".*keep on.*\.png'
  }
  Save-Screen "picture"
  Send-Keys "and then this{ENTER}"
  Save-Screen "waiting"

  # It asks, as a message waits.
  Move-Mouse 23 16
  Save-Screen "close"
  Click-Mouse
  Save-Screen "quit"
  if ($karas.HasExited) { throw "Karas ended without asking" }
  Send-Keys "{ENTER}"
  if (-not $karas.WaitForExit(30000)) { throw "Karas still runs after its window closed" }
  if (-not (Get-Session).Contains("karas.session")) { throw "the session ended with the window" }
} catch {
  Save-Screen "failed"
  Get-Content "$out/karas.log", "$out/karas.txt" -Tail 60
  & $hc ls --all --json
  Write-Host "::error::$_"
  exit 1
} finally {
  if (-not $karas.HasExited) { Stop-Process -Id $karas.Id }
  & $hc server stop *>$null
}
exit 0
