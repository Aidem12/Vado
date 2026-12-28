//! Puts Vado in the programs of the person who uses this Linux, and takes it out. No password: everything goes in their own folder.
//!
//! What was linked and the settings are in another folder (`Settings::folder`), and are never touched here.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const ICON: &[u8] = include_bytes!("../icons/icon.png");

pub struct Installer {
    folder: PathBuf,
    /// The place in the applications menu. It has the name of the program, so that a window finds its icon.
    entry: PathBuf,
    /// What opens it with the session, which Vado itself makes.
    autostart: PathBuf,
}

/// What a file is for the Vado already installed. `Changes`: the same version, but not the same file.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Offer { New, Update, Changes, Same, Older }

impl Offer {
    pub fn code(self) -> &'static str {
        match self { Offer::New => "new", Offer::Update => "update", Offer::Changes => "changes", Offer::Same => "same", Offer::Older => "older" }
    }
}

fn parts(version: &str) -> Vec<u32> {
    version.trim().split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// A path as `Exec` wants it: quoted, and its backslashes escaped once more, as in every text of these files.
fn quoted(path: &Path) -> String {
    let mut text = String::from("\"");
    for letter in path.to_string_lossy().chars() {
        match letter {
            '\\' => text.push_str(r"\\\\"),
            '"' | '`' | '$' => { text.push_str(r"\\"); text.push(letter) }
            '%' => text.push_str("%%"),
            _ => text.push(letter),
        }
    }
    text + "\""
}

/// The start of an AppImage says when it was made: there is no need to read it whole, which takes seconds on a memory card.
fn same(one: &Path, other: &Path) -> io::Result<bool> {
    let start = |path: &Path| -> io::Result<_> {
        let mut bytes = Vec::new();
        File::open(path)?.take(2 << 20).read_to_end(&mut bytes)?;
        Ok((fs::metadata(path)?.len(), bytes))
    };
    Ok(start(one)? == start(other)?)
}

fn gone(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

impl Installer {
    pub fn new(home: &Path, data: &Path, config: &Path) -> Installer {
        Installer { folder: home.join(".local/opt/vado"), entry: data.join("applications/vado-app.desktop"), autostart: config.join("autostart/Vado.desktop") }
    }

    pub fn app(&self) -> PathBuf {
        self.folder.join("Vado.AppImage")
    }

    /// The version that is installed.
    pub fn installed(&self) -> Option<String> {
        self.app().is_file().then(|| fs::read_to_string(self.folder.join("version")).unwrap_or_default().trim().to_string())
    }

    pub fn offer(&self, source: &Path, version: &str) -> Offer {
        let Some(there) = self.installed() else { return Offer::New };
        match parts(&there).cmp(&parts(version)) {
            std::cmp::Ordering::Less => Offer::Update,
            std::cmp::Ordering::Greater => Offer::Older,
            _ if same(source, &self.app()).unwrap_or(false) => Offer::Same,
            _ => Offer::Changes,
        }
    }

    /// The one there is only replaced when the new one is whole, and it can be open meanwhile. `done` goes from 0 to 1.
    pub fn install(&self, source: &Path, version: &str, done: impl Fn(f32)) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let fresh = self.folder.join("Vado.AppImage.new");
        let result = copy(source, &fresh, done).and_then(|_| fs::rename(&fresh, self.app()));
        if result.is_err() {
            let _ = fs::remove_file(&fresh);
        }
        result?;
        fs::write(self.folder.join("version"), format!("{version}\n"))?;
        fs::write(self.folder.join("vado.png"), ICON)?;
        fs::create_dir_all(self.entry.parent().unwrap())?;
        fs::write(&self.entry, self.menu())
    }

    fn menu(&self) -> String {
        let (app, icon) = (quoted(&self.app()), self.folder.join("vado.png").to_string_lossy().replace('\\', r"\\"));
        format!("[Desktop Entry]\nType=Application\nName=Vado\n\
            Comment=One mouse and keyboard for this computer and your PC\nComment[es]=Un solo ratón y teclado para este equipo y tu PC\n\
            Exec={app}\nIcon={icon}\nTerminal=false\nCategories=Utility;\nStartupWMClass=vado-app\nActions=uninstall;\n\n\
            [Desktop Action uninstall]\nName=Uninstall Vado\nName[es]=Desinstalar Vado\nExec={app} --uninstall\n")
    }

    /// Only what was put there by `install`, and the folder if nothing else is in it.
    pub fn uninstall(&self) -> io::Result<()> {
        if fs::read_to_string(&self.autostart).is_ok_and(|text| text.contains(&*self.app().to_string_lossy())) {
            gone(fs::remove_file(&self.autostart))?;
        }
        gone(fs::remove_file(&self.entry))?;
        for name in ["Vado.AppImage", "vado.png", "version"] {
            gone(fs::remove_file(self.folder.join(name)))?;
        }
        let _ = fs::remove_dir(&self.folder);
        Ok(())
    }
}

fn copy(source: &Path, target: &Path, done: impl Fn(f32)) -> io::Result<()> {
    let mut from = File::open(source)?;
    let whole = from.metadata()?.len().max(1);
    let mut to = File::create(target)?;
    let (mut part, mut size) = (vec![0; 1 << 20], 0);
    loop {
        let read = from.read(&mut part)?;
        if read == 0 {
            break;
        }
        to.write_all(&part[..read])?;
        size += read as u64;
        done(size as f32 / whole as f32);
    }
    to.set_permissions(fs::Permissions::from_mode(0o755))?;
    to.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> (PathBuf, Installer) {
        let home = std::env::temp_dir().join(format!("vado install {name} {}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("Downloads")).unwrap();
        let installer = Installer::new(&home, &home.join(".local/share"), &home.join(".config"));
        (home, installer)
    }

    #[test]
    fn installs_updates_and_leaves_nothing() {
        let (home, installer) = place("whole");
        let (one, two) = (home.join("Downloads/one"), home.join("Downloads/two"));
        fs::write(&one, vec![1; 3_000_000]).unwrap();
        fs::write(&two, vec![2; 3_000_000]).unwrap();
        assert_eq!(installer.offer(&one, "0.3.0"), Offer::New);
        let last = std::cell::Cell::new(0.0);
        installer.install(&one, "0.3.0", |done| last.set(done)).unwrap();
        assert_eq!((last.get(), installer.installed().as_deref()), (1.0, Some("0.3.0")));
        assert_eq!(fs::metadata(installer.app()).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!([installer.offer(&one, "0.3.0"), installer.offer(&two, "0.3.0"), installer.offer(&two, "0.10.0"), installer.offer(&two, "0.2.9")], [Offer::Same, Offer::Changes, Offer::Update, Offer::Older]);

        // The one that is open goes on with its own file.
        let mut open = File::open(installer.app()).unwrap();
        installer.install(&two, "0.10.0", |_| ()).unwrap();
        let mut byte = [0];
        open.read_exact(&mut byte).unwrap();
        assert_eq!((byte, fs::read(installer.app()).unwrap()[0], installer.installed().as_deref()), ([1], 2, Some("0.10.0")));

        fs::create_dir_all(home.join(".config/autostart")).unwrap();
        fs::write(&installer.autostart, format!("Exec=\"{}\" --hidden", installer.app().display())).unwrap();
        installer.uninstall().unwrap();
        assert!(!installer.folder.exists() && !installer.entry.exists() && !installer.autostart.exists() && one.exists());
        installer.uninstall().unwrap();
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn what_is_not_its_own_stays() {
        let (home, installer) = place("others");
        let source = home.join("Downloads/one");
        fs::write(&source, "one").unwrap();
        installer.install(&source, "0.3.0", |_| ()).unwrap();
        fs::write(installer.folder.join("mine.txt"), "mine").unwrap();
        fs::create_dir_all(home.join(".config/autostart")).unwrap();
        fs::write(&installer.autostart, "Exec=/home/other/Downloads/Vado.AppImage --hidden").unwrap();
        installer.uninstall().unwrap();
        assert!(installer.folder.join("mine.txt").exists() && installer.autostart.exists() && installer.installed().is_none());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_copy_that_fails_leaves_the_one_there() {
        let (home, installer) = place("fails");
        let source = home.join("Downloads/one");
        fs::write(&source, "one").unwrap();
        installer.install(&source, "0.3.0", |_| ()).unwrap();
        assert!(installer.install(&home.join("Downloads"), "0.4.0", |_| ()).is_err());
        assert_eq!((fs::read_to_string(installer.app()).unwrap().as_str(), installer.installed().as_deref()), ("one", Some("0.3.0")));
        assert!(!installer.folder.join("Vado.AppImage.new").exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn paths_with_odd_letters() {
        assert_eq!(quoted(Path::new("/home/a b/100%/$x")), r#""/home/a b/100%%/\\$x""#);
    }
}
