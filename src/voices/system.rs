//! SAPI on Windows, which speaks with the newer OneCore voices too, `say` on a Mac, and espeak-ng elsewhere: a library that
//! speech-dispatcher brings along on most desktops.
use super::Voice;
use std::path::Path;

pub use system::{all, say};

// stays English
#[cfg(windows)]
mod system {
    use super::*;
    use windows::Win32::Media::Audio::WAVEFORMATEX;
    use windows::Win32::Media::Speech::*;
    use windows::Win32::System::Com::*;
    use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, Result, w};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LCIDToLocaleName(id: u32, name: *mut u16, most: i32, flags: u32) -> i32;
    }

    /// `SPDFID_WaveFormatEx`
    const WAVE: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
    const RATE: u32 = 22050;

    /// Has to live longer than everything that is made with it.
    struct Com(bool);
    impl Com {
        fn new() -> Com {
            // SAFETY: each one that worked is ended once and on the same thread, in `drop`
            Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: see `new`
                unsafe { CoUninitialize() }
            }
        }
    }

    fn text(from: Result<PWSTR>) -> String {
        let Ok(from) = from else { return String::new() };
        // SAFETY: the call that gave it has ended it with a zero, and it is ours to free, once and after the copy
        unsafe {
            let out = from.to_string().unwrap_or_default();
            CoTaskMemFree(Some(from.0 as _));
            out
        }
    }

    /// "409;9" is English of the US
    fn locale(ids: &str) -> String {
        let id = ids.split(';').next().and_then(|id| u32::from_str_radix(id.trim(), 16).ok()).unwrap_or(0);
        let mut name = [0; 85];
        // SAFETY: it writes no more than the length it is told
        let n = unsafe { LCIDToLocaleName(id, name.as_mut_ptr(), name.len() as i32, 0) };
        String::from_utf16_lossy(&name[..(n - 1).max(0) as usize])
    }

    fn tokens() -> Vec<(Voice, ISpObjectToken)> {
        let mut out: Vec<(Voice, ISpObjectToken)> = vec![];
        // the newer ones first: some people are in both, there as "Microsoft David Desktop"
        for place in [
            w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices"),
            w!("HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices"),
        ] {
            let mut each = || -> Result<()> {
                // SAFETY: calls of COM with texts that end with a zero, on a thread whose `Com` the caller holds
                unsafe {
                    let category: ISpObjectTokenCategory = CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
                    category.SetId(place, false)?;
                    let all = category.EnumTokens(PCWSTR::null(), PCWSTR::null())?;
                    let mut n = 0;
                    all.GetCount(&mut n)?;
                    for i in 0..n {
                        let token = all.Item(i)?;
                        let Ok(about) = token.OpenKey(w!("Attributes")) else { continue };
                        let name = text(about.GetStringValue(w!("Name")));
                        let lang = locale(&text(about.GetStringValue(w!("Language"))));
                        let voice = Voice { id: text(token.GetId()), name: name.replace(" Desktop", ""), lang };
                        if !voice.name.is_empty() && !out.iter().any(|(v, _)| (&v.name, &v.lang) == (&voice.name, &voice.lang)) {
                            out.push((voice, token));
                        }
                    }
                }
                Ok(())
            };
            // one of the two places may be missing
            let _ = each();
        }
        out
    }

    pub fn all() -> Vec<Voice> {
        let _com = Com::new();
        tokens().into_iter().map(|t| t.0).collect()
    }

    pub fn say(voice: &Voice, text: &str, speed: f32, pitch: f32, to: &Path) -> std::result::Result<(), String> {
        let _com = Com::new();
        let token = tokens().into_iter().find(|t| t.0.id == voice.id).ok_or_else(|| super::gone(voice))?.1;
        let wide = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // 10 steps are three times as fast, and a third higher
        let rate = (speed.ln() / 3f32.ln() * 10.0).round() as i32;
        let pitch = HSTRING::from(format!("<pitch absmiddle=\"{}\"/>", (pitch * 2.0).round()));
        let speak = || -> Result<()> {
            // SAFETY: as in `tokens`, and format and path outlive the calls that read them
            unsafe {
                let file: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL)?;
                file.BindToFile(&HSTRING::from(to.as_os_str()), SPFM_CREATE_ALWAYS, Some(&WAVE), Some(&wide), 0)?;
                let v: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL)?;
                v.SetOutput(&file, true)?;
                v.SetVoice(&token)?;
                v.SetRate(rate)?;
                v.Speak(&pitch, (SPF_IS_XML.0 | SPF_PERSIST_XML.0) as u32, None)?;
                // without this flag a text that begins with < is read as commands
                v.Speak(&HSTRING::from(text), SPF_IS_NOT_XML.0 as u32, None)?;
                file.Close()
            }
        };
        speak().map_err(|e| super::failed(voice, &e.message()))
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use crate::lock::Mutex;
    use crate::media::within;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    // stays English
    fn say_command() -> Command {
        let mut c = Command::new("/usr/bin/say");
        // or it takes letters for something else when rustcut was not started in a terminal
        c.env("LC_ALL", "en_US.UTF-8");
        c
    }

    /// what the system said last, asking takes it a while
    static KNOWN: Mutex<Vec<Voice>> = Mutex::new(vec![]);

    pub fn all() -> Vec<Voice> {
        let mut c = say_command();
        c.args(["-v", "?"]).stdin(Stdio::null());
        let said = within(c, Duration::from_secs(30)).map(|o| o.stdout).unwrap_or_default();
        let all: Vec<Voice> = String::from_utf8_lossy(&said).lines().filter_map(super::listed).collect();
        let mut known = KNOWN.lock().unwrap();
        if !all.is_empty() {
            *known = all;
        }
        known.clone()
    }

    pub fn say(voice: &Voice, text: &str, speed: f32, pitch: f32, to: &Path) -> Result<(), String> {
        let is = |v: &Voice| v.id == voice.id;
        if !KNOWN.lock().unwrap().iter().any(is) && !all().iter().any(is) {
            return Err(super::gone(voice));
        }
        // [[ ]] are commands to the voice, so none of the text may stay one
        // stays English
        let text = format!("[[pbas {pitch:+.1}]] {}", text.replace(['[', ']'], " "));
        let input = to.with_extension("txt");
        std::fs::write(&input, text).map_err(|e| crate::model::plain(&e))?;
        let run = || {
            let mut c = say_command();
            c.args(["-v", &voice.id, "--file-format=WAVE", "--data-format=LEI16@22050", "-f", "-"]);
            if speed != 1.0 {
                c.args(["-r", &format!("{:.0}", 175.0 * speed)]);
            }
            c.arg("-o").arg(to).stdin(std::fs::File::open(&input)?);
            within(c, Duration::from_secs(900))
        };
        let out = run();
        let _ = std::fs::remove_file(&input);
        match out {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(super::failed(voice, String::from_utf8_lossy(&o.stderr).trim())),
            Err(e) => Err(super::failed(voice, &e.to_string())),
        }
    }
}

