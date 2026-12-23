//! Drawing the copy screens. All decisions live in `copy_flow`.

use std::path::Path;
use std::time::SystemTime;

use clone_bay_core::copy::{is_harmless_skip, Action, CopyPlan, CopyReport, Outcome};
use clone_bay_core::discovery::{file_name, FileKind};
use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::copy_flow::{
    go_on_label, go_on_note, holds_note, kept_summary, Candidate, ChatPicker, CopyFlow, Stage,
};
use crate::list_keys::{self, List};
use crate::list_model::screen_title;
use crate::list_model::{
    counted, format_age, format_size, kind_label, no_name_text, SortColumn, SEARCH_HINT,
};
use crate::theme::{self, ROW_HEIGHT};
use crate::widgets::Request;
use crate::widgets::{
    backup_folder_button, eve_closed_box, footer, footer_row, marker, named, note, primary_button,
    problem_line, row_tick, sort_header, steps, success_line,
};

/// The steps of a copy, as shown at the top of every copy screen.
const STEPS: [&str; 3] = ["Choose", "Review", "Done"];

/// Where an account is given a label: not here.
const LABEL_WHERE: &str =
    "To give this account a label, go back to the file list, select it and type one beside the \
     list.";

/// Shown on the review when the copy won't pass on the tab the source's
/// overview was left on.
pub const FIRST_TAB_NOTE: &str = "The source's overview was left on a tab other than the first. \
     The files copied onto will open on their first tab.";

/// One line saying what will happen to a target.
pub fn action_text(action: &Action, kind: FileKind) -> String {
    match action {
        Action::ExactCopy => "Exact copy".to_owned(),
        Action::KeepOwn { kept } if kept.is_empty() => format!(
            "Copy. It has no {} stored, so it gets none",
            kept_summary(kind)
        ),
        Action::KeepOwn { kept } => format!("Copy, keeping its own {}", kept.join(", ")),
        Action::Chosen { channels_added: 0 } => "Copy the chosen settings".to_owned(),
        Action::Chosen { channels_added } => format!(
            "Copy the chosen settings, adding {}",
            counted(*channels_added, "chat channel", "chat channels")
        ),
        Action::Skip { reason } => format!("Skipped: {reason}"),
    }
}

/// One line saying what happened to a target.
pub fn outcome_text(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Written => "Copied".to_owned(),
        Outcome::Skipped(reason) => format!("Skipped: {reason}"),
        Outcome::Failed(reason) => format!("NOT copied: {reason}"),
    }
}

/// The headline of the review screen.
pub fn review_headline(plan: &CopyPlan) -> String {
    let skipped = plan.targets.len() - plan.writable();
    let mut text = match plan.writable() {
        0 => "None of the chosen files can be overwritten".to_owned(),
        n => format!("{} will be overwritten", counted(n, "file", "files")),
    };
    if skipped > 0 {
        text.push_str(&format!(", {skipped} skipped"));
    }
    text.push('.');
    text
}

/// The headline of the result screen.
pub fn result_headline(report: &CopyReport) -> String {
    let mut text = format!(
        "Copied onto {}.",
        counted(report.written(), "file", "files")
    );
    let skipped = report
        .outcomes
        .iter()
        .filter(|(_, outcome)| matches!(outcome, Outcome::Skipped(_)))
        .count();
    if skipped > 0 {
        text.push_str(&format!(" {} skipped.", counted(skipped, "file", "files")));
    }
    if report.failed() > 0 {
        text.push_str(&format!(
            " {} could not be copied onto.",
            counted(report.failed(), "file", "files")
        ));
    }
    text
}

/// The heading of every copy screen: whose settings are being copied.
pub fn source_title(flow: &CopyFlow) -> String {
    screen_title(
        "Copy settings from",
        &flow.source,
        flow.source_name.as_deref(),
    )
}

