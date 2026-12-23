//! The settings file, and the last settings that were valid.
use eyeprotect_core::settings::{apply_change, Change, Settings, SettingsError, DEFAULT_FILE};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub struct SettingsStore {
    path: PathBuf,
    settings: Settings,
    error: Option<String>,
}

impl SettingsStore {
    /// Reads the file, creating it with defaults if it does not exist.
    pub fn open(path: PathBuf) -> SettingsStore {
        let mut store = SettingsStore { path, settings: Settings::default(), error: None };
        if store.path.exists() {
            store.reload();
        } else if let Err(e) = store.save(DEFAULT_FILE) {
            store.error = Some(e.0);
        }
        store
    }

    /// Reads the file again. A bad file keeps the last good settings and sets `error`.
    pub fn reload(&mut self) -> &Settings {
        match self.read().and_then(|text| Settings::parse(&text)) {
            Ok(settings) => (self.settings, self.error) = (settings, None),
            Err(e) => self.error = Some(e.0),
        }
        &self.settings
    }

    /// Changes one value in the file, or leaves a broken file untouched.
    pub fn change(&mut self, c: &Change) -> Result<&Settings, SettingsError> {
        let changed = self.read().and_then(|text| {
            let text = apply_change(&text, c)?;
            let settings = Settings::parse(&text)?;
            self.save(&text)?;
            Ok(settings)
        });
        match changed {
            Ok(settings) => {
                (self.settings, self.error) = (settings, None);
                Ok(&self.settings)
            }
            Err(e) => {
                self.error = Some(e.0.clone());
                Err(e)
            }
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read(&self) -> Result<String, SettingsError> {
        match fs::read_to_string(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(DEFAULT_FILE.into()),
            result => result.map_err(|e| SettingsError(format!("could not read the file: {e}"))),
        }
    }

    /// Writes a neighbouring file first, so a crash cannot leave half a settings file.
    fn save(&self, text: &str) -> Result<(), SettingsError> {
        let new = self.path.with_extension("toml.new");
        let folder = self.path.parent().map_or(Ok(()), fs::create_dir_all);
        folder
            .and_then(|()| fs::write(&new, text))
            .and_then(|()| fs::rename(&new, &self.path))
            .map_err(|e| SettingsError(format!("could not save the file: {e}")))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eyeprotect_core::settings::DEFAULT_FILE;
    use std::{fs, sync::atomic::*, time::Duration};

    /// A folder of its own for each test, removed afterwards.
    pub(crate) struct TempDir(PathBuf);
    impl TempDir {
        pub(crate) fn new() -> TempDir {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "eyeprotect-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            TempDir(std::env::temp_dir().join(name))
        }
        pub(crate) fn file(&self) -> PathBuf {
            self.0.join("config").join("settings.toml")
        }
        pub(crate) fn write(&self, text: &str) {
            fs::create_dir_all(self.file().parent().unwrap()).unwrap();
            fs::write(self.file(), text).unwrap();
        }
        pub(crate) fn read(&self) -> String {
            fs::read_to_string(self.file()).unwrap()
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn first_run_writes_defaults() {
        let dir = TempDir::new();
        let store = SettingsStore::open(dir.file());
        assert_eq!(dir.read(), DEFAULT_FILE);
        assert_eq!((store.settings(), store.error()), (&Settings::default(), None));
    }

    #[test]
    fn existing_file_is_read_and_kept() {
        let dir = TempDir::new();
        dir.write("strict = true # mine");
        assert!(SettingsStore::open(dir.file()).settings().strict);
        assert_eq!(dir.read(), "strict = true # mine");
    }

    #[test]
    fn bad_file_at_start_uses_defaults() {
        let dir = TempDir::new();
        dir.write("strict = 1");
        let store = SettingsStore::open(dir.file());
        assert_eq!(store.settings(), &Settings::default());
        assert!(store.error().unwrap().contains("strict"));
    }

    #[test]
    fn bad_reload_keeps_last_good_until_fixed() {
        let dir = TempDir::new();
        dir.write("strict = true");
        let mut store = SettingsStore::open(dir.file());
        dir.write("strict = tru");
        assert!(store.reload().strict);
        assert!(store.error().is_some());
        dir.write("strict = false");
        assert!(!store.reload().strict);
        assert_eq!(store.error(), None);
    }

    #[test]
    fn change_is_saved_with_outside_edits() {
        let dir = TempDir::new();
        let mut store = SettingsStore::open(dir.file());
        dir.write("sound = true # edited by hand\n");
        let every = Duration::from_secs(45 * 60);
        let settings = store.change(&Change::BreakEvery(every)).unwrap();
        assert!(settings.sound && settings.break_every == every);
        assert!(dir.read().contains("# edited by hand"));
        assert_eq!(SettingsStore::open(dir.file()).settings().break_every, every);
    }

    #[test]
    fn change_does_not_touch_broken_file() {
        let dir = TempDir::new();
        let mut store = SettingsStore::open(dir.file());
        dir.write("strict = maybe");
        assert!(store.change(&Change::LongBreaks(true)).is_err());
        assert_eq!(dir.read(), "strict = maybe");
        assert!(store.error().is_some());
    }

    #[test]
    fn change_recreates_a_deleted_file() {
        let dir = TempDir::new();
        let mut store = SettingsStore::open(dir.file());
        fs::remove_file(dir.file()).unwrap();
        assert!(store.change(&Change::LongBreaks(true)).unwrap().long_breaks.enabled);
        assert!(dir.read().contains("# Minutes between breaks"));
    }
}
