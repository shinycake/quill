//! The languages of the keyboards the person set up in the system, the
//! current one first: what they type in, they likely speak.
//!
//! macOS and Windows list them. Linux has no one place for them (each
//! desktop, X11 and Wayland keep their own), so there the list is empty and
//! the languages of Quill and of the system stand for them.
#![deny(clippy::indexing_slicing)]

/// Language tags like `en-GB`. Ask on the main thread: macOS wants it.
#[cfg(target_os = "macos")]
pub fn languages() -> Vec<String> {
    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{CFType, CFTypeRef, TCFType};
    use core_foundation::string::{CFString, CFStringRef};
    use std::ffi::c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        static kTISPropertyInputSourceLanguages: CFStringRef;
        fn TISCopyCurrentKeyboardInputSource() -> CFTypeRef;
        fn TISCreateInputSourceList(properties: *const c_void, all: u8) -> CFArrayRef;
        fn TISGetInputSourceProperty(source: CFTypeRef, key: CFStringRef) -> *const c_void;
    }

    /// The first language of an input source is the one it is meant for.
    fn first_language(source: &CFType) -> Option<String> {
        // SAFETY: `source` is a live input source; the property is an array
        // of strings owned by it, retained here before it is read.
        unsafe {
            let list =
                TISGetInputSourceProperty(source.as_CFTypeRef(), kTISPropertyInputSourceLanguages);
            if list.is_null() {
                return None;
            }
            let list = CFArray::<CFString>::wrap_under_get_rule(list.cast());
            list.get(0).map(|language| language.to_string())
        }
    }

    let mut languages = Vec::new();
    // SAFETY: both functions return an object this code owns, or null; they
    // are called on the main thread, as Text Input Sources asks.
    unsafe {
        let current = TISCopyCurrentKeyboardInputSource();
        if !current.is_null() {
            let current = CFType::wrap_under_create_rule(current);
            languages.extend(first_language(&current));
        }
        // No properties: every source that is turned on.
        let sources = TISCreateInputSourceList(std::ptr::null(), 0);
        if !sources.is_null() {
            let sources = CFArray::<CFType>::wrap_under_create_rule(sources);
            languages.extend(sources.iter().filter_map(|source| first_language(&source)));
        }
    }
    languages
}

#[cfg(windows)]
pub fn languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::{LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, GetKeyboardLayoutList,
    };

    // SAFETY: no layouts asked for and no buffer given: it only counts.
    let count = unsafe { GetKeyboardLayoutList(0, std::ptr::null_mut()) }.clamp(0, 64);
    let mut layouts = vec![std::ptr::null_mut(); count as usize];
    // SAFETY: the buffer holds `count` handles.
    let written = unsafe { GetKeyboardLayoutList(count, layouts.as_mut_ptr()) };
    layouts.truncate(written.max(0) as usize);
    // SAFETY: 0 is the calling thread.
    let current = unsafe { GetKeyboardLayout(0) };
    std::iter::once(current)
        .chain(layouts)
        .filter_map(|layout| {
            // The low word of a layout handle is its language.
            let language = (layout as usize & 0xffff) as u32;
            let mut name = [0_u16; 85];
            // SAFETY: the buffer holds LOCALE_NAME_MAX_LENGTH characters.
            let length = unsafe {
                LCIDToLocaleName(
                    language,
                    name.as_mut_ptr(),
                    name.len() as i32,
                    LOCALE_ALLOW_NEUTRAL_NAMES,
                )
            };
            // The length counts the closing zero.
            let name = name.get(..usize::try_from(length).ok()?.checked_sub(1)?)?;
            Some(String::from_utf16_lossy(name))
        })
        .collect()
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn languages() -> Vec<String> {
    Vec::new()
}