pub fn draw(ui: &mut egui::Ui, flow: &mut CopyFlow) -> Request {
    let mut request = Request::None;
    // "Open the backup folder" and the offer to copy the other kind of file,
    // acted on once the report is drawn.
    let mut open_backups = false;
    let mut go_on = false;
    ui.add_space(4.0);
    steps(ui, &STEPS, flow.stage.step());
    ui.heading(egui::RichText::new(source_title(flow)).strong());
    ui.add_space(6.0);
    match &flow.stage {
        Stage::Picking => request = picking(ui, flow),
        Stage::Planning => working(ui, "Checking files", flow.progress()),
        Stage::Copying => working(ui, "Copying", flow.progress()),
        Stage::Reviewing(_) => request = reviewing(ui, flow),
        Stage::Done(result) => {
            footer(ui, |ui| {
                problem_line(ui, flow.folder_problem.as_deref());
                let offer = flow.offers_other_kind();
                if offer {
                    ui.label(go_on_note(flow.source.kind));
                }
                footer_row(ui, |ui| {
                    if ui.button("Back to the file list").clicked() {
                        request = Request::Close;
                    }
                    if offer && ui.button(go_on_label(flow.source.kind)).clicked() {
                        go_on = true;
                    }
                });
            });
            let mut every_file = flow.show_every_file;
            match result {
                Ok(report) => {
                    open_backups = egui::ScrollArea::vertical()
                        .id_salt("result")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            done(ui, report, &|path| flow.title_of(path), &mut every_file)
                        })
                        .inner;
                }
                Err(reason) => {
                    let reason = crate::list_model::capitalise(reason);
                    ui.colored_label(ui.visuals().error_fg_color, format!("{reason}."));
                }
            }
            flow.show_every_file = every_file;
        }
    }
    if open_backups {
        flow.show_backups();
    }
    if go_on {
        flow.go_on_to_other_kind();
        request = Request::Close;
    }
    request
}

fn working(ui: &mut egui::Ui, what: &str, (done, total): (usize, usize)) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(format!("{what}: {done} of {total}"));
    });
}

fn picking(ui: &mut egui::Ui, flow: &mut CopyFlow) -> Request {
    let mut request = Request::None;
    if flow.candidates.is_empty() {
        ui.weak("There are no other files of this kind in this profile.");
        ui.add_space(8.0);
        if ui.button("Back to the file list").clicked() {
            request = Request::Close;
        }
        return request;
    }

    problem_line(ui, flow.choice_problem.as_deref());
    // The buttons first, so they keep their place at the bottom of the
    // window (see `footer`).
    footer(ui, |ui| {
        ui.horizontal(|ui| {
            let check =
                ui.add_enabled(flow.can_check(), primary_button("Review", flow.can_check()));
            if check
                .on_hover_text("Looks at each file and shows what would happen. Changes nothing.")
                .clicked()
            {
                flow.start_plan();
            }
            if ui.button("Back to the file list").clicked() {
                request = Request::Close;
            }
            ui.label(format!(
                "{} ticked",
                counted(flow.ticked(), "file", "files")
            ));
            if !flow.scope.chooses_something() {
                ui.weak("Nothing is chosen to copy.");
            }
        });
    });
    // A column would otherwise reach down behind the buttons.
    let height = ui.available_height();
    ui.columns(2, |columns| {
        for column in columns.iter_mut() {
            column.set_max_height(height);
        }
        scope_picker(&mut columns[0], flow);
        target_picker(&mut columns[1], flow);
    });
    request
}

/// The left half of the picking screen: what to copy. All of it scrolls, so
/// in a small window it stays clear of the buttons.
fn scope_picker(ui: &mut egui::Ui, flow: &mut CopyFlow) {
    let kind = flow.source.kind;
    let scope = &mut flow.scope;
    egui::ScrollArea::vertical()
        .id_salt("scope")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.strong("What to copy");
            ui.radio_value(&mut scope.everything, true, "Everything");
            ui.radio_value(&mut scope.everything, false, "Only what I tick");
            note(ui, theme::NOTE, |ui| {
                ui.vertical(|ui| {
                    ui.label(holds_note(kind));
                    ui.label(scope.kept_note(kind));
                });
            });
            if scope.everything {
                return;
            }
            ui.indent("groups", |ui| {
                for (group, ticked) in &mut scope.groups {
                    ui.checkbox(ticked, group.label);
                }
                if let Some(chat) = &mut scope.chat {
                    chat_picker(ui, chat);
                }
                ui.checkbox(&mut scope.everything_else, "Everything else")
                    .on_hover_text("Every setting that isn't in one of the groups above");
            });
        });
}

