use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Component, Path};

use super::{
    CACHE_DIR, LIBRARY_FILE, PROFILE_LOCK, SETTINGS_FILE, STORAGE_DIR, discard_uncommitted_updates,
    lock_profile, profile_entry_exists,
};

const OWNER_FILE: &str = ".saola-profile-v1";
const PENDING_FILE: &str = ".saola-delete-pending";
const DATA_FILES: [&str; 2] = [LIBRARY_FILE, SETTINGS_FILE];
const DATA_DIRS: [&str; 2] = [STORAGE_DIR, CACHE_DIR];

pub(super) fn prepare_profile(root: &Path) -> io::Result<()> {
    if marker_exists(&root.join(PENDING_FILE))? {
        return Err(io::Error::other(
            "profile deletion was interrupted; run --delete-profile again before opening it",
        ));
    }
    validate_data_paths(root)?;
    if !marker_exists(&root.join(OWNER_FILE))? {
        // Existing directories with other data remain usable without becoming deletion targets.
        for entry in fs::read_dir(root)? {
            if entry?.file_name() != PROFILE_LOCK {
                return Ok(());
            }
        }
        create_marker(&root.join(OWNER_FILE))?;
    }
    Ok(())
}

pub fn delete_profile(path: &Path) -> io::Result<()> {
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "name the profile directory without parent traversal",
        ));
    }
    let path = path.components().collect::<std::path::PathBuf>();
    if !profile_entry_exists(&path, true)? {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            "profile directory does not exist",
        ));
    }
    let root = fs::canonicalize(path)?;
    if !marker_exists(&root.join(OWNER_FILE))?
        || !profile_entry_exists(&root.join(PROFILE_LOCK), false)?
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "automatic deletion requires a SaoLa profile initialized in an empty directory",
        ));
    }
    let _lock = lock_profile(&root, false)?;
    validate_data_paths(&root)?;

    let pending = root.join(PENDING_FILE);
    if !marker_exists(&pending)? {
        create_marker(&pending)?;
    }
    for name in DATA_FILES {
        if profile_entry_exists(&root.join(name), false)? {
            fs::remove_file(root.join(name))?;
        }
    }
    #[cfg(all(test, windows))]
    super::recovery::checkpoint("deleting");
    discard_uncommitted_updates(&root)?;
    for name in DATA_DIRS {
        if profile_entry_exists(&root.join(name), true)? {
            fs::remove_dir_all(root.join(name))?;
        }
    }
    fs::remove_file(pending)?;
    #[cfg(all(test, windows))]
    super::recovery::checkpoint("deleted");
    Ok(())
}

fn validate_data_paths(root: &Path) -> io::Result<()> {
    for name in DATA_FILES {
        profile_entry_exists(&root.join(name), false)?;
    }
    for name in DATA_DIRS {
        profile_entry_exists(&root.join(name), true)?;
    }
    Ok(())
}

fn marker_exists(path: &Path) -> io::Result<bool> {
    if !profile_entry_exists(path, false)? {
        return Ok(false);
    }
    if fs::metadata(path)?.len() != 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid SaoLa profile marker",
        ));
    }
    Ok(true)
}

fn create_marker(path: &Path) -> io::Result<()> {
    File::create_new(path)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Profile, SavedPage};
    use crate::settings::{Preferences, Settings};

    #[test]
    fn deletion_refuses_active_profiles_and_preserves_unrelated_files() -> io::Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path().join("profile");
        let mut profile = Profile::open(Some(root.clone()))?;
        let page = SavedPage {
            url: "https://example.com/".into(),
            title: None,
        };
        profile.visit(page.clone())?;
        profile.toggle_bookmark(page)?;
        Settings::open(profile.settings_path()).update(Preferences::default());
        let pending_settings = root.join(".saola-settings-0123456789abcdef.tmp");
        fs::write(&pending_settings, b"pending settings")?;
        fs::write(root.join(STORAGE_DIR).join("site-data"), b"data")?;
        fs::write(root.join(CACHE_DIR).join("response"), b"cache")?;
        let unrelated = root.join("notes.txt");
        fs::write(&unrelated, b"keep")?;

        assert_eq!(
            delete_profile(&root).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        assert!(root.join(LIBRARY_FILE).is_file());
        assert!(!root.join(PENDING_FILE).exists());
        #[cfg(windows)]
        assert!(fs::rename(root.join(PROFILE_LOCK), root.join("moved.lock")).is_err());
        drop(profile);

        delete_profile(&root)?;
        delete_profile(&root)?;
        for name in [LIBRARY_FILE, SETTINGS_FILE, STORAGE_DIR, CACHE_DIR] {
            assert!(!root.join(name).exists(), "remaining profile entry: {name}");
        }
        assert!(!pending_settings.exists());
        assert_eq!(fs::read(&unrelated)?, b"keep");
        let profile = Profile::open(Some(root))?;
        assert!(profile.history().is_empty());
        assert!(profile.bookmarks().is_empty());
        Ok(())
    }

    #[test]
    fn deletion_refuses_unmarked_and_unexpected_paths_before_removing_data() -> io::Result<()> {
        let scratch = tempfile::tempdir()?;
        let legacy = scratch.path().join("legacy");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("notes.txt"), b"keep")?;
        drop(Profile::open(Some(legacy.clone()))?);
        assert_eq!(
            delete_profile(&legacy).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert!(legacy.join(STORAGE_DIR).is_dir());

        let root = scratch.path().join("profile");
        drop(Profile::open(Some(root.clone()))?);
        fs::write(root.join(LIBRARY_FILE), b"{}")?;
        fs::create_dir(root.join(SETTINGS_FILE))?;
        assert_eq!(
            delete_profile(&root).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert_eq!(fs::read(root.join(LIBRARY_FILE))?, b"{}");
        assert!(!root.join(PENDING_FILE).exists());
        Ok(())
    }

    #[test]
    fn interrupted_deletion_must_finish_before_reopening() -> io::Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path().join("profile");
        drop(Profile::open(Some(root.clone()))?);
        create_marker(&root.join(PENDING_FILE))?;
        fs::remove_dir(root.join(CACHE_DIR))?;

        assert!(Profile::open(Some(root.clone())).is_err());
        delete_profile(&root)?;
        assert!(!root.join(STORAGE_DIR).exists());
        assert!(!root.join(PENDING_FILE).exists());
        assert!(Profile::open(Some(root)).is_ok());
        Ok(())
    }

    #[test]
    fn opening_rejects_bad_managed_paths_in_legacy_profiles() -> io::Result<()> {
        let scratch = tempfile::tempdir()?;
        for name in [
            LIBRARY_FILE,
            SETTINGS_FILE,
            STORAGE_DIR,
            CACHE_DIR,
            PROFILE_LOCK,
        ] {
            let root = scratch.path().join(name);
            fs::create_dir(&root)?;
            fs::write(root.join("notes.txt"), b"keep")?;
            if DATA_DIRS.contains(&name) {
                fs::write(root.join(name), b"ordinary file")?;
            } else {
                fs::create_dir(root.join(name))?;
            }
            assert!(matches!(
                Profile::open(Some(root.clone())),
                Err(error) if error.kind() == ErrorKind::InvalidInput
            ));
            assert_eq!(fs::read(root.join("notes.txt"))?, b"keep");
            assert!(!root.join(OWNER_FILE).exists());
        }
        Ok(())
    }
}
