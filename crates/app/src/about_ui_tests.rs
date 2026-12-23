//! Tests that drive the About page in the real UI, off-screen, against a
//! settings folder in a temp folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui_kittest::kittest::{NodeT, Queryable};

use crate::about_flow::{REPOSITORY, VERSION};
use crate::app::test_support::{click, harness_with, press_esc, settle, shows, Ui};
use crate::services::Services;
use crate::state::test_support::eve_root;
use crate::state::Screen;

/// The `Default` profile's folder in a root made by `eve_root`.
fn profile(root: &Path) -> PathBuf {
    root.join("c_eve_tq_tranquility").join("settings_Default")
}

fn about_page(root: &Path, services: Services) -> Ui {
    let mut ui = harness_with(root, services);
    click(&mut ui, "About");
    assert!(ui.state().state.about().is_some());
    ui
}

/// Every link or folder a stand-in was asked to open.
type Opened<T> = Arc<Mutex<Vec<T>>>;

/// A list for a stand-in to record into, and a second handle to read it.
fn recorder<T: Send + 'static>() -> (Opened<T>, Opened<T>) {
    let opened = Arc::new(Mutex::new(Vec::new()));
    (Arc::clone(&opened), opened)
}

#[test]
fn the_status_bar_opens_the_about_page_and_esc_leaves_it() {
    let root = eve_root();
    let mut ui = about_page(root.path(), Services::for_tests());
    ui.get_by_label("About Clone Bay");
    ui.get_by_label(&format!("Version {VERSION}"));
    ui.get_by_label_contains("Always keeps your module layouts and drone groups.");
    ui.get_by_label_contains("You choose what else is copied:");
    ui.get_by_label_contains("It won't change anything while EVE is running.");
    ui.get_by_label_contains("carbonengine/blue");
    press_esc(&mut ui);
    assert!(matches!(ui.state().state.screen, Screen::Files));
}

#[test]
fn back_to_the_file_list_leaves_the_page() {
    let root = eve_root();
    let mut ui = about_page(root.path(), Services::for_tests());
    click(&mut ui, "Back to the file list");
    assert!(matches!(ui.state().state.screen, Screen::Files));
}

#[test]
fn the_github_button_opens_the_projects_page() {
    let root = eve_root();
    let (opened, record) = recorder::<String>();
    let services = Services {
        open_link: Arc::new(move |url| {
            record.lock().unwrap().push(url.to_owned());
            Ok(())
        }),
        ..Services::for_tests()
    };
    let mut ui = about_page(root.path(), services);
    click(&mut ui, "Open the GitHub page");
    assert_eq!(*opened.lock().unwrap(), [REPOSITORY.to_owned()]);
    assert_eq!(ui.state().state.about().unwrap().problem, None);
}

#[test]
fn a_page_that_cannot_be_opened_says_why() {
    let root = eve_root();
    let services = Services {
        open_link: Arc::new(|_| Err("no browser was found".to_owned())),
        ..Services::for_tests()
    };
    let mut ui = about_page(root.path(), services);
    click(&mut ui, "Open the GitHub page");
    ui.get_by_label("Couldn't open the page: no browser was found.");
}

#[test]
fn with_no_backups_the_folder_button_is_greyed_out() {
    let root = eve_root();
    let ui = about_page(root.path(), Services::for_tests());
    ui.get_by_label_contains("Backups for the profile Default  (Tranquility) are kept in:");
    let folder = profile(root.path()).join("clone-bay-backups");
    ui.get_by_label(&folder.display().to_string());
    assert!(ui
        .get_by_label("Open the backup folder")
        .accesskit_node()
        .is_disabled());
    ui.get_by_label("No backups yet: one is made the first time a file is changed.");
}

#[test]
fn the_backup_folder_is_counted_and_opens() {
    let root = eve_root();
    let folder = profile(root.path()).join("clone-bay-backups");
    fs::create_dir_all(folder.join("20261106-140209")).unwrap();
    let (opened, record) = recorder::<PathBuf>();
    let services = Services {
        show_folder: Arc::new(move |folder| {
            record.lock().unwrap().push(folder.to_path_buf());
            Ok(())
        }),
        ..Services::for_tests()
    };
    let mut ui = about_page(root.path(), services);
    ui.get_by_label("1 backup folder, the newest from 6 Nov 2026, 14:02");
    ui.get_by_label(
        "Each backup is a file as it was before Clone Bay changed or restored it, or when it was \
         copied from. Clone Bay never deletes them. To undo a change, select the file in the list \
         and choose \"Restore from a backup\".",
    );
    click(&mut ui, "Open the backup folder");
    assert_eq!(*opened.lock().unwrap(), [folder]);
}

