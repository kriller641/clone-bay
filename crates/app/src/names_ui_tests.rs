//! Tests of character names and account labels in the real UI, off-screen.
//! The name service is always a stand-in; nothing here uses the network.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use clone_bay_core::names::{Answer, LookupError, NameSource};
use eframe::egui;
use egui_kittest::kittest::Queryable;

use crate::app::test_support::{click, harness_with, settle, shows, wait_until, Ui};
use crate::list_model::SortColumn;
use crate::services::test_support::{EveGate, FakeNames};
use crate::services::Services;
use crate::state::test_support::SMALL_SETTINGS;

/// Characters 101 and 102, a character nobody has heard of (103), and
/// account 5.
fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "core_char_101.dat",
        "core_char_102.dat",
        "core_char_103.dat",
        "core_user_5.dat",
    ] {
        fs::write(dir.path().join(name), SMALL_SETTINGS).unwrap();
    }
    dir
}

fn known() -> Arc<FakeNames> {
    FakeNames::knowing(&[(101, "Ann Able"), (102, "bob Baker")])
}

fn open(dir: &Path, names: &Arc<FakeNames>, names_file: Option<&Path>) -> Ui {
    let services = Services {
        name_source: Arc::clone(names) as _,
        names_file: names_file.map(Path::to_path_buf),
        ..Services::for_tests()
    };
    let mut ui = harness_with(dir, services);
    wait_until(&mut ui, |app| {
        app.state.names_note().map(|note| note.text) != Some("Looking up character names…")
    });
    ui
}

#[test]
fn character_names_are_looked_up_once_and_shown() {
    let dir = profile();
    let names = known();
    let ui = open(dir.path(), &names, None);
    ui.get_by_label("Ann Able");
    ui.get_by_label("bob Baker");
    ui.get_by_label("no label");
    assert_eq!(ui.state().state.names_note(), None);
    // One request, for the characters only: account IDs can't be looked up.
    assert_eq!(*names.requests.lock().unwrap(), [vec![101, 102, 103]]);
}

#[test]
fn a_character_nobody_knows_is_not_asked_about_again() {
    let dir = profile();
    let names = known();
    let mut ui = open(dir.path(), &names, None);
    click(&mut ui, "Rescan");
    wait_until(&mut ui, |app| app.state.names_note().is_none());
    assert_eq!(names.request_count(), 1);
}

#[test]
fn names_are_remembered_between_runs() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("clone-bay").join("names.tsv");
    drop(open(dir.path(), &known(), Some(&file)));
    assert!(file.is_file(), "names were not saved");

    // A second run with no connection still shows them, without asking.
    let offline = FakeNames::offline();
    let ui = open(dir.path(), &offline, Some(&file));
    ui.get_by_label("Ann Able");
    ui.get_by_label("bob Baker");
    assert_eq!(offline.request_count(), 0);
    assert_eq!(ui.state().state.names_note(), None);
}

#[test]
fn without_a_connection_the_list_still_works_and_says_why_names_are_missing() {
    let dir = profile();
    let offline = FakeNames::offline();
    let mut ui = open(dir.path(), &offline, None);
    // In plain words; the technical reason is in the tooltip.
    let reason = "Couldn't reach EVE's name service (offline)";
    let at = ui
        .get_by_label("Couldn't look up character names")
        .rect()
        .center();
    assert!(!shows(&ui, reason));
    ui.hover_at(at);
    wait_until(&mut ui, |_| true);
    ui.run_steps(60);
    ui.get_by_label(reason);
    ui.get_by_label("101");
    assert!(!shows(&ui, "Ann Able"));
    // It tries again the next time the files are listed.
    click(&mut ui, "Rescan");
    wait_until(&mut ui, |app| {
        app.state.names_note().map(|note| note.text) != Some("Looking up character names…")
    });
    assert_eq!(offline.request_count(), 2);
}

#[test]
fn searching_and_sorting_work_on_names() {
    let dir = profile();
    let mut ui = open(dir.path(), &known(), None);
    ui.state_mut().state.search = "BAKER".to_owned();
    settle(&mut ui);
    ui.get_by_label("bob Baker");
    assert!(!shows(&ui, "Ann Able"));
    assert!(!shows(&ui, "103"));

    ui.state_mut().state.search.clear();
    settle(&mut ui);
    click(&mut ui, "Name");
    let sort = ui.state().state.sort;
    assert_eq!((sort.column, sort.descending), (SortColumn::Name, false));
}

