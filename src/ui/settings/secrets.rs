//! The Freesound key and a proxy with a password are kept by the system: on Windows locked for this user (DPAPI), on a Mac in the
//! Keychain, on Linux in the keyring by way of libsecret when that is there. Where nobody keeps them they stay in the settings file,
//! which only its owner may read, and the settings say so.
#[cfg(test)]
use super::tests::fake as system;
use super::*;
#[cfg(not(test))]
use real as system;

/// Why something that was kept is not there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gone {
    /// it is from another computer or another user, or somebody has deleted it
    Strange,
    /// the system would have it, but was not allowed to give it
    Closed,
}

/// What of `Settings::secrets` is kept as it is here. Not a part of the settings, so it makes no two of them different.
#[derive(Clone, Default, Debug)]
pub struct Secrets {
    known: [Option<String>; 2],
    gone: [Option<Gone>; 2],
    /// nobody keeps anything, or somebody has said no
    nobody: bool,
}

impl PartialEq for Secrets {
    fn eq(&self, _: &Secrets) -> bool {
        true
    }
}

const NAMES: [&str; 2] = ["freesound", "proxy"];
pub const FREESOUND: usize = 0;
pub const PROXY: usize = 1;

fn is_secret(i: usize, value: &str) -> bool {
    !value.is_empty() && (i == FREESOUND || value.contains('@'))
}

impl Settings {
    /// what they are, and what the file has instead
    fn pairs(&mut self) -> [(&mut String, &mut String); 2] {
        [(&mut self.freesound_key, &mut self.freesound_kept), (&mut self.proxy, &mut self.proxy_kept)]
    }

    /// Ask the system for what it keeps, it may ask the user first. What still stands in the file is given to it.
    pub fn unlock(mut self) -> Settings {
        if self.open_kept() {
            // when it can not be written the old file is still there
            let _ = self.save();
        }
        self
    }

    /// True when something was taken over from the text of the file.
    pub(super) fn open_kept(&mut self) -> bool {
        let mut secrets = std::mem::take(&mut self.secrets);
        for (i, (value, kept)) in self.pairs().into_iter().enumerate() {
            if value.is_empty() && !kept.is_empty() {
                match system::open(NAMES[i], kept) {
                    Ok(v) => (secrets.known[i], *value) = (Some(v.clone()), v),
                    Err(why) => secrets.gone[i] = Some(why),
                }
            }
        }
        self.secrets = secrets;
        let before = self.bare();
        self.keep();
        before && !self.bare()
    }

    /// Give the system what is new, and let it forget what is not used any more.
    pub(super) fn keep(&mut self) {
        let mut s = std::mem::take(&mut self.secrets);
        for (i, (value, kept)) in self.pairs().into_iter().enumerate() {
            // what did not open is not thrown away because the field is empty
            if s.known[i].as_ref() == Some(value) || value.is_empty() && s.known[i].is_none() {
                continue;
            }
            let new = if is_secret(i, value) && !s.nobody { system::keep(NAMES[i], value) } else { None };
            s.nobody |= new.is_none() && is_secret(i, value);
            if new.is_none() && !kept.is_empty() {
                system::forget(NAMES[i]);
            }
            s.known[i] = new.is_some().then(|| value.clone());
            s.gone[i] = None;
            *kept = new.unwrap_or_default();
        }
        self.secrets = s;
    }

    /// as they go into the file
    pub(super) fn without_kept(&self) -> Settings {
        let mut s = self.clone();
        let known = std::mem::take(&mut s.secrets.known);
        for ((value, _), known) in s.pairs().into_iter().zip(known) {
            if known.as_ref() == Some(value) {
                value.clear();
            }
        }
        s
    }

    /// nobody keeps the secrets there are, so they can be read in the settings file
    pub fn in_the_file(&self) -> bool {
        self.secrets.nobody && self.bare()
    }
    fn bare(&self) -> bool {
        let s = self.without_kept();
        is_secret(FREESOUND, &s.freesound_key) || is_secret(PROXY, &s.proxy)
    }

    /// why a field is empty that was not
    pub fn gone(&self, which: usize) -> Option<&'static str> {
        Some(match self.secrets.gone[which]? {
            Gone::Strange => t!("It was saved on another computer or by another user and can't be opened here. Please enter it again"),
            Gone::Closed => t!("The keyring of your system did not open. Restart rustcut and allow it, or enter it again"),
        })
    }
}