fn chat_picker(ui: &mut egui::Ui, chat: &mut ChatPicker) {
    if let Some(problem) = &chat.problem {
        ui.add_enabled(false, egui::Checkbox::new(&mut false, "Chat channels"));
        ui.weak(format!(
            "Can't read this character's chat channels: {problem}."
        ));
        return;
    }
    if chat.channels.is_empty() {
        ui.add_enabled(false, egui::Checkbox::new(&mut false, "Chat channels"));
        ui.weak("This character has no player channels to copy.");
        return;
    }
    ui.checkbox(&mut chat.ticked, "Chat channels")
        .on_hover_text(
            "Adds the channels you tick to each file. Channels a file already has are kept.",
        );
    if chat.ticked {
        ui.indent("channels", |ui| {
            for (channel, ticked) in &mut chat.channels {
                ui.checkbox(ticked, channel.name.as_str());
            }
        });
    }
}

/// The right half of the picking screen: which files to copy onto.
fn target_picker(ui: &mut egui::Ui, flow: &mut CopyFlow) {
    ui.strong("Copy onto");
    ui.horizontal_wrapped(|ui| {
        let search = ui.add(
            egui::TextEdit::singleline(&mut flow.search)
                .hint_text(SEARCH_HINT)
                .desired_width(170.0),
        );
        named(search, SEARCH_HINT);
        if ui.button("Tick all shown").clicked() {
            flow.tick_visible(true);
        }
        if ui.button("Untick all shown").clicked() {
            flow.tick_visible(false);
        }
        ui.weak("Shift-click ticks a range");
    });
    ui.add_space(4.0);
    let visible = flow.visible();
    // Room for the rows is what is left under the column headers.
    let header_height = ROW_HEIGHT + ui.spacing().item_spacing.y;
    let page = list_keys::rows_in(ui, ui.available_height() - header_height);
    let mut scroll_to =
        list_keys::step(ui, List::Targets).and_then(|step| flow.step_cursor(&visible, step, page));
    if list_keys::space(ui, List::Targets) {
        let shift = ui.input(|input| input.modifiers.shift);
        scroll_to = flow.tick_cursor(&visible, shift);
    }
    let current = flow.keyboard_row(&visible);
    if list_keys::arrived(ui, List::Targets, current.map(|row| visible[row])) {
        scroll_to = current;
    }
    // Sideways only when the window is too narrow for the columns.
    egui::ScrollArea::horizontal()
        .id_salt("targets sideways")
        .auto_shrink([false, false])
        .show(ui, |ui| target_rows(ui, flow, &visible, scroll_to));
}

