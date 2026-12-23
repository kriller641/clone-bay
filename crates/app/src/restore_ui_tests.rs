//! Tests that drive the restore screen in the real UI, off-screen, against
//! files in a temp folder.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clone_bay_core::platform::EveStatus;
use clone_bay_core::restore::list_backups;
use clone_bay_marshal::{encode, Value};
use egui_kittest::kittest::Queryable;

use crate::app::test_support::{
    click, harness_with, press_esc, press_mouse_back, press_window_close, settle, shows,
    wait_until, Ui,
};
use crate::restore_flow::{backup_label, RestoreFlow};
use crate::services::test_support::EveGate;
use crate::services::{EveHint, Services};
use crate::state::Screen;

/// A small, sound settings file whose one setting is `marker`.
fn settings(marker: i64) -> Vec<u8> {
    let ui = Value::Dict(vec![(Value::Bytes(b"x".to_vec()), Value::Int(marker))]);
    encode(
        &Value::Dict(vec![(Value::Bytes(b"ui".to_vec()), ui)]),
        false,
    )
    .unwrap()
}

fn put_backup(profile: &Path, folder: &str, name: &str, contents: &[u8]) {
    let folder = profile.join("clone-bay-backups").join(folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), contents).unwrap();
}

/// Account 1 is sound and has one backup; character 2 is damaged and has
/// two; account 3 has none.
fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("core_user_1.dat"), settings(0)).unwrap();
    fs::write(dir.path().join("core_char_2.dat"), b"damaged").unwrap();
    fs::write(dir.path().join("core_user_3.dat"), settings(3)).unwrap();
    put_backup(
        dir.path(),
        "20261001-100000",
        "core_user_1.dat",
        &settings(1),
    );
    put_backup(
        dir.path(),
        "20261001-100000",
        "core_char_2.dat",
        &settings(21),
    );
    put_backup(
        dir.path(),
        "20261002-100000",
        "core_char_2.dat",
        &settings(22),
    );
    dir
}

fn services(eve: EveStatus) -> Services {
    Services {
        eve_status: Arc::new(move || eve),
        ..Services::for_tests()
    }
}

/// The app with the restore screen open on the file whose ID is `id`.
fn restore_screen(dir: &Path, eve: EveStatus, id: &str) -> Ui {
    let mut ui = harness_with(dir, services(eve));
    click(&mut ui, id);
    click(&mut ui, "Restore from a backup");
    assert!(ui.state().state.restore().is_some());
    ui
}

fn flow(ui: &Ui) -> &RestoreFlow {
    ui.state().state.restore().unwrap()
}

/// The label the list shows for the `nth` backup of `file`.
fn label_of(file: &Path, nth: usize) -> String {
    backup_label(&list_backups(file)[nth])
}

fn restore(ui: &mut Ui) {
    click(ui, "Restore this backup");
    wait_until(ui, |app| {
        app.state.restore().is_some_and(|flow| !flow.busy())
    });
}

#[test]
fn a_chosen_backup_is_put_back() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    ui.get_by_label("Restore account 1");
    let label = label_of(&file, 0);
    assert!(label.starts_with("1 Oct 2026, 10:00:00"), "{label}");
    // Nothing is picked yet, so there is nothing to restore.
    assert!(!flow(&ui).can_restore());
    assert_eq!(flow(&ui).why_not(), "Pick a backup first");

    click(&mut ui, &label);
    assert_eq!(flow(&ui).selected, Some(0));
    assert!(flow(&ui).can_restore());
    restore(&mut ui);

    assert!(flow(&ui).problem.is_none(), "{:?}", flow(&ui).problem);
    assert_eq!(fs::read(&file).unwrap(), settings(1));
    let saved_to = flow(&ui).saving.saved_to.clone().unwrap();
    assert_eq!(
        fs::read(saved_to.join("core_user_1.dat")).unwrap(),
        settings(0)
    );
    assert!(shows(
        &ui,
        &format!(
            "Restored. What the file held before was backed up in {}",
            saved_to.display()
        )
    ));
    // The list now holds the backup just made too, and nothing is picked.
    assert_eq!(flow(&ui).backups.len(), 2);
    assert_eq!(flow(&ui).selected, None);

    click(&mut ui, "Back to the file list");
    assert!(ui.state().state.restore().is_none());
}