/// a line of `say -v ?`: "Eddy (English (US))    en_US    # Hello! My name is Eddy."
#[cfg(any(target_os = "macos", test))]
fn listed(line: &str) -> Option<Voice> {
    let (name, lang) = line.split(" # ").next()?.trim().rsplit_once(char::is_whitespace)?;
    let fits = lang.len() >= 2 && lang.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c));
    let (id, shown) = (name.trim(), name.split(" (").next()?.trim());
    (fits && !shown.is_empty()).then(|| Voice { id: id.into(), name: shown.into(), lang: lang.replace('_', "-") })
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;
    use crate::lock::Mutex;
    use libloading::{Library, Symbol};
    use std::ffi::{CStr, CString, c_char, c_int, c_short, c_uint, c_void};
    use std::ptr::{null, null_mut};

    /// `espeak_VOICE`
    #[repr(C)]
    struct Known {
        name: *const c_char,
        /// how well it fits as one byte, then the language
        languages: *const c_char,
        identifier: *const c_char,
        kind: [u8; 4],
        score: c_int,
        spare: *mut c_void,
    }
    type Give = unsafe extern "C" fn(*const c_short, c_int, *mut c_void) -> c_int;

    const SYNCHRONOUS: c_int = 2;
    /// it would end the program when its files are missing
    const DONT_EXIT: c_int = 0x8000;
    /// Only UTF-8. The bits for SSML and for phonemes in [[ ]] are not set, so nothing in a text is a command.
    const PLAIN: c_uint = 1;
    const RATE: c_int = 1;
    const PITCH: c_int = 3;

    struct Espeak {
        lib: Library,
        rate: u32,
    }
    /// It has one voice and one sound for the whole program, so whoever uses it holds this.
    static ESPEAK: Mutex<Option<Espeak>> = Mutex::new(None);
    static SOUND: Mutex<Vec<i16>> = Mutex::new(vec![]);

    unsafe extern "C" fn give(sound: *const c_short, n: c_int, _: *mut c_void) -> c_int {
        if !sound.is_null() && n > 0 {
            // SAFETY: espeak-ng has written `n` samples there, they stay until this returns
            SOUND.lock().unwrap().extend(unsafe { std::slice::from_raw_parts(sound, n as usize) });
        }
        0
    }

    fn open() -> Option<Espeak> {
        // SAFETY: the types are those of speak_lib.h, and the library is never closed after this worked
        unsafe {
            let lib = Library::new("libespeak-ng.so.1").ok()?;
            let begin: Symbol<unsafe extern "C" fn(c_int, c_int, *const c_char, c_int) -> c_int> = lib.get(b"espeak_Initialize\0").ok()?;
            let rate = begin(SYNCHRONOUS, 0, null(), DONT_EXIT);
            let listen: Symbol<unsafe extern "C" fn(Give)> = lib.get(b"espeak_SetSynthCallback\0").ok()?;
            listen(give);
            (rate > 0).then_some(Espeak { rate: rate as u32, lib })
        }
    }

    fn with<T>(run: impl FnOnce(&Espeak) -> Option<T>) -> Option<T> {
        let mut e = ESPEAK.lock().unwrap();
        if e.is_none() {
            *e = open();
        }
        run(e.as_ref()?)
    }

    pub fn all() -> Vec<Voice> {
        let text = |p: *const c_char| {
            // SAFETY: a text of the list below that ends with a zero, or nothing
            if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
        };
        with(|e| {
            let mut out = vec![];
            // SAFETY: the list ends with a null and stays until the next call, which has to wait for the lock. A language is one byte
            // and then a text, so there is something behind the byte.
            unsafe {
                let list: Symbol<unsafe extern "C" fn(*const Known) -> *const *const Known> = e.lib.get(b"espeak_ListVoices\0").ok()?;
                let mut at = list(null());
                while !at.is_null() && !(*at).is_null() {
                    let v = &**at;
                    let (id, lang) = (text(v.identifier), if v.languages.is_null() { String::new() } else { text(v.languages.add(1)) });
                    // those of MBROLA need another program
                    if !id.starts_with("mb/") {
                        out.push(Voice { id, name: text(v.name).replace('_', " ").trim().into(), lang: super::tag(&lang) });
                    }
                    at = at.add(1);
                }
            }
            Some(out)
        })
        .unwrap_or_default()
    }

    pub fn say(voice: &Voice, text: &str, speed: f32, pitch: f32, to: &Path) -> Result<(), String> {
        let (id, words) = (CString::new(voice.id.clone()), CString::new(text));
        let (Ok(id), Ok(words)) = (id, words) else { return Err(super::gone(voice)) };
        let made = with(|e| {
            SOUND.lock().unwrap().clear();
            // SAFETY: as in `open`, both texts end with a zero and outlive the calls. It returns when all of the sound was given
            unsafe {
                let choose: Symbol<unsafe extern "C" fn(*const c_char) -> c_int> = e.lib.get(b"espeak_SetVoiceByName\0").ok()?;
                let set: Symbol<unsafe extern "C" fn(c_int, c_int, c_int) -> c_int> = e.lib.get(b"espeak_SetParameter\0").ok()?;
                type Synth = unsafe extern "C" fn(*const c_void, usize, c_uint, c_int, c_uint, c_uint, *mut c_uint, *mut c_void) -> c_int;
                let synth: Symbol<Synth> = e.lib.get(b"espeak_Synth\0").ok()?;
                if choose(id.as_ptr()) != 0 {
                    return None;
                }
                set(RATE, (175.0 * speed).round() as c_int, 0);
                // 50 is the voice as it is, and 0 and 100 are an octave away
                set(PITCH, (50.0 + pitch * 50.0 / 12.0).round() as c_int, 0);
                let size = words.as_bytes_with_nul().len();
                (synth(words.as_ptr().cast(), size, 0, 0, 0, PLAIN, null_mut(), null_mut()) == 0).then_some(())?;
            }
            Some((std::mem::take(&mut *SOUND.lock().unwrap()), e.rate))
        });
        let (sound, rate) = made.ok_or_else(|| super::gone(voice))?;
        crate::voices::write_wav(&sound, rate, to)
    }
}

