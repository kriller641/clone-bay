//! What the window is showing and how it changes. No drawing happens here.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use clone_bay_core::about_seen;
use clone_bay_core::discovery::{
    default_profile_index, list_settings_files, locate_profiles, DiscoveryError, FileKind, Profile,
};
use clone_bay_core::inspect::InspectError;
use clone_bay_core::names::{Lookup, NameBook};

use crate::about_flow::AboutFlow;
use crate::copy_flow::{CopyFlow, Stage};
use crate::edit_flow::EditFlow;
use crate::eve_watch::{Attention, EveWatch};
use crate::formation_flow::FormationFlow;
use crate::list_keys::{self, Step};
use crate::list_model::capitalise;
use crate::list_model::{
    display_name, is_damaged, mains_first, tabs_button_label, visible_rows, KindFilter, Row, Sort,
    Status,
};
use crate::loader::Loader;
use crate::profile_label::profile_labels;
use crate::restore_flow::RestoreFlow;
use crate::services::{Services, Wake};
use crate::tab_flow::TabFlow;
use crate::update_flow::UpdateFlow;

mod names;
pub use names::NamesNote;

/// What fills the window. One screen shows at a time.
pub enum Screen {
    /// The list of files.
    Files,
    /// The copy screens, for the file being copied from. Boxed, like the
    /// formation editor: it is larger than the other screens.
    Copy(Box<CopyFlow>),
    /// The edit screen, for the file being edited.
    Edit(EditFlow),
    /// The probe formation editor, for one account. Boxed: it is much larger
    /// than the other screens.
    Formations(Box<FormationFlow>),
    /// The tab order screen, for one file.
    Tabs(TabFlow),
    /// Putting one file back from a backup.
    Restore(RestoreFlow),
    /// What the app is, where the backups are, and the credits.
    About(AboutFlow),
}

/// What a question about losing unsaved changes is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// Going back to the file list.
    Screen,
    /// Closing the window.
    Window,
}

/// What a row's right-click menu offers: a second way to the buttons beside
/// the list, for the file that was right-clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    ToggleMain,
    Copy,
    Edit,
    Tabs,
    Formations,
    Restore,
}

/// One thing that can be done to the selected file. The panel beside the
/// list and a row's right-click menu both draw this one list, so they
/// always offer the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileChoice {
    pub action: RowAction,
    pub label: &'static str,
    /// Shown when the pointer rests on it.
    pub hover: &'static str,
    pub enabled: bool,
    /// Why it can't be used, shown when the pointer rests on it while it is
    /// greyed out. Empty when it can be used.
    pub why_not: &'static str,
    /// The step that moves the user forward: drawn as the filled button.
    pub primary: bool,
}

/// Something in the way, for the user to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub text: String,
    /// The technical reason, shown when the pointer rests on the text.
    pub detail: Option<String>,
}

impl Problem {
    /// No settings were found, for the reason in `detail`.
    fn no_settings(detail: &str) -> Self {
        Self {
            text: NO_SETTINGS.to_owned(),
            detail: Some(capitalise(detail)),
        }
    }
}

impl From<String> for Problem {
    fn from(text: String) -> Self {
        Self { text, detail: None }
    }
}

/// Shown, above a box to type the folder in, when there is no EVE folder.
const NO_SETTINGS: &str = "No EVE settings found. Start EVE once, or choose the folder yourself.";

pub struct State {
    /// The folder the user typed, shown when nothing was found automatically.
    pub folder_input: String,
    pub profiles: Vec<Profile>,
    pub selected_profile: Option<usize>,
    /// A message for the user when a folder couldn't be used.
    pub problem: Option<Problem>,
    pub rows: Vec<Row>,
    pub filter: KindFilter,
    pub search: String,
    pub sort: Sort,
    /// Whether the user's main character and account are kept at the top of
    /// the list. True until the user sorts the list themselves.
    pub mains_on_top: bool,
    /// A change of main waiting for a yes or no: the file it is about, and
    /// whether it would become the main (as opposed to stop being it).
    pub main_prompt: Option<(FileKind, u64, bool)>,
    pub selected_file: Option<PathBuf>,
    pub screen: Screen,
    /// How many screens have been opened, which tells one opening from the
    /// next: see where `app` draws them.
    pub screens_opened: u64,
    /// The user asked to leave a screen, or close the window, while it has
    /// changes not saved: waiting for them to say whether to lose the
    /// changes or stay.
    pub leave_prompt: Option<Leaving>,
    /// The user chose to save first and then leave: what to do once the save
    /// has worked. If it doesn't, they stay.
    leave_once_saved: Option<Leaving>,
    /// Why the window wasn't closed: work on the files was still under way.
    pub busy_notice: Option<String>,
    /// The user chose to close the window; `app` closes it.
    pub close_window: bool,
    /// Looking for and installing a newer version. `None` when the app
    /// can't (it couldn't find its own exe).
    pub update: Option<UpdateFlow>,
    types_task: Option<Receiver<Lookup>>,
    /// Character names and account labels.
    pub names: NameBook,
    /// Why names couldn't be looked up or saved, if they couldn't.
    pub names_problem: Option<NamesNote>,
    /// Why the saved names couldn't be read at start, if they couldn't.
    /// Kept apart so a later lookup doesn't hide it.
    names_file_problem: Option<NamesNote>,
    names_task: Option<Receiver<Lookup>>,
    /// The account label being typed, kept as typed so spaces aren't
    /// trimmed away mid-word.
    label_draft: Option<(u64, String)>,
    /// Looks whether EVE is running, for the notice about it.
    eve_watch: Option<EveWatch>,
    /// Whether it was running when last asked, to notice it closing.
    eve_ran: bool,
    /// How much attention the window had on the last frame.
    attention: Attention,
    batch: u64,
    loader: Loader,
    services: Services,
    wake: Wake,
}

