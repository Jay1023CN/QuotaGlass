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

# A stand-in Codex, installed the way npm does it, and one reply from Claude Code.
$codex = Join-Path $env:TEMP 'codex.cmd'
Set-Content $codex ('@node "{0}" %*' -f (Join-Path $PSScriptRoot 'fake-codex.mjs'))
$env:QUOTAGLASS_CODEX = $codex
$soon = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$reply = '{"rate_limits":{"five_hour":{"used_percentage":22,"resets_at":' + ($soon + 11000) + '},"seven_day":{"used_percentage":51,"resets_at":' + ($soon + 200000) + '}}}'
'Claude Code shows: ' + ($reply | & $Program --claude-status | Out-String)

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
$left = @(Get-CimInstance Win32_Process -Filter "Name='node.exe'" | Where-Object CommandLine -like '*fake-codex*')
if ($left.Count) { throw 'A refresh left its tools running' }
Stop $live

# Pinned, in front so the runner's own window does not hide it.
Set-Content (Join-Path $env:QUOTAGLASS_DATA_DIR 'settings.json') '{"pinned":[420,40],"inFront":true,"opened":true}'
$p = Start-Process $Program -PassThru
Start-Sleep 5; Picture 'pinned'; Memory $p 'pinned'; Stop $p

$shots = @(Get-ChildItem $Scenarios -Filter *.json | Where-Object { $_.BaseName -in '展开明细', '快用完了' })
foreach ($file in $shots) {
    $p = Start-Process $Program -ArgumentList '--state', ('"' + $file.FullName + '"') -PassThru
    Start-Sleep 3; Picture $file.BaseName; Memory $p $file.BaseName; Stop $p
}
$p = Start-Process $Program -ArgumentList '--demo', '--date', '2026-12-25' -PassThru
Start-Sleep -Milliseconds 2800; Picture 'festival'; Memory $p 'festival, moving'; Stop $p
