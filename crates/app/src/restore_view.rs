//! Drawing the restore screen. All decisions live in `restore_flow`.

use eframe::egui;

use crate::list_model::{capitalise, screen_title};
use crate::restore_flow::{backup_label, RestoreFlow};
use crate::widgets::Request;
use crate::widgets::{footer, footer_row, primary_button, problem_line, save_messages, section};

/// The heading of the screen: which file this is.
pub fn title(flow: &RestoreFlow) -> String {
    screen_title("Restore", &flow.entry, flow.name.as_deref())
}

pub fn draw(ui: &mut egui::Ui, flow: &mut RestoreFlow) -> Request {
    let mut request = Request::None;
    ui.add_space(4.0);
    ui.heading(egui::RichText::new(title(flow)).strong());
    ui.add_space(6.0);
    ui.label(
        "Pick a backup to put back. What the file holds now is backed up first, so a restore \
         can be undone the same way.",
    );
    ui.add_space(8.0);

    // The messages and buttons first, so they keep their place at the
    // bottom of the window (see `footer`).
    footer(ui, |ui| {
        problem_line(ui, flow.problem.as_deref());
        if let Some(notice) = &flow.notice {
            ui.label(format!("{}.", capitalise(notice)));
        }
        let restored = flow.restored_text();
        save_messages(ui, &mut flow.saving, restored, None);
        footer_row(ui, |ui| {
            if flow.busy() {
                ui.spinner();
                ui.label("Restoring");
                return;
            }
            let enabled = flow.can_restore();
            if ui
                .add_enabled(enabled, primary_button("Restore this backup", enabled))
                .on_hover_text("Backs up what the file holds now first")
                .on_disabled_hover_text(flow.why_not())
                .clicked()
            {
                flow.restore();
            }
            if ui.button("Back to the file list").clicked() {
                request = Request::Close;
            }
        });
    });
    let mut picked = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            section(ui, Some("Backups, newest first"), |ui| {
                if flow.backups.is_empty() {
                    ui.label(
                        "There are no backups of this file. One is made the first time Clone Bay \
                         changes it or copies from it.",
                    );
                }
                for (index, backup) in flow.backups.iter().enumerate() {
                    let chosen = flow.selected == Some(index);
                    let mut label = backup_label(backup);
                    if flow.same_as_now(index) {
                        label.push_str("  same as now");
                    }
                    let row = ui
                        .selectable_label(chosen, label)
                        .on_hover_text(backup.path.display().to_string());
                    if row.clicked() {
                        picked = Some(index);
                    }
                }
            });
        });
    if let Some(index) = picked {
        flow.select(index);
    }
    request
}
