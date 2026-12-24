//! Drawing the probe formation editor. All decisions live in
//! `formation_flow` and in the core crate.

use clone_bay_core::formations::{Direction, Preset, View, AU, KM, MAX_PROBES, RANGE_OPTIONS};
use eframe::egui;
use egui_extras::{Size, StripBuilder};

use crate::formation_flow::{
    balance_note, nudged, parse_degrees, parse_distance_km, parse_factor, parse_km, range_label,
    type_coordinate, type_distance, FormationFlow, Step, Typing, NUDGE,
};
use crate::list_model::screen_title;
use crate::list_model::{counted, format_decimal};
use crate::save_lock::{add_enabled, SaveLock};
use crate::saving::BACKED_UP_DETAIL;
use crate::viewer::{self, Camera, Picked};
use crate::widgets::Request;
use crate::widgets::{
    footer, named, never_saved, problem_line, save_buttons, save_messages, typed_number,
    unfinished_number, SaveButton, Typed,
};

/// How much of the room under the list the picture takes, each way, within
/// the sizes below.
const VIEW_SHARE: f32 = 0.9;
const VIEW_MIN_HEIGHT: f32 = 180.0;
const VIEW_MAX_HEIGHT: f32 = 900.0;
const VIEW_MAX_WIDTH: f32 = 900.0;

/// The heading of the editor: whose formations these are.
pub fn title(flow: &FormationFlow) -> String {
    screen_title("Probe formations for", &flow.entry, flow.name.as_deref())
}

/// The buttons either side of a coordinate: the left one lowers the number,
/// the right one raises it.
const MINUS: &str = "\u{2212}";
const PLUS: &str = "+";

/// The room a probe's whole row takes, with the scroll bar beside it.
const EDITOR_WIDTH: f32 = 724.0;
/// The least room for the list of formations and the picture.
const LIST_MIN_WIDTH: f32 = 280.0;

/// How wide the list of formations is, out of `total`: half, but less when
/// the table of probes needs the room more.
fn list_width(total: f32) -> f32 {
    (total / 2.0).min((total - EDITOR_WIDTH).max(LIST_MIN_WIDTH))
}

/// What "Balance" and "Centre" do, shown when the pointer rests on them.
const BALANCE_HINT: &str = "Keeps your probes where they are and adds one counterweight probe \
                            opposite them, so the formation launches where it is drawn. If all \
                            eight probes are used, the last one is moved to be the counterweight.";
const CENTRE_HINT: &str = "Adds no probe. Moves every probe by the same amount so the formation \
                           launches where it is drawn. The shape stays the same; only the \
                           numbers shift.";

/// The width of the boxes for a scale factor and a number of degrees.
const TOOL_BOX_WIDTH: f32 = 56.0;

/// How the side a turn is seen from is named in its list.
pub fn view_label(view: View) -> &'static str {
    match view {
        View::Above => "above",
        View::South => "the south",
        View::East => "the east",
    }
}

/// The width of a position or distance box: room for a minus sign, five
/// digits and three decimals of kilometres. With the range list at
/// `RANGE_BOX_WIDTH`, a probe's whole row still fits the window at the size
/// it opens at.
pub const COORDINATE_BOX_WIDTH: f32 = 84.0;

/// The width of a probe's scan range list: room for "0.25 AU".
const RANGE_BOX_WIDTH: f32 = 64.0;