/// The table of files to copy onto, scrolled to show the row at `scroll_to`.
fn target_rows(
    ui: &mut egui::Ui,
    flow: &mut CopyFlow,
    visible: &[usize],
    scroll_to: Option<usize>,
) {
    const SALT: &str = "targets";
    let now = SystemTime::now();
    let (candidates, sort) = (&flow.candidates, flow.sort);
    let looking_up = flow.looking_up_names;
    let keyboard_row = flow.keyboard_row(visible);
    let mut clicked_header = None;
    let mut toggled = None;
    let mut last_header = None;
    let mut current = None;
    let mut described = None;
    // Text in a row would otherwise be selectable and swallow the click
    // that is meant to tick the row.
    ui.style_mut().interaction.selectable_labels = false;
    let mut table = TableBuilder::new(ui)
        .id_salt(SALT)
        .striped(true)
        .resizable(true)
        // Not a Tab stop each: the whole list is one (see `list_keys`).
        .sense(egui::Sense::CLICK)
        // Cells would otherwise stack what they hold, at the top of the row.
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .auto_shrink(false)
        // However short the window, the list stays above the buttons.
        .min_scrolled_height(0.0)
        .animate_scrolling(false)
        .column(Column::exact(22.0 + theme::ROW_INSET))
        // The name gets whatever the others leave, as in the file list.
        .column(
            Column::remainder()
                .at_least(120.0)
                .clip(true)
                .resizable(false),
        )
        .column(Column::auto().at_least(100.0))
        .column(Column::auto().at_least(70.0))
        .column(Column::auto().at_least(110.0));
    if let Some(row) = scroll_to {
        table = table.scroll_to_row(row, None);
    }
    let shown = table
        .header(ROW_HEIGHT, |mut header| {
            header.col(|_| {});
            let columns = [
                ("Name", SortColumn::Name),
                ("ID", SortColumn::Id),
                ("Size", SortColumn::Size),
                ("Last changed", SortColumn::Modified),
            ];
            for (title, column) in columns {
                header.col(|ui| {
                    let header = sort_header(ui, title, column, sort);
                    if header.clicked() {
                        clicked_header = Some(column);
                    }
                    last_header = Some(header.id);
                });
            }
        })
        .body(|body| {
            body.rows(ROW_HEIGHT, visible.len(), |mut table_row| {
                let place = table_row.index();
                let index = visible[place];
                let candidate = &candidates[index];
                let usable = candidate.unusable.is_none();
                table_row.col(|ui| {
                    ui.add_space(theme::ROW_INSET);
                    row_tick(ui, candidate.ticked, usable, &describe(candidate));
                });
                table_row.col(|ui| {
                    match (&candidate.name, candidate.entry.kind) {
                        (Some(name), _) if usable => ui.strong(name),
                        (Some(name), _) => ui.weak(name),
                        (None, FileKind::Account) => ui
                            .weak(no_name_text(FileKind::Account, looking_up))
                            .on_hover_text(LABEL_WHERE),
                        (None, kind) => ui.weak(no_name_text(kind, looking_up)),
                    };
                    if let Some(reason) = &candidate.unusable {
                        let text = egui::RichText::new("Can't use").color(theme::PROBLEM);
                        marker(ui, theme::PROBLEM, text).on_hover_text(reason);
                    }
                });
                table_row.col(|ui| {
                    ui.label(
                        egui::RichText::new(candidate.entry.id.to_string())
                            .monospace()
                            .weak(),
                    );
                });
                table_row.col(|ui| {
                    ui.weak(format_size(candidate.entry.size));
                });
                table_row.col(|ui| {
                    ui.weak(format_age(candidate.entry.modified, now));
                });
                // Clicking anywhere in a row ticks it.
                let response = table_row.response();
                if response.clicked() {
                    toggled = Some(index);
                }
                if keyboard_row == Some(place) {
                    current = Some(response.rect);
                    let tick = if candidate.ticked {
                        "ticked"
                    } else {
                        "not ticked"
                    };
                    described = Some(match usable {
                        true => format!("{}, {tick}", describe(candidate)),
                        false => format!("{}, can't be used", describe(candidate)),
                    });
                }
            });
        });
    list_keys::tab_stop(
        ui,
        list_keys::Table {
            list: List::Targets,
            rows: shown.inner_rect,
            current,
            described,
            salt: SALT,
            columns: 5,
            last_header,
        },
    );
    if let Some(column) = clicked_header {
        flow.sort = flow.sort.clicked(column);
    }
    if let Some(index) = toggled {
        let shift = ui.input(|input| input.modifiers.shift);
        flow.click_row(index, shift);
        // So the arrow keys carry on from the row clicked.
        flow.put_cursor(index);
        list_keys::take_keyboard(ui, List::Targets);
    }
}

/// What a screen reader says for a row of the list.
fn describe(candidate: &Candidate) -> String {
    let entry = &candidate.entry;
    let kind_and_id = format!("{} {}", kind_label(entry.kind), entry.id);
    match &candidate.name {
        Some(name) => format!("{name}, {kind_and_id}"),
        None => kind_and_id,
    }
}

/// Whether a file was skipped for a reason the user should look at.
fn skipped_for_a_reason(report: &CopyReport) -> bool {
    report.outcomes.iter().any(
        |(_, outcome)| matches!(outcome, Outcome::Skipped(reason) if !is_harmless_skip(reason)),
    )
}

