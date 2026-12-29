# Windows

The same program on Windows, with the desktop's services spoken to through
the shell, COM and DXGI. The first half of this page is how to build it there,
since nothing is released for Windows yet; the second is how the platform is
split off and why each Windows half is shaped the way it is, as
[macOS](macos.md) is for a Mac. What the keys, the files and the paths are for
a user is in [`user-docs/`](../user-docs/).

## Building

What has to be installed first:

- **Visual Studio 2022 or later**, or its Build Tools alone, with the
  *Desktop development with C++* workload. That brings the MSVC compiler and
  linker, and the Windows 11 SDK with its resource compiler. 10.0.28000 is
  the SDK this has been built with.
- **Rust**, through [rustup](https://rustup.rs), whose default toolchain on
  Windows, `x86_64-pc-windows-msvc`, is the one wanted. `Cargo.toml`'s
  `rust-version` is the oldest that builds this.
- **[Git for Windows](https://git-scm.com/download/win)**, to get this tree
  and for vcpkg to be fetched with.

Then, in PowerShell, from the root of the tree:

```powershell
powershell -ExecutionPolicy Bypass -File bin\windows-deps.ps1
cargo build --release
```

The first line builds LibRaw and libheif, and what they need, into
`target\vcpkg`, and fetches Microsoft's shader compiler, `dxcompiler.dll`,
into it as well. It takes some eight minutes, needs the network, and is done
once: run again it finds them there and stops, until the script names another
release. `cargo clean` takes them away with the rest of `target`; the script
takes the root of another vcpkg to keep them in, and `VCPKG_ROOT` then has to
name it.

The program is `target\release\gamut.exe`. To put it somewhere else, take
`dxcompiler.dll` from beside it as well: see [below](#what-differs-and-why).
The two need nothing else, on this machine or another.

`exiftool`, which the Raw Data tab runs, is optional:

```powershell
winget install OliverBetz.ExifTool
```

### When it does not build

- **`LibRaw, built by bin/windows-deps.ps1 or in the vcpkg that VCPKG_ROOT
  names`**: the script has not run, or `VCPKG_ROOT` names a vcpkg without the
  libraries. `.cargo\config.toml` names `target\vcpkg`, but a `VCPKG_ROOT`
  already in the environment wins, and a Visual Studio developer prompt sets
  it to a vcpkg of its own. Build from an ordinary prompt, which needs no
  setting up since cargo finds MSVC by itself, or clear it with
  `Remove-Item Env:VCPKG_ROOT`.
- **`no dxcompiler.dll beside the program`**, a warning: `VCPKG_ROOT` names a
  vcpkg without the `directx-dxc` port. The program works, without HDR.
- **`LNK2038: mismatch detected for 'RuntimeLibrary'`**: a `RUSTFLAGS` in the
  environment replaces the flags `.cargo\config.toml` gives, `crt-static`
  among them.
- **`link.exe` not found**: the C++ workload is missing. Git's own `link` is
  not it, if a Git Bash prompt finds that one.

### Checking a change

The checks are the ones everywhere: `cargo fmt`, `cargo test`,
`cargo clippy --all-targets` and `cargo doc --no-deps`. The tests build into a
directory of their own, where no `dxcompiler.dll` is put, and so draw with
Vulkan. To run the GPU's on Direct3D 12, as the window is drawn:

```powershell
$env:PATH = "$PWD\target\vcpkg\installed\x64-windows-static\bin;$env:PATH"
$env:WGPU_BACKEND = 'dx12'; $env:WGPU_DX12_COMPILER = 'dxc'; $env:GAMUT_REQUIRE_GPU = '1'
cargo test render::
```

### The installer

```powershell
winget install JRSoftware.InnoSetup
powershell -ExecutionPolicy Bypass -File bin\windows-installer.ps1
```

This wraps the release build in `target\release\gamut-X.Y.Z-x64-setup.exe`,
which needs nothing on the machine it is taken to. It is not signed, so
SmartScreen stops it on a machine it was downloaded to until *More info* and
*Run anyway* are chosen.

`packaging/windows.iss` says what it does: puts the program and
`dxcompiler.dll` in `%LOCALAPPDATA%\Programs\gamut`, the program on the Start
menu and the `PATH`, and the licenses of all it holds beside it. It installs
for the one user, without an administrator; `/ALLUSERS` installs for the
machine. `/VERYSILENT` asks nothing, and `/TASKS=""` leaves the `PATH` alone.
It offers the program for every extension the decoders read, in "Open with"
and in Settings under *Default apps*, and is the default for none until the
user says so. Uninstalling takes all of that away and leaves the settings and
the thumbnails.

## Where the platform is

The modules that talk to the desktop are split as [macOS](macos.md#where-the-platform-is)
says, and Windows is one more file in each:

| Module | Windows |
| --- | --- |
| `clipboard/` | `windows.rs`: the Win32 clipboard, by registered formats |
| `portal/` | `windows.rs`: `IFileOpenDialog`, the box for subfolders a check button it is asked to carry |
| `trash/` | `windows.rs`: `IFileOperation` into the Recycle Bin, and `freedesktop.rs` for the tests |
| `openers/` | `windows.rs`: the shell's association handlers |
| `monitor/` | `windows.rs`: DXGI and the display configuration |
| `ui/fonts/` | `windows.rs`: DirectWrite |
| `theme/` | `windows.rs`: `UISettings`, and Fluent's shades |
| `render/adapter/` | `windows.rs`: which backend and which GPU |
| `clock/` | `windows.rs`: the system's time zone |

`com.rs` and `console.rs` are Windows' alone. The rest is a `cfg` inside one
file: `no_replace.rs` (`MoveFileExW` without its flag to replace),
`thumbnailer.rs::lower_priority`, `measurement.rs`, `exiftool.rs::asked`,
`xdg.rs`'s fallbacks, `window::with_icon`, `rename::windows_allows` and
`build.rs`.

The bindings are the `windows` crate, which wgpu already links for Direct3D,
each API behind a feature so only those named in `Cargo.toml` are built.

## What differs, and why

**The C libraries are linked in.** Windows has no system copy of LibRaw or
libheif to link, so `bin/windows-deps.ps1` builds both with vcpkg from a
pinned release, static, and `build.rs` and `libheif-sys` find them through the
`vcpkg` crate. libheif is built to decode only, with libde265 and AOM: its
default features bring x265, whose license is the GPL. The C runtime is linked
in as well, by `crt-static` in `.cargo/config.toml` and the triplet
`x64-windows-static` to match, since MSVC's is a DLL that comes with Visual
Studio and not with Windows.

**The window is drawn with Direct3D 12, and `dxcompiler.dll` goes beside the
program.** Direct3D offers an HDR surface for any window, whatever mode its
monitor is in, so one carried to an HDR monitor can follow. Vulkan leaves that
to the driver, and NVIDIA's and Intel's offer none on a monitor in SDR mode.
The shader compiler that Windows comes with, which wgpu would
otherwise use, fails with an internal error on `image.wgsl` and leaves the
picture undrawn, so the build puts its successor there. That is Microsoft's
own release of it, which vcpkg fetches, rather than the copy in the Windows
SDK, so that every build has the same one, under an open license, and it is
never older than wgpu takes.
`render/adapter/windows.rs` asks for it by its whole path, and where it is not
there draws with Vulkan, which has no need of it. The GPU is one with a
monitor on it, which DXGI knows; `adapter::choose` says why that matters.

**An HDR surface holds light.** On Wayland and on a Mac 1.0 is the desktop's
white. On Windows it is 80 nits, and the desktop's white is wherever the user
set the slider in Settings, so a window that wrote 1.0 for white would be
dimmer than everything around it. `Monitors::white` is that level, and the
compositor multiplies by it; see [color](color.md). Nothing says when the
slider moves, so `monitor/windows.rs` reads the monitors again every second on
a thread of its own.

**The clipboard needs no process to hold it.** The system keeps what was put
there, so `copy` is one call. A picture goes on it twice, as PNG under the
name browsers and Office register for that and as the bitmap everything else
reads. Which formats are there is asked without opening the clipboard, which
one program at a time can have open: the watch asks four times a second, and
would otherwise be in some other program's way.

**The trash is the Recycle Bin.** `IFileOperation` moves the file and tells a
sink where in the bin it went, which is all an undo needs: a rename back that
refuses to replace, through `rename_no_replace`. The bin keeps a record beside
each file, `$I…` beside `$R…`, which goes with it. A share on another machine
has no bin, and asked to recycle a file there the shell deletes it for good;
the sink sees that coming in `PreDeleteItem` and stops it, so the file stays
where it was and the window says why. The tests' trash is a directory laid out
by the freedesktop specification, as it is on every platform.

**The file dialog has a thread, and an owner.** `IFileOpenDialog` blocks, so
it runs on a thread of its own as Linux's does. The window owns it, which
keeps it in front and the window waiting.

**A program is opened by its kind of file, not by its handler.**
`SHAssocEnumHandlers` lists what "Open with" does, but `IAssocHandler::Invoke`
on a program from the Store, as Paint and Notepad are, says that it worked and
opens nothing. `ShellExecuteEx` with the class the program registered opens
it, so the handler is only for a program that registered none. The shell takes
some 30 ms to list them, on the event loop, so an answer is kept for a minute.

**The faces are Segoe UI and Consolas**, found through DirectWrite, with the
semibold for the bold as Fluent has it.

**The thumbnail cache is this program's own**, under
`%LOCALAPPDATA%\gamut\thumbnails`, laid out as the freedesktop cache is.
Explorer's is private.

**The thumbnailer's thread goes into background mode**,
`THREAD_MODE_BACKGROUND_BEGIN`, which lowers its CPU, disk and memory priority
together.

**It is a console program that opens no console.** Marked as a window's, it
could print no `--help` to the terminal it was typed at, and a shell would not
wait for it. `packaging/windows.manifest` asks for no console when it is
started from the desktop, which Windows 11 honors from 24H2; on an older one
`console.rs` closes the one it is given, which shows for a moment.

**The keys are Linux's.** Windows' own shortcuts are held with Ctrl as
Linux's are, so there is no third table: `Keymap::table()` is what
`Keymap::default()` gives there.

**A directory's time is coarse.** NTFS stamps by a clock that ticks as seldom
as every sixteen milliseconds. The watch polls far more slowly than that; the
tests, which do not, wait for `watch::next_tick`.

## The icon

The program carries its icon, `packaging/windows-icon.ico`, and Windows takes
it from there for the file, the window and the taskbar. It is the desktop
entry's SVG drawn at nine sizes by `bin\windows-icon.ps1`, which is run by
hand after `bin/icon`; it draws with Edge, so that it needs nothing installed.

## Not yet

- There is no built program to download. The installer is neither signed nor
  made by the release workflow, and it is not in winget.
- Only x64 has been built: `bin/windows-deps.ps1` names an x64 triplet, and
  the installer an x64 program.
- The colors are Fluent's light and dark. A high-contrast theme is not read.
- HDR output follows the monitor's mode, headroom and white in code that has
  not been seen on a monitor in HDR mode.
