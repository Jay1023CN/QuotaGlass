# Windows PowerShell 5.1. Exercise only Read-Cycles, without opening Gemini.
param([string]$SourcePath = (Join-Path $PSScriptRoot '../src/gemini.ps1'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$type = [Windows.Automation.ControlType]
$source = Get-Content $SourcePath -Raw -Encoding UTF8
$ast = [scriptblock]::Create($source).Ast
$reader = $ast.Find({
    param($node)
    $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Read-Cycles'
}, $false)
. ([scriptblock]::Create($reader.Extent.Text))

function Find-Item {
    $list = [pscustomobject]@{ Current = @{ ControlType = $type::List } }
    $list | Add-Member ScriptMethod FindAll {
        foreach ($name in $rows) { [pscustomobject]@{ Current = @{ Name = $name } } }
    }
    $list
}

$now = [DateTime]::Now
$short = $now.AddHours(2).ToString('HH:mm', [cultureinfo]::InvariantCulture)
$week = $now.AddDays(2).ToString('M月d日HH:mm', [cultureinfo]::InvariantCulture)
$current = "当前用量 已使用 0% 重置时间：$short"
$weekly = "每周限额 已使用 100% 重置时间: $week"
$rows = @($current, $weekly)
$result = @(Read-Cycles $null)
if ($result.Count -ne 2 -or $result[0] -notmatch '^300 0 \d+$' -or $result[1] -notmatch '^10080 100 \d+$') {
    throw "Unexpected valid cycles: $result"
}

$failures = @()
foreach ($bad in @(
    "当前用量 已使用 5% 已使用 95% 重置时间：$short",
    "当前用量 已使用 5% 每周限额 重置时间：$short",
    "当前用量 使用 AI 点数 已使用 95% 重置时间：$short",
    "每周限额 Antigravity 已使用 95% 重置时间：$week",
    "每周限额 已使用 5% 重置时间：$week 重置时间：$week"
)) {
    $rows = @($bad, $weekly)
    $result = @(Read-Cycles $null)
    if ($result.Count -ne 1 -or $result[0] -notmatch '^10080 100 \d+$') {
        $failures += "$bad -> $result"
    }
}
if ($failures.Count) { throw "Ambiguous rows affected cycle readings ($($failures.Count)): $($failures -join '; ')" }
