//! The clipboard on Windows. Windows keeps what was put on it after the
//! process that put it there has gone, so a copy here is a few calls and
//! nothing is left running to hold it.
//!
//! The clipboard names its formats by number, and a program registers a
//! name for one Windows has no number for; an [`Offer`] found here carries
//! that name, which is what [`receive`] is asked for it under again. The
//! picture Windows itself knows is a bitmap with no file around it,
//! `CF_DIB`, and that is all a screenshot puts there: it is offered under
//! the name [`BITMAP`], and written out behind the header that makes a BMP
//! file of it.

use std::fs::File;
use std::io::Write as _;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardFormatNameW,
    GetUpdatedClipboardFormats, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::core::HSTRING;

use super::{MAX_PASTE_BYTES, Offer, PNG, TEXT, URI_LIST};

/// What an [`Offer`] of `CF_DIB` is called, that format having a number and
/// no name.
const BITMAP: &str = "CF_DIB";

/// The picture formats this program will take a paste under, by the name
/// each is registered under, and the extension a file holding it is named
/// by. Browsers and editors put a PNG beside the bitmap, under either name;
/// the rest are what a program built for the web's names puts there.
pub(super) const IMAGE_TYPES: &[(&str, &str)] = &[
    ("PNG", "png"),
    ("image/png", "png"),
    ("JFIF", "jpg"),
    ("image/jpeg", "jpg"),
    ("image/tiff", "tif"),
    ("image/webp", "webp"),
    ("image/avif", "avif"),
    ("image/heic", "heic"),
    ("GIF", "gif"),
    ("image/gif", "gif"),
    ("image/bmp", "bmp"),
    (BITMAP, "bmp"),
];

/// The clipboard, open: one program has it at a time, and this one until
/// this is dropped.
struct Open;

