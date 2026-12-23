//! Adds this program to the system's menu, and so to its search, and to the desktop.
use std::path::Path;

pub const LABEL: &str = match cfg!(windows) {
    true => "Add to Start menu and desktop",
    false => "Add to app menu and desktop",
};

#[cfg(windows)]
pub fn add() -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    // A thread of its own, since the window's thread has set up COM its own way.
    let made = std::thread::spawn(move || shell::add(&program)).join();
    made.map_err(|_| "Windows did not answer".to_string())?
        .map_err(|e| e.message())
}
#[cfg(windows)]
#[allow(unsafe_code)]
mod shell {
    use super::Path;
    use std::path::PathBuf;
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize, IPersistFile,
            },
            UI::Shell::{
                FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT,
                SHGetKnownFolderPath, ShellLink,
            },
        },
        core::{GUID, HSTRING, Interface, Result},
    };

    pub fn add(program: &Path) -> Result<()> {
        com(|| {
            for place in [&FOLDERID_Programs, &FOLDERID_Desktop] {
                link(program, &folder(place)?.join("Frith wallet.lnk"))?;
            }
            Ok(())
        })
    }
    pub fn com<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
        // SAFETY: COM is set up and closed on this same thread, around everything using it.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        let result = run();
        // SAFETY: as above; `run` has dropped its COM objects.
        unsafe { CoUninitialize() };
        result
    }
    fn folder(id: &GUID) -> Result<PathBuf> {
        // SAFETY: Windows returns a string that is copied, then freed once as it asks.
        unsafe {
            let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
            let text = path.to_string();
            CoTaskMemFree(Some(path.0 as *const _));
            Ok(PathBuf::from(text?))
        }
    }
    pub fn link(program: &Path, at: &Path) -> Result<()> {
        let target = HSTRING::from(program);
        let beside = HSTRING::from(program.parent().unwrap_or(program));
        // SAFETY: every string outlives the call it is passed to.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&target)?;
            link.SetWorkingDirectory(&beside)?;
            link.SetIconLocation(&target, 0)?;
            link.SetDescription(&HSTRING::from("Frith wallet"))?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
        }
    }
}

#[cfg(not(windows))]
const ICONS: [(&str, &[u8]); 8] = [
    ("16", include_bytes!("../icon/frith-16.png")),
    ("24", include_bytes!("../icon/frith-24.png")),
    ("32", include_bytes!("../icon/frith-32.png")),
    ("48", include_bytes!("../icon/frith-48.png")),
    ("64", include_bytes!("../icon/frith-64.png")),
    ("128", include_bytes!("../icon/frith-128.png")),
    ("256", include_bytes!("../icon/frith-256.png")),
    ("512", include_bytes!("../icon/frith-512.png")),
];
#[cfg(not(windows))]
pub fn add() -> Result<(), String> {
    use std::{path::PathBuf, process::Command};
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
    let data = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty());
    let data = data.map_or(home.join(".local/share"), PathBuf::from);
    let asked = Command::new("xdg-user-dir").arg("DESKTOP").output().ok();
    let desk = asked
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|d| PathBuf::from(d.trim()))
        .filter(|d| d.is_absolute())
        .unwrap_or(home.join("Desktop"));
    write(&program, &data, &desk).map_err(|e| e.to_string())?;
    // Desktops that keep a cache or ask for trust; the others have none of these programs.
    let entry = desk.join("frith-wallet.desktop");
    let trust = [
        "set".as_ref(),
        entry.as_os_str(),
        "metadata::trusted".as_ref(),
        "true".as_ref(),
    ];
    let _ = Command::new("gio").args(trust).output();
    let applications = data.join("applications");
    let _ = Command::new("update-desktop-database")
        .arg(applications)
        .output();
    let icons = data.join("icons/hicolor");
    let _ = Command::new("gtk-update-icon-cache")
        .arg("-q")
        .arg(icons)
        .output();
    Ok(())
}
#[cfg(not(windows))]
fn write(program: &Path, data: &Path, desk: &Path) -> std::io::Result<()> {
    for (side, png) in ICONS {
        let dir = data.join(format!("icons/hicolor/{side}x{side}/apps"));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("frith-wallet.png"), png)?;
    }
    let entry = entry(program);
    let applications = data.join("applications");
    std::fs::create_dir_all(&applications)?;
    std::fs::write(applications.join("frith-wallet.desktop"), &entry)?;
    if desk.is_dir() {
        let file = desk.join("frith-wallet.desktop");
        std::fs::write(&file, entry)?;
        let run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(file, run)?;
    }
    Ok(())
}
#[cfg(not(windows))]
fn entry(program: &Path) -> String {
    let beside = program.parent().unwrap_or(program).display();
    // The Exec line has its own quoting: a backslash before these, and "%" doubled.
    let mut exec = String::new();
    for c in program.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => exec.extend(['\\', '\\', c]),
            '\\' => exec.push_str("\\\\\\\\"),
            '%' => exec.push_str("%%"),
            c => exec.push(c),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=Frith wallet\nExec=\"{exec}\"\nPath={beside}\n\
         Icon=frith-wallet\nStartupWMClass=frith-wallet\nCategories=Office;Finance;\n\
         Terminal=false\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_shortcut_names_the_program() {
        let dir = std::env::temp_dir().join(format!("frith-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (program, at) = (std::env::current_exe().unwrap(), dir.join("x.lnk"));
        let to = at.clone();
        let made = std::thread::spawn(move || shell::com(|| shell::link(&program, &to)));
        made.join().unwrap().unwrap();
        let bytes = std::fs::read(&at).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        // Strings in a shortcut are two bytes a character.
        let name: Vec<u8> = "frith_wallet".bytes().flat_map(|b| [b, 0]).collect();
        assert!(
            bytes
                .windows(name.len())
                .any(|w| w.eq_ignore_ascii_case(&name))
        );
    }
    #[cfg(not(windows))]
    #[test]
    fn the_menu_entry_and_icons_are_written() {
        let dir = std::env::temp_dir().join(format!("frith-entry-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("desk")).unwrap();
        let program = Path::new("/opt/a b/100% $x/frith-wallet");
        write(program, &dir.join("data"), &dir.join("desk")).unwrap();
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
        let text = read("data/applications/frith-wallet.desktop");
        assert_eq!(text, read("desk/frith-wallet.desktop"));
        assert!(
            text.contains("\nExec=\"/opt/a b/100%% \\\\$x/frith-wallet\"\n"),
            "{text}"
        );
        assert!(text.contains("\nPath=/opt/a b/100% $x\n"));
        let icon = dir.join("data/icons/hicolor/512x512/apps/frith-wallet.png");
        assert!(icon.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