/// The colour of a line about a skipped file: a warning, unless the file is
/// already as the user wants it.
fn skip_colour(ui: &egui::Ui, reason: &str) -> egui::Color32 {
    if is_harmless_skip(reason) {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().warn_fg_color
    }
}

/// The targets of a plan by their place in it, in the order the review lists
/// them: those that will be overwritten, then those that will be skipped.
pub fn review_rows(plan: &CopyPlan) -> Vec<usize> {
    let skipped = |&index: &usize| matches!(plan.targets[index].action, Action::Skip { .. });
    let (skipped, overwritten): (Vec<usize>, Vec<usize>) =
        (0..plan.targets.len()).partition(skipped);
    overwritten.into_iter().chain(skipped).collect()
}

/// The room for a file's name, then for its file name, in a list of files.
const TITLE_WIDTH: f32 = 220.0;
const FILE_NAME_WIDTH: f32 = 170.0;

/// One file in the review or the result: whose it is, its file name, and
/// what will happen or happened to it, wrapped if it is long.
fn file_row(ui: &mut egui::Ui, place: usize, title: &str, path: &Path, text: egui::RichText) {
    let fill = if place.is_multiple_of(2) {
        ui.visuals().faint_bg_color
    } else {
        egui::Color32::TRANSPARENT
    };
    let cell = |ui: &mut egui::Ui, width: f32, label: egui::Label| {
        let size = egui::vec2(width, ui.text_style_height(&egui::TextStyle::Body));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_width(width);
            ui.add(label.truncate());
        });
    };
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(4, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let title = egui::RichText::new(title).strong();
                cell(ui, TITLE_WIDTH, egui::Label::new(title));
                let name = egui::RichText::new(file_name(path)).monospace().weak();
                cell(ui, FILE_NAME_WIDTH, egui::Label::new(name));
                ui.add(egui::Label::new(text).wrap());
            });
        });
}

fn reviewing(ui: &mut egui::Ui, flow: &mut CopyFlow) -> Request {
    let mut request = Request::None;
    // The buttons first, so they keep their place at the bottom (see
    // `footer`). Pressing one may end the review, so the plan is looked at
    // again below.
    footer(ui, |ui| {
        if let Some(refusal) = &flow.refusal {
            ui.colored_label(ui.visuals().error_fg_color, format!("{refusal}."));
        }
        if flow.needs_eve_confirmation {
            eve_closed_box(ui, &mut flow.eve_closed_confirmed);
        }
        footer_row(ui, |ui| {
            let copy = ui.add_enabled(flow.can_copy(), primary_button("Copy now", flow.can_copy()));
            if copy.clicked() {
                flow.start_copy();
            }
            if ui.button("Back").clicked() {
                flow.back_to_picking();
            }
            if ui.button("Back to the file list").clicked() {
                request = Request::Close;
            }
        });
    });
    let Stage::Reviewing(plan) = &flow.stage else {
        return request;
    };

    // All of it scrolls, not just the list, so the list can be read however
    // small the window is.
    egui::ScrollArea::vertical()
        .id_salt(("review", flow.reviews))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.strong(review_headline(plan));
            ui.label(format!("Copying: {}.", flow.scope.summary()));
            if plan.resets_overview_tab() {
                ui.label(FIRST_TAB_NOTE);
            }
            note(ui, theme::NOTE, |ui| {
                ui.strong("Nothing has been changed yet.");
                ui.label(
                    "The files to be overwritten, and the one copied from, are backed up as they \
                     are now before anything is written, in clone-bay-backups in the profile folder.",
                );
            });
            ui.add_space(6.0);
            for (place, index) in review_rows(plan).into_iter().enumerate() {
                let target = &plan.targets[index];
                let mut text = egui::RichText::new(action_text(&target.action, plan.kind));
                if let Action::Skip { reason } = &target.action {
                    text = text.color(skip_colour(ui, reason));
                }
                file_row(ui, place, &flow.title_of(&target.path), &target.path, text);
            }
        });
    request
}

