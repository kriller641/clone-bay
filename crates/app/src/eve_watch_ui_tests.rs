//! Tests of the notice that EVE is running, in the real UI, off-screen.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clone_bay_core::platform::EveStatus;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

use crate::app::test_support::{click, harness_with, settle, shows, wait_until, Ui};
use crate::services::{EveHint, Services};
use crate::state::test_support::SMALL_SETTINGS;

const NOTICE: &str = "EVE is running. Close it before you copy, save or restore.";

fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in ["core_user_1.dat", "core_user_2.dat"] {
        fs::write(dir.path().join(name), SMALL_SETTINGS).unwrap();
    }
    dir
}

/// The app, and what looking for EVE says from now on. The check made when
/// something is written always says EVE is closed, to tell the two apart.
fn app(dir: &Path, status: EveStatus) -> (Ui, Arc<Mutex<EveStatus>>) {
    let says = Arc::new(Mutex::new(status));
    let looked = Arc::clone(&says);
    let services = Services {
        eve_hint: Some(EveHint {
            status: Arc::new(move || *looked.lock().unwrap()),
            every: Duration::from_millis(5),
            every_in_background: Duration::from_millis(5),
        }),
        ..Services::for_tests()
    };
    (harness_with(dir, services), says)
}

fn wait_for_notice(ui: &mut Ui, shown: bool) {
    wait_until(ui, |app| app.state.eve_seems_to_run() == shown);
    assert_eq!(shows(ui, NOTICE), shown);
}

#[test]
fn the_notice_comes_and_goes_with_eve() {
    let dir = profile();
    let (mut ui, eve) = app(dir.path(), EveStatus::NotRunning);
    assert!(!shows(&ui, NOTICE));
    *eve.lock().unwrap() = EveStatus::Running;
    wait_for_notice(&mut ui, true);
    *eve.lock().unwrap() = EveStatus::NotRunning;
    wait_for_notice(&mut ui, false);
    // Not knowing isn't worth a notice.
    *eve.lock().unwrap() = EveStatus::Unknown;
    std::thread::sleep(Duration::from_millis(50));
    settle(&mut ui);
    assert!(!shows(&ui, NOTICE));
}

#[test]
fn every_screen_that_changes_files_shows_the_notice() {
    let dir = profile();
    let (mut ui, _eve) = app(dir.path(), EveStatus::Running);
    wait_for_notice(&mut ui, true);
    click(&mut ui, "1");
    for button in [
        "Copy onto other files",
        "Edit settings",
        "Order overview tabs",
        "Edit probe formations",
        "Restore from a backup",
    ] {
        click(&mut ui, button);
        assert!(!shows(&ui, "Rescan"), "{button} opened no screen");
        assert!(shows(&ui, NOTICE), "{button}");
        ui.state_mut().state.close_screen();
        settle(&mut ui);
    }
    // Nothing is changed from the About page.
    click(&mut ui, "About");
    assert!(!shows(&ui, NOTICE));
}

#[test]
fn the_notice_neither_greys_out_nor_refuses_anything() {
    let dir = profile();
    let (mut ui, _eve) = app(dir.path(), EveStatus::Running);
    wait_for_notice(&mut ui, true);
    click(&mut ui, "1");
    click(&mut ui, "Edit probe formations");
    click(&mut ui, "Paste from clipboard");
    ui.state_mut()
        .state
        .formations_mut()
        .unwrap()
        .add_preset(clone_bay_core::formations::Preset::ALL[0]);
    settle(&mut ui);
    let save = ui.get_by_label("Save changes");
    assert!(!save.accesskit_node().is_disabled());
    click(&mut ui, "Save changes");
    wait_until(&mut ui, |app| {
        app.state.formations().is_some_and(|flow| !flow.busy())
    });
    // The check at the moment of writing decides, and it said closed.
    let flow = ui.state().state.formations().unwrap();
    assert_eq!(flow.problem, None);
    assert!(flow.saving.saved_to.is_some());
    assert!(shows(&ui, NOTICE));
}

/// Clicks into the box at `at` and types "ra".
fn type_into_box(ui: &mut Ui, at: egui::Pos2) {
    ui.hover_at(at);
    ui.step();
    ui.drag_at(at);
    ui.step();
    ui.drop_at(at);
    settle(ui);
    type_text(ui, "ra");
}

fn type_text(ui: &mut Ui, text: &str) {
    ui.event(egui::Event::Text(text.to_owned()));
    settle(ui);
}

/// Has EVE start and close, checking each time that the box being typed in
/// is still the same one.
fn toggle_eve_while_typing(ui: &mut Ui, eve: &Mutex<EveStatus>) {
    let focused = |ui: &Ui| ui.ctx.memory(|memory| memory.focused());
    let typing_in = focused(ui);
    assert!(typing_in.is_some());
    for (status, shown) in [(EveStatus::Running, true), (EveStatus::NotRunning, false)] {
        *eve.lock().unwrap() = status;
        wait_for_notice(ui, shown);
        assert_eq!(focused(ui), typing_in, "{status:?}");
    }
}

#[test]
fn the_notice_doesnt_take_the_keyboard_from_a_box_on_the_copy_screen() {
    let dir = profile();
    let (mut ui, eve) = app(dir.path(), EveStatus::NotRunning);
    click(&mut ui, "1");
    click(&mut ui, "Copy onto other files");
    let at = ui.get_by_label("Search name, label or ID").rect().center();
    type_into_box(&mut ui, at);
    toggle_eve_while_typing(&mut ui, &eve);
    type_text(&mut ui, "v");
    assert_eq!(ui.state().state.copy().unwrap().search, "rav");
}

#[test]
fn the_notice_doesnt_take_the_keyboard_from_the_folder_box() {
    let empty = tempfile::tempdir().unwrap();
    let (mut ui, eve) = app(empty.path(), EveStatus::NotRunning);
    ui.state_mut().state.folder_input.clear();
    let at = ui.get_by_label("Open").rect().left_center() - egui::vec2(60.0, 0.0);
    type_into_box(&mut ui, at);
    toggle_eve_while_typing(&mut ui, &eve);
    type_text(&mut ui, "v");
    assert_eq!(ui.state().state.folder_input, "rav");
}

#[test]
fn nothing_is_looked_for_while_the_window_is_minimised() {
    let dir = profile();
    let (mut ui, eve) = app(dir.path(), EveStatus::NotRunning);
    let minimise = |ui: &mut Ui, minimised: bool| {
        ui.input_mut()
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .minimized = Some(minimised);
        ui.step();
    };
    minimise(&mut ui, true);
    // A look under way when it was minimised may still finish.
    std::thread::sleep(Duration::from_millis(50));
    *eve.lock().unwrap() = EveStatus::Running;
    std::thread::sleep(Duration::from_millis(100));
    assert!(!ui.state().state.eve_seems_to_run());
    minimise(&mut ui, false);
    wait_for_notice(&mut ui, true);
}
