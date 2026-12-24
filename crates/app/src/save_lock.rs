//! Locks the settings on a screen while they are being saved. The flows
//! refuse changes during a save; this shows it, and gives the keyboard back
//! to the box the user was typing in.

use std::time::Duration;

use eframe::egui;

/// How long a save has to run, in seconds, before what it locks is greyed
/// out. Most are over sooner, and greying out for a moment would flicker.
const GREY_AFTER: f64 = 0.4;

/// What is remembered from one frame to the next.
#[derive(Clone, Copy, Default)]
struct Kept {
    /// What had the keyboard when Save was pressed.
    typing_in: Option<egui::Id>,
    /// When the save began, while one runs.
    since: Option<f64>,
}

#[derive(Clone, Copy)]
pub struct SaveLock {
    locked: bool,
    grey: bool,
}

impl SaveLock {
    /// Call it on every frame, before the screen's boxes are drawn.
    /// `saving` is whether a save is running.
    pub fn new(ui: &egui::Ui, saving: bool) -> Self {
        let id = ui.id().with("save lock");
        let mut kept: Kept = ui.data(|data| data.get_temp(id)).unwrap_or_default();
        let focused = ui.memory(|memory| memory.focused());
        let (now, pressed) = ui.input(|input| (input.time, input.pointer.any_pressed()));
        let mut grey = false;
        if saving {
            let left = GREY_AFTER - (now - *kept.since.get_or_insert(now));
            grey = left <= 0.0;
            if !grey {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(left));
            }
            // A click somewhere else means the user has moved on.
            if pressed {
                kept.typing_in = None;
            }
        } else {
            let just_saved = kept.since.take().is_some();
            if let (true, None, Some(before)) = (just_saved, focused, kept.typing_in) {
                ui.memory_mut(|memory| memory.request_focus(before));
            } else {
                // Clicking Save takes the keyboard from the box, but only
                // later on that same frame.
                kept.typing_in = focused;
            }
        }
        ui.data_mut(|data| data.insert_temp(id, kept));
        Self {
            locked: saving,
            grey,
        }
    }

    /// Locks everything drawn in `ui` from here on during a save. Use it
    /// inside a scroll area, not around it, so the user can still look
    /// around.
    pub fn apply(self, ui: &mut egui::Ui) {
        if self.locked {
            let opacity = ui.opacity();
            ui.disable();
            if !self.grey {
                ui.set_opacity(opacity);
            }
        }
    }
}

