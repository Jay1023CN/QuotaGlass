# Runs the real program on a real desktop: takes pictures and reads its memory. Used by the Windows workflow.
param([string]$Program, [string]$Scenarios, [string]$Out)
$ErrorActionPreference = 'Stop'
$env:QUOTAGLASS_DATA_DIR = Join-Path $env:TEMP ('quotaglass-' + [guid]::NewGuid())
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

function Picture($name) {
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path $Out "$name.png"))
}
function Memory($process, $name) {
    $process.Refresh()
    $counter = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($process.Id)"
    $line = '{0}: task manager {1:N1} MB, private {2:N1} MB, working set {3:N1} MB, cpu {4:N2} s, threads {5}, handles {6}' -f $name,
        ($counter.WorkingSetPrivate / 1MB), ($process.PrivateMemorySize64 / 1MB), ($process.WorkingSet64 / 1MB),
        $process.TotalProcessorTime.TotalSeconds, $process.Threads.Count, $process.HandleCount
    Write-Output $line
    Add-Content (Join-Path $Out 'memory.txt') $line
    if ($process.HasExited) { throw 'QuotaGlass ended early' }
}

# A local Codex quota event and one reply from Claude Code.
$env:CODEX_HOME = Join-Path $env:QUOTAGLASS_DATA_DIR 'codex'
$stamp = [DateTimeOffset]::UtcNow
$soon = $stamp.ToUnixTimeSeconds()
$day = Join-Path $env:CODEX_HOME ('sessions/' + $stamp.ToString('yyyy/MM/dd'))
New-Item -ItemType Directory -Force $day | Out-Null
$entry = @{ type='event_msg'; timestamp=$stamp.ToString('o'); payload=@{type='token_count'; rate_limits=@{limit_id='codex'; primary=@{used_percent=40; window_minutes=10080; resets_at=($soon+216000)}}}}
$entry | ConvertTo-Json -Depth 5 -Compress | Set-Content -Encoding Ascii (Join-Path $day 'local.jsonl')
$reply = '{"rate_limits":{"five_hour":{"used_percentage":22,"resets_at":' + ($soon + 11000) + '},"seven_day":{"used_percentage":51,"resets_at":' + ($soon + 200000) + '}}}'
'Claude Code shows: ' + ($reply | & $Program --claude-status | Out-String)

# Windows Server switches animations off; most people have them on.
Add-Type -Namespace Look -Name User -MemberDefinition '[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr c, uint d); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e); [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e); [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);'
[void][Look.User]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3)

function Stop($process) { Stop-Process $process; $process.WaitForExit() }

# Live: the panel opens by itself the first time.
$live = Start-Process $Program -PassThru
Start-Sleep 4; Picture 'first-run'; Memory $live 'panel open'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}')
Start-Sleep 12; Memory $live 'tray only'
Start-Process $Program   # a second copy asks the first to show itself
Start-Sleep 3; Picture 'second-copy'; Memory $live 'open again'
[System.Windows.Forms.SendKeys]::SendWait('{RIGHT}{ENTER}')
Start-Sleep 2; Picture 'keyboard'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}')
Start-Sleep 20; Memory $live 'tray only, later'
Get-ChildItem $env:QUOTAGLASS_DATA_DIR | ForEach-Object { '{0} {1}' -f $_.Name, $_.Length } | Tee-Object (Join-Path $Out 'files.txt')
Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json') -Encoding utf8 | Set-Content (Join-Path $Out 'state.json') -Encoding utf8
Stop $live

# A pinned panel's glass starts at 300, 60. Everything here is in points from its corner.
$corner = 300, 60
$density = 0.72
function Point($x, $y) { [void][Look.User]::SetCursorPos([int]($corner[0] + $x*$density), [int]($corner[1] + $y*$density)); Start-Sleep -Milliseconds 16 }
function Press { [Look.User]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 30 }
function Release { [Look.User]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero) }
function Drag($x1, $y1, $x2, $y2) { Point $x1 $y1; Press; 1..25 | ForEach-Object { Point ($x1 + ($x2 - $x1) * $_ / 25) ($y1 + ($y2 - $y1) * $_ / 25) } }
Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') '{"pinned":[300,60],"pinnedRight":false,"desktopSize":"compact","inFront":true,"opened":true,"showAll":true}'
$p = Start-Process $Program -PassThru
Start-Sleep 4; Point 10 100; Picture 'layout ring'
Drag 290 92 40 92; Picture 'dragging to the left'; Release; Start-Sleep 1; Point 10 100; Picture 'layout hero'; Memory $p 'after dragging'
Drag 138 108 300 108; Release; Start-Sleep 1; Point 10 100; Picture 'dragged back'
Drag 200 233 200 180; Picture 'pulling the edge'; Release; Start-Sleep 1; Point 10 100; Picture 'layout gauge'
Point 290 100; Press; Release; Start-Sleep 1; Picture 'clicked'; Point 290 100; Press; Release; Start-Sleep 1

