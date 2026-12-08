param([ValidateSet('check','test','lint','lint-fix','build','run','package')][string]$Task = 'build')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$nativeRoot = (Get-Location).Path
$nativeCache = Join-Path $nativeRoot '.codex-cache'
if ($env:OS -eq 'Windows_NT') {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    $vsInstall = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $vsInstall) { throw 'Install Visual Studio Build Tools with Desktop development with C++.' }
    $vcvars = Join-Path $vsInstall.Trim() 'VC/Auxiliary/Build/vcvars64.bat'
    New-Item -ItemType Directory -Force -Path $nativeCache | Out-Null
    $environmentScript = Join-Path $nativeCache 'rust-build-environment.cmd'
    [IO.File]::WriteAllText($environmentScript, ('@call "' + $vcvars + '" >nul' + "`r`n@if errorlevel 1 exit /b 1`r`n@set`r`n"), [Text.Encoding]::Default)
    $buildEnvironment = & cmd.exe /d /c $environmentScript
    if ($LASTEXITCODE -ne 0) { throw 'Visual C++ environment initialization failed.' }
    foreach ($line in $buildEnvironment) {
        if ($line -match '^([^=]+)=(.*)$') { [Environment]::SetEnvironmentVariable($matches[1], $matches[2], 'Process') }
    }
    # OpenSSL needs a native Windows Perl. Keep the portable build dependency
    # in the repository cache; it is not installed system-wide or shipped.
    $nativePerl = Join-Path $nativeCache 'toolchains/strawberry/perl/bin/perl.exe'
    if (-not (Test-Path -LiteralPath $nativePerl)) {
        $toolDirectory = Join-Path $nativeCache 'toolchains'
        New-Item -ItemType Directory -Force -Path $toolDirectory | Out-Null
        $archive = Join-Path $toolDirectory 'strawberry-perl-5.40.5.1-64bit-portable.zip'
        if (-not (Test-Path -LiteralPath $archive)) {
            & curl.exe --fail --location --silent --show-error --output $archive 'https://github.com/StrawberryPerl/Perl-Dist-Strawberry/releases/download/SP_54051_64bit/strawberry-perl-5.40.5.1-64bit-portable.zip'
            if ($LASTEXITCODE -ne 0) { throw 'Portable Perl download failed.' }
        }
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '6619fe7eeef921ccddb4aac3972fb602a0c690a3074205b863ade998d7bc79a6') { throw 'Portable Perl SHA-256 mismatch.' }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $perlRoot = [IO.Path]::GetFullPath((Join-Path $toolDirectory 'strawberry'))
        $zip = [IO.Compression.ZipFile]::OpenRead($archive)
        try {
            foreach ($entry in $zip.Entries) {
                if (-not $entry.FullName.StartsWith('perl/')) { continue }
                $target = [IO.Path]::GetFullPath((Join-Path $perlRoot $entry.FullName))
                if (-not $target.StartsWith($perlRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid archive path.' }
                if (-not $entry.Name) { New-Item -ItemType Directory -Force -Path $target | Out-Null; continue }
                New-Item -ItemType Directory -Force -Path (Split-Path $target -Parent) | Out-Null
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target, $true)
            }
        } finally { $zip.Dispose() }
    }
    $env:PATH = (Split-Path $nativePerl -Parent) + ';' + $env:PATH
}
switch ($Task) {
    'check' { cargo check --locked -p jayxterm-native }
    'test' { cargo test --locked -p jayxterm-native }
    'lint' { cargo clippy --locked -p jayxterm-native --all-targets -- -D warnings }
    'lint-fix' { cargo clippy --locked -p jayxterm-native --all-targets --fix --allow-dirty --allow-staged }
    'build' { cargo build --locked -p jayxterm-native }
    'run' { cargo run --locked -p jayxterm-native }
    'package' {
        cargo build --locked --release -p jayxterm-native
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $output = Join-Path $nativeCache 'releases/JayXTerm-Rust-0.1.0-windows-x64'
        New-Item -ItemType Directory -Force -Path $output | Out-Null
        Copy-Item -LiteralPath '.codex-cache/rust-target/release/jayxterm-native.exe' -Destination (Join-Path $output 'JayXTerm.exe')
        Copy-Item -LiteralPath '.codex-cache/rust-target/release/jayxterm-drag.exe' -Destination $output
        $crt = Get-ChildItem -LiteralPath (Join-Path $vsInstall.Trim() 'VC/Redist/MSVC') -Directory | Sort-Object Name -Descending | ForEach-Object {
            Get-ChildItem -Path (Join-Path $_.FullName 'x64/Microsoft.VC*.CRT') -Directory -ErrorAction SilentlyContinue
        } | Select-Object -First 1
        if (-not $crt -or -not (Test-Path -LiteralPath (Join-Path $crt.FullName 'vcruntime140.dll'))) { throw 'Visual C++ redistributable DLLs were not found.' }
        Get-ChildItem -LiteralPath $crt.FullName -Filter 'vcruntime*.dll' -File | Copy-Item -Destination $output
        $redistNotice = Join-Path $vsInstall.Trim() 'Licenses/1033/Redist.txt'
        if (-not (Test-Path -LiteralPath $redistNotice)) {
            $redistNotice = Get-ChildItem -LiteralPath (Join-Path $vsInstall.Trim() 'Licenses') -Filter 'Redist.txt' -Recurse -File | Select-Object -First 1 -ExpandProperty FullName
        }
        if ($redistNotice -and (Test-Path -LiteralPath $redistNotice)) { Copy-Item -LiteralPath $redistNotice -Destination (Join-Path $output 'MSVC-REDIST.txt') }
        Copy-Item -LiteralPath 'LICENSE','rust-native/README.md','rust-native/VERIFICATION.md','rust-native/THIRD_PARTY_NOTICES.txt','rust-native/WINDOWS_RUNTIME_NOTICE.txt' -Destination $output
        Compress-Archive -LiteralPath $output -DestinationPath ($output + '.zip') -Force
        $nativeHash = Get-FileHash -LiteralPath ($output + '.zip') -Algorithm SHA256
        [IO.File]::WriteAllText(($output + '.zip.sha256'), ($nativeHash.Hash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($output + '.zip') + "`n"), [Text.Encoding]::ASCII)
        $nativeHash | Format-List
    }
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