#[test]
fn an_account_can_be_given_a_label_which_is_saved() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));

    // Only accounts have a label to edit.
    click(&mut ui, "101");
    assert!(!shows(&ui, "Label"));
    click(&mut ui, "5");
    ui.get_by_label("Label");

    let state = &mut ui.state_mut().state;
    *state.label_draft(5) = "Main account ".to_owned();
    state.commit_label_draft();
    settle(&mut ui);
    // Shown trimmed in the list and as the heading beside it, and no longer
    // "no label".
    assert_eq!(ui.query_all_by_label("Main account").count(), 2);
    assert!(!shows(&ui, "no label"));
    // Once saved, the box shows the label as it was stored.
    assert_eq!(ui.state_mut().state.label_draft(5), "Main account");

    drop(ui);
    let ui = open(dir.path(), &FakeNames::offline(), Some(&file));
    ui.get_by_label("Main account");
}

/// The ID of account `id`'s label box.
fn label_box(id: u64) -> egui::Id {
    egui::Id::new(("account label", id))
}

/// Puts the keyboard in account `id`'s label box and types `text` one
/// letter a frame, as a person would.
fn type_label(ui: &mut Ui, id: u64, text: &str) {
    ui.ctx
        .memory_mut(|memory| memory.request_focus(label_box(id)));
    ui.step();
    for letter in text.chars() {
        ui.event(egui::Event::Text(letter.to_string()));
        ui.step();
        assert!(
            ui.ctx.memory(|memory| memory.has_focus(label_box(id))),
            "the box lost the keyboard after {letter:?}"
        );
    }
}

fn saved_label(file: &Path, id: u64) -> Option<String> {
    clone_bay_core::names::NameBook::load(file)
        .unwrap()
        .account_label(id)
        .map(str::to_owned)
}

#[test]
fn a_label_is_typed_letter_by_letter_and_saved_when_finished_with_enter() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));
    click(&mut ui, "5");
    type_label(&mut ui, 5, "Main");
    // Nothing is saved while typing.
    assert_eq!(saved_label(&file, 5), None);
    ui.key_press(egui::Key::Enter);
    settle(&mut ui);
    assert_eq!(saved_label(&file, 5).as_deref(), Some("Main"));
    assert_eq!(ui.query_all_by_label("Main").count(), 2);
}

#[test]
fn a_label_is_saved_when_another_file_is_picked_and_esc_cancels() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));
    click(&mut ui, "5");
    type_label(&mut ui, 5, "Alt");
    click(&mut ui, "101");
    assert_eq!(saved_label(&file, 5).as_deref(), Some("Alt"));

    click(&mut ui, "Alt");
    type_label(&mut ui, 5, "ered");
    ui.key_press(egui::Key::Escape);
    settle(&mut ui);
    assert_eq!(saved_label(&file, 5).as_deref(), Some("Alt"));
    assert_eq!(ui.state_mut().state.label_draft(5), "Alt");
}

#[test]
fn a_label_with_extra_spaces_is_saved_once_and_shown_as_stored() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));
    let state = &mut ui.state_mut().state;
    *state.label_draft(5) = "Main  acct".to_owned();
    state.commit_label_draft();
    assert_eq!(saved_label(&file, 5).as_deref(), Some("Main acct"));
    assert_eq!(state.label_draft(5), "Main acct");
    // Nothing new to say, so nothing is written: the file isn't made again.
    fs::remove_file(&file).unwrap();
    *state.label_draft(5) = "Main  acct".to_owned();
    state.commit_label_draft();
    state.commit_label_draft();
    assert!(!file.exists());
}

#[test]
fn a_label_still_being_typed_is_kept_when_a_screen_is_opened_from_the_panel() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));
    click(&mut ui, "5");
    type_label(&mut ui, 5, "Hauler");
    click(&mut ui, "Copy onto other files");
    assert!(ui.state().state.copy().is_some());
    assert_eq!(saved_label(&file, 5).as_deref(), Some("Hauler"));
}

#[test]
fn an_account_without_a_label_is_asked_for_one_above_the_buttons() {
    let dir = profile();
    let mut ui = open(dir.path(), &known(), None);
    click(&mut ui, "5");
    let hint = "Add a label below to tell it apart.";
    ui.get_by_label(hint);
    let places = |ui: &Ui| {
        ["Account label", "Mark as main", "Copy onto other files"]
            .map(|label| ui.get_by_label(label).rect())
    };
    let before = places(&ui);
    assert!(before[0].bottom() < before[2].top(), "{before:?}");

    // Once there is one the hint goes, and nothing has moved.
    type_label(&mut ui, 5, "Hauler");
    ui.key_press(egui::Key::Enter);
    settle(&mut ui);
    assert!(!shows(&ui, hint));
    assert_eq!(places(&ui), before);

    // A character's name is looked up, so nothing is asked for.
    click(&mut ui, "101");
    assert!(!shows(&ui, hint) && !shows(&ui, "Account label"));
}