/// Adds a control that may be greyed out for a reason of its own. egui
/// doesn't grey it inside something locked, so in the moment before a save
/// greys the screen it would light up as if it could be used.
pub fn add_enabled(ui: &mut egui::Ui, enabled: bool, widget: impl egui::Widget) -> egui::Response {
    let opacity = ui.opacity();
    let locked_not_grey = !ui.is_enabled() && opacity >= 1.0;
    if enabled || !locked_not_grey {
        return ui.add_enabled(enabled, widget);
    }
    ui.set_opacity(opacity * ui.visuals().disabled_alpha());
    let response = ui.add(widget);
    ui.set_opacity(opacity);
    response
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    use super::*;

    /// A box, and what is asked and seen of the lock.
    struct Screen {
        saving: bool,
        text: String,
        enabled: bool,
        opacity: f32,
    }

    const BOX: &str = "the box";

    /// A screen drawn ten times a second.
    fn screen() -> Harness<'static, Screen> {
        let start = Screen {
            saving: false,
            text: String::new(),
            enabled: true,
            opacity: 1.0,
        };
        Harness::builder().with_step_dt(0.1).build_ui_state(
            |ui, screen: &mut Screen| {
                let lock = SaveLock::new(ui, screen.saving);
                let _ = ui.button("Elsewhere");
                let save = ui.button("Save").clicked();
                ui.scope(|ui| {
                    lock.apply(ui);
                    screen.enabled = ui.is_enabled();
                    screen.opacity = ui.opacity();
                    ui.add(egui::TextEdit::singleline(&mut screen.text).id(egui::Id::new(BOX)));
                });
                screen.saving |= save;
            },
            start,
        )
    }

    fn typing(ui: &Harness<'_, Screen>) -> bool {
        ui.ctx.memory(|memory| memory.has_focus(egui::Id::new(BOX)))
    }

    fn start_typing(ui: &mut Harness<'_, Screen>) {
        ui.ctx
            .memory_mut(|memory| memory.request_focus(egui::Id::new(BOX)));
        ui.run_steps(2);
        assert!(typing(ui));
    }

    fn click(ui: &mut Harness<'_, Screen>, label: &str) {
        let at = ui.get_by_label(label).rect().center();
        ui.hover_at(at);
        ui.step();
        ui.drag_at(at);
        ui.step();
        ui.drop_at(at);
        ui.step();
    }

    fn save(ui: &mut Harness<'_, Screen>, saving: bool) {
        ui.state_mut().saving = saving;
        ui.step();
    }

    #[test]
    fn only_a_save_that_takes_a_while_greys_the_screen_out() {
        let mut ui = screen();
        ui.run_steps(20);
        for _ in 0..2 {
            for frame in 0..8 {
                save(&mut ui, true);
                assert!(!ui.state().enabled, "locked at once");
                let grey = ui.state().opacity < 1.0;
                // The frame that is 0.4 seconds in may fall either way.
                if frame != 4 {
                    assert_eq!(grey, frame > 4, "frame {frame}");
                }
            }
            // The next save starts counting afresh.
            save(&mut ui, false);
            assert!(ui.state().enabled && ui.state().opacity == 1.0);
        }
    }

    #[test]
    fn the_keyboard_comes_back_to_the_box_after_a_save() {
        let mut ui = screen();
        start_typing(&mut ui);
        for _ in 0..3 {
            save(&mut ui, true);
        }
        assert!(!typing(&ui));
        save(&mut ui, false);
        assert!(typing(&ui));

        // Clicking the Save button takes the keyboard from the box.
        click(&mut ui, "Save");
        assert!(ui.state().saving && !typing(&ui));
        ui.run_steps(3);
        save(&mut ui, false);
        assert!(typing(&ui));
    }

    #[test]
    fn the_keyboard_stays_away_from_a_box_the_user_has_left() {
        // Before the save...
        let mut ui = screen();
        start_typing(&mut ui);
        click(&mut ui, "Elsewhere");
        ui.step();
        save(&mut ui, true);
        save(&mut ui, false);
        ui.run_steps(2);
        assert!(!typing(&ui));

        // ...or during it, with a click or by moving the keyboard on.
        start_typing(&mut ui);
        save(&mut ui, true);
        click(&mut ui, "Elsewhere");
        save(&mut ui, false);
        assert!(!typing(&ui));

        start_typing(&mut ui);
        save(&mut ui, true);
        ui.get_by_label("Elsewhere").focus();
        ui.step();
        save(&mut ui, false);
        assert!(!typing(&ui));
    }

    #[test]
    fn a_greyed_out_button_looks_the_same_before_and_all_through_a_save() {
        // Saving, usable, and the opacity each button is drawn with.
        type Seen = (bool, [f32; 2], f32);
        let mut ui = Harness::builder().with_step_dt(0.1).build_ui_state(
            |ui, (saving, seen, after): &mut Seen| {
                SaveLock::new(ui, *saving).apply(ui);
                for (seen, enabled) in seen.iter_mut().zip([true, false]) {
                    add_enabled(ui, enabled, |ui: &mut egui::Ui| {
                        *seen = ui.opacity();
                        ui.label("")
                    });
                }
                *after = ui.opacity();
            },
            (false, [0.0; 2], 0.0),
        );
        ui.step();
        let grey = ui.state().1[1];
        assert!(grey < 1.0);
        assert_eq!(*ui.state(), (false, [1.0, grey], 1.0));
        ui.state_mut().0 = true;
        ui.step();
        assert_eq!(*ui.state(), (true, [1.0, grey], 1.0));
        ui.run_steps(8);
        assert_eq!(*ui.state(), (true, [grey, grey], grey));
    }
}
