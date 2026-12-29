//! The desktop's faces on Windows, by DirectWrite: the font the shell sets
//! its messages in — Segoe UI, unless the user or the language has it
//! otherwise — its semibold, and Consolas for the monospace, Windows having
//! no setting that names one.
//!
//! The shell names its font by GDI's `LOGFONT`, and DirectWrite says which
//! file that is, and which face within it.

use skrifa::{FontRef, MetadataProvider, Tag};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteFontFamily,
    IDWriteLocalFontFileLoader,
};
use windows::Win32::UI::WindowsAndMessaging::{
    NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SystemParametersInfoW,
};
use windows::core::{BOOL, HSTRING, Interface as _, Result, w};

use super::{Face, Want};

/// The weight axis a variable face is set on.
const WEIGHT: Tag = Tag::new(b"wght");

/// DirectWrite, or nothing where it would not start.
pub(super) struct Desktop {
    factory: Option<IDWriteFactory>,
}

impl Desktop {
    pub(super) fn new() -> Self {
        Self {
            // SAFETY: a call that makes an object and reads no memory.
            factory: unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok(),
        }
    }

    /// The face Windows names for `want`, or `None` where the file it names
    /// cannot be read, or has no bold to give where a bold is asked for.
    pub(super) fn find(&self, want: Want) -> Option<Face> {
        let factory = self.factory.as_ref()?;
        let weight = match want {
            Want::Sans | Want::Mono => DWRITE_FONT_WEIGHT_NORMAL,
            // Linux's bold is fontconfig's demibold; the same here.
            Want::SansBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        };
        let family = match want {
            Want::Sans | Want::SansBold => shell_family(factory),
            Want::Mono => monospace_family(factory),
        }
        .ok()?;
        face(&family, weight).ok().flatten()
    }
}

/// The family of the font the shell sets its messages in.
fn shell_family(factory: &IDWriteFactory) -> Result<IDWriteFontFamily> {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    // SAFETY: the structure is as long as it says it is and outlives the
    // call that fills it; the rest are calls on objects held here.
    unsafe {
        SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            Some(&raw mut metrics as *mut _),
            Default::default(),
        )?;
        factory
            .GetGdiInterop()?
            .CreateFontFromLOGFONT(&metrics.lfMessageFont)?
            .GetFontFamily()
    }
}

/// The monospace family.
fn monospace_family(factory: &IDWriteFactory) -> Result<IDWriteFontFamily> {
    let mut fonts: Option<IDWriteFontCollection> = None;
    let (mut index, mut exists) = (0, BOOL(0));
    // SAFETY: each pointer is to a local that outlives its call.
    unsafe {
        factory.GetSystemFontCollection(&mut fonts, false)?;
        let fonts = fonts.ok_or_else(windows::core::Error::empty)?;
        fonts.FindFamilyName(w!("Consolas"), &mut index, &mut exists)?;
        if !exists.as_bool() {
            return Err(windows::core::Error::empty());
        }
        fonts.GetFontFamily(index)
    }
}

/// The upright face of `family` nearest `weight`, read off the disk; `None`
/// where a bold was asked for and the nearest is not one, or where the face
/// is not a file on this machine.
fn face(family: &IDWriteFontFamily, weight: DWRITE_FONT_WEIGHT) -> Result<Option<Face>> {
    // SAFETY: each pointer is to a local that outlives its call, and the
    // key is DirectWrite's own, for as long as the file it came from is
    // held.
    let (path, index) = unsafe {
        let font = family.GetFirstMatchingFont(
            weight,
            DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
        )?;
        let face = font.CreateFontFace()?;
        let mut count = 1;
        let mut file = None;
        face.GetFiles(&mut count, Some(&mut file))?;
        let Some(file) = file else {
            return Ok(None);
        };
        let loader = file.GetLoader()?.cast::<IDWriteLocalFontFileLoader>()?;
        let (mut key, mut length) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut length)?;
        // And one more for the zero it is ended with.
        let mut path = vec![0; loader.GetFilePathLengthFromKey(key, length)? as usize + 1];
        loader.GetFilePathFromKey(key, length, &mut path)?;
        path.pop();
        (HSTRING::from_wide(&path).to_os_string(), face.GetIndex())
    };
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(None);
    };
    let Ok(read) = FontRef::from_index(&bytes, index) else {
        return Ok(None);
    };
    let coords = if read.axes().get_by_tag(WEIGHT).is_some() {
        vec![(*b"wght", weight.0 as f32)]
    } else if weight == DWRITE_FONT_WEIGHT_SEMI_BOLD
        && read.attributes().weight.value() < weight.0 as f32
    {
        // Asked for a bold and handed the regular file: there is no bold.
        return Ok(None);
    } else {
        Vec::new()
    };
    Ok(Some(Face {
        bytes,
        index,
        coords,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows always has the three, each at the weight asked for.
    #[test]
    fn every_face_wanted_is_found() {
        let desktop = Desktop::new();
        let weight = |want| {
            let face = desktop.find(want).expect("Windows names a face");
            let read = FontRef::from_index(&face.bytes, face.index).expect("a font");
            match face.coords[..] {
                [(_, weight)] => weight,
                _ => read.attributes().weight.value(),
            }
        };
        assert_eq!(weight(Want::Sans), 400.0);
        assert_eq!(weight(Want::Mono), 400.0);
        assert!(weight(Want::SansBold) >= 600.0);
    }
}
