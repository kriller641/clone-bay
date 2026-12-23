//! Putting a file back from one of its backups.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use clone_bay_core::copy::{execute_copy, plan_copy};
use clone_bay_core::platform::EveStatus;
use clone_bay_core::restore::{holds_the_same, list_backups, restore, Backup, RestoreError};
use clone_bay_core::safe_write::{BackupSession, Fingerprint, WriteError};
use clone_bay_marshal::{encode, Value};

const NAME: &str = "core_user_1.dat";

/// A small, sound settings file whose one setting is `marker`.
fn settings(marker: i64) -> Vec<u8> {
    let ui = Value::Dict(vec![(Value::Bytes(b"x".to_vec()), Value::Int(marker))]);
    encode(
        &Value::Dict(vec![(Value::Bytes(b"ui".to_vec()), ui)]),
        false,
    )
    .unwrap()
}

/// A profile folder holding the file, with `contents`.
fn profile(contents: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(NAME);
    fs::write(&file, contents).unwrap();
    (dir, file)
}

/// Puts a backup of the file holding `contents` in `folder` (relative to the
/// profile folder).
fn backup_in(profile: &Path, folder: &str, contents: &[u8]) -> PathBuf {
    let folder = profile.join(folder);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(NAME);
    fs::write(&path, contents).unwrap();
    path
}

fn folders(backups: &[Backup]) -> Vec<String> {
    backups
        .iter()
        .map(|backup| {
            let folder = backup.path.parent().unwrap();
            let parent = folder.parent().unwrap().file_name().unwrap();
            format!(
                "{}/{}",
                parent.to_string_lossy(),
                folder.file_name().unwrap().to_string_lossy()
            )
        })
        .collect()
}

fn the_one(file: &Path) -> Backup {
    let backups = list_backups(file);
    assert_eq!(backups.len(), 1, "{backups:?}");
    backups.into_iter().next().unwrap()
}

#[test]
fn backups_are_listed_newest_first_from_every_layout() {
    let (dir, file) = profile(&settings(0));
    let root = dir.path();
    let folder = root.file_name().unwrap().to_string_lossy().into_owned();
    backup_in(root, "clone-bay-backups/20261031-120000", &settings(1));
    backup_in(root, "clone-bay-backups/20261031-120000-2", &settings(2));
    backup_in(root, "clone-bay-backups/20261031-120000-10", &settings(3));
    backup_in(root, "eve-settings-backups/20261020-090000", &settings(4));
    backup_in(root, "eve-settings-backup-20261009-080000", &settings(5));
    backup_in(root, "clone-bay-backups/not a date", &settings(6));
    // Folders without this file, and other files, aren't backups of it.
    fs::create_dir_all(root.join("clone-bay-backups/20261031-130000")).unwrap();
    fs::write(
        root.join("clone-bay-backups/20261031-130000/core_user_2.dat"),
        b"x",
    )
    .unwrap();
    // Nor is a folder that happens to share the file's name.
    fs::create_dir_all(root.join("clone-bay-backups/20261031-140000").join(NAME)).unwrap();
    fs::create_dir_all(root.join("some-other-folder")).unwrap();
    backup_in(root, "some-other-folder", &settings(7));

    let backups = list_backups(&file);
    assert_eq!(
        folders(&backups),
        [
            "clone-bay-backups/20261031-120000-10",
            "clone-bay-backups/20261031-120000-2",
            "clone-bay-backups/20261031-120000",
            "eve-settings-backups/20261020-090000",
            &format!("{folder}/eve-settings-backup-20261009-080000"),
            "clone-bay-backups/not a date",
        ]
    );
    assert_eq!(backups[3].taken.unwrap().to_string(), "2026-10-20 09:00:00");
    assert_eq!(backups[5].taken, None);
    assert_eq!(backups[0].size, settings(3).len() as u64);
}

#[test]
fn a_file_with_no_backups_has_none_listed() {
    let (_dir, file) = profile(&settings(0));
    assert!(list_backups(&file).is_empty());
}

