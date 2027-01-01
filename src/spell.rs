//! Which words are written wrongly, asked of what the system brings: ISpellChecker on Windows, NSSpellChecker on a Mac, and on Linux
//! hunspell with its dictionaries when they are installed. Nothing goes to the internet and nothing is in our download. A word is
//! right when one of the languages knows it, so a project can have several of them.
#[cfg(feature = "testing")]
use fake as system;
#[cfg(not(feature = "testing"))]
use real as system;

use crate::speech::Known;
use eframe::egui::Context;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::mpsc::{Receiver, Sender, channel};

/// A Mac asks from the thread of the window only, and answers at once. Elsewhere dictionaries take a while to load.
const HERE: bool = cfg!(any(feature = "testing", target_os = "macos"));
/// suggestions for one word
const FEW: usize = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
}

/// in which script a language is written, None for those without a checker of words
fn script(code: &str) -> Option<Script> {
    Some(match short(code).as_str() {
        "ru" | "uk" | "be" | "bg" | "mk" | "sr" | "kk" | "ky" | "tg" | "mn" | "tt" | "ba" => Script::Cyrillic,
        "el" => Script::Greek,
        "ar" | "he" | "fa" | "ur" | "hi" | "bn" | "gu" | "kn" | "ml" | "mr" | "ne" | "pa" | "ta" | "te" | "th" | "km" | "my" | "ka"
        | "hy" | "ja" | "zh" | "ko" | "yue" => return None,
        _ => Script::Latin,
    })
}
fn script_of(word: &str) -> Option<Script> {
    word.chars().find(|c| c.is_alphabetic()).and_then(|c| match c {
        'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{24f}' => Some(Script::Latin),
        '\u{370}'..='\u{3ff}' => Some(Script::Greek),
        '\u{400}'..='\u{52f}' => Some(Script::Cyrillic),
        _ => None,
    })
}
/// "ru_RU" and "ru-RU" are "ru"
fn short(code: &str) -> String {
    code.split(['-', '_', '.', '@']).next().unwrap_or("").to_lowercase()
}

/// Which of the dictionaries that are there to use: more languages would find every typing mistake to be a word of one of them. For
/// each that somebody `wants` the one of his country, or two of them. Where only a few are installed somebody has chosen them.
fn choose(there: &[String], wants: &[String]) -> Vec<String> {
    let all: BTreeSet<String> = there.iter().map(|t| short(t)).collect();
    let wants: Vec<String> = wants.iter().cloned().chain(all.iter().filter(|_| all.len() <= 4).cloned()).collect();
    let same = |a: &str, b: &str| a.replace('-', "_").eq_ignore_ascii_case(&b.replace('-', "_"));
    let mut out: Vec<String> = vec![];
    for want in &wants {
        let want = want.split(['.', '@']).next().unwrap_or("");
        let mut fits: Vec<&String> = there.iter().filter(|t| short(t) == short(want) && script(t).is_some()).collect();
        fits.sort_by_key(|t| (!same(t, want), !["en_US", "en_GB"].iter().any(|c| same(t, c))));
        let own = out.iter().filter(|o| short(o) == short(want)).count();
        fits.retain(|t| !out.contains(t));
        out.extend(fits.into_iter().take(2 - own.min(2)).cloned());
    }
    out.truncate(8);
    out
}

/// The words of a text that a dictionary may know: no numbers, addresses, names of files and brands like iPhone.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    for part in text.split_whitespace() {
        let at = part.as_ptr() as usize - text.as_ptr() as usize;
        let address = part.contains(['@', '#', '/', '\\', '_', '<', '>'])
            || part.char_indices().any(|(i, c)| c == '.' && part[i + 1..].starts_with(char::is_alphanumeric));
        if address {
            continue;
        }
        let own = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '\u{301}');
        for word in part.split(|c| !own(c)) {
            let from = at + word.as_ptr() as usize - part.as_ptr() as usize;
            let lead = word.len() - word.trim_start_matches(|c: char| !c.is_alphanumeric()).len();
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            let capitals = word.chars().skip(1).filter(|c| c.is_uppercase()).count();
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            let brand = capitals > 0 && capitals + 1 < letters && !word.contains('-');
            if letters < 2 || brand || word.chars().any(char::is_numeric) {
                continue;
            }
            out.push(from + lead..from + lead + word.len());
        }
    }
    out
}