/// Which files the result screen lists, by their place in the report: all
/// of them, or only the ones that were not copied onto.
pub fn result_rows(report: &CopyReport, every_file: bool) -> Vec<usize> {
    (0..report.outcomes.len())
        .filter(|&index| every_file || report.outcomes[index].1 != Outcome::Written)
        .collect()
}

/// Where the `files` copied onto were backed up, and the file copied from:
/// that one has an older backup when it hasn't changed since.
fn backed_up_text(report: &CopyReport, files: usize) -> String {
    let as_before = if files == 1 {
        "as it was"
    } else {
        "as they were"
    };
    let source = if report.source_backup.starts_with(&report.backup_dir) {
        "there too".to_owned()
    } else {
        format!("in {}", report.source_backup.display())
    };
    format!(
        "Backed up in {}, {as_before} just before this copy. The file copied from is backed up \
         {source}.",
        report.backup_dir.display()
    )
}

fn done(
    ui: &mut egui::Ui,
    report: &CopyReport,
    title_of: &dyn Fn(&Path) -> String,
    every_file: &mut bool,
) -> bool {
    if report.failed() > 0 {
        ui.colored_label(ui.visuals().error_fg_color, result_headline(report));
    } else if skipped_for_a_reason(report) {
        // Some of what was asked for wasn't done, so no plain success.
        ui.horizontal_wrapped(|ui| {
            let text = egui::RichText::new(result_headline(report)).color(theme::WARNING);
            marker(ui, theme::WARNING, text);
        });
    } else {
        success_line(ui, &result_headline(report), None, |_| {});
    }
    let backed_up = report
        .outcomes
        .iter()
        .filter(|(_, outcome)| !matches!(outcome, Outcome::Skipped(_)))
        .count();
    ui.label(backed_up_text(report, backed_up));
    let open = backup_folder_button(ui);
    ui.weak("To undo a file: select it in the file list and choose \"Restore from a backup\".");
    ui.add_space(6.0);
    // The headline is the summary, and only the files that were not copied
    // onto are listed unless all are asked for: the review has already named
    // every file, and a long list would hide the few that matter now.
    let rows = result_rows(report, *every_file);
    ui.horizontal(|ui| {
        ui.checkbox(every_file, "Show every file");
        if rows.is_empty() {
            ui.weak("Every file was copied onto.");
        } else if !*every_file {
            ui.weak("Only the files that were not copied onto are listed.");
        }
    });
    for (place, index) in rows.into_iter().enumerate() {
        let (path, outcome) = &report.outcomes[index];
        let text = egui::RichText::new(outcome_text(outcome));
        let text = match outcome {
            Outcome::Written => text,
            Outcome::Skipped(reason) => text.color(skip_colour(ui, reason)),
            Outcome::Failed(_) => text.color(ui.visuals().error_fg_color),
        };
        file_row(ui, place, &title_of(path), path, text);
    }
    open
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    use super::*;

    fn report(outcomes: &[Outcome]) -> CopyReport {
        CopyReport {
            backup_dir: PathBuf::from("backups"),
            source_backup: PathBuf::from("backups"),
            outcomes: outcomes
                .iter()
                .enumerate()
                .map(|(n, outcome)| (PathBuf::from(format!("core_user_{n}.dat")), outcome.clone()))
                .collect(),
        }
    }

    #[test]
    fn the_result_headline_counts_copies_and_mentions_failures_only_when_there_are_some() {
        let failed = Outcome::Failed("x".into());
        let skipped = Outcome::Skipped("x".into());
        assert_eq!(
            result_headline(&report(&[Outcome::Written])),
            "Copied onto 1 file."
        );
        assert_eq!(
            result_headline(&report(&[Outcome::Written, Outcome::Written, skipped])),
            "Copied onto 2 files. 1 file skipped."
        );
        assert_eq!(
            result_headline(&report(&[Outcome::Written, failed.clone()])),
            "Copied onto 1 file. 1 file could not be copied onto."
        );
        assert_eq!(
            result_headline(&report(&[failed.clone(), failed])),
            "Copied onto 0 files. 2 files could not be copied onto."
        );
    }

    #[test]
    fn progress_is_shown_as_done_of_total() {
        let harness = Harness::new_ui(|ui| working(ui, "Copying", (3, 10)));
        harness.get_by_label("Copying: 3 of 10");
    }

    #[test]
    fn the_result_screen_lists_only_what_was_not_copied_until_asked() {
        let mixed = report(&[
            Outcome::Written,
            Outcome::Skipped("the file is read-only".into()),
            Outcome::Failed("denied".into()),
            Outcome::Written,
        ]);
        assert_eq!(result_rows(&mixed, false), [1, 2]);
        assert_eq!(result_rows(&mixed, true), [0, 1, 2, 3]);
        assert_eq!(
            result_headline(&mixed),
            "Copied onto 2 files. 1 file skipped. 1 file could not be copied onto."
        );

        let harness = Harness::new_ui(|ui| {
            done(ui, &mixed, &|_| String::new(), &mut false);
        });
        harness.get_by_label("Only the files that were not copied onto are listed.");
        harness.get_by_label("core_user_1.dat");
        harness.get_by_label("core_user_2.dat");
        assert!(harness.query_by_label("core_user_0.dat").is_none());
        assert!(harness.query_by_label("core_user_3.dat").is_none());
        assert!(harness.query_by_label("Copied").is_none());

        let clean = report(&[Outcome::Written, Outcome::Written]);
        assert!(result_rows(&clean, false).is_empty());
        let harness = Harness::new_ui(|ui| {
            done(ui, &clean, &|_| String::new(), &mut false);
        });
        harness.get_by_label("Copied onto 2 files.");
        harness.get_by_label("Every file was copied onto.");
        assert!(harness.query_by_label("core_user_0.dat").is_none());
    }

    #[test]
    fn the_result_is_only_plain_success_when_nothing_needs_a_look() {
        let harmless = Outcome::Skipped("it already has these settings".into());
        let read_only = Outcome::Skipped("the file is read-only".into());
        for (outcomes, says, colour) in [
            (
                vec![Outcome::Written, harmless.clone()],
                "Copied onto 1 file. 1 file skipped.",
                theme::OK,
            ),
            (
                vec![Outcome::Written, harmless, read_only],
                "Copied onto 1 file. 2 files skipped.",
                theme::WARNING,
            ),
        ] {
            let report = report(&outcomes);
            let harness = Harness::new_ui(|ui| {
                done(ui, &report, &|_| String::new(), &mut false);
            });
            harness.get_by_label(says);
            let shapes = harness.output().shapes.iter();
            let dots: Vec<_> = shapes
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Circle(dot) => Some(dot.fill),
                    _ => None,
                })
                .collect();
            assert_eq!(dots, [colour], "{says}");
        }
    }

    #[test]
    fn the_result_says_where_an_older_backup_of_the_source_is() {
        let mut report = report(&[Outcome::Written]);
        report.source_backup = PathBuf::from("older");
        assert_eq!(
            backed_up_text(&report, 1),
            "Backed up in backups, as it was just before this copy. The file copied from is \
             backed up in older."
        );
    }

    #[test]
    fn the_result_screen_lists_every_file_with_what_happened() {
        let report = report(&[
            Outcome::Written,
            Outcome::Skipped("the file is read-only".into()),
            Outcome::Failed("it couldn't be written (denied), so it was left untouched".into()),
        ]);
        let title_of = |path: &Path| {
            if path.ends_with("core_user_1.dat") {
                "Second account".to_owned()
            } else {
                "Another account".to_owned()
            }
        };
        // With every file asked for.
        let harness = Harness::new_ui(|ui| {
            done(ui, &report, &title_of, &mut true);
        });
        harness
            .get_by_label("Copied onto 1 file. 1 file skipped. 1 file could not be copied onto.");
        harness.get_by_label(
            "Backed up in backups, as they were just before this copy. The file copied from is \
             backed up there too.",
        );
        harness.get_by_label("core_user_0.dat");
        harness.get_by_label("Copied");
        harness.get_by_label("core_user_1.dat");
        harness.get_by_label("Second account");
        harness.get_by_label("Skipped: the file is read-only");
        harness.get_by_label("core_user_2.dat");
        harness
            .get_by_label("NOT copied: it couldn't be written (denied), so it was left untouched");
    }
}
