# Runs the real program on a real desktop: takes pictures and reads its memory. Used by the Windows workflow.
# The workflow runs its parts on machines of their own, all at once.
param([string]$Program, [string]$Scenarios, [string]$Out, [ValidateSet('all', 'start', 'hand', 'screens', 'updates', 'pictures')] [string]$Part = 'all')
$ErrorActionPreference = 'Stop'
$env:QUOTAGLASS_DATA_DIR = Join-Path $env:TEMP ('quotaglass-' + [guid]::NewGuid())
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

function Runs($name) { $Part -in 'all', $name }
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

# Local readings for the live card.
function SaveCodex {
    $at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $data = @{ observedAt = $at; rateLimits = @{ primary = @{ usedPercent = 40; windowDurationMins = 10080; resetsAt = $at + 216000 } }
        rateLimitResetCredits = @{ availableCount = 1; credits = @(@{ status = 'available'; resetType = 'codexRateLimits'; expiresAt = $at + 144000 }) } }
    $data | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'codex-status.json') -Encoding utf8
}
New-Item -ItemType Directory -Force $env:QUOTAGLASS_DATA_DIR | Out-Null
SaveCodex
$soon = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$reply = '{"rate_limits":{"five_hour":{"used_percentage":22,"resets_at":' + ($soon + 11000) + '},"seven_day":{"used_percentage":51,"resets_at":' + ($soon + 200000) + '}}}'
'Claude Code shows: ' + ($reply | & $Program --claude-status | Out-String)

# Windows Server switches animations off; most people have them on.
Add-Type -Namespace Look -Name User -MemberDefinition '[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr c, uint d); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e); [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e); [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t); [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr w, System.Text.StringBuilder t, int n); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, int[] r); [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr w, int i); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w); [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w); [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr w, uint m, IntPtr p, IntPtr l); [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool SystemParametersInfoW(uint a, uint b, string c, uint d);'
[void][Look.User]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3)

function Stop($process) { Stop-Process $process; $process.WaitForExit() }