/// What answers, one checker for each language.
struct Desk {
    all: Vec<(Script, system::Checker)>,
}
impl Desk {
    fn open(wants: &[String]) -> (Desk, Vec<String>) {
        let (mut all, mut names) = (vec![], vec![]);
        for code in choose(&system::there(), wants) {
            if let Some((s, c)) = script(&code).zip(system::Checker::open(&code)) {
                all.push((s, c));
                names.push(code);
            }
        }
        (Desk { all }, names)
    }
    fn of(&self, word: &str) -> impl Iterator<Item = &system::Checker> {
        let script = script_of(word);
        self.all.iter().filter(move |c| Some(c.0) == script).map(|c| &c.1)
    }
    /// true too when nobody knows the script
    fn right(&self, word: &str) -> bool {
        let mut asked = self.of(word).map(|c| c.right(word)).peekable();
        asked.peek().is_none() || asked.any(|r| r)
    }
    fn tips(&self, word: &str) -> Vec<String> {
        // the best of each language first
        let all: Vec<Vec<String>> = self.of(word).map(|c| c.tips(word)).collect();
        let mut out: Vec<String> = vec![];
        for i in 0..FEW {
            for tip in all.iter().filter_map(|t| t.get(i)) {
                if !out.contains(tip) {
                    out.push(tip.clone());
                }
            }
        }
        out.truncate(FEW);
        out
    }
}

enum Ask {
    Right(String),
    Tips(String),
}
enum Say {
    There(Vec<String>),
    Right(String, bool),
    Tips(String, Vec<String>),
}
fn answer(desk: &Desk, ask: Ask) -> Say {
    match ask {
        Ask::Right(w) => {
            let r = desk.right(&w);
            Say::Right(w, r)
        }
        Ask::Tips(w) => {
            let t = desk.tips(&w);
            Say::Tips(w, t)
        }
    }
}

enum Desks {
    Here(Desk),
    Away(Sender<Ask>, Receiver<Say>),
}

/// What the window knows of all this. It never waits: a word is right until something else is known.
#[derive(Default)]
pub struct Spell {
    desk: Option<Desks>,
    there: Option<Vec<String>>,
    /// None while somebody looks it up
    right: HashMap<String, Option<bool>>,
    tips: HashMap<String, Option<Vec<String>>>,
    /// the words of the settings, and as which text they were read
    mine: (String, Known),
}

impl Spell {
    /// The languages it uses, None while it looks. `wants`: the languages somebody writes in, the most likely first.
    pub fn languages(&mut self, ctx: &Context, wants: impl FnOnce() -> Vec<String>) -> Option<&[String]> {
        if self.desk.is_none() {
            let mut wants = wants();
            wants.extend(crate::lang::system());
            wants.extend([crate::lang::now().code.to_string(), "en".into()]);
            self.desk = Some(if HERE {
                let (desk, there) = Desk::open(&wants);
                self.there = Some(there);
                Desks::Here(desk)
            } else {
                let ((ask, asks), (say, says)) = (channel::<Ask>(), channel());
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let (desk, there) = Desk::open(&wants);
                    let mut next = Some(Say::There(there));
                    while let Some(s) = next {
                        if say.send(s).is_err() {
                            return;
                        }
                        next = match asks.try_recv() {
                            Ok(a) => Some(a),
                            // all that is known now shows at once
                            Err(_) => {
                                ctx.request_repaint();
                                asks.recv().ok()
                            }
                        }
                        .map(|a| answer(&desk, a));
                    }
                });
                Desks::Away(ask, says)
            });
        }
        if let Some(Desks::Away(_, says)) = &self.desk {
            for s in says.try_iter().collect::<Vec<_>>() {
                self.hear(s);
            }
        }
        self.there.as_deref()
    }

    fn hear(&mut self, s: Say) {
        match s {
            Say::There(all) => self.there = Some(all),
            Say::Right(w, r) => _ = self.right.insert(w, Some(r)),
            Say::Tips(w, t) => _ = self.tips.insert(w, Some(t)),
        }
    }
    fn ask(&mut self, ask: Ask) {
        let said = match self.desk.as_ref() {
            Some(Desks::Here(desk)) => Some(answer(desk, ask)),
            Some(Desks::Away(to, _)) => {
                let _ = to.send(ask);
                None
            }
            None => None,
        };
        said.into_iter().for_each(|s| self.hear(s));
    }

    /// Which words of a text are wrong, as far as one knows by now. `mine`: the list out of the settings. Where most of the words
    /// are unknown it is another language, and nothing is marked.
    pub fn wrong(&mut self, text: &str, mine: &str) -> Vec<Range<usize>> {
        if self.mine.0 != mine {
            self.mine = (mine.into(), Known::read(mine));
        }
        let all = words(text);
        let (mut wrong, mut known) = (vec![], 0);
        for r in all {
            let word = plain(&text[r.clone()]);
            if !self.right.contains_key(&word) {
                // somebody could type for days
                if self.right.len() > 50_000 {
                    self.right.clear();
                }
                self.right.insert(word.clone(), None);
                self.ask(Ask::Right(word.clone()));
            }
            let right = self.right[&word];
            known += right.is_some() as usize;
            if right == Some(false) && !self.mine.1.has(&word) {
                wrong.push(r);
            }
        }
        if known > 1 && wrong.len() * 2 > known { vec![] } else { wrong }
    }

    /// what the word could be, None while it is looked up
    pub fn tips(&mut self, word: &str) -> Option<&[String]> {
        let word = plain(word);
        if !self.tips.contains_key(&word) {
            self.tips.insert(word.clone(), None);
            self.ask(Ask::Tips(word.clone()));
        }
        self.tips[&word].as_deref()
    }
}

