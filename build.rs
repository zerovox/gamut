//! Finds the system LibRaw, the one library `decode::raw` links.
//!
//! `libraw_r` is the reentrant build, in which every call works on the
//! handle it is given and nothing is global: the loader and the thumbnailer
//! each decode on a thread of their own, at the same time.
//!
//! The floor is 0.21, where `libraw_image_sizes_t` took the shape
//! `decode::raw::ffi` transcribes. An older library would still link and
//! then be read through the wrong layout, which is exactly what a build-time
//! check is for. `decode::raw` checks the layout again at run time, against
//! what the library's own accessors say.

//!
//! The link lines are printed here rather than by `pkg-config` itself, for
//! one word in them: Homebrew's `libraw_r.pc` names the GNU C++ library,
//! `stdc++`, which a Mac does not have — its C++ library is `c++`.
//!
//! Where `GAMUT_LIBRAW_PREFIX` names a prefix `bin/macos-deps` built, the
//! library is found there alone and linked statically, as a Mac release is:
//! each archive the prefix holds goes into the binary, and only the
//! system's own libraries — the C++ library, zlib — are linked as they are.
//!
//! Beside the link, one C file is compiled against the library's own
//! header: `decode/raw/shim.c`, three accessors for the fields of
//! `libraw_data_t` that the C interface has none for and that sit too deep
//! in the struct to transcribe — the mosaic, and the black levels. Built
//! with the header the link found, so the offsets are the installed
//! version's whatever it is.
//!
//! On Windows there is no system library to find, and LibRaw is one that
//! `bin/windows-deps.ps1` builds with vcpkg, static, beside the libheif that
//! `libheif-sys` finds the same way. The `vcpkg` crate prints its link lines,
//! those of what LibRaw is itself built on among them. It cannot say what
//! version it found; the script pins one, and the check at run time holds
//! there as it does everywhere.
//!
//! And there the compiler Direct3D's shaders go through is put beside the
//! program, out of the Windows SDK: see `render/adapter/windows.rs`. The
//! program is given its icon there too, and the name and version Explorer
//! shows for it, which come from `Cargo.toml`.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let include_paths = link_libraw();
    println!("cargo:rerun-if-changed=src/image/decode/raw/shim.c");
    cc::Build::new()
        .file("src/image/decode/raw/shim.c")
        .includes(&include_paths)
        .warnings(true)
        // makepkg puts -flto in CFLAGS, which would leave only GCC's bytecode
        // in the archive, and Rust's linker, lld, reads none of it: the
        // accessors would go missing at the link. CFLAGS comes after the
        // flags given here, so -fno-lto would lose to it; fat objects carry
        // machine code beside the bytecode whichever order the two are in.
        .flag_if_supported("-ffat-lto-objects")
        .compile("gamut_libraw_shim");
    #[cfg(windows)]
    embed_resources();
    #[cfg(windows)]
    if let Err(error) = place_shader_compiler() {
        println!(
            "cargo:warning=no dxcompiler.dll beside the program, which will draw with Vulkan and \
             without HDR: {error}"
        );
    }
}

/// Puts the icon in the program, under the number `window::with_icon` asks
/// for it by, which is the one the crate gives it; and the manifest, which
/// asks Windows for no console window — see `console.rs`.
#[cfg(windows)]
fn embed_resources() {
    const ICON: &str = "packaging/windows-icon.ico";
    const MANIFEST: &str = "packaging/windows.manifest";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed={MANIFEST}");
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set_manifest_file(MANIFEST)
        // Explorer calls a program by its description, which is otherwise
        // the crate's whole sentence.
        .set("FileDescription", env!("CARGO_PKG_NAME"))
        .compile()
        .expect("the Windows SDK's resource compiler");
}

