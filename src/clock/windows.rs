//! The offset of this machine's clock, on Windows: asked of the system,
//! which keeps the zone in the registry with the rules of each year.

use std::sync::OnceLock;

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, FileTimeToSystemTime, GetDynamicTimeZoneInformation,
    SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
};

/// The seconds from 1601, which Windows counts from, to 1970.
const EPOCH: i64 = 11_644_473_600;
/// What it counts in: tenths of a microsecond.
const TICKS: i64 = 10_000_000;

/// How far ahead of UTC this machine's clock was at `at`, in seconds, by the
/// rules of the year that is in. `None` for a moment Windows cannot count.
pub fn offset_at(at: i64) -> Option<i64> {
    // Read once, since rows are dated on every frame.
    static ZONE: OnceLock<DYNAMIC_TIME_ZONE_INFORMATION> = OnceLock::new();
    let zone = ZONE.get_or_init(|| {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // SAFETY: the structure outlives the call that fills it. What comes
        // back says which half of the year it is now, which nothing wants.
        unsafe { GetDynamicTimeZoneInformation(&mut zone) };
        zone
    });
    let ticks = u64::try_from(at.checked_add(EPOCH)?.checked_mul(TICKS)?).ok()?;
    let moment = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut shifted = FILETIME::default();
    // SAFETY: each structure outlives the calls that read and fill it.
    unsafe {
        FileTimeToSystemTime(&moment, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(Some(zone), &utc, &mut local).ok()?;
        SystemTimeToFileTime(&local, &mut shifted).ok()?;
    }
    let shifted = i64::from(shifted.dwHighDateTime) << 32 | i64::from(shifted.dwLowDateTime);
    // Both to the second, `at` having no less.
    Some(shifted / TICKS - EPOCH - at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever zone this machine is in, the clock is a whole number of
    /// minutes from UTC, and no further than any zone has it.
    #[test]
    fn the_offset_is_one_a_zone_could_have() {
        // One a season, for a decade, and either side of the epoch.
        for at in
            (-3_i64..40).map(|quarter| 1_500_000_000 * (quarter.min(0) + 1) + quarter * 7_889_400)
        {
            let offset = offset_at(at).expect("Windows can count it");
            assert!(offset.abs() <= 26 * 3600 && offset % 60 == 0, "{offset}");
        }
        assert_eq!(offset_at(i64::MAX), None);
        assert_eq!(offset_at(-EPOCH - 1), None);
    }
}
