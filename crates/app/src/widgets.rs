//! Small pieces of drawing shared by the screens. No decisions are made
//! here.

use eframe::egui;

use crate::list_keys::List;
use crate::list_model::capitalise;
use crate::list_model::{Sort, SortColumn};
use crate::saving::{SaveError, Saving};
use crate::theme;

/// What the user asked for on a screen's frame that the caller has to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    None,
    /// Leave the screen and go back to the file list.
    Close,
}

/// The frame of the toolbar, the details panel and the status bar.
pub fn panel_frame(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::side_top_panel(ui.style()).fill(theme::PANEL)
}

/// The one button on a screen that moves the user forward. One that can't be
/// pressed is as plain a grey as any other button, so it neither draws the
/// eye nor is dark text on a faded fill.
pub fn primary_button(text: &str, enabled: bool) -> egui::Button<'_> {
    if !enabled {
        return egui::Button::new(text);
    }
    filled_button(text, theme::ACCENT)
}

/// The button that gets a new version, in a colour nothing else has.
pub fn update_button(text: &str) -> egui::Button<'_> {
    filled_button(text, theme::UPDATE)
}

fn filled_button(text: &str, fill: egui::Color32) -> egui::Button<'_> {
    let text = egui::RichText::new(text).color(theme::ON_ACCENT).strong();
    egui::Button::new(text).fill(fill)
}

/// A coloured dot followed by text, for a state that should stand out.
/// Both go into the row being laid out, so call it inside a horizontal one.
pub fn marker(
    ui: &mut egui::Ui,
    colour: egui::Color32,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    dot(ui, colour);
    ui.label(text)
}

/// A small coloured dot, vertically centred in the row.
pub fn dot(ui: &mut egui::Ui, colour: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, colour);
}

/// Draws `contents` with widget IDs that depend only on `name`. Otherwise
/// egui numbers widgets in the order they are drawn, so a message appearing
/// above a box would make it a different box, and take the keyboard away
/// from it. Use it for whatever comes below something that comes and goes.
pub fn steady<R>(
    ui: &mut egui::Ui,
    name: impl std::hash::Hash + std::fmt::Debug,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let id = egui::Id::new(("steady", ui.id(), name));
    ui.scope_builder(egui::UiBuilder::new().id(id), contents)
        .inner
}

/// A tinted band across the screen holding something the user should read.
pub fn note(ui: &mut egui::Ui, fill: egui::Color32, contents: impl FnOnce(&mut egui::Ui)) {
    outlined_note(ui, fill, egui::Stroke::NONE, contents);
}

/// A [`note`] with a line round it, for one that should catch the eye.
pub fn outlined_note(
    ui: &mut egui::Ui,
    fill: egui::Color32,
    outline: egui::Stroke,
    contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(fill)
        .stroke(outline)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(contents);
        });
}

/// Why something was refused, in the error colour, as a sentence.
pub fn problem_line(ui: &mut egui::Ui, problem: Option<&str>) {
    if let Some(problem) = problem {
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!("{}.", capitalise(problem)),
        );
    }
}

/// The box the user ticks to vouch that EVE is closed, when the app couldn't
/// check for itself.
pub fn eve_closed_box(ui: &mut egui::Ui, confirmed: &mut bool) {
    steady(ui, "eve closed", |ui| {
        note(ui, theme::CAUTION, |ui| {
            ui.checkbox(confirmed, "I have closed every EVE client");
        });
    });
}

/// That something worked: a green dot and green text, and then whatever
/// `after` adds to the line. Said the same way after a save, a restore and a
/// copy.
pub fn success_line(
    ui: &mut egui::Ui,
    text: &str,
    hover: Option<&str>,
    after: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal_wrapped(|ui| {
        let text = egui::RichText::new(text).color(theme::OK);
        let shown = marker(ui, theme::OK, text);
        if let Some(hover) = hover {
            shown.on_hover_text(hover);
        }
        after(ui);
    });
}

