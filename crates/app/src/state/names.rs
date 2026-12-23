//! Character and item-type names, account labels and main marks: looking
//! them up in the background, keeping them, and the questions about them.

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use clone_bay_core::discovery::FileKind;
use clone_bay_core::names::look_up;

use super::{Screen, State};
use crate::background::{poll, Polled};
use crate::list_model::capitalise;

/// Shown when a name lookup stopped without reporting back.
pub(super) const NAMES_LOST: &str =
    "Looking up character names stopped unexpectedly. Restart Clone Bay to \
                          try again";
pub(super) const TYPES_LOST: &str =
    "Looking up ship names stopped unexpectedly. Restart Clone Bay to try \
                          again";

pub(super) const LOOKING_UP: &str = "Looking up character names…";
const NO_CHARACTER_NAMES: &str = "Couldn't look up character names";
const NO_SHIP_NAMES: &str = "Couldn't look up ship names";

/// Something to say about names in the status bar: a few plain words, and
/// the technical reason, shown when the pointer rests on them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamesNote {
    pub text: &'static str,
    pub detail: Option<String>,
}

impl NamesNote {
    pub(super) fn new(text: &'static str, detail: &str) -> Self {
        Self {
            text,
            detail: Some(capitalise(detail)),
        }
    }
}

impl State {
    /// Looks up the names of listed characters that aren't known yet, in
    /// the background. Does nothing if a lookup is already running; the
    /// rest are picked up when it finishes.
    pub(super) fn start_name_lookup(&mut self) {
        if self.names_task.is_some() {
            return;
        }
        let mut ids: Vec<u64> = self
            .rows
            .iter()
            .filter(|row| row.entry.kind == FileKind::Character)
            .map(|row| row.entry.id)
            .filter(|&id| self.names.needs_lookup(id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        let source = Arc::clone(&self.services.name_source);
        let wake = Arc::clone(&self.wake);
        let (sender, receiver) = mpsc::channel();
        self.names_task = Some(receiver);
        thread::spawn(move || {
            let lookup = look_up(source.as_ref(), &ids);
            // If the window has gone there is nobody to tell.
            let _ = sender.send(lookup);
            wake();
        });
    }

    pub(super) fn receive_names(&mut self) {
        let lookup = match poll(self.names_task.as_ref()) {
            Polled::Waiting => return,
            Polled::Ready(lookup) => lookup,
            Polled::Lost => {
                // Not started again: whatever stopped it would likely stop
                // it again.
                self.names_task = None;
                self.names_problem = Some(NamesNote::new(NO_CHARACTER_NAMES, NAMES_LOST));
                self.tell_copy_screen();
                return;
            }
        };
        self.names_task = None;
        let finished = lookup.stopped.is_none();
        let learned = !lookup.found.is_empty();
        for (id, name) in lookup.found {
            self.names.set_character(id, name);
        }
        self.names_problem = lookup
            .stopped
            .map(|error| NamesNote::new(NO_CHARACTER_NAMES, &error.to_string()));
        if learned {
            self.save_names();
        }
        if finished {
            // Another profile may have been opened in the meantime.
            self.start_name_lookup();
        }
        self.tell_copy_screen();
    }

    pub(super) fn save_names(&mut self) {
        if let Some(file) = &self.services.names_file {
            if let Err(error) = self.names.save(file) {
                self.names_problem =
                    Some(NamesNote::new("Couldn't save names", &error.to_string()));
            }
        }
    }

    /// Whether character names are being looked up right now.
    pub fn looking_up_names(&self) -> bool {
        self.names_task.is_some()
    }

    /// Gives an open copy screen the names learned since it was opened.
    fn tell_copy_screen(&mut self) {
        let looking_up = self.looking_up_names();
        if let Screen::Copy(flow) = &mut self.screen {
            flow.names_changed(&self.names, looking_up);
        }
    }

    /// A short note about names for the status line, when there is
    /// something to say.
    pub fn names_note(&self) -> Option<NamesNote> {
        if self.names_task.is_some() {
            Some(NamesNote {
                text: LOOKING_UP,
                detail: None,
            })
        } else {
            self.names_file_problem
                .clone()
                .or_else(|| self.names_problem.clone())
        }
    }

    /// The label being typed for account `id`, starting from the saved one.
    /// It is only saved when the user finishes with the box (see
    /// [`finish_label_draft`](Self::finish_label_draft)). A draft for
    /// another account that was never finished, because the selection moved
    /// on first, is saved before this one starts.
    pub fn label_draft(&mut self, id: u64) -> &mut String {
        let stale = !matches!(&self.label_draft, Some((draft_id, _)) if *draft_id == id);
        if stale {
            self.commit_label_draft();
            let saved = self.names.account_label(id).unwrap_or_default().to_owned();
            self.label_draft = Some((id, saved));
        }
        &mut self
            .label_draft
            .get_or_insert_with(|| (id, String::new()))
            .1
    }

    /// Saves the label being typed, if it says something other than the
    /// saved one once tidied the way a label is stored. The box then shows
    /// the label as stored.
    pub fn commit_label_draft(&mut self) {
        let Some((id, label)) = self.label_draft.take() else {
            return;
        };
        let before = self.names.account_label(id).map(str::to_owned);
        self.names.set_account_label(id, &label);
        if self.names.account_label(id) != before.as_deref() {
            self.save_names();
        }
    }

    /// The user has left the label box: by Enter or clicking elsewhere,
    /// which saves what was typed, or by Esc (`cancelled`), which puts the
    /// saved label back.
    pub fn finish_label_draft(&mut self, cancelled: bool) {
        if cancelled {
            self.label_draft = None;
        } else {
            self.commit_label_draft();
        }
    }

    /// The ID of the main character or main account, if one is marked.
    pub fn main_of(&self, kind: FileKind) -> Option<u64> {
        match kind {
            FileKind::Character => self.names.main_character(),
            FileKind::Account => self.names.main_account(),
        }
    }

    pub(super) fn set_main(&mut self, kind: FileKind, id: Option<u64>) {
        match kind {
            FileKind::Character => self.names.set_main_character(id),
            FileKind::Account => self.names.set_main_account(id),
        }
        self.save_names();
    }

    /// Whether the "Mark as main" box of a file is ticked. While the
    /// question about it is open the box shows what was asked for, so the
    /// click doesn't look ignored.
    pub fn main_box_ticked(&self, kind: FileKind, id: u64) -> bool {
        match self.main_prompt {
            Some((asked_kind, asked_id, make_main)) if (asked_kind, asked_id) == (kind, id) => {
                make_main
            }
            _ => self.main_of(kind) == Some(id),
        }
    }

    /// The "Mark as main" box of the selected file was clicked.
    ///
    /// Marking a file when there is no main of its kind happens at once.
    /// Unmarking the main, or marking a file when another is the main,
    /// waits for the user to confirm. Clicking it again before answering
    /// takes the question back.
    pub fn toggle_main_selected(&mut self) {
        if self.main_prompt_for_selected().is_some() {
            self.cancel_main();
            return;
        }
        let Some((kind, id)) = self
            .selected_row()
            .map(|row| (row.entry.kind, row.entry.id))
        else {
            return;
        };
        match self.main_of(kind) {
            None => {
                self.main_prompt = None;
                self.set_main(kind, Some(id));
            }
            Some(main) if main == id => self.main_prompt = Some((kind, id, false)),
            Some(_) => self.main_prompt = Some((kind, id, true)),
        }
    }

    /// The change of main waiting for a yes or no, if it is about the
    /// selected file.
    pub fn main_prompt_for_selected(&self) -> Option<(FileKind, u64, bool)> {
        let row = self.selected_row()?;
        self.main_prompt
            .filter(|(kind, id, _)| (*kind, *id) == (row.entry.kind, row.entry.id))
    }

    /// The user said yes to the change of main that was waiting.
    pub fn confirm_main(&mut self) {
        if let Some((kind, id, make_main)) = self.main_prompt.take() {
            self.set_main(kind, make_main.then_some(id));
        }
    }

    /// The user said no to the change of main that was waiting.
    pub fn cancel_main(&mut self) {
        self.main_prompt = None;
    }

    /// Looks up the names of the item types on the edit screen that aren't
    /// known yet, in the background.
    pub(super) fn start_type_lookup(&mut self) {
        if self.types_task.is_some() {
            return;
        }
        let Some(flow) = self.edit() else {
            return;
        };
        let ids: Vec<u64> = flow
            .type_ids()
            .into_iter()
            .filter(|&id| self.names.item_type_needs_lookup(id))
            // Ships and structures built into the app need no lookup.
            .filter(|&id| clone_bay_core::bundled::bundled_type_name(id).is_none())
            .collect();
        if ids.is_empty() {
            return;
        }
        let source = Arc::clone(&self.services.type_name_source);
        let wake = Arc::clone(&self.wake);
        let (sender, receiver) = mpsc::channel();
        self.types_task = Some(receiver);
        thread::spawn(move || {
            let lookup = look_up(source.as_ref(), &ids);
            // If the window has gone there is nobody to tell.
            let _ = sender.send(lookup);
            wake();
        });
    }

    pub(super) fn receive_types(&mut self) {
        let lookup = match poll(self.types_task.as_ref()) {
            Polled::Waiting => return,
            Polled::Ready(lookup) => lookup,
            Polled::Lost => {
                self.types_task = None;
                self.names_problem = Some(NamesNote::new(NO_SHIP_NAMES, TYPES_LOST));
                return;
            }
        };
        self.types_task = None;
        let learned = !lookup.found.is_empty();
        for (id, name) in lookup.found {
            self.names.set_item_type(id, name);
        }
        if let Some(error) = lookup.stopped {
            self.names_problem = Some(NamesNote::new(NO_SHIP_NAMES, &error.to_string()));
        }
        if learned {
            self.save_names();
        }
    }
}