#[test]
fn a_backup_folder_that_cannot_be_opened_says_why() {
    let root = eve_root();
    fs::create_dir_all(profile(root.path()).join("clone-bay-backups").join("x")).unwrap();
    let services = Services {
        show_folder: Arc::new(|_| Err("the folder X isn't there any more".to_owned())),
        ..Services::for_tests()
    };
    let mut ui = about_page(root.path(), services);
    click(&mut ui, "Open the backup folder");
    ui.get_by_label("Couldn't open the folder: the folder X isn't there any more.");
}

#[test]
fn the_licence_texts_are_built_in_and_shown_when_asked() {
    let root = eve_root();
    let mut ui = about_page(root.path(), Services::for_tests());
    assert!(!shows(&ui, "MIT License"));
    click(&mut ui, "Full licence texts");
    assert!(ui.query_all_by_label("MIT License").next().is_some());
}

#[test]
fn the_about_page_opens_by_itself_only_the_first_time() {
    let root = eve_root();
    let app_data = tempfile::tempdir().unwrap();
    let seen = app_data.path().join("clone-bay").join("about_seen.txt");
    let services = || Services {
        about_seen_file: Some(seen.clone()),
        ..Services::for_tests()
    };

    let first = harness_with(root.path(), services());
    assert!(first.state().state.about().is_some());
    first.get_by_label("About Clone Bay");
    assert!(seen.exists());

    let second = harness_with(root.path(), services());
    assert!(matches!(second.state().state.screen, Screen::Files));
}

#[test]
fn with_nowhere_to_remember_it_the_page_never_opens_by_itself() {
    let root = eve_root();
    let ui = harness_with(root.path(), Services::for_tests());
    assert!(matches!(ui.state().state.screen, Screen::Files));
}

#[test]
fn with_no_settings_found_the_page_still_opens_and_says_where_backups_go() {
    let empty = tempfile::tempdir().unwrap();
    let ui = about_page(empty.path(), Services::for_tests());
    ui.get_by_label("Backups are kept in each settings profile's folder, in clone-bay-backups.");
    assert!(!shows(&ui, "Open the backup folder"));
}

#[test]
fn the_page_starts_with_the_steps_of_a_first_copy() {
    let root = eve_root();
    let ui = about_page(root.path(), Services::for_tests());
    let tops: Vec<f32> = [
        "How to start",
        "1. Close EVE and go back to the file list. Clone Bay changes nothing while EVE runs.",
        "2. Select who to copy from: a character or account in the file list.",
        "3. Press \"Copy onto other files\", choose what to copy and tick the files to copy onto. \
         \"Review\" shows what will happen, and nothing changes until you press \"Copy now\".",
        "4. Then do the other kind too. A character's file holds the window layout and chat \
         channels. The overview, shortcuts and probe formations are in the account's file.",
        "What it does",
    ]
    .iter()
    .map(|label| ui.get_by_label(label).rect().top())
    .collect();
    assert!(tops.is_sorted(), "{tops:?}");
    // Without a way to update there is no box about it.
    assert!(!shows(&ui, "Updates"));
}

#[test]
fn in_a_wide_window_the_cards_and_the_columns_end_at_the_same_edge() {
    let root = eve_root();
    let mut ui = about_page(root.path(), Services::for_tests());
    ui.set_size(eframe::egui::vec2(2560.0, 1600.0));
    settle(&mut ui);
    // Every card's left and right edge.
    let cards: Vec<(f32, f32)> = ui
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            eframe::egui::Shape::Rect(card)
                if card.fill == crate::theme::PANEL && card.rect.width() > 300.0 =>
            {
                Some((card.rect.left(), card.rect.right()))
            }
            _ => None,
        })
        .filter(|(left, right)| right - left < 2000.0)
        .collect();
    let edge = cards.iter().map(|card| card.1).fold(0.0, f32::max);
    let first = cards.iter().map(|card| card.0).fold(f32::MAX, f32::min);
    // Across the page, or in the right-hand column.
    let ending_there = cards.iter().filter(|card| (card.1 - edge).abs() < 1.0);
    let (across, right): (Vec<&(f32, f32)>, Vec<_>) =
        ending_there.partition(|card| card.0 - first < 1.0);
    assert_eq!((across.len(), right.len()), (2, 2), "{cards:?}");
}

#[test]
fn no_text_is_stretched_to_both_edges() {
    let root = eve_root();
    let ui = about_page(root.path(), Services::for_tests());
    let mut texts = 0;
    for shape in &ui.output().shapes {
        if let eframe::egui::Shape::Text(text) = &shape.shape {
            texts += 1;
            assert!(!text.galley.job.justify, "{:?}", text.galley.text());
        }
    }
    assert!(texts > 20, "{texts}");
}
