# Build the C libraries a Windows build links statically, from a pinned
# release of vcpkg: LibRaw, which develops camera raw files, and libheif,
# which reads HEIC and AVIF. With them comes the one library that is not
# linked but put beside the program: dxcompiler.dll, as Microsoft builds and
# releases it, which compiles the shaders for Direct3D. vcpkg checks what it
# downloads against checksums of its own, and fetches the build tools it
# wants (CMake, Ninja, NASM), so none of them has to be installed.
#
# libheif is built to decode and nothing else: libde265 for HEIC, AOM for
# AVIF. Its default features would bring in x265, an encoder this program
# never calls and whose license, the GPL, a binary it is linked into would
# have to be passed on under. LibRaw is given libjpeg-turbo, which it reads a
# lossy DNG's tiles through.
#
#   bin\windows-deps.ps1            into target\vcpkg
#   bin\windows-deps.ps1 ROOT       into ROOT
#
# `.cargo\config.toml` names target\vcpkg to the build, so nothing else has
# to be said; for any other ROOT, set VCPKG_ROOT to it.
#
# Needs git and Visual Studio's C++ tools. A root already built from this
# same release is left as it is. If PowerShell refuses to run scripts:
#
#   powershell -ExecutionPolicy Bypass -File bin\windows-deps.ps1

param([string]$Root)

$ErrorActionPreference = 'Stop'

$Release = '2026.10.16'
$Triplet = 'x64-windows-static'
$Ports = 'libheif[core,aom]', 'libraw[core,dng-lossy]', 'directx-dxc'

if (-not $Root) { $Root = Join-Path $PSScriptRoot '..\target\vcpkg' }
$Root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Root)

if (-not (Get-Command git -ErrorAction SilentlyContinue)) { throw 'git is not installed' }

$Stamp = Join-Path $Root 'built'
$Want = "vcpkg $Release, $($Ports -join ', '), $Triplet"
if ((Test-Path $Stamp) -and (Get-Content $Stamp) -eq $Want) {
    Write-Output "$Root already holds $Want"
    exit 0
}

# A native program's failure is an exit code, which PowerShell does not stop
# for by itself.
function Invoke-Checked([string]$Program) {
    & $Program @args
    if ($LASTEXITCODE -ne 0) { throw "failed: $Program $args" }
}

if (Test-Path (Join-Path $Root '.vcpkg-root')) {
    Invoke-Checked git -C $Root fetch --quiet --depth 1 origin tag $Release
    Invoke-Checked git -C $Root checkout --quiet $Release
} else {
    Invoke-Checked git -c advice.detachedHead=false clone --quiet --depth 1 --branch $Release `
        https://github.com/microsoft/vcpkg $Root
}
Invoke-Checked (Join-Path $Root 'bootstrap-vcpkg.bat') -disableMetrics

# `--clean-after-build` keeps the trees the libraries were built in, which are
# gigabytes, from staying behind. The root is named outright so that a
# VCPKG_ROOT in the environment cannot send the libraries to another one.
Invoke-Checked (Join-Path $Root 'vcpkg.exe') install @Ports `
    --triplet $Triplet --host-triplet $Triplet --vcpkg-root $Root `
    --recurse --clean-after-build

Set-Content -Path $Stamp -Value $Want
Write-Output "$Root now holds $Want"
