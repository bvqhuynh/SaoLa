use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::{Deserialize, Serialize};

use crate::profile::{SETTINGS_UPDATE_PREFIX, stage_update};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Vietnamese,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
}

impl SearchEngine {
    pub fn endpoint(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Google => "https://www.google.com/search",
            Self::Bing => "https://www.bing.com/search",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: ThemeMode,
    pub language: Language,
    pub search_engine: SearchEngine,
    pub search_suggestions: bool,
    pub record_history: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            language: Language::default(),
            search_engine: SearchEngine::default(),
            search_suggestions: true,
            record_history: true,
        }
    }
}

#[derive(Clone, Copy)]
pub enum SettingsIssue {
    Read,
    Save,
}

pub struct Settings {
    path: Option<PathBuf>,
    preferences: Preferences,
    issue: Option<SettingsIssue>,
}

impl Settings {
    pub fn open(path: Option<PathBuf>) -> Self {
        let path = path.or_else(default_settings_path);
        let result = path.as_deref().map(read_preferences).transpose();
        let (preferences, issue) = match result {
            Ok(saved) => (saved.unwrap_or_default(), None),
            // An unreadable file may contain a choice to stop recording visits.
            Err(_) => (
                Preferences {
                    record_history: false,
                    search_suggestions: false,
                    ..Preferences::default()
                },
                Some(SettingsIssue::Read),
            ),
        };
        Self {
            path,
            preferences,
            issue,
        }
    }

    pub fn preferences(&self) -> Preferences {
        self.preferences
    }

    pub fn issue(&self) -> Option<SettingsIssue> {
        self.issue
    }

    pub fn update(&mut self, preferences: Preferences) {
        self.preferences = preferences;
        self.issue = self
            .path
            .as_deref()
            .filter(|path| write_preferences(path, &preferences).is_err())
            .map(|_| SettingsIssue::Save);
    }
}

fn default_settings_path() -> Option<PathBuf> {
    fn absolute_env(name: &str) -> Option<PathBuf> {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }

    let root = if cfg!(target_os = "windows") {
        absolute_env("LOCALAPPDATA")?
    } else if cfg!(target_os = "macos") {
        absolute_env("HOME")?.join("Library/Application Support")
    } else {
        absolute_env("XDG_CONFIG_HOME")
            .or_else(|| absolute_env("HOME").map(|home| home.join(".config")))?
    };
    Some(root.join("SaoLa").join("settings.json"))
}

fn read_preferences(path: &Path) -> io::Result<Preferences> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(error) => Err(error),
    }
}

fn write_preferences(path: &Path, preferences: &Preferences) -> io::Result<()> {
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(directory)?;
    let mut output = stage_update(directory, SETTINGS_UPDATE_PREFIX)?;
    serde_json::to_writer(output.as_file_mut(), preferences).map_err(io::Error::other)?;
    output.as_file().sync_all()?;
    #[cfg(all(test, windows))]
    crate::profile::recovery::checkpoint("settings-staged");
    output.persist(path).map_err(|error| error.error)?;
    #[cfg(all(test, windows))]
    crate::profile::recovery::checkpoint("settings-replaced");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_persist_and_replace_in_an_explicit_profile() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        let mut settings = Settings::open(Some(path.clone()));
        assert_eq!(settings.preferences(), Preferences::default());
        assert!(settings.preferences().search_suggestions);
        assert_eq!(
            settings.preferences().search_engine,
            SearchEngine::DuckDuckGo
        );

        let changed = Preferences {
            theme: ThemeMode::Dark,
            language: Language::Vietnamese,
            search_engine: SearchEngine::Bing,
            search_suggestions: false,
            record_history: false,
        };
        settings.update(changed);
        assert!(settings.issue().is_none());
        assert_eq!(Settings::open(Some(path.clone())).preferences(), changed);

        settings.update(Preferences::default());
        assert!(settings.issue().is_none());
        assert_eq!(
            Settings::open(Some(path)).preferences(),
            Preferences::default()
        );
        Ok(())
    }

    #[test]
    fn preferences_without_a_suggestions_choice_enable_suggestions() -> Result<(), serde_json::Error>
    {
        let preferences: Preferences =
            serde_json::from_str(r#"{"theme":"dark","search_engine":"bing"}"#)?;
        assert_eq!(preferences.theme, ThemeMode::Dark);
        assert_eq!(preferences.search_engine, SearchEngine::Bing);
        assert!(preferences.search_suggestions);
        assert!(preferences.record_history);
        Ok(())
    }

    #[test]
    fn malformed_settings_fall_back_and_write_failure_keeps_session_preferences() -> io::Result<()>
    {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        fs::write(&path, b"invalid")?;
        let mut settings = Settings::open(Some(path.clone()));
        assert_eq!(
            settings.preferences(),
            Preferences {
                record_history: false,
                search_suggestions: false,
                ..Preferences::default()
            }
        );
        assert!(matches!(settings.issue(), Some(SettingsIssue::Read)));
        assert_eq!(fs::read(&path)?, b"invalid");

        fs::remove_file(&path)?;
        fs::create_dir(&path)?;
        let changed = Preferences {
            theme: ThemeMode::Light,
            ..settings.preferences()
        };
        settings.update(changed);
        assert_eq!(settings.preferences(), changed);
        assert!(matches!(settings.issue(), Some(SettingsIssue::Save)));
        assert!(path.is_dir());
        assert_eq!(fs::read_dir(directory.path())?.count(), 1);
        fs::remove_dir(&path)?;
        settings.update(settings.preferences());
        assert!(settings.issue().is_none());
        assert_eq!(read_preferences(&path)?, changed);
        Ok(())
    }

    #[test]
    fn damaged_preferences_pause_recording_until_an_explicit_update() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        let damaged = br#"{"record_history":false,"search_suggestions":true,"#;
        fs::write(&path, damaged)?;
        let mut settings = Settings::open(Some(path.clone()));
        assert!(!settings.preferences().record_history);
        assert!(!settings.preferences().search_suggestions);
        assert_eq!(fs::read(&path)?, damaged);
        let changed = Preferences {
            language: Language::Vietnamese,
            ..settings.preferences()
        };
        settings.update(changed);
        assert!(settings.issue().is_none());
        let reopened = Settings::open(Some(path));
        assert!(reopened.issue().is_none());
        assert_eq!(reopened.preferences(), changed);
        Ok(())
    }
}