#[test]
fn restoring_puts_the_backup_back_and_backs_up_what_was_there() {
    let (dir, file) = profile(&settings(0));
    backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    let session = BackupSession::new("20261031-150000");

    let folder = restore(
        &file,
        Fingerprint::of(&settings(0)),
        &backup,
        EveStatus::NotRunning,
        false,
        &session,
    )
    .unwrap();

    assert_eq!(fs::read(&file).unwrap(), settings(1));
    assert_eq!(folder, dir.path().join("clone-bay-backups/20261031-150000"));
    assert_eq!(fs::read(folder.join(NAME)).unwrap(), settings(0));
    // The backup it came from is untouched.
    assert_eq!(fs::read(&backup.path).unwrap(), settings(1));
    // And the restore can itself be undone from the list.
    assert_eq!(list_backups(&file).len(), 2);
}

#[test]
fn a_damaged_file_can_be_restored() {
    let (dir, file) = profile(b"not a settings file");
    backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    restore(
        &file,
        Fingerprint::of(b"not a settings file"),
        &backup,
        EveStatus::NotRunning,
        false,
        &BackupSession::new("S"),
    )
    .unwrap();
    assert_eq!(fs::read(&file).unwrap(), settings(1));
    assert_eq!(
        fs::read(dir.path().join("clone-bay-backups/S").join(NAME)).unwrap(),
        b"not a settings file"
    );
}

/// Tries a restore that must be refused, and checks nothing was touched.
fn refused(
    file: &Path,
    opened_as: Fingerprint,
    backup: &Backup,
    eve: EveStatus,
    confirmed: bool,
) -> RestoreError {
    let before = fs::read(file).ok();
    let backup_before = fs::read(&backup.path).ok();
    let session = BackupSession::new("REFUSED");
    let result = restore(file, opened_as, backup, eve, confirmed, &session);
    assert_eq!(fs::read(file).ok(), before);
    assert_eq!(fs::read(&backup.path).ok(), backup_before);
    let profile = file.parent().unwrap();
    assert!(!profile.join("clone-bay-backups/REFUSED").exists());
    result.unwrap_err()
}

#[test]
fn nothing_is_restored_while_eve_may_be_running() {
    let (dir, file) = profile(&settings(0));
    backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    let opened = Fingerprint::of(&settings(0));
    assert_eq!(
        refused(&file, opened, &backup, EveStatus::Running, true),
        RestoreError::EveRunning
    );
    assert_eq!(
        refused(&file, opened, &backup, EveStatus::Unknown, false),
        RestoreError::EveUnknown
    );
    // Once the user vouches that EVE is closed, it goes ahead.
    restore(
        &file,
        opened,
        &backup,
        EveStatus::Unknown,
        true,
        &BackupSession::new("S"),
    )
    .unwrap();
    assert_eq!(fs::read(&file).unwrap(), settings(1));
}

#[test]
fn a_file_that_changed_since_the_screen_opened_is_left_alone() {
    let (dir, file) = profile(&settings(9));
    backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    assert_eq!(
        refused(
            &file,
            Fingerprint::of(&settings(0)),
            &backup,
            EveStatus::NotRunning,
            false
        ),
        RestoreError::ChangedSinceOpened
    );
}

#[test]
fn a_file_that_has_gone_is_not_created() {
    let (dir, file) = profile(&settings(0));
    backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    fs::remove_file(&file).unwrap();
    let error = refused(
        &file,
        Fingerprint::of(&settings(0)),
        &backup,
        EveStatus::NotRunning,
        false,
    );
    assert!(
        matches!(error, RestoreError::Write(WriteError::CannotRead(_))),
        "{error:?}"
    );
    assert!(!file.exists());
}

#[test]
fn a_backup_that_changed_since_it_was_listed_is_not_used() {
    let (dir, file) = profile(&settings(0));
    let path = backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    fs::write(&path, settings(100_000)).unwrap();
    assert_eq!(
        refused(
            &file,
            Fingerprint::of(&settings(0)),
            &backup,
            EveStatus::NotRunning,
            false
        ),
        RestoreError::BackupChanged
    );
}

#[test]
fn a_backup_that_has_gone_is_reported() {
    let (dir, file) = profile(&settings(0));
    let path = backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    fs::remove_file(&path).unwrap();
    let error = refused(
        &file,
        Fingerprint::of(&settings(0)),
        &backup,
        EveStatus::NotRunning,
        false,
    );
    assert!(
        matches!(&error, RestoreError::BackupUnusable(reason) if reason.contains("os error")),
        "{error:?}"
    );
}

