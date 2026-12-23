//! Putting one file back the way one of its backups holds it. No drawing
//! happens here.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use clone_bay_core::discovery::SettingsFileEntry;
use clone_bay_core::inspect::read_settings_bytes;
use clone_bay_core::restore::{holds_the_same, list_backups, restore, Backup, RestoreError};
use clone_bay_core::safe_write::Fingerprint;

use crate::background::{poll, Polled};
use crate::list_model::format_size;
use crate::saving::Saving;
use crate::services::Services;
use crate::services::Wake;

/// Shown when the file was changed by something else while the screen was
/// open.
const FILE_CHANGED: &str = "the file changed while this screen was open (EVE may have saved it), \
                            so the backups were compared with it again";

/// How often a file that can't be read is tried before giving up, and the
/// wait between: whatever is writing it is soon done.
const TRIES: u32 = 3;
const BETWEEN_TRIES: Duration = Duration::from_millis(200);

/// What a new look at the file found, when it holds something else.
struct Changed {
    now: Fingerprint,
    backups: Vec<Backup>,
    same: Vec<usize>,
}

/// The places in `backups` of those that hold exactly what `now` was taken
/// of. Reads them all.
fn same_as(backups: &[Backup], now: Fingerprint) -> Vec<usize> {
    (0..backups.len())
        .filter(|&index| holds_the_same(&backups[index], now))
        .collect()
}

/// Looks whether `file` still holds `known`. `None` when it does, or when it
/// can't be read now, which a restore would find out for itself.
fn look_again(file: &Path, known: Option<Fingerprint>) -> Option<Changed> {
    let mut read = read_settings_bytes(file);
    for _ in 1..TRIES {
        if read.is_ok() {
            break;
        }
        thread::sleep(BETWEEN_TRIES);
        read = read_settings_bytes(file);
    }
    let now = Fingerprint::of(&read.ok()?);
    if Some(now) == known {
        return None;
    }
    let backups = list_backups(file);
    let same = same_as(&backups, now);
    Some(Changed { now, backups, same })
}

pub struct RestoreFlow {
    pub entry: SettingsFileEntry,
    /// The character's name or the account's label, when there is one.
    pub name: Option<String>,
    /// The file's backups, newest first.
    pub backups: Vec<Backup>,
    /// The backup the user picked, by its place in `backups`.
    pub selected: Option<usize>,
    /// What the file held when the list was made. A restore is refused once
    /// it holds anything else. `None` when the file couldn't be read.
    opened_as: Option<Fingerprint>,
    /// Why the file can't be restored, or the last restore was refused.
    pub problem: Option<String>,
    /// Why nothing was restored, when nothing is wrong.
    pub notice: Option<String>,
    /// The backups, by their place in `backups`, that hold exactly what the
    /// file holds now. Empty until they have been compared.
    same: Vec<usize>,
    /// The comparison under way, off the window's thread: it reads every
    /// backup.
    comparing: Option<Receiver<Vec<usize>>>,
    /// Looking whether the file has changed since, also off that thread.
    checking: Option<Receiver<Option<Changed>>>,
    wake: Wake,
    pub saving: Saving<RestoreError>,
}

impl RestoreFlow {
    pub fn new(
        entry: &SettingsFileEntry,
        name: Option<String>,
        services: Services,
        wake: Wake,
    ) -> Self {
        let mut flow = Self {
            entry: entry.clone(),
            name,
            backups: Vec::new(),
            selected: None,
            opened_as: None,
            problem: None,
            notice: None,
            same: Vec::new(),
            comparing: None,
            checking: None,
            wake: Arc::clone(&wake),
            saving: Saving::new(services, wake),
        };
        flow.reload();
        flow
    }

    /// Reads the file and its list of backups again.
    fn reload(&mut self) {
        self.selected = None;
        // It was about what the file held before.
        self.checking = None;
        self.backups = list_backups(&self.entry.path);
        match read_settings_bytes(&self.entry.path) {
            Ok(bytes) => self.opened_as = Some(Fingerprint::of(&bytes)),
            Err(error) => {
                self.opened_as = None;
                self.problem = Some(format!("the file can't be read ({error})"));
            }
        }
        self.compare();
    }

    /// Finds the backups that hold what the file holds now, in the
    /// background.
    fn compare(&mut self) {
        self.same.clear();
        self.comparing = None;
        let Some(now) = self.opened_as else {
            return;
        };
        if self.backups.is_empty() {
            return;
        }
        let backups = self.backups.clone();
        let wake = Arc::clone(&self.wake);
        let (sender, receiver) = mpsc::channel();
        self.comparing = Some(receiver);
        thread::spawn(move || {
            // If the screen has gone there is nobody to tell.
            let _ = sender.send(same_as(&backups, now));
            wake();
        });
    }

    /// Looks in the background whether the file still holds what it did when
    /// it was last read, so the marks stay true without leaving the screen.
    pub fn recheck(&mut self) {
        if self.busy() {
            // It is about to be read again anyway.
            return;
        }
        let file = self.entry.path.clone();
        let known = self.opened_as;
        let wake = Arc::clone(&self.wake);
        let (sender, receiver) = mpsc::channel();
        // A look already under way may have read the file before it changed.
        self.checking = Some(receiver);
        thread::spawn(move || {
            // If the screen has gone there is nobody to tell.
            let _ = sender.send(look_again(&file, known));
            wake();
        });
    }

