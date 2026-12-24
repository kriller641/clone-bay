//! Drawing the window. All decisions live in `state` and `list_model`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use clone_bay_core::discovery::{file_name, FileKind};
use clone_bay_core::platform::default_eve_root;
use eframe::egui;
use egui_extras::{Column, TableBuilder};

mod files_view;
mod status_view;

use crate::about_view;
use crate::copy_flow::holds_line;
use crate::copy_view;
use crate::edit_view;
use crate::eve_watch::Attention;
use crate::formation_view;
use crate::list_keys::{self, List};
use crate::list_model::{
    counted, display_name, format_age, format_size, kind_label, name_cell, no_name_text,
    status_label, tally, unusable_text, KindFilter, Row, SortColumn, Status, SEARCH_HINT,
};
use crate::profile_label::profile_labels;
use crate::restore_view;
use crate::state::{Leaving, RowAction, Screen, State};
use crate::tab_view;
use crate::theme;
use crate::update_flow::{Notice, UpdateFlow};
use crate::widgets::Request;
use crate::widgets::{
    back_requested, marker, named, note, outlined_note, panel_frame, primary_button,
    remember_typing, sort_header, steady, update_button,
};
use crate::window_fit::WindowFit;

/// Shown while EVE runs, before the user has done any work.
const EVE_RUNNING: &str = "EVE is running. Close it before you copy, save or restore.";

/// The size the window opens at, in points: width, then height. Once the
/// screen's size is known the window is made the screen's full height (see
/// `window_fit`); this height is only used until then.
pub const DEFAULT_WINDOW_SIZE: [f32; 2] = [1560.0, 1280.0];

/// The smallest the window can be made, in points.
pub const MIN_WINDOW_SIZE: [f32; 2] = [720.0, 360.0];

/// The width of the panel beside the file list, in points.
const DETAILS_WIDTH: f32 = 300.0;

pub struct App {
    pub(crate) state: State,
    window_fit: WindowFit,
}

impl App {
    /// `folder` overrides the automatically detected EVE settings folder.
    /// `updated_from` is the version this one has just replaced.
    pub fn new(ctx: &egui::Context, folder: Option<PathBuf>, updated_from: Option<String>) -> Self {
        theme::apply(ctx);
        let ctx = ctx.clone();
        let wake = Arc::new(move || ctx.request_repaint());
        Self {
            state: State::new(folder.or_else(default_eve_root), wake, updated_from),
            window_fit: WindowFit::default(),
        }
    }
}

