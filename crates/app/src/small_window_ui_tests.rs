//! Tests that everything can be reached, and nothing overlaps, in the
//! smallest window the app allows.

use std::fs;
use std::path::Path;

use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

use crate::app::test_support::{click, harness_with, settle, shows, wait_until, Ui};
use crate::app::MIN_WINDOW_SIZE;
use crate::list_keys::List;
use crate::services::test_support::{fake_updater, FakeNames};
use crate::services::Services;
use crate::state::test_support::SMALL_SETTINGS;

const LONG_LABEL: &str = "Mining account with the three Bricktop miners and the hauler";

/// Accounts 101 to 150 and characters 201 to 205.
fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for id in 101..=150 {
        fs::write(
            dir.path().join(format!("core_user_{id}.dat")),
            SMALL_SETTINGS,
        )
        .unwrap();
    }
    for id in 201..=205 {
        fs::write(
            dir.path().join(format!("core_char_{id}.dat")),
            SMALL_SETTINGS,
        )
        .unwrap();
    }
    dir
}

/// The app with nothing looked up (no connection) and the update box shown.
fn app(dir: &Path, data: &Path) -> Ui {
    let (updater, _, _) = fake_updater(data, "0.1.4");
    let services = Services {
        updater: Some(updater),
        name_source: FakeNames::offline(),
        ..Services::for_tests()
    };
    let mut ui = harness_with(dir, services);
    wait_until(&mut ui, |app| {
        app.state
            .update
            .as_ref()
            .is_some_and(|update| !update.busy())
            && app
                .state
                .names_note()
                .is_some_and(|note| note.detail.is_some())
    });
    ui
}

fn resize(ui: &mut Ui, width: f32, height: f32) {
    ui.set_size(egui::vec2(width, height));
    settle(ui);
}

fn smallest(ui: &mut Ui) {
    resize(ui, MIN_WINDOW_SIZE[0], MIN_WINDOW_SIZE[1]);
}

fn rect(ui: &Ui, label: &str) -> egui::Rect {
    ui.get_by_label(label).rect()
}

fn window() -> egui::Rect {
    egui::Rect::from_min_size(egui::Pos2::ZERO, MIN_WINDOW_SIZE.into())
}

#[test]
fn everything_beside_the_list_can_be_scrolled_to_in_the_smallest_window() {
    let (dir, data) = (profile(), tempfile::tempdir().unwrap());
    let mut ui = app(dir.path(), data.path());
    let state = &mut ui.state_mut().state;
    *state.label_draft(101) = LONG_LABEL.to_owned();
    state.commit_label_draft();
    smallest(&mut ui);
    let state = &mut ui.state_mut().state;
    let row = state.rows.iter().find(|row| row.entry.id == 101).unwrap();
    state.selected_file = Some(row.entry.path.clone());
    settle(&mut ui);

    // The technical details are folded away until asked for.
    click(&mut ui, "Technical details");
    ui.run_steps(30);
    ui.get_by_label("Account 101").scroll_to_me();
    ui.run_steps(30);

    // The last things in the panel start below its edge and come into view.
    let status_top = rect(&ui, "About").top();
    assert!(rect(&ui, "0 entries").bottom() > status_top);
    for label in ["Account label", "0 entries", "Restore from a backup"] {
        ui.get_by_label(label).scroll_to_me();
        ui.run_steps(30);
        let shown = rect(&ui, label);
        assert!(shown.bottom() <= status_top, "{label}: {shown:?}");
        assert!(
            shown.top() > rect(&ui, "Accounts").bottom(),
            "{label}: {shown:?}"
        );
    }
    // A real click reaches the button.
    click(&mut ui, "Restore from a backup");
    assert!(ui.state().state.restore().is_some());
}

/// Every text and control of the status bar that is showing, left to right.
fn status_bar(ui: &Ui) -> Vec<(String, egui::Rect)> {
    let mut shown: Vec<(String, egui::Rect)> = [
        "55 files",
        "Couldn't look up character names",
        "Files are only changed when you copy, save or restore, and are backed up first.",
        "Version 0.1.4",
        "About",
        "Check for updates when Clone Bay opens",
    ]
    .iter()
    .filter_map(|label| Some(((*label).to_owned(), ui.query_by_label(label)?.rect())))
    .collect();
    shown.sort_by(|(_, a), (_, b)| a.left().total_cmp(&b.left()));
    shown
}

#[test]
fn status_bar_texts_never_overlap_at_any_width() {
    let (dir, data) = (profile(), tempfile::tempdir().unwrap());
    let mut ui = app(dir.path(), data.path());
    let mut width = MIN_WINDOW_SIZE[0];
    while width <= 1600.0 {
        resize(&mut ui, width, MIN_WINDOW_SIZE[1]);
        let shown = status_bar(&ui);
        for pair in shown.windows(2) {
            let ((a, left), (b, right)) = (&pair[0], &pair[1]);
            assert!(
                left.right() <= right.left(),
                "at {width}: {a:?} runs into {b:?}"
            );
        }
        assert!(shown.first().unwrap().1.left() >= 0.0, "at {width}");
        assert!(shown.last().unwrap().1.right() <= width, "at {width}");
        // These four matter at every width.
        for label in [
            "55 files",
            "Couldn't look up character names",
            "About",
            "Check for updates when Clone Bay opens",
        ] {
            assert!(shows(&ui, label), "{label} is missing at {width}");
        }
        width += 10.0;
    }
    // With room to spare, nothing is left out.
    assert_eq!(status_bar(&ui).len(), 6);
}