/// The button that opens the folder the last backups went to. Returns
/// whether it was pressed.
pub fn backup_folder_button(ui: &mut egui::Ui) -> bool {
    ui.button("Open the backup folder")
        .on_hover_text("Shows the folder in File Explorer")
        .clicked()
}

/// What a screen that changes one file shows above its buttons: that it
/// worked, with where the original went (`saved`, with `hover` as its
/// tooltip), and the "EVE is closed" box when it is needed.
pub fn save_messages<E: SaveError>(
    ui: &mut egui::Ui,
    saving: &mut Saving<E>,
    saved: Option<String>,
    hover: Option<&str>,
) {
    if let Some(saved) = saved {
        let mut open = false;
        success_line(ui, &saved, hover, |ui| open = backup_folder_button(ui));
        if open {
            saving.show_backup_folder();
        }
        problem_line(ui, saving.folder_problem.as_deref());
    }
    if saving.needs_eve_confirmation {
        eve_closed_box(ui, &mut saving.eve_closed_confirmed);
    }
}

/// A button pressed in [`save_buttons`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveButton {
    Save,
    Discard,
    Back,
}

/// The buttons of a screen that saves one file: "Save changes", "Discard
/// changes" and "Back to the file list", then `unsaved` with a marker when
/// there is something not saved. While a save runs there is only a spinner.
pub fn save_buttons(
    ui: &mut egui::Ui,
    busy: bool,
    can_save: bool,
    dirty: bool,
    unsaved: Option<String>,
) -> Option<SaveButton> {
    let mut pressed = None;
    footer_row(ui, |ui| {
        if busy {
            ui.spinner();
            ui.label("Saving");
            return;
        }
        if ui
            .add_enabled(can_save, primary_button("Save changes", can_save))
            .on_hover_text("Backs the file up first")
            .clicked()
        {
            pressed = Some(SaveButton::Save);
        }
        if ui
            .add_enabled(dirty, egui::Button::new("Discard changes"))
            .clicked()
        {
            pressed = Some(SaveButton::Discard);
        }
        if ui.button("Back to the file list").clicked() {
            pressed = Some(SaveButton::Back);
        }
        if let Some(unsaved) = unsaved {
            marker(ui, theme::ACCENT, unsaved);
        }
    });
    pressed
}

/// The row of buttons at the bottom of a [`footer`], below messages that
/// come and go.
pub fn footer_row(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    steady(ui, "footer row", |ui| ui.horizontal(contents));
}

/// The band along the bottom of a screen that holds its messages and
/// buttons. Call it before drawing the screen's content: it takes its room
/// from the bottom first and the content gets what is left, so the buttons
/// can't be pushed out of the window however small it is.
pub fn footer<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let margin = egui::Margin {
        top: 6,
        bottom: 6,
        ..Default::default()
    };
    egui::Panel::bottom("screen footer")
        .frame(egui::Frame::new().inner_margin(margin))
        .show_separator_line(false)
        .resizable(false)
        .show(ui, contents)
        .inner
}

/// Where `remember_typing` notes whether a box had keyboard focus.
fn typing_id() -> egui::Id {
    egui::Id::new("clone-bay-typing-last-frame")
}

/// Whether Esc or the mouse's back button was pressed to go back
/// (`State::go_back` says what that does on each screen). Esc pressed while
/// typing in a box, or with a list open, only leaves the box or closes the
/// list, as it always has. Call it before the screen's widgets, and
/// `remember_typing` after them.
pub fn back_requested(ui: &egui::Ui) -> bool {
    let ctx = ui.ctx();
    // egui takes focus away on Esc before anything is drawn, so whether the
    // user was typing has to come from the end of the last frame.
    let was_typing = ctx.data(|data| data.get_temp::<bool>(typing_id()) == Some(true));
    let busy_with_esc = was_typing || egui::Popup::is_any_open(ctx);
    ui.input(|input| {
        input.pointer.button_pressed(egui::PointerButton::Extra1)
            || (!busy_with_esc && input.key_pressed(egui::Key::Escape))
    })
}