/// as dictionaries have it: a plain apostrophe, and no accent that shows how a word is spoken
fn plain(word: &str) -> String {
    word.replace('’', "'").replace('\u{301}', "")
}

/// In tests a word is wrong when it has "zz" in it, and right without.
#[cfg(feature = "testing")]
mod fake {
    pub struct Checker;
    pub fn there() -> Vec<String> {
        ["en_US", "ru_RU", "de_DE"].map(String::from).to_vec()
    }
    impl Checker {
        pub fn open(_: &str) -> Option<Checker> {
            Some(Checker)
        }
        pub fn right(&self, word: &str) -> bool {
            !word.contains("zz") && !word.contains("ъъ")
        }
        pub fn tips(&self, word: &str) -> Vec<String> {
            vec![word.replace("zz", "z"), word.replace("zz", "")]
        }
    }
}

#[cfg_attr(feature = "testing", allow(dead_code))]
#[cfg(windows)]
mod real {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    const FACTORY: Guid = Guid(0x7AB36653, 0x1796, 0x484B, [0xBD, 0xFA, 0xE7, 0x4F, 0x1D, 0xB7, 0xC1, 0xDC]);
    const IFACTORY: Guid = Guid(0x8E018A9D, 0x2415, 0x4677, [0xBF, 0x08, 0x79, 0x4E, 0xA6, 0x1F, 0x94, 0xBB]);
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(_: *mut c_void, how: u32) -> i32;
        fn CoCreateInstance(class: *const Guid, outer: *mut c_void, context: u32, id: *const Guid, out: *mut *mut c_void) -> i32;
        fn CoTaskMemFree(p: *mut c_void);
    }
    const OK: i32 = 0;

    /// An object of Windows that we hold once. Its functions are a list, the first three are those of IUnknown.
    struct Object(*mut c_void);
    impl Object {
        fn new(p: *mut c_void) -> Option<Object> {
            // not `then_some`: that would make one of nothing, and let go of it
            (!p.is_null()).then(|| Object(p))
        }
        /// # Safety
        /// `F` has to be the type of the function with this number.
        unsafe fn function<F: Copy>(&self, n: usize) -> F {
            const { assert!(size_of::<F>() == size_of::<usize>()) };
            // SAFETY: an object begins with the address of its list of functions
            unsafe { *(*self.0.cast::<*const F>()).add(n) }
        }
        /// calls a function that takes an optional text and gives another object
        ///
        /// # Safety
        /// The function with this number has to be one of those.
        unsafe fn get(&self, n: usize, text: Option<&str>) -> Option<Object> {
            let mut out = null_mut();
            // SAFETY: the caller knows the function, the text ends with a 0 and outlives the call, `out` is written by it
            let r = unsafe {
                match text {
                    Some(text) => {
                        type F = unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> i32;
                        self.function::<F>(n)(self.0, wide(text).as_ptr(), &mut out)
                    }
                    None => {
                        type F = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
                        self.function::<F>(n)(self.0, &mut out)
                    }
                }
            };
            if r >= OK { Object::new(out) } else { None }
        }
        /// All of an IEnumString.
        ///
        /// # Safety
        /// It has to be one.
        unsafe fn texts(&self) -> Vec<String> {
            type Next = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16, *mut u32) -> i32;
            let mut out = vec![];
            while out.len() < 1000 {
                let (mut text, mut got) = (null_mut(), 0);
                // SAFETY: function 3 of it is Next, which writes one text that is ours to free, once and after the copy
                unsafe {
                    if self.function::<Next>(3)(self.0, 1, &mut text, &mut got) != OK || text.is_null() {
                        break;
                    }
                    let len = (0..).take_while(|i| *text.add(*i) != 0).count();
                    out.push(String::from_utf16_lossy(std::slice::from_raw_parts(text, len)));
                    CoTaskMemFree(text.cast());
                }
            }
            out
        }
    }
    impl Drop for Object {
        fn drop(&mut self) {
            type Release = unsafe extern "system" fn(*mut c_void) -> u32;
            // SAFETY: function 2 of every object is Release, and we hold it once
            unsafe { self.function::<Release>(2)(self.0) };
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().filter(|c| *c != 0).chain([0]).collect()
    }

    fn factory() -> Option<Object> {
        let mut out = null_mut();
        // SAFETY: the ids are those of spellcheck.h, `out` is written by the call. This thread is only for this, and keeps its COM
        // until it ends.
        let r = unsafe {
            CoInitializeEx(null_mut(), 0);
            CoCreateInstance(&FACTORY, null_mut(), 1, &IFACTORY, &mut out)
        };
        if r == OK { Object::new(out) } else { None }
    }
    pub fn there() -> Vec<String> {
        // SAFETY: function 3 of ISpellCheckerFactory is get_SupportedLanguages, which gives an IEnumString
        factory().and_then(|f| unsafe { Some(f.get(3, None)?.texts()) }).unwrap_or_default()
    }
    pub struct Checker(Object);
    impl Checker {
        pub fn open(code: &str) -> Option<Checker> {
            // SAFETY: function 5 of ISpellCheckerFactory is CreateSpellChecker
            unsafe { factory()?.get(5, Some(code)) }.map(Checker)
        }
        pub fn right(&self, word: &str) -> bool {
            // SAFETY: function 4 of ISpellChecker is Check and gives an IEnumSpellingError. Function 3 of that is Next, which gives an
            // error, or S_FALSE when there is none
            unsafe { self.0.get(4, Some(word)).is_none_or(|errors| errors.get(3, None).is_none()) }
        }
        pub fn tips(&self, word: &str) -> Vec<String> {
            // SAFETY: function 5 of ISpellChecker is Suggest, which gives an IEnumString
            unsafe { self.0.get(5, Some(word)).map_or(vec![], |all| all.texts()) }
        }
    }

    /// Only a Windows can say whether the numbers of the functions are right.
    #[test]
    fn windows_knows_words() {
        let there = there();
        println!("SPELL {there:?}");
        let Some(english) = there.iter().find(|l| l.starts_with("en")) else { return };
        let c = Checker::open(english).unwrap();
        assert!(c.right("caption") && !c.right("captoin"));
        assert!(c.tips("captoin").contains(&"caption".into()), "{:?}", c.tips("captoin"));
        assert!(Checker::open("xx-XX").is_none());
    }
}