if (Runs 'start') {
# Live: the first time, the card is on the desktop by itself.
$live = Start-Process $Program -PassThru
Start-Sleep 4; Picture 'first-run'; Memory $live 'first run'
Start-Sleep 12; Memory $live 'card and tray'
Start-Process $Program   # a second copy asks the first to show itself
Start-Sleep 3; Picture 'second-copy'; Memory $live 'open again'
[System.Windows.Forms.SendKeys]::SendWait('{RIGHT}{ENTER}')
Start-Sleep 2; Picture 'keyboard'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}')
Start-Sleep 20; Memory $live 'card and tray, later'
Get-ChildItem $env:QUOTAGLASS_DATA_DIR | ForEach-Object { '{0} {1}' -f $_.Name, $_.Length } | Tee-Object (Join-Path $Out 'files.txt')
Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json') -Encoding utf8 | Set-Content (Join-Path $Out 'state.json') -Encoding utf8
if ((Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json') -Raw | ConvertFrom-Json).providers[0].windows[0].remaining -ne 60) { throw 'Codex snapshot missing' }
Stop $live

# ---- Antigravity's running app ----

# Every refresh asks it, however fresh the reading from before is, and without an answer the last one stays.
$kept = $env:USERPROFILE, $env:QUOTAGLASS_DATA_DIR
$env:USERPROFILE = Join-Path $env:TEMP ('home-' + [guid]::NewGuid()); $env:QUOTAGLASS_DATA_DIR = Join-Path $env:USERPROFILE 'data'
New-Item -ItemType Directory $env:QUOTAGLASS_DATA_DIR | Out-Null
$share = Join-Path $env:USERPROFILE 'share.txt'; Set-Content $share 0.98
$hub = Start-Process node -ArgumentList (Join-Path $PSScriptRoot 'fake-hub.mjs'), $env:USERPROFILE, $share -PassThru -WindowStyle Hidden
# The first start of node on a new machine takes about three seconds, at times more.
$clock = [Diagnostics.Stopwatch]::StartNew()
while (-not (Test-Path (Join-Path $env:USERPROFILE '.gemini/antigravity/daemon/hub_now.json'))) {
    if ($hub.HasExited) { throw "The stand-in app ended with $($hub.ExitCode)" }
    if ($clock.Elapsed.TotalSeconds -gt 60) { throw 'The stand-in app did not start' }
    Start-Sleep -Milliseconds 100
}
"The stand-in app was ready after $([Math]::Round($clock.Elapsed.TotalSeconds, 1)) s"
function Saved {
    $found = (Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json') -Raw | ConvertFrom-Json).providers | Where-Object id -eq 'antigravity'
    "$([Math]::Round($found.windows[0].remaining)) $($found.status)"
}
function Left { Start-Process $Program -ArgumentList '--refresh' -Wait; Saved }

# The card asks when it starts and once more eight seconds later, in case the first answer was an old one. Then it waits.
$asked = Join-Path $env:USERPROFILE 'asked.txt'
$card = Start-Process $Program -PassThru
while (-not (Test-Path $asked)) { if ($clock.Elapsed.TotalSeconds -gt 120) { throw 'The card does not ask Antigravity' }; Start-Sleep -Milliseconds 100 }
function Announced { (Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json') -Raw | ConvertFrom-Json).announcedAt }
# A slow page may hold the first answer up for five seconds.
while (-not (Test-Path (Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json'))) { if ($clock.Elapsed.TotalSeconds -gt 120) { throw 'The card saves nothing' }; Start-Sleep -Milliseconds 100 }
Start-Sleep 3; $news = Announced; $before = Saved; Set-Content $share 0.95; Start-Sleep 9; $after = Saved; Start-Sleep 12
$times = (Get-Content $asked -Raw).Trim().Length
if (-not $news -or (Announced) -ne $news) { throw "The announcement pages were asked at $news and again at $(Announced)" }
Stop $card; Set-Content $share 0.98
# Whether the pages answer is up to them. Later they are asked again, unless that is switched off.
$state = Join-Path $env:QUOTAGLASS_DATA_DIR 'state.json'
$saved = Get-Content $state -Raw | ConvertFrom-Json
'Announcement pages: ' + (($saved.announcements.PSObject.Properties | ForEach-Object { "$($_.Name) $(if ($_.Value.latest) { 'read' } else { 'nothing' })" }) -join ', ')
if (@($saved.announcements.PSObject.Properties).Count -ne 3) { throw 'An announcement page is missing' }
$saved.announcedAt -= 240000; $saved | ConvertTo-Json -Depth 20 | Set-Content $state -Encoding utf8NoBOM
Start-Process $Program -ArgumentList '--refresh' -Wait
if ((Announced) -le $news) { throw 'The announcement pages are not asked again' }
$env:QUOTAGLASS_DISABLE_RESET_FEED = '1'; Start-Process $Program -ArgumentList '--refresh' -Wait
if (@((Get-Content $state -Raw | ConvertFrom-Json).announcements.PSObject.Properties).Count) { throw 'The announcement pages cannot be switched off' }
Start-Sleep 6
"Antigravity on the card: $before, a little later $after, asked $times times"
if ("$before, $after, $times" -ne '98 live, 95 live, 2') { throw 'The card does not look at Antigravity again' }

$first = Left; Set-Content $share 0.9; Start-Sleep 6; $second = Left; Stop $hub; Start-Sleep 6; $third = Left
"Antigravity: $first, then $second, then closed $third"
if ("$first, $second, $third" -ne '98 live, 90 live, 90 live') {
    Get-ChildItem $env:USERPROFILE -Recurse -File -Force | ForEach-Object { "$($_.FullName): $(Get-Content $_ -Raw)" }
    throw 'Antigravity does not follow its app'
}
$env:USERPROFILE, $env:QUOTAGLASS_DATA_DIR = $kept

}
# ---- The card on the desktop ----

# A real announcement would open a capsule in the middle of all this.
$env:QUOTAGLASS_DISABLE_RESET_FEED = '1'

function Frames {
    $all = @(); $next = [IntPtr]::Zero
    while (($next = [Look.User]::FindWindowEx([IntPtr]::Zero, $next, 'QuotaGlass', [NullString]::Value)) -ne [IntPtr]::Zero) {
        $title = New-Object Text.StringBuilder 200; [void][Look.User]::GetWindowText($next, $title, 200)
        $r = New-Object 'int[]' 4; [void][Look.User]::GetWindowRect($next, $r)
        $all += [pscustomobject]@{ Window = $next; Title = "$title"; Left = $r[0]; Top = $r[1]; Right = $r[2]; Bottom = $r[3] }
    }
    $all
}
# The glass of the card, without the room for its shadow.
function Card($zoom = 1) {
    $f = Frames | Where-Object Title -eq 'QuotaGlass' | Select-Object -First 1
    if (!$f) { throw 'There is no card on the desktop' }
    $m = [Math]::Round(28 * $zoom)
    [pscustomobject]@{ Window = $f.Window; Left = $f.Left + $m; Top = $f.Top + $m; Right = $f.Right - $m; Bottom = $f.Bottom - $m }
}
function Height { $c = Card; $c.Bottom - $c.Top }
function Note($line) { $line; Add-Content (Join-Path $Out 'switching.txt') $line }
function Same($step, $found, $wanted) { Note "${step}: $found"; if ("$found" -ne "$wanted") { Picture "failed"; throw "$step should be $wanted, not $found" } }
function IsAbove { ([Look.User]::GetWindowLong((Card).Window, -20) -band 8) -ne 0 }
$work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$corner = 300, 60
function Point($x, $y) { [void][Look.User]::SetCursorPos($corner[0] + $x, $corner[1] + $y); Start-Sleep -Milliseconds 16 }
function Press { [Look.User]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 30 }
function Release { [Look.User]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero) }
function Drag($x1, $y1, $x2, $y2) { Point $x1 $y1; Press; 1..25 | ForEach-Object { Point ($x1 + ($x2 - $x1) * $_ / 25) ($y1 + ($y2 - $y1) * $_ / 25) } }
function Key($code) { [Look.User]::keybd_event($code, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 60; [Look.User]::keybd_event($code, 0, 2, [IntPtr]::Zero); Start-Sleep -Milliseconds 120 }
# The custom single-window menu has native keyboard navigation; the OS menu is the accessibility fallback.
function OpenMenu($x = 177, $y = 20) {
    Point $x $y; [Look.User]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [Look.User]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1
}
function Down($n) { for ($i = 0; $i -lt $n; $i++) { Key 0x28 } }
function Up($n) { for ($i = 0; $i -lt $n; $i++) { Key 0x26 } }
function EnterSubmenu { Key 0x27; Start-Sleep -Milliseconds 400 }
function MenuFrames {
    foreach ($class in 'QuotaGlassMenu', '#32768') {
        $next = [IntPtr]::Zero
        while (($next = [Look.User]::FindWindowEx([IntPtr]::Zero, $next, $class, [NullString]::Value)) -ne [IntPtr]::Zero) {
            if (![Look.User]::IsWindowVisible($next)) { continue }
            $r = New-Object 'int[]' 4
            if ([Look.User]::GetWindowRect($next, $r)) { [pscustomobject]@{ Class = $class; Window = $next; Left = $r[0]; Top = $r[1]; Right = $r[2]; Bottom = $r[3] } }
        }
    }
}
function MenuClick($m, $x, $y) {
    $dpi = [Look.User]::GetDpiForWindow($m.Window) / 96.0
    [void][Look.User]::SetCursorPos(($m.Left + [Math]::Round($x * $dpi)), ($m.Top + [Math]::Round($y * $dpi)))
    Start-Sleep -Milliseconds 80; Press; Release; Start-Sleep -Milliseconds 400
}
# Unlike "Show desktop", which would put the card away with the rest until another program starts.
function ClearDesktop { (New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2 }
function ShowDesktop { [Look.User]::keybd_event(0x5B, 0, 0, [IntPtr]::Zero); Key 0x44; [Look.User]::keybd_event(0x5B, 0, 2, [IntPtr]::Zero); Start-Sleep 2 }
function Click($x, $y) { Point $x $y; Press; Release; Start-Sleep 1 }
function Settings($json) { Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') $json }
function Saved { Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') -Raw | ConvertFrom-Json }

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

# Wallpapers that show glass at its best and text at its worst.
$bright = Join-Path $env:TEMP 'colors.bmp'; $white = Join-Path $env:TEMP 'white.bmp'; $dark = Join-Path $env:TEMP 'dark.bmp'; $grey = Join-Path $env:TEMP 'grey.bmp'
foreach ($paper in $bright, $white, $dark, $grey) {
    $image = New-Object System.Drawing.Bitmap 1024, 768, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    if ($paper -eq $bright) {
        $area = New-Object System.Drawing.Rectangle 0, 0, 1024, 768
        $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $area, ([System.Drawing.Color]::Black), ([System.Drawing.Color]::Black), 35
        $blend = New-Object System.Drawing.Drawing2D.ColorBlend 6
        $blend.Colors = [System.Drawing.Color[]]@('#1E3CBE', '#78AAEB', '#F0BE96', '#F5785F', '#EB5AA0', '#6E32BE' | ForEach-Object { [System.Drawing.ColorTranslator]::FromHtml($_) })
        $blend.Positions = [single[]](0, .2, .4, .6, .8, 1); $brush.InterpolationColors = $blend
        $graphics.FillRectangle($brush, $area)
    } else { $graphics.Clear([System.Drawing.ColorTranslator]::FromHtml(@{ $white = '#F4F6FA'; $dark = '#14151A'; $grey = '#48484A' }[$paper])) }
    $image.Save($paper, [System.Drawing.Imaging.ImageFormat]::Bmp)
}
function Wallpaper($file) { [void][Look.User]::SystemParametersInfoW(20, 0, $file, 3); Start-Sleep 2 }

# The runner itself sometimes shows a message about its paging file, right where the card is taken hold of below.
function CloseMessage {
    $message = [Look.User]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, '#32770', 'System Properties')
    if ($message -ne [IntPtr]::Zero) { 'Closing the message about the paging file'; [void][Look.User]::SendMessageW($message, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 1 }
}

if (Runs 'start') {
# As it comes: large enough to read, in the upper right corner, and there after "Show desktop".
Wallpaper $bright
Settings '{"opened":true,"showAll":true}'
$p = Start-Process $Program -PassThru
Start-Sleep 4
$c = Card; Same 'card in the upper right corner' "$($work.Right - $c.Right) $($c.Top - $work.Top) $($c.Right - $c.Left)" '16 16 524'
ShowDesktop; Same 'above the shown desktop' (IsAbove) $true; Picture 'desktop colors'
$corner = $c.Left, $c.Top
# At the right screen edge each level must fit, with its true rounded shadow.
OpenMenu 511 20; Picture 'menu at screen edge, root'
$rootMenu = @(MenuFrames); Same 'menu opened at right screen edge' ($rootMenu.Count -ge 1) $true
$custom = @($rootMenu | Where-Object Class -eq 'QuotaGlassMenu')
if (![System.Windows.Forms.SystemInformation]::HighContrast -and !$env:QUOTAGLASS_NATIVE_MENU) {
    Same 'pinned desktop opens real layered menu' $custom.Count 1
}
# From the bottom: leaving, more settings, more looks.
Up 3; EnterSubmenu
$menus = @(MenuFrames); $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
if ($custom.Count -eq 1) {
    Same 'single window reused by the next page' $menus.Count 1
    Same 'same native window handle reused' $menus[0].Window $custom[0].Window
} else {
    Same 'native accessible submenu opened' ($menus.Count -ge 2) $true
}
foreach ($m in $menus) {
    Same 'popup bounds stay on the screen' ($m.Left -ge ($bounds.Left - 4) -and $m.Top -ge ($bounds.Top - 4) -and $m.Right -le ($bounds.Right + 4) -and $m.Bottom -le ($bounds.Bottom + 4)) $true
}
# Inspect the real composited window. Ignore translucent shadow margins. The
# interior is dark enough for white text, in the blue of the card.
if ($custom.Count -eq 1) {
    $m = $menus[0]; $dpi = [Look.User]::GetDpiForWindow($m.Window) / 96.0
    $inset = [Math]::Round(26 * $dpi)
    $bitmap = New-Object System.Drawing.Bitmap ($m.Right - $m.Left), ($m.Bottom - $m.Top)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.CopyFromScreen($m.Left, $m.Top, 0, 0, $bitmap.Size)
    $sample = 0; $glass = 0
    for ($y = $inset; $y -lt $bitmap.Height - $inset; $y += 7) {
        for ($x = $inset; $x -lt $bitmap.Width - $inset; $x += 7) {
            $sample++; $color = $bitmap.GetPixel($x, $y)
            if ((0.3 * $color.R + 0.59 * $color.G + 0.11 * $color.B) -lt 110 -and $color.B -gt 50 -and $color.B -gt $color.R) { $glass++ }
        }
    }
    $g.Dispose(); $bitmap.Dispose()
    Same 'dark glass covers real menu interior' ($sample -gt 0 -and ($glass / $sample) -gt 0.50) $true
}
Picture 'menu at screen edge, appearance'
Key 0x25; Key 0x1B; Start-Sleep 1; Same 'menu left and escape closes without selecting' @(MenuFrames).Count 0
# Synchronous cancellation must wake the modal loop without later mouse input.
OpenMenu 511 20; $menu = MenuFrames | Where-Object Class -eq 'QuotaGlassMenu' | Select-Object -First 1
if ($menu) {
    [void][Look.User]::SendMessageW($menu.Window, 0x001F, [IntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep 1; Same 'cancelmode immediately releases popup' @(MenuFrames).Count 0
} else { Key 0x1B }
Click 262 82; Picture 'desktop colors, detail'
$d = Card; Same 'the dials stay where they are' "$($d.Left) $($d.Top)" "$($c.Left) $($c.Top)"
Memory $p 'card with detail'
Click 262 82
foreach ($paper in $white, $dark, $grey) {
    $name = 'desktop ' + [IO.Path]::GetFileNameWithoutExtension($paper)
    Wallpaper $paper; Start-Sleep 1; Picture $name; Click 262 82; Picture "$name, detail"; Click 262 82
}
Wallpaper $bright
CloseMessage
$other = Start-Process charmap -PassThru; Start-Sleep 4; Same 'below a program' (IsAbove) $false; Picture 'behind a program'

# Carried, it is above every program and follows the hand exactly. Only matching edge guides show; once there it is below again.
$c = Card; $corner = $c.Left, $c.Top
function Landed($step, $wanted) { Start-Sleep 1; $c = Card; Same $step "$($c.Left - $work.Left) $($c.Top - $work.Top) $($work.Right - $c.Right) $($work.Bottom - $c.Bottom)" $wanted; $script:corner = $c.Left, $c.Top }
function Mark { @(Frames | Where-Object Title -eq 'QuotaGlass landing').Count }
$right = $work.Right - $work.Left - 524 - 16; $low = $work.Bottom - $work.Top - ($c.Bottom - $c.Top) - 16
Drag 177 20 (177 - 300) 170; Start-Sleep -Milliseconds 100; $d = Card
Same 'in the hand' "$($d.Left - $c.Left) $($d.Top - $c.Top), above $(IsAbove), guides $(Mark)" '-300 150, above True, guides 0'
Picture 'carried over a program'
1..25 | ForEach-Object { Point (-123 + (300 - 11) * $_ / 25) (170 + ($low - 16 - 150 - 13) * $_ / 25) }; Start-Sleep -Milliseconds 300
$d = Card; Same 'not caught before it is let go' "$($d.Left - $work.Left) $($d.Top - $work.Top), guides $(Mark)" "$($right - 11) $($low - 13), guides 1"
# The line runs 2 to 5 points outside the place, here on its right.
function Brightness($x, $y) { $dot = New-Object System.Drawing.Bitmap 1, 1; [System.Drawing.Graphics]::FromImage($dot).CopyFromScreen([int]$x, [int]$y, 0, 0, $dot.Size); $p = $dot.GetPixel(0, 0); [int]$p.R + $p.G + $p.B }
$x = $work.Left + $right + 524 + 3; $y = $work.Top + $low + 100
Same 'the right guide shows' ((Brightness $x $y) -gt (Brightness ($x + 6) $y) + 60) $true; Picture 'before landing'
Release; Landed 'landed' "$right $low 16 16"; Same 'below again' "$(IsAbove), guides $(Mark)" 'False, guides 0'; Picture 'landed'
# One edge only. Ctrl must remove the guide without dragging the pointer again.
Drag 177 20 (177 - 11) (20 - 150); Start-Sleep -Milliseconds 300; Same 'one edge guide' (Mark) 1; Picture 'single edge guide'
[Look.User]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 300; Same 'stationary Ctrl removes the guide' (Mark) 0
[Look.User]::keybd_event(0x11, 0, 2, [IntPtr]::Zero); Start-Sleep -Milliseconds 300; Same 'stationary Ctrl release restores the guide' (Mark) 1
Release; Landed 'single edge alignment does not change the other axis' "$right $($low - 150) 16 166"
Drag 177 20 177 170; Release; Landed 'back to corner' "$right $low 16 16"
Drag 177 20 (177 - 200) (20 - 150); Release; Landed 'put down in the open' "$($right - 200) $($low - 150) 216 166"
[Look.User]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); Drag 346 145 (346 + 206) (145 + 156); Same 'no guide with the control key' (Mark) 0; Release; Landed 'left where it was put' "$($right + 6) $($low + 6) 10 10"; [Look.User]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
Drag 177 20 (177 + 200) 20; Release; Landed 'back from beyond the edge' "$right $low 16 16"
Drag 177 20 100 -100; Key 0x1B; Release; Landed 'back where it came from' "$right $low 16 16"
Stop $other; Stop $p

}
if (Runs 'hand') {
# Everything from here is in points from the card's corner, at the standard size.
Wallpaper $bright; CloseMessage; ClearDesktop
$corner = 300, 60
Settings '{"pinned":[300,60],"inFront":true,"opened":true,"showAll":true,"zoom":1}'
$p = Start-Process $Program -PassThru
Start-Sleep 4; Point 177 -40; Picture 'layout ring'
Drag 262 82 25 85; Picture 'dragging to the left'; Release; Start-Sleep 1; Point 177 -40; Picture 'layout hero'; Memory $p 'after dragging'
Drag 79 82 262 82; Release; Start-Sleep 1; Point 177 -40; Picture 'dragged back'
$h = Height; Drag 180 ($h - 3) 180 ($h - 47); Picture 'pulling the edge'; Release; Start-Sleep 1; Point 177 -40; Picture 'layout gauge'
Click 262 76; Picture 'clicked'; Click 262 76; Same 'keeps its own color' (Saved).look.lit ''
function Expect($step, $layout, $order) {
    $look = (Saved).look
    Same $step "$($look.layout), $($look.order -join ' ')" "$layout, $order"
}
function Windows($step, $count) { Same $step "$(@(Frames).Count) windows" "$count windows" }
$usual = 'codex claude antigravity gemini'
Expect 'edge pulled up' 'gauge' $usual
Click 278 ((Height) - 7); Expect 'third dot' 'hero' $usual
Click 262 ((Height) - 7); Expect 'second dot' 'gauge' $usual
Click 246 ((Height) - 7); Expect 'first dot' 'ring' $usual
Drag 262 82 25 85; Picture 'before escape'; Key 0x1B; Start-Sleep 1; Picture 'after escape'; Release; Expect 'escape while dragging a dial' 'ring' $usual
$h = Height; Drag 180 ($h - 3) 180 ($h - 47); Key 0x1B; Start-Sleep 1; Release; Expect 'escape while pulling the edge' 'ring' $usual
# The layouts are tiles in the first page. Escape leaves the arrangement untouched.
OpenMenu; Picture 'menu'
$menu = MenuFrames | Where-Object Class -eq 'QuotaGlassMenu' | Select-Object -First 1
if ($menu) {
    $m = [Math]::Round(24 * [Look.User]::GetDpiForWindow($menu.Window) / 96.0)
    # It opens from where the card was clicked, away from the nearest edges of the screen.
    $at = ($corner[0] + 177), ($corner[1] + 20)
    Same 'menu opens where the card was clicked' (([Math]::Min([Math]::Abs($menu.Left + $m - $at[0]), [Math]::Abs($menu.Right - $m - $at[0])) -le 14) -and ([Math]::Min([Math]::Abs($menu.Top + $m - $at[1]), [Math]::Abs($menu.Bottom - $m - $at[1])) -le 14)) $true
    # Actual mouse path: more looks is the row after refresh, the header leads
    # back on the same layered HWND, outside click dismisses.
    MenuClick $menu 70 398
    $submenu = MenuFrames | Where-Object Class -eq 'QuotaGlassMenu' | Select-Object -First 1
    Same 'mouse enters appearance on same menu window' $submenu.Window $menu.Window
    Picture 'menu, mouse entered appearance'
    MenuClick $submenu 60 48; Picture 'menu, back again'
    Point 650 600; Press; Release; Start-Sleep 1
    Same 'outside click dismisses menu without executing' @(MenuFrames).Count 0
    Expect 'outside click preserves layout' 'ring' $usual
    OpenMenu; Picture 'menu, reopened'
}
Down 1; Key 0x27; Key 0x27; Picture 'menu, layouts'; Key 0x1B
Same 'menus close without selecting' @(MenuFrames).Count 0; Expect 'layout escape preserves selection' 'ring' $usual
# What changes the look keeps the menu open, with the result in sight.
function Choose { Key 0x0D; Start-Sleep 1; Same 'menu stays open after a choice' @(MenuFrames).Count 1; Key 0x1B; Start-Sleep 1; Same 'menu closes on escape' @(MenuFrames).Count 0 }
OpenMenu; Down 1; Key 0x27; Key 0x27; Key 0x0D; Start-Sleep 1; Picture 'menu, still open'; Key 0x1B; Start-Sleep 1; Expect 'menu, one large' 'hero' $usual
# Backgrounds are pictures in the first page itself. Down reaches the one in use, Left and Right go on from there.
function Along($from, $to) { for ($i = $from; $i -lt $to; $i++) { Key 0x27 }; for ($i = $from; $i -gt $to; $i--) { Key 0x25 } }
function Background([ValidateSet('blue', 'purple', 'follow')] $choice) {
    OpenMenu
    if ($choice -eq 'follow') { Up 3; EnterSubmenu; Down 1 } else { Down 2; Along ([int]((Saved).background -eq 'warm')) ([int]($choice -eq 'purple')) }
    Picture "menu, background $choice"; Choose
}
# Font options live together, not as separate top-level rows. Verify selection and reset.
function FontSize($index) {
    $now = (Saved).textStyle.size; if ($null -eq $now) { $now = 2 }
    OpenMenu; Up 3; EnterSubmenu; Down 4; EnterSubmenu; Along $now $index
    Picture "menu, font size $index"; Choose
}
FontSize 3; Same 'menu, font size through Appearance > Font' (Saved).textStyle.size 3
FontSize 2; Same 'menu, normal font size restored' (Saved).textStyle.size 2
function FontColor($index) {
    $now = (Saved).textStyle.color; if ($null -eq $now) { $now = 0 }
    OpenMenu; Up 3; EnterSubmenu; Down 4; EnterSubmenu; Down 1; Along $now $index; Choose
}
OpenMenu; Up 3; EnterSubmenu; Down 3; EnterSubmenu; Picture 'menu, themes'; Key 0x1B; Start-Sleep 1
FontColor 1; Same 'menu, font color through Appearance > Font' (Saved).textStyle.color 1
FontColor 0; Same 'menu, default font color restored' (Saved).textStyle.color 0
Background purple; Same 'menu, purple' (Saved).background 'warm'
Background blue; Same 'menu, blue' (Saved).background 'blue'
Background follow; Same 'menu, change when opened' (Saved).backgroundFollows 'True'
Click 60 76; Click 60 76; Same 'took the color of' (Saved).look.lit 'codex'
Background purple; Same 'menu, purple again' "$((Saved).background) $((Saved).look.lit)" 'warm '
Background follow; Same 'menu, stays when opened' (Saved).backgroundFollows 'False'
Click 246 ((Height) - 7); Expect 'back to the first dot' 'ring' $usual

# The small text carries the card, and a click on it opens the detail.
$c = Card; Click 262 125; $d = Card; if ($d.Bottom -le $c.Bottom) { throw 'A click on the small text should open the detail' }
Point 505 235; Start-Sleep 1; Picture 'detail'
# Left alone, the detail closes by itself: soon once the pointer is gone, later while it lies still on the card, and not under a menu.
Click 262 125; $closed = Height; Click 262 125; Start-Sleep 11; Same 'open under a still pointer' ((Height) -gt $closed) 'True'
Start-Sleep 11; Same 'closed under a still pointer' (Height) $closed
Click 262 125; Point 262 500; Start-Sleep 5; Same 'open just after the pointer left' ((Height) -gt $closed) 'True'
Start-Sleep 5; Same 'closed after the pointer left' (Height) $closed
Click 262 125; Point 177 20; [Look.User]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [Look.User]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1; Point 177 600; Start-Sleep 22
Same 'open under a menu' ((Height) -gt $closed) 'True'; Key 0x1B; Start-Sleep 11; Same 'closed after the menu' (Height) $closed
Click 262 125
Click 262 125; $c = Card; Drag 262 125 302 165; Release; Start-Sleep 1; $d = Card; Same 'carried by its small text' "$($d.Left - $c.Left) $($d.Top - $c.Top)" '40 40'
# The last step of the hand has to arrive before the button comes up, or the card stays a step short of where the rest starts.
$corner = 340, 100; Drag 177 20 137 -20; Start-Sleep -Milliseconds 200; Release; Start-Sleep 1; $corner = 300, 60

# The whole card: carried by its bare glass, caught at the edge, made larger by its corner.
$gap = 16
Drag 177 20 123 200; Picture 'carrying the card'; Key 0x1B; Start-Sleep 1; Release; $c = Card; Same 'escape while carrying' "$($c.Left) $($c.Top)" '300 60'
Drag 177 20 ($work.Left + $gap + 5 - 300 + 177) ($work.Top + $gap - 6 - 60 + 20); Release; Start-Sleep 1
$c = Card; Same 'caught in the corner' "$($c.Left - $work.Left) $($c.Top - $work.Top)" "$gap $gap"
$corner = $c.Left, $c.Top
$h = Height; Drag 519 ($h - 5) 619 ($h + 36); Picture 'making it larger'; Release; Start-Sleep 1; $c = Card 1.19; Same 'made larger' ((Saved).zoom) 1.19
$enlarged = Card 1.19; $h = $enlarged.Bottom - $enlarged.Top; Drag 618 ($h - 5) 518 ($h - 45); Release; Start-Sleep 1; Same 'back to the usual size' ((Saved).zoom) 1
Drag 177 20 363 ($work.Bottom - $corner[1] - (Height) - $gap + 20 + 4); Release; Start-Sleep 1
$c = Card; Same 'caught at the lower edge' ($work.Bottom - $c.Bottom) $gap
$corner = $c.Left, $c.Top; Click 262 82; Picture 'opens upward'; $d = Card; Same 'the lower edge stays' ($work.Bottom - $d.Bottom) $gap
if ($d.Top -ge $c.Top) { throw 'The card should have grown upward' }
$corner = $d.Left, $d.Top; Click 262 82
$c = Card; $corner = $c.Left, $c.Top; Drag 177 20 (300 - $c.Left + 177) (60 - $c.Top + 20); Release; Start-Sleep 1
$corner = 300, 60

# Shaken from side to side, the card is a snow globe for five seconds. Carried slowly, it is not.
function Globe { @(Frames | Where-Object Title -eq 'QuotaGlass confetti').Count }
Point 177 20; Press; foreach ($x in 200, 230, 200, 177, 150, 177) { Point $x 20; Start-Sleep -Milliseconds 700 }; Same 'carried slowly' (Globe) 0
# A busy machine joins moves that come too close together, and a swing would be lost.
foreach ($i in 1..4) { foreach ($x in 200, 235, 270, 235, 200, 165) { Point $x 20; Start-Sleep -Milliseconds 20 } }
Point 177 20; Same 'shaken' (Globe) 1; Start-Sleep -Milliseconds 700; Picture 'shaken'; Release; Start-Sleep 1; Work $p 'shaken' 2; Picture 'shaken, settling'
Start-Sleep 4; Same 'settled' (Globe) 0; Work $p 'after the shake' 3
$c = Card; Same 'the card is back' "$($c.Left) $($c.Top)" '300 60'

# The same in the panel from the tray, which has the keyboard: Escape first ends the drag, then closes the panel.
Start-Process $Program; Start-Sleep 3; Windows 'panel opened' 3
$f = Frames | Where-Object { $_.Title -like 'QuotaGlass *%*' }; $corner = ($f.Left + 28), ($f.Top + 28)
Drag 262 82 25 85; Picture 'tray panel, before escape'; Key 0x1B; Start-Sleep 1; Release; Picture 'tray panel, after escape'
Expect 'escape in the tray panel' 'ring' $usual; Windows 'after the first escape' 3
Key 0x1B; Start-Sleep 1; Windows 'after the second escape' 2
$p.Refresh(); $line = 'after dragging and opening: peak private {0:N1} MB, peak working set {1:N1} MB' -f ($p.PeakPagedMemorySize64 / 1MB), ($p.PeakWorkingSet64 / 1MB)
$line; Add-Content (Join-Path $Out 'memory.txt') $line
Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') | Tee-Object (Join-Path $Out 'settings.json')
Memory $p 'card alone'; Start-Sleep 5; Stop $p

}
# ---- Other resolutions and scales ----

Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Display {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] public struct Mode {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name; public short Spec, Driver, Size, Extra; public int Fields, X, Y, Orientation, Fixed;
        public short Color, Duplex, YRes, TT, Collate; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form; public short LogPixels;
        public int Bits, Width, Height, Flags, Hertz, A, B, C, D, E, F, G, H; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string d, int n, ref Mode m);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsW(ref Mode m, int f);
    public static string Modes() { var m = new Mode(); m.Size = (short)Marshal.SizeOf(m); var all = new System.Collections.Generic.SortedSet<string>(); for (int i = 0; EnumDisplaySettingsW(null, i, ref m); i++) all.Add(m.Width + "x" + m.Height); return string.Join(" ", all); }
    public static int Set(int w, int h) { var m = new Mode(); m.Size = (short)Marshal.SizeOf(m); EnumDisplaySettingsW(null, -1, ref m); m.Width = w; m.Height = h; m.Fields = 0x180000; return ChangeDisplaySettingsW(ref m, 0); }
    [StructLayout(LayoutKind.Sequential)] struct Head { public int Type, Size; public uint Low; public int High; public uint Id; }
    [StructLayout(LayoutKind.Sequential)] struct Get { public Head H; public int Min, Current, Max; }
    [StructLayout(LayoutKind.Sequential)] struct Put { public Head H; public int Step; }
    [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint f, out uint p, out uint m);
    [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint f, ref uint p, byte[] path, ref uint m, byte[] mode, IntPtr t);
    [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref Get g);
    [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(ref Put p);
    // The call the Settings app uses. Steps are counted from the recommended scale.
    public static string Scale(int step) {
        uint p, m; GetDisplayConfigBufferSizes(2, out p, out m); var path = new byte[p * 72]; var mode = new byte[m * 64];
        int r = QueryDisplayConfig(2, ref p, path, ref m, mode, IntPtr.Zero); if (r != 0) return "no displays: " + r;
        var h = new Head { Low = BitConverter.ToUInt32(path, 0), High = BitConverter.ToInt32(path, 4), Id = BitConverter.ToUInt32(path, 8) };
        var g = new Get { H = h }; g.H.Type = -3; g.H.Size = Marshal.SizeOf(g); r = DisplayConfigGetDeviceInfo(ref g); if (r != 0) return "no scales: " + r;
        if (step > g.Max) return "only up to step " + g.Max;
        var s = new Put { H = h, Step = step }; s.H.Type = -4; s.H.Size = Marshal.SizeOf(s); r = DisplayConfigSetDeviceInfo(ref s); return r == 0 ? "set" : "refused: " + r; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr m, int kind, out int x, out int y);
    public static int Dpi(IntPtr w) { int x, y; GetDpiForMonitor(MonitorFromWindow(w, 2), 0, out x, out y); return x; }
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr w, int f);
    [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr m, int[] i);
    /// Work area of the window's screen, in real pixels.
    public static int[] Work(IntPtr w) { var i = new int[10]; i[0] = 40; GetMonitorInfoW(MonitorFromWindow(w, 2), i); return new[] { i[5], i[6], i[7], i[8] }; }
}
'@
# The distance from the chosen side and edge, in points.
function Away($right, $bottom) {
    $old = [Display]::SetThreadDpiAwarenessContext([IntPtr]-4)
    $f = Frames | Where-Object Title -eq 'QuotaGlass' | Select-Object -First 1
    $dpi = [Display]::Dpi($f.Window) / 96; $w = [Display]::Work($f.Window); $m = 28 * $dpi
    [void][Display]::SetThreadDpiAwarenessContext($old)
    $x = if ($right) { $w[2] - $f.Right + $m } else { $f.Left + $m - $w[0] }
    $y = if ($bottom) { $w[3] - $f.Bottom + $m } else { $f.Top + $m - $w[1] }
    '{0:N0} {1:N0}' -f ($x / $dpi), ($y / $dpi)
}
$start = [System.Windows.Forms.SystemInformation]::PrimaryMonitorSize
Note "display modes: $([Display]::Modes())"
if (Runs 'screens') {
foreach ($spot in @{ name = 'upper right'; fromRight = $true; growsUp = $false }, @{ name = 'lower right'; fromRight = $true; growsUp = $true }, @{ name = 'lower left'; fromRight = $false; growsUp = $true }) {
    # A screen that is not there, as after unplugging it: the card comes to the main one.
    Settings (@{ opened = $true; showAll = $true; inFront = $true; place = @{ screen = '\\.\DISPLAY99'; x = 40; y = 24; fromRight = $spot.fromRight; growsUp = $spot.growsUp } } | ConvertTo-Json)
    $p = Start-Process $Program -PassThru; Start-Sleep 4
    Same "$($spot.name), its screen unplugged" (Away $spot.fromRight $spot.growsUp) '40 24'
    foreach ($size in (1920, 1080), (1280, 720), (800, 600), ($start.Width, $start.Height)) {
        $done = [Display]::Set($size[0], $size[1])
        if ($done -ne 0) { Note "$($size -join 'x') is not possible here: $done"; continue }
        Start-Sleep 4; Same "$($spot.name) at $($size -join 'x')" (Away $spot.fromRight $spot.growsUp) '40 24'
        Picture "$($spot.name) at $($size -join 'x')"
    }
    if ([Display]::Set(1920, 1080) -eq 0) {
        Start-Sleep 3
        foreach ($step in 1, 2, 0) {
            $done = [Display]::Scale($step); Start-Sleep 4
            $old = [Display]::SetThreadDpiAwarenessContext([IntPtr]-4); $dpi = [Display]::Dpi((Frames | Where-Object Title -eq 'QuotaGlass' | Select-Object -First 1).Window); [void][Display]::SetThreadDpiAwarenessContext($old)
            Same "$($spot.name) at 1920x1080, scale step $step ($done, $dpi dpi)" (Away $spot.fromRight $spot.growsUp) '40 24'
            if ($step) { Picture "$($spot.name), scale step $step" }
        }
        [void][Display]::Set($start.Width, $start.Height); Start-Sleep 3
    }
    Same "$($spot.name), all as before" (Away $spot.fromRight $spot.growsUp) '40 24'
    Stop $p
}

}
# ---- Updates ----

if (Runs 'updates') {
$home2 = Join-Path $env:TEMP ('installed-' + [guid]::NewGuid()); New-Item -ItemType Directory $home2 | Out-Null
$installed = Join-Path $home2 'QuotaGlass.exe'
function Hash($file) { (Get-FileHash $file).Hash.ToLower() }
function Running($file) { Get-Process QuotaGlass -ErrorAction SilentlyContinue | Where-Object Path -eq $file }
$staged = Join-Path $env:QUOTAGLASS_DATA_DIR 'updates\QuotaGlass.exe'; New-Item -ItemType Directory -Force (Split-Path $staged) | Out-Null

# Only a file that matches the release it came from is put in place, so say which one this is.
if ((Get-Content (Join-Path $PSScriptRoot '..\Cargo.toml') -Raw) -notmatch '(?m)^version = "(\d+)\.(\d+)\.(\d+)"') { throw 'No version in Cargo.toml' }
$middle = if ([int]$Matches[1] -ge 2026) { '{0:0000}' -f [int]$Matches[2] } else { $Matches[2] }
$public = "$($Matches[1]).$middle.$($Matches[3])"
function Released($digest) {
    @{ Found = @{ version = $public; notes = ''; tag = "v$public"; digest = $digest } } | ConvertTo-Json |
        Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'updates\answer.json') -Encoding utf8NoBOM
}

# The new program takes the place of an old one. A byte at the end tells them apart.
Copy-Item $Program $installed; Add-Content $installed 'x' -NoNewline; Copy-Item $Program $staged
Settings (@{ opened = $true; showAll = $true; inFront = $true; look = @{ layout = 'gauge'; order = 'claude', 'codex', 'antigravity' }; place = @{ screen = '\\.\DISPLAY99'; x = 70; y = 90; fromRight = $true; growsUp = $false } } | ConvertTo-Json)
$old = Start-Process $installed -PassThru; Start-Sleep 4; $before = "$(Away $true $false), $((Saved).look.layout), $((Saved).look.order -join ' ')"
# A file that is not the released one changes nothing, and the old program comes back by itself.
$was = Hash $installed; Released ('0' * 64)
$swap = Start-Process $staged -ArgumentList '--apply-update', $old.Id, ('"' + $installed + '"') -PassThru; Start-Sleep 1; Stop $old
if (!$swap.WaitForExit(30000)) { throw 'The refused update did not end by itself' }
Start-Sleep 4; Same 'a file that was not released is refused' (Hash $installed) $was
$old = Running $installed; Same 'the old program is back' @($old).Count 1
Released (Hash $staged)
$swap = Start-Process $staged -ArgumentList '--apply-update', $old.Id, ('"' + $installed + '"') -PassThru; Start-Sleep 1; Stop $old
$swap.WaitForExit(30000) | Out-Null
Same 'the new version is in place' (Hash $installed) (Hash $Program); Same 'nothing is left over' @(Get-ChildItem $home2).Count 1
Same 'the card is where it was' "$(Away $true $false), $((Saved).look.layout), $((Saved).look.order -join ' ')" $before
Start-Sleep 1; Picture 'updated'; $new = Running $installed; Same 'the new version runs' @($new).Count 1

# It does not start, here because another one is running: the old program comes back.
$second = Join-Path $home2 'Second.exe'; Copy-Item $Program $second; Add-Content $second 'y' -NoNewline; $before = Hash $second
Released (Hash $staged)
$swap = Start-Process $staged -ArgumentList '--apply-update', 999999, ('"' + $second + '"') -PassThru; Start-Sleep 5; Picture 'not updated'
$windows = @(Get-Process | Where-Object { $_.MainWindowTitle -eq 'QuotaGlass' -and $_.MainWindowHandle -ne 0 -and $_.ProcessName -eq 'QuotaGlass' -and $_.Path -eq $staged })
Same 'no box to click away' $windows.Count 0
Same 'the old version is back' (Hash $second) $before; Same 'nothing is left over' @(Get-ChildItem $home2).Count 2
if (!$swap.WaitForExit(20000)) { throw 'The update did not end by itself' }; Stop $new

# A real one from GitHub, as if this were 0.4.0.
. {
    # Switched to manual: one line, and what is new after a click on it.
    $env:QUOTAGLASS_VERSION = '0.4.0'; Settings '{"opened":true,"zoom":1,"offDesktop":true,"manualUpdates":true}'; Copy-Item $Program $installed -Force
    $old = Start-Process $installed -PassThru; Start-Sleep 25
    $f = Frames | Where-Object Title -like '*可以更新了*' | Select-Object -First 1; if (!$f) { Picture 'failed'; throw 'No word of the new version' }
    Picture 'update found'; $corner = $f.Left, $f.Top; Click (($f.Right - $f.Left) / 2) (($f.Bottom - $f.Top) / 2); Picture 'what is new'
    Stop $old
    # As it comes: not a word, not while the pointer is on the card, and then by itself.
    Settings '{"opened":true,"zoom":1}'
    $old = Start-Process $installed -PassThru; Start-Sleep 4; $c = Card; $corner = $c.Left, $c.Top; Point 177 20
    Start-Sleep 110; Same 'waits while the pointer is on the card' $old.HasExited $false
    $ready = Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'updates\ready.json') -Raw | ConvertFrom-Json
    $fetched = Join-Path $env:QUOTAGLASS_DATA_DIR "updates\QuotaGlass-$($ready.version)-$($ready.digest)-$($ready.nonce).exe"
    Same 'downloaded and quiet' "$(Test-Path $fetched) $(@(Frames).Count) windows" 'True 2 windows'; Picture 'downloaded'
    Point 177 400; $clock = [Diagnostics.Stopwatch]::StartNew()
    if (!$old.WaitForExit(120000)) { Picture 'failed'; throw 'The update did not start' }
    Note ('installed {0:N0} s after the pointer left' -f $clock.Elapsed.TotalSeconds)
    Start-Sleep 12; Picture 'updated from GitHub'
    $env:QUOTAGLASS_VERSION = $null
    $answer = Get-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'updates\answer.json') -Raw | ConvertFrom-Json
    Same 'the released file is installed' (Hash $installed) $answer.Found.digest
    Running $installed | ForEach-Object { Stop $_ }

    # Asked for in the menu, with nothing done by itself: it says so at once, fetches the new version and puts it in place.
    function Ask($process) {
        # A window of the runner's own can lie over the card.
        ClearDesktop
        $c = Card; $script:corner = $c.Left, $c.Top; Point 177 20
        [Look.User]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [Look.User]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1; Picture 'menu, update now'
        # More settings, and the last line there.
        Up 2; EnterSubmenu; Key 0x23; Picture 'menu, look for an update'; Key 0x0D
        # A quick download is over before anyone can read that it runs. What the sheet says, in order, until the program leaves or has nothing new to say.
        $said = @(); $clock = [Diagnostics.Stopwatch]::StartNew()
        while (!$process.HasExited -and $clock.Elapsed.TotalSeconds -lt 40) {
            foreach ($t in (Frames).Title | Where-Object { $_ -match '更新|下载|最新|新版|GitHub' }) {
                if ($said -contains $t -or $t -match '可以更新了') { continue }
                $said += $t; Start-Sleep -Milliseconds 1300; Picture "update now, line $($said.Count)"
                # Asking is not installing: that takes the second button of the sheet.
                if ($t -match '^新版') { Key 0x09; Key 0x09; Key 0x0D }
            }
            Start-Sleep -Milliseconds 30
        }
        $said -join ' / '
    }
    $env:QUOTAGLASS_VERSION = '0.4.0'; Settings '{"opened":true,"zoom":1,"manualUpdates":true}'; Copy-Item $Program $installed -Force
    $old = Start-Process $installed -PassThru; Start-Sleep 4; $said = Ask $old
    Same 'asked for an update' ($said -match '^正在检查更新 / 新版 [0-9.]+( / 正在下载 [0-9.]+)?$') $true; Same 'and it was installed' $old.HasExited $true
    Start-Sleep 12; Same 'the released file is installed again' (Hash $installed) $answer.Found.digest; Running $installed | ForEach-Object { Stop $_ }
    # The same when GitHub's API refuses, which it does after 60 questions an hour from one address.
    $env:QUOTAGLASS_WITHOUT_API = '1'; $env:QUOTAGLASS_VERSION = '0.4.0'; Settings '{"opened":true,"zoom":1,"manualUpdates":true}'; Copy-Item $Program $installed -Force
    $old = Start-Process $installed -PassThru; Start-Sleep 4; $said = Ask $old
    Same 'asked for an update without the API' ($said -match '^正在检查更新 / 新版 [0-9.]+( / 正在下载 [0-9.]+)?$') $true; Same 'and it was installed' $old.HasExited $true
    Start-Sleep 12; Same 'the released file is installed once more' (Hash $installed) $answer.Found.digest; Running $installed | ForEach-Object { Stop $_ }
    $env:QUOTAGLASS_VERSION = '9999.1231.1'; $old = Start-Process $Program -PassThru; Start-Sleep 4; Same 'nothing newer' (Ask $old) '正在检查更新 / 已经是最新版'; Stop $old
    $env:QUOTAGLASS_VERSION = $null; $env:QUOTAGLASS_WITHOUT_API = $null
}

}
if (Runs 'pictures') {
# The machine's own console would lie on the card.
Wallpaper $bright; CloseMessage; ClearDesktop
function Scenario($name) { '"' + (Join-Path (Resolve-Path $Scenarios) "$name.json") + '"' }
foreach ($name in '展开明细', '快用完了') {
    $p = Start-Process $Program -ArgumentList '--state', (Scenario $name) -PassThru
    Start-Sleep 3; Picture $name; Memory $p $name; Stop $p
}

foreach ($layout in 'gauge', 'hero') {
    $p = Start-Process $Program -ArgumentList '--demo', '--zoom', '1.5', '--layout', $layout, '--date', '2027-06-23' -PassThru
    Start-Sleep 3; Picture "popup $layout"; Stop $p
}
$p = Start-Process $Program -ArgumentList '--demo', '--date', '2026-12-25' -PassThru
Start-Sleep 2; Work $p 'festival, moving' 3; Picture 'festival'; Start-Sleep 5; Work $p 'festival, at rest' 5; Stop $p

foreach ($day in '2027-02-06', '2027-09-15', '2027-10-31', '2027-06-01') {
    $p = Start-Process $Program -ArgumentList '--demo', '--zoom', '1.25', '--date', $day -PassThru
    Start-Sleep 4; Picture "festival $day"; Stop $p
}

# The rings fill up in about a second, then the marks fly.
$p = Start-Process $Program -ArgumentList '--state', (Scenario '每周到点重置') -PassThru
Start-Sleep -Milliseconds 1200; Work $p 'confetti' 0.8; Picture 'confetti'; Start-Sleep 1; Picture 'capsule'; Start-Sleep 9; Picture 'after confetti'; Stop $p

# ---- The pictures in the README: an ordinary day, three providers with made-up readings ----

$env:QUOTAGLASS_DATA_DIR = Join-Path $env:TEMP ('quotaglass-' + [guid]::NewGuid())
New-Item -ItemType Directory $env:QUOTAGLASS_DATA_DIR | Out-Null
SaveCodex
'{"quota":{"gemini-5h":{"remaining_fraction":0.82,"reset_in_seconds":15900},"gemini-weekly":{"remaining_fraction":0.91,"reset_in_seconds":500000}}}' | & $Program --antigravity-status | Out-Null
$reply | & $Program --claude-status | Out-Null
[void][Display]::Set(1920, 1080); Start-Sleep 3
function Portrait($name, $x = 100, $y = 900, $wait = 2000) {
    if ($wait) { [void][Look.User]::SetCursorPos($x, $y); Start-Sleep -Milliseconds $wait }
    $c = Card 1.5; [int]$w = $c.Right - $c.Left + 160; [int]$h = $c.Bottom - $c.Top + 160
    $image = New-Object System.Drawing.Bitmap $w, $h
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen([int]$c.Left - 80, [int]$c.Top - 80, 0, 0, $image.Size)
    $image.Save((Join-Path $Out "$name.png"))
}
# The other two colors, and one that changes with the dial that was opened, also after a new start.
foreach ($color in 'blue', 'orange', 'follows') {
    $follows = if ($color -eq 'follows') { ',"backgroundFollows":true' }
    $mood = if ($follows) { 'warm' } else { $color }
    Settings ('{"opened":true,"zoom":1.5,"background":"' + $mood + '"' + $follows + ',"place":{"screen":"","x":567,"y":200,"fromRight":false,"growsUp":false}}')
    $p = Start-Process $Program -ArgumentList '--date', '2027-03-02' -PassThru
    Start-Sleep 8; $c = Card 1.5; $corner = $c.Left, $c.Top
    Portrait "$color card"; Click 393 123; Portrait "$color detail"; Click 393 123; Portrait "$color closed"
    Same "$color, lit by" (Saved).look.lit $(if ($follows) { 'claude' })
    Stop $p
    if ($follows) { $p = Start-Process $Program -ArgumentList '--date', '2027-03-02' -PassThru; Start-Sleep 8; Portrait "$color again"; Stop $p }
}
# Both kinds of background from the same angle.
foreach ($mood in 'warm', 'deep') {
    $folder = @{ warm = 'readme'; deep = 'deep' }[$mood]
    Settings ('{"opened":true,"zoom":1.5,"background":"' + $mood + '","place":{"screen":"","x":567,"y":200,"fromRight":false,"growsUp":false}}')
    $p = Start-Process $Program -ArgumentList '--date', '2027-03-02' -PassThru
    Start-Sleep 12
    Portrait "$folder card"
    # Open or closed, the card keeps its color.
    $c = Card 1.5; $corner = $c.Left, $c.Top
    foreach ($x in 140, 393, 646) { Click $x 123; Portrait "$folder $x, detail"; Click $x 123; Portrait "$folder $x, closed" }
    $c = Card 1.5; $corner = $c.Left, $c.Top; Click 393 123; Portrait "$folder detail"
    foreach ($paper in $white, $dark, $grey) {
        $name = "$folder " + [IO.Path]::GetFileNameWithoutExtension($paper)
        Wallpaper $paper; Portrait "$name, detail"; Click 393 123; Portrait $name; Click 393 123
    }
    Wallpaper $bright
    # From one detail to the next: while the light goes over, and once it is there.
    Point 140 123; Press; Release; Start-Sleep -Milliseconds 100; Portrait "$folder switching" -wait 0
    Portrait "$folder switched"
    # Over the refresh button, with a dial held down, and while the dials change places.
    $c = Card 1.5; Portrait "$folder over refresh" ($c.Right - 88) ($c.Top + 274)
    Point 140 123; Press; Start-Sleep -Milliseconds 500; Portrait "$folder pressed" -wait 0; Release; Start-Sleep 1
    if (((Card 1.5).Bottom - $c.Top) -gt 300) { Click 140 123 }
    $x = ($c.Right - $c.Left) / 2; $y = (Card 1.5).Bottom - $c.Top - 10
    Point ($x + 24) $y; Start-Sleep -Milliseconds 600; Portrait "$folder dots" -wait 0
    Press; Release; Start-Sleep -Milliseconds 60; Portrait "$folder rearranging" -wait 0
    Portrait "$folder rearranged"
    Same "$mood is remembered" (Saved).background $mood
    $c = Card 1.5; $corner = $c.Left, $c.Top
    Drag 265 60 (265 - $c.Left + 24) (60 - $c.Top + 27); Start-Sleep -Milliseconds 300; Picture "$folder in the hand"; Release; Start-Sleep 1; Picture "$folder landed"
    $c = Card 1.5; Same "$mood, landed" "$($c.Left) $($c.Top)" '16 16'
    Work $p "$mood, at rest" 3; Memory $p "$mood, after all this"
    if ($mood -eq 'warm') {
        # Left alone, it lets go of its pixels. Windows still shows them, and the next touch draws them again.
        Portrait 'before the rest'; Start-Sleep 65; Portrait 'resting'; Memory $p 'resting'; Work $p 'resting' 40
        Portrait 'touched after the rest' ($c.Left + 180) ($c.Top + 120) 700; Memory $p 'touched after the rest'
    }
    Stop $p
}
[void][Display]::Set($start.Width, $start.Height)
}