#[test]
fn a_file_that_cant_be_used_can_still_be_restored() {
    let dir = profile();
    let file = dir.path().join("core_char_2.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "2");
    // Newest first.
    let newest = label_of(&file, 0);
    assert!(newest.starts_with("2 Oct 2026"), "{newest}");
    ui.get_by_label(&newest);
    ui.get_by_label(&label_of(&file, 1));

    click(&mut ui, &newest);
    restore(&mut ui);
    assert!(flow(&ui).problem.is_none(), "{:?}", flow(&ui).problem);
    assert_eq!(fs::read(&file).unwrap(), settings(22));
    // What was there, damaged as it is, was backed up first.
    let saved_to = flow(&ui).saving.saved_to.clone().unwrap();
    assert_eq!(
        fs::read(saved_to.join("core_char_2.dat")).unwrap(),
        b"damaged"
    );
}

#[test]
fn the_backup_that_equals_the_file_is_marked_and_cant_be_restored() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    // Newer than the one that differs, and just as large.
    put_backup(
        dir.path(),
        "20261003-100000",
        "core_user_1.dat",
        &settings(0),
    );
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    compared(&mut ui);
    let same = format!("{}  same as now", label_of(&file, 0));
    click(&mut ui, &same);
    assert_eq!(flow(&ui).selected, Some(0));
    assert!(!flow(&ui).can_restore());
    assert_eq!(flow(&ui).why_not(), "The file already holds exactly this");
    // The other isn't marked and can be restored.
    click(&mut ui, &label_of(&file, 1));
    assert!(flow(&ui).can_restore());

    // Then the marks change places: that one is what the file holds now.
    restore(&mut ui);
    compared(&mut ui);
    let marked = |ui: &Ui| -> Vec<bool> {
        let flow = flow(ui);
        let all = 0..flow.backups.len();
        all.map(|index| flow.same_as_now(index)).collect()
    };
    let holds = |ui: &Ui| -> Vec<bool> {
        let backups = flow(ui).backups.iter();
        backups
            .map(|backup| fs::read(&backup.path).unwrap() == settings(1))
            .collect()
    };
    assert_eq!(marked(&ui), holds(&ui));
    assert_eq!(marked(&ui).iter().filter(|same| **same).count(), 1);
}

/// Waits until the backups have been compared with the file.
fn compared(ui: &mut Ui) {
    wait_until(ui, |app| {
        app.state.restore().is_some_and(|flow| !flow.comparing())
    });
}

#[test]
fn restoring_what_the_file_already_holds_is_no_error() {
    let dir = profile();
    put_backup(
        dir.path(),
        "20260901-100000",
        "core_user_1.dat",
        &settings(8),
    );
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    compared(&mut ui);
    // The backup comes to hold the same after they were compared.
    let backup = list_backups(&file)[0].path.clone();
    fs::write(backup, settings(0)).unwrap();
    click(&mut ui, &label_of(&file, 0));
    restore(&mut ui);
    assert_eq!(flow(&ui).problem, None);
    ui.get_by_label(
        "The file already holds exactly what that backup holds, so nothing was changed.",
    );
    assert!(!shows(&ui, "Open the backup folder"));

    // It was about that backup, so picking another takes it away.
    click(&mut ui, &label_of(&file, 0));
    compared(&mut ui);
    assert!(flow(&ui).notice.is_some());
    click(&mut ui, &label_of(&file, 1));
    compared(&mut ui);
    assert_eq!(flow(&ui).notice, None);
}

/// Account 1 with two backups: the newest equals the file, and the older
/// one holds `settings(1)`.
fn profile_with_same() -> tempfile::TempDir {
    let dir = profile();
    let newest = "20261003-100000";
    put_backup(dir.path(), newest, "core_user_1.dat", &settings(0));
    dir
}

const CHANGED: &str = "The file changed while this screen was open (EVE may have saved it), so \
                       the backups were compared with it again.";