#[test]
fn a_character_without_a_name_says_whether_it_is_still_being_looked_up() {
    let dir = profile();
    let names = Arc::new(SlowNames::default());
    let services = Services {
        name_source: Arc::clone(&names) as Arc<dyn NameSource + Send + Sync>,
        ..Services::for_tests()
    };
    let mut ui = harness_with(dir.path(), services);
    assert_eq!(ui.query_all_by_label("looking up…").count(), 3);
    assert!(!shows(&ui, "name unknown"));
    // The copy screen, opened meanwhile, says the same of the other two.
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    assert_eq!(ui.query_all_by_label("looking up…").count(), 2);

    // Only one of them turns out to have a name.
    names.0.open();
    wait_until(&mut ui, |app| !app.state.looking_up_names());
    assert_eq!(ui.query_all_by_label("looking up…").count(), 0);
    ui.get_by_label("bob Baker");
    ui.get_by_label("name unknown");
    click(&mut ui, "Back to the file list");
    assert_eq!(ui.query_all_by_label("name unknown").count(), 2);
    ui.get_by_label("bob Baker");
}

/// A name service that answers, knowing only 102, once its gate is opened.
#[derive(Default)]
struct SlowNames(EveGate);

impl NameSource for SlowNames {
    fn resolve(&self, ids: &[u64]) -> Result<Answer, LookupError> {
        (self.0.eve_status())();
        FakeNames::knowing(&[(102, "bob Baker")]).resolve(ids)
    }
}

#[test]
fn the_name_column_is_given_the_room_the_others_leave() {
    let dir = profile();
    let mut ui = open(dir.path(), &known(), None);
    let long = "A label that is much longer than the hundred and ninety points it once had";
    let state = &mut ui.state_mut().state;
    *state.label_draft(5) = long.to_owned();
    state.commit_label_draft();
    // Room for all of it, and more when the window is made wider.
    for width in [1100.0, 1560.0] {
        ui.set_size(egui::vec2(width, 800.0));
        ui.run_steps(5);
        let name = ui.get_by_label("Name").rect().left();
        let next = ui.get_by_label("Type").rect().left();
        let last = ui.get_by_label_contains("Last changed").rect();
        assert!(
            ui.get_by_label(long).rect().right() < next,
            "cut off at {width}"
        );
        assert!(next - name > width - 300.0 - 460.0, "{name} to {next}");
        assert!(last.right() < width - 300.0, "at {width}: {last:?}");
    }
}

#[test]
fn a_label_still_being_typed_is_saved_when_the_window_closes() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));
    click(&mut ui, "5");
    type_label(&mut ui, 5, "Trader");
    assert!(ui.state_mut().state.window_close_requested());
    assert_eq!(saved_label(&file, 5).as_deref(), Some("Trader"));
}

#[test]
fn the_label_box_follows_the_selected_account() {
    let dir = profile();
    fs::write(dir.path().join("core_user_6.dat"), SMALL_SETTINGS).unwrap();
    let mut ui = open(dir.path(), &known(), None);
    let state = &mut ui.state_mut().state;
    *state.label_draft(5) = "Five".to_owned();
    state.commit_label_draft();
    // Another account starts from its own saved label (none), not the
    // text left over from the last one.
    assert_eq!(state.label_draft(6), "");
    assert_eq!(state.label_draft(5), "Five");
    // Clearing the box removes the label.
    state.label_draft(5).clear();
    state.commit_label_draft();
    assert_eq!(state.names.account_label(5), None);
}

#[test]
fn the_copy_screens_show_names() {
    let dir = profile();
    let mut ui = open(dir.path(), &known(), None);
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    ui.get_by_label("Copy settings from Ann Able (character 101)");
    ui.get_by_label("bob Baker");

    // Searching by name narrows the choice.
    let flow = ui.state_mut().state.copy_mut().unwrap();
    flow.search = "bob".to_owned();
    assert_eq!(flow.visible().len(), 1);
    settle(&mut ui);
    assert!(!shows(&ui, "103"));

    click(&mut ui, "Tick all shown");
    click(&mut ui, "Review");
    wait_until(&mut ui, |app| {
        app.state.copy().is_some_and(|flow| !flow.busy())
    });
    ui.get_by_label("core_char_102.dat");
    ui.get_by_label("bob Baker");
}