#[test]
fn a_backup_of_another_file_is_never_restored() {
    let (dir, file) = profile(&settings(0));
    let other = dir
        .path()
        .join("clone-bay-backups/20261001-100000/core_user_2.dat");
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, settings(1)).unwrap();
    let backup = Backup {
        path: other,
        taken: None,
        size: settings(1).len() as u64,
    };
    let error = refused(
        &file,
        Fingerprint::of(&settings(0)),
        &backup,
        EveStatus::NotRunning,
        false,
    );
    assert!(
        matches!(&error, RestoreError::BackupUnusable(reason)
            if reason == "it is a backup of core_user_2.dat, not of core_user_1.dat"),
        "{error:?}"
    );
}

#[test]
fn a_damaged_backup_is_never_restored() {
    let (dir, file) = profile(&settings(0));
    let mut damaged = settings(1);
    damaged.truncate(damaged.len() - 1);
    backup_in(dir.path(), "clone-bay-backups/20261001-100000", &damaged);
    let backup = the_one(&file);
    let error = refused(
        &file,
        Fingerprint::of(&settings(0)),
        &backup,
        EveStatus::NotRunning,
        false,
    );
    assert!(
        matches!(error, RestoreError::BackupUnusable(_)),
        "{error:?}"
    );
    assert!(error.to_string().ends_with("so nothing was restored"));
}

#[test]
fn a_backup_is_the_same_only_when_it_holds_exactly_what_the_file_holds() {
    let (dir, file) = profile(&settings(1));
    let same = backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(1),
    );
    let backup = the_one(&file);
    let now = Fingerprint::of(&fs::read(&file).unwrap());
    assert!(holds_the_same(&backup, now));
    // Just as large, but not the same.
    fs::write(&same, settings(2)).unwrap();
    assert!(!holds_the_same(&backup, now));
    fs::remove_file(&same).unwrap();
    assert!(!holds_the_same(&backup, now));
}

#[test]
fn a_backup_identical_to_the_file_changes_nothing() {
    let (dir, file) = profile(&settings(0));
    backup_in(
        dir.path(),
        "clone-bay-backups/20261001-100000",
        &settings(0),
    );
    let backup = the_one(&file);
    assert_eq!(
        refused(
            &file,
            Fingerprint::of(&settings(0)),
            &backup,
            EveStatus::NotRunning,
            false
        ),
        RestoreError::AlreadyHolds
    );
}

#[test]
fn restoring_after_an_edit_in_the_same_run_keeps_both_versions() {
    // The file was edited earlier in this run, then the user restores the
    // backup that edit made. That backup is the original and stays as it is,
    // and what the edit left is kept too.
    let (dir, file) = profile(&settings(0));
    let session = BackupSession::new("S");
    session
        .back_up(&file, Fingerprint::of(&settings(0)))
        .unwrap();
    session
        .replace_file(&file, &settings(5), Fingerprint::of(&settings(0)))
        .unwrap();

    let backup = the_one(&file);
    let folder = restore(
        &file,
        Fingerprint::of(&settings(5)),
        &backup,
        EveStatus::NotRunning,
        false,
        &session,
    )
    .unwrap();
    assert_eq!(folder, dir.path().join("clone-bay-backups/S-2"));
    assert_eq!(fs::read(folder.join(NAME)).unwrap(), settings(5));
    assert_eq!(fs::read(&file).unwrap(), settings(0));
    assert_eq!(fs::read(&backup.path).unwrap(), settings(0));
}

#[test]
fn backups_made_in_one_run_are_listed_with_their_own_times() {
    let (_dir, file) = profile(&settings(0));
    // The restore comes a minute after the edit.
    let times = std::sync::Mutex::new(vec!["20261223-084450", "20261223-084350"]);
    let session = BackupSession::stamped_by(move || times.lock().unwrap().pop().unwrap().into());
    let original = Fingerprint::of(&settings(0));
    session.back_up(&file, original).unwrap();
    session.replace_file(&file, &settings(5), original).unwrap();
    let first = the_one(&file);
    let edited = Fingerprint::of(&settings(5));
    restore(
        &file,
        edited,
        &first,
        EveStatus::NotRunning,
        false,
        &session,
    )
    .unwrap();

    let backups = list_backups(&file);
    let times: Vec<String> = backups
        .iter()
        .map(|backup| backup.taken.unwrap().format("%H:%M:%S").to_string())
        .collect();
    assert_eq!(times, ["08:44:50", "08:43:50"]);
    assert_eq!(fs::read(&backups[0].path).unwrap(), settings(5));
    assert_eq!(fs::read(&backups[1].path).unwrap(), settings(0));
}