/// Copies `dxcompiler.dll` from the Windows SDK to where the program is
/// built, which is the directory `OUT_DIR`'s `build` is in.
#[cfg(windows)]
fn place_shader_compiler() -> Result<(), Box<dyn std::error::Error>> {
    const NAME: &str = "dxcompiler.dll";
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    // Set in a developer prompt; elsewhere the SDK is where it installs.
    let sdk = match std::env::var_os("WindowsSdkDir") {
        Some(sdk) => PathBuf::from(sdk),
        None => PathBuf::from(std::env::var("ProgramFiles(x86)")?).join("Windows Kits/10"),
    };
    let machine = match std::env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
        "aarch64" => "arm64",
        _ => "x64",
    };
    let from = sdk.join("Redist/D3D").join(machine).join(NAME);
    println!("cargo:rerun-if-changed={}", from.display());
    let out = PathBuf::from(std::env::var("OUT_DIR")?);
    let to = out
        .ancestors()
        .find(|dir| dir.ends_with("build"))
        .and_then(|build| build.parent())
        .ok_or("OUT_DIR is not laid out as expected")?
        .join(NAME);
    let compiler = std::fs::read(&from).map_err(|error| format!("{}: {error}", from.display()))?;
    // The oldest wgpu takes: Windows runs none of the shaders of one before
    // it without a second library to sign them.
    let version = file_version(&compiler).ok_or("dxcompiler.dll carries no version")?;
    if version < [1, 8, 2502] {
        // Left by an earlier build, it would be found all the same.
        let _ = std::fs::remove_file(&to);
        let [major, minor, build] = version;
        return Err(format!(
            "the Windows SDK's is {major}.{minor}.{build}, and 1.8.2502 is the oldest that will do"
        )
        .into());
    }
    // One already there may be in use by a program that is running.
    if !std::fs::read(&to).is_ok_and(|kept| kept == compiler) {
        std::fs::write(&to, compiler)?;
    }
    Ok(())
}

/// The version a Windows binary says it is, the first three numbers of it:
/// they follow a signature, and the version of the structure they are in.
#[cfg(windows)]
fn file_version(binary: &[u8]) -> Option<[u16; 3]> {
    const SIGNATURE: [u8; 4] = 0xfeef_04bd_u32.to_le_bytes();
    let at = binary.windows(4).position(|four| four == SIGNATURE)?;
    let number = |offset: usize| {
        let two = binary.get(at + offset..at + offset + 2)?;
        Some(u16::from_le_bytes(two.try_into().ok()?))
    };
    // Each half of the version has its lower number first.
    Some([number(10)?, number(8)?, number(14)?])
}

/// Prints the lines that link vcpkg's LibRaw, and says where its header is.
#[cfg(windows)]
fn link_libraw() -> Vec<PathBuf> {
    println!("cargo:rerun-if-env-changed=VCPKG_ROOT");
    vcpkg::find_package("libraw")
        .expect("LibRaw, built by bin/windows-deps.ps1 or in the vcpkg that VCPKG_ROOT names")
        .include_paths
}

/// Prints the lines that link the system's LibRaw, or the prefix's, and says
/// where its header is.
#[cfg(not(windows))]
fn link_libraw() -> Vec<PathBuf> {
    println!("cargo:rerun-if-env-changed=GAMUT_LIBRAW_PREFIX");
    let prefix = std::env::var_os("GAMUT_LIBRAW_PREFIX").map(PathBuf::from);
    if let Some(prefix) = &prefix {
        // SAFETY: a build script is one thread, and nothing else reads the
        // environment while it is set.
        unsafe { std::env::set_var("PKG_CONFIG_LIBDIR", prefix.join("lib/pkgconfig")) };
    }
    let library = pkg_config::Config::new()
        .atleast_version("0.21")
        .statik(prefix.is_some())
        .cargo_metadata(false)
        .probe("libraw_r")
        .expect("LibRaw 0.21 or newer, found through pkg-config as libraw_r");
    let mac = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    for path in &library.link_paths {
        println!("cargo:rustc-link-search=native={}", path.display());
    }
    for name in &library.libs {
        let name = if mac && name == "stdc++" { "c++" } else { name };
        // An archive the prefix built goes into the binary; anything else
        // is the system's, linked as it is.
        let archive = prefix.is_some()
            && library
                .link_paths
                .iter()
                .any(|path| path.join(format!("lib{name}.a")).exists());
        if archive {
            println!("cargo:rustc-link-lib=static={name}");
        } else {
            println!("cargo:rustc-link-lib={name}");
        }
    }
    // LibRaw reads a deflated DNG through zlib, which its static archive
    // needs and its pkg-config file does not name; every Mac has it.
    if prefix.is_some() {
        println!("cargo:rustc-link-lib=z");
    }
    library.include_paths
}