impl Open {
    /// Another program may be reading it — a clipboard history does, the
    /// moment anything is put there — so a refusal is worth asking again
    /// for a tenth of a second.
    fn new() -> Result<Self> {
        const TRIES: u32 = 10;
        let mut tries = 1;
        loop {
            // SAFETY: a call with no window to name, reading no memory.
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                Err(_) if tries < TRIES => std::thread::sleep(Duration::from_millis(10)),
                Err(error) => return Err(error).context("another program has the clipboard"),
            }
            tries += 1;
        }
    }

    /// The bytes held under `format`, copied out by `read` while they are
    /// held still.
    fn read<T>(&self, format: u32, read: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
        // SAFETY: the memory is the clipboard's, which stays as it is while
        // it is open and locked, and is read for no longer than that and no
        // further than it says it runs.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format)?.0);
            let start = GlobalLock(memory);
            if start.is_null() {
                return Err(windows::core::Error::from_thread().into());
            }
            let read = read(std::slice::from_raw_parts(start.cast(), GlobalSize(memory)));
            let _ = GlobalUnlock(memory);
            read
        }
    }

    /// Puts `bytes` there under `format`.
    fn write(&self, format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: the memory is this program's, as long as what is copied
        // into it, until the clipboard takes it, and is freed here only
        // where it was not taken.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let start = GlobalLock(memory);
            if start.is_null() {
                let error = windows::core::Error::from_thread();
                let _ = GlobalFree(Some(memory));
                return Err(error.into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), start.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            if let Err(error) = SetClipboardData(format, Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(error.into());
            }
        }
        Ok(())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this program opened it.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Puts `content` on the clipboard under `mime_type`: words as Unicode text,
/// a URI list as the file it names, which is what Explorer pastes as the
/// file itself, and a PNG as a picture — both as the PNG it is, which keeps
/// its transparency, and as the bitmap every other program reads.
pub fn copy(content: &[u8], mime_type: &str) -> Result<()> {
    let formats = match mime_type {
        TEXT => {
            let text = std::str::from_utf8(content).context("copying words that are not text")?;
            vec![(u32::from(CF_UNICODETEXT.0), wide(&crlf(text)))]
        }
        URI_LIST => {
            let uri = std::str::from_utf8(content)
                .context("copying a URI that is not text")?
                .trim_end();
            let path = crate::uri::path_from_uri(uri)?;
            vec![(u32::from(CF_HDROP.0), dropped(&path))]
        }
        PNG => std::iter::once((registered("PNG")?, content.to_vec()))
            .chain(bitmap(content)?.map(|bitmap| (u32::from(CF_DIB.0), bitmap)))
            .collect(),
        other => bail!("the clipboard is not given {other} here"),
    };
    let board = Open::new()?;
    // SAFETY: the clipboard is open, and this program's to empty.
    unsafe { EmptyClipboard() }.context("clearing the clipboard")?;
    for (format, bytes) in formats {
        board
            .write(format, &bytes)
            .with_context(|| format!("the clipboard would not take {mime_type}"))?;
    }
    Ok(())
}

/// What the clipboard is offering that this program could show, and `None`
/// when it is offering nothing of the sort.
///
/// A program puts the picture it means first and the conversions it can make
/// after, so the first offer this can read wins, as on Linux — but for the
/// bitmap, which is every program's lowest and loses to anything beside it:
/// it has no room for a color profile, and most writers drop the
/// transparency.
pub fn offered_image() -> Result<Option<Offer>> {
    let offered: Vec<String> = formats()?.into_iter().filter_map(name_of).collect();
    Ok(first_picture(&offered))
}

/// Every format on the clipboard, in the order they were put there, with
/// those Windows can make of them after.
///
/// Asked without opening it, which keeps every other program out: the watch
/// asks again and again, and what it is watching for is somebody else's copy.
fn formats() -> Result<Vec<u32>> {
    let mut formats = vec![0; 64];
    loop {
        let mut count = 0;
        // SAFETY: the list is as long as it says it is, and the count
        // outlives the call.
        let listed = unsafe { GetUpdatedClipboardFormats(&mut formats, &mut count) };
        let count = count as usize;
        match listed {
            Ok(()) => {
                formats.truncate(count);
                return Ok(formats);
            }
            // Too short a list, by as much as it now says.
            Err(_) if count > formats.len() => formats.resize(count, 0),
            Err(error) => return Err(error).context("asking what is on the clipboard"),
        }
    }
}

/// The first of the `offered` names this can read, a bitmap only where there
/// is nothing else.
fn first_picture(offered: &[String]) -> Option<Offer> {
    let picture = |name: &String| {
        let (_, extension) = IMAGE_TYPES
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))?;
        Some(Offer {
            mime: name.clone(),
            extension,
        })
    };
    offered
        .iter()
        .filter(|name| *name != BITMAP)
        .find_map(picture)
        .or_else(|| offered.iter().find_map(picture))
}

/// Writes the clipboard's picture, in the format `kind` names, into the file
/// already made at `path`. Returns how many bytes it held.
///
/// The clipboard hands the whole picture over at once, so unlike Linux it
/// is held in memory before it is written.
pub fn receive(kind: &str, path: &Path) -> Result<u64> {
    let format = match kind {
        BITMAP => u32::from(CF_DIB.0),
        named => registered(named)?,
    };
    let bytes = Open::new()?
        .read(format, |bytes| {
            if bytes.len() as u64 >= MAX_PASTE_BYTES {
                bail!(
                    "the clipboard offered more than the {:.1} GB this build will hold",
                    MAX_PASTE_BYTES as f64 / 1e9
                );
            }
            match kind {
                BITMAP => bitmap_file(bytes),
                _ => Ok(bytes.to_vec()),
            }
        })
        .with_context(|| format!("reading {kind} from the clipboard"))?;
    if bytes.is_empty() {
        bail!("the clipboard offered {kind} and then handed over nothing");
    }
    let mut file = File::create(path)
        .with_context(|| format!("opening {} to write", crate::shown_path(path)))?;
    file.write_all(&bytes)
        .and_then(|()| file.flush())
        .with_context(|| format!("writing {}", crate::shown_path(path)))?;
    Ok(bytes.len() as u64)
}

/// The number the format called `name` has in this session.
fn registered(name: &str) -> Result<u32> {
    // SAFETY: the name is ended with a zero and outlives the call.
    match unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) } {
        0 => Err(windows::core::Error::from_thread())
            .with_context(|| format!("naming {name} to the clipboard")),
        format => Ok(format),
    }
}

