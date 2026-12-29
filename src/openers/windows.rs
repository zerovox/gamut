//! The programs that can open a file, as Windows lists them under "Open
//! with": the association handlers of the file's extension, those the user
//! would be recommended rather than every program that ever claimed it.
//!
//! The shell is asked to open the file in the program, rather than a command
//! line being put together here: a program from the Store has none, and one
//! that is already running takes the file in the window it has.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::UI::Shell::{
    ASSOC_FILTER, ASSOC_FILTER_NONE, ASSOC_FILTER_RECOMMENDED, ASSOCF_NONE,
    ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, BHID_DataObject, IAssocHandler, IObjectWithProgID,
    IShellItem, SEE_MASK_CLASSNAME, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHAssocEnumHandlers,
    SHCreateItemFromParsingName, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface as _, PCWSTR, PWSTR, w};

use super::shortened;
use crate::com::Apartment;

/// A program that can open the file: what the menu calls it, and the handler
/// that opens it.
#[derive(Clone, Debug)]
pub struct Opener {
    pub name: String,
    handler: IAssocHandler,
}

/// How long an answer is good for. The shell takes the better part of two
/// frames over one, on the event loop, and it is asked for with every file
/// stepped to; what it says changes when something is installed.
const KEPT: Duration = Duration::from_secs(60);

thread_local! {
    /// What the shell last said of each extension, and when. Each thread its
    /// own, a handler being for the thread that asked for it.
    static ANSWERS: RefCell<HashMap<OsString, (Instant, Vec<Opener>)>> = RefCell::default();
}

/// The programs that can open `path`, the default first; this program is
/// never among them.
pub fn for_file(path: &Path) -> Vec<Opener> {
    let Some(extension) = path.extension() else {
        return Vec::new();
    };
    let mut dotted = OsString::from(".");
    dotted.push(extension.to_ascii_lowercase());
    ANSWERS.with_borrow_mut(|answers| {
        answers.retain(|_, (at, _)| at.elapsed() < KEPT);
        let (_, openers) = answers.entry(dotted).or_insert_with_key(|dotted| {
            let openers = listed(&HSTRING::from(dotted), ASSOC_FILTER_RECOMMENDED);
            (Instant::now(), openers)
        });
        openers.clone()
    })
}

/// The programs registered for files named with `extension`, its dot
/// included, the default first.
fn listed(extension: &HSTRING, filter: ASSOC_FILTER) -> Vec<Opener> {
    let _com = Apartment::enter();
    let default = default_name(extension);
    let this = std::env::current_exe().ok();
    let mut openers: Vec<Opener> = handlers(extension, filter)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|handler| {
            // SAFETY: calls on a handler held here, each name the shell's
            // to be read once and given back.
            let (name, program) =
                unsafe { (taken(handler.GetUIName().ok()?), handler.GetName().ok()) };
            let program = program.map(|program| unsafe { taken(program) });
            let is_this = program
                .zip(this.as_ref())
                .is_some_and(|(program, this)| Path::new(&program) == this);
            (!is_this && !name.is_empty()).then_some(Opener { name, handler })
        })
        .collect();
    // Stable, so the rest stay in the order Windows lists them.
    openers.sort_by_key(|opener| Some(&opener.name) != default.as_ref());
    for opener in &mut openers {
        opener.name = shortened(&crate::escape_controls(&opener.name));
    }
    openers
}

fn handlers(
    extension: &HSTRING,
    filter: ASSOC_FILTER,
) -> windows::core::Result<Vec<IAssocHandler>> {
    let mut handlers = Vec::new();
    // SAFETY: the enumerator fills a slot that outlives the call, and says
    // how many it filled.
    unsafe {
        let listed = SHAssocEnumHandlers(extension, filter)?;
        loop {
            let mut next = [None];
            let mut fetched = 0;
            listed.Next(&mut next, Some(&mut fetched))?;
            match next {
                [Some(handler)] if fetched == 1 => handlers.push(handler),
                _ => return Ok(handlers),
            }
        }
    }
}

/// What the program that opens `extension` on a double click is called.
fn default_name(extension: &HSTRING) -> Option<String> {
    let mut name = [0; 512];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is as long as it is said to be.
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            extension,
            PCWSTR::null(),
            Some(PWSTR(name.as_mut_ptr())),
            &mut length,
        )
    }
    .ok()
    .ok()?;
    // The length counts the zero it is ended with.
    let name = name.get(..(length as usize).checked_sub(1)?)?;
    Some(String::from_utf16_lossy(name))
}

/// A string of the shell's, read and given back.
///
/// # Safety
///
/// `text` is one the shell handed over to be freed, and is not used after.
unsafe fn taken(text: PWSTR) -> String {
    // SAFETY: as the caller says; ended with a zero, as the shell's are.
    unsafe {
        let read = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        read
    }
}

/// Opens `path` in the program `opener` names. Returns once the request is
/// made; the program arrives in its own time.
pub fn open(opener: &Opener, path: &Path) -> Result<()> {
    let _com = Apartment::enter();
    let path =
        std::path::absolute(path).with_context(|| format!("naming {}", crate::shown_path(path)))?;
    // By the kind of file the program registered as its own, where it did.
    // Its handler would do as well, but that one from the Store takes the
    // file, answers that all is well, and opens nothing.
    // SAFETY: a call on an object held here, the name the shell's to be read
    // once and given back.
    let class = unsafe {
        opener
            .handler
            .cast::<IObjectWithProgID>()
            .and_then(|named| named.GetProgID())
            .map(|class| taken(class))
    };
    if let Ok(class) = class {
        return open_as(&HSTRING::from(class), &path)
            .with_context(|| format!("starting {}", opener.name));
    }
    // SAFETY: calls on objects held here, the name outliving its call.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None)
            .with_context(|| format!("naming {}", crate::shown_path(&path)))?;
        let file: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        opener
            .handler
            .Invoke(&file)
            .with_context(|| format!("starting {}", opener.name))
    }
}

/// Opens `path` as a double click would, were it a file of the kind `class`.
fn open_as(class: &HSTRING, path: &Path) -> windows::core::Result<()> {
    let path = HSTRING::from(path);
    let mut asked = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // What goes wrong is said here, not in a box of the shell's own.
        fMask: SEE_MASK_CLASSNAME | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(path.as_ptr()),
        lpClass: PCWSTR(class.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the structure is as long as it says it is, and it and the
    // strings it points to outlive the call.
    unsafe { ShellExecuteExW(&mut asked) }
}

/// Opens the text file at `path` in the program that opens text: the one a
/// double click would, had the file an extension that said it was text.
/// Asked by `.txt` rather than of the file, whose name has no extension.
///
/// Not `EDITOR`: what that names here is a program for a terminal, and the
/// window has none to give it.
pub fn edit(path: &Path) -> Result<()> {
    let _com = Apartment::enter();
    let editor = listed(&HSTRING::from(".txt"), ASSOC_FILTER_NONE)
        .into_iter()
        .next()
        .context("no program opens plain text")?;
    open(&editor, path)
}

/// Opens the web address `url` in the default browser, as a link clicked
/// anywhere else would be.
pub fn browse(url: &str) -> Result<()> {
    // Anything else ShellExecute would open as what it is, a program
    // included.
    ensure!(
        url.starts_with("https://") || url.starts_with("http://"),
        "{url} is not a web address"
    );
    let _com = Apartment::enter();
    // SAFETY: each string outlives the call.
    let said = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Not a handle but a number, and above 32 where it worked.
    ensure!(said.0 as usize > 32, "nothing opens {url}");
    Ok(())
}
