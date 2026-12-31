//! The settings kept between sessions: the theme, the language, the output
//! format and the JPG quality. They live in `tbcombine-settings.ini` in the
//! user's settings folder or, in portable mode, next to the program, which
//! wins when it is there. Same places and behaviour as LoFloccus.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// The settings file, in the user's folder and next to the program alike.
/// Not plain `settings.ini`: the program may sit in a folder other programs
/// use too, such as Downloads.
pub const FILE_NAME: &str = "tbcombine-settings.ini";

/// `system`, `light` or `dark`.
pub const THEME: &str = "theme";
/// `system`, or a code from `language::LANGUAGES`.
pub const LANGUAGE: &str = "language";
/// `automatic`, or a format by its extension in `io::FORMATS` (`jpg`, `png`,
/// `gif`, `bmp`, `tiff`, `webp`).
pub const OUTPUT_FORMAT: &str = "outputformat";
/// 1 to 100.
pub const JPG_QUALITY: &str = "jpgquality";
/// Says where the file is, for whoever opens it: `true` next to the program.
pub const PORTABLE_MODE: &str = "portablemode";

const GENERAL: &str = "General";

/// An INI file. Sections and keys this version does not know are written
/// back as they were read; comments are not.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Ini {
    sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl Ini {
    pub fn parse(bytes: &[u8]) -> Self {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let text = String::from_utf8_lossy(bytes);
        let mut ini = Self::default();
        let mut section = GENERAL.to_owned();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            if let Some(name) = line.strip_prefix('[') {
                section = name.strip_suffix(']').unwrap_or(name).trim().to_owned();
            } else if let Some((key, value)) = line.split_once('=') {
                ini.sections.entry(section.clone()).or_default().insert(key.trim().to_owned(), value.trim().to_owned());
            }
        }
        ini
    }

    pub fn serialize(&self) -> String {
        let newline = if cfg!(windows) { "\r\n" } else { "\n" };
        let general = self.sections.get_key_value(GENERAL);
        let others = self.sections.iter().filter(|(name, _)| *name != GENERAL);
        let mut out = String::new();
        for (name, entries) in general.into_iter().chain(others) {
            if !out.is_empty() {
                out.push_str(newline);
            }
            out.push_str(&format!("[{name}]{newline}"));
            for (key, value) in entries {
                out.push_str(&format!("{key}={value}{newline}"));
            }
        }
        out
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.sections.get(GENERAL)?.get(key).map(String::as_str)
    }

    pub fn set(&mut self, key: &str, value: &str) {
        self.sections.entry(GENERAL.to_owned()).or_default().insert(key.to_owned(), value.to_owned());
    }
}

/// Where the settings file can be.
#[derive(Debug, Clone, PartialEq)]
pub struct Locations {
    /// In the user's settings folder.
    pub local: PathBuf,
    /// Next to the program; `None` where portable mode is not offered.
    pub portable: Option<PathBuf>,
}

impl Locations {
    /// For the program at `exe`, when it is known. `None` without a home
    /// folder to keep settings in.
    pub fn of_program(exe: Option<&Path>) -> Option<Self> {
        let home = dirs::home_dir();
        let portable = exe.and_then(|exe| portable_dir(exe, home.as_deref(), cfg!(target_os = "macos")));
        Some(Self { local: local_file()?, portable: portable.map(|folder| folder.join(FILE_NAME)) })
    }
}

/// `tbcombine-settings.ini` in `%LOCALAPPDATA%\TBCombine` on Windows,
/// `~/Library/Preferences/TBCombine` on macOS, and `~/.config/TBCombine`
/// elsewhere (`$XDG_CONFIG_HOME` if set).
pub fn local_file() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        dirs::data_local_dir()
    } else if cfg!(target_os = "macos") {
        dirs::home_dir().map(|home| home.join("Library").join("Preferences"))
    } else {
        dirs::config_dir()
    };
    Some(base?.join("TBCombine").join(FILE_NAME))
}

/// The folder a portable settings file belongs in, or `None` where portable
/// mode is not offered: a macOS app installed under Applications. Found from
/// the program, never the working directory.
pub fn portable_dir(exe: &Path, home: Option<&Path>, macos: bool) -> Option<PathBuf> {
    if macos && let Some(bundle) = app_bundle(exe) {
        let installed = bundle.starts_with("/Applications") || home.is_some_and(|home| bundle.starts_with(home.join("Applications")));
        if installed {
            return None;
        }
        // Next to the bundle: anything inside is lost when it is updated.
        return bundle.parent().map(Path::to_path_buf);
    }
    exe.parent().map(Path::to_path_buf)
}

/// The `.app` folder of a program at `Name.app/Contents/MacOS/name`.
fn app_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.ends_with("MacOS") && contents.ends_with("Contents") && bundle.extension().is_some_and(|e| e == "app");
    is_bundle.then_some(bundle)
}