/// "en-gb" as others write it: "en-GB"
#[cfg(not(any(windows, target_os = "macos")))]
fn tag(lang: &str) -> String {
    match lang.split_once('-') {
        Some((a, b)) if b.len() == 2 => format!("{a}-{}", b.to_uppercase()),
        _ => lang.into(),
    }
}

fn gone(voice: &Voice) -> String {
    let name = if voice.name.is_empty() { &voice.id } else { &voice.name };
    tf!("The voice {name} is not on this computer. Choose another one")
}
#[cfg(any(windows, target_os = "macos"))]
fn failed(voice: &Voice, why: &str) -> String {
    tf!("{} can't read this: {why}", voice.name)
}

#[test]
fn the_list_of_a_mac_is_understood() {
    let v = |line| listed(line).map(|v| (v.id, v.name, v.lang));
    let is = |a: &str, b: &str, c: &str| Some((a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(v("Milena              ru_RU    # Здравствуйте! Меня зовут Милена."), is("Milena", "Milena", "ru-RU"));
    let long = "Eddy (English (US)) en_US    # Hello! My name is Eddy.";
    assert_eq!(v(long), is("Eddy (English (US))", "Eddy", "en-US"));
    assert_eq!(v("Majed               ar_001   # مرحبًا"), is("Majed", "Majed", "ar-001"));
    assert_eq!((v(""), v("nothing")), (None, None));
}