    /// Whether it is looking at the file again.
    #[cfg(test)]
    pub fn rechecking(&self) -> bool {
        self.checking.is_some()
    }

    /// Shows what the file holds now, keeping the backup that is picked.
    fn apply(&mut self, changed: Changed) {
        let picked = self
            .selected
            .and_then(|index| self.backups.get(index))
            .map(|backup| backup.path.clone());
        self.selected = changed
            .backups
            .iter()
            .position(|backup| Some(&backup.path) == picked.as_ref());
        // Whatever was wrong was about the file as it was.
        self.problem = None;
        // One that couldn't be read when the screen opened isn't known to
        // have changed.
        self.notice = self.opened_as.map(|_| FILE_CHANGED.to_owned());
        self.opened_as = Some(changed.now);
        self.backups = changed.backups;
        self.same = changed.same;
        self.comparing = None;
    }

    /// Whether the backup at `index` holds exactly what the file holds now.
    pub fn same_as_now(&self, index: usize) -> bool {
        self.same.contains(&index)
    }

    /// Whether the backup picked would change nothing.
    pub fn selected_is_same(&self) -> bool {
        self.selected.is_some_and(|index| self.same_as_now(index))
    }

    /// Why "Restore this backup" can't be pressed, for its tooltip.
    pub fn why_not(&self) -> &'static str {
        if self.opened_as.is_none() {
            "The file can't be read"
        } else if self.selected.is_none() {
            "Pick a backup first"
        } else if self.selected_is_same() {
            "The file already holds exactly this"
        } else {
            "Tick the box above first"
        }
    }

    /// Whether the backups are still being compared with the file.
    #[cfg(test)]
    pub fn comparing(&self) -> bool {
        self.comparing.is_some() || self.checking.is_some()
    }

    /// What to say after a restore.
    pub fn restored_text(&self) -> Option<String> {
        self.saving.saved_to.as_ref().map(|folder| {
            format!(
                "Restored. What the file held before was backed up in {}",
                folder.display()
            )
        })
    }

    /// Picks the backup at `index` in the list, and makes sure what is said
    /// about it is still true.
    pub fn select(&mut self, index: usize) {
        if self.busy() || index >= self.backups.len() {
            return;
        }
        if self.selected != Some(index) {
            // It was about the one picked before.
            self.notice = None;
        }
        self.selected = Some(index);
        self.recheck();
    }

    /// Whether a restore is running, during which the screen can't be left.
    pub fn busy(&self) -> bool {
        self.saving.busy()
    }

    /// Whether "Restore this backup" may be pressed.
    pub fn can_restore(&self) -> bool {
        self.selected.is_some()
            && !self.selected_is_same()
            && self.opened_as.is_some()
            && self.saving.ready()
    }

    /// Whether a restore has changed the file since the screen was opened.
    pub fn changed_file(&self) -> bool {
        self.saving.changed_file()
    }

    /// Restores the chosen backup in the background.
    pub fn restore(&mut self) {
        if !self.can_restore() {
            return;
        }
        let (Some(backup), Some(opened_as)) = (
            self.selected
                .and_then(|index| self.backups.get(index))
                .cloned(),
            self.opened_as,
        ) else {
            return;
        };
        let path = self.entry.path.clone();
        self.problem = None;
        self.notice = None;
        // The restore checks the file itself, and then it is read again.
        self.checking = None;
        self.saving.start(move |context| {
            restore(
                &path,
                opened_as,
                &backup,
                context.eve,
                context.user_confirmed_eve_closed,
                context.backups,
            )
        });
    }

    /// Applies the result of a restore, if it has finished.
    /// Notes what the comparison of the backups found, too.
    pub fn poll(&mut self) {
        match self.saving.poll() {
            // The file, and the list, are different now.
            Some(Ok(())) => self.reload(),
            // Restoring what is already there is no error.
            Some(Err(notice)) if self.saving.nothing_to_do => self.notice = Some(notice),
            Some(Err(problem)) => self.problem = Some(problem),
            None => {}
        }
        match poll(self.comparing.as_ref()) {
            Polled::Waiting => {}
            Polled::Ready(same) => {
                self.same = same;
                self.comparing = None;
            }
            // Only the marks are missing: a restore checks for itself.
            Polled::Lost => self.comparing = None,
        }
        match poll(self.checking.as_ref()) {
            Polled::Waiting => {}
            Polled::Ready(found) => {
                self.checking = None;
                if let Some(changed) = found {
                    self.apply(changed);
                }
            }
            Polled::Lost => self.checking = None,
        }
    }
}

/// What a backup is called in the list: when it was taken and its size.
pub fn backup_label(backup: &Backup) -> String {
    let when = match backup.taken {
        Some(taken) => taken.format("%-d %b %Y, %H:%M:%S").to_string(),
        None => "Unknown time".to_owned(),
    };
    format!("{when}  ({})", format_size(backup.size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_is_labelled_with_its_time_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("core_user_1.dat");
        for folder in ["20261003-070405", "undated"] {
            let folder = dir.path().join("clone-bay-backups").join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("core_user_1.dat"), vec![0; 2048]).unwrap();
        }
        let backups = list_backups(&file);
        let labels: Vec<String> = backups.iter().map(backup_label).collect();
        let size = format_size(2048);
        assert_eq!(
            labels,
            [
                format!("3 Oct 2026, 07:04:05  ({size})"),
                format!("Unknown time  ({size})")
            ]
        );
    }
}
