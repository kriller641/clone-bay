//! What the profile menu calls each profile. No drawing happens here.

use clone_bay_core::discovery::{server_name, Profile};

/// A label for each profile, in the same order: its name and the server it
/// is for, or its install folder's name when the server isn't known. Where
/// that would name two profiles alike, the install folder is added to each.
pub fn profile_labels(profiles: &[Profile]) -> Vec<String> {
    let plain: Vec<String> = profiles.iter().map(plain_label).collect();
    profiles
        .iter()
        .zip(&plain)
        .map(|(profile, label)| {
            let alike = plain.iter().filter(|other| *other == label).count();
            match server_name(&profile.install) {
                Some(server) if alike > 1 => {
                    format!("{}  ({server}, {})", profile.name, profile.install)
                }
                _ => label.clone(),
            }
        })
        .collect()
}

fn plain_label(profile: &Profile) -> String {
    let server = server_name(&profile.install).unwrap_or(&profile.install);
    format!("{}  ({server})", profile.name)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn labels(profiles: &[(&str, &str)]) -> Vec<String> {
        let profiles: Vec<Profile> = profiles
            .iter()
            .map(|(install, name)| Profile {
                install: (*install).to_owned(),
                name: (*name).to_owned(),
                path: PathBuf::new(),
            })
            .collect();
        profile_labels(&profiles)
    }

    #[test]
    fn a_profile_is_named_with_its_server_or_its_folder() {
        assert_eq!(
            labels(&[
                ("c_eve_sharedcache_sisi_singularity", "Default"),
                ("c_eve_sharedcache_tq_tranquility", "Default"),
                ("c_eve_sharedcache_tq_tranquility", "alt"),
                ("somewhere_else", "Default"),
            ]),
            [
                "Default  (Singularity)",
                "Default  (Tranquility)",
                "alt  (Tranquility)",
                "Default  (somewhere_else)",
            ]
        );
    }

    #[test]
    fn profiles_that_would_read_the_same_say_which_folder_they_are_in() {
        assert_eq!(
            labels(&[
                ("c_eve_tq_tranquility", "Default"),
                ("d_games_eve_tq_tranquility", "Default"),
                ("d_games_eve_tq_tranquility", "alt"),
            ]),
            [
                "Default  (Tranquility, c_eve_tq_tranquility)",
                "Default  (Tranquility, d_games_eve_tq_tranquility)",
                "alt  (Tranquility)",
            ]
        );
    }
}
