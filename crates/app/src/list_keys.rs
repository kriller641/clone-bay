//! Using a list of files from the keyboard. The whole list is one stop for
//! the Tab key; the arrow keys, Home, End, Page Up and Page Down move
//! through its rows, and the row they are on gets an outline.

use eframe::egui;

use crate::theme;

/// The two lists that work this way. Each has a fixed ID, so that the rest
/// of the app can tell a list having the keyboard from a box being typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// The list of files the app opens with.
    Files,
    /// The files to copy onto.
    Targets,
}

impl List {
    pub fn id(self) -> egui::Id {
        egui::Id::new(("clone-bay-list", self.name()))
    }

    /// What a screen reader calls the list.
    pub fn name(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Targets => "Files to copy onto",
        }
    }

    /// Whether the widget with this ID is one of the lists.
    pub fn is_one(id: egui::Id) -> bool {
        [Self::Files, Self::Targets]
            .iter()
            .any(|list| list.id() == id)
    }
}

/// A key press that moves through a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

const KEYS: [(egui::Key, Step); 6] = [
    (egui::Key::ArrowUp, Step::Up),
    (egui::Key::ArrowDown, Step::Down),
    (egui::Key::PageUp, Step::PageUp),
    (egui::Key::PageDown, Step::PageDown),
    (egui::Key::Home, Step::Home),
    (egui::Key::End, Step::End),
];

/// The row the keyboard is on in a list of `count` rows: the `current` one,
/// or the first when there is none or the search has hidden it.
pub fn start(current: Option<usize>, count: usize) -> Option<usize> {
    current.or((count > 0).then_some(0))
}

/// Where a step from `row` leads in a list of `count` rows that shows `page`
/// of them at a time.
pub fn after(row: usize, count: usize, step: Step, page: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let page = page.max(1);
    let next = match step {
        Step::End => last,
        Step::Home => 0,
        Step::Up => row.saturating_sub(1),
        Step::Down => row.saturating_add(1),
        Step::PageUp => row.saturating_sub(page),
        Step::PageDown => row.saturating_add(page),
    };
    Some(next.min(last))
}

/// How many whole rows fit in `height`, never fewer than one.
pub fn rows_in(ui: &egui::Ui, height: f32) -> usize {
    let row = theme::ROW_HEIGHT + ui.spacing().item_spacing.y;
    // Whole and small by then, so nothing is lost.
    (height / row).floor().max(1.0) as usize
}

/// Whether keys pressed now are for `list`: it has the keyboard, and no menu
/// or drop-down list is open over it. A row's right-click menu is about that
/// row, so the keyboard must not move on to another one behind it.
fn listens(ui: &egui::Ui, list: List) -> bool {
    ui.memory(|memory| memory.has_focus(list.id())) && !egui::Popup::is_any_open(ui.ctx())
}

/// The key that moves through `list`, if one was pressed while the list has
/// the keyboard. Keys pressed in a text box never get here.
pub fn step(ui: &egui::Ui, list: List) -> Option<Step> {
    if !listens(ui, list) {
        return None;
    }
    let step = ui.input_mut(|input| {
        KEYS.iter()
            .find(|(key, _)| input.consume_key(egui::Modifiers::NONE, *key))
            .map(|(_, step)| *step)
    })?;
    // egui would otherwise also take an arrow key as a request to move the
    // keyboard to the widget on that side.
    ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
    Some(step)
}

/// Whether Space was pressed while `list` has the keyboard. Holding it down
/// counts once, or a tick would flicker on and off.
pub fn space(ui: &egui::Ui, list: List) -> bool {
    let pressed = |event: &egui::Event| {
        matches!(
            event,
            egui::Event::Key {
                key: egui::Key::Space,
                pressed: true,
                repeat: false,
                ..
            }
        )
    };
    listens(ui, list) && ui.input(|input| input.events.iter().any(pressed))
}

/// Whether the keyboard has just come to `item`, the file on the list's
/// current row, from another row or from outside the list. The row then has
/// to be scrolled into view. Call it on every frame the list is drawn.
pub fn arrived(ui: &egui::Ui, list: List, item: Option<usize>) -> bool {
    let id = list.id().with("keyboard on");
    let on = item.filter(|_| ui.memory(|memory| memory.has_focus(list.id())));
    let before = ui.data_mut(|data| {
        let before = data.get_temp::<Option<usize>>(id).flatten();
        data.insert_temp(id, on);
        before
    });
    on.is_some() && on != before
}