#[test]
fn a_long_tally_and_note_are_cut_short_rather_than_drawn_over() {
    let (dir, data) = (profile(), tempfile::tempdir().unwrap());
    fs::write(dir.path().join("core_char_206.dat"), b"damaged").unwrap();
    let mut ui = app(dir.path(), data.path());
    smallest(&mut ui);
    let tally = rect(&ui, "56 files, 1 can't be used");
    let note = rect(&ui, "Couldn't look up character names");
    let about = rect(&ui, "About");
    assert!(tally.right() < note.left(), "{tally:?} {note:?}");
    assert!(note.right() < about.left(), "{note:?} {about:?}");
    // Enough of the note is left to read.
    assert!(note.width() > 120.0, "{note:?}");
}

fn open_copy(ui: &mut Ui, id: u64) {
    let state = &mut ui.state_mut().state;
    let row = state.rows.iter().find(|row| row.entry.id == id).unwrap();
    state.selected_file = Some(row.entry.path.clone());
    state.begin_copy();
    settle(ui);
}

#[test]
fn the_copy_list_stays_clear_of_the_buttons_in_the_smallest_window() {
    let (dir, data) = (profile(), tempfile::tempdir().unwrap());
    let mut ui = app(dir.path(), data.path());
    let state = &mut ui.state_mut().state;
    *state.label_draft(101) = LONG_LABEL.to_owned();
    state.commit_label_draft();
    smallest(&mut ui);
    open_copy(&mut ui, 101);

    let buttons = rect(&ui, "Check files");
    assert!(window().contains_rect(buttons), "{buttons:?}");
    // The rows, as the list itself reports the room they have.
    let rows = rect(&ui, List::Targets.name());
    assert!(rows.bottom() <= buttons.top(), "{rows:?} {buttons:?}");
    assert!(rows.height() >= 2.0 * crate::theme::ROW_HEIGHT, "{rows:?}");
    for label in ["Tick all shown", "Untick all shown", "Search name or ID"] {
        let shown = rect(&ui, label);
        assert!(window().contains_rect(shown), "{label}: {shown:?}");
    }

    // A file far down the list, a column header off to the right and a
    // choice at the end of the left side can all be reached and clicked.
    click(&mut ui, "ID");
    for _ in 0..12 {
        wheel(&mut ui, rows.center(), -400.0);
    }
    click(&mut ui, "150");
    ui.get_by_label("1 file ticked");
    click(&mut ui, "Last changed");
    let sort = ui.state().state.copy().unwrap().sort;
    assert_eq!(sort.column, crate::list_model::SortColumn::Modified);
    click(&mut ui, "Only what I tick");
    click(&mut ui, "Everything else");
    assert!(!ui.state().state.copy().unwrap().scope.everything_else);
    assert!(!ui
        .get_by_label("Check files")
        .accesskit_node()
        .is_disabled());
}

/// Turns the mouse wheel by `points` with the pointer at `at`.
fn wheel(ui: &mut Ui, at: egui::Pos2, points: f32) {
    ui.hover_at(at);
    ui.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, points),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    ui.run_steps(20);
}

#[test]
fn a_review_of_fifty_files_can_be_scrolled_to_the_last() {
    let (dir, data) = (profile(), tempfile::tempdir().unwrap());
    // One more, so fifty are left once the source is taken out.
    fs::write(dir.path().join("core_user_151.dat"), SMALL_SETTINGS).unwrap();
    let mut ui = app(dir.path(), data.path());
    smallest(&mut ui);
    open_copy(&mut ui, 101);
    click(&mut ui, "Tick all shown");
    // Skipped, so it comes last.
    fs::write(dir.path().join("core_user_120.dat"), b"damaged").unwrap();
    click(&mut ui, "Check files");
    wait_until(&mut ui, |app| {
        app.state.copy().is_some_and(|flow| !flow.busy())
    });
    ui.get_by_label("49 files will be overwritten, 1 skipped.");
    let buttons = rect(&ui, "Copy now");
    assert!(window().contains_rect(buttons), "{buttons:?}");
    assert!(rect(&ui, "core_user_120.dat").top() > buttons.top());
    for _ in 0..20 {
        wheel(&mut ui, egui::pos2(300.0, 150.0), -400.0);
    }
    let last = rect(&ui, "core_user_120.dat");
    assert!(
        last.bottom() <= buttons.top() && last.top() > 0.0,
        "{last:?}"
    );
    let reason = ui
        .get_by_label("Skipped: can't decode it (not a marshal stream (bad signature))")
        .rect();
    assert!(reason.right() <= window().right(), "{reason:?}");
    assert!(reason.left() >= last.right(), "{reason:?} {last:?}");
}
