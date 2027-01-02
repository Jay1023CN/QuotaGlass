$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$case = $env:AUDIT_CASE
$heads = @{
  baseline='0f0a10b9271266414b50d482b658ce27a31edc37'
  pr63='ed3b4d07b0f98f05eaabf92c3581184ba37a0388'
  pr64='faba9d4f37f298f4792d0ed4400354bc7bc4bd55'
  pr65='031abed0148ef86ead2b88fa0b173fe569b7b628'
}
$ref = if ($case -eq 'baseline') { $heads[$case] } else { "refs/pull/$($case.Substring(2))/head" }
$source = Join-Path $env:RUNNER_TEMP "quota-audit-$case"
git init "$source"
if ($LASTEXITCODE -ne 0) { throw 'git init failed' }
git -C "$source" remote add origin 'https://github.com/Jay1023CN/QuotaGlass.git'
git -C "$source" fetch --depth 1 origin "$ref"
if ($LASTEXITCODE -ne 0) { throw 'git fetch failed' }
git -C "$source" checkout --detach FETCH_HEAD
if ($LASTEXITCODE -ne 0 -or (git -C "$source" rev-parse HEAD) -ne $heads[$case]) { throw 'Immutable source mismatch' }
Write-Host "SOURCE VERIFIED: $case $($heads[$case])"
$env:QUOTAGLASS_DATA_DIR = Join-Path $env:RUNNER_TEMP 'quota-audit-synthetic-data'
$env:CODEX_HOME = Join-Path $env:RUNNER_TEMP 'quota-audit-synthetic-codex'
$env:CLAUDE_CONFIG_DIR = Join-Path $env:RUNNER_TEMP 'quota-audit-synthetic-claude'
New-Item -ItemType Directory -Force $env:QUOTAGLASS_DATA_DIR,$env:CODEX_HOME,$env:CLAUDE_CONFIG_DIR | Out-Null
function Inject-ModuleTest([string]$filename) {
  $file = Join-Path $source "windows/src/$filename"
  $content = [IO.File]::ReadAllText($file)
  $last = $content.LastIndexOf('}')
  if ($last -lt 0 -or -not $content.Contains('mod tests {')) { throw 'Test module not found' }
  $test = [IO.File]::ReadAllText((Join-Path $PSScriptRoot $filename))
  [IO.File]::WriteAllText($file, $content.Insert($last, $test), [Text.UTF8Encoding]::new($false))
}
function Audit-Cargo([string]$name,[string[]]$arguments,[bool]$expectedFailure=$false) {
  $logfile = Join-Path $env:RUNNER_TEMP "$case-$name.log"
  & cargo @arguments 2>&1 | Tee-Object -FilePath $logfile | Out-Host
  $code = $LASTEXITCODE
  $log = Get-Content -LiteralPath $logfile -Raw
  $summary = [regex]::Match($log,'test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored')
  if (-not $summary.Success -or ([int]$summary.Groups[2].Value + [int]$summary.Groups[3].Value -eq 0)) { throw "No tests ran or compilation failed: $name" }
  Write-Host "AUDIT RESULT $case $name exit=$code $($summary.Value)"
  Add-Content -Path $env:GITHUB_STEP_SUMMARY -Value "$case : $name : $($summary.Value)"
  if (($code -ne 0) -and -not $expectedFailure) { $script:failure=$true }
  if (($code -eq 0) -and $expectedFailure) { Write-Warning "The baseline did not reproduce $name; inspect output rather than claiming a fix." }
}
$script:failure=$false
if ($case -in @('baseline','pr63')) { Inject-ModuleTest 'panel.rs'; Inject-ModuleTest 'menu.rs' }
if ($case -in @('baseline','pr64')) { Inject-ModuleTest 'codex.rs'; Inject-ModuleTest 'sources.rs' }
if ($case -in @('baseline','pr65')) {
  $f=Join-Path $source 'windows/tests/reset_freshness.rs'
  [IO.File]::AppendAllText($f, [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'reset.rs')), [Text.UTF8Encoding]::new($false))
}
Push-Location (Join-Path $source 'windows')
try {
  if ($case -in @('baseline','pr63','pr64')) {
    Audit-Cargo 'geometry-and-cache' @('test','--locked','--lib','audit_','--','--nocapture','--test-threads=1') ($case -eq 'baseline')
  }
  if ($case -in @('baseline','pr65')) {
    Audit-Cargo 'reset-risk' @('test','--locked','--test','reset_freshness','audit_pr65_','--','--nocapture','--test-threads=1') ($case -eq 'baseline')
  }
  if ($case -ne 'baseline') {
    Audit-Cargo 'existing-library-regression' @('test','--locked','--lib','--','--skip','audit_','--test-threads=1')
  }
} finally { Pop-Location }
if ($script:failure) { throw 'Candidate audit detected failure; read named test results.' }
