//! Tests of the two lists of files used from the keyboard, in the real UI.

use std::fs;

use clone_bay_core::discovery::FileKind;
use eframe::egui::{self, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};

use crate::app::test_support::{click, harness_with, press_esc, settle, shows, Ui};
use crate::list_keys::List;
use crate::list_model::SortColumn;
use crate::services::Services;
use crate::state::test_support::SMALL_SETTINGS;
use crate::theme;

/// Accounts 101 to 140, listed by ID, in a window too short for them all.
fn app() -> (tempfile::TempDir, Ui) {
    let dir = tempfile::tempdir().unwrap();
    for id in 101..=140 {
        fs::write(
            dir.path().join(format!("core_user_{id}.dat")),
            SMALL_SETTINGS,
        )
        .unwrap();
    }
    let mut ui = harness_with(dir.path(), Services::for_tests());
    ui.set_size(egui::vec2(1000.0, 500.0));
    settle(&mut ui);
    click(&mut ui, "ID");
    (dir, ui)
}

fn press(ui: &mut Ui, key: Key) {
    ui.key_press(key);
    settle(ui);
}

fn tab(ui: &mut Ui, back: bool) {
    let held = if back {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    ui.key_press_modifiers(held, Key::Tab);
    settle(ui);
}

fn focused(ui: &Ui) -> Option<egui::Id> {
    ui.ctx.memory(|memory| memory.focused())
}

fn on(ui: &Ui, list: List) -> bool {
    focused(ui) == Some(list.id())
}

fn focus(ui: &mut Ui, list: List) {
    ui.ctx.memory_mut(|memory| memory.request_focus(list.id()));
    settle(ui);
}

fn selected(ui: &Ui) -> Option<u64> {
    ui.state().state.selected_row().map(|row| row.entry.id)
}

/// Whether the row showing `id` is inside the part of the window its list
/// shows rows in.
fn in_view(ui: &Ui, id: u64, list: List) -> bool {
    let rows = ui.get_by_label(list.name()).rect().expand(1.0);
    ui.query_by_label(&id.to_string())
        .is_some_and(|row| rows.y_range().contains_range(row.rect().y_range()))
}

/// The accent-coloured outlines thick enough to be a list's, as drawn on the
/// last frame.
fn outlines(ui: &Ui) -> Vec<egui::Rect> {
    ui.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) if shape.stroke == egui::Stroke::new(2.0, theme::ACCENT) => {
                Some(shape.rect)
            }
            _ => None,
        })
        .collect()
}

trait ContainsRange {
    fn contains_range(&self, other: egui::Rangef) -> bool;
}

impl ContainsRange for egui::Rangef {
    fn contains_range(&self, other: egui::Rangef) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }
}

/// Presses Tab until `list` has the keyboard. Returns how many presses it
/// took.
fn tab_to(ui: &mut Ui, list: List) -> usize {
    for presses in 1..40 {
        tab(ui, false);
        if on(ui, list) {
            return presses;
        }
    }
    panic!("Tab never reached the list");
}

#[test]
fn the_file_list_is_one_tab_stop_after_its_headers() {
    let (_dir, mut ui) = app();
    // Start from the search box: three filters, About, five headers, the
    // list.
    let search = ui.get_by_label("Search name, label or ID").rect().center();
    ui.hover_at(search);
    ui.drag_at(search);
    ui.drop_at(search);
    settle(&mut ui);
    assert_eq!(tab_to(&mut ui, List::Files), 10);

    // Back leads to the last header, which works from the keyboard, and
    // forward to the list again.
    tab(&mut ui, true);
    press(&mut ui, Key::Enter);
    assert_eq!(ui.state().state.sort.column, SortColumn::Modified);
    tab(&mut ui, false);
    assert!(on(&ui, List::Files));
    // One more leaves the list altogether.
    tab(&mut ui, false);
    assert!(!on(&ui, List::Files));
    let next = focused(&ui);
    tab(&mut ui, true);
    assert!(
        on(&ui, List::Files),
        "{next:?} doesn't lead back to the list"
    );
}