/// What `format` is called, if it is a registered one or the bitmap.
fn name_of(format: u32) -> Option<String> {
    if format == u32::from(CF_DIB.0) {
        return Some(BITMAP.to_string());
    }
    let mut name = [0; 256];
    // SAFETY: the buffer is as long as it says it is.
    let length = unsafe { GetClipboardFormatNameW(format, &mut name) };
    (length > 0).then(|| String::from_utf16_lossy(&name[..length as usize]))
}

/// `text` in UTF-16, ended with a zero, as bytes.
fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// `text` with its lines ended as Windows' own text on the clipboard ends
/// them.
fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// `path` as a `DROPFILES`: where the list of names starts, that they are
/// UTF-16, and the names, each ended with a zero and the list with another.
fn dropped(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt as _;
    const HEADER: u32 = 20;
    let mut list = Vec::new();
    // Where the names start; the point the drop was at, and whose, neither
    // of which there is; and whether they are wide.
    for field in [HEADER, 0, 0, 0, 1] {
        list.extend(field.to_le_bytes());
    }
    for unit in path.as_os_str().encode_wide().chain([0, 0]) {
        list.extend(unit.to_le_bytes());
    }
    list
}

/// The size of a `BITMAPFILEHEADER`, which is all that a BMP file has ahead
/// of what the clipboard holds.
const FILE_HEADER: usize = 14;
/// And of a `BITMAPINFOHEADER`, the oldest of a bitmap's own headers and the
/// one the channels' masks come after rather than inside.
const INFO_HEADER: u32 = 40;

/// The PNG `png` as a `CF_DIB`: a BMP without its file header, its rows from
/// the bottom up and each a whole number of four bytes. Laid over white where
/// it is transparent, since few of the programs that read this format read a
/// fourth channel. `None` for one past the four gigabytes the header counts
/// to, which leaves the PNG alone to be pasted.
fn bitmap(png: &[u8]) -> Result<Option<Vec<u8>>> {
    let picture = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .context("reading back the picture being copied")?
        .into_rgba8();
    let (width, height) = picture.dimensions();
    let row = (width as usize * 3).next_multiple_of(4);
    let Ok(length) = u32::try_from(row as u64 * u64::from(height)) else {
        return Ok(None);
    };
    let mut dib = Vec::with_capacity(INFO_HEADER as usize + length as usize);
    dib.extend(INFO_HEADER.to_le_bytes());
    dib.extend(width.to_le_bytes());
    dib.extend(height.to_le_bytes());
    // One plane, 24 bits to a pixel.
    dib.extend(1u16.to_le_bytes());
    dib.extend(24u16.to_le_bytes());
    // Not compressed; how long the pixels are; and no resolution and no
    // palette.
    dib.extend(0u32.to_le_bytes());
    dib.extend(length.to_le_bytes());
    dib.extend([0; 16]);
    for pixels in picture.rows().rev() {
        let start = dib.len();
        for image::Rgba([r, g, b, a]) in pixels {
            let over = |ink: u8| {
                let (ink, a) = (u32::from(ink), u32::from(*a));
                ((ink * a + 255 * (255 - a) + 127) / 255) as u8
            };
            dib.extend([over(*b), over(*g), over(*r)]);
        }
        dib.resize(start + row, 0);
    }
    Ok(Some(dib))
}

