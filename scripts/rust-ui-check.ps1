param([string]$Executable = '.codex-cache/releases/JayXTerm-Rust-0.1.0-windows-x64/JayXTerm.exe')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$nativeExe = (Resolve-Path -LiteralPath $Executable).Path
$nativeRun = Join-Path (Get-Location) ('.codex-cache/native-release-ui-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
foreach ($scene in 'welcome','settings','session','terminal') {
    $nativeProfile = Join-Path $nativeRun $scene
    New-Item -ItemType Directory -Force -Path $nativeProfile | Out-Null
    $nativeResult = Join-Path $nativeProfile 'result.txt'
    $nativeArguments = @('--profile', ('"' + $nativeProfile + '"'), '--smoke-result', ('"' + $nativeResult + '"'))
    if ($scene -eq 'welcome') { $nativeArguments += '--smoke-welcome' }
    elseif ($scene -ne 'terminal') { $nativeArguments += @('--smoke-dialog', $scene) }
    $nativeProcess = Start-Process -FilePath $nativeExe -ArgumentList $nativeArguments -WindowStyle Hidden -PassThru
    if (-not $nativeProcess.WaitForExit(65000)) { $nativeProcess.Kill(); throw "Native UI timed out: $scene" }
    if ($nativeProcess.ExitCode -ne 0) { throw "Native UI failed: $scene" }
    $expected = if ($scene -eq 'terminal') { 'native-ui-four-pane-move-pty-ok' } else { 'native-ui-welcome-ok' }
    if ((Get-Content -LiteralPath $nativeResult -Raw) -ne $expected -or -not (Test-Path -LiteralPath (Join-Path $nativeProfile 'result.png'))) { throw "Native UI check failed: $scene" }
    Write-Output "PASS: $scene ($nativeProfile)"
}
