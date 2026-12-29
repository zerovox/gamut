//! What each monitor is, on Windows: DXGI says whether one is in HDR mode
//! and how bright it goes, and the display configuration how bright its white
//! is, which the user sets with a slider, and what make and model it is.
//!
//! Nothing says when the slider moves, and reading all of it takes a few
//! milliseconds, so a thread of its own reads it again every second and says
//! so when it is not what it was.

use std::collections::HashMap;
use std::mem::size_of;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_TYPE, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SDR_WHITE_LEVEL,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_OUTPUT_DESC1, IDXGIFactory1, IDXGIOutput6,
};
use windows::Win32::Graphics::Gdi::{
    CreateICW, DeleteDC, GetDeviceCaps, GetMonitorInfoW, HMONITOR, HORZSIZE, MONITORINFO, VERTSIZE,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::{HSTRING, Interface as _, PCWSTR, Result};
use winit::monitor::MonitorHandle;
use winit::platform::windows::MonitorHandleExtWindows as _;

use super::{Mode, Monitors, Room, Screen, Table};

/// How often the monitors are read again: how soon after the slider moves the
/// window follows it.
const INTERVAL: Duration = Duration::from_secs(1);

/// The dots to the inch of a monitor at a scale of one.
const UNSCALED: f64 = 96.0;

/// The brightness a white is taken to be where Windows gives none, in nits:
/// what it calls 1.0 on a surface whose values are light rather than ink.
const PLAIN_WHITE: f32 = 80.0;

/// The key the table knows `monitor` by: the name GDI gives it,
/// `\\.\DISPLAY1`, which is also the name winit gives its handle, and which
/// two identical monitors do not share.
pub fn key_of(monitor: &MonitorHandle) -> Option<String> {
    monitor.name()
}

/// What the taskbar keeps of `monitor`, in logical pixels from each edge —
/// top, right, bottom, left: the difference between the monitor and its work
/// area. Nothing for a taskbar that hides itself.
pub fn reserved(monitor: &MonitorHandle) -> [f64; 4] {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure is as long as it says it is and outlives the
    // call; a handle to a monitor since unplugged is refused.
    if !unsafe { GetMonitorInfoW(HMONITOR(monitor.hmonitor() as *mut _), &mut info) }.as_bool() {
        return [0.0; 4];
    }
    let (whole, work) = (info.rcMonitor, info.rcWork);
    [
        work.top - whole.top,
        whole.right - work.right,
        whole.bottom - work.bottom,
        work.left - whole.left,
    ]
    .map(|inset| f64::from(inset.max(0)) / monitor.scale_factor())
}

/// The table as the monitors are now, kept so by a thread that reads them
/// again and calls `notify` when they are not what they were.
pub fn watch(notify: impl Fn() + Send + 'static) -> Option<Monitors> {
    let mut reader = Reader::default();
    let table = Arc::new(Mutex::new(reader.read().ok()?));
    let kept = Arc::clone(&table);
    std::thread::Builder::new()
        .name("gamut monitors".into())
        .spawn(move || {
            let mut reader = Reader::default();
            loop {
                std::thread::sleep(INTERVAL);
                // One coming or going is a moment in which some of them
                // will not say; the next reading has it.
                let Ok(now) = reader.read() else {
                    continue;
                };
                let Ok(mut held) = kept.lock() else {
                    return;
                };
                if *held != now {
                    *held = now;
                    drop(held);
                    notify();
                }
            }
        })
        .ok()?;
    Some(Monitors {
        table,
        speaks_modes: true,
        live: false,
        main_device: None,
    })
}

/// Reads the monitors, keeping what is dear to make between readings.
#[derive(Default)]
struct Reader {
    /// DXGI, which describes the monitors as they stood when it was made and
    /// says when that is no longer how they stand.
    factory: Option<IDXGIFactory1>,
}

impl Reader {
    /// Every monitor's mode, room above white and room on the desk.
    fn read(&mut self) -> Result<Table> {
        // SAFETY: calls on objects held here, each structure outliving the
        // call that fills it.
        let factory = unsafe {
            match self
                .factory
                .take()
                .filter(|kept| kept.IsCurrent().as_bool())
            {
                Some(factory) => factory,
                None => CreateDXGIFactory1()?,
            }
        };
        let configured = configured()?;
        let mut table = Table::default();
        for adapter in (0..).map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok()) {
            for output in (0..).map_while(|index| unsafe { adapter.EnumOutputs(index) }.ok()) {
                let monitor = unsafe { output.cast::<IDXGIOutput6>()?.GetDesc1()? };
                if monitor.AttachedToDesktop.as_bool() {
                    add(&mut table, &monitor, &configured);
                }
            }
        }
        self.factory = Some(factory);
        Ok(table)
    }
}

