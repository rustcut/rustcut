//! Tells the system that rustcut opens .rustcut files and is one of the programs for videos, for this user only and without asking for
//! rights. On a Mac the package says it.
use std::path::Path;

/// what "Open with" offers rustcut for. No .ts, most of those are programs
#[cfg(any(windows, test))]
const VIDEOS: [&str; 12] = [".mp4", ".m4v", ".mov", ".mkv", ".webm", ".avi", ".wmv", ".mts", ".m2ts", ".mpg", ".mpeg", ".flv"];

/// `projects`: .rustcut files are given to it too. Once for each place of the program, somebody may have chosen another one since.
#[cfg(windows)]
pub fn with(exe: &Path, projects: bool) {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, a: usize, b: usize);
    }
    const ASSOCIATIONS: i32 = 0x0800_0000;
    let Some(exe) = exe.to_str() else { return };
    let all = videos(exe).into_iter().chain(keys(exe).into_iter().filter(|_| projects).map(|(key, value)| (key, "", value)));
    if all.map(|(key, name, value)| write(&format!(r"Software\Classes\{key}"), name, &value)).fold(true, |a, b| a && b) {
        // SAFETY: this event takes nothing else
        unsafe { SHChangeNotify(ASSOCIATIONS, 0, 0, 0) };
    }
}

/// below Software\Classes, each with its unnamed value
#[cfg(any(windows, test))]
fn keys(exe: &str) -> [(&'static str, String); 4] {
    [
        ("rustcut.project", "rustcut project".into()),
        (r"rustcut.project\DefaultIcon", format!("\"{exe}\",0")),
        (r"rustcut.project\shell\open\command", format!("\"{exe}\" \"%1\"")),
        (".rustcut", "rustcut.project".into()),
    ]
}

/// below Software\Classes: the key, the name of the value and the value. This only adds to "Open with", the player stays what it is.
// stays English
#[cfg(any(windows, test))]
fn videos(exe: &str) -> Vec<(&'static str, &'static str, String)> {
    let types = VIDEOS.map(|v| (r"Applications\rustcut.exe\SupportedTypes", v, String::new()));
    [
        (r"Applications\rustcut.exe", "FriendlyAppName", "rustcut".into()),
        (r"Applications\rustcut.exe\DefaultIcon", "", format!("\"{exe}\",0")),
        (r"Applications\rustcut.exe\shell\open\command", "", format!("\"{exe}\" \"%1\"")),
    ]
    .into_iter()
    .chain(types)
    .collect()
}

/// into the part of the registry that belongs to the user, keys that are missing are made
#[cfg(windows)]
fn write(key: &str, name: &str, value: &str) -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegSetKeyValueW(root: isize, key: *const u16, name: *const u16, kind: u32, data: *const u16, bytes: u32) -> i32;
    }
    const USER: isize = 0x8000_0001_u32 as i32 as isize;
    const TEXT: u32 = 1;
    let [key, name, value] = [key, name, value].map(|s| s.encode_utf16().chain([0]).collect::<Vec<u16>>());
    // SAFETY: the texts end with a zero and outlive the call, the size is that of the value in bytes. An empty name is the unnamed value
    unsafe { RegSetKeyValueW(USER, key.as_ptr(), name.as_ptr(), TEXT, value.as_ptr(), value.len() as u32 * 2) == 0 }
}

/// What the list of programs in the settings of Windows says, when the installer has put rustcut on it. An update changes the version.
#[cfg(windows)]
pub fn version(dir: &Path, version: &str) {
    if dir.join("uninstall.exe").exists() {
        write(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\rustcut", "DisplayVersion", version);
    }
}

#[cfg(target_os = "macos")]
pub fn with(_: &Path, _: bool) {}

/// with EXE for the place of the program. The package for Ubuntu takes the same files, tools/deb.sh
#[cfg(target_os = "linux")]
const DESKTOP: &str = include_str!("../assets/linux/rustcut.desktop");
#[cfg(target_os = "linux")]
const MIME: &str = include_str!("../assets/linux/rustcut.xml");

/// the kinds of videos in there
#[cfg(target_os = "linux")]
fn kinds() -> Vec<&'static str> {
    DESKTOP.split(['=', ';', '\n']).filter(|k| k.starts_with("video/")).collect()
}