pub fn draw(ui: &mut egui::Ui, flow: &mut FormationFlow) -> Request {
    let mut request = Request::None;
    let mut save = false;
    let lock = SaveLock::new(ui, flow.busy());
    ui.add_space(4.0);
    ui.heading(egui::RichText::new(title(flow)).strong());
    ui.add_space(6.0);

    // Ctrl+Z, and Ctrl+Y or Ctrl+Shift+Z, unless a text box is being typed
    // in, which has an undo of its own.
    if ui.memory(|memory| memory.focused().is_none()) {
        let command = egui::Modifiers::COMMAND;
        let redo = ui.input_mut(|input| {
            input.consume_key(command | egui::Modifiers::SHIFT, egui::Key::Z)
                || input.consume_key(command, egui::Key::Y)
        });
        if redo {
            flow.redo();
        } else if ui.input_mut(|input| input.consume_key(command, egui::Key::Z)) {
            flow.undo();
        }
    }

    // The messages and buttons first, so they keep their place at the
    // bottom of the window (see `footer`).
    footer(ui, |ui| {
        problem_line(ui, flow.problem.as_deref());
        if let Some(invalid) = flow.invalid() {
            ui.colored_label(ui.visuals().warn_fg_color, format!("{invalid}."));
        }
        if let Some(note) = &flow.share_note {
            ui.label(format!("{note}."));
        }
        let saved = flow.saving.saved_text();
        save_messages(ui, &mut flow.saving, saved, Some(BACKED_UP_DETAIL));
        let unsaved = flow.is_dirty().then(|| "Changes not saved".to_owned());
        match save_buttons(ui, flow.busy(), flow.can_save(), flow.is_dirty(), unsaved) {
            Some(SaveButton::Save) => save = true,
            Some(SaveButton::Discard) => flow.discard(),
            Some(SaveButton::Back) => request = Request::Close,
            None => {}
        }
    });

    // Whatever this frame changes becomes one step that Undo can take back.
    let before = flow.formations.clone();
    let mut typing = Typing::No;
    let mut step = None;
    let body_height = ui.available_height();
    if flow.readable() {
        let list_width = list_width(ui.available_width());
        StripBuilder::new(ui)
            .size(Size::exact(list_width))
            .size(Size::remainder())
            .horizontal(|mut strip| {
                // Scrolls when the window is too short for the list and the
                // picture, so neither is drawn over the buttons.
                strip.cell(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("formation list")
                        .max_height(body_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            formation_list(ui, flow, lock);
                            ui.add_space(10.0);
                            picture(ui, flow, body_height);
                        });
                });
                // Both ways: in a narrow window a probe's row is wider than
                // its half. The bars are always in sight then, as nothing
                // else shows that there is more.
                strip.cell(|ui| {
                    ui.spacing_mut().scroll = visible_bars();
                    egui::ScrollArea::both()
                        .id_salt("formation")
                        .max_height(body_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            lock.apply(ui);
                            formation_editor(ui, flow, &mut typing, &mut step);
                        });
                });
            });
    }
    let now = ui.input(|input| input.time);
    flow.finish_frame(before, typing, step, now);
    flow.unfinished = unfinished_number(ui);
    if save {
        // Last, so that what was typed on this same frame is saved too.
        flow.save();
    }
    request
}

/// Scroll bars that don't fade away when the pointer is elsewhere.
fn visible_bars() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        foreground_color: true,
        ..egui::style::ScrollStyle::solid()
    }
}

