# Make packaging\windows-icon.ico, the icon the Windows program carries, from
# the desktop entry's SVG: drawn at each size Windows shows one at, for the
# file, the window and the taskbar. Run it after bin/icon has written a new
# SVG.
#
#   bin\windows-icon.ps1
#
# The drawing is done by Edge, which every Windows has.

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path $PSScriptRoot
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$work = Join-Path ([IO.Path]::GetTempPath()) "gamut-icon-$PID"
New-Item -ItemType Directory $work | Out-Null
try {
    # All of them on one page, each at the size it is wanted, one above
    # another.
    $svg = ([Uri](Join-Path $root 'packaging\com.dcervelli.gamut.svg')).AbsoluteUri
    $top = 0
    $images = foreach ($size in $sizes) {
        "<img src='$svg' width=$size height=$size style='position:absolute;left:0;top:${top}px'>"
        $top += $size
    }
    $page = Join-Path $work 'page.html'
    Set-Content $page "<!doctype html><body style='margin:0;overflow:hidden'>$images</body>" -Encoding utf8
    $sheet = Join-Path $work 'sheet.png'
    $edge = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe').'(default)'
    Start-Process $edge -Wait -ArgumentList @(
        '--headless', '--disable-gpu', '--hide-scrollbars', '--allow-file-access-from-files',
        '--force-device-scale-factor=1', '--default-background-color=00000000',
        "`"--user-data-dir=$work\profile`"", "--window-size=600,$top",
        "`"--screenshot=$sheet`"", "`"$(([Uri]$page).AbsoluteUri)`""
    )

    $drawn = New-Object Drawing.Bitmap $sheet
    $top = 0
    $pictures = foreach ($size in $sizes) {
        $area = New-Object Drawing.Rectangle 0, $top, $size, $size
        $cut = $drawn.Clone($area, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $png = New-Object IO.MemoryStream
        $cut.Save($png, [Drawing.Imaging.ImageFormat]::Png)
        $cut.Dispose()
        , $png.ToArray()
        $top += $size
    }
    $drawn.Dispose()

    # The file: a header, an entry for each picture, and the pictures. A side
    # of 256 is written as 0.
    $file = New-Object IO.MemoryStream
    $out = New-Object IO.BinaryWriter $file
    $out.Write([uint16]0); $out.Write([uint16]1); $out.Write([uint16]$sizes.Count)
    $at = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $side = [byte]($sizes[$i] % 256)
        $out.Write($side); $out.Write($side); $out.Write([uint16]0)
        $out.Write([uint16]1); $out.Write([uint16]32)
        $out.Write([uint32]$pictures[$i].Length); $out.Write([uint32]$at)
        $at += $pictures[$i].Length
    }
    foreach ($picture in $pictures) { $out.Write([byte[]]$picture) }
    [IO.File]::WriteAllBytes((Join-Path $root 'packaging\windows-icon.ico'), $file.ToArray())
}
finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
