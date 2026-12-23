//! Drawing the file list: the toolbar, the folder prompt, the table, the
//! panel beside it and a row's right-click menu.

use super::*;

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        // What applies to the whole profile, then what narrows the list.
        ui.horizontal(|ui| {
            let caption = ui.label("Profile");
            let labels = profile_labels(&self.state.profiles);
            let chosen_now = self.state.selected_profile;
            let current = chosen_now
                .and_then(|index| labels.get(index))
                .map_or("None", String::as_str);
            let mut chosen = None;
            let list = egui::ComboBox::from_id_salt("profile")
                .selected_text(current)
                .width(360.0)
                .show_ui(ui, |ui| {
                    let profiles = self.state.profiles.iter().zip(&labels);
                    for (index, (profile, label)) in profiles.enumerate() {
                        if ui
                            .selectable_label(chosen_now == Some(index), label)
                            .on_hover_text(&profile.install)
                            .clicked()
                        {
                            chosen = Some(index);
                        }
                    }
                });
            let list = list.response.labelled_by(caption.id);
            if let Some(profile) = chosen_now.and_then(|index| self.state.profiles.get(index)) {
                list.on_hover_text(&profile.install);
            }
            if let Some(index) = chosen {
                self.state.select_profile(index);
            }
            if ui
                .add_enabled(
                    self.state.selected_profile.is_some(),
                    egui::Button::new("Open folder"),
                )
                .on_hover_text("Show this profile's folder in File Explorer")
                .clicked()
            {
                self.state.show_profile_folder();
            }
            if ui
                .add_enabled(self.state.can_rescan(), egui::Button::new("Rescan"))
                .on_hover_text(if self.state.profiles.is_empty() {
                    "Look in the folder below again"
                } else {
                    "List this profile's files again"
                })
                .clicked()
            {
                self.state.rescan();
            }
        });
        // With no files there is nothing to narrow down.
        if self.state.rows.is_empty() {
            ui.add_space(4.0);
            return;
        }
        ui.horizontal(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.state.search)
                    .hint_text(SEARCH_HINT)
                    .desired_width(200.0),
            );
            named(search, SEARCH_HINT);
            ui.selectable_value(&mut self.state.filter, KindFilter::All, "All");
            ui.selectable_value(&mut self.state.filter, KindFilter::Characters, "Characters");
            ui.selectable_value(&mut self.state.filter, KindFilter::Accounts, "Accounts");
        });
        ui.add_space(4.0);
    }

    pub(super) fn folder_prompt(&mut self, ui: &mut egui::Ui) {
        let caption = ui.label("Folder that holds your EVE settings:");
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.state.folder_input)
                    .hint_text(r"%LOCALAPPDATA%\CCP\EVE")
                    .desired_width(480.0),
            );
            let edit = edit.labelled_by(caption.id);
            let entered =
                edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.button("Open").clicked() || entered {
                let folder = PathBuf::from(self.state.folder_input.trim());
                self.state.open_folder(&folder);
            }
        });
    }

    pub(super) fn file_table(&mut self, ui: &mut egui::Ui) {
        let visible = self.state.visible_files();
        if visible.is_empty() {
            ui.weak(if self.state.rows.is_empty() {
                "This profile has no settings files."
            } else {
                "No files match the search."
            });
            return;
        }
        // Room for the rows is what is left under the column headers.
        let header_height = theme::ROW_HEIGHT + ui.spacing().item_spacing.y;
        let page = list_keys::rows_in(ui, ui.available_height() - header_height);
        let mut scroll_to = list_keys::step(ui, List::Files)
            .and_then(|step| self.state.step_selection(&visible, step, page));
        if list_keys::space(ui, List::Files) {
            scroll_to = self.state.select_keyboard_row(&visible);
        }
        let current = self.state.keyboard_row(&visible);
        if list_keys::arrived(ui, List::Files, current.map(|row| visible[row])) {
            scroll_to = current;
        }
        // Sideways only when the window is too narrow for the columns.
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| self.file_rows(ui, &visible, scroll_to));
    }

    /// The table of files, scrolled to show the row at `scroll_to`.
    fn file_rows(&mut self, ui: &mut egui::Ui, visible: &[usize], scroll_to: Option<usize>) {
        const SALT: &str = "files";
        let state = &self.state;
        let keyboard_row = state.keyboard_row(visible);
        let now = SystemTime::now();
        // Text in a row would otherwise be selectable and swallow the click
        // that is meant to select the row.
        ui.style_mut().interaction.selectable_labels = false;
        let mut clicked_header = None;
        let mut clicked_file = None;
        let mut menu_action = None;
        let mut last_header = None;
        let mut current = None;
        let mut described = None;
        let mut table = TableBuilder::new(ui)
            .id_salt(SALT)
            .striped(true)
            .resizable(true)
            // Not a Tab stop each: the whole list is one (see `list_keys`).
            .sense(egui::Sense::CLICK)
            // However short the window, the list stays inside it.
            .min_scrolled_height(0.0)
            .animate_scrolling(false)
            // Cells would otherwise stack what they hold, at the top of the row.
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            // The name gets whatever the others leave, also when the window
            // is made wider, so it isn't resized by hand itself.
            .column(
                Column::remainder()
                    .at_least(160.0)
                    .clip(true)
                    .resizable(false),
            )
            .column(Column::auto().at_least(80.0))
            .column(Column::auto().at_least(120.0))
            .column(Column::auto().at_least(80.0))
            .column(Column::auto().at_least(110.0));
        if let Some(row) = scroll_to {
            table = table.scroll_to_row(row, None);
        }
        let shown = table
            .header(theme::ROW_HEIGHT, |mut header| {
                let columns = [
                    ("Name", SortColumn::Name),
                    ("Type", SortColumn::Kind),
                    ("ID", SortColumn::Id),
                    ("Size", SortColumn::Size),
                    ("Last changed", SortColumn::Modified),
                ];
                for (title, column) in columns {
                    header.col(|ui| {
                        if column == SortColumn::Name {
                            ui.add_space(theme::ROW_INSET);
                        }
                        let header = sort_header(ui, title, column, state.sort);
                        if header.clicked() {
                            clicked_header = Some(column);
                        }
                        last_header = Some(header.id);
                    });
                }
            })
            .body(|body| {
                body.rows(theme::ROW_HEIGHT, visible.len(), |mut table_row| {
                    let place = table_row.index();
                    let row = &state.rows[visible[place]];
                    let entry = &row.entry;
                    let selected = state.selected_file.as_ref() == Some(&entry.path);
                    table_row.set_selected(selected);
                    table_row.col(|ui| {
                        ui.add_space(theme::ROW_INSET);
                        let name = name_cell(&state.names, entry.kind, entry.id);
                        let unusable = matches!(row.status, Status::Unreadable(_));
                        match (name, entry.kind) {
                            (Some(name), _) if unusable => ui.weak(name),
                            (Some(name), _) => ui.strong(name),
                            (None, kind) => ui.weak(no_name_text(kind, state.looking_up_names())),
                        };
                        if unusable {
                            let text = egui::RichText::new("Can't use").color(theme::PROBLEM);
                            marker(ui, theme::PROBLEM, text)
                                .on_hover_text(status_label(&row.status));
                        }
                    });
                    table_row.col(|ui| {
                        ui.weak(kind_label(entry.kind));
                    });
                    table_row.col(|ui| {
                        ui.label(egui::RichText::new(entry.id.to_string()).monospace().weak());
                    });
                    table_row.col(|ui| {
                        ui.weak(format_size(entry.size));
                    });
                    table_row.col(|ui| {
                        ui.weak(format_age(entry.modified, now));
                    });
                    let response = table_row.response();
                    if keyboard_row == Some(place) {
                        current = Some(response.rect);
                        let what = describe(state, row);
                        described = Some(match selected {
                            true => what,
                            false => format!("{what}, not selected"),
                        });
                    }
                    // A right-click selects the row too, so the menu and the
                    // panel beside the list are about the same file.
                    if response.clicked() || response.secondary_clicked() {
                        clicked_file = Some(entry.path.clone());
                    }
                    response.context_menu(|ui| {
                        if let Some(action) = row_menu(ui, state, entry.kind, entry.id) {
                            menu_action = Some((entry.path.clone(), action));
                            ui.close();
                        }
                    });
                });
            });
        list_keys::tab_stop(
            ui,
            list_keys::Table {
                list: List::Files,
                rows: shown.inner_rect,
                current,
                described,
                salt: SALT,
                columns: 5,
                last_header,
            },
        );
        if let Some(column) = clicked_header {
            // The user has chosen an order: stop holding the mains on top.
            self.state.mains_on_top = false;
            self.state.sort = self.state.sort.clicked(column);
        }
        if let Some(path) = clicked_file {
            self.state.selected_file = Some(path);
            // So the arrow keys carry on from the row clicked.
            list_keys::take_keyboard(ui, List::Files);
        }
        if let Some((path, action)) = menu_action {
            // The menu is about the row it was opened on, whatever else may
            // have happened to the selection since.
            self.state.selected_file = Some(path);
            self.state.act_on_selected(action);
        }
    }

    /// The "Mark as main" box for the selected file, and the question it
    /// asks before taking the mark away or moving it from another file.
    pub(super) fn main_box(&mut self, ui: &mut egui::Ui, kind: FileKind, id: u64) {
        let what = kind_label(kind).to_lowercase();
        let mut marked = self.state.main_box_ticked(kind, id);
        let tick = ui
            .checkbox(&mut marked, "Mark as main")
            .on_hover_text(format!(
                "Your main {what} is listed first and has (Main) beside its name. There is one \
             main {what} at a time."
            ));
        if tick.changed() {
            self.state.toggle_main_selected();
        }
        let Some((_, _, make_main)) = self.state.main_prompt_for_selected() else {
            return;
        };
        let question = if make_main {
            let current = self
                .state
                .main_of(kind)
                .and_then(|main| name_cell(&self.state.names, kind, main))
                .unwrap_or_else(|| format!("Another {what} (Main)"));
            format!("{current} is your main {what} now. Make this one the main instead?")
        } else {
            format!("Stop marking this as your main {what}?")
        };
        ui.colored_label(theme::WARNING, question);
        ui.horizontal(|ui| {
            if ui.button("Yes").clicked() {
                self.state.confirm_main();
            }
            if ui.button("No").clicked() {
                self.state.cancel_main();
            }
        });
    }

    /// The panel beside the list, about the selected file. All of it
    /// scrolls, so everything can be reached in a small window.
    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        // Another file starts at the top.
        egui::ScrollArea::vertical()
            .id_salt(("details", &self.state.selected_file))
            .auto_shrink([false, false])
            .show(ui, |ui| self.details_contents(ui));
    }

    fn details_contents(&mut self, ui: &mut egui::Ui) {
        let Some(row) = self.state.selected_row() else {
            ui.add_space(8.0);
            ui.strong(START_HINT);
            ui.weak(START_DETAIL);
            return;
        };
        let (kind, id) = (row.entry.kind, row.entry.id);
        ui.add_space(6.0);
        let kind_and_id = format!("{} {id}", kind_label(kind));
        // A name that has just been looked up adds a line here; what is below
        // stays the same widgets.
        ui.scope(|ui| match display_name(&self.state.names, kind, id) {
            Some(name) => {
                ui.heading(egui::RichText::new(name).strong());
                ui.label(kind_and_id);
            }
            None => {
                ui.heading(egui::RichText::new(kind_and_id).strong());
                // One line, as the ID above is once there is a label, so
                // nothing below moves when a label is given: the buttons
                // would otherwise slip away from under a click that also
                // finishes the typing.
                if kind == FileKind::Account {
                    ui.add(egui::Label::new(egui::RichText::new(LABEL_HINT).weak()).truncate());
                }
            }
        });
        ui.label(
            egui::RichText::new(file_name(&row.entry.path))
                .monospace()
                .weak(),
        );
        ui.label(holds_line(kind));
        ui.add_space(6.0);
        if kind == FileKind::Account {
            self.label_box(ui, id);
            ui.add_space(6.0);
        }
        self.main_box(ui, kind, id);
        ui.add_space(6.0);

        let mut chosen = None;
        // One to a row and all the same width, so they read as a list.
        let width = ui.available_width();
        for choice in self.state.file_choices() {
            let button = if choice.primary {
                primary_button(choice.label, choice.enabled)
            } else {
                egui::Button::new(choice.label)
            };
            if ui
                .add_enabled(choice.enabled, button.min_size(egui::vec2(width, 0.0)))
                .on_hover_text(choice.hover)
                .on_disabled_hover_text(choice.why_not)
                .clicked()
            {
                chosen = Some(choice.action);
            }
        }
        if let Some(action) = chosen {
            self.state.act_on_selected(action);
            return;
        }
        ui.add_space(6.0);
        let Some(row) = self.state.selected_row() else {
            return;
        };
        match &row.status {
            Status::Pending => {
                ui.weak("Checking…");
            }
            Status::Unreadable(error) => {
                let reason = format!("Reason: {error}.");
                let text = egui::RichText::new(unusable_text(error)).color(theme::PROBLEM);
                ui.horizontal_wrapped(|ui| {
                    marker(ui, theme::PROBLEM, text).on_hover_text(&reason);
                });
                // Also here, for anyone who can't hover.
                technical_details(ui, |ui| {
                    ui.label(reason);
                });
            }
            Status::Readable(summary) => {
                let written_by = if summary.format_version == 0 {
                    "the EVE client"
                } else {
                    "a settings tool"
                };
                ui.horizontal(|ui| {
                    marker(ui, theme::OK, format!("Last written by {written_by}."));
                });
                ui.add_space(6.0);
                technical_details(ui, |ui| {
                    ui.strong(counted(summary.sections.len(), "section", "sections"));
                    egui::Grid::new("sections").striped(true).show(ui, |ui| {
                        for section in &summary.sections {
                            ui.monospace(&section.name);
                            match section.entries {
                                Some(count) => ui.label(counted(count, "entry", "entries")),
                                None => ui.weak("single setting"),
                            };
                            ui.end_row();
                        }
                    });
                });
            }
        }
    }

    /// The box for the user's own label for account `id`. Account IDs can't
    /// be looked up, so without one an account is only a number. It is in
    /// the same place whether or not there is a label yet.
    fn label_box(&mut self, ui: &mut egui::Ui, id: u64) {
        ui.horizontal(|ui| {
            ui.label("Label");
            // A fixed ID: the heading above gains a line once there is
            // a label, which would otherwise move the box to a new ID
            // and take the keyboard away mid-word.
            let edit = egui::TextEdit::singleline(self.state.label_draft(id))
                .id(egui::Id::new(("account label", id)))
                .hint_text("A label for this account")
                .desired_width(180.0);
            if named(ui.add(edit), "Account label").lost_focus() {
                let cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
                self.state.finish_label_draft(cancelled);
            }
        });
    }
}