/// `projects`: .rustcut files are given to it too. Once for each place of the program, somebody may have chosen another one since.
#[cfg(target_os = "linux")]
pub fn with(exe: &Path, projects: bool) {
    use std::process::{Command, Stdio};
    let home = || Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share"));
    // a package of the system brings its own
    if exe.starts_with("/usr") {
        return;
    }
    let Some(data) = std::env::var_os("XDG_DATA_HOME").map(Into::into).or_else(home) else { return };
    let run = |c: &[&std::ffi::OsStr]| {
        let _ = Command::new(c[0]).args(&c[1..]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    };
    let player = |kind: &str| {
        let out = Command::new("xdg-mime").args(["query", "default", kind]).stderr(Stdio::null()).output();
        out.map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let before: Vec<_> = kinds().into_iter().map(player).collect();
    if write(&data, exe).is_err() {
        return;
    }
    run(&["update-mime-database".as_ref(), data.join("mime").as_ref()]);
    run(&["update-desktop-database".as_ref(), data.join("applications").as_ref()]);
    if projects {
        // GNOME finds nothing where the one before is not installed
        run(&["xdg-mime".as_ref(), "default".as_ref(), "rustcut.desktop".as_ref(), "application/x-rustcut".as_ref()]);
    }
    // where nobody has chosen a player, the system takes the first that it finds, and that would be rustcut now
    for (kind, old) in kinds().into_iter().zip(before) {
        if !old.is_empty() && old != player(kind) {
            run(&["xdg-mime".as_ref(), "default".as_ref(), old.as_ref(), kind.as_ref()]);
        }
    }
}

#[cfg(target_os = "linux")]
fn write(data: &Path, exe: &Path) -> std::io::Result<()> {
    // these would need two kinds of escapes in there, and nobody has them in a path
    let Some(exe) = exe.to_str().filter(|e| !e.contains(['"', '`', '$', '\\', '%', '\n'])) else { return Ok(()) };
    let desktop = DESKTOP.replace("EXE", &format!("\"{exe}\""));
    let files: [(&str, &[u8]); 3] = [
        ("icons/hicolor/256x256/apps/rustcut.png", include_bytes!("../assets/icon/rustcut.png")),
        ("mime/packages/rustcut.xml", MIME.as_bytes()),
        ("applications/rustcut.desktop", desktop.as_bytes()),
    ];
    for (name, text) in files {
        let file = data.join(name);
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(file, text)?;
    }
    Ok(())
}

#[test]
fn paths_with_spaces_stay_whole() {
    let all = keys(r"C:\my programs\rustcut.exe");
    assert_eq!(all[2].1, r#""C:\my programs\rustcut.exe" "%1""#);
    assert_eq!(all[3], (".rustcut", "rustcut.project".into()));
    let all = videos(r"C:\my programs\rustcut.exe");
    assert_eq!(all[2].2, r#""C:\my programs\rustcut.exe" "%1""#);
    assert!(all.iter().all(|v| v.0.starts_with(r"Applications\rustcut.exe")), "the player of somebody stays");
}

#[cfg(windows)]
#[test]
fn windows_keeps_what_is_written() {
    let key = format!(r"Software\rustcut-test-{}", std::process::id());
    assert!(write(&format!(r"{key}\a\b"), "", "\"C:\\ä b\" \"%1\"") && write(&format!(r"{key}\a\b"), ".mp4", ""));
    let reg = |a: &[&str]| std::process::Command::new("reg").args(a).output().unwrap();
    let said = reg(&["query", &format!(r"HKCU\{key}\a\b"), "/ve"]);
    let named = reg(&["query", &format!(r"HKCU\{key}\a\b"), "/v", ".mp4"]);
    reg(&["delete", &format!(r"HKCU\{key}"), "/f"]);
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(said.contains("REG_SZ") && said.contains("b\" \"%1\""), "{said}");
    assert!(named.status.success(), "a value with a name");
}

#[cfg(target_os = "linux")]
#[test]
fn a_desktop_finds_the_program() {
    let d = crate::media::tests::dir("opens");
    write(&d, Path::new("/home/a b/rustcut")).unwrap();
    let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap();
    assert!(read("applications/rustcut.desktop").contains("\nExec=\"/home/a b/rustcut\" %f\n"));
    assert!(read("applications/rustcut.desktop").contains("application/x-rustcut;video/mp4;"));
    assert!(read("mime/packages/rustcut.xml").contains("*.rustcut") && d.join("icons/hicolor/256x256/apps/rustcut.png").exists());
    write(&d, Path::new("/home/$x/rustcut")).unwrap();
    assert!(!read("applications/rustcut.desktop").contains('$'));
    crate::media::tests::clear(&d);
}