impl State {
    /// Opens `folder` if there is one, otherwise starts empty.
    /// `updated_from` is the version this one has just replaced.
    pub fn new(folder: Option<PathBuf>, wake: Wake, updated_from: Option<String>) -> Self {
        let mut services = Services::real();
        // Made here, not in `with_services`, so it can say what it replaced.
        let updater = services.updater.take();
        let mut state = Self::with_services(folder, Arc::clone(&wake), services);
        state.update = updater.map(|updater| UpdateFlow::new(updater, wake, updated_from));
        state
    }

    pub fn with_services(folder: Option<PathBuf>, wake: Wake, services: Services) -> Self {
        let (names, names_file_problem) = match &services.names_file {
            Some(file) => match NameBook::load(file) {
                Ok(names) => (names, None),
                Err(error) => (
                    NameBook::default(),
                    Some(NamesNote::new(
                        "Couldn't read the saved names",
                        &error.to_string(),
                    )),
                ),
            },
            None => (NameBook::default(), None),
        };
        let update = services
            .updater
            .clone()
            .map(|updater| UpdateFlow::new(updater, Arc::clone(&wake), None));
        let mut state = Self {
            update,
            screen: Screen::Files,
            screens_opened: 0,
            leave_prompt: None,
            leave_once_saved: None,
            busy_notice: None,
            close_window: false,
            types_task: None,
            names,
            names_problem: None,
            names_file_problem,
            names_task: None,
            label_draft: None,
            folder_input: String::new(),
            profiles: Vec::new(),
            selected_profile: None,
            problem: None,
            rows: Vec::new(),
            filter: KindFilter::default(),
            search: String::new(),
            sort: Sort::default(),
            mains_on_top: true,
            main_prompt: None,
            selected_file: None,
            eve_watch: services
                .eve_hint
                .clone()
                .map(|hint| EveWatch::start(hint, Arc::clone(&wake))),
            eve_ran: false,
            attention: Attention::Focused,
            batch: 0,
            loader: Loader::new(),
            services,
            wake,
        };
        match folder {
            Some(folder) => state.open_folder(&folder),
            None => {
                state.problem = Some(Problem::no_settings(
                    "couldn't find where EVE keeps its settings on this PC.",
                ));
            }
        }
        state.show_about_the_first_time();
        state
    }

    /// Opens the About page if it has never been shown, and records that it
    /// has been. If that can't be recorded it opens again next time, which
    /// is harmless; if it can't be told whether it was shown, it isn't, so
    /// a broken app folder never makes it open every time.
    fn show_about_the_first_time(&mut self) {
        let Some(file) = self.services.about_seen_file.clone() else {
            return;
        };
        if about_seen::seen(&file).unwrap_or(true) {
            return;
        }
        self.open_about();
        // Ignored on purpose: see above.
        let _ = about_seen::mark_seen(&file);
    }

    fn show_screen(&mut self, screen: Screen) {
        self.screen = screen;
        self.screens_opened += 1;
    }

    /// The files to list, as places in `rows`, in the order shown.
    pub fn visible_files(&self) -> Vec<usize> {
        let visible = visible_rows(
            &self.rows,
            self.filter,
            &self.search,
            self.sort,
            &self.names,
        );
        // Until the user sorts the list themselves, their main character
        // and account stay at the top.
        if self.mains_on_top {
            mains_first(&self.rows, visible, &self.names)
        } else {
            visible
        }
    }

    /// The place in `visible`, the files listed, of the row the keyboard is
    /// on: the selected file's, or the first when that isn't listed.
    pub fn keyboard_row(&self, visible: &[usize]) -> Option<usize> {
        let selected = self.selected_file.as_ref();
        let current = visible
            .iter()
            .position(|&row| Some(&self.rows[row].entry.path) == selected);
        list_keys::start(current, visible.len())
    }

    /// Moves the selection through `visible`, the files listed, from the
    /// keyboard. Returns the place in it of the file now selected.
    pub fn step_selection(&mut self, visible: &[usize], step: Step, page: usize) -> Option<usize> {
        let row = self.keyboard_row(visible)?;
        let next = list_keys::after(row, visible.len(), step, page)?;
        self.selected_file = Some(self.rows[visible[next]].entry.path.clone());
        Some(next)
    }

    /// Space in the list: selects the row the keyboard is on. Returns its
    /// place in `visible`.
    pub fn select_keyboard_row(&mut self, visible: &[usize]) -> Option<usize> {
        let row = self.keyboard_row(visible)?;
        self.selected_file = Some(self.rows[visible[row]].entry.path.clone());
        Some(row)
    }

    /// Opens the About page, about the profile the file list shows.
    pub fn open_about(&mut self) {
        let profile = self.selected_profile.and_then(|index| {
            let label = profile_labels(&self.profiles).into_iter().nth(index)?;
            Some((self.profiles.get(index)?, label))
        });
        self.show_screen(Screen::About(AboutFlow::new(
            profile,
            self.services.clone(),
        )));
    }

    /// Looks for settings profiles at `folder` and shows the first one.
    pub fn open_folder(&mut self, folder: &Path) {
        self.folder_input = folder.display().to_string();
        self.profiles.clear();
        self.selected_profile = None;
        self.show_files(Vec::new());
        match locate_profiles(folder) {
            Ok(profiles) if profiles.is_empty() => {
                self.problem = Some(Problem::no_settings(&format!(
                    "there are no EVE settings in {}.",
                    folder.display()
                )));
            }
            Ok(profiles) => {
                self.problem = None;
                self.profiles = profiles;
                if let Some(index) = default_profile_index(&self.profiles) {
                    self.select_profile(index);
                }
            }
            // Says what to do, so it is shown as it is.
            Err(error @ DiscoveryError::BackupFolder) => {
                self.problem = Some(capitalise(&error.to_string()).into());
            }
            Err(error @ DiscoveryError::ReadFolder { .. }) => {
                self.problem = Some(Problem::no_settings(&format!("{error}.")));
            }
        }
    }