/// Shown beside the list while nothing is selected: the first step.
pub(super) const START_HINT: &str = "Select a character or account in the list.";
const START_DETAIL: &str = "To copy settings, select the one to copy from. What you can do with a \
                            file is shown here once it is selected.";

/// Why an account wants a label.
const LABEL_HINT: &str = "Add a label below to tell it apart.";

/// What only someone looking into a problem needs, folded away.
fn technical_details(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.0);
    ui.collapsing("Technical details", contents);
}

/// What a screen reader says for a row of the list.
fn describe(state: &State, row: &Row) -> String {
    let (kind, id) = (row.entry.kind, row.entry.id);
    let kind_and_id = format!("{} {id}", kind_label(kind));
    match name_cell(&state.names, kind, id) {
        Some(name) => format!("{name}, {kind_and_id}"),
        None => kind_and_id,
    }
}

/// A row's right-click menu: "Mark as main" and the same choices as the
/// panel beside the list, for the file that was right-clicked (which is
/// selected by then). Returns what was chosen.
fn row_menu(ui: &mut egui::Ui, state: &State, kind: FileKind, id: u64) -> Option<RowAction> {
    let mut chosen = None;
    let mut marked = state.main_box_ticked(kind, id);
    if ui.checkbox(&mut marked, "Mark as main").changed() {
        chosen = Some(RowAction::ToggleMain);
    }
    ui.separator();
    for choice in state.file_choices() {
        if ui
            .add_enabled(choice.enabled, egui::Button::new(choice.label))
            .on_hover_text(choice.hover)
            .on_disabled_hover_text(choice.why_not)
            .clicked()
        {
            chosen = Some(choice.action);
        }
    }
    chosen
}
