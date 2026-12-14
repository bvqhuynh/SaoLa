use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tempfile::{Builder, NamedTempFile};

const HISTORY_LIMIT: usize = 512;
const UPDATE_PREFIX: &str = ".saola-library-";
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
            });
        };
        fs::create_dir_all(&root)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("profile.lock"))?;
        lock.try_lock()
            .map_err(|error| io::Error::new(io::ErrorKind::WouldBlock, error))?;

        let library = match fs::read(root.join("library.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Library::default(),
            Err(error) => return Err(error),
        };
        discard_uncommitted_updates(&root)?;
        fs::create_dir_all(root.join("storage"))?;
        fs::create_dir_all(root.join("cache"))?;
        Ok(Self {
            disk: Some(DiskProfile { root, _lock: lock }),
            library,
        })
    }

    pub fn storage_directory(&self) -> Option<PathBuf> {
        self.directory("storage")
    }

    pub fn cache_directory(&self) -> Option<PathBuf> {
        self.directory("cache")
    }

    pub fn settings_path(&self) -> Option<PathBuf> {
        self.directory("settings.json")
    }

    pub fn is_persistent(&self) -> bool {
        self.disk.is_some()
    }

    pub fn history(&self) -> &[SavedPage] {
        &self.library.history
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
        if self.library.history.first() == Some(&page) {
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

fn write_library(root: &Path, library: &Library) -> io::Result<()> {
    stage_library(root, library)?
        .persist(root.join("library.json"))
        .map_err(|error| error.error)?;
    Ok(())
}

fn stage_library(root: &Path, library: &Library) -> io::Result<NamedTempFile> {
    let mut output = Builder::new()
        .prefix(UPDATE_PREFIX)
        .suffix(UPDATE_SUFFIX)
        .rand_bytes(UPDATE_ID_LENGTH)
        .tempfile_in(root)?;
    serde_json::to_writer(output.as_file_mut(), library).map_err(io::Error::other)?;
    output.as_file().sync_all()?;
    Ok(output)
}

fn discard_uncommitted_updates(root: &Path) -> io::Result<()> {
    // The profile lock guarantees none of these files belong to a running writer.
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let is_update = entry
            .file_name()
            .to_str()
            .and_then(|name| {
                name.strip_prefix(UPDATE_PREFIX)?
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
                    .starts_with(UPDATE_PREFIX)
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