#[test]
fn the_arrow_keys_move_the_selection_and_keep_it_in_view() {
    let (_dir, mut ui) = app();
    focus(&mut ui, List::Files);
    assert_eq!(selected(&ui), None);
    // It starts on the first row.
    press(&mut ui, Key::ArrowDown);
    assert_eq!(selected(&ui), Some(102));
    press(&mut ui, Key::ArrowDown);
    press(&mut ui, Key::ArrowUp);
    assert_eq!(selected(&ui), Some(102));
    // The panel beside the list follows.
    assert!(shows(&ui, "core_user_102.dat"));

    assert!(!shows(&ui, "140"));
    press(&mut ui, Key::End);
    assert_eq!(selected(&ui), Some(140));
    assert!(in_view(&ui, 140, List::Files));
    press(&mut ui, Key::ArrowDown);
    assert_eq!(selected(&ui), Some(140));

    // A page is about as many rows as fit, and stays in view.
    press(&mut ui, Key::PageUp);
    let after_a_page = selected(&ui).unwrap();
    assert!((120..=135).contains(&after_a_page), "{after_a_page}");
    assert!(in_view(&ui, after_a_page, List::Files));
    press(&mut ui, Key::PageDown);
    assert_eq!(selected(&ui), Some(140));

    press(&mut ui, Key::Home);
    assert_eq!(selected(&ui), Some(101));
    assert!(in_view(&ui, 101, List::Files));
    for _ in 0..20 {
        press(&mut ui, Key::ArrowDown);
        assert!(in_view(&ui, selected(&ui).unwrap(), List::Files));
    }
    assert_eq!(selected(&ui), Some(121));
    assert!(on(&ui, List::Files));
}

#[test]
fn an_arrow_key_straight_after_tab_already_moves_the_selection() {
    // Both keys in consecutive frames, with none drawn in between.
    let (_dir, mut ui) = app();
    tab_to(&mut ui, List::Files);
    tab(&mut ui, true);
    ui.key_press_modifiers(Modifiers::NONE, Key::Tab);
    ui.step();
    ui.key_press(Key::ArrowDown);
    settle(&mut ui);
    assert_eq!(selected(&ui), Some(102));
    assert!(on(&ui, List::Files));
}

/// Whether the only outline drawn is round the row showing `id`.
fn outlined(ui: &Ui, id: u64) -> bool {
    let [outline] = outlines(ui)[..] else {
        return false;
    };
    let row = ui.get_all_by_label(&id.to_string()).next().unwrap().rect();
    outline.contains_rect(row) && outline.height() < 40.0
}

fn right_click(ui: &mut Ui, label: &str) {
    let at = ui.get_by_label(label).rect().center();
    ui.hover_at(at);
    ui.step();
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        ui.step();
    }
    settle(ui);
}

fn popup_open(ui: &Ui) -> bool {
    egui::Popup::is_any_open(&ui.ctx)
}

#[test]
fn tab_brings_the_keyboard_to_the_first_row_without_selecting_it() {
    let (_dir, mut ui) = app();
    // Scrolled away from it with the mouse.
    let list = ui.get_by_label(List::Files.name()).rect().center();
    ui.hover_at(list);
    ui.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -100.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    ui.run_steps(30);
    assert!(!in_view(&ui, 101, List::Files));

    tab_to(&mut ui, List::Files);
    assert!(in_view(&ui, 101, List::Files));
    assert!(outlined(&ui, 101));
    assert_eq!(selected(&ui), None);
    let value = |ui: &Ui| ui.get_by_label(List::Files.name()).value();
    assert_eq!(value(&ui).as_deref(), Some("Account 101, not selected"));
    // Space selects it.
    press(&mut ui, Key::Space);
    assert_eq!(selected(&ui), Some(101));
    assert_eq!(value(&ui).as_deref(), Some("Account 101"));
}

