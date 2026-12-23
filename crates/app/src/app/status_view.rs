//! Drawing the status bar under the file list.

use super::*;

/// Shown when there is room for it.
const SAFETY: &str =
    "Files are only changed when you copy, save or restore, and are backed up first.";

/// The room a line between two texts takes, without the space around it.
const LINE_WIDTH: f32 = 6.0;

impl App {
    /// The count of files and any note about names on the left, the update
    /// box and About on the right. The right is laid out first and the left
    /// gets what remains, so they can't run into each other; what matters
    /// least (the safety line, then the version, which About shows too) is
    /// left out when the window is too narrow for it.
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let tally = tally(&self.state.rows);
        let note = self.state.names_note();
        let version = self
            .state
            .update
            .as_ref()
            .map(|update| format!("Version {}", update.running()));
        let gap = ui.spacing().item_spacing.x;
        let after_a_line = |width: f32| width + LINE_WIDTH + 2.0 * gap;
        let mut wanted = text_width(ui, &tally);
        if let Some(note) = &note {
            wanted += after_a_line(text_width(ui, note.text));
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.update_box(ui);
                if let Some(version) = version {
                    if ui.available_width() >= wanted + text_width(ui, &version) + 2.0 * gap {
                        ui.weak(version);
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(tally).truncate());
                    if let Some(note) = note {
                        ui.separator();
                        let text = egui::RichText::new(note.text).weak();
                        let shown = ui.add(egui::Label::new(text).truncate());
                        if let Some(detail) = note.detail {
                            shown.on_hover_text(detail);
                        }
                    }
                    if ui.available_width() >= after_a_line(text_width(ui, SAFETY)) {
                        ui.separator();
                        ui.weak(SAFETY);
                    }
                });
            });
        });
    }

    /// The tick box for looking for updates, and the About button.
    fn update_box(&mut self, ui: &mut egui::Ui) {
        if let Some(update) = &mut self.state.update {
            let mut on = update.checking();
            if ui
                .checkbox(&mut on, "Check for updates when Clone Bay opens")
                .changed()
            {
                update.set_checking(on);
            }
            ui.separator();
        }
        if ui
            .button("About")
            .on_hover_text("What Clone Bay does, where your backups are, and the credits")
            .clicked()
        {
            self.state.open_about();
        }
    }
}

/// How wide `text` is on one line, as body text.
fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x
}