#[cfg_attr(test, allow(dead_code))]
#[cfg(windows)]
pub(super) mod real {
    use super::Gone;

    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    type Text = *const u16;
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(from: *const Blob, name: Text, more: *const Blob, _: usize, ask: usize, flags: u32, to: *mut Blob) -> i32;
        fn CryptUnprotectData(from: *const Blob, name: usize, more: *const Blob, _: usize, ask: usize, flags: u32, to: *mut Blob) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(p: *mut u8) -> usize;
    }
    /// it must not open a window
    const QUIET: u32 = 1;

    fn turned(from: &[u8], lock: bool) -> Option<Vec<u8>> {
        let from = Blob { len: from.len().try_into().ok()?, data: from.as_ptr().cast_mut() };
        let mut to = Blob { len: 0, data: std::ptr::null_mut() };
        // SAFETY: `from` is only read and outlives the call, `to` is written by it, everything else may be left out
        let ok = unsafe {
            if lock {
                CryptProtectData(&from, std::ptr::null(), std::ptr::null(), 0, 0, QUIET, &mut to)
            } else {
                CryptUnprotectData(&from, 0, std::ptr::null(), 0, 0, QUIET, &mut to)
            }
        };
        if ok == 0 || to.data.is_null() {
            return None;
        }
        // SAFETY: the call has made `len` bytes at `data`, which are ours to free, once and after the copy
        unsafe {
            let out = std::slice::from_raw_parts(to.data, to.len as usize).to_vec();
            LocalFree(to.data);
            Some(out)
        }
    }
    pub fn keep(_: &str, value: &str) -> Option<String> {
        Some(turned(value.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect())
    }
    pub fn open(_: &str, kept: &str) -> Result<String, Gone> {
        let byte = |c: &[u8]| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok();
        let bytes: Option<Vec<u8>> = kept.as_bytes().chunks(2).map(byte).collect();
        bytes.and_then(|b| turned(&b, false)).and_then(|b| String::from_utf8(b).ok()).ok_or(Gone::Strange)
    }
    pub fn forget(_: &str) {}
}

#[cfg_attr(test, allow(dead_code))]
#[cfg(target_os = "macos")]
pub(super) mod real {
    use super::Gone;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Ref = *mut c_void;
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        #[rustfmt::skip]
        fn SecKeychainFindGenericPassword(
            chain: *const c_void,
            n: u32,
            service: *const u8,
            m: u32,
            account: *const u8,
            len: *mut u32,
            data: *mut Ref,
            item: *mut Ref,
        ) -> i32;
        #[rustfmt::skip]
        fn SecKeychainAddGenericPassword(
            chain: Ref,
            n: u32,
            service: *const u8,
            m: u32,
            account: *const u8,
            len: u32,
            data: *const u8,
            item: *mut Ref,
        ) -> i32;
        fn SecKeychainItemModifyAttributesAndData(item: Ref, attributes: *const c_void, len: u32, data: *const u8) -> i32;
        fn SecKeychainItemDelete(item: Ref) -> i32;
        fn SecKeychainItemFreeContent(attributes: *const c_void, data: Ref) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(what: *const c_void);
    }
    const SERVICE: &str = "rustcut";
    const NOT_THERE: i32 = -25300;

    struct Item(Ref);
    impl Drop for Item {
        fn drop(&mut self) {
            // SAFETY: `find` only makes one of what it was given and has to release
            unsafe { CFRelease(self.0) }
        }
    }

    fn find(name: &str) -> Result<Item, i32> {
        let mut item = null_mut();
        let (n, m) = (SERVICE.len() as u32, name.len() as u32);
        // SAFETY: both texts are there for as long as their lengths say, and without a place for the password none is read
        let r = unsafe { SecKeychainFindGenericPassword(null(), n, SERVICE.as_ptr(), m, name.as_ptr(), null_mut(), null_mut(), &mut item) };
        if r == 0 && !item.is_null() { Ok(Item(item)) } else { Err(r) }
    }
    pub fn keep(name: &str, value: &str) -> Option<String> {
        let len = value.len() as u32;
        let r = match find(name) {
            // SAFETY: the item is alive and the value is `len` bytes long
            Ok(item) => unsafe { SecKeychainItemModifyAttributesAndData(item.0, null(), len, value.as_ptr()) },
            // SAFETY: as in `find`, and nobody wants the new item
            Err(_) => unsafe {
                let (n, m) = (SERVICE.len() as u32, name.len() as u32);
                SecKeychainAddGenericPassword(null_mut(), n, SERVICE.as_ptr(), m, name.as_ptr(), len, value.as_ptr(), null_mut())
            },
        };
        (r == 0).then(|| "keychain".into())
    }
    pub fn open(name: &str, _: &str) -> Result<String, Gone> {
        let (mut len, mut data) = (0, null_mut());
        let (n, m) = (SERVICE.len() as u32, name.len() as u32);
        // SAFETY: as in `find`, `len` and `data` are written by it
        let r = unsafe { SecKeychainFindGenericPassword(null(), n, SERVICE.as_ptr(), m, name.as_ptr(), &mut len, &mut data, null_mut()) };
        if r != 0 || data.is_null() {
            return Err(if r == NOT_THERE { Gone::Strange } else { Gone::Closed });
        }
        // SAFETY: it has made `len` bytes at `data`, which are freed once and after the copy
        let bytes = unsafe {
            let out = std::slice::from_raw_parts(data.cast::<u8>(), len as usize).to_vec();
            SecKeychainItemFreeContent(null(), data);
            out
        };
        String::from_utf8(bytes).map_err(|_| Gone::Strange)
    }
    pub fn forget(name: &str) {
        if let Ok(item) = find(name) {
            // SAFETY: the item is alive
            unsafe { SecKeychainItemDelete(item.0) };
        }
    }
}