#[cfg_attr(feature = "testing", allow(dead_code))]
#[cfg(target_os = "macos")]
mod real {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{MainThreadMarker, msg_send};
    use objc2_foundation::{NSArray, NSRange, NSString};

    /// only on the thread of the window
    fn shared() -> Option<Retained<AnyObject>> {
        MainThreadMarker::new()?;
        let class = AnyClass::get(c"NSSpellChecker")?;
        // SAFETY: a method of the class without arguments that gives the one object there is
        unsafe { msg_send![class, sharedSpellChecker] }
    }
    pub fn there() -> Vec<String> {
        // SAFETY: a property that is a list of texts
        let all: Option<Retained<NSArray<NSString>>> = shared().map(|s| unsafe { msg_send![&s, availableLanguages] });
        all.map_or(vec![], |a| a.iter().map(|s| s.to_string()).collect())
    }
    pub struct Checker {
        all: Retained<AnyObject>,
        code: Retained<NSString>,
    }
    impl Checker {
        pub fn open(code: &str) -> Option<Checker> {
            Some(Checker { all: shared()?, code: NSString::from_str(code) })
        }
        fn first(&self, text: &NSString) -> NSRange {
            // SAFETY: the types are those of NSSpellChecker.h, and nobody wants the number of words
            unsafe {
                msg_send![&self.all, checkSpellingOfString: text, startingAt: 0isize, language: &*self.code, wrap: false,
                    inSpellDocumentWithTag: 0isize, wordCount: std::ptr::null_mut::<isize>()]
            }
        }
        pub fn right(&self, word: &str) -> bool {
            self.first(&NSString::from_str(word)).length == 0
        }
        pub fn tips(&self, word: &str) -> Vec<String> {
            let text = NSString::from_str(word);
            let all = NSRange::new(0, word.encode_utf16().count());
            // SAFETY: the types are those of NSSpellChecker.h, the range is all of the text, and it can give nothing
            let tips: Option<Retained<NSArray<NSString>>> = unsafe {
                msg_send![&self.all, guessesForWordRange: all, inString: &*text, language: &*self.code, inSpellDocumentWithTag: 0isize]
            };
            tips.map_or(vec![], |a| a.iter().map(|s| s.to_string()).collect())
        }
    }
}