#[test]
fn a_saved_names_file_that_cannot_be_read_is_reported_not_fatal() {
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    // A folder where the file should be. The name service knows everyone,
    // so the lookup that follows succeeds and must not hide the problem.
    let names = FakeNames::knowing(&[(101, "Ann Able"), (102, "bob Baker")]);
    let mut ui = open(dir.path(), &names, Some(data.path()));
    assert_eq!(ui.state().state.rows.len(), 4);
    wait_until(&mut ui, |app| {
        app.state.names_note().map(|note| note.text) != Some("Looking up character names…")
    });
    ui.get_by_label("Ann Able");
    let note = ui.state().state.names_note().unwrap();
    assert_eq!(note.text, "Couldn't read the saved names");
    // Why is in the tooltip.
    assert!(note.detail.is_some());
}

/// Whether the "Mark as main" box is ticked.
fn ticked(ui: &Ui) -> bool {
    use egui_kittest::kittest::NodeT;
    let toggled = ui.get_by_label("Mark as main").accesskit_node().toggled();
    toggled == Some(eframe::egui::accesskit::Toggled::True)
}

#[test]
fn a_file_can_be_marked_as_main_and_changing_it_asks_first() {
    use clone_bay_core::discovery::FileKind::{Account, Character};
    let dir = profile();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("names.tsv");
    let mut ui = open(dir.path(), &known(), Some(&file));
    let main = |ui: &Ui, kind| ui.state().state.main_of(kind);
    assert_eq!(main(&ui, Character), None);

    // With no main yet, marking one happens at once and is saved.
    click(&mut ui, "102");
    click(&mut ui, "Mark as main");
    assert_eq!(main(&ui, Character), Some(102));
    assert_eq!(main(&ui, Account), None);
    assert_eq!(ui.state().state.main_prompt_for_selected(), None);
    ui.get_by_label("bob Baker (Main)");
    assert!(!shows(&ui, "Yes"));
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("main-character\t102\n"), "{saved}");

    // Marking another asks first, and "No" leaves things as they were.
    click(&mut ui, "101");
    click(&mut ui, "Mark as main");
    assert_eq!(main(&ui, Character), Some(102));
    assert_eq!(
        ui.state().state.main_prompt_for_selected(),
        Some((Character, 101, true))
    );
    // The box shows what was asked for while the question is open.
    assert!(ticked(&ui));
    ui.get_by_label("bob Baker (Main) is your main character now. Make this one the main instead?");
    click(&mut ui, "No");
    assert_eq!(main(&ui, Character), Some(102));
    assert!(!shows(&ui, "Yes"));
    assert!(!ticked(&ui));
    // Clicking the box again takes the question back too.
    click(&mut ui, "Mark as main");
    click(&mut ui, "Mark as main");
    assert!(!shows(&ui, "Yes"));
    assert!(!ticked(&ui));
    assert_eq!(main(&ui, Character), Some(102));

    // The question belongs to the file it was asked about.
    click(&mut ui, "Mark as main");
    click(&mut ui, "103");
    assert_eq!(ui.state().state.main_prompt_for_selected(), None);
    assert!(!ticked(&ui));
    assert!(!shows(&ui, "Yes"));
    click(&mut ui, "101");
    click(&mut ui, "Yes");
    assert_eq!(main(&ui, Character), Some(101));
    ui.get_by_label("Ann Able (Main)");
    assert!(!shows(&ui, "bob Baker (Main)"));
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("main-character\t101\n"), "{saved}");

    // Unmarking the main asks too.
    click(&mut ui, "Mark as main");
    ui.get_by_label("Stop marking this as your main character?");
    assert_eq!(
        ui.state().state.main_prompt_for_selected(),
        Some((Character, 101, false))
    );
    assert!(!ticked(&ui));
    assert_eq!(main(&ui, Character), Some(101));
    click(&mut ui, "Yes");
    assert_eq!(main(&ui, Character), None);
    let saved = fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("main-character"), "{saved}");

    // Accounts have a main of their own.
    click(&mut ui, "5");
    click(&mut ui, "Mark as main");
    assert_eq!(main(&ui, Account), Some(5));
    assert_eq!(main(&ui, Character), None);
    ui.get_by_label("5 (Main)");
    let saved = fs::read_to_string(&file).unwrap();
    assert!(saved.contains("main-account\t5\n"), "{saved}");
}
