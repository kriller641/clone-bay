//! Drawing the file list: the toolbar, the folder prompt, the table, the
//! panel beside it and a row's right-click menu.

use super::*;

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        // What applies to the whole profile, then what narrows the list.
        ui.horizontal(|ui| {
            ui.label("Profile");
            let current = self
                .state
                .selected_profile
                .and_then(|index| self.state.profiles.get(index))
                .map_or_else(|| "None".to_owned(), profile_label);
            let mut chosen = None;
            egui::ComboBox::from_id_salt("profile")
                .selected_text(current)
                .width(360.0)
                .show_ui(ui, |ui| {
                    for (index, profile) in self.state.profiles.iter().enumerate() {
                        let selected = self.state.selected_profile == Some(index);
                        if ui
                            .selectable_label(selected, profile_label(profile))
                            .clicked()
                        {
                            chosen = Some(index);
                        }
                    }
                });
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
                .button("Rescan")
                .on_hover_text("List this profile's files again")
                .clicked()
            {
                self.state.rescan();
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.state.search)
                    .hint_text("Search name or ID")
                    .desired_width(200.0),
            );
            ui.selectable_value(&mut self.state.filter, KindFilter::All, "All");
            ui.selectable_value(&mut self.state.filter, KindFilter::Characters, "Characters");
            ui.selectable_value(&mut self.state.filter, KindFilter::Accounts, "Accounts");
        });
        ui.add_space(4.0);
    }

    pub(super) fn folder_prompt(&mut self, ui: &mut egui::Ui) {
        ui.label("Folder that holds your EVE settings:");
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.state.folder_input)
                    .hint_text(r"%LOCALAPPDATA%\CCP\EVE")
                    .desired_width(480.0),
            );
            let entered =
                edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.button("Open").clicked() || entered {
                let folder = PathBuf::from(self.state.folder_input.trim());
                self.state.open_folder(&folder);
            }
        });
    }

    pub(super) fn file_table(&mut self, ui: &mut egui::Ui) {
        let state = &self.state;
        let visible = visible_rows(
            &state.rows,
            state.filter,
            &state.search,
            state.sort,
            &state.names,
        );
        // Until the user sorts the list themselves, their main character
        // and account stay at the top.
        let visible = if state.mains_on_top {
            mains_first(&state.rows, visible, &state.names)
        } else {
            visible
        };
        if visible.is_empty() {
            ui.weak(if state.rows.is_empty() {
                "This profile has no settings files."
            } else {
                "No files match the search."
            });
            return;
        }
        let now = SystemTime::now();
        // Text in a row would otherwise be selectable and swallow the click
        // that is meant to select the row.
        ui.style_mut().interaction.selectable_labels = false;
        let mut clicked_header = None;
        let mut clicked_file = None;
        let mut menu_action = None;
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            // Cells would otherwise stack what they hold, at the top of the row.
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(190.0).at_least(80.0).clip(true))
            .column(Column::auto().at_least(80.0))
            .column(Column::auto().at_least(120.0))
            .column(Column::auto().at_least(80.0))
            .column(Column::remainder().clip(true))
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
                        if sort_header(ui, title, column, state.sort) {
                            clicked_header = Some(column);
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(theme::ROW_HEIGHT, visible.len(), |mut table_row| {
                    let row = &state.rows[visible[table_row.index()]];
                    let entry = &row.entry;
                    table_row.set_selected(state.selected_file.as_ref() == Some(&entry.path));
                    table_row.col(|ui| {
                        let name = name_cell(&state.names, entry.kind, entry.id);
                        let unusable = matches!(row.status, Status::Unreadable(_));
                        match (name, entry.kind) {
                            (Some(name), _) if unusable => ui.weak(name),
                            (Some(name), _) => ui.strong(name),
                            (None, FileKind::Account) => ui.weak("no label"),
                            (None, FileKind::Character) => ui.label(""),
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
                    // A right-click selects the row too, so the menu and the
                    // panel beside the list are about the same file.
                    if response.clicked() || response.secondary_clicked() {
                        clicked_file = Some(entry.path.clone());
                    }
                    response.context_menu(|ui| {
                        if let Some(action) = row_menu(ui, state, entry.kind, entry.id) {
                            menu_action = Some(action);
                            ui.close();
                        }
                    });
                });
            });
        if let Some(column) = clicked_header {
            // The user has chosen an order: stop holding the mains on top.
            self.state.mains_on_top = false;
            self.state.sort = self.state.sort.clicked(column);
        }
        if let Some(path) = clicked_file {
            self.state.selected_file = Some(path);
        }
        if let Some(action) = menu_action {
            self.state.act_on_selected(action);
        }
    }

    /// The "Mark as main" box for the selected file, and the question it
    /// asks before taking the mark away or moving it from another file.
    pub(super) fn main_box(&mut self, ui: &mut egui::Ui, kind: FileKind, id: u64) {
        let what = kind_label(kind).to_lowercase();
        let mut marked = self.state.main_of(kind) == Some(id);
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

    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        let Some(row) = self.state.selected_row() else {
            ui.add_space(8.0);
            ui.weak("Select a file to see what it contains.");
            return;
        };
        let (kind, id) = (row.entry.kind, row.entry.id);
        ui.add_space(6.0);
        let kind_and_id = format!("{} {id}", kind_label(kind));
        match display_name(&self.state.names, kind, id) {
            Some(name) => {
                ui.heading(egui::RichText::new(name).strong());
                ui.label(kind_and_id);
            }
            None => {
                ui.heading(egui::RichText::new(kind_and_id).strong());
            }
        }
        ui.label(
            egui::RichText::new(file_name(&row.entry.path))
                .monospace()
                .weak(),
        );
        ui.add_space(6.0);
        self.main_box(ui, kind, id);
        ui.add_space(6.0);

        let mut chosen = None;
        // One to a row and all the same width, so they read as a list.
        let width = ui.available_width();
        for choice in self.state.file_choices() {
            let button = if choice.primary {
                primary_button(choice.label)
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
        if kind == FileKind::Account {
            // Account IDs can't be looked up, so the user names them.
            ui.horizontal(|ui| {
                ui.label("Label");
                // A fixed ID: the heading above gains a line once there is
                // a label, which would otherwise move the box to a new ID
                // and take the keyboard away mid-word.
                let edit = egui::TextEdit::singleline(self.state.label_draft(id))
                    .id(egui::Id::new(("account label", id)))
                    .hint_text("A name for this account")
                    .desired_width(180.0);
                if ui.add(edit).lost_focus() {
                    let cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    self.state.finish_label_draft(cancelled);
                }
            });
            ui.add_space(6.0);
        }
        let Some(row) = self.state.selected_row() else {
            return;
        };
        match &row.status {
            Status::Pending => {
                ui.weak("Checking…");
            }
            Status::Unreadable(error) => {
                let text = egui::RichText::new("This file can't be used.").color(theme::PROBLEM);
                ui.horizontal(|ui| marker(ui, theme::PROBLEM, text));
                ui.label(format!("Reason: {error}."));
                ui.weak("Nothing has been changed.");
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
                ui.strong(counted(summary.sections.len(), "section", "sections"));
                egui::ScrollArea::vertical().show(ui, |ui| {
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
}

/// A row's right-click menu: "Mark as main" and the same choices as the
/// panel beside the list, for the file that was right-clicked (which is
/// selected by then). Returns what was chosen.
fn row_menu(ui: &mut egui::Ui, state: &State, kind: FileKind, id: u64) -> Option<RowAction> {
    let mut chosen = None;
    let mut marked = state.main_of(kind) == Some(id);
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

fn profile_label(profile: &clone_bay_core::discovery::Profile) -> String {
    format!("{}  ({})", profile.name, profile.install)
}