/// The settings file in use, and what it holds.
#[derive(Debug)]
pub struct Store {
    locations: Locations,
    active: PathBuf,
    ini: Ini,
}

impl Store {
    /// Reads the file next to the program if there is one, otherwise the
    /// user's. Neither has to exist: nothing is written until a setting
    /// changes. A file that exists but cannot be read is an error, so that
    /// it is not replaced by new settings.
    pub fn open(locations: Locations) -> io::Result<Self> {
        let active = match &locations.portable {
            Some(portable) if portable.is_file() => portable.clone(),
            _ => locations.local.clone(),
        };
        let ini = match fs::read(&active) {
            Ok(bytes) => Ini::parse(&bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ini::default(),
            Err(error) => return Err(with_path(&active, error)),
        };
        Ok(Self { locations, active, ini })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.ini.get(key)
    }

    /// Changes a setting and saves the file.
    pub fn set(&mut self, key: &str, value: &str) -> io::Result<()> {
        self.ini.set(key, value);
        self.ini.set(PORTABLE_MODE, if self.is_portable() { "true" } else { "false" });
        write_atomic(&self.active, &self.ini.serialize())
    }

    /// The file in use, which may not exist yet.
    pub fn path(&self) -> &Path {
        &self.active
    }

    pub fn is_portable(&self) -> bool {
        self.locations.portable.as_ref() == Some(&self.active)
    }

    pub fn portable_available(&self) -> bool {
        self.locations.portable.is_some()
    }

    /// Moves the settings next to the program, or back to the user's folder.
    /// Nothing changes if this fails.
    pub fn set_portable(&mut self, portable: bool) -> io::Result<()> {
        if portable == self.is_portable() {
            return Ok(());
        }
        let target = if portable {
            let unavailable = || io::Error::new(io::ErrorKind::Unsupported, "portable mode is not available here");
            self.locations.portable.clone().ok_or_else(unavailable)?
        } else {
            self.locations.local.clone()
        };
        let mut ini = self.ini.clone();
        ini.set(PORTABLE_MODE, if portable { "true" } else { "false" });
        write_atomic(&target, &ini.serialize())?;

        match fs::remove_file(&self.active) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            // A portable file left behind would win at the next start.
            Err(error) if !portable => return Err(with_path(&self.active, error)),
            Err(error) => eprintln!("Could not remove {}: {error}", self.active.display()),
        }
        self.active = target;
        self.ini = ini;
        Ok(())
    }
}

/// Replaces `path` in one step, so a crash cannot leave half a file.
fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let folder = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(folder).map_err(|error| with_path(folder, error))?;
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".tmp");
    let temporary = folder.join(name);
    let written = fs::File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(contents.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written.map_err(|error| with_path(path, error))
}