impl App {
    /// Asks before leaving a screen, or closing the window, while changes
    /// haven't been saved.
    fn leave_question(&mut self, ui: &mut egui::Ui, leaving: Leaving) {
        let title = match leaving {
            Leaving::Screen => "Save your changes before leaving?",
            Leaving::Window => "Save your changes before closing Clone Bay?",
        };
        let modal = egui::Modal::new(egui::Id::new("leave without saving")).show(ui.ctx(), |ui| {
            ui.heading(title);
            ui.add_space(4.0);
            ui.label("If you leave without saving they are lost, and the file stays as it is.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(primary_button("Save and leave", true)).clicked() {
                    self.state.save_and_leave();
                }
                if ui.button("Leave without saving").clicked() {
                    self.state.confirm_leave();
                }
                if ui.button("Keep editing").clicked() {
                    self.state.cancel_leave();
                }
            })
        });
        // Esc or a click outside the question means stay.
        if modal.should_close() {
            self.state.cancel_leave();
        }
    }

    /// Says why the window didn't close.
    fn busy_notice(&mut self, ui: &mut egui::Ui, notice: &str) {
        let modal = egui::Modal::new(egui::Id::new("still working")).show(ui.ctx(), |ui| {
            ui.heading("Not closed yet");
            ui.add_space(4.0);
            ui.label(notice);
            ui.add_space(8.0);
            if ui.add(primary_button("OK", true)).clicked() {
                self.state.dismiss_busy_notice();
            }
        });
        if modal.should_close() {
            self.state.dismiss_busy_notice();
        }
    }

    /// Makes the window the screen's full height, once, when the screen's
    /// size is first known.
    fn fit_window(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let screen = ctx.input(|input| input.viewport().monitor_size);
        let width = DEFAULT_WINDOW_SIZE[0];
        if let Some(placement) =
            self.window_fit
                .placement(screen, width, egui::Vec2::from(MIN_WINDOW_SIZE))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(placement.size));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(placement.position));
        }
    }

    /// The band about updates, above the file list.
    fn update_notice(&mut self, ui: &mut egui::Ui) {
        let Some(notice) = self.state.update.as_ref().and_then(UpdateFlow::notice) else {
            return;
        };
        let fill = match notice {
            Notice::Failed(_) => theme::CAUTION,
            _ => theme::NOTE,
        };
        // Only while there is a new version to get.
        let outline = match notice {
            Notice::Available(_) | Notice::Downloading(_) | Notice::Ready(_) => {
                egui::Stroke::new(1.0, theme::UPDATE)
            }
            Notice::Updated(_) | Notice::Failed(_) => egui::Stroke::NONE,
        };
        // What was clicked, acted on after the band is drawn.
        let mut update = false;
        let mut restart = false;
        let mut page = false;
        let mut dismiss = false;
        outlined_note(ui, fill, outline, |ui| match &notice {
            Notice::Available(text) => {
                ui.label(text);
                update = ui.add(update_button("Update")).clicked();
                page = ui.button("What's new").clicked();
            }
            Notice::Downloading(text) => {
                ui.spinner();
                ui.label(text);
            }
            Notice::Ready(text) => {
                ui.label(text);
                restart = ui.add(update_button("Restart to update")).clicked();
            }
            Notice::Failed(text) => {
                ui.label(text);
                page = ui.button("Open the download page").clicked();
                dismiss = ui.button("Dismiss").clicked();
            }
            Notice::Updated(text) => {
                ui.label(text);
                dismiss = ui.button("OK").clicked();
            }
        });
        ui.add_space(6.0);
        if restart {
            self.state.restart_for_update();
        }
        if let Some(flow) = &mut self.state.update {
            if update {
                flow.start_update();
            }
            if page {
                flow.open_page();
            }
            if dismiss {
                flow.dismiss();
            }
        }
    }

    /// The window's close button: closes, or keeps the window open and
    /// says why (see `State::window_close_requested`).
    fn handle_close(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        if ctx.input(|input| input.viewport().close_requested())
            && !self.state.window_close_requested()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.state.close_window {
            // The user chose to close without saving.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Says that EVE is running, if it is. It only informs: the buttons still
/// work, and what they do checks for itself.
fn eve_notice(ui: &mut egui::Ui, eve_runs: bool) {
    if eve_runs {
        note(ui, theme::CAUTION, |ui| {
            marker(ui, theme::WARNING, EVE_RUNNING);
        });
        ui.add_space(6.0);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

/// The size of the window that says the app is already open.
pub const ALREADY_OPEN_WINDOW_SIZE: [f32; 2] = [520.0, 160.0];

/// The small window shown instead of the app when another window of it is
/// already open.
pub struct AlreadyOpen;

impl AlreadyOpen {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        Self
    }

    pub fn draw(ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Clone Bay is already open");
            ui.label("Switch to the window that is open, or close it before opening another.");
            ui.add_space(8.0);
            if ui.add(primary_button("Close", true)).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

impl eframe::App for AlreadyOpen {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        Self::draw(ui);
    }
}

impl App {
    /// Draws the whole window into `ui`.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let attention = ui.input(|input| {
            let window = input.viewport();
            if window.minimized == Some(true) {
                Attention::Minimised
            } else if window.focused == Some(false) {
                Attention::Background
            } else {
                Attention::Focused
            }
        });
        self.state.set_attention(attention);
        self.state.receive();
        self.fit_window(ui);
        self.handle_close(ui);

        // Esc and the mouse's back button, on every screen but the list.
        // Read before the screen is drawn: see `back_requested`.
        let back = !matches!(self.state.screen, Screen::Files) && back_requested(ui);
        // Nothing is changed from the About page, so there it doesn't matter.
        let eve_runs =
            self.state.eve_seems_to_run() && !matches!(self.state.screen, Screen::About(_));
        let State {
            screen,
            names,
            screens_opened,
            update,
            ..
        } = &mut self.state;
        // Each opening of a screen gets widget IDs of its own. egui keeps how
        // far a list is scrolled by its ID, so a screen always starts at the
        // top, not where the last file was left.
        let opened = *screens_opened;
        let mut show = |contents: &mut dyn FnMut(&mut egui::Ui) -> Request| {
            let shown = egui::CentralPanel::default().show(ui, |ui| {
                eve_notice(ui, eve_runs);
                // Not moved by the notice, or a box would lose the keyboard.
                steady(ui, ("screen", opened), |ui| contents(ui))
            });
            Some(shown.inner == Request::Close)
        };
        let close = match screen {
            Screen::Files => None,
            Screen::Formations(flow) => show(&mut |ui| formation_view::draw(ui, flow)),
            Screen::Tabs(flow) => show(&mut |ui| tab_view::draw(ui, flow)),
            Screen::Restore(flow) => show(&mut |ui| restore_view::draw(ui, flow)),
            Screen::Edit(flow) => show(&mut |ui| edit_view::draw(ui, flow, names)),
            Screen::Copy(flow) => show(&mut |ui| copy_view::draw(ui, flow)),
            Screen::About(flow) => show(&mut |ui| about_view::draw(ui, flow, update.as_mut())),
        };
        if let Some(close) = close {
            remember_typing(ui);
            if back {
                self.state.go_back();
            } else if close {
                self.state.request_close();
            }
            if let Some(leaving) = self.state.leave_prompt {
                self.leave_question(ui, leaving);
            }
            if let Some(notice) = self.state.busy_notice.clone() {
                self.busy_notice(ui, &notice);
            }
            return;
        }

        let frame = panel_frame(ui);
        egui::Panel::top("toolbar")
            .frame(frame)
            .show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status")
            .frame(frame)
            .show(ui, |ui| self.status_bar(ui));
        if !self.state.profiles.is_empty() {
            egui::Panel::right("details")
                .frame(frame)
                // Not resizable: there is nothing to gain from a wider panel,
                // and dragging its edge only snapped back.
                .resizable(false)
                // A fixed width: left to size itself, the panel shrank to
                // its narrowest content and its buttons wrapped unevenly.
                .exact_size(DETAILS_WIDTH)
                .show(ui, |ui| self.details(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            eve_notice(ui, eve_runs);
            self.update_notice(ui);
            if let Some(problem) = &self.state.problem {
                let shown = ui.colored_label(ui.visuals().warn_fg_color, &problem.text);
                if let Some(detail) = &problem.detail {
                    shown.on_hover_text(detail);
                }
                ui.add_space(6.0);
            }
            // The notices above come and go by themselves.
            steady(ui, "files", |ui| {
                if self.state.profiles.is_empty() {
                    self.folder_prompt(ui);
                } else {
                    self.file_table(ui);
                }
            });
        });
    }
}

#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::test_support::{click, harness, harness_with};
    use super::*;
    use crate::list_model::{Sort, SortColumn};
    use crate::services::Services;
    use crate::state::test_support::eve_root;

    #[test]
    fn a_second_window_says_the_app_is_already_open() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::Vec2::from(ALREADY_OPEN_WINDOW_SIZE))
            .build_ui(AlreadyOpen::draw);
        AlreadyOpen::new(&harness.ctx);
        harness.run();
        harness.get_by_label("Clone Bay is already open");
        harness
            .get_by_label("Switch to the window that is open, or close it before opening another.");
        harness.get_by_label("Close").click();
        harness.run();
    }

    #[test]
    fn lists_each_file_with_its_status() {
        let root = eve_root();
        let harness = harness(root.path());
        harness.get_by_label("22");
        harness.get_by_label("11");
        // Only the file that can't be used is marked. Why is shown when it
        // is selected.
        harness.get_by_label("Can't use");
        assert!(harness.query_by_label("OK, 1 section").is_none());
        harness.get_by_label("2 files, 1 can't be used");
        harness.get_by_label(files_view::START_HINT);
    }

    #[test]
    fn clicking_a_row_shows_what_the_file_contains() {
        let root = eve_root();
        let mut harness = harness(root.path());
        click(&mut harness, "11");
        let selected = harness.state().state.selected_row().map(|row| row.entry.id);
        assert_eq!(selected, Some(11));
        harness.get_by_label("core_user_11.dat");
        harness.get_by_label("Account 11");
        harness.get_by_label("Last written by a settings tool.");
        harness.get_by_label(
            "An account file holds the overview, shortcuts, probe formations, sound, graphics and \
             market settings.",
        );
        // What only a technical reader wants is folded away.
        assert!(harness.query_by_label("1 section").is_none());
        click(&mut harness, "Technical details");
        harness.run_steps(30);
        harness.get_by_label("1 section");
        harness.get_by_label("ui");
        harness.get_by_label("0 entries");
        assert!(harness.query_by_label(files_view::START_HINT).is_none());
    }

    #[test]
    fn clicking_a_damaged_file_explains_why_it_cannot_be_used() {
        let root = eve_root();
        let mut harness = harness(root.path());
        click(&mut harness, "22");
        harness.get_by_label("core_char_22.dat");
        let plain =
            "This file is damaged or in a format Clone Bay doesn't know, so it can't be copied or \
             edited. You can restore a backup of it.";
        harness.get_by_label(plain);
        // Chat tabs can be ordered here, so what holds them is named.
        harness.get_by_label(
            "A character file holds the chat channels, window layout, Neocom, info and dock \
             panels, and orbit distances.",
        );
        // The technical reason is there without a pointer to hover with...
        let reason = "Reason: can't decode it (not a marshal stream (bad signature)).";
        assert!(harness.query_by_label(reason).is_none());
        click(&mut harness, "Technical details");
        harness.run_steps(30);
        harness.get_by_label(reason);
        click(&mut harness, "Technical details");
        harness.run_steps(30);
        assert!(harness.query_by_label(reason).is_none());
        // ...and in the tooltip.
        let at = harness.get_by_label(plain).rect().center();
        harness.hover_at(at);
        harness.run_steps(60);
        harness.get_by_label(reason);
    }

    #[test]
    fn clicking_a_column_header_sorts_by_it() {
        let root = eve_root();
        let mut harness = harness(root.path());
        assert_eq!(harness.state().state.sort, Sort::default());
        click(&mut harness, "ID");
        let sort = harness.state().state.sort;
        assert_eq!((sort.column, sort.descending), (SortColumn::Id, false));
        // The header now carries the direction arrow.
        click(&mut harness, "ID \u{2B06}");
        let sort = harness.state().state.sort;
        assert_eq!((sort.column, sort.descending), (SortColumn::Id, true));
    }

    #[test]
    fn the_kind_filter_hides_the_other_kind() {
        let root = eve_root();
        let mut harness = harness(root.path());
        click(&mut harness, "Accounts");
        assert_eq!(harness.state().state.filter, KindFilter::Accounts);
        harness.get_by_label("11");
        assert!(harness.query_by_label("22").is_none());
        click(&mut harness, "Characters");
        harness.get_by_label("22");
        assert!(harness.query_by_label("11").is_none());
    }

    #[test]
    fn rescan_lists_a_file_added_since() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let first = &harness.state().state.rows[0].entry.path;
        let folder = first.parent().unwrap().to_path_buf();
        std::fs::write(folder.join("core_char_77.dat"), b"new").unwrap();
        click(&mut harness, "Rescan");
        assert_eq!(harness.state().state.rows.len(), 3);
        harness.get_by_label("77");
    }

    #[test]
    fn open_folder_shows_the_chosen_profile_folder() {
        let root = eve_root();
        let shown = Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = Arc::clone(&shown);
        let services = Services {
            show_folder: Arc::new(move |folder| {
                record.lock().unwrap().push(folder.to_path_buf());
                Ok(())
            }),
            ..Services::for_tests()
        };
        let mut harness = harness_with(root.path(), services);
        click(&mut harness, "Open folder");
        let profile = harness.state().state.profiles[0].path.clone();
        assert_eq!(*shown.lock().unwrap(), [profile]);
        assert_eq!(harness.state().state.problem, None);
    }

    #[test]
    fn a_folder_that_cannot_be_shown_says_why() {
        let root = eve_root();
        let services = Services {
            show_folder: Arc::new(|_| Err("the folder X isn't there any more".to_owned())),
            ..Services::for_tests()
        };
        let mut harness = harness_with(root.path(), services);
        click(&mut harness, "Open folder");
        harness.get_by_label("Couldn't open the folder: the folder X isn't there any more.");
    }

    /// Right-clicks the row showing `row_label` and returns where, since the
    /// menu opens there.
    fn right_click(harness: &mut test_support::Ui, row_label: &str) -> egui::Pos2 {
        let at = harness.get_by_label(row_label).rect().center();
        harness.get_by_label(row_label).click_secondary();
        test_support::settle(harness);
        at
    }

    /// The menu item `label` in the menu opened at `at`. The panel beside
    /// the list has a button with the same text; the menu's is the one
    /// nearest where the menu opened.
    fn menu_item<'a>(
        harness: &'a test_support::Ui,
        at: egui::Pos2,
        label: &'a str,
    ) -> egui_kittest::Node<'a> {
        harness
            .get_all_by_label(label)
            .min_by(|a, b| {
                let (a, b) = (
                    a.rect().center().distance(at),
                    b.rect().center().distance(at),
                );
                a.total_cmp(&b)
            })
            .unwrap()
    }

    fn choose(harness: &mut test_support::Ui, at: egui::Pos2, label: &str) {
        menu_item(harness, at, label).click();
        test_support::settle(harness);
    }

    #[test]
    fn right_clicking_a_row_selects_it_and_offers_the_panel_buttons() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let at = right_click(&mut harness, "11");
        let selected = harness.state().state.selected_row().map(|row| row.entry.id);
        assert_eq!(selected, Some(11));
        for label in [
            "Mark as main",
            "Copy onto other files",
            "Edit settings",
            "Order overview tabs",
            "Edit probe formations",
            "Restore from a backup",
        ] {
            // Once in the panel, once in the menu.
            assert_eq!(harness.get_all_by_label(label).count(), 2, "{label}");
            assert!(!menu_item(&harness, at, label)
                .accesskit_node()
                .is_disabled());
        }
    }

    #[test]
    fn the_menu_opens_the_chosen_screen() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let at = right_click(&mut harness, "11");
        choose(&mut harness, at, "Edit settings");
        assert!(matches!(harness.state().state.screen, Screen::Edit(_)));
        // The menu closed with the choice.
        assert!(harness.query_by_label("Copy onto other files").is_none());
    }

    #[test]
    fn the_menu_opens_the_tab_and_formation_screens() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let at = right_click(&mut harness, "11");
        choose(&mut harness, at, "Order overview tabs");
        assert!(matches!(harness.state().state.screen, Screen::Tabs(_)));
        harness.state_mut().state.close_screen();
        test_support::settle(&mut harness);
        let at = right_click(&mut harness, "11");
        choose(&mut harness, at, "Edit probe formations");
        assert!(matches!(
            harness.state().state.screen,
            Screen::Formations(_)
        ));
    }

    #[test]
    fn the_menu_acts_on_the_row_right_clicked_not_the_one_selected_before() {
        let root = eve_root();
        let mut harness = harness(root.path());
        click(&mut harness, "22");
        let at = right_click(&mut harness, "11");
        choose(&mut harness, at, "Copy onto other files");
        let Screen::Copy(_) = &harness.state().state.screen else {
            panic!("the copy screen should be open");
        };
        assert_eq!(
            harness.state().state.selected_row().map(|row| row.entry.id),
            Some(11)
        );
    }

    #[test]
    fn mark_as_main_in_the_menu_marks_the_file() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let at = right_click(&mut harness, "11");
        choose(&mut harness, at, "Mark as main");
        assert_eq!(harness.state().state.main_of(FileKind::Account), Some(11));
        assert!(harness.query_by_label("Edit settings").is_some());
        assert_eq!(harness.get_all_by_label("Edit settings").count(), 1);
    }

    #[test]
    fn a_damaged_file_can_only_be_restored_from_the_menu() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let at = right_click(&mut harness, "22");
        for label in ["Copy onto other files", "Edit settings", "Order chat tabs"] {
            assert!(
                menu_item(&harness, at, label)
                    .accesskit_node()
                    .is_disabled(),
                "{label}"
            );
        }
        assert!(harness.query_by_label("Edit probe formations").is_none());
        choose(&mut harness, at, "Restore from a backup");
        assert!(matches!(harness.state().state.screen, Screen::Restore(_)));
    }

    #[test]
    fn a_files_buttons_are_one_to_a_row_and_the_same_width() {
        let root = eve_root();
        let mut harness = harness(root.path());
        // The damaged character file: its buttons used to share a row.
        click(&mut harness, "22");
        let rects: Vec<egui::Rect> = [
            "Copy onto other files",
            "Edit settings",
            "Order chat tabs",
            "Restore from a backup",
        ]
        .iter()
        .map(|label| harness.get_by_label(label).rect())
        .collect();
        for pair in rects.windows(2) {
            assert!(pair[1].top() >= pair[0].bottom(), "{pair:?} share a row");
            assert_eq!(pair[0].left(), pair[1].left());
            assert_eq!(pair[0].width(), pair[1].width());
        }
    }

    /// The size and position the app asked for on the last frame, if any.
    fn placement_asked(harness: &test_support::Ui) -> (Option<egui::Vec2>, Option<egui::Pos2>) {
        let commands = harness
            .output()
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|output| output.commands.clone())
            .unwrap_or_default();
        let size = commands.iter().find_map(|command| match command {
            egui::ViewportCommand::InnerSize(size) => Some(*size),
            _ => None,
        });
        let position = commands.iter().find_map(|command| match command {
            egui::ViewportCommand::OuterPosition(position) => Some(*position),
            _ => None,
        });
        (size, position)
    }

    #[test]
    fn the_window_opens_at_the_screens_full_height_once() {
        let root = eve_root();
        let mut harness = harness(root.path());
        // Until the screen's size is known, the window is left alone.
        assert_eq!(placement_asked(&harness), (None, None));

        harness
            .input_mut()
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .monitor_size = Some(egui::vec2(1920.0, 1080.0));
        harness.step();
        assert_eq!(
            placement_asked(&harness),
            (
                Some(egui::vec2(1560.0, 995.0)),
                Some(egui::pos2(180.0, 0.0))
            )
        );
        // Once only: the user's own moving and resizing is left alone.
        test_support::settle(&mut harness);
        assert_eq!(placement_asked(&harness), (None, None));
    }

    #[test]
    fn a_backup_folder_is_refused_with_a_plain_reason() {
        let root = tempfile::tempdir().unwrap();
        let run = root
            .path()
            .join("settings_Default")
            .join("clone-bay-backups")
            .join("20261031-120000");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(
            run.join("core_char_1.dat"),
            crate::state::test_support::SMALL_SETTINGS,
        )
        .unwrap();
        let harness = harness(&run);
        assert!(harness.state().state.rows.is_empty());
        harness.get_by_label(
            "This is a Clone Bay backup folder, and backups can't be changed here. Open the \
             profile folder it belongs to, and use Restore to bring a backup back.",
        );
    }

    #[test]
    fn with_no_settings_found_it_asks_for_a_folder() {
        let empty = tempfile::tempdir().unwrap();
        let mut harness = harness(empty.path());
        // Nothing to search or filter, so neither is offered.
        for label in ["Search name, label or ID", "All", "Characters", "Accounts"] {
            assert!(harness.query_by_label(label).is_none(), "{label}");
        }
        harness.get_by_label("Folder that holds your EVE settings:");
        harness.get_by_label("Open");
        assert!(harness.query_by_label(files_view::START_HINT).is_none());
        let said = "No EVE settings found. Start EVE once, or choose the folder yourself.";
        let at = harness.get_by_label(said).rect().center();
        harness.hover_at(at);
        harness.run_steps(60);
        let why = format!("There are no EVE settings in {}.", empty.path().display());
        harness.get_by_label(&why);

        // Giving the folder right there is all it takes.
        let root = eve_root();
        harness.state_mut().state.folder_input = root.path().display().to_string();
        click(&mut harness, "Open");
        assert_eq!(harness.state().state.rows.len(), 2);
        assert!(harness.query_by_label(said).is_none());
        harness.get_by_label("Search name, label or ID");
        harness.get_by_label("Accounts");
    }

    #[test]
    fn rescan_looks_for_a_folder_again_once_eve_has_been_started() {
        let root = tempfile::tempdir().unwrap();
        let mut harness = harness(root.path());
        assert!(harness.state().state.profiles.is_empty());
        let profile = root.path().join("c_eve_tq_tranquility/settings_Default");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join("core_user_11.dat"), b"x").unwrap();
        click(&mut harness, "Rescan");
        assert_eq!(harness.state().state.rows.len(), 1);

        // With no folder to look in there is nothing to press.
        let empty = tempfile::tempdir().unwrap();
        let mut harness = test_support::harness(empty.path());
        harness.state_mut().state.folder_input = "  ".to_owned();
        test_support::settle(&mut harness);
        assert!(harness
            .get_by_label("Rescan")
            .accesskit_node()
            .is_disabled());
    }

    #[test]
    fn the_profile_menu_names_the_server_and_its_tooltip_the_folder() {
        let root = eve_root();
        let mut harness = harness(root.path());
        let shown = "Default  (Tranquility)";
        let menu = |harness: &test_support::Ui| {
            harness
                .get_all_by_value(shown)
                .next()
                .unwrap()
                .rect()
                .center()
        };
        let at = menu(&harness);
        harness.hover_at(at);
        harness.run_steps(60);
        harness.get_by_label("c_eve_tq_tranquility");
        harness.drag_at(at);
        harness.drop_at(at);
        test_support::settle(&mut harness);
        click(&mut harness, "alt  (Tranquility)");
        assert_eq!(harness.state().state.selected_profile, Some(1));
    }
}
