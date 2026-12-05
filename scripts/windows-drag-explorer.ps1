param([string]$Folder, [ValidateSet('open','close')][string]$Action, [int]$X=1050, [int]$Y=50)
$ErrorActionPreference = 'Stop'
$resolved = (Resolve-Path -LiteralPath $Folder).Path
$workspace = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../.codex-cache/qa')).Path
if (-not $resolved.StartsWith($workspace + '\', [StringComparison]::OrdinalIgnoreCase)) { throw 'Not a test folder' }
$shell = New-Object -ComObject Shell.Application
function Find-TestWindow {
  foreach ($window in @($shell.Windows())) {
    try { if ($window.Document.Folder.Self.Path -eq $resolved) { return $window } } catch {}
  }
}
if ($Action -eq 'close') { $window = Find-TestWindow; if ($window) { $window.Quit() }; exit }
$shell.Open($resolved)
for ($i=0; $i -lt 100; $i++) { $window = Find-TestWindow; if ($window) { break }; Start-Sleep -Milliseconds 50 }
if (-not $window) { throw 'Explorer did not open the test folder' }
$window.Left=$X; $window.Top=$Y; $window.Width=700; $window.Height=650
Start-Sleep -Milliseconds 500
@{x=[int]($window.Left+520);y=[int]($window.Top+450)} | ConvertTo-Json -Compress