/// Says which file an error is about.
fn with_path(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locations(root: &Path) -> Locations {
        Locations { local: root.join("config").join(FILE_NAME), portable: Some(root.join("app").join(FILE_NAME)) }
    }

    #[test]
    fn keeps_what_it_does_not_understand() {
        let text = "[General]\nfuture=1\n\n[window]\nsize=2 3\n";
        let mut ini = Ini::parse(text.as_bytes());
        ini.set(THEME, "dark");
        let written = ini.serialize();
        for kept in ["future=1", "[window]", "size=2 3", "theme=dark"] {
            assert!(written.contains(kept), "{written}");
        }
        assert_eq!(Ini::parse(written.as_bytes()), ini);
    }

    #[test]
    fn reads_files_written_by_hand() {
        let ini = Ini::parse("\u{feff}; comment\r\n  theme = light \r\nlanguage=pt-PT\r\n".as_bytes());
        assert_eq!(ini.get(THEME), Some("light"));
        assert_eq!(ini.get(LANGUAGE), Some("pt-PT"));
    }

    #[test]
    fn nothing_is_written_until_a_setting_changes() {
        let root = tempfile::tempdir().unwrap();
        let locations = locations(root.path());
        let mut store = Store::open(locations.clone()).unwrap();
        assert_eq!(store.path(), locations.local);
        assert_eq!(store.get(THEME), None);
        assert!(!locations.local.exists());

        store.set(THEME, "light").unwrap();
        let again = Store::open(locations.clone()).unwrap();
        assert_eq!(again.get(THEME), Some("light"));
        assert_eq!(again.get(PORTABLE_MODE), Some("false"));
        assert!(!locations.portable.unwrap().exists());
    }

    #[test]
    fn a_portable_file_wins() {
        let root = tempfile::tempdir().unwrap();
        let locations = locations(root.path());
        let portable = locations.portable.clone().unwrap();
        fs::create_dir_all(portable.parent().unwrap()).unwrap();
        fs::write(&portable, "[General]\ntheme=dark\n").unwrap();
        fs::create_dir_all(locations.local.parent().unwrap()).unwrap();
        fs::write(&locations.local, "[General]\ntheme=light\n").unwrap();

        let store = Store::open(locations).unwrap();
        assert!(store.is_portable());
        assert_eq!(store.path(), portable);
        assert_eq!(store.get(THEME), Some("dark"));
    }

    #[test]
    fn portable_mode_moves_the_file_both_ways() {
        let root = tempfile::tempdir().unwrap();
        let locations = locations(root.path());
        let portable = locations.portable.clone().unwrap();
        let mut store = Store::open(locations.clone()).unwrap();
        store.set(LANGUAGE, "de").unwrap();

        store.set_portable(true).unwrap();
        assert!(portable.is_file() && !locations.local.exists());
        let moved = Store::open(locations.clone()).unwrap();
        assert_eq!(moved.get(LANGUAGE), Some("de"));
        assert_eq!(moved.get(PORTABLE_MODE), Some("true"));

        store.set_portable(false).unwrap();
        assert!(!portable.exists() && locations.local.is_file());
        let back = Store::open(locations).unwrap();
        assert_eq!(back.get(LANGUAGE), Some("de"));
        assert_eq!(back.get(PORTABLE_MODE), Some("false"));
    }

    #[test]
    fn portable_mode_works_before_anything_was_saved() {
        let root = tempfile::tempdir().unwrap();
        let locations = locations(root.path());
        let mut store = Store::open(locations.clone()).unwrap();
        store.set_portable(true).unwrap();
        assert!(locations.portable.unwrap().is_file());
        assert!(!locations.local.exists());
    }

    #[test]
    fn a_failed_move_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let mut locations = locations(root.path());
        // A file where a folder is needed, so writing there fails.
        fs::write(root.path().join("blocked"), "").unwrap();
        locations.portable = Some(root.path().join("blocked").join(FILE_NAME));

        let mut store = Store::open(locations.clone()).unwrap();
        store.set(THEME, "dark").unwrap();
        assert!(store.set_portable(true).is_err());
        assert!(!store.is_portable());
        assert_eq!(store.path(), locations.local);
        assert_eq!(Store::open(locations).unwrap().get(PORTABLE_MODE), Some("false"));
    }

    #[test]
    fn portable_mode_can_be_unavailable() {
        let root = tempfile::tempdir().unwrap();
        let mut locations = locations(root.path());
        locations.portable = None;
        let mut store = Store::open(locations).unwrap();
        assert!(!store.portable_available());
        assert!(store.set_portable(true).is_err());
    }

    #[test]
    fn an_unreadable_file_is_not_replaced() {
        let root = tempfile::tempdir().unwrap();
        let locations = locations(root.path());
        // Reading a folder as a file fails with something other than NotFound.
        fs::create_dir_all(&locations.local).unwrap();
        let error = Store::open(locations.clone()).unwrap_err();
        assert!(error.to_string().contains(FILE_NAME), "{error}");
        assert!(locations.local.is_dir());
    }

    #[test]
    fn the_user_file_is_in_the_system_settings_folder() {
        let file = local_file().unwrap();
        assert!(file.ends_with(Path::new("TBCombine").join(FILE_NAME)), "{}", file.display());
        if cfg!(target_os = "macos") {
            assert!(file.parent().unwrap().ends_with("Library/Preferences/TBCombine"), "{}", file.display());
        }
    }

    fn mac_portable(exe: &str) -> Option<PathBuf> {
        portable_dir(Path::new(exe), Some(Path::new("/Users/me")), true)
    }

    #[test]
    fn no_portable_mode_for_mac_apps_installed_in_applications() {
        for exe in [
            "/Applications/TBCombine.app/Contents/MacOS/TBCombine",
            "/Applications/Utilities/TBCombine.app/Contents/MacOS/TBCombine",
            "/Users/me/Applications/TBCombine.app/Contents/MacOS/TBCombine",
            "/Users/me/Applications/Tools/TBCombine.app/Contents/MacOS/TBCombine",
        ] {
            assert_eq!(mac_portable(exe), None, "{exe}");
        }
    }

    #[test]
    fn elsewhere_the_file_goes_next_to_the_mac_app() {
        for (exe, folder) in [
            ("/Volumes/USB/TBCombine.app/Contents/MacOS/TBCombine", "/Volumes/USB"),
            ("/ApplicationsOld/TBCombine.app/Contents/MacOS/TBCombine", "/ApplicationsOld"),
            ("/Users/other/Applications/TBCombine.app/Contents/MacOS/TBCombine", "/Users/other/Applications"),
            // Not a bundle, as in a development build.
            ("/Applications/bin/TBCombine", "/Applications/bin"),
        ] {
            assert_eq!(mac_portable(exe), Some(PathBuf::from(folder)), "{exe}");
        }
    }

    #[test]
    fn on_other_systems_it_goes_next_to_the_program() {
        let exe = Path::new("/opt/tbcombine/TBCombine");
        assert_eq!(portable_dir(exe, None, false), Some(PathBuf::from("/opt/tbcombine")));
    }
}