    /// Lists the files in a profile and starts checking them.
    pub fn select_profile(&mut self, index: usize) {
        let Some(profile) = self.profiles.get(index) else {
            return;
        };
        self.selected_profile = Some(index);
        match list_settings_files(&profile.path) {
            Ok(files) => {
                self.problem = None;
                self.show_files(
                    files
                        .into_iter()
                        .map(|entry| Row {
                            entry,
                            status: Status::Pending,
                        })
                        .collect(),
                );
            }
            Err(error) => {
                self.problem = Some(capitalise(&error.to_string()).into());
                self.show_files(Vec::new());
            }
        }
    }

    /// Opens the chosen profile's folder in the system's file manager.
    pub fn show_profile_folder(&mut self) {
        let Some(profile) = self
            .selected_profile
            .and_then(|index| self.profiles.get(index))
        else {
            return;
        };
        if let Err(error) = (self.services.show_folder)(&profile.path) {
            self.problem = Some(capitalise(&format!("couldn't open the folder: {error}.")).into());
        }
    }

    /// Whether there is anything to look through again: a profile, or a
    /// folder that held no settings the last time.
    pub fn can_rescan(&self) -> bool {
        self.selected_profile.is_some() || !self.folder_input.trim().is_empty()
    }

    /// Lists the current profile's files again. With no profile, looks for
    /// one again in the folder shown, as "Open" beside it does: EVE may have
    /// been started since.
    pub fn rescan(&mut self) {
        if let Some(index) = self.selected_profile {
            self.select_profile(index);
        } else if self.can_rescan() {
            let folder = PathBuf::from(self.folder_input.trim());
            self.open_folder(&folder);
        }
    }

