//! Helpers for tests that drive the real UI off-screen.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use super::App;
use crate::list_model::{Row, Status};
use crate::services::Services;
use crate::state::test_support::quiet;
use crate::state::State;

pub type Ui = Harness<'static, App>;

/// The real UI showing `root`, with every file already checked.
pub fn harness(root: &Path) -> Ui {
    harness_with(root, Services::for_tests())
}

pub fn harness_with(root: &Path, services: Services) -> Ui {
    let app = App {
        state: State::with_services(Some(root.to_path_buf()), quiet(), services),
        window_fit: crate::window_fit::WindowFit::default(),
    };
    let mut harness = Harness::builder()
        // The size the real window opens at.
        .with_size(egui::Vec2::from(crate::app::DEFAULT_WINDOW_SIZE))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app);
    crate::theme::apply(&harness.ctx);
    wait_for_files(&mut harness);
    harness
}

/// Keeps drawing until every listed file has been read. They are read again
/// after a save, copy or restore, and can't be opened until then.
pub fn wait_for_files(harness: &mut Ui) {
    let pending = |row: &Row| row.status == Status::Pending;
    wait_until(harness, |app| !app.state.rows.iter().any(pending));
}

/// Keeps drawing until `ready`, for work that finishes on another thread.
pub fn wait_until(harness: &mut Ui, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        harness.step();
        if ready(harness.state()) {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for the app");
        thread::sleep(Duration::from_millis(5));
    }
    settle(harness);
}

/// A few frames, so layout and input from the last change take effect.
/// (`Harness::run` can't be used: it never returns while a spinner is
/// animating.)
pub fn settle(harness: &mut Ui) {
    harness.run_steps(3);
}

/// A real pointer click in the middle of the widget showing `label`,
/// scrolling it into view first as a user would.
pub fn click(harness: &mut Ui, label: &str) {
    harness.get_by_label(label).scroll_to_me();
    settle(harness);
    let at = harness.get_by_label(label).rect().center();
    harness.hover_at(at);
    harness.step();
    harness.drag_at(at);
    harness.step();
    harness.drop_at(at);
    settle(harness);
}

/// Presses Esc with nothing being typed.
pub fn press_esc(harness: &mut Ui) {
    harness.key_press(egui::Key::Escape);
    settle(harness);
}

/// Presses the window's close button. Returns whether the app kept the
/// window open.
pub fn press_window_close(harness: &mut Ui) -> bool {
    let root = egui::ViewportId::ROOT;
    let input = harness.input_mut();
    input
        .viewports
        .entry(root)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    harness.step();
    let kept_open = harness
        .output()
        .viewport_output
        .get(&root)
        .is_some_and(|output| {
            output
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        });
    settle(harness);
    kept_open
}

/// Whether the app has told the window to close.
pub fn closing(harness: &Ui) -> bool {
    harness
        .output()
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .is_some_and(|output| output.commands.contains(&egui::ViewportCommand::Close))
}

/// Presses the mouse's back button, with the pointer in the window.
pub fn press_mouse_back(harness: &mut Ui) {
    let at = egui::pos2(10.0, 10.0);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Extra1,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
    }
    settle(harness);
}

/// Whether the control showing `label` is greyed out or locked.
pub fn disabled(ui: &Ui, label: &str) -> bool {
    ui.get_by_label(label).accesskit_node().is_disabled()
}

pub fn shows(harness: &Ui, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}