/// Notes whether a box has keyboard focus now, for `back_requested` on the
/// next frame.
pub fn remember_typing(ui: &egui::Ui) {
    let ctx = ui.ctx();
    // A list of files holding the keyboard isn't typing: Esc leaves the
    // screen as it does with nothing selected.
    let typing = ctx
        .memory(|memory| memory.focused())
        .is_some_and(|id| !List::is_one(id));
    ctx.data_mut(|data| data.insert_temp(typing_id(), typing));
}

/// The widest a card gets, however wide the window: past this its buttons
/// and notes would end up far from the names they belong to.
pub const CARD_WIDTH: f32 = 1000.0;

/// A bordered card that sets one group of controls apart from the next.
/// With a title, the title sits at the top with a line under it.
pub fn section(ui: &mut egui::Ui, title: Option<&str>, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::LINE))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(CARD_WIDTH));
            if let Some(title) = title {
                section_title(ui, title);
                ui.separator();
                ui.add_space(2.0);
            }
            contents(ui);
        });
    // Clear space between one card and the next.
    ui.add_space(12.0);
}

/// The name of a section, larger than body text and in the accent colour.
pub fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.label(
        egui::RichText::new(title)
            .size(15.0)
            .strong()
            .color(theme::ACCENT),
    );
}

/// What came of typing in a number box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Typed<T, V> {
    /// A new value.
    New(T),
    /// The box was left with no value in it: go back to this.
    Back(V),
}

/// What `typed_number` remembers while a box is being typed in.
#[derive(Clone)]
struct BeingTyped<V> {
    text: String,
    /// What was held when the user began deleting, until something typed
    /// makes a value again.
    before_deleting: Option<V>,
}

/// A fixed-width box for typing a number, with the digits against its right
/// edge so a column of them lines up. There is deliberately no dragging to
/// change the value; numbers are only ever typed.
///
/// `shown` is the current value as text. While the box has focus it holds
/// exactly what has been typed; `parse` decides whether that is a value.
/// Typing that can't be part of one is ignored (see `may_become`). What is
/// left that isn't a value, such as "5" on the way to "500", is drawn in the
/// problem colour and changes nothing, and when the box loses focus it goes
/// back to `shown`.
///
/// `held` is what the caller would need to put the setting back as it is
/// now. Deleting "25" a digit at a time goes through 2, and that is taken as
/// it may be what is wanted. If the box is then left empty it wasn't, and
/// the answer is `Back` with what was held before the deleting.
/// Returns the new
/// value on the frame the typed text becomes (or changes to) a valid one.
pub fn typed_number<T, V: Clone + Send + Sync + 'static>(
    ui: &mut egui::Ui,
    id: egui::Id,
    width: f32,
    shown: String,
    held: V,
    parse: impl Fn(&str) -> Option<T>,
) -> (egui::Response, Option<Typed<T, V>>) {
    let typed: Option<BeingTyped<V>> = ui.data(|data| data.get_temp(id));
    let is_typing = typed.is_some();
    let (mut text, mut before_deleting) = match typed {
        Some(typed) => (typed.text, typed.before_deleting),
        None => (shown, None),
    };
    let valid = !is_typing || parse(&text).is_some();
    let before = text.clone();
    let cursor_before = egui::text_edit::TextEditState::load(ui.ctx(), id);
    let mut edit = egui::TextEdit::singleline(&mut text)
        .id(id)
        .desired_width(width)
        .horizontal_align(egui::Align::RIGHT);
    if !valid {
        edit = edit.text_color(theme::PROBLEM);
    }
    // The box is given exactly `width`, whatever it holds.
    let response = ui.add_sized([width, theme::ROW_HEIGHT - 6.0], edit);
    if !ui.is_enabled() {
        // Locked for a moment, by a save: what was being typed waits. A
        // value that is in the box now is being saved, so it stays.
        if is_typing && valid {
            let before_deleting = None::<V>;
            let typed = BeingTyped {
                text,
                before_deleting,
            };
            ui.data_mut(|data| data.insert_temp(id, typed));
        }
        return (response, None);
    }
    let refused = response.changed() && !may_become(&before, &text, |text| parse(text).is_some());
    if refused {
        text.clone_from(&before);
        if let Some(cursor) = cursor_before {
            cursor.store(ui.ctx(), id);
        }
        // This frame has already drawn what was refused.
        ui.ctx().request_repaint();
    }
    let mut value = None;
    if response.changed() && !refused {
        value = parse(&text).map(Typed::New);
        if is_part_of(&text, &before) {
            before_deleting.get_or_insert(held);
        } else if value.is_some() {
            before_deleting = None;
        }
    }
    if response.has_focus() {
        let unfinished = parse(&text).is_none().then(|| (id, text.clone()));
        ui.data_mut(|data| {
            data.insert_temp(unfinished_id(), unfinished);
            let typed = BeingTyped {
                text,
                before_deleting,
            };
            data.insert_temp(id, typed);
        });
    } else {
        // Done typing: show the value itself again.
        ui.data_mut(|data| data.remove::<BeingTyped<V>>(id));
        if parse(&text).is_none() {
            value = before_deleting.map(Typed::Back);
        }
    }
    (response, value)
}

