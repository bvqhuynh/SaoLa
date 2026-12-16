use std::fs::{self, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tempfile::{Builder, NamedTempFile};

mod deletion;
#[cfg(all(test, windows))]
pub(crate) mod recovery;

pub use deletion::delete_profile;

const HISTORY_LIMIT: usize = 512;
const PROFILE_LOCK: &str = "profile.lock";
const LIBRARY_FILE: &str = "library.json";
const SETTINGS_FILE: &str = "settings.json";
const STORAGE_DIR: &str = "storage";
const CACHE_DIR: &str = "cache";
const LIBRARY_UPDATE_PREFIX: &str = ".saola-library-";
pub(crate) const SETTINGS_UPDATE_PREFIX: &str = ".saola-settings-";
const UPDATE_SUFFIX: &str = ".tmp";
const UPDATE_ID_LENGTH: usize = 16;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SavedPage {
    pub url: String,
    pub title: Option<String>,
}

impl SavedPage {
    pub fn label(&self) -> &str {
        self.title
            .as_deref()
            .filter(|title| !title.is_empty())
            .unwrap_or(&self.url)
    }

    pub fn matches_query(&self, lowercase_query: &str) -> bool {
        lowercase_query.is_empty()
            || self.label().to_lowercase().contains(lowercase_query)
            || self.url.to_lowercase().contains(lowercase_query)
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Library {
    history: Vec<SavedPage>,
    bookmarks: Vec<SavedPage>,
}

pub struct Profile {
    disk: Option<DiskProfile>,
    library: Library,
    record_history: bool,
}

struct DiskProfile {
    root: PathBuf,
    _lock: File,
}

impl Profile {
    pub fn open(path: Option<PathBuf>) -> io::Result<Self> {
        let Some(root) = path else {
            return Ok(Self {
                disk: None,
                library: Library::default(),
                record_history: true,
            });
        };
        let root: PathBuf = root.components().collect();
        if root.as_os_str().is_empty() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "empty profile path",
            ));
        }
        if !profile_entry_exists(&root, true)? {
            fs::create_dir_all(&root)?;
        }
        let lock = lock_profile(&root, true)?;
        deletion::prepare_profile(&root)?;

        let library = match fs::read(root.join(LIBRARY_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Library::default(),
            Err(error) => return Err(error),
        };
        discard_uncommitted_updates(&root)?;
        fs::create_dir_all(root.join(STORAGE_DIR))?;
        fs::create_dir_all(root.join(CACHE_DIR))?;
        Ok(Self {
            disk: Some(DiskProfile { root, _lock: lock }),
            library,
            record_history: true,
        })
    }

    pub fn storage_directory(&self) -> Option<PathBuf> {
        self.directory(STORAGE_DIR)
    }

    pub fn cache_directory(&self) -> Option<PathBuf> {
        self.directory(CACHE_DIR)
    }

    pub fn settings_path(&self) -> Option<PathBuf> {
        self.directory(SETTINGS_FILE)
    }

    pub fn is_persistent(&self) -> bool {
        self.disk.is_some()
    }

    pub fn history(&self) -> &[SavedPage] {
        &self.library.history
    }

    pub fn records_history(&self) -> bool {
        self.record_history
    }

    pub fn set_record_history(&mut self, enabled: bool) {
        self.record_history = enabled;
    }

    pub fn bookmarks(&self) -> &[SavedPage] {
        &self.library.bookmarks
    }

    pub fn bookmarked(&self, url: &str) -> bool {
        self.library
            .bookmarks
            .iter()
            .any(|bookmark| bookmark.url == url)
    }

    pub fn visit(&mut self, page: SavedPage) -> io::Result<()> {
        if !self.record_history || self.library.history.first() == Some(&page) {
            return Ok(());
        }
        self.update(|library| {
            library.history.retain(|entry| entry.url != page.url);
            library.history.insert(0, page);
            library.history.truncate(HISTORY_LIMIT);
        })
    }

    pub fn toggle_bookmark(&mut self, page: SavedPage) -> io::Result<()> {
        let was_bookmarked = self.bookmarked(&page.url);
        self.update(|library| {
            if was_bookmarked {
                library.bookmarks.retain(|entry| entry.url != page.url);
            } else {
                library.bookmarks.push(page);
            }
        })
    }

    pub fn clear_history(&mut self) -> io::Result<()> {
        if self.library.history.is_empty() {
            return Ok(());
        }
        self.update(|library| library.history.clear())
    }

    pub fn remove_history_entry(&mut self, url: &str) -> io::Result<()> {
        if !self.library.history.iter().any(|entry| entry.url == url) {
            return Ok(());
        }
        self.update(|library| library.history.retain(|entry| entry.url != url))
    }

    fn directory(&self, name: &str) -> Option<PathBuf> {
        self.disk.as_ref().map(|disk| disk.root.join(name))
    }

    fn update(&mut self, apply: impl FnOnce(&mut Library)) -> io::Result<()> {
        if let Some(disk) = &self.disk {
            let mut next = self.library.clone();
            apply(&mut next);
            write_library(&disk.root, &next)?;
            self.library = next;
        } else {
            apply(&mut self.library);
        }
        Ok(())
    }
}

fn lock_profile(root: &Path, create: bool) -> io::Result<File> {
    let path = root.join(PROFILE_LOCK);
    profile_entry_exists(&path, false)?;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .create(create)
        .truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;

        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_SHARE_READ_WRITE: u32 = 0x0000_0003;
        // Keep the lock file from being renamed or replaced while this handle is held.
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ_WRITE);
    }
    let lock = options.open(&path)?;
    require_profile_entry(&path, &lock.metadata()?, false)?;
    lock.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => io::Error::new(
            io::ErrorKind::WouldBlock,
            "the SaoLa profile is currently open",
        ),
        TryLockError::Error(error) => error,
    })?;
    Ok(lock)
}