#[test]
fn a_copy_an_edit_and_a_restore_in_one_run_can_all_be_undone() {
    let (dir, file) = profile(&settings(0));
    let source = dir.path().join("core_user_9.dat");
    fs::write(&source, settings(4)).unwrap();
    let session = BackupSession::new("S");

    // Copied onto, then edited.
    let plan = plan_copy(&source, std::slice::from_ref(&file), &|_| {}).unwrap();
    execute_copy(&plan, EveStatus::NotRunning, false, &session, &|_| {}).unwrap();
    assert_eq!(fs::read(&file).unwrap(), settings(4));
    let copied = Fingerprint::of(&settings(4));
    session.back_up(&file, copied).unwrap();
    session.replace_file(&file, &settings(5), copied).unwrap();

    let restore_from = |backup: &Backup, held: i64| {
        restore(
            &file,
            Fingerprint::of(&settings(held)),
            backup,
            EveStatus::NotRunning,
            false,
            &session,
        )
        .unwrap()
    };
    // Back to the original: the copied and edited version is kept.
    let original = the_one(&file);
    let edited = restore_from(&original, 5).join(NAME);
    assert_eq!(fs::read(&file).unwrap(), settings(0));
    assert_eq!(fs::read(&edited).unwrap(), settings(5));

    // And it can be brought back, which needs no third backup: the first
    // already holds exactly what this replaces.
    let backups = list_backups(&file);
    assert_eq!(backups.len(), 2);
    let undo = backups.iter().find(|backup| backup.path == edited).unwrap();
    let folder = restore_from(undo, 0);
    assert_eq!(Some(folder.as_path()), original.path.parent());
    assert_eq!(fs::read(&file).unwrap(), settings(5));
    assert_eq!(list_backups(&file).len(), 2);

    // Neither backup was changed on the way.
    assert_eq!(fs::read(&original.path).unwrap(), settings(0));
    assert_eq!(fs::read(&edited).unwrap(), settings(5));
}

#[test]
fn a_file_copied_from_edited_and_restored_in_one_run_can_go_back_to_each_version() {
    let (dir, main) = profile(&settings(0));
    let alt = dir.path().join("core_user_9.dat");
    fs::write(&alt, settings(9)).unwrap();
    let session = BackupSession::new("S");
    let of = |marker: i64| Fingerprint::of(&settings(marker));
    let copy = || {
        let plan = plan_copy(&main, std::slice::from_ref(&alt), &|_| {}).unwrap();
        execute_copy(&plan, EveStatus::NotRunning, false, &session, &|_| {}).unwrap()
    };
    let edit = |from: i64, to: i64| {
        session.back_up(&main, of(from)).unwrap();
        session
            .replace_file(&main, &settings(to), of(from))
            .unwrap();
    };

    // Copied from, but still not writable until it has its own backup.
    copy();
    assert_eq!(
        session.replace_file(&main, &settings(1), of(0)),
        Err(WriteError::NotBackedUp)
    );
    edit(0, 1);
    // The game changes it, and it is copied from and edited again.
    fs::write(&main, settings(2)).unwrap();
    let report = copy();
    assert_eq!(
        fs::read(report.source_backup.join(NAME)).unwrap(),
        settings(2)
    );
    edit(2, 3);
    // The game changes it once more, and then the first version is restored.
    fs::write(&main, settings(4)).unwrap();
    let backups = list_backups(&main);
    let first = backups
        .iter()
        .find(|backup| holds_the_same(backup, of(0)))
        .unwrap();
    let closed = EveStatus::NotRunning;
    restore(&main, of(4), first, closed, false, &session).unwrap();
    assert_eq!(fs::read(&main).unwrap(), settings(0));

    // Everything the file held when it was copied from, or replaced for the
    // first time since the game saved it, can still be put back.
    let backups = list_backups(&main);
    for marker in [0, 2, 4] {
        assert!(
            backups
                .iter()
                .any(|backup| holds_the_same(backup, of(marker))),
            "{marker}"
        );
    }
}