#[test]
fn tab_brings_the_keyboard_to_the_selected_row_unless_it_is_searched_away() {
    let (_dir, mut ui) = app();
    let path = |ui: &Ui, id: u64| {
        let rows = &ui.state().state.rows;
        let row = rows.iter().find(|row| row.entry.id == id).unwrap();
        row.entry.path.clone()
    };
    ui.state_mut().state.selected_file = Some(path(&ui, 135));
    settle(&mut ui);
    assert!(!in_view(&ui, 135, List::Files));
    tab_to(&mut ui, List::Files);
    assert!(in_view(&ui, 135, List::Files));
    assert!(outlined(&ui, 135));

    ui.state_mut().state.search = "12".to_owned();
    settle(&mut ui);
    assert!(outlined(&ui, 112));
    assert_eq!(selected(&ui), Some(135), "still the one selected");
    press(&mut ui, Key::ArrowDown);
    assert_eq!(selected(&ui), Some(120));
}

#[test]
fn keys_do_not_move_the_list_behind_an_open_menu() {
    let (_dir, mut ui) = app();
    right_click(&mut ui, "103");
    assert!(popup_open(&ui) && on(&ui, List::Files));
    for key in [Key::ArrowDown, Key::End, Key::Space] {
        focus(&mut ui, List::Files);
        press(&mut ui, key);
        assert!(popup_open(&ui), "{key:?}");
        assert_eq!(selected(&ui), Some(103), "{key:?}");
    }

    // The menu is about its own row even if the selection has moved.
    let other = ui.state().state.rows.iter().find(|row| row.entry.id == 105);
    let other = other.unwrap().entry.path.clone();
    ui.state_mut().state.selected_file = Some(other);
    settle(&mut ui);
    // The menu is over the list, left of the panel that offers the same.
    let at = ui
        .get_all_by_label("Mark as main")
        .map(|node| node.rect().center())
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap();
    ui.hover_at(at);
    ui.drag_at(at);
    ui.drop_at(at);
    settle(&mut ui);
    let state = &ui.state().state;
    assert_eq!(state.main_of(FileKind::Account), Some(103));
    assert_eq!(selected(&ui), Some(103));
}

#[test]
fn keys_do_not_move_the_list_behind_the_open_profile_list() {
    let (_dir, mut ui) = app();
    click(&mut ui, "103");
    click(&mut ui, "Profile");
    assert!(popup_open(&ui));
    focus(&mut ui, List::Files);
    press(&mut ui, Key::ArrowDown);
    assert_eq!(selected(&ui), Some(103));
}

#[test]
fn holding_space_ticks_once() {
    let (_dir, mut ui) = app();
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    click(&mut ui, "ID");
    focus(&mut ui, List::Targets);
    let space = |ui: &mut Ui, pressed: bool| {
        ui.event(egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed,
            repeat: false, // egui works this out itself
            modifiers: Modifiers::NONE,
        });
        ui.step();
    };
    for _ in 0..4 {
        space(&mut ui, true);
        assert_eq!(ticked(&ui), [102]);
    }
    // Let go and pressed again, it unticks.
    space(&mut ui, false);
    space(&mut ui, true);
    assert!(ticked(&ui).is_empty());
}

#[test]
fn the_row_with_the_keyboard_is_outlined() {
    let (_dir, mut ui) = app();
    ui.state_mut().state.selected_file = Some(ui.state().state.rows[0].entry.path.clone());
    settle(&mut ui);
    assert!(
        outlines(&ui).is_empty(),
        "the list doesn't have the keyboard"
    );
    focus(&mut ui, List::Files);
    press(&mut ui, Key::Home);
    press(&mut ui, Key::ArrowDown);
    let [outline] = outlines(&ui)[..] else {
        panic!("{:?}", outlines(&ui));
    };
    let row = ui.get_all_by_label("102").next().unwrap().rect();
    assert!(outline.contains_rect(row), "{outline:?} {row:?}");
    assert!(
        outline.height() < 40.0 && outline.width() > 500.0,
        "{outline:?}"
    );

    // In a window too narrow for the columns it still closes at the sides.
    ui.set_size(egui::vec2(720.0, 500.0));
    settle(&mut ui);
    let list = ui.get_by_label(List::Files.name()).rect();
    let [outline] = outlines(&ui)[..] else {
        panic!("{:?}", outlines(&ui));
    };
    assert!(list.right() > 420.0, "the table is wider than its room");
    assert!(outline.right() <= 420.0, "{outline:?}");

    // With the row scrolled out of sight the list itself is outlined.
    ui.hover_at(egui::pos2(200.0, list.center().y));
    ui.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -100.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    ui.run_steps(30);
    let [outline] = outlines(&ui)[..] else {
        panic!("{:?}", outlines(&ui));
    };
    assert!(outline.height() > 100.0, "{outline:?}");
}

