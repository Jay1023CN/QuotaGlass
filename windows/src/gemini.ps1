# Use the running desktop client's accessibility tree, without activating it or sending keystrokes.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$a = [Windows.Automation.AutomationElement]
$scope = [Windows.Automation.TreeScope]::Descendants
$type = [Windows.Automation.ControlType]
$root = $a::FromHandle([IntPtr][long]$env:QG_GEMINI_HWND)
$process = Get-Process -Id $root.Current.ProcessId
if ($process.ProcessName -ne 'Gemini' -or !$process.Path.StartsWith(($env:LOCALAPPDATA + '\Google\Gemini\'),[StringComparison]::OrdinalIgnoreCase)) { return }
function Find-Item($parent, $name, $kind) {
    $byName = [Windows.Automation.PropertyCondition]::new($a::NameProperty,$name)
    $byType = [Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty,$kind)
    $parent.FindFirst($scope,[Windows.Automation.AndCondition]::new($byName,$byType))
}
function Find-ByType($parent,$kind) {
    $parent.FindAll($scope,[Windows.Automation.PropertyCondition]::new($a::ControlTypeProperty,$kind))
}
function Get-Page {
    foreach ($doc in (Find-ByType $root $type::Document)) {
        try {
            $url = $doc.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
            if ($url -match '^https://gemini\.google\.com/(app(?:/[A-Za-z0-9_-]+)?|usage)/?(?:\?.*)?$') {
                return [pscustomobject]@{doc=$doc; path=$Matches[1]}
            }
        } catch {}
    }
}
function Find-ReturnLink($doc,$path) {
    foreach ($link in (Find-ByType $doc $type::Hyperlink)) {
        try {
            $url = $link.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
            if ($url.Split('?')[0].TrimEnd('/') -ceq ('https://gemini.google.com/' + $path)) { return $link }
        } catch {}
    }
}
function Invoke-ItemAction($item) {
    try { $item.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() } catch {}
}
function Read-Cycles($document) {
    $list = Find-Item $document '用量周期' $type::List
    if (!$list -or $list.Current.ControlType -ne [Windows.Automation.ControlType]::List) { return }
    $now = [DateTime]::Now
    foreach ($item in $list.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Condition]::TrueCondition)) {
        $line = $item.Current.Name -replace '\s',''
        # A flattened list item can join unrelated labels. Never pair the
        # first usage value with another cycle's reset time.
        if ($line -match '使用AI点数|Antigravity' -or
            [regex]::Matches($line, '当前用量|每周限额').Count -ne 1 -or
            [regex]::Matches($line, '已使用').Count -ne 1 -or
            [regex]::Matches($line, '重置时间').Count -ne 1) { continue }
        if ($line -notmatch '已使用(\d{1,3})%') { continue }
        $used = [int]$Matches[1]
        if ($line -match '^当前用量.*重置时间[：:](\d{1,2}):(\d{2})') {
            $mins = 300
            $end = $now.Date.AddHours([int]$Matches[1]).AddMinutes([int]$Matches[2])
            if ($end -le $now) { $end = $end.AddDays(1) }
        } elseif ($line -match '^每周限额.*重置时间[：:](\d{1,2})月(\d{1,2})日(\d{1,2}):(\d{2})') {
            $mins = 10080
            $end = [DateTime]::new($now.Year,[int]$Matches[1],[int]$Matches[2],[int]$Matches[3],[int]$Matches[4],0)
            if ($end -le $now) { $end = $end.AddYears(1) }
        } else { continue }
        if ($end -le $now.AddMinutes($mins + 1) -and $used -le 100) {
            '{0} {1} {2}' -f $mins,$used,([DateTimeOffset]$end).ToUnixTimeMilliseconds()
        }
    }
}
for ($i=0; $i -lt 12; $i++) {
    $origin = Get-Page
    if ($origin) { break }
    Start-Sleep -Milliseconds 200
}
if (!$origin) { return }
if ($origin.path -eq 'usage') {
    for ($i=0; $i -lt 30; $i++) {
        $rows = @(Read-Cycles $origin.doc)
        if ($rows.Count -ge 2) { $rows; return }
        Start-Sleep -Milliseconds 200
    }
    return
}
# An empty composer and a known route back are both required. Never read the draft.
$editor = @(Find-ByType $origin.doc $type::Edit | Where-Object { $_.Current.ClassName -match 'ql-editor' })
if ($editor.Count -ne 1 -or $editor[0].Current.ClassName -notmatch 'ql-blank') { return }
if (!(Find-ReturnLink $origin.doc $origin.path)) { return }
foreach ($name in '停止生成回复','停止回答','停止生成','发送消息','移除附件','移除文件') {
    if (Find-Item $origin.doc $name $type::Button) { return }
}
$button = Find-Item $origin.doc '设置' $type::Button
if (!$button) { return }
$menu = $button.GetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern)
if ($menu.Current.ExpandCollapseState -ne 'Collapsed') { return }
try {
    $menu.Expand()
    for ($i=0; $i -lt 36; $i++) {
        Start-Sleep -Milliseconds 200
        $root = $a::FromHandle([IntPtr][long]$env:QG_GEMINI_HWND)
        $page = Get-Page
        if ($page.path -eq 'usage') { break }
        if ($page -and $page.path -cne $origin.path) { return }
        $item = Find-Item $root '用量限额' $type::MenuItem
        if (!$item -and ($i % 8 -eq 6) -and $menu.Current.ExpandCollapseState -eq 'Collapsed') { $menu.Expand() }
        if ($item -and ($i % 4 -eq 2) -and $editor[0].Current.ClassName -match 'ql-blank') { Invoke-ItemAction $item }
    }
    # A client suspended in the tray sometimes ignores the first navigation.
    # Retry once with a fresh accessibility tree only if it is still on the same page.
    if ($page.path -ceq $origin.path) { exit 3 }
    for ($i=0; $i -lt 48; $i++) {
        $page = Get-Page
        if (!$page) { Start-Sleep -Milliseconds 200; continue }
        if ($page.path -ne 'usage') { return }
        $rows = @(Read-Cycles $page.doc)
        if ($rows.Count -ge 2) { $rows; break }
        Start-Sleep -Milliseconds 200
    }
} finally {
    try { if ($menu.Current.ExpandCollapseState -eq 'Expanded') { $menu.Collapse() } } catch {}
    for ($i=0; $i -lt 5; $i++) {
        $page = Get-Page
        if ($page.path -ne 'usage') { break }
        $link = Find-ReturnLink $page.doc $origin.path
        if ($link) { Invoke-ItemAction $link }
        Start-Sleep -Milliseconds 850
    }
}