#[test]
fn picking_a_backup_notices_that_the_file_has_changed() {
    let dir = profile_with_same();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    compared(&mut ui);
    assert!(flow(&ui).same_as_now(0));
    // Nothing has changed, so nothing is said.
    click(&mut ui, &format!("{}  same as now", label_of(&file, 0)));
    compared(&mut ui);
    assert_eq!(flow(&ui).notice, None);
    assert!(!flow(&ui).can_restore());

    // EVE saves the file; a new backup turns up too.
    fs::write(&file, settings(1)).unwrap();
    let newer = "20261004-100000";
    put_backup(dir.path(), newer, "core_user_1.dat", &settings(7));
    click(&mut ui, &format!("{}  same as now", label_of(&file, 1)));
    compared(&mut ui);
    ui.get_by_label(CHANGED);
    // The backup picked is still picked, at its new place, and can now be
    // restored. The one that equals the file is another.
    assert_eq!(flow(&ui).selected, Some(1));
    assert!(!flow(&ui).same_as_now(1) && flow(&ui).same_as_now(2));
    assert!(flow(&ui).can_restore());
    restore(&mut ui);
    assert_eq!(flow(&ui).problem, None);
    assert_eq!(fs::read(&file).unwrap(), settings(0));
}

#[test]
fn a_file_eve_writes_as_it_closes_is_noticed_without_a_click() {
    let dir = profile_with_same();
    let file = dir.path().join("core_user_1.dat");
    let eve = Arc::new(Mutex::new(EveStatus::Running));
    let looked = Arc::clone(&eve);
    let services = Services {
        eve_hint: Some(EveHint {
            status: Arc::new(move || *looked.lock().unwrap()),
            every: Duration::from_millis(5),
            every_in_background: Duration::from_millis(5),
        }),
        ..services(EveStatus::NotRunning)
    };
    let mut ui = harness_with(dir.path(), services);
    click(&mut ui, "1");
    click(&mut ui, "Restore from a backup");
    wait_until(&mut ui, |app| app.state.eve_seems_to_run());
    click(&mut ui, &label_of(&file, 1));
    compared(&mut ui);
    fs::write(&file, settings(5)).unwrap();
    settle(&mut ui);
    assert_eq!(flow(&ui).notice, None);

    *eve.lock().unwrap() = EveStatus::NotRunning;
    wait_until(&mut ui, |app| {
        app.state
            .restore()
            .is_some_and(|flow| flow.notice.is_some())
    });
    ui.get_by_label(CHANGED);
    assert_eq!(flow(&ui).selected, Some(1));
    assert!(!flow(&ui).same_as_now(0));
}

#[test]
fn coming_back_to_the_window_notices_that_the_file_has_changed() {
    let dir = profile_with_same();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    compared(&mut ui);
    let focus = |ui: &mut Ui, focused: bool| {
        let viewports = &mut ui.input_mut().viewports;
        viewports
            .entry(eframe::egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(focused);
        ui.step();
    };
    focus(&mut ui, false);
    fs::write(&file, settings(5)).unwrap();
    settle(&mut ui);
    assert!(flow(&ui).same_as_now(0));
    focus(&mut ui, true);
    compared(&mut ui);
    ui.get_by_label(CHANGED);
    assert!(!flow(&ui).same_as_now(0));
}

#[test]
fn a_file_that_can_be_read_again_is_picked_up_without_leaving() {
    let dir = profile_with_same();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = harness_with(dir.path(), services(EveStatus::NotRunning));
    click(&mut ui, "1");
    fs::remove_file(&file).unwrap();
    click(&mut ui, "Restore from a backup");
    assert!(flow(&ui).problem.is_some());
    fs::write(&file, settings(0)).unwrap();
    click(&mut ui, &label_of(&file, 1));
    compared(&mut ui);
    // It isn't known to have changed, only to be there again.
    assert_eq!((&flow(&ui).problem, &flow(&ui).notice), (&None, &None));
    assert!(flow(&ui).same_as_now(0) && flow(&ui).can_restore());
}

#[test]
fn the_folder_a_restore_backed_up_to_can_be_opened() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    let shown = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&shown);
    let services = Services {
        show_folder: Arc::new(move |folder| {
            let mut shown = record.lock().unwrap();
            shown.push(folder.to_path_buf());
            match shown.len() {
                1 => Ok(()),
                _ => Err("it isn't there any more".to_owned()),
            }
        }),
        ..services(EveStatus::NotRunning)
    };
    let mut ui = harness_with(dir.path(), services);
    click(&mut ui, "1");
    click(&mut ui, "Restore from a backup");
    click(&mut ui, &label_of(&file, 0));
    restore(&mut ui);
    let saved_to = flow(&ui).saving.saved_to.clone().unwrap();
    let failed = "Couldn't open the folder: it isn't there any more.";
    click(&mut ui, "Open the backup folder");
    assert_eq!(*shown.lock().unwrap(), [saved_to]);
    assert!(!shows(&ui, failed));
    click(&mut ui, "Open the backup folder");
    ui.get_by_label(failed);
}