/// Puts what DXGI and the display configuration say of one monitor in the
/// table.
fn add(table: &mut Table, monitor: &DXGI_OUTPUT_DESC1, configured: &HashMap<String, Configured>) {
    let key = text(&monitor.DeviceName);
    let configured = configured.get(&key);
    // Not the display configuration's word for it, which also calls a monitor
    // advanced that Windows manages the color of and leaves at SDR.
    let mode = if monitor.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
        Mode::Hdr
    } else {
        Mode::Sdr
    };
    let white = configured.map_or(PLAIN_WHITE, |configured| configured.white);
    let headroom = match mode {
        Mode::Hdr => {
            table.whites.insert(key.clone(), white);
            (monitor.MaxLuminance / white).max(1.0)
        }
        Mode::Sdr => 1.0,
    };
    table.modes.insert(key.clone(), mode);
    table.headrooms.insert(key.clone(), headroom);

    let area = monitor.DesktopCoordinates;
    let device = [area.right - area.left, area.bottom - area.top].map(|side| side.max(0) as u32);
    let scale = scale_of(monitor.Monitor);
    let room = Room {
        device,
        logical: device.map(|side| (f64::from(side) / scale).round() as u32),
    };
    table.rooms.push(room);
    let screen = Screen {
        logical: room.logical,
        reported: size_of_panel(&key)
            .filter(|mm| !guessed(device, *mm))
            .and_then(|mm| super::believed(room.logical, mm)),
        model: configured
            .and_then(|configured| configured.model.clone())
            .unwrap_or_else(|| key.trim_start_matches(r"\\.\").to_string()),
    };
    table.screens.insert(key, screen);
}

/// The scale `monitor` is run at.
fn scale_of(monitor: HMONITOR) -> f64 {
    let (mut across, mut down) = (0, 0);
    // SAFETY: both numbers outlive the call.
    match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down) } {
        Ok(()) if across > 0 => f64::from(across) / UNSCALED,
        _ => 1.0,
    }
}

/// How large the monitor GDI calls `name` says it is, in millimeters.
fn size_of_panel(name: &str) -> Option<[f64; 2]> {
    let name = HSTRING::from(name);
    // SAFETY: the name outlives the call, and the context is let go of once,
    // after it is last asked.
    unsafe {
        let context = CreateICW(&name, &name, PCWSTR::null(), None);
        if context.is_invalid() {
            return None;
        }
        let mm = [HORZSIZE, VERTSIZE].map(|side| f64::from(GetDeviceCaps(Some(context), side)));
        let _ = DeleteDC(context);
        Some(mm)
    }
}

/// Whether `mm` is a size made up for `device` pixels at 96 to the inch, which
/// is what a monitor that gives none is said to be.
fn guessed(device: [u32; 2], mm: [f64; 2]) -> bool {
    (0..2).all(|axis| (f64::from(device[axis]) * 25.4 / UNSCALED - mm[axis]).abs() < 1.5)
}

/// What the display configuration says of a monitor.
struct Configured {
    /// How bright its white is, in nits.
    white: f32,
    /// Its make and model, as one word.
    model: Option<String>,
}

