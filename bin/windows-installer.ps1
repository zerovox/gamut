# Wrap a built program in a Windows installer: gamut-X.Y.Z-x64-setup.exe,
# which puts it on the Start menu and the PATH, and offers it for the files
# it reads.
#
# It holds the program, the dxcompiler.dll the build put beside it, and the
# licenses of everything in the two: the program's own, the notices of every
# crate linked into it, and those of the libraries vcpkg built, which
# `bin\windows-deps.ps1` leaves in the root it makes. What it does with them
# is in `packaging\windows.iss`.
#
#   bin\windows-installer.ps1                       target\release\gamut.exe
#   bin\windows-installer.ps1 BINARY [DIRECTORY]    into DIRECTORY, or beside
#                                                   the program
#
# It is not signed, so Windows warns of it on a machine it is downloaded to.
#
# Needs Inno Setup 6: winget install JRSoftware.InnoSetup

param([string]$Binary, [string]$Output)

$ErrorActionPreference = 'Stop'

function Resolve-Given([string]$Path) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
}

$Tree = Resolve-Given (Join-Path $PSScriptRoot '..')
if (-not $Binary) { $Binary = Join-Path $Tree 'target\release\gamut.exe' }
$Binary = Resolve-Given $Binary
$Beside = Split-Path $Binary
if (-not $Output) { $Output = $Beside }
$Output = Resolve-Given $Output

foreach ($file in $Binary, (Join-Path $Beside 'dxcompiler.dll')) {
    if (-not (Test-Path $file)) { throw "$file is not there; run cargo build --release" }
}

$Compiler = @(
    (Get-Command ISCC -ErrorAction SilentlyContinue).Source
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $Compiler) { throw 'Inno Setup is not installed: winget install JRSoftware.InnoSetup' }

# The version is the program's own, so the installer cannot say another.
$Said = & $Binary --version
if ("$Said" -notmatch '^gamut (\d+\.\d+\.\d+)$') { throw "$Binary reports no version" }
$Version = $Matches[1]

# An installer is for another machine, which may have no Visual C++ runtime:
# a program that names its DLLs would not start there.
$Text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Binary))
if ($Text -match '(?i)(vcruntime|msvcp)\d+(_\d+)?\.dll') {
    throw "$Binary needs $($Matches[0]), which another machine may lack; see .cargo\config.toml"
}

$Vcpkg = if ($env:VCPKG_ROOT) { $env:VCPKG_ROOT } else { Join-Path $Tree 'target\vcpkg' }
$Share = Join-Path $Vcpkg 'installed\x64-windows-static\share'
if (-not (Test-Path (Join-Path $Share 'libraw\copyright'))) {
    throw "$Share holds no license texts; run bin\windows-deps.ps1"
}

$Licenses = Join-Path ([IO.Path]::GetTempPath()) "gamut-licenses-$PID"
New-Item -ItemType Directory $Licenses | Out-Null
try {
    foreach ($name in 'LICENSE-MIT', 'LICENSE-APACHE', 'THIRD-PARTY-NOTICES') {
        Copy-Item (Join-Path $Tree $name) (Join-Path $Licenses "$name.txt")
    }
    # vcpkg's own build scripts are ports too, and are in nothing it built.
    Get-ChildItem $Share -Directory -Exclude 'vcpkg-*' |
        Where-Object { Test-Path (Join-Path $_.FullName 'copyright') } |
        ForEach-Object {
            Copy-Item (Join-Path $_.FullName 'copyright') (Join-Path $Licenses "$($_.Name).txt")
        }

    & $Compiler /Q "/DVersion=$Version" "/DBinary=$Beside" "/DLicenses=$Licenses" `
        "/DOutput=$Output" (Join-Path $Tree 'packaging\windows.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
} finally {
    Remove-Item -Recurse -Force $Licenses
}
Write-Output (Join-Path $Output "gamut-$Version-x64-setup.exe")
