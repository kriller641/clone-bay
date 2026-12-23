//! Saving one file in the background, shared by the edit, formation and tab
//! order screens: whether a save is running, where the last one put the
//! backup, and the "I have closed every EVE client" step. No drawing happens
//! here.

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use clone_bay_core::edit::EditError;
use clone_bay_core::formations::FormationError;
use clone_bay_core::platform::EveStatus;
use clone_bay_core::restore::RestoreError;
use clone_bay_core::safe_write::BackupSession;
use clone_bay_core::tab_order::TabOrderError;

use crate::background::{poll, Polled};
use crate::services::Services;
use crate::services::Wake;

/// Shown when a save's worker stopped without reporting back.
pub const SAVE_LOST: &str = "The save stopped unexpectedly, so it isn't known whether the file \
                             was changed. Go back to the file list and check it before trying \
                             again";

/// Where the backups of the `files` just changed are, and what they hold:
/// not always what was just replaced, because later changes keep the first
/// backup. Said the same way after a copy and after a save.
pub fn backed_up_text(folder: &Path, files: usize) -> String {
    let as_before = if files == 1 {
        "as it was before Clone Bay first changed it"
    } else {
        "as they were before Clone Bay first changed them"
    };
    format!("Backed up in {}, {as_before}.", folder.display())
}

/// The tooltip that says what "first" means there.
pub const BACKED_UP_DETAIL: &str = "The first change since you opened Clone Bay, or since EVE \
                                    last saved the file. Later changes keep that backup.";

/// Why a save was refused, as each screen's core module reports it.
pub trait SaveError: Display + Send + 'static {
    /// Whether it was refused because nobody could tell if EVE is running,
    /// so the user has to vouch that it is closed.
    fn eve_unknown(&self) -> bool;

    /// Whether it was refused only because the file is already as asked, so
    /// nothing is wrong.
    fn nothing_to_do(&self) -> bool {
        false
    }
}

impl SaveError for EditError {
    fn eve_unknown(&self) -> bool {
        *self == EditError::EveUnknown
    }
}

impl SaveError for FormationError {
    fn eve_unknown(&self) -> bool {
        *self == FormationError::Edit(EditError::EveUnknown)
    }
}

impl SaveError for RestoreError {
    fn eve_unknown(&self) -> bool {
        *self == RestoreError::EveUnknown
    }

    fn nothing_to_do(&self) -> bool {
        *self == RestoreError::AlreadyHolds
    }
}

impl SaveError for TabOrderError {
    fn eve_unknown(&self) -> bool {
        *self == TabOrderError::Edit(EditError::EveUnknown)
    }
}

/// What a save is given that the screen doesn't choose: whether EVE is
/// running, whether the user vouched that it is closed, and the run's
/// backups.
pub struct SaveContext<'a> {
    pub eve: EveStatus,
    pub user_confirmed_eve_closed: bool,
    pub backups: &'a BackupSession,
}

pub struct Saving<E> {
    /// Where the original went after the last successful save.
    pub saved_to: Option<PathBuf>,
    /// Why that folder couldn't be opened, if it couldn't.
    pub folder_problem: Option<String>,
    /// Whether the last save was refused only because the file was already
    /// as asked.
    pub nothing_to_do: bool,
    /// Set when it couldn't be checked whether EVE is running, so the user
    /// has to vouch for it.
    pub needs_eve_confirmation: bool,
    pub eve_closed_confirmed: bool,
    /// Whether any save succeeded, so the file list is out of date.
    changed_file: bool,
    pending: Option<Receiver<Result<PathBuf, E>>>,
    services: Services,
    wake: Wake,
}

impl<E: SaveError> Saving<E> {
    pub fn new(services: Services, wake: Wake) -> Self {
        Self {
            saved_to: None,
            folder_problem: None,
            nothing_to_do: false,
            needs_eve_confirmation: false,
            eve_closed_confirmed: false,
            changed_file: false,
            pending: None,
            services,
            wake,
        }
    }

    /// What to say after a save.
    pub fn saved_text(&self) -> Option<String> {
        self.saved_to
            .as_ref()
            .map(|folder| format!("Saved. {}", backed_up_text(folder, 1)))
    }

    /// Opens the folder the original went to after the last save, in the
    /// system's file manager.
    pub fn show_backup_folder(&mut self) {
        let Some(folder) = &self.saved_to else {
            return;
        };
        self.folder_problem = (self.services.show_folder)(folder)
            .err()
            .map(|error| format!("couldn't open the folder: {error}"));
    }

    /// Whether a save is running, during which the screen can't be left.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether a save may start, as far as saving goes: none is running,
    /// and the user has vouched that EVE is closed if that was asked.
    pub fn ready(&self) -> bool {
        !self.busy() && (!self.needs_eve_confirmation || self.eve_closed_confirmed)
    }

    /// Whether a save has changed the file since the screen was opened.
    pub fn changed_file(&self) -> bool {
        self.changed_file
    }

    /// Runs `save` in the background. Does nothing unless [`ready`](Self::ready).
    pub fn start(
        &mut self,
        save: impl FnOnce(SaveContext<'_>) -> Result<PathBuf, E> + Send + 'static,
    ) {
        if !self.ready() {
            return;
        }
        let services = self.services.clone();
        let confirmed = self.eve_closed_confirmed;
        let wake = Arc::clone(&self.wake);
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        self.saved_to = None;
        self.folder_problem = None;
        self.nothing_to_do = false;
        thread::spawn(move || {
            let result = save(SaveContext {
                eve: (services.eve_status)(),
                user_confirmed_eve_closed: confirmed,
                backups: &services.backups,
            });
            // If the window has gone there is nobody to tell.
            let _ = sender.send(result);
            wake();
        });
    }

    /// The result of the save, once it has finished. A success is recorded
    /// here; the screen should then read the file again. A refusal, or a
    /// save that stopped without a word, is handed back as the text to show.
    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let result = match poll(self.pending.as_ref()) {
            Polled::Waiting => return None,
            Polled::Ready(result) => result,
            Polled::Lost => {
                self.pending = None;
                self.eve_closed_confirmed = false;
                // It may have got as far as writing, so the file list is
                // read again.
                self.changed_file = true;
                return Some(Err(SAVE_LOST.to_owned()));
            }
        };
        self.pending = None;
        Some(match result {
            Ok(backup) => {
                self.saved_to = Some(backup);
                self.changed_file = true;
                self.needs_eve_confirmation = false;
                self.eve_closed_confirmed = false;
                Ok(())
            }
            Err(error) => {
                // The tick vouched for one attempt only. Whatever stopped
                // it, the next save has to be vouched for again.
                self.eve_closed_confirmed = false;
                self.nothing_to_do = error.nothing_to_do();
                if error.eve_unknown() {
                    self.needs_eve_confirmation = true;
                }
                Err(error.to_string())
            }
        })
    }

    /// Makes the running save's worker vanish without a word, as a panic in
    /// it would.
    #[cfg(test)]
    pub fn lose_worker(&mut self) {
        self.pending = Some(crate::background::lost());
    }
}