fn profile_entry_exists(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            require_profile_entry(path, &metadata, directory)?;
            Ok(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn require_profile_entry(path: &Path, metadata: &Metadata, directory: bool) -> io::Result<()> {
    let expected_type = if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    };
    if !expected_type || is_redirected(metadata) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("unexpected type or linked path at {}", path.display()),
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn is_redirected(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_redirected(metadata: &Metadata) -> bool {
    metadata.is_symlink()
}

fn write_library(root: &Path, library: &Library) -> io::Result<()> {
    let update = stage_library(root, library)?;
    #[cfg(all(test, windows))]
    recovery::checkpoint("staged");
    update
        .persist(root.join(LIBRARY_FILE))
        .map_err(|error| error.error)?;
    #[cfg(all(test, windows))]
    recovery::checkpoint("replaced");
    Ok(())
}

fn stage_library(root: &Path, library: &Library) -> io::Result<NamedTempFile> {
    let mut output = stage_update(root, LIBRARY_UPDATE_PREFIX)?;
    serde_json::to_writer(output.as_file_mut(), library).map_err(io::Error::other)?;
    output.as_file().sync_all()?;
    Ok(output)
}

pub(crate) fn stage_update(root: &Path, prefix: &str) -> io::Result<NamedTempFile> {
    Builder::new()
        .prefix(prefix)
        .suffix(UPDATE_SUFFIX)
        .rand_bytes(UPDATE_ID_LENGTH)
        .tempfile_in(root)
}

fn discard_uncommitted_updates(root: &Path) -> io::Result<()> {
    // The profile lock guarantees none of these files belong to a running writer.
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let is_update = entry
            .file_name()
            .to_str()
            .and_then(|name| {
                name.strip_prefix(LIBRARY_UPDATE_PREFIX)
                    .or_else(|| name.strip_prefix(SETTINGS_UPDATE_PREFIX))?
                    .strip_suffix(UPDATE_SUFFIX)
            })
            .is_some_and(|id| {
                id.len() == UPDATE_ID_LENGTH && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
            });
        if is_update && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process::{self, Command};

    use super::*;

    #[test]
    fn profile_lock_and_reopen_preserve_library() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().to_path_buf();
        let mut profile = Profile::open(Some(path.clone()))?;
        assert!(Profile::open(Some(path.clone())).is_err());
        let page = SavedPage {
            url: "https://example.com/".into(),
            title: Some("Example".into()),
        };
        profile.visit(page.clone())?;
        profile.visit(page.clone())?;
        profile.toggle_bookmark(page)?;
        drop(profile);

        let profile = Profile::open(Some(path))?;
        assert_eq!(profile.history().len(), 1);
        assert_eq!(profile.history()[0].label(), "Example");
        assert!(profile.bookmarked("https://example.com/"));
        Ok(())
    }

    #[test]
    fn ephemeral_profile_has_no_persistent_paths() -> io::Result<()> {
        let profile = Profile::open(None)?;
        assert!(!profile.is_persistent());
        assert_eq!(profile.storage_directory(), None);
        assert_eq!(profile.cache_directory(), None);
        Ok(())
    }

    #[test]
    fn removing_one_history_entry_persists_without_removing_its_bookmark() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().to_path_buf();
        let mut profile = Profile::open(Some(path.clone()))?;
        let remove = SavedPage {
            url: "https://example.com/first".into(),
            title: Some("First".into()),
        };
        let keep = SavedPage {
            url: "https://example.com/second".into(),
            title: None,
        };
        profile.visit(remove.clone())?;
        profile.visit(keep.clone())?;
        profile.toggle_bookmark(remove.clone())?;
        profile.remove_history_entry(&remove.url)?;
        profile.remove_history_entry(&remove.url)?;
        drop(profile);

        let profile = Profile::open(Some(path))?;
        assert_eq!(profile.history(), &[keep]);
        assert_eq!(profile.bookmarks(), &[remove]);
        Ok(())
    }

    #[test]
    fn repeated_visit_skips_disk_and_failed_update_preserves_history() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut profile = Profile::open(Some(directory.path().to_path_buf()))?;
        let page = SavedPage {
            url: "https://example.com/".into(),
            title: Some("Example".into()),
        };
        profile.visit(page.clone())?;

        let library_path = directory.path().join("library.json");
        fs::rename(&library_path, directory.path().join("saved.json"))?;
        fs::create_dir(&library_path)?;
        profile.visit(page.clone())?;
        assert!(profile.remove_history_entry(&page.url).is_err());
        assert_eq!(profile.history(), std::slice::from_ref(&page));
        assert!(
            profile
                .visit(SavedPage {
                    title: None,
                    ..page.clone()
                })
                .is_err()
        );
        assert_eq!(profile.history(), &[page]);
        Ok(())
    }

    #[test]
    fn reopening_discards_a_synced_update_that_never_replaced_the_library() -> io::Result<()> {
        const INTERRUPTED_PROFILE: &str = "SAOLA_TEST_INTERRUPTED_PROFILE";
        const INTERRUPTED: i32 = 42;
        if let Some(root) = env::var_os(INTERRUPTED_PROFILE).map(PathBuf::from) {
            let _profile = Profile::open(Some(root.clone()))?;
            let candidate = Library {
                history: vec![SavedPage {
                    url: "https://example.com/uncommitted".into(),
                    title: None,
                }],
                ..Library::default()
            };
            let _staged = stage_library(&root, &candidate)?;
            // Exit before replacement and skip destructors, as an interrupted process would.
            process::exit(INTERRUPTED);
        }

        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let mut profile = Profile::open(Some(root.to_path_buf()))?;
        let committed = SavedPage {
            url: "https://example.com/committed".into(),
            title: None,
        };
        profile.visit(committed.clone())?;
        drop(profile);

        let child = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "profile::tests::reopening_discards_a_synced_update_that_never_replaced_the_library",
            ])
            .env(INTERRUPTED_PROFILE, root)
            .output()?;
        assert_eq!(
            child.status.code(),
            Some(INTERRUPTED),
            "{}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr),
        );
        let staged = fs::read_dir(root)?
            .collect::<io::Result<Vec<_>>>()?
            .into_iter()
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(LIBRARY_UPDATE_PREFIX)
            })
            .expect("the interrupted child left a staged update")
            .path();

        let unrelated = root.join(".saola-library-notes.tmp");
        fs::write(&unrelated, b"keep me")?;

        let reopened = Profile::open(Some(root.to_path_buf()))?;
        assert_eq!(reopened.history(), &[committed]);
        assert!(!staged.exists());
        assert_eq!(fs::read(unrelated)?, b"keep me");
        Ok(())
    }
}