/// What [`tab_stop`] needs to know about the table it is for.
pub struct Table<'a> {
    pub list: List,
    /// The part of the window the rows show in.
    pub rows: egui::Rect,
    /// The row the keyboard is on, when it is drawn.
    pub current: Option<egui::Rect>,
    /// What a screen reader says that row is.
    pub described: Option<String>,
    /// The table's salt, and how many columns it has.
    pub salt: &'a str,
    pub columns: usize,
    /// The last of its column headers.
    pub last_header: Option<egui::Id>,
}

/// Makes a table that has just been drawn into `ui` one Tab stop, after its
/// column headers, and outlines the row the keyboard is on.
pub fn tab_stop(ui: &egui::Ui, table: Table<'_>) {
    let id = table.list.id();
    // It takes the keyboard but not the pointer: clicks go to the rows.
    let list = ui.interact(table.rows, id, egui::Sense::focusable_noninteractive());
    if list.gained_focus() {
        // The rows are drawn already, so scrolling to the current one has
        // to wait for the next frame.
        ui.ctx().request_repaint();
    }
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::ListBox);
        node.set_label(table.list.name());
        if let Some(described) = table.described {
            node.set_value(described);
        }
    });

    // The lines dragged to resize the columns also take the keyboard, but
    // can't be used with it and show nothing. Pass over them: on to the list,
    // or back to the headers when coming from the list.
    let state = ui.id().with(egui::IdSalt::new(table.salt));
    let on_a_line = ui.memory(|memory| memory.focused()).is_some_and(|focused| {
        (0..table.columns).any(|column| focused == state.with("resize_column").with(column))
    });
    if on_a_line {
        let back = ui.memory(|memory| memory.had_focus_last_frame(id));
        let to = table.last_header.filter(|_| back).unwrap_or(id);
        ui.memory_mut(|memory| memory.request_focus(to));
        ui.ctx().request_repaint();
    }

    if ui.memory(|memory| memory.has_focus(id)) {
        // With the current row scrolled out of sight, the outline goes round
        // the list, so it is still clear where the keyboard is.
        let mut outlined = table.current.unwrap_or(table.rows);
        // A table wider than its room is cut off at the sides; the outline
        // closes there instead of running on out of sight.
        let shown = ui.clip_rect().intersect(table.rows).x_range();
        outlined.min.x = outlined.min.x.max(shown.min);
        outlined.max.x = outlined.max.x.min(shown.max);
        ui.painter()
            .with_clip_rect(table.rows.expand(2.0))
            .rect_stroke(
                outlined,
                2,
                egui::Stroke::new(2.0, theme::ACCENT),
                egui::StrokeKind::Inside,
            );
    }
}

/// Gives `list` the keyboard, as clicking one of its rows does.
pub fn take_keyboard(ui: &egui::Ui, list: List) {
    ui.memory_mut(|memory| memory.request_focus(list.id()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_leads_where_it_says_and_stops_at_the_ends() {
        let from = |row, step| after(row, 10, step, 4);
        assert_eq!(from(5, Step::Up), Some(4));
        assert_eq!(from(5, Step::Down), Some(6));
        assert_eq!(from(5, Step::PageUp), Some(1));
        assert_eq!(from(5, Step::PageDown), Some(9));
        assert_eq!(from(4, Step::PageDown), Some(8));
        assert_eq!(from(5, Step::Home), Some(0));
        assert_eq!(from(5, Step::End), Some(9));
        assert_eq!(from(0, Step::Up), Some(0));
        assert_eq!(from(2, Step::PageUp), Some(0));
        assert_eq!(from(9, Step::Down), Some(9));
        // However short the list on screen, a page is at least one row.
        assert_eq!(after(5, 10, Step::PageDown, 0), Some(6));
    }

    #[test]
    fn the_keyboard_starts_on_the_current_row_or_else_the_first() {
        assert_eq!(start(Some(3), 10), Some(3));
        assert_eq!(start(None, 10), Some(0));
        assert_eq!(start(None, 1), Some(0));
        assert_eq!(start(None, 0), None);
        assert_eq!(after(3, 0, Step::Down, 4), None);
    }

    #[test]
    fn each_list_is_told_apart_from_other_widgets() {
        assert_ne!(List::Files.id(), List::Targets.id());
        assert!(List::is_one(List::Files.id()) && List::is_one(List::Targets.id()));
        assert!(!List::is_one(egui::Id::new("a box")));
    }
}