    /// Shows `rows` and checks the files that need it. A file listed before
    /// with the same size and time of last change keeps the status it had,
    /// so a rescan only reads what is new or has changed. One that couldn't
    /// be read is tried again: that may have been for a moment only.
    fn show_files(&mut self, mut rows: Vec<Row>) {
        // Keep the selection across a rescan when the file is still there.
        if let Some(selected) = &self.selected_file {
            if !rows.iter().any(|row| &row.entry.path == selected) {
                self.selected_file = None;
            }
        }
        for row in &mut rows {
            if let Some(known) = self
                .rows
                .iter()
                .find(|old| old.entry == row.entry && !to_read_again(&old.status))
            {
                row.status = known.status.clone();
            }
        }
        let to_check = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.status == Status::Pending)
            .map(|(index, row)| (index, row.entry.path.clone()))
            .collect();
        self.rows = rows;
        let wake = Arc::clone(&self.wake);
        self.batch = self.loader.start(to_check, move || wake());
        self.start_name_lookup();
    }

    /// Whether the selected file's settings can be copied onto others.
    pub fn can_copy_selected(&self) -> bool {
        self.selected_row()
            .is_some_and(|row| matches!(row.status, Status::Readable(_)))
    }

    /// Opens the copy screens for the selected file.
    pub fn begin_copy(&mut self) {
        if !self.can_copy_selected() {
            return;
        }
        if let Some(row) = self.selected_row() {
            let flow = CopyFlow::new(
                &row.entry,
                &self.rows,
                &self.names,
                self.looking_up_names(),
                self.services.clone(),
                Arc::clone(&self.wake),
            );
            self.show_screen(Screen::Copy(Box::new(flow)));
        }
    }

    /// Opens the edit screen for the selected file.
    pub fn begin_edit(&mut self) {
        if !self.can_copy_selected() {
            return;
        }
        if let Some(row) = self.selected_row() {
            let name = display_name(&self.names, row.entry.kind, row.entry.id).map(str::to_owned);
            let flow = EditFlow::new(
                &row.entry,
                name,
                self.services.clone(),
                Arc::clone(&self.wake),
            );
            self.show_screen(Screen::Edit(flow));
            self.start_type_lookup();
        }
    }

    /// Whether the selected file is an account whose formations can be
    /// edited.
    pub fn can_edit_formations(&self) -> bool {
        self.can_copy_selected()
            && self
                .selected_row()
                .is_some_and(|row| row.entry.kind == FileKind::Account)
    }

    /// Opens the probe formation editor for the selected account.
    pub fn begin_formations(&mut self) {
        if !self.can_edit_formations() {
            return;
        }
        if let Some(row) = self.selected_row() {
            let name = display_name(&self.names, row.entry.kind, row.entry.id).map(str::to_owned);
            let flow = FormationFlow::new(
                &row.entry,
                name,
                self.services.clone(),
                Arc::clone(&self.wake),
            );
            self.show_screen(Screen::Formations(Box::new(flow)));
        }
    }

    /// Opens the tab order screen for the selected file.
    pub fn begin_tabs(&mut self) {
        if !self.can_copy_selected() {
            return;
        }
        if let Some(row) = self.selected_row() {
            let name = display_name(&self.names, row.entry.kind, row.entry.id).map(str::to_owned);
            let flow = TabFlow::new(
                &row.entry,
                name,
                self.services.clone(),
                Arc::clone(&self.wake),
            );
            self.show_screen(Screen::Tabs(flow));
        }
    }

    /// Whether a file is selected that a backup could be restored onto. A
    /// file that can't be used can be restored too: that is when it is most
    /// needed.
    pub fn can_restore_selected(&self) -> bool {
        self.selected_row()
            .is_some_and(|row| !matches!(row.status, Status::Pending))
    }

    /// Opens the restore screen for the selected file.
    pub fn begin_restore(&mut self) {
        if !self.can_restore_selected() {
            return;
        }
        if let Some(row) = self.selected_row() {
            let name = display_name(&self.names, row.entry.kind, row.entry.id).map(str::to_owned);
            let flow = RestoreFlow::new(
                &row.entry,
                name,
                self.services.clone(),
                Arc::clone(&self.wake),
            );
            self.show_screen(Screen::Restore(flow));
        }
    }

    /// What can be done to the selected file, in the order offered. "Mark
    /// as main" is not here: it is a tick box with its own question.
    pub fn file_choices(&self) -> Vec<FileChoice> {
        let Some(row) = self.selected_row() else {
            return Vec::new();
        };
        let kind = row.entry.kind;
        // A damaged file has one way forward: putting a backup back.
        let damaged = is_damaged(&row.status);
        let why_not = match row.status {
            Status::Pending => "Still checking this file.",
            Status::Unreadable(_) if damaged => {
                "This file can't be used. Restoring it from a backup may help."
            }
            Status::Unreadable(_) => "This file can't be used.",
            Status::Readable(_) => "",
        };
        let usable = self.can_copy_selected();
        let choice = |action, label, hover, enabled: bool| FileChoice {
            action,
            label,
            hover,
            enabled,
            why_not: if enabled { "" } else { why_not },
            primary: match action {
                RowAction::Copy => !damaged,
                RowAction::Restore => damaged,
                _ => false,
            },
        };
        let mut choices = vec![
            choice(
                RowAction::Copy,
                "Copy onto other files",
                "Choose which files, then review before anything changes",
                usable,
            ),
            choice(
                RowAction::Edit,
                "Edit settings",
                "Change individual settings in this file",
                usable,
            ),
            choice(
                RowAction::Tabs,
                tabs_button_label(kind),
                "Change the order the game shows these tabs in",
                usable,
            ),
        ];
        // Only accounts hold formations, so only they offer the editor.
        if self.can_edit_formations() {
            choices.push(choice(
                RowAction::Formations,
                "Edit probe formations",
                "Add, change and delete this account's custom probe formations",
                true,
            ));
        }
        choices.push(choice(
            RowAction::Restore,
            "Restore from a backup",
            "Put this file back the way one of its backups holds it",
            self.can_restore_selected(),
        ));
        choices
    }

    /// Does what was chosen from a row's right-click menu or the panel
    /// beside the list, to the selected file.
    pub fn act_on_selected(&mut self, action: RowAction) {
        // A button pressed while the label box still has the keyboard leaves
        // the file list before the box notices; keep what was typed.
        self.commit_label_draft();
        match action {
            RowAction::ToggleMain => self.toggle_main_selected(),
            RowAction::Copy => self.begin_copy(),
            RowAction::Edit => self.begin_edit(),
            RowAction::Tabs => self.begin_tabs(),
            RowAction::Formations => self.begin_formations(),
            RowAction::Restore => self.begin_restore(),
        }
    }

    /// Whether the screen showing is saving or copying.
    fn screen_busy(&self) -> bool {
        match &self.screen {
            Screen::Files => false,
            Screen::Copy(flow) => flow.busy(),
            Screen::Edit(flow) => flow.busy(),
            Screen::Formations(flow) => flow.busy(),
            Screen::Tabs(flow) => flow.busy(),
            Screen::Restore(flow) => flow.busy(),
            Screen::About(_) => false,
        }
    }

    /// Whether the screen showing holds changes that haven't been saved.
    fn screen_unsaved(&self) -> bool {
        match &self.screen {
            Screen::Edit(flow) => flow.is_dirty(),
            Screen::Formations(flow) => flow.is_dirty(),
            Screen::Tabs(flow) => flow.is_dirty(),
            Screen::Files | Screen::Copy(_) | Screen::Restore(_) | Screen::About(_) => false,
        }
    }

    /// The user asked to leave the screen, with its button or with Esc or
    /// the mouse's back button. Changes not saved are never lost without
    /// asking: the user is asked first.
    pub fn request_close(&mut self) {
        if self.screen_busy() {
            // Nothing leaves while a save or copy runs; asking would only
            // offer a choice that can't be acted on.
            return;
        }
        if self.screen_unsaved() {
            self.leave_prompt = Some(Leaving::Screen);
        } else {
            self.close_screen();
        }
    }

    /// Esc or the mouse's back button, on any screen but the file list.
    /// While the leave question is showing it means "stay"; on the copy
    /// screen's review it goes back to choosing files, as its "Back" button
    /// does; while files are being checked or copied it does nothing;
    /// otherwise it leaves the screen as the screen's own button would (on
    /// the file list there is nothing to leave).
    pub fn go_back(&mut self) {
        if self.leave_prompt.take().is_some() {
            return;
        }
        if self.busy_notice.take().is_some() {
            return;
        }
        match &mut self.screen {
            Screen::Copy(flow) => match flow.stage {
                Stage::Reviewing(_) => flow.back_to_picking(),
                Stage::Planning | Stage::Copying => {}
                Stage::Picking | Stage::Done(_) => self.request_close(),
            },
            _ => self.request_close(),
        }
    }

    /// The user chose to save the changes and then leave. They only leave if
    /// the save works; otherwise the screen stays, with the changes still on
    /// it and why they weren't saved.
    pub fn save_and_leave(&mut self) {
        let Some(leaving) = self.leave_prompt.take() else {
            return;
        };
        match &mut self.screen {
            Screen::Edit(flow) => flow.save(),
            Screen::Formations(flow) => flow.save(),
            Screen::Tabs(flow) => flow.save(),
            Screen::Files | Screen::Copy(_) | Screen::Restore(_) | Screen::About(_) => {}
        }
        // A save that couldn't start (a formation that isn't valid, or EVE
        // still to be vouched for) has its reason on the screen already.
        self.leave_once_saved = self.screen_busy().then_some(leaving);
    }

    /// Leaves, as the user chose to, once the save they are waiting for has
    /// worked.
    fn finish_save_and_leave(&mut self) {
        if self.screen_busy() {
            return;
        }
        let Some(leaving) = self.leave_once_saved.take() else {
            return;
        };
        let saved = match &self.screen {
            Screen::Edit(flow) => flow.saving.saved_to.is_some(),
            Screen::Formations(flow) => flow.saving.saved_to.is_some(),
            Screen::Tabs(flow) => flow.saving.saved_to.is_some(),
            Screen::Files | Screen::Copy(_) | Screen::Restore(_) | Screen::About(_) => false,
        };
        if !saved || self.screen_unsaved() {
            return;
        }
        // Nothing is being waited for any more.
        self.busy_notice = None;
        match leaving {
            Leaving::Screen => self.close_screen(),
            Leaving::Window => self.close_window = true,
        }
    }

    /// Whether to say that EVE is running. Only a hint: each copy, save and
    /// restore checks for itself.
    pub fn eve_seems_to_run(&self) -> bool {
        self.eve_watch.as_ref().is_some_and(EveWatch::running)
    }

    /// Notes how much attention the window has. When the user comes back to
    /// it, what they did elsewhere may have changed the file on the screen.
    pub fn set_attention(&mut self, attention: Attention) {
        if let Some(watch) = &self.eve_watch {
            watch.set_attention(attention);
        }
        let back = attention == Attention::Focused && self.attention != Attention::Focused;
        self.attention = attention;
        if back {
            self.recheck_file();
        }
    }

    /// EVE writes its settings as it closes, so once it has the file on the
    /// screen may have changed.
    fn notice_eve_closing(&mut self) {
        let runs = self.eve_seems_to_run();
        if self.eve_ran && !runs {
            self.recheck_file();
        }
        self.eve_ran = runs;
    }

    /// Has the restore screen look whether its file changed. The other
    /// screens compare the file only when they write.
    fn recheck_file(&mut self) {
        if let Screen::Restore(flow) = &mut self.screen {
            flow.recheck();
        }
    }

    /// The user chose to leave and lose the changes not saved.
    pub fn confirm_leave(&mut self) {
        match self.leave_prompt.take() {
            Some(Leaving::Screen) => self.close_screen(),
            Some(Leaving::Window) => self.close_window = true,
            None => {}
        }
    }

    /// The user chose to stay on the screen.
    pub fn cancel_leave(&mut self) {
        self.leave_prompt = None;
    }

    /// The window's close button (or Alt+F4) was pressed. Returns whether
    /// the window may close now. It may not while files are being written:
    /// the user is told to wait, since stopping a copy partway would leave
    /// some files copied onto and others not. With changes not saved the
    /// user is asked first, as when leaving a screen. A copy screen's
    /// choice of what to copy is remembered, as on leaving the screen.
    pub fn window_close_requested(&mut self) -> bool {
        // A label still being typed is kept, whether or not the window
        // closes now.
        self.commit_label_draft();
        if self.close_window {
            return true;
        }
        if let Some(work) = self.work_under_way() {
            self.leave_prompt = None;
            self.busy_notice = Some(format!(
                "Clone Bay is still {work}. Wait for it to finish, then close it."
            ));
            return false;
        }
        if self.screen_unsaved() {
            self.leave_prompt = Some(Leaving::Window);
            return false;
        }
        if let Screen::Copy(flow) = &mut self.screen {
            flow.remember_choice();
        }
        true
    }

    /// Installs the downloaded version and closes the window so it can
    /// take over. It goes through the same rules as closing the window:
    /// nothing is lost without asking, and no save or copy is cut short.
    pub fn restart_for_update(&mut self) {
        if !self.window_close_requested() {
            return;
        }
        if self.update.as_mut().is_some_and(UpdateFlow::install) {
            self.close_window = true;
        }
    }

    /// What the screen is busy doing, in words, if it is.
    fn work_under_way(&self) -> Option<&'static str> {
        if !self.screen_busy() {
            return None;
        }
        Some(match &self.screen {
            Screen::Copy(flow) if matches!(flow.stage, Stage::Planning) => "checking the files",
            Screen::Copy(_) => "copying",
            Screen::Restore(_) => "restoring the file",
            _ => "saving",
        })
    }

    /// The user has read why the window didn't close.
    pub fn dismiss_busy_notice(&mut self) {
        self.busy_notice = None;
    }

    /// Goes back to the file list. Does nothing while the screen is saving
    /// or copying. If files were changed the list is refreshed, which reads
    /// only the files that changed.
    pub fn close_screen(&mut self) {
        let (busy, changed) = match &self.screen {
            Screen::Files => return,
            Screen::Copy(flow) => (flow.busy(), flow.changed_files()),
            Screen::Edit(flow) => (flow.busy(), flow.changed_file()),
            Screen::Formations(flow) => (flow.busy(), flow.changed_file()),
            Screen::Tabs(flow) => (flow.busy(), flow.changed_file()),
            Screen::Restore(flow) => (flow.busy(), flow.changed_file()),
            Screen::About(_) => (false, false),
        };
        if busy {
            return;
        }
        self.leave_prompt = None;
        let mut go_on_with = None;
        let choice_problem = match &mut self.screen {
            Screen::Copy(flow) => {
                flow.remember_choice();
                go_on_with = flow.go_on_with;
                flow.choice_problem.take()
            }
            _ => None,
        };
        self.screen = Screen::Files;
        if let Some(kind) = go_on_with {
            // The user picks the file to copy from next. Which account a
            // character belongs to isn't known, so none is picked for them.
            self.filter = KindFilter::only(kind);
            self.search.clear();
            self.selected_file = None;
        }
        if changed {
            // Sizes, times and contents may all be different now.
            self.rescan();
        }
        if let Some(problem) = choice_problem {
            self.problem = Some(format!("{}.", capitalise(&problem)).into());
        }
    }

    #[cfg(test)]
    pub fn about(&self) -> Option<&AboutFlow> {
        match &self.screen {
            Screen::About(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn copy(&self) -> Option<&CopyFlow> {
        match &self.screen {
            Screen::Copy(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn copy_mut(&mut self) -> Option<&mut CopyFlow> {
        match &mut self.screen {
            Screen::Copy(flow) => Some(flow),
            _ => None,
        }
    }

    pub fn edit(&self) -> Option<&EditFlow> {
        match &self.screen {
            Screen::Edit(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn edit_mut(&mut self) -> Option<&mut EditFlow> {
        match &mut self.screen {
            Screen::Edit(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn formations(&self) -> Option<&FormationFlow> {
        match &self.screen {
            Screen::Formations(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn formations_mut(&mut self) -> Option<&mut FormationFlow> {
        match &mut self.screen {
            Screen::Formations(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn restore(&self) -> Option<&RestoreFlow> {
        match &self.screen {
            Screen::Restore(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn tabs(&self) -> Option<&TabFlow> {
        match &self.screen {
            Screen::Tabs(flow) => Some(flow),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn tabs_mut(&mut self) -> Option<&mut TabFlow> {
        match &mut self.screen {
            Screen::Tabs(flow) => Some(flow),
            _ => None,
        }
    }

    /// Applies results that background threads have finished.
    pub fn receive(&mut self) {
        let ready = self.update.as_mut().is_some_and(UpdateFlow::receive);
        // The user clicked Update and stayed on the file list: restart at
        // once. Anywhere else the notice waits for them there.
        if ready && matches!(self.screen, Screen::Files) {
            self.restart_for_update();
        }
        self.notice_eve_closing();
        match &mut self.screen {
            Screen::Files | Screen::About(_) => {}
            Screen::Copy(flow) => flow.poll(),
            Screen::Edit(flow) => flow.poll(),
            Screen::Formations(flow) => flow.poll(),
            Screen::Tabs(flow) => flow.poll(),
            Screen::Restore(flow) => flow.poll(),
        }
        self.finish_save_and_leave();
        self.receive_names();
        self.receive_types();
        for inspected in self.loader.drain(self.batch) {
            if let Some(row) = self.rows.get_mut(inspected.index) {
                row.status = match inspected.result {
                    Ok(summary) => Status::Readable(summary),
                    Err(error) => Status::Unreadable(error),
                };
            }
        }
    }

    pub fn selected_row(&self) -> Option<&Row> {
        let selected = self.selected_file.as_ref()?;
        self.rows.iter().find(|row| &row.entry.path == selected)
    }
}

/// Whether a rescan has to read a file with this status even though its size
/// and time are what they were.
fn to_read_again(status: &Status) -> bool {
    matches!(
        status,
        Status::Pending | Status::Unreadable(InspectError::Read(_))
    )
}

/// A sample settings folder for tests in this crate.
#[cfg(test)]
pub mod test_support {
    use std::fs;
    use std::sync::Arc;

    use super::Wake;

    pub fn quiet() -> Wake {
        Arc::new(|| {})
    }

    /// A state that touches nothing real: no name service, nothing saved.
    pub fn state(folder: Option<std::path::PathBuf>) -> super::State {
        super::State::with_services(folder, quiet(), crate::services::Services::for_tests())
    }

    /// A small valid settings file: a version 1 stream holding `{"ui": {}}`.
    pub const SMALL_SETTINGS: [u8; 10] = [0x7D, 1, 22, 1, 22, 0, 19, 2, b'u', b'i'];

    /// One install with two profiles. `Default` holds a good account file
    /// (11), a damaged character file (22) and an unrelated file; `alt`
    /// holds one good character file (33).
    pub fn eve_root() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("c_eve_tq_tranquility");
        for profile in ["settings_Default", "settings_alt"] {
            fs::create_dir_all(live.join(profile)).unwrap();
        }
        let default = live.join("settings_Default");
        fs::write(default.join("core_user_11.dat"), SMALL_SETTINGS).unwrap();
        fs::write(default.join("core_char_22.dat"), b"damaged").unwrap();
        fs::write(default.join("prefs.ini"), b"").unwrap();
        let alt = live.join("settings_alt");
        fs::write(alt.join("core_char_33.dat"), SMALL_SETTINGS).unwrap();
        root
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, Instant};

    use clone_bay_core::platform::EveStatus;

    use super::names::{LOOKING_UP, NAMES_LOST, TYPES_LOST};
    use super::test_support::{eve_root, quiet, state, SMALL_SETTINGS};
    use super::*;

    #[test]
    fn a_name_lookup_that_stops_without_a_word_is_reported_and_not_waited_for() {
        let mut state = state(None);
        state.names_task = Some(crate::background::lost());
        assert_eq!(state.names_note().map(|note| note.text), Some(LOOKING_UP));
        state.receive();
        assert!(state.names_task.is_none());
        let note = state.names_note().unwrap();
        assert_eq!(note.text, "Couldn't look up character names");
        assert_eq!(note.detail.as_deref(), Some(NAMES_LOST));

        state.names_problem = None;
        state.types_task = Some(crate::background::lost());
        state.receive();
        assert!(state.types_task.is_none());
        let note = state.names_note().unwrap();
        assert_eq!(note.text, "Couldn't look up ship names");
        assert_eq!(note.detail.as_deref(), Some(TYPES_LOST));
    }

    fn settle(state: &mut State) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while state.rows.iter().any(|row| row.status == Status::Pending) {
            assert!(Instant::now() < deadline, "timed out waiting for files");
            state.receive();
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_restore_needs_a_selected_file_that_has_been_checked() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        assert!(!state.can_restore_selected());
        state.selected_file = Some(state.rows[0].entry.path.clone());
        assert!(!state.can_restore_selected());
        settle(&mut state);
        assert!(state.can_restore_selected());
    }

    /// A state with the restore screen open on account 11, and what looking
    /// for EVE says.
    fn restoring(root: &std::path::Path) -> (State, Arc<Mutex<EveStatus>>) {
        let eve = Arc::new(Mutex::new(EveStatus::NotRunning));
        let says = Arc::clone(&eve);
        let services = Services {
            eve_hint: Some(crate::services::EveHint {
                status: Arc::new(move || *says.lock().unwrap()),
                every: Duration::from_millis(5),
                every_in_background: Duration::from_millis(5),
            }),
            ..Services::for_tests()
        };
        let mut state = State::with_services(Some(root.to_path_buf()), quiet(), services.clone());
        let account = state.rows.iter().find(|row| row.entry.id == 11).unwrap();
        let flow = RestoreFlow::new(&account.entry, None, services, quiet());
        state.show_screen(Screen::Restore(flow));
        (state, eve)
    }

    /// Whether the restore screen was told to look at its file again. Waits
    /// for that look to finish, so the next question starts afresh.
    fn rechecked(state: &mut State) -> bool {
        let Screen::Restore(flow) = &mut state.screen else {
            panic!("the restore screen should be open");
        };
        let told = flow.rechecking();
        let deadline = Instant::now() + Duration::from_secs(30);
        while flow.rechecking() {
            assert!(Instant::now() < deadline, "timed out waiting for the look");
            thread::sleep(Duration::from_millis(1));
            flow.poll();
        }
        told
    }

    #[test]
    fn only_coming_back_to_the_window_looks_at_the_file_again() {
        use Attention::{Background, Focused, Minimised};
        let root = eve_root();
        let (mut state, _eve) = restoring(root.path());
        // Each is reported on every frame, so the same one comes repeatedly.
        for (attention, looks) in [
            (Focused, false),
            (Background, false),
            (Background, false),
            (Focused, true),
            (Focused, false),
            (Minimised, false),
            (Minimised, false),
            (Background, false),
            (Minimised, false),
            (Focused, true),
        ] {
            let before = state.attention;
            state.set_attention(attention);
            assert_eq!(
                rechecked(&mut state),
                looks,
                "from {before:?} to {attention:?}"
            );
        }
    }

    #[test]
    fn only_eve_closing_looks_at_the_file_again() {
        let root = eve_root();
        let (mut state, eve) = restoring(root.path());
        let eve_is = |state: &State, status: EveStatus| {
            *eve.lock().unwrap() = status;
            let deadline = Instant::now() + Duration::from_secs(30);
            while state.eve_seems_to_run() != (status == EveStatus::Running) {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for {status:?}"
                );
                thread::sleep(Duration::from_millis(1));
            }
        };
        for (status, looks) in [
            (EveStatus::NotRunning, false),
            (EveStatus::Running, false),
            (EveStatus::NotRunning, true),
            (EveStatus::Running, false),
            (EveStatus::NotRunning, true),
        ] {
            eve_is(&state, status);
            state.notice_eve_closing();
            assert_eq!(rechecked(&mut state), looks, "{status:?}");
            // On the next frame nothing is new.
            state.notice_eve_closing();
            assert!(!rechecked(&mut state), "{status:?} again");
        }
    }

    fn offered(state: &State) -> Vec<(&'static str, bool)> {
        state
            .file_choices()
            .iter()
            .map(|choice| (choice.label, choice.enabled))
            .collect()
    }

    #[test]
    fn what_can_be_done_depends_on_the_file() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        // Nothing selected, nothing offered.
        assert!(state.file_choices().is_empty());
        // Not checked yet: nothing can be done, and each says why.
        state.selected_file = Some(state.rows[1].entry.path.clone());
        assert!(offered(&state).iter().all(|(_, enabled)| !enabled));
        assert!(state
            .file_choices()
            .iter()
            .all(|choice| choice.why_not == "Still checking this file."));
        settle(&mut state);
        assert!(state
            .file_choices()
            .iter()
            .all(|choice| choice.why_not.is_empty()));

        // A good account: everything, the copy first and filled.
        assert_eq!(
            offered(&state),
            [
                ("Copy onto other files", true),
                ("Edit settings", true),
                ("Order overview tabs", true),
                ("Edit probe formations", true),
                ("Restore from a backup", true),
            ]
        );
        let primary = |state: &State| -> Vec<RowAction> {
            let choices = state.file_choices();
            let primary = choices.iter().filter(|choice| choice.primary);
            primary.map(|choice| choice.action).collect()
        };
        assert_eq!(primary(&state), [RowAction::Copy]);
        assert!(state
            .file_choices()
            .iter()
            .all(|choice| !choice.hover.is_empty()));

        // A damaged character: chat tabs, no formations, only a restore.
        state.selected_file = Some(state.rows[0].entry.path.clone());
        assert_eq!(
            offered(&state),
            [
                ("Copy onto other files", false),
                ("Edit settings", false),
                ("Order chat tabs", false),
                ("Restore from a backup", true),
            ]
        );
        let reasons: Vec<_> = state
            .file_choices()
            .iter()
            .map(|choice| choice.why_not)
            .collect();
        let cant = "This file can't be used. Restoring it from a backup may help.";
        assert_eq!(reasons, [cant, cant, cant, ""]);
        assert_eq!(primary(&state), [RowAction::Restore]);

        // Files that a backup can't be put back onto don't point there.
        for error in [
            InspectError::TooLarge,
            InspectError::Read("in use".to_owned()),
        ] {
            state.rows[0].status = Status::Unreadable(error);
            assert_eq!(primary(&state), [RowAction::Copy]);
            assert_eq!(state.file_choices()[0].why_not, "This file can't be used.");
        }
    }

    #[test]
    fn closing_while_files_are_checked_waits_and_says_so() {
        let root = eve_root();
        let profile = root.path().join("c_eve_tq_tranquility/settings_Default");
        fs::write(profile.join("core_user_12.dat"), SMALL_SETTINGS).unwrap();
        let mut state = state(Some(root.path().to_path_buf()));
        settle(&mut state);
        let source = state.rows.iter().find(|row| row.entry.id == 11).unwrap();
        state.selected_file = Some(source.entry.path.clone());
        state.begin_copy();
        let Screen::Copy(flow) = &mut state.screen else {
            panic!("the copy screen should be open");
        };
        flow.tick_visible(true);
        flow.start_plan();
        // The check runs in the background; until its result is taken in,
        // the copy screen is checking files.
        assert!(matches!(flow.stage, Stage::Planning));
        assert!(!state.window_close_requested());
        assert_eq!(
            state.busy_notice.as_deref(),
            Some("Clone Bay is still checking the files. Wait for it to finish, then close it.")
        );
        // Esc puts the notice away; the check carries on.
        state.go_back();
        assert_eq!(state.busy_notice, None);
        assert!(
            matches!(&state.screen, Screen::Copy(flow) if matches!(flow.stage, Stage::Planning))
        );
    }

    #[test]
    fn going_back_on_the_file_list_does_nothing() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        settle(&mut state);
        state.go_back();
        assert!(matches!(state.screen, Screen::Files));
        assert_eq!(state.leave_prompt, None);
    }

    fn ids(state: &State) -> Vec<u64> {
        state.rows.iter().map(|row| row.entry.id).collect()
    }

    #[test]
    fn opens_the_default_profile_and_checks_every_file() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        assert_eq!(state.problem, None);
        assert_eq!(state.profiles.len(), 2);
        let selected = &state.profiles[state.selected_profile.unwrap()];
        assert_eq!(selected.name, "Default");
        assert_eq!(ids(&state), [22, 11]);
        assert!(state.rows.iter().all(|row| row.status == Status::Pending));

        settle(&mut state);
        assert!(matches!(state.rows[0].status, Status::Unreadable(_)));
        assert!(matches!(state.rows[1].status, Status::Readable(_)));
    }

    #[test]
    fn switching_profile_replaces_the_list() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        let alt = state.profiles.iter().position(|p| p.name == "alt").unwrap();
        state.select_profile(alt);
        assert_eq!(state.selected_profile, Some(alt));
        assert_eq!(ids(&state), [33]);
        settle(&mut state);
        assert!(matches!(state.rows[0].status, Status::Readable(_)));
    }

    #[test]
    fn selecting_a_profile_that_does_not_exist_changes_nothing() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        let before = state.selected_profile;
        state.select_profile(99);
        assert_eq!(state.selected_profile, before);
        assert_eq!(ids(&state), [22, 11]);
    }

    #[test]
    fn rescan_picks_up_new_files_and_keeps_the_selection() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        let chosen = state.rows[1].entry.path.clone();
        state.selected_file = Some(chosen.clone());
        let folder = chosen.parent().unwrap();
        fs::write(folder.join("core_user_44.dat"), SMALL_SETTINGS).unwrap();

        state.rescan();
        assert_eq!(ids(&state), [22, 11, 44]);
        assert_eq!(state.selected_file, Some(chosen.clone()));
        assert_eq!(state.selected_row().unwrap().entry.id, 11);

        fs::remove_file(&chosen).unwrap();
        state.rescan();
        assert_eq!(state.selected_file, None);
        assert!(state.selected_row().is_none());
    }

    #[test]
    fn a_rescan_reads_only_the_files_that_changed() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        settle(&mut state);
        let before = state.rows.clone();

        // Nothing changed: every file keeps what was found, with no reading.
        state.rescan();
        assert_eq!(state.rows, before);

        // One file changed: only it is read again.
        let account = state.rows[1].entry.path.clone();
        fs::write(&account, b"now damaged, and a different size").unwrap();
        state.rescan();
        assert_eq!(state.rows[0], before[0]);
        assert_eq!(state.rows[1].status, Status::Pending);
        settle(&mut state);
        assert!(matches!(state.rows[1].status, Status::Unreadable(_)));
    }

    #[test]
    fn files_still_waiting_when_the_list_is_rescanned_are_still_checked() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        // Straight away, before the first check has reported anything.
        state.rescan();
        settle(&mut state);
        assert!(matches!(state.rows[0].status, Status::Unreadable(_)));
        assert!(matches!(state.rows[1].status, Status::Readable(_)));
    }

    #[test]
    fn a_rescan_tries_a_file_that_couldnt_be_read_again() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        settle(&mut state);
        // As when another program had it open for a moment.
        state.rows[1].status = Status::Unreadable(InspectError::Read("in use".to_owned()));
        let damaged = state.rows[0].status.clone();
        assert!(matches!(damaged, Status::Unreadable(_)));
        state.rescan();
        assert_eq!(state.rows[1].status, Status::Pending);
        // What the damaged one holds is the same, so it isn't read again.
        assert_eq!(state.rows[0].status, damaged);
        settle(&mut state);
        assert!(matches!(state.rows[1].status, Status::Readable(_)));
    }

    #[test]
    fn a_folder_without_settings_is_explained() {
        let empty = tempfile::tempdir().unwrap();
        let state = state(Some(empty.path().to_path_buf()));
        assert!(state.profiles.is_empty());
        assert!(state.rows.is_empty());
        let problem = state.problem.unwrap();
        assert_eq!(problem.text, NO_SETTINGS);
        // Where it looked, and why that wasn't it, is in the tooltip.
        let detail = problem.detail.unwrap();
        assert!(
            detail.starts_with("There are no EVE settings in "),
            "{detail}"
        );
    }

    #[test]
    fn a_missing_folder_is_explained() {
        let empty = tempfile::tempdir().unwrap();
        let state = state(Some(empty.path().join("nope")));
        let problem = state.problem.unwrap();
        // The system's own words are only in the tooltip.
        assert_eq!(problem.text, NO_SETTINGS);
        let detail = problem.detail.unwrap();
        assert!(detail.starts_with("Can't read the folder "), "{detail}");
    }

    #[test]
    fn starting_with_no_folder_asks_for_one() {
        let state = state(None);
        let problem = state.problem.unwrap();
        assert!(problem.text.contains("choose the folder yourself"));
        assert!(problem.detail.unwrap().starts_with("Couldn't find where"));
        assert!(state.profiles.is_empty());
    }

    #[test]
    fn opening_another_folder_clears_the_old_one() {
        let root = eve_root();
        let mut state = state(Some(root.path().to_path_buf()));
        let empty = tempfile::tempdir().unwrap();
        state.open_folder(empty.path());
        assert!(state.profiles.is_empty());
        assert_eq!(state.selected_profile, None);
        assert!(state.rows.is_empty());
        assert_eq!(state.folder_input, empty.path().display().to_string());
    }

    #[test]
    fn capitalise_handles_empty_and_non_ascii_text() {
        assert_eq!(capitalise(""), "");
        assert_eq!(capitalise("can't"), "Can't");
        assert_eq!(capitalise("école"), "École");
    }
}