#[test]
fn keys_pressed_in_a_text_box_do_not_move_the_list() {
    let (_dir, mut ui) = app();
    click(&mut ui, "103");
    let search = ui.get_by_label("Search name, label or ID").rect().center();
    ui.hover_at(search);
    ui.drag_at(search);
    ui.drop_at(search);
    settle(&mut ui);
    ui.event(egui::Event::Text("1".to_owned()));
    settle(&mut ui);
    assert_eq!(ui.state().state.search, "1");
    for key in [
        Key::ArrowDown,
        Key::End,
        Key::Home,
        Key::PageDown,
        Key::Space,
    ] {
        press(&mut ui, key);
        assert_eq!(selected(&ui), Some(103), "{key:?}");
    }
}

#[test]
fn clicking_a_row_lets_the_arrow_keys_carry_on_from_it() {
    let (_dir, mut ui) = app();
    click(&mut ui, "104");
    press(&mut ui, Key::ArrowDown);
    assert_eq!(selected(&ui), Some(105));
}

fn ticked(ui: &Ui) -> Vec<u64> {
    let flow = ui.state().state.copy().unwrap();
    let ticked = flow.candidates.iter().filter(|candidate| candidate.ticked);
    let mut ids: Vec<u64> = ticked.map(|candidate| candidate.entry.id).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn files_to_copy_onto_are_ticked_from_the_keyboard() {
    let (_dir, mut ui) = app();
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    click(&mut ui, "ID");
    // One stop: the search box, two buttons, four headers, then the list.
    let search = ui.get_by_label("Search name, label or ID").rect().center();
    ui.hover_at(search);
    ui.drag_at(search);
    ui.drop_at(search);
    settle(&mut ui);
    assert_eq!(tab_to(&mut ui, List::Targets), 7);

    // It starts on the first row, with the outline to show it.
    assert!(outlined(&ui, 102));
    assert!(ticked(&ui).is_empty(), "arriving ticks nothing");
    press(&mut ui, Key::Space);
    assert_eq!(ticked(&ui), [102]);
    press(&mut ui, Key::ArrowDown);
    assert_eq!(ticked(&ui), [102], "moving ticks nothing");
    press(&mut ui, Key::End);
    assert!(in_view(&ui, 140, List::Targets));
    assert_eq!(outlines(&ui).len(), 1);
    press(&mut ui, Key::Space);
    assert_eq!(ticked(&ui), [102, 140]);
    press(&mut ui, Key::Space);
    assert_eq!(ticked(&ui), [102]);
    // A screen reader is told which row it is and whether it is ticked.
    let list = ui.get_by_label(List::Targets.name());
    assert_eq!(list.value().as_deref(), Some("Account 140, not ticked"));

    // One more Tab leaves the list, for the buttons at the bottom.
    tab(&mut ui, false);
    assert!(!on(&ui, List::Targets));
}

#[test]
fn clicking_a_file_to_copy_onto_lets_the_arrow_keys_carry_on_from_it() {
    let (_dir, mut ui) = app();
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    click(&mut ui, "ID");
    click(&mut ui, "105");
    press(&mut ui, Key::ArrowDown);
    assert!(outlined(&ui, 106));
    press(&mut ui, Key::Space);
    assert_eq!(ticked(&ui), [105, 106]);
}

#[test]
fn page_down_moves_by_the_rows_that_fit() {
    let (_dir, mut ui) = app();
    focus(&mut ui, List::Files);
    for height in [400.0, 500.0, 700.0] {
        ui.set_size(egui::vec2(1000.0, height));
        settle(&mut ui);
        press(&mut ui, Key::Home);
        let top = |ui: &Ui, id: u64| ui.get_by_label(&id.to_string()).rect().top();
        let row = top(&ui, 102) - top(&ui, 101);
        let rows = ui.get_by_label(List::Files.name()).rect().height();
        // The last row has no space under it to make room for.
        let fit = (rows / row).floor() as u64;
        press(&mut ui, Key::PageDown);
        assert_eq!(selected(&ui), Some(101 + fit), "{rows} high, {row} a row");
    }
}

#[test]
fn a_row_searched_away_cannot_be_ticked_from_the_keyboard() {
    let (_dir, mut ui) = app();
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    click(&mut ui, "ID");
    click(&mut ui, "102");
    assert_eq!(ticked(&ui), [102]);
    ui.state_mut().state.copy_mut().unwrap().search = "14".to_owned();
    settle(&mut ui);
    // The keyboard is on the first row still listed.
    assert!(outlined(&ui, 114));
    press(&mut ui, Key::Space);
    assert_eq!(ticked(&ui), [102, 114]);
}

#[test]
fn esc_still_leaves_the_copy_screen_after_clicking_a_row() {
    let (_dir, mut ui) = app();
    click(&mut ui, "101");
    click(&mut ui, "Copy onto other files");
    click(&mut ui, "ID");
    click(&mut ui, "102");
    assert!(on(&ui, List::Targets));
    press_esc(&mut ui);
    assert!(ui.state().state.copy().is_none());
}

#[test]
fn the_profile_list_and_the_text_boxes_have_names_for_screen_readers() {
    use eframe::egui::accesskit::Role;
    let (_dir, mut ui) = app();
    click(&mut ui, "102");
    let role = |label: &str| ui.get_by_label(label).accesskit_node().role();
    assert_eq!(role("Profile"), Role::ComboBox);
    assert_eq!(role("Search name, label or ID"), Role::TextInput);
    assert_eq!(role("Account label"), Role::TextInput);
    let list = ui.get_by_label(List::Files.name());
    assert_eq!(list.accesskit_node().role(), Role::ListBox);
    assert_eq!(list.value().as_deref(), Some("Account 102"));

    let empty = tempfile::tempdir().unwrap();
    let ui = harness_with(empty.path(), Services::for_tests());
    let folder = ui.get_by_label("Folder that holds your EVE settings:");
    assert_eq!(folder.accesskit_node().role(), Role::TextInput);
}

#[test]
fn the_outline_leaves_the_start_of_a_row_clear() {
    const CLEAR: f32 = 4.0;
    let (_dir, mut ui) = app();
    click(&mut ui, "101");
    let [outline] = outlines(&ui)[..] else {
        panic!("one outline")
    };
    let starts: Vec<f32> = ui
        .get_all_by_label("no label")
        .map(|name| name.rect().min.x)
        .collect();
    assert!(starts.iter().all(|x| *x >= outline.min.x + CLEAR));
    // The column's title stays above the names.
    assert_eq!(ui.get_by_label("Name").rect().min.x, starts[0]);

    // The copy screen's rows start with a tick box.
    click(&mut ui, "Copy onto other files");
    click(&mut ui, "ID");
    focus(&mut ui, List::Targets);
    let [outline] = outlines(&ui)[..] else {
        panic!("one outline")
    };
    let tick = ui
        .get_all_by_role(egui::accesskit::Role::CheckBox)
        .map(|tick| tick.rect())
        .find(|tick| outline.y_range().contains(tick.center().y))
        .unwrap();
    assert!(tick.min.x >= outline.min.x + CLEAR, "{tick} {outline}");
}