/// The left half: the formations, and adding and removing them. During a
/// save another can still be looked at or copied to the clipboard.
fn formation_list(ui: &mut egui::Ui, flow: &mut FormationFlow, lock: SaveLock) {
    ui.strong("Formations");
    let in_use = flow.formations.selected;
    let mut chosen = None;
    if flow.formations.list().is_empty() {
        ui.weak("This account has no custom formations yet.");
    }
    for formation in flow.formations.list() {
        let mut label = format!(
            "{}  ({})",
            formation.name,
            counted(formation.probes.len(), "probe", "probes")
        );
        if in_use == Some(formation.id) {
            label.push_str("  default");
        }
        if ui
            .selectable_label(flow.current == Some(formation.id), label)
            .clicked()
        {
            chosen = Some(formation.id);
        }
    }
    if let Some(id) = chosen {
        flow.current = Some(id);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        lock.apply(ui);
        let mut preset = None;
        egui::ComboBox::from_id_salt("add formation")
            .selected_text("Add a formation")
            .show_ui(ui, |ui| {
                for option in Preset::ALL {
                    if ui.selectable_label(false, option.label()).clicked() {
                        preset = Some(option);
                    }
                }
            });
        if let Some(preset) = preset {
            flow.add_preset(preset);
        }
        let has_current = flow.current.is_some();
        if add_enabled(ui, has_current, egui::Button::new("Duplicate")).clicked() {
            flow.duplicate_current();
        }
        if add_enabled(ui, has_current, egui::Button::new("Delete")).clicked() {
            flow.delete_current();
        }
    });
    // Sharing formations with other players through the clipboard, apart
    // from the settings file.
    ui.horizontal_wrapped(|ui| {
        let has_current = flow.current.is_some();
        let has_any = !flow.formations.list().is_empty();
        if add_enabled(ui, has_current, egui::Button::new("Copy to clipboard"))
            .on_hover_text(
                "Copies the formation being shown as a few lines of text, \
                 to paste to another player. Only its name and probes are copied.",
            )
            .clicked()
        {
            flow.copy_current();
        }
        if add_enabled(ui, has_any, egui::Button::new("Copy all to clipboard"))
            .on_hover_text("Copies every formation in the list as text.")
            .clicked()
        {
            flow.copy_all();
        }
        // The last in this row, so only this button is locked.
        lock.apply(ui);
        if ui
            .button("Paste from clipboard")
            .on_hover_text(
                "Adds the formations in the text on the clipboard, copied from Clone Bay \
                 by you or another player. Nothing here is replaced.",
            )
            .clicked()
        {
            flow.paste();
        }
    });
}

/// Under the list: the formation being shown, as a picture that can be
/// turned, sized to fill what is left of `body_height`, the column's
/// height. It sits here, and not under the table of probes, so it stays in
/// sight however long the table is.
fn picture(ui: &mut egui::Ui, flow: &mut FormationFlow, body_height: f32) {
    let Some(id) = flow.current else {
        return;
    };
    let picked = flow.picked_in(id);
    let Some(formation) = flow.formations.get(id) else {
        return;
    };
    let camera = &mut flow.camera;
    ui.horizontal_wrapped(|ui| {
        ui.strong("Picture");
        let views = [
            (
                "Top",
                Camera::TOP,
                "From above: north at the top, west on the left",
            ),
            (
                "Front",
                Camera::FRONT,
                "From the south: up at the top, west on the left",
            ),
            (
                "Side",
                Camera::SIDE,
                "From the east: up at the top, north on the right",
            ),
            (
                "Reset view",
                Camera::default(),
                "Back to the angle it started at",
            ),
        ];
        for (label, view, hint) in views {
            if ui.button(label).on_hover_text(hint).clicked() {
                *camera = view;
            }
        }
    });
    // Inside a scroll area there is no "height left", so it is worked out
    // from what has been drawn above. 24 is for the line of help below.
    let left = body_height - ui.min_rect().height() - 24.0;
    let room = egui::vec2(ui.available_width(), left);
    let size = egui::vec2(
        (room.x * VIEW_SHARE).min(VIEW_MAX_WIDTH),
        (room.y * VIEW_SHARE).clamp(VIEW_MIN_HEIGHT, VIEW_MAX_HEIGHT),
    );
    match viewer::show(ui, size, formation, camera, picked) {
        Picked::Probe(index) => flow.picked_probe = Some((id, index)),
        Picked::Background => flow.picked_probe = None,
        Picked::Nothing => {}
    }
    ui.weak("Drag to turn, scroll to zoom, click a probe to pick it out in the table.");
}

/// A small button that moves a coordinate by `step` metres, which takes
/// probe number `probe` towards `direction`. Returns the new coordinate when clicked. It is greyed out
/// when the move would take the probe further than one can be placed.
fn nudge_button(
    ui: &mut egui::Ui,
    sign: &str,
    probe: usize,
    direction: &str,
    coordinate: f64,
    step: f64,
) -> Option<f64> {
    let moved = nudged(coordinate, step);
    let hint = format!("Move {:.0} km {direction}", step.abs() / KM);
    // A square, so the two are the same size.
    let button = egui::Button::new(sign)
        .small()
        .min_size(egui::Vec2::splat(NUDGE_BUTTON_WIDTH));
    let response = add_enabled(ui, moved.is_some(), button).on_hover_text(hint);
    named(response, &nudge_name(probe, direction))
        .clicked()
        .then_some(moved)
        .flatten()
}

