//! What draws the window on Windows: Direct3D 12, on a GPU with a monitor.
//!
//! Direct3D because it is what a window gets an HDR surface through whatever
//! mode the monitor is in, so that one carried to an HDR monitor, or one
//! whose monitor is switched over, can follow. Its shaders are compiled by
//! `dxcompiler.dll`, which the build puts beside the program: the compiler
//! Windows itself comes with fails on the image layer's, and leaves the
//! picture undrawn. Without that file the window is drawn with Vulkan.

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

use super::Card;

/// The compiler, by the name wgpu and the Windows SDK know it by.
const COMPILER: &str = "dxcompiler.dll";

/// Sets which backend `asked` is for, where the environment has not.
pub fn prefer(asked: &mut wgpu::InstanceDescriptor) {
    if wgpu::Backends::from_env().is_some() {
        return;
    }
    // By its whole path, so that no other of the name is found first.
    let beside = std::env::current_exe()
        .ok()
        .map(|program| program.with_file_name(COMPILER))
        .filter(|compiler| compiler.is_file());
    match beside.as_deref().and_then(|compiler| compiler.to_str()) {
        Some(compiler) => {
            asked.backends = wgpu::Backends::DX12;
            if wgpu::Dx12Compiler::from_env().is_none() {
                asked.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::DynamicDxc {
                    dxc_path: compiler.to_string(),
                };
            }
        }
        None => asked.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL,
    }
}

/// The GPUs with a monitor on them. Empty where DXGI will not say, which
/// leaves the choice to the power preference.
pub fn displaying() -> Vec<Card> {
    // SAFETY: calls on objects held here.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return Vec::new();
        };
        (0..)
            .map_while(|index| factory.EnumAdapters1(index).ok())
            .filter(|adapter| adapter.EnumOutputs(0).is_ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            .map(|adapter| Card {
                bus: None,
                vendor: adapter.VendorId,
                device: adapter.DeviceId,
            })
            .collect()
    }
}
