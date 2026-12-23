//! Drawing the tab order screen. All decisions live in `tab_flow`.

use clone_bay_core::discovery::FileKind;
use clone_bay_core::tab_order::TabLayout;
use eframe::egui;

use crate::list_model::{screen_title, tabs_button_label};
use crate::saving::BACKED_UP_DETAIL;
use crate::tab_flow::TabFlow;
use crate::widgets::Request;
use crate::widgets::{
    footer, named, problem_line, save_buttons, save_messages, section, SaveButton,
};

/// The width kept for a tab's name, so the buttons line up.
const NAME_WIDTH: f32 = 260.0;

/// The heading of the screen: what the button that opens it says, and whose
/// tabs these are.
pub fn title(flow: &TabFlow) -> String {
    let what = format!("{} for", tabs_button_label(flow.entry.kind));
    screen_title(&what, &flow.entry, flow.name.as_deref())
}

/// One line under the heading saying what the lists are.
pub fn explanation(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Account => {
            "Each box is one overview window. Its first tab here is the one furthest left in the \
             game. Move a tab with Left and Right."
        }
        FileKind::Character => {
            "Each box is one chat window. Its first channel here is the one furthest left in the \
             game. Move a channel with Left and Right."
        }
    }
}

/// What to say when a file holds no tabs to put in order.
pub fn nothing_to_order(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Account => "This file doesn't store any overview windows yet.",
        FileKind::Character => "This file doesn't store any chat channels in a chat window yet.",
    }
}

/// The line about which tab is selected when the game opens.
pub fn opens_on_text(position: i64) -> String {
    if position == 0 {
        "Overview windows open on their first tab.".to_owned()
    } else {
        format!(
            "Overview windows open on tab {} of each window, not the first.",
            position + 1
        )
    }
}

/// Something the user pressed in the lists.
enum Move {
    Left(usize, usize),
    Right(usize, usize),
    ToGroup(usize, usize, usize),
}

pub fn draw(ui: &mut egui::Ui, flow: &mut TabFlow) -> Request {
    let mut request = Request::None;
    let kind = flow.entry.kind;
    ui.add_space(4.0);
    ui.heading(egui::RichText::new(title(flow)).strong());
    ui.add_space(6.0);

    // The messages and buttons first, so they keep their place at the
    // bottom of the window (see `footer`).
    footer(ui, |ui| {
        problem_line(ui, flow.problem.as_deref());
        let saved = flow.saving.saved_text();
        save_messages(ui, &mut flow.saving, saved, Some(BACKED_UP_DETAIL));
        let unsaved = flow.is_dirty().then(|| "New order not saved".to_owned());
        match save_buttons(ui, flow.busy(), flow.can_save(), flow.is_dirty(), unsaved) {
            Some(SaveButton::Save) => flow.save(),
            Some(SaveButton::Discard) => flow.discard(),
            Some(SaveButton::Back) => request = Request::Close,
            None => {}
        }
    });
    let mut pressed = None;
    let mut first_tab = false;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let Some(layout) = &flow.layout else {
                return;
            };
            if layout.is_empty() {
                ui.label(nothing_to_order(kind));
                return;
            }
            ui.label(explanation(kind));
            ui.add_space(8.0);
            if let Some(position) = layout.opens_on {
                ui.horizontal(|ui| {
                    ui.label(opens_on_text(position));
                    if position != 0 && ui.button("Open on the first tab").clicked() {
                        first_tab = true;
                    }
                });
                ui.add_space(8.0);
            }
            for group in 0..layout.groups.len() {
                section(ui, Some(&layout.groups[group].title), |ui| {
                    pressed = pressed.take().or(tab_rows(ui, layout, group));
                });
            }
        });
    match pressed {
        Some(Move::Left(group, tab)) => flow.move_left(group, tab),
        Some(Move::Right(group, tab)) => flow.move_right(group, tab),
        Some(Move::ToGroup(group, tab, to)) => flow.move_to_group(group, tab, to),
        None => {}
    }
    if first_tab {
        flow.open_on_first_tab();
    }
    request
}

/// What a screen reader says for the button that moves a tab.
pub fn move_name(tab: &str, direction: &str) -> String {
    format!("Move {tab} {direction}")
}

/// Draws the tabs of one group. Returns what was pressed, if anything.
fn tab_rows(ui: &mut egui::Ui, layout: &TabLayout, group: usize) -> Option<Move> {
    let mut pressed = None;
    let tabs = &layout.groups[group].tabs;
    if tabs.is_empty() {
        ui.weak("No tabs");
    }
    for (index, tab) in tabs.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(NAME_WIDTH, ui.spacing().interact_size.y),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(NAME_WIDTH);
                    ui.add(egui::Label::new(format!("{}. {}", index + 1, tab.label)).truncate());
                },
            );
            let left = ui.add_enabled(index > 0, egui::Button::new("Left"));
            if named(left, &move_name(&tab.label, "left")).clicked() {
                pressed = Some(Move::Left(group, index));
            }
            let right = ui.add_enabled(index + 1 < tabs.len(), egui::Button::new("Right"));
            if named(right, &move_name(&tab.label, "right")).clicked() {
                pressed = Some(Move::Right(group, index));
            }
            if layout.can_move_between_groups() && layout.groups.len() > 1 {
                let movable = tabs.len() > 1;
                ui.add_enabled_ui(movable, |ui| {
                    ui.menu_button("Move to", |ui| {
                        for to in 0..layout.groups.len() {
                            if layout.can_move_to_group(group, index, to)
                                && ui.button(&layout.groups[to].title).clicked()
                            {
                                pressed = Some(Move::ToGroup(group, index, to));
                            }
                        }
                    });
                });
            }
        });
    }
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selected_tab_is_counted_from_one_for_the_user() {
        assert_eq!(
            opens_on_text(0),
            "Overview windows open on their first tab."
        );
        assert_eq!(
            opens_on_text(1),
            "Overview windows open on tab 2 of each window, not the first."
        );
    }

    #[test]
    fn each_kind_of_file_has_its_own_wording() {
        assert!(explanation(FileKind::Account).contains("overview window"));
        assert!(explanation(FileKind::Character).contains("chat window"));
        assert!(nothing_to_order(FileKind::Account).contains("overview"));
        assert!(nothing_to_order(FileKind::Character).contains("chat"));
    }
}