/// What it says of each, by the name GDI gives it.
fn configured() -> Result<HashMap<String, Configured>> {
    let (mut paths, mut modes) = (0, 0);
    // SAFETY: the counts outlive the call; and each list is as long as the
    // count beside it says, which comes back as how much of it was filled.
    let paths = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).ok()?;
        let mut listed = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut unread = vec![Default::default(); modes as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            listed.as_mut_ptr(),
            &mut modes,
            unread.as_mut_ptr(),
            None,
        )
        .ok()?;
        listed.truncate(paths as usize);
        listed
    };
    Ok(paths.iter().filter_map(described).collect())
}

/// The name GDI gives the monitor at the end of `path`, and what is said of
/// it.
fn described(path: &DISPLAYCONFIG_PATH_INFO) -> Option<(String, Configured)> {
    let (source, target) = (&path.sourceInfo, &path.targetInfo);
    let name: DISPLAYCONFIG_SOURCE_DEVICE_NAME = asked(
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        source.adapterId,
        source.id,
    )?;
    let white = asked::<DISPLAYCONFIG_SDR_WHITE_LEVEL>(
        DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
        target.adapterId,
        target.id,
    )
    // In thousandths of 80 nits.
    .map(|level| level.SDRWhiteLevel as f32 / 1000.0 * PLAIN_WHITE)
    .filter(|white| *white > 0.0)
    .unwrap_or(PLAIN_WHITE);
    let model = asked::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(
        DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        target.adapterId,
        target.id,
    )
    .and_then(|target| {
        // A laptop's own panel has a number for its model and no name.
        let mut model = text(&target.monitorFriendlyDeviceName);
        if model.trim().is_empty() && target.edidProductCodeId != 0 {
            model = format!("{:04x}", target.edidProductCodeId);
        }
        super::model_word(&maker(target.edidManufactureId), &model)
    });
    Some((text(&name.viewGdiDeviceName), Configured { white, model }))
}

/// A structure of the display configuration's, which begins with the header
/// that says what is asked and of what.
///
/// # Safety
///
/// The type is one of those, all of it plain numbers.
unsafe trait Asked: Default {}
unsafe impl Asked for DISPLAYCONFIG_SOURCE_DEVICE_NAME {}
unsafe impl Asked for DISPLAYCONFIG_TARGET_DEVICE_NAME {}
unsafe impl Asked for DISPLAYCONFIG_SDR_WHITE_LEVEL {}

fn asked<T: Asked>(what: DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: LUID, id: u32) -> Option<T> {
    let mut answer = T::default();
    let header = (&raw mut answer).cast::<DISPLAYCONFIG_DEVICE_INFO_HEADER>();
    // SAFETY: the header is the start of the structure, as `Asked` says, and
    // gives its length; the structure outlives the call that fills it.
    let said = unsafe {
        header.write(DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: what,
            size: size_of::<T>() as u32,
            adapterId: adapter,
            id,
        });
        DisplayConfigGetDeviceInfo(header)
    };
    (said == ERROR_SUCCESS.0 as i32).then_some(answer)
}

/// The three letters an EDID names a maker by, five bits to a letter, the
/// first of them highest. The number comes with its two bytes as the EDID has
/// them, the high one first.
fn maker(id: u16) -> String {
    let id = id.swap_bytes();
    [10, 5, 0]
        .into_iter()
        .map(|shift| (id >> shift & 0x1f) as u8)
        .filter(|letter| (1..=26).contains(letter))
        .map(|letter| char::from(b'A' + letter - 1))
        .collect()
}

/// A name in a field of a fixed length, up to the zero that ends it.
fn text(field: &[u16]) -> String {
    let end = field.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&field[..end.unwrap_or(field.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dell is `DEL`, which its EDID writes as the bytes 0x10 0xAC.
    #[test]
    fn a_maker_is_three_letters() {
        assert_eq!(maker(u16::from_le_bytes([0x10, 0xac])), "DEL");
        assert_eq!(maker(0), "");
    }

    #[test]
    fn a_size_made_up_from_the_pixels_is_known_for_one() {
        assert!(guessed([1920, 1080], [508.0, 286.0]));
        assert!(!guessed([3840, 2160], [597.0, 336.0]));
    }
}