const NUDGE_BUTTON_WIDTH: f32 = 20.0;

/// What a screen reader says for the button that moves a probe.
pub fn nudge_name(probe: usize, direction: &str) -> String {
    format!("Move probe {probe} {:.0} km {direction}", NUDGE / KM)
}

/// The Undo and Redo buttons. They sit with the tools that change a
/// formation, not with Save at the bottom.
fn history_buttons(ui: &mut egui::Ui, has_undo: bool, has_redo: bool) -> Option<Step> {
    let mut step = None;
    ui.horizontal(|ui| {
        if add_enabled(ui, has_undo, egui::Button::new("Undo"))
            .on_hover_text("Take back the last change (Ctrl+Z)")
            .clicked()
        {
            step = Some(Step::Undo);
        }
        if add_enabled(ui, has_redo, egui::Button::new("Redo"))
            .on_hover_text("Put back what was undone (Ctrl+Y)")
            .clicked()
        {
            step = Some(Step::Redo);
        }
    });
    step
}

/// The right half: the formation being shown. `typing` is set when a change
/// on this frame came from typing or dragging, as opposed to a button.
/// `step` is set when Undo or Redo was pressed.
fn formation_editor(
    ui: &mut egui::Ui,
    flow: &mut FormationFlow,
    typing: &mut Typing,
    step: &mut Option<Step>,
) {
    let (has_undo, has_redo) = (flow.has_undo(), flow.has_redo());
    let Some(id) = flow.current else {
        ui.weak("Add a formation, or pick one on the left.");
        // Still offered here, so deleting the last formation can be undone.
        *step = history_buttons(ui, has_undo, has_redo);
        return;
    };
    let stores_choice = flow.formations.selected.is_some();
    let in_use = flow.formations.selected == Some(id);
    let mut make_in_use = false;
    let mut add_probe = false;
    let mut picked = flow.picked_in(id);
    let tools = &mut flow.tools;
    let Some(formation) = flow.formations.get_mut(id) else {
        return;
    };

    ui.horizontal(|ui| {
        ui.label("Name");
        let name = egui::TextEdit::singleline(&mut formation.name).desired_width(220.0);
        if ui.add(name).changed() {
            *typing = Typing::Yes;
        }
        if stores_choice && !in_use && ui.button("Default in game")
            .on_hover_text("Makes this the formation picked in the probe scanner the next time the game loads these settings. Takes effect when saved; it does not change a running game.")
            .clicked() {
            make_in_use = true;
        }
    });
    ui.add_space(4.0);

    let mut remove = None;
    // Closer together than usual, so a row fits a window 1024 wide.
    let gaps = egui::vec2(5.0, ui.spacing().item_spacing.y);
    let table = egui::Grid::new("probes").striped(true).spacing(gaps);
    table.show(ui, |ui| {
        ui.strong("#");
        ui.strong("N/S (km)")
            .on_hover_text("Kilometres north of the centre; negative is south");
        ui.strong("W/E (km)")
            .on_hover_text("Kilometres west of the centre; negative is east");
        ui.strong("U/D (km)")
            .on_hover_text("Kilometres above the centre; negative is below");
        ui.strong("Distance (km)").on_hover_text(
            "How far the probe is from the centre. Type a new distance to move it straight \
             towards or away from the centre, without changing its direction.",
        );
        ui.strong("Scan range");
        ui.end_row();
        for (index, probe) in formation.probes.iter_mut().enumerate() {
            let number = ui
                .selectable_label(picked == Some(index), (index + 1).to_string())
                .on_hover_text("Pick this probe out in the picture");
            if number.clicked() {
                picked = (picked != Some(index)).then_some(index);
            }
            // North is +z, west is +x and up is +y.
            // Each has the direction its number grows in, then the opposite.
            let axes = [
                ("n", &mut probe.z, "north", "south"),
                ("w", &mut probe.x, "west", "east"),
                ("u", &mut probe.y, "up", "down"),
            ];
            for (axis, coordinate, grows, shrinks) in axes {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // Less on the left and more on the right, as the number
                    // in the box between them changes.
                    let number = index + 1;
                    let mut moved = nudge_button(ui, MINUS, number, shrinks, *coordinate, -NUDGE);
                    let box_id = ui.id().with(("probe", id, index, axis));
                    let shown = format_decimal(*coordinate / KM);
                    let (_, typed) = typed_number(
                        ui,
                        box_id,
                        COORDINATE_BOX_WIDTH,
                        shown,
                        *coordinate,
                        parse_km,
                    );
                    match typed {
                        Some(Typed::New(km)) if type_coordinate(coordinate, km) => {
                            *typing = Typing::Yes
                        }
                        Some(Typed::Back(held)) => {
                            *coordinate = held;
                            *typing = Typing::TakenBack;
                        }
                        _ => {}
                    }
                    moved = moved.or(nudge_button(ui, PLUS, number, grows, *coordinate, NUDGE));
                    if let Some(moved) = moved {
                        *coordinate = moved;
                    }
                });
            }
            if probe.distance() == 0.0 {
                // At the centre there is no direction to move along.
                ui.weak("0").on_hover_text(
                    "This probe is at the centre, so it has no direction to move in. Give it \
                     a position first.",
                );
            } else {
                let box_id = ui.id().with(("probe", id, index, "distance"));
                let shown = format_decimal(probe.distance() / KM);
                let (_, typed) = typed_number(
                    ui,
                    box_id,
                    COORDINATE_BOX_WIDTH,
                    shown.clone(),
                    *probe,
                    parse_distance_km,
                );
                match typed {
                    Some(Typed::New(km)) if type_distance(probe, km, &shown) => {
                        *typing = Typing::Yes
                    }
                    Some(Typed::Back(held)) => {
                        *probe = held;
                        *typing = Typing::TakenBack;
                    }
                    _ => {}
                }
            }
            egui::ComboBox::from_id_salt(("range", index))
                .selected_text(range_label(probe.range))
                .width(RANGE_BOX_WIDTH)
                .show_ui(ui, |ui| {
                    for option in RANGE_OPTIONS {
                        ui.selectable_value(&mut probe.range, option * AU, format!("{option} AU"));
                    }
                });
            if ui.small_button("Remove").clicked() {
                remove = Some(index);
            }
            ui.end_row();
        }
    });
    if let Some(index) = remove {
        formation.probes.remove(index);
        picked = None;
    }
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        let room = formation.probes.len() < MAX_PROBES;
        if add_enabled(ui, room, egui::Button::new("Add a probe")).clicked() {
            add_probe = true;
        }
        if ui.button("Half size").clicked() {
            formation.scale(0.5);
        }
        if ui.button("Double size").clicked() {
            formation.scale(2.0);
        }
        let factor_id = ui.id().with("scale factor");
        let shown = format_decimal(tools.scale_factor);
        let (_, typed) = typed_number(
            ui,
            factor_id,
            TOOL_BOX_WIDTH,
            shown,
            tools.scale_factor,
            parse_factor,
        );
        never_saved(ui, factor_id);
        if let Some(Typed::New(factor) | Typed::Back(factor)) = typed {
            tools.scale_factor = factor;
        }
        if ui
            .button("Scale")
            .on_hover_text(
                "Multiplies every position by the number in the box: 2 doubles the size, \
                 0.5 halves it. Scan ranges are not changed.",
            )
            .clicked()
        {
            formation.scale(tools.scale_factor);
        }
        egui::ComboBox::from_id_salt("every range")
            .selected_text("Set every range")
            .show_ui(ui, |ui| {
                for option in RANGE_OPTIONS {
                    if ui.selectable_label(false, format!("{option} AU")).clicked() {
                        formation.set_range(option);
                    }
                }
            });
    });
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label("Turn by");
        let degrees_id = ui.id().with("turn degrees");
        let shown = format_decimal(tools.turn_degrees);
        let (_, typed) = typed_number(
            ui,
            degrees_id,
            TOOL_BOX_WIDTH,
            shown,
            tools.turn_degrees,
            parse_degrees,
        );
        never_saved(ui, degrees_id);
        if let Some(Typed::New(degrees) | Typed::Back(degrees)) = typed {
            tools.turn_degrees = degrees;
        }
        ui.label("degrees clockwise, seen from");
        egui::ComboBox::from_id_salt("turn view")
            .selected_text(view_label(tools.turn_view))
            .show_ui(ui, |ui| {
                for view in [View::Above, View::South, View::East] {
                    ui.selectable_value(&mut tools.turn_view, view, view_label(view));
                }
            });
        if ui
            .button("Turn")
            .on_hover_text(
                "Turns the whole formation around its middle. The side it is seen from \
                 matches the picture's Top, Front and Side views. A negative number turns \
                 it anticlockwise.",
            )
            .clicked()
        {
            formation.turn(tools.turn_view, tools.turn_degrees);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Mirror");
        let flips = [
            ("Flip N/S", Direction::NorthSouth, "Swaps north and south"),
            ("Flip W/E", Direction::WestEast, "Swaps west and east"),
            ("Flip U/D", Direction::UpDown, "Swaps up and down"),
        ];
        for (label, direction, hint) in flips {
            if ui.button(label).on_hover_text(hint).clicked() {
                formation.mirror(direction);
            }
        }
    });
    *step = history_buttons(ui, has_undo, has_redo);
    ui.add_space(4.0);

    // The note wraps at the edge of what is in view. This is inside an area
    // that scrolls sideways, where a line would otherwise run on past the
    // window's edge.
    let in_view = ui.clip_rect().right() - ui.cursor().left();
    ui.allocate_ui(egui::vec2(in_view, 0.0), |ui| {
        ui.set_max_width(in_view);
        ui.add(egui::Label::new(balance_note(formation)).wrap());
    });
    // In a row of its own so the button keeps its natural width.
    ui.horizontal(|ui| {
        // The hints show whether or not the buttons can be pressed, so
        // they can be read on a formation that is already balanced.
        let off_balance = !formation.is_balanced();
        let balance = add_enabled(ui, off_balance, egui::Button::new("Balance"))
            .on_hover_text(BALANCE_HINT)
            .on_disabled_hover_text(BALANCE_HINT);
        if balance.clicked() {
            formation.balance();
        }
        let centre = add_enabled(ui, off_balance, egui::Button::new("Centre"))
            .on_hover_text(CENTRE_HINT)
            .on_disabled_hover_text(CENTRE_HINT);
        if centre.clicked() {
            formation.recentre();
        }
    });
    ui.add_space(6.0);

    flow.picked_probe = picked.map(|index| (id, index));

    if make_in_use {
        flow.formations.selected = Some(id);
    }
    if add_probe {
        flow.add_probe();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_gives_way_to_the_table_but_only_so_far() {
        // Half each when there is plenty of room.
        assert_eq!(list_width(1600.0), 800.0);
        // Then the table keeps what it needs, until the list is at its least.
        assert_eq!(list_width(1100.0), 1100.0 - EDITOR_WIDTH);
        assert_eq!(list_width(700.0), LIST_MIN_WIDTH);
    }

    #[test]
    fn views_are_named_plainly() {
        assert_eq!(view_label(View::Above), "above");
        assert_eq!(view_label(View::South), "the south");
        assert_eq!(view_label(View::East), "the east");
    }

    #[test]
    fn the_button_hints_read_as_plain_sentences() {
        // Both once had runs of spaces where a long line had been split.
        for hint in [BALANCE_HINT, CENTRE_HINT] {
            assert!(!hint.contains("  "), "{hint:?}");
            assert!(hint.ends_with('.'), "{hint:?}");
        }
    }
}