function Key($code) { [Look.User]::keybd_event($code, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 60; [Look.User]::keybd_event($code, 0, 2, [IntPtr]::Zero); Start-Sleep -Milliseconds 120 }
function Click($x, $y) { Point $x $y; Press; Release; Start-Sleep 1 }
function Expect($step, $layout, $order) {
    $look = (Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') -Raw | ConvertFrom-Json).look
    $line = '{0}: {1}, {2}' -f $step, $look.layout, ($look.order -join ' ')
    $line; Add-Content (Join-Path $Out 'switching.txt') $line
    if ($look.layout -ne $layout -or ($look.order -join ' ') -ne $order) { throw "$step should give $layout, $order" }
}
function Windows($step, $count) {
    $found = 0; $next = [IntPtr]::Zero
    while (($next = [Look.User]::FindWindowEx([IntPtr]::Zero, $next, 'QuotaGlass', [NullString]::Value)) -ne [IntPtr]::Zero) { $found++ }
    "${step}: $found windows"; Add-Content (Join-Path $Out 'switching.txt') "${step}: $found windows"
    if ($found -ne $count) { throw "$step should leave $count windows" }
}
$usual = 'codex claude antigravity'
Expect 'edge pulled up' 'gauge' $usual
Click 312 181; Expect 'third dot' 'hero' $usual
Click 290 255; Expect 'second dot' 'gauge' $usual
Click 268 181; Expect 'first dot' 'ring' $usual
Drag 290 92 40 92; Picture 'before escape'; Key 0x1B; Start-Sleep 1; Picture 'after escape'; Release; Expect 'escape while dragging a dial' 'ring' $usual
Drag 200 233 200 180; Key 0x1B; Start-Sleep 1; Release; Expect 'escape while pulling the edge' 'ring' $usual
Point 20 20; [Look.User]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [Look.User]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1; Picture 'menu'
1..4 | ForEach-Object { Key 0x28 }; Key 0x0D; Start-Sleep 1; Expect 'menu, one large' 'hero' $usual
Click 268 255; Expect 'back to the first dot' 'ring' $usual
# The same in the panel from the tray, which has the keyboard: Escape first ends the drag, then closes the panel.
Start-Process $Program; Start-Sleep 3; Windows 'panel opened' 3
$corner = 432, 472
$density = 1.0
Drag 290 92 40 92; Picture 'tray panel, before escape'; Key 0x1B; Start-Sleep 1; Release; Picture 'tray panel, after escape'
Expect 'escape in the tray panel' 'ring' $usual; Windows 'after the first escape' 3
Key 0x1B; Start-Sleep 1; Windows 'after the second escape' 2
$corner = 300, 60
$density = 0.72
$p.Refresh(); $line = 'after dragging and opening: peak private {0:N1} MB, peak working set {1:N1} MB' -f ($p.PeakPagedMemorySize64 / 1MB), ($p.PeakWorkingSet64 / 1MB)
$line; Add-Content (Join-Path $Out 'memory.txt') $line
Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') | Tee-Object (Join-Path $Out 'settings.json')
Stop $p

# Pinned, in front so the runner's own window does not hide it.
Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') '{"pinned":[420,40],"inFront":true,"opened":true}'
$p = Start-Process $Program -PassThru
Start-Sleep 5; Picture 'pinned'; Memory $p 'pinned'; Stop $p

# Measure both sizes on a real Windows desktop and verify native dark menu keyboard.
Add-Type -Namespace Look -Name Measure -MemberDefinition '[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; } [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect); [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);'
function Frame {
    $hwnd = [Look.User]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, 'QuotaGlass', 'QuotaGlass')
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Pinned window missing' }
    $r = New-Object Look.Measure+Rect
    if (![Look.Measure]::GetWindowRect($hwnd,[ref]$r)) {throw 'Cannot measure widget'}
    [PSCustomObject]@{ Left=$r.Left; Top=$r.Top; Right=$r.Right; Bottom=$r.Bottom; Width=($r.Right-$r.Left); Height=($r.Bottom-$r.Top); Dpi=([Look.Measure]::GetDpiForWindow($hwnd)/96.0) }
}
$work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$x = [int]($work.Right - 580 - 30)
Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') ('{"pinned":['+$x+',45],"pinnedRight":true,"desktopSize":"standard","inFront":true,"opened":true,"showAll":true}')
$p = Start-Process $Program -PassThru
Start-Sleep 5
$normal = Frame
$corner = @([int]($normal.Left+16*$normal.Dpi), [int]($normal.Top+16*$normal.Dpi))
$density = $normal.Dpi
Point 30 25; [Look.User]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [Look.User]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1; Picture 'dark menu standard'
1..7 | ForEach-Object { Key 0x28 }; Key 0x0D; Start-Sleep 2
$compact = Frame
$settings = Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') -Raw | ConvertFrom-Json
if ($settings.desktopSize -ne 'compact') { throw 'Keyboard could not select compact' }
$ratio = $compact.Width / $normal.Width
$rightDelta = [Math]::Abs(($normal.Right-16*$normal.Dpi)-($compact.Right-16*$compact.Dpi*0.72))
"standard $($normal.Width)x$($normal.Height), compact $($compact.Width)x$($compact.Height), width ratio $ratio, right-edge delta $rightDelta, dpi $($compact.Dpi)" | Tee-Object (Join-Path $Out 'density.txt')
if ($ratio -lt 0.70 -or $ratio -gt 0.74 -or $rightDelta -gt 3) { throw 'Compact ratio or right anchor regressed' }
$corner = @([int]($compact.Left+16*$compact.Dpi*0.72), [int]($compact.Top+16*$compact.Dpi*0.72))
$density = $compact.Dpi*0.72
Point 30 25; [Look.User]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [Look.User]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1; Picture 'dark menu compact'
Key 0x1B; Start-Sleep 1
# White and dark backdrop windows are behind the topmost widget. Screenshots
# are actual composited Windows desktop, not mocked glass colors.
$form = New-Object System.Windows.Forms.Form
$form.FormBorderStyle = 'None'; $form.Bounds = $work; $form.ShowInTaskbar = $false
$form.BackColor = [System.Drawing.Color]::White
$form.Show(); [System.Windows.Forms.Application]::DoEvents()
Start-Sleep 2; Stop $p
$p = Start-Process $Program -PassThru; Start-Sleep 4; Picture 'compact white backdrop'
$form.BackColor = [System.Drawing.Color]::FromArgb(15,20,32); $form.Refresh(); [System.Windows.Forms.Application]::DoEvents()
Stop $p; $p = Start-Process $Program -PassThru; Start-Sleep 4; Picture 'compact dark backdrop'
Stop $p; $form.Close()

function Scenario($name) { '"' + (Join-Path (Resolve-Path $Scenarios) "$name.json") + '"' }
foreach ($name in '展开明细', '快用完了') {
    $p = Start-Process $Program -ArgumentList '--state', (Scenario $name) -PassThru
    Start-Sleep 3; Picture $name; Memory $p $name; Stop $p
}

# How much one processor core works while something moves, and once it has come to rest.
function Work($process, $name, $seconds) {
    $process.Refresh(); $before = $process.TotalProcessorTime; $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Milliseconds ($seconds * 1000)
    $process.Refresh()
    $line = '{0}: {1:N1} % of one core, {2:N1} MB private' -f $name,
        (100 * ($process.TotalProcessorTime - $before).TotalSeconds / $clock.Elapsed.TotalSeconds), ($process.PrivateMemorySize64 / 1MB)
    Write-Output $line
    Add-Content (Join-Path $Out 'memory.txt') $line
}
foreach ($layout in 'gauge', 'hero') {
    $p = Start-Process $Program -ArgumentList '--demo', '--layout', $layout, '--date', '2027-06-23' -PassThru
    Start-Sleep 3; Picture "popup $layout"; Stop $p
}
$p = Start-Process $Program -ArgumentList '--demo', '--festive', '--date', '2026-12-25' -PassThru
Start-Sleep 2; Work $p 'festival, moving' 3; Picture 'festival'; Start-Sleep 5; Work $p 'festival, at rest' 5; Stop $p

# The rings fill up in about a second, then the marks fly.
$p = Start-Process $Program -ArgumentList '--state', (Scenario '每周到点重置') -PassThru
Start-Sleep -Milliseconds 1200; Work $p 'confetti' 0.8; Picture 'confetti'; Start-Sleep 1; Picture 'capsule'; Start-Sleep 9; Picture 'after confetti'; Stop $p