#[cfg_attr(feature = "testing", allow(dead_code))]
#[cfg(not(any(windows, target_os = "macos")))]
mod real {
    use libloading::{Library, Symbol};
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::path::PathBuf;
    use std::ptr::null_mut;
    use std::sync::OnceLock;

    type Handle = *mut c_void;
    type Create = unsafe extern "C" fn(*const c_char, *const c_char) -> Handle;
    type Destroy = unsafe extern "C" fn(Handle);
    type Letters = unsafe extern "C" fn(Handle) -> *const c_char;
    type Check = unsafe extern "C" fn(Handle, *const c_char) -> c_int;
    type Suggest = unsafe extern "C" fn(Handle, *mut *mut *mut c_char, *const c_char) -> c_int;
    type Free = unsafe extern "C" fn(Handle, *mut *mut *mut c_char, c_int);

    fn library() -> Option<&'static Library> {
        static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
        let open = || {
            let all = ["libhunspell-1.7.so.0", "libhunspell-1.7.so", "libhunspell-1.6.so.0", "libhunspell-1.6.so"];
            // SAFETY: hunspell does nothing when it is loaded
            all.iter().find_map(|name| unsafe { Library::new(name) }.ok())
        };
        LIBRARY.get_or_init(open).as_ref()
    }
    fn function<F>(name: &[u8]) -> Option<Symbol<'static, F>> {
        // SAFETY: the types above are those of hunspell.h, and every name is asked for with its own
        unsafe { library()?.get(name) }.ok()
    }

    /// the .dic files, by the language that is their name
    fn files() -> Vec<(String, PathBuf)> {
        let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
        let mut out: Vec<(String, PathBuf)> = vec![];
        for dir in dirs.split(':').flat_map(|d| ["hunspell", "myspell", "myspell/dicts"].map(|s| PathBuf::from(d).join(s))) {
            for f in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
                let code = f.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let is = f.extension().is_some_and(|e| e == "dic") && f.with_extension("aff").is_file();
                if is && !out.iter().any(|o| o.0 == code) {
                    out.push((code, f));
                }
            }
        }
        out.sort();
        out
    }
    pub fn there() -> Vec<String> {
        if library().is_some() { files().into_iter().map(|f| f.0).collect() } else { vec![] }
    }

    /// how the letters of a dictionary are written, older ones are not in UTF-8
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Table {
        Utf8,
        Latin,
        Koi8,
        Windows,
    }
    const KOI8: &str = "юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ";
    impl Table {
        fn new(name: &str) -> Option<Table> {
            Some(match name.to_uppercase().replace('_', "-").as_str() {
                "UTF-8" => Table::Utf8,
                "ISO8859-1" | "ISO-8859-1" | "ISO8859-15" | "ISO-8859-15" => Table::Latin,
                "KOI8-R" => Table::Koi8,
                "MICROSOFT-CP1251" | "CP1251" | "WINDOWS-1251" => Table::Windows,
                _ => return None,
            })
        }
        /// the letter of a byte above 127
        fn letter(self, b: u8) -> Option<char> {
            match self {
                Table::Utf8 => None,
                Table::Latin => Some(b as char),
                Table::Koi8 => match b {
                    0xa3 => Some('ё'),
                    0xb3 => Some('Ё'),
                    0xc0.. => KOI8.chars().nth(b as usize - 0xc0),
                    _ => None,
                },
                Table::Windows => match b {
                    0xb8 => Some('ё'),
                    0xa8 => Some('Ё'),
                    0xc0.. => char::from_u32('А' as u32 + b as u32 - 0xc0),
                    _ => None,
                },
            }
        }
        fn write(self, word: &str) -> Option<CString> {
            if self == Table::Utf8 {
                return CString::new(word).ok();
            }
            let byte = |c: char| if c.is_ascii() { Some(c as u8) } else { (128..=255).find(|b| self.letter(*b) == Some(c)) };
            CString::new(word.chars().map(byte).collect::<Option<Vec<u8>>>()?).ok()
        }
        fn read(self, word: &CStr) -> Option<String> {
            if self == Table::Utf8 {
                return word.to_str().ok().map(String::from);
            }
            word.to_bytes().iter().map(|b| if b.is_ascii() { Some(*b as char) } else { self.letter(*b) }).collect()
        }
    }

    pub struct Checker {
        handle: Handle,
        table: Table,
        check: Symbol<'static, Check>,
        suggest: Symbol<'static, Suggest>,
        free: Symbol<'static, Free>,
        destroy: Symbol<'static, Destroy>,
    }
    impl Checker {
        pub fn open(code: &str) -> Option<Checker> {
            let dic = files().into_iter().find(|f| f.0 == code)?.1;
            let path = |p: PathBuf| CString::new(p.into_os_string().into_encoded_bytes()).ok();
            let (aff, dic) = (path(dic.with_extension("aff"))?, path(dic)?);
            let create = function::<Create>(b"Hunspell_create\0")?;
            let letters = function::<Letters>(b"Hunspell_get_dic_encoding\0")?;
            let (check, suggest) = (function(b"Hunspell_spell\0")?, function(b"Hunspell_suggest\0")?);
            let (free, destroy) = (function(b"Hunspell_free_list\0")?, function(b"Hunspell_destroy\0")?);
            // SAFETY: both paths end with a 0 and outlive the call
            let handle = unsafe { create(aff.as_ptr(), dic.as_ptr()) };
            if handle.is_null() {
                return None;
            }
            let mut c = Checker { handle, table: Table::Utf8, check, suggest, free, destroy };
            // SAFETY: the text belongs to the handle, which is alive, and is copied before anything else happens
            let name = unsafe { letters(handle).as_ref().map(|t| CStr::from_ptr(t).to_string_lossy().into_owned()) };
            c.table = Table::new(&name?)?;
            Some(c)
        }
        pub fn right(&self, word: &str) -> bool {
            // SAFETY: the handle is alive and only used by this thread, the word ends with a 0
            self.table.write(word).is_some_and(|w| unsafe { (self.check)(self.handle, w.as_ptr()) != 0 })
        }
        pub fn tips(&self, word: &str) -> Vec<String> {
            let Some(word) = self.table.write(word) else { return vec![] };
            let mut list = null_mut();
            // SAFETY: as in `right`. It makes a list of `n` texts, which is given back once and after the copy
            unsafe {
                let n = (self.suggest)(self.handle, &mut list, word.as_ptr());
                if n <= 0 || list.is_null() {
                    return vec![];
                }
                let all = std::slice::from_raw_parts(list, n as usize);
                let out = all.iter().filter(|t| !t.is_null()).filter_map(|t| self.table.read(CStr::from_ptr(*t))).collect();
                (self.free)(self.handle, &mut list, n);
                out
            }
        }
    }
    impl Drop for Checker {
        fn drop(&mut self) {
            // SAFETY: `open` has made it, and this happens once
            unsafe { (self.destroy)(self.handle) }
        }
    }

    #[test]
    fn letters_of_older_dictionaries() {
        for name in ["KOI8-R", "microsoft-cp1251", "UTF-8"] {
            let t = Table::new(name).unwrap();
            assert_eq!(t.read(&t.write("Объём-ящик'я").unwrap()).unwrap(), "Объём-ящик'я", "{name}");
        }
        assert_eq!(Table::Koi8.write("Аю").unwrap().as_bytes(), [0xe1, 0xc0]);
        assert_eq!(Table::Windows.write("Ая").unwrap().as_bytes(), [0xc0, 0xff]);
        assert_eq!(Table::new("ISO8859-1").unwrap().write("né").unwrap().as_bytes(), [b'n', 0xe9]);
        assert_eq!((Table::Latin.write("я"), Table::new("ISCII-DEVANAGARI")), (None, None));
    }

    /// With hunspell and two dictionaries: XDG_DATA_DIRS=.. LD_LIBRARY_PATH=.. cargo test hunspell_knows -- --ignored
    #[test]
    #[ignore]
    fn hunspell_knows_words() {
        println!("{:?}", there());
        for (code, right, wrong) in [("en_US", "twentieth-century", "captoin"), ("ru_RU", "субтитрами", "субтетры")] {
            let c = Checker::open(code).unwrap();
            assert!(c.right(right) && !c.right(wrong), "{code}");
            println!("{wrong}: {:?}", c.tips(wrong));
        }
        assert!(Checker::open("ru_RU").unwrap().tips("субтетры").contains(&"субтитры".into()));
        assert!(Checker::open("xx").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spell() -> Spell {
        let mut s = Spell::default();
        assert!(s.languages(&Context::default(), Vec::new).unwrap().len() == 3, "all that are installed");
        s
    }

    #[test]
    fn only_words_are_looked_up() {
        let found = |t: &'static str| words(t).into_iter().map(|r| &t[r]).collect::<Vec<_>>();
        assert_eq!(found("«Привет», — it's a twentieth-century 'thing'..."), ["Привет", "it's", "twentieth-century", "thing"]);
        assert_eq!(found("an iPhone, 5km at me@home.org or rustcut.org/new #tag C3PO"), ["an", "at", "or"]);
        assert_eq!(found("USB. End.Next кто-то\nIMPORTANT"), ["USB", "кто-то", "IMPORTANT"]);
        assert_eq!((found(""), found("- ' ’ …")), (vec![], vec![]));
    }

    #[test]
    fn dictionaries_of_those_who_write() {
        let all = ["de_DE", "en_AU", "en_CA", "en_GB", "en_US", "fr_FR", "ja_JP", "ru_RU"].map(String::from);
        let chosen = |wants: &[&str]| choose(&all, &wants.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        assert_eq!(chosen(&["ru_RU.UTF-8", "ru", "en"]), ["ru_RU", "en_GB", "en_US"]);
        assert_eq!(chosen(&["en-AU", "en"]), ["en_AU", "en_GB"]);
        assert_eq!(chosen(&["ja", "sw", "auto", ""]), Vec::<String>::new());
    }

    #[test]
    fn wrong_words_in_several_languages() {
        let mut s = spell();
        let mut wrong = |t: &'static str, mine: &str| s.wrong(t, mine).into_iter().map(|r| &t[r]).collect::<Vec<_>>();
        assert_eq!(wrong("one twzzo three, раз двъъа три", ""), ["twzzo", "двъъа"]);
        assert_eq!(wrong("one Twzzo's three двъъа раз", "twzzo\nx = двъъа"), Vec::<&str>::new(), "those of the list are right");
        assert_eq!(wrong("azz bzz czz yes", ""), Vec::<&str>::new(), "a language that nobody knows");
        assert_eq!(wrong("azz", ""), ["azz"]);
        assert_eq!(wrong("日本語 שלום", ""), Vec::<&str>::new());
        assert_eq!(s.tips("bazzar").unwrap(), ["bazar", "baar"]);
    }
}