#[test]
fn a_file_with_no_backups_says_so() {
    let dir = profile();
    let ui = restore_screen(dir.path(), EveStatus::NotRunning, "3");
    ui.get_by_label(
        "There are no backups of this file. One is made the first time Clone Bay changes it or \
         copies from it.",
    );
    assert!(!flow(&ui).can_restore());
}

#[test]
fn a_backup_past_the_end_of_the_list_cannot_be_picked() {
    let dir = profile();
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    let Screen::Restore(flow) = &mut ui.state_mut().state.screen else {
        panic!("the restore screen should be open");
    };
    flow.select(1);
    assert_eq!(flow.selected, None);
    flow.select(0);
    assert_eq!(flow.selected, Some(0));
}

#[test]
fn the_file_list_is_read_again_only_after_a_restore() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    let listed = ui.state().state.rows.len();
    fs::write(dir.path().join("core_user_9.dat"), settings(9)).unwrap();

    click(&mut ui, "Back to the file list");
    assert_eq!(ui.state().state.rows.len(), listed);

    click(&mut ui, "Restore from a backup");
    click(&mut ui, &label_of(&file, 0));
    restore(&mut ui);
    click(&mut ui, "Back to the file list");
    assert_eq!(ui.state().state.rows.len(), listed + 1);
}

#[test]
fn nothing_is_restored_while_eve_is_running() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::Running, "1");
    click(&mut ui, &label_of(&file, 0));
    restore(&mut ui);
    assert!(flow(&ui)
        .problem
        .as_deref()
        .unwrap()
        .starts_with("EVE is running"));
    // The check worked, so there is nothing for the user to vouch for.
    assert!(!flow(&ui).saving.needs_eve_confirmation);
    assert_eq!(fs::read(&file).unwrap(), settings(0));
    assert!(!dir.path().join("clone-bay-backups/T").exists());
}

#[test]
fn when_eve_cant_be_checked_the_user_vouches_that_it_is_closed() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    let mut ui = restore_screen(dir.path(), EveStatus::Unknown, "1");
    click(&mut ui, &label_of(&file, 0));
    restore(&mut ui);
    assert_eq!(fs::read(&file).unwrap(), settings(0));
    // Restoring waits for the box to be ticked.
    assert!(!flow(&ui).can_restore());
    assert_eq!(flow(&ui).why_not(), "Tick the box above first");
    click(&mut ui, "I have closed every EVE client");
    assert!(flow(&ui).can_restore());
    restore(&mut ui);
    assert!(flow(&ui).problem.is_none(), "{:?}", flow(&ui).problem);
    assert_eq!(fs::read(&file).unwrap(), settings(1));
}

#[test]
fn esc_and_the_mouse_back_button_leave_the_restore_screen() {
    let dir = profile();
    let mut ui = restore_screen(dir.path(), EveStatus::NotRunning, "1");
    press_esc(&mut ui);
    assert!(ui.state().state.restore().is_none());
    click(&mut ui, "Restore from a backup");
    press_mouse_back(&mut ui);
    assert!(ui.state().state.restore().is_none());
}

#[test]
fn the_window_stays_open_while_a_file_is_restored() {
    let dir = profile();
    let file = dir.path().join("core_user_1.dat");
    let gate = EveGate::default();
    let services = Services {
        eve_status: gate.eve_status(),
        ..services(EveStatus::NotRunning)
    };
    let mut ui = harness_with(dir.path(), services);
    click(&mut ui, "1");
    click(&mut ui, "Restore from a backup");
    let label = label_of(&file, 0);
    click(&mut ui, &label);
    click(&mut ui, "Restore this backup");
    assert!(flow(&ui).busy());
    press_esc(&mut ui);
    assert!(ui.state().state.restore().is_some());
    assert!(press_window_close(&mut ui));
    ui.get_by_label("Clone Bay is still restoring the file. Wait for it to finish, then close it.");
    click(&mut ui, "OK");
    gate.open();
    wait_until(&mut ui, |app| {
        app.state.restore().is_some_and(|flow| !flow.busy())
    });
    settle(&mut ui);
    assert!(!press_window_close(&mut ui));
}