/// Whether a number box that held `before` may hold `after`: a value, or
/// something that typing more, or deleting, can still turn into one.
/// Without this, typing "107" where 100 is the most would leave 10 as the
/// setting while the box showed something else.
fn may_become(before: &str, after: &str, is_value: impl Fn(&str) -> bool) -> bool {
    // Deleting is always allowed, or a box could get stuck.
    if is_value(after) || is_part_of(after, before) {
        return true;
    }
    // Adding to a value never makes a better one once it has stopped being
    // one: it has a stray character or is past the end of the range.
    if is_value(before) && is_part_of(before, after) {
        return false;
    }
    let after: String = after.chars().filter(|c| !matches!(c, ' ' | ',')).collect();
    let digits = after.strip_prefix('-').unwrap_or(&after);
    digits.chars().all(|c| c.is_ascii_digit() || c == '.') && digits.matches('.').count() <= 1
}

/// Whether `part` is `whole` with some characters taken out, or none.
fn is_part_of(part: &str, whole: &str) -> bool {
    let mut whole = whole.chars();
    part.chars().all(|c| whole.any(|other| other == c))
}

/// Where `typed_number` notes the box being typed in, and what it holds,
/// while that isn't a value.
fn unfinished_id() -> egui::Id {
    egui::Id::new("unfinished number")
}

/// What the number box being typed in holds, if that isn't a value the box
/// can take. The setting still has the last value that was typed, so a save
/// now would write something other than what the box shows. Call it after
/// the boxes are drawn.
pub fn unfinished_number(ui: &egui::Ui) -> Option<String> {
    let focused = ui.memory(|memory| memory.focused())?;
    let noted: Option<(egui::Id, String)> =
        ui.data(|data| data.get_temp(unfinished_id())).flatten();
    noted.filter(|(id, _)| *id == focused).map(|(_, text)| text)
}

/// Says that the box `id` holds nothing that goes in the file, so
/// `unfinished_number` takes no notice of it.
pub fn never_saved(ui: &egui::Ui, id: egui::Id) {
    ui.data_mut(|data| {
        let noted: Option<Option<(egui::Id, String)>> = data.get_temp(unfinished_id());
        if noted.flatten().is_some_and(|(box_id, _)| box_id == id) {
            data.remove::<Option<(egui::Id, String)>>(unfinished_id());
        }
    });
}

/// Why a save is refused while a number box holds `text`, which isn't a
/// value the box can take.
pub fn unfinished_problem(text: &str) -> String {
    let what = if text.trim().is_empty() {
        "the number box you are typing in is empty".to_owned()
    } else {
        format!("\"{text}\" isn't a number that box can take")
    };
    format!("Nothing was saved: {what}. Correct it, then save again")
}

/// Tells screen readers what a control without a caption of its own is for.
pub fn named(response: egui::Response, name: &str) -> egui::Response {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_label(name));
    response
}

