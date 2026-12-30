//! Tells the system that rustcut opens .rustcut files, for this user only and without asking for rights. On a Mac the package says it.
use std::path::Path;

#[cfg(windows)]
pub fn with(exe: &Path) {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, a: usize, b: usize);
    }
    const ASSOCIATIONS: i32 = 0x0800_0000;
    let Some(exe) = exe.to_str() else { return };
    if keys(exe).iter().all(|(key, value)| write(&format!(r"Software\Classes\{key}"), value)) {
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

/// into the part of the registry that belongs to the user, keys that are missing are made
#[cfg(windows)]
fn write(key: &str, value: &str) -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegSetKeyValueW(root: isize, key: *const u16, name: *const u16, kind: u32, data: *const u16, bytes: u32) -> i32;
    }
    const USER: isize = 0x8000_0001_u32 as i32 as isize;
    const TEXT: u32 = 1;
    let [key, value] = [key, value].map(|s| s.encode_utf16().chain([0]).collect::<Vec<u16>>());
    // SAFETY: both texts end with a zero and outlive the call, the size is that of the value in bytes. No name is the unnamed value
    unsafe { RegSetKeyValueW(USER, key.as_ptr(), std::ptr::null(), TEXT, value.as_ptr(), value.len() as u32 * 2) == 0 }
}

#[cfg(target_os = "macos")]
pub fn with(_: &Path) {}

#[cfg(target_os = "linux")]
pub fn with(exe: &Path) {
    let home = || Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share"));
    // a package of the system brings its own
    if !exe.starts_with("/usr")
        && let Some(data) = std::env::var_os("XDG_DATA_HOME").map(Into::into).or_else(home)
        && write(&data, exe).is_ok()
    {
        let run = |c: &[&std::ffi::OsStr]| {
            let quiet = std::process::Stdio::null;
            let _ = std::process::Command::new(c[0]).args(&c[1..]).stdout(quiet()).stderr(quiet()).status();
        };
        run(&["update-mime-database".as_ref(), data.join("mime").as_ref()]);
        run(&["update-desktop-database".as_ref(), data.join("applications").as_ref()]);
        // GNOME finds nothing where the one before is not installed
        run(&["xdg-mime".as_ref(), "default".as_ref(), "rustcut.desktop".as_ref(), "application/x-rustcut".as_ref()]);
    }
}

#[cfg(target_os = "linux")]
fn write(data: &Path, exe: &Path) -> std::io::Result<()> {
    // these would need two kinds of escapes in there, and nobody has them in a path
    let Some(exe) = exe.to_str().filter(|e| !e.contains(['"', '`', '$', '\\', '%', '\n'])) else { return Ok(()) };
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=rustcut\nComment=Video editor\nComment[ru]=Видеоредактор\nExec=\"{exe}\" %f\nIcon=rustcut\n\
         Terminal=false\nCategories=AudioVideo;Video;AudioVideoEditing;\nMimeType=application/x-rustcut;\n"
    );
    let mime = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n  \
                <mime-type type=\"application/x-rustcut\">\n    <comment>rustcut project</comment>\n    <icon name=\"rustcut\"/>\n    \
                <glob pattern=\"*.rustcut\"/>\n  </mime-type>\n</mime-info>\n";
    let files: [(&str, &[u8]); 3] = [
        ("icons/hicolor/256x256/apps/rustcut.png", include_bytes!("../assets/icon/rustcut.png")),
        ("mime/packages/rustcut.xml", mime.as_bytes()),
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
}

#[cfg(windows)]
#[test]
fn windows_keeps_what_is_written() {
    let key = format!(r"Software\rustcut-test-{}", std::process::id());
    assert!(write(&format!(r"{key}\a\b"), "\"C:\\ä b\" \"%1\""));
    let reg = |a: &[&str]| std::process::Command::new("reg").args(a).output().unwrap();
    let said = reg(&["query", &format!(r"HKCU\{key}\a\b"), "/ve"]);
    reg(&["delete", &format!(r"HKCU\{key}"), "/f"]);
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(said.contains("REG_SZ") && said.contains("b\" \"%1\""), "{said}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_desktop_finds_the_program() {
    let d = crate::media::tests::dir("opens");
    write(&d, Path::new("/home/a b/rustcut")).unwrap();
    let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap();
    assert!(read("applications/rustcut.desktop").contains("\nExec=\"/home/a b/rustcut\" %f\n"));
    assert!(read("mime/packages/rustcut.xml").contains("*.rustcut") && d.join("icons/hicolor/256x256/apps/rustcut.png").exists());
    write(&d, Path::new("/home/$x/rustcut")).unwrap();
    assert!(!read("applications/rustcut.desktop").contains('$'));
    crate::media::tests::clear(&d);
}