/// The `CF_DIB` `dib` with the file header a BMP starts with. The header says
/// where the pixels are, which is past the bitmap's own header, the masks
/// that follow the oldest one, and the palette.
fn bitmap_file(dib: &[u8]) -> Result<Vec<u8>> {
    const BITFIELDS: u32 = 3;
    const ALPHA_BITFIELDS: u32 = 6;
    let field = |at: usize| -> Result<u32> {
        let bytes = dib.get(at..at + 4).context("a bitmap cut short")?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
    };
    let header = field(0)?;
    if header < INFO_HEADER {
        bail!("a bitmap with a header of {header} bytes");
    }
    let depth = field(12)? >> 16;
    let masks: u32 = match (header, field(16)?) {
        (INFO_HEADER, BITFIELDS) => 12,
        (INFO_HEADER, ALPHA_BITFIELDS) => 16,
        _ => 0,
    };
    let colors = match (field(32)?, depth) {
        (0, 1..=8) => 1 << depth,
        (used, _) => used,
    };
    let length = FILE_HEADER as u64 + dib.len() as u64;
    let pixels = FILE_HEADER as u64 + u64::from(header) + u64::from(masks) + u64::from(colors) * 4;
    if pixels >= length {
        bail!("a bitmap with no pixels in it");
    }
    let mut file = Vec::with_capacity(length as usize);
    file.extend(b"BM");
    file.extend((length as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend((pixels as u32).to_le_bytes());
    file.extend(dib);
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A paste is written to a file and then opened again, so a type taken
    /// under an extension no decoder claims would be saved and never shown.
    #[test]
    fn every_type_a_paste_is_taken_under_can_be_read_back() {
        let readable = crate::image::decode::supported_extensions();
        for (kind, extension) in IMAGE_TYPES {
            assert!(
                readable.contains(extension),
                "{kind} is taken as .{extension}, which no decoder reads"
            );
        }
    }

    /// The bitmap is every program's lowest and Windows makes one of
    /// whatever else is there, so it is taken only where it is all there is.
    #[test]
    fn a_bitmap_is_taken_only_where_there_is_nothing_better() {
        let first = |offered: &[&str]| {
            let offered: Vec<String> = offered.iter().map(|name| name.to_string()).collect();
            first_picture(&offered).map(|offer| offer.mime)
        };
        assert_eq!(first(&[BITMAP, "PNG"]).as_deref(), Some("PNG"));
        assert_eq!(first(&["JFIF", "PNG", BITMAP]).as_deref(), Some("JFIF"));
        assert_eq!(first(&["HTML Format", BITMAP]).as_deref(), Some(BITMAP));
        assert_eq!(first(&["HTML Format"]), None);
    }

    /// What is copied as a bitmap is what a paste of one makes a file of: a
    /// width that leaves a row to be filled out, and a pixel half there.
    #[test]
    fn a_bitmap_makes_the_round_trip() {
        let mut picture = image::RgbaImage::new(3, 2);
        picture.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        picture.put_pixel(2, 0, image::Rgba([0, 0, 255, 255]));
        picture.put_pixel(1, 1, image::Rgba([0, 0, 0, 128]));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();

        let file = bitmap_file(&bitmap(png.get_ref()).unwrap().unwrap()).unwrap();
        let read = image::load_from_memory_with_format(&file, image::ImageFormat::Bmp)
            .unwrap()
            .into_rgb8();
        assert_eq!(read.dimensions(), (3, 2));
        assert_eq!(read.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(read.get_pixel(2, 0).0, [0, 0, 255]);
        assert_eq!(read.get_pixel(1, 1).0, [127, 127, 127]);
        assert_eq!(read.get_pixel(0, 1).0, [255, 255, 255], "nothing is white");
    }

    /// The pixels start after the masks, where a bitmap has them, and after
    /// the palette.
    #[test]
    fn a_bitmaps_pixels_are_found_past_what_is_ahead_of_them() {
        let starts = |depth: u16, compression: u32, used: u32| {
            let mut dib = vec![0; 4096];
            dib[0..4].copy_from_slice(&INFO_HEADER.to_le_bytes());
            dib[14..16].copy_from_slice(&depth.to_le_bytes());
            dib[16..20].copy_from_slice(&compression.to_le_bytes());
            dib[32..36].copy_from_slice(&used.to_le_bytes());
            let file = bitmap_file(&dib).unwrap();
            u32::from_le_bytes(file[10..14].try_into().unwrap())
        };
        assert_eq!(starts(24, 0, 0), 54);
        assert_eq!(starts(32, 3, 0), 54 + 12);
        assert_eq!(starts(8, 0, 0), 54 + 1024);
        assert_eq!(starts(8, 0, 2), 54 + 8);
        assert!(bitmap_file(&[40, 0, 0, 0]).is_err(), "cut short");
    }

    #[test]
    fn a_file_is_dropped_by_its_name_in_utf16() {
        let list = dropped(Path::new(r"C:\a.png"));
        assert_eq!(list[..4], 20u32.to_le_bytes());
        assert_eq!(list[16..20], 1u32.to_le_bytes());
        let named: Vec<u16> = list[20..]
            .chunks(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect();
        assert_eq!(String::from_utf16(&named).unwrap(), "C:\\a.png\0\0");
    }
}