/// A tick box drawn as part of a list row. It takes neither clicks nor the
/// keyboard itself: the row and the list do.
pub fn row_tick(ui: &mut egui::Ui, ticked: bool, usable: bool, name: &str) {
    let size = egui::Vec2::splat(ui.spacing().icon_width);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, usable, ticked, name)
    });
    let mut painter = ui.painter().clone();
    if !usable {
        painter.multiply_opacity(ui.visuals().disabled_alpha());
    }
    let visuals = &ui.visuals().widgets.inactive;
    painter.rect(
        rect,
        visuals.corner_radius,
        visuals.bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    if ticked {
        let mark = rect.shrink(rect.width() * 0.25);
        painter.line(
            vec![
                egui::pos2(mark.left(), mark.center().y),
                egui::pos2(mark.center().x, mark.bottom()),
                egui::pos2(mark.right(), mark.top()),
            ],
            visuals.fg_stroke,
        );
    }
}

/// A column header that sorts by its column when clicked.
pub fn sort_header(
    ui: &mut egui::Ui,
    title: &str,
    column: SortColumn,
    sort: Sort,
) -> egui::Response {
    let arrow = match (sort.column == column, sort.descending) {
        (false, _) => "",
        (true, false) => " ⬆",
        (true, true) => " ⬇",
    };
    let label = egui::RichText::new(format!("{title}{arrow}")).strong();
    let header = ui
        .add(egui::Button::new(label).frame(false))
        .on_hover_text("Sort by this column");
    if header.has_focus() {
        // It has no frame of its own to show that the keyboard is on it.
        ui.painter().rect_stroke(
            header.rect,
            2,
            egui::Stroke::new(1.0, theme::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    header
}

/// Where the user is in a run of steps: the current one stands out.
/// `current` counts from 1.
pub fn steps(ui: &mut egui::Ui, names: &[&str], current: usize) {
    ui.horizontal(|ui| {
        let mut first = true;
        for (text, is_current) in step_labels(names, current) {
            if !first {
                ui.weak("›");
            }
            first = false;
            if is_current {
                ui.label(egui::RichText::new(text).color(theme::ACCENT).strong());
            } else {
                ui.weak(text);
            }
        }
    });
}

/// Each step's numbered label, and whether it is the current one.
fn step_labels(names: &[&str], current: usize) -> Vec<(String, bool)> {
    names
        .iter()
        .zip(1..)
        .map(|(name, number)| (format!("{number} {name}"), number == current))
        .collect()
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    use super::*;

    #[test]
    fn a_number_box_takes_only_what_can_become_its_number() {
        // Between 5 and 100, with decimals and an optional "km".
        let is_value = |text: &str| {
            let text = text.trim_end_matches("km").replace(',', "");
            text.parse::<f64>()
                .is_ok_and(|x| (5.0..=100.0).contains(&x))
        };
        let may = |before: &str, after: &str| may_become(before, after, is_value);
        for (before, after) in [
            ("50", "5"), // Deleting, down to nothing and from a bad start.
            ("5", ""),
            ("2x", "x"),
            ("", "1"), // Too small yet, but on the way.
            ("1", "15"),
            ("50", "-"), // Typed over everything.
            ("50", "3"),
            ("", "."),
            ("5", "5."),
            ("5", "5km"),
            ("50", "200"), // Whole numbers pasted over it: shown as wrong.
        ] {
            assert!(may(before, after), "{before:?} to {after:?}");
        }
        for (before, after) in [
            ("20", "20x"),
            ("10", "107"),
            ("50", "-50"),
            ("5.5", "5.5."),
            ("50", "x"), // Typed over everything.
            ("1", "1x"), // Not a value before either.
            ("1.", "1.."),
            ("1", "1-"),
            ("", "e"),
        ] {
            assert!(!may(before, after), "{before:?} to {after:?}");
        }
    }

    #[test]
    fn a_sort_header_shows_which_way_its_column_is_sorted() {
        let sorted = |descending| Sort {
            column: SortColumn::Size,
            descending,
        };
        let draw = |sort: Sort| {
            Harness::new_ui(move |ui| {
                sort_header(ui, "Size", SortColumn::Size, sort);
                sort_header(ui, "ID", SortColumn::Id, sort);
            })
        };
        let up = draw(sorted(false));
        up.get_by_label("Size \u{2B06}");
        up.get_by_label("ID");
        draw(sorted(true)).get_by_label("Size \u{2B07}");
    }

    #[test]
    fn steps_are_numbered_in_order_with_a_mark_between_each() {
        let harness = Harness::new_ui(|ui| steps(ui, &["Choose", "Review", "Done"], 2));
        harness.get_by_label("1 Choose");
        harness.get_by_label("2 Review");
        harness.get_by_label("3 Done");
        assert_eq!(harness.query_all_by_label("›").count(), 2);
    }

    #[test]
    fn only_the_current_step_stands_out() {
        let current = |current| -> Vec<bool> {
            step_labels(&["Choose", "Review", "Done"], current)
                .into_iter()
                .map(|(_, is_current)| is_current)
                .collect()
        };
        assert_eq!(current(1), [true, false, false]);
        assert_eq!(current(2), [false, true, false]);
        assert_eq!(current(3), [false, false, true]);
        assert_eq!(step_labels(&["Only"], 1), [("1 Only".to_owned(), true)]);
    }

    #[test]
    fn a_button_that_cant_be_pressed_has_no_accent_colour() {
        // Every fill drawn for the button, whatever its shade.
        let fills = |enabled: bool, primary: bool| -> Vec<egui::Color32> {
            let mut harness = Harness::new_ui(move |ui| {
                let button = if primary {
                    primary_button("Go", enabled)
                } else {
                    egui::Button::new("Go")
                };
                ui.add_enabled(enabled, button);
            });
            theme::apply(&harness.ctx);
            harness.run();
            let shapes = &harness.output().shapes;
            shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) => Some(rect.fill),
                    _ => None,
                })
                .collect()
        };
        assert!(fills(true, true).contains(&theme::ACCENT));
        assert_ne!(fills(true, true), fills(true, false));
        assert_eq!(fills(false, true), fills(false, false));
    }

    #[test]
    fn success_is_green_and_marked_by_more_than_its_colour() {
        let harness = Harness::new_ui(|ui| {
            success_line(ui, "Saved.", None, |ui| {
                ui.label("after");
            });
        });
        harness.get_by_label("Saved.");
        harness.get_by_label("after");
        let shapes = &harness.output().shapes;
        assert!(shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Circle(dot) if dot.fill == theme::OK)
        }));
        assert!(shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.sections.iter().any(|s| s.format.color == theme::OK))
        }));
    }

    #[test]
    fn a_box_below_a_message_keeps_the_keyboard_when_the_message_comes_and_goes() {
        let mut harness = Harness::new_ui_state(
            |ui, (message, text): &mut (Option<&str>, String)| {
                problem_line(ui, *message);
                footer_row(ui, |ui| {
                    ui.text_edit_singleline(text);
                });
            },
            (None, String::new()),
        );
        let role = egui::accesskit::Role::TextInput;
        harness.get_by_role(role).focus();
        harness.run();
        assert!(harness.get_by_role(role).is_focused());
        for message in [Some("something is wrong"), None] {
            harness.state_mut().0 = message;
            harness.run();
            assert!(harness.get_by_role(role).is_focused(), "{message:?}");
        }
    }

    #[test]
    fn a_dot_takes_up_room_in_its_row() {
        let width = std::cell::Cell::new(0.0);
        let _harness = Harness::new_ui(|ui| {
            ui.horizontal(|ui| {
                dot(ui, theme::ACCENT);
                width.set(ui.min_rect().width());
            });
        });
        assert!(width.get() >= 8.0, "the dot took {} points", width.get());
    }

    #[test]
    fn panels_are_filled_with_the_panel_colour() {
        let fill = std::cell::Cell::new(egui::Color32::TRANSPARENT);
        let _harness = Harness::new_ui(|ui| fill.set(panel_frame(ui).fill));
        assert_eq!(fill.get(), theme::PANEL);
    }
}