#[cfg_attr(test, allow(dead_code))]
#[cfg(not(any(windows, target_os = "macos")))]
pub(super) mod real {
    use super::Gone;
    use libloading::{Library, Symbol};
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct Attribute {
        name: *const c_char,
        kind: c_int,
    }
    /// `SecretSchema` of libsecret
    #[repr(C)]
    struct Schema {
        name: *const c_char,
        flags: c_int,
        attributes: [Attribute; 32],
        reserved: c_int,
        more: [*mut c_void; 7],
    }
    type Error = *mut c_void;
    // the names and values of attributes come last, and a null after them
    type Store = unsafe extern "C" fn(*const Schema, *const c_char, *const c_char, *const c_char, *mut c_void, *mut Error, ...) -> c_int;
    type Lookup = unsafe extern "C" fn(*const Schema, *mut c_void, *mut Error, ...) -> *mut c_char;
    type Clear = unsafe extern "C" fn(*const Schema, *mut c_void, *mut Error, ...) -> c_int;
    type Free = unsafe extern "C" fn(*mut c_char);

    const WHAT: &CStr = c"what";

    fn schema() -> Schema {
        let attribute = |i: usize| Attribute { name: if i == 0 { WHAT.as_ptr() } else { null() }, kind: 0 };
        Schema {
            name: c"org.rustcut.Secret".as_ptr(),
            flags: 0,
            attributes: std::array::from_fn(attribute),
            reserved: 0,
            more: [null_mut(); 7],
        }
    }

    fn library() -> Option<&'static Library> {
        static LIBRARY: std::sync::OnceLock<Option<Library>> = std::sync::OnceLock::new();
        // SAFETY: what libsecret and glib do when they are loaded is safe on any thread
        LIBRARY.get_or_init(|| unsafe { Library::new("libsecret-1.so.0") }.ok()).as_ref()
    }

    pub fn keep(name: &str, value: &str) -> Option<String> {
        let (name, value) = (CString::new(name).ok()?, CString::new(value).ok()?);
        // SAFETY: the types are those of the headers of libsecret, every text ends with a 0 and outlives the call, no error is asked for
        let ok = unsafe {
            let store: Symbol<Store> = library()?.get(b"secret_password_store_sync\0").ok()?;
            let end = null::<c_char>();
            store(&schema(), null(), c"rustcut".as_ptr(), value.as_ptr(), null_mut(), null_mut(), WHAT.as_ptr(), name.as_ptr(), end)
        };
        (ok != 0).then(|| "keyring".into())
    }
    pub fn open(name: &str, _: &str) -> Result<String, Gone> {
        let read = || {
            let name = CString::new(name).ok()?;
            let mut error = null_mut();
            // SAFETY: as in `keep`. The text belongs to us and is freed once and after the copy
            unsafe {
                let lookup: Symbol<Lookup> = library()?.get(b"secret_password_lookup_sync\0").ok()?;
                let free: Symbol<Free> = library()?.get(b"secret_password_free\0").ok()?;
                let text = lookup(&schema(), null_mut(), &mut error, WHAT.as_ptr(), name.as_ptr(), null::<c_char>());
                if text.is_null() {
                    // the error is a few bytes once in a run, only glib could free it
                    return error.is_null().then_some(Err(Gone::Strange));
                }
                let out = CStr::from_ptr(text).to_string_lossy().into_owned();
                free(text);
                Some(Ok(out))
            }
        };
        read().unwrap_or(Err(Gone::Closed))
    }
    pub fn forget(name: &str) {
        let clear = || {
            let name = CString::new(name).ok()?;
            // SAFETY: as in `keep`
            unsafe {
                let clear: Symbol<Clear> = library()?.get(b"secret_password_clear_sync\0").ok()?;
                Some(clear(&schema(), null_mut(), null_mut(), WHAT.as_ptr(), name.as_ptr(), null::<c_char>()))
            }
        };
        clear();
    }
}
