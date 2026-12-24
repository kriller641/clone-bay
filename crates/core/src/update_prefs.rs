//! Whether the app looks for updates. Kept in the app's own folder, never
//! in a settings file.
//!
//! One record a line, tab-separated: `check` then `1` or `0`. Any other line
//! is passed over, such as the `last_check` that versions up to 0.1.7 wrote
//! when they looked only once a day.

use std::fs;
use std::io;
use std::path::Path;

use crate::app_file;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePrefs {
    /// Look for updates when the app opens.
    pub check: bool,
}

impl Default for UpdatePrefs {
    fn default() -> Self {
        Self { check: true }
    }
}

impl UpdatePrefs {
    /// Reads what was saved. A file that doesn't exist yet holds the
    /// defaults.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = format!("check\t{}\n", u8::from(self.check));
        app_file::replace(path, &text)
    }

    fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("check", "1")) => prefs.check = true,
                Some(("check", "0")) => prefs.check = false,
                _ => {}
            }
        }
        prefs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_nothing_saved_checking_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let prefs = UpdatePrefs::load(&dir.path().join("update.tsv")).unwrap();
        assert_eq!(prefs, UpdatePrefs { check: true });
    }

    #[test]
    fn what_is_saved_is_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("update.tsv");
        for prefs in [UpdatePrefs { check: false }, UpdatePrefs { check: true }] {
            prefs.save(&path).unwrap();
            assert_eq!(UpdatePrefs::load(&path).unwrap(), prefs);
        }
    }

    #[test]
    fn the_last_line_for_the_tick_box_wins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.tsv");
        std::fs::write(&path, "check\t0\ncheck\t1\n").unwrap();
        assert!(UpdatePrefs::load(&path).unwrap().check);
    }

    #[test]
    fn a_file_that_exists_but_cannot_be_read_is_an_error_not_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be.
        assert!(UpdatePrefs::load(dir.path()).is_err());
    }

    #[test]
    fn lines_that_cannot_be_read_are_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.tsv");
        std::fs::write(&path, "check\tmaybe\nlast_check\t123\nnonsense\ncheck\t0\n").unwrap();
        assert_eq!(
            UpdatePrefs::load(&path).unwrap(),
            UpdatePrefs { check: false }
        );
    }
}
