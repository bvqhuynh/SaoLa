//! Windows tests only. A guest operator can interrupt the same writes as the child-process test.
use std::cell::Cell;
use std::env;
use std::io::Write;
use std::process::{self, Command};

use super::*;
use crate::settings::{Language, Preferences, Settings};

const CASES: [&str; 6] = [
    "staged",
    "replaced",
    "settings-staged",
    "settings-replaced",
    "deleting",
    "deleted",
];
const INTERRUPTED: i32 = 43;
const NOTES: &str = "recovery-fixture.txt";
const PENDING_LIBRARY: &str = ".saola-library-0123456789abcdef.tmp";
const PENDING_SETTINGS: &str = ".saola-settings-0123456789abcdef.tmp";

thread_local! {
    // Only the test thread that checked the synthetic baseline can stop here.
    static ARMED: Cell<Option<&'static str>> = const { Cell::new(None) };
}

pub(crate) fn checkpoint(phase: &str) {
    if ARMED.get() != Some(phase) {
        return;
    }
    if env::var("SAOLA_RECOVERY_STEP").as_deref() == Ok("interrupt") {
        process::exit(INTERRUPTED);
    }
    println!("SaoLa guest checkpoint reached: {phase}");
    io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}

fn page(name: &str) -> SavedPage {
    SavedPage {
        url: format!("https://example.invalid/{name}"),
        title: None,
    }
}

fn preferences(replaced: bool) -> Preferences {
    Preferences {
        language: if replaced {
            Language::Vietnamese
        } else {
            Language::English
        },
        record_history: !replaced,
        search_suggestions: !replaced,
        ..Preferences::default()
    }
}

fn checked_settings(profile: &Profile, replaced: bool) -> Settings {
    let settings = Settings::open(profile.settings_path());
    assert!(settings.issue().is_none());
    assert_eq!(settings.preferences(), preferences(replaced));
    settings
}

fn prepare(root: &Path, case: &str) -> io::Result<()> {
    fs::create_dir(root)?;
    let mut profile = Profile::open(Some(root.to_owned()))?;
    profile.visit(page("original"))?;
    profile.toggle_bookmark(page("saved"))?;
    fs::write(root.join(STORAGE_DIR).join("site"), b"site")?;
    fs::write(root.join(CACHE_DIR).join("cached"), b"cache")?;
    let mut settings = Settings::open(profile.settings_path());
    settings.update(preferences(false));
    assert!(settings.issue().is_none());
    fs::write(root.join(NOTES), case)
}

fn check_library(profile: &Profile, replaced: bool) {
    assert_eq!(profile.bookmarks(), &[page("saved")]);
    if replaced {
        assert_eq!(profile.history(), &[page("new"), page("original")]);
    } else {
        assert_eq!(profile.history(), &[page("original")]);
    }
}

fn interrupt(root: &Path, case: &'static str) -> io::Result<()> {
    let mut profile = Profile::open(Some(root.to_owned()))?;
    check_library(&profile, false);
    let mut settings = checked_settings(&profile, false);
    ARMED.set(Some(case));
    match case {
        "deleting" | "deleted" => {
            drop(profile);
            // Simulate candidates left by an earlier interrupted writer.
            fs::write(root.join(PENDING_LIBRARY), b"prior library")?;
            fs::write(root.join(PENDING_SETTINGS), b"prior settings")?;
            delete_profile(root)?;
        }
        "settings-staged" | "settings-replaced" => settings.update(preferences(true)),
        _ => profile.visit(page("new"))?,
    }
    panic!("expected to stop at the {case} checkpoint");
}

fn verify(root: &Path, case: &str) -> io::Result<()> {
    if case == "deleting" {
        assert!(profile_entry_exists(
            &root.join(".saola-delete-pending"),
            false
        )?);
        let refused = Profile::open(Some(root.to_owned()))
            .err()
            .expect("pending deletion reopened");
        assert!(
            refused
                .to_string()
                .contains("profile deletion was interrupted")
        );
        delete_profile(root)?;
    }
    if matches!(case, "deleting" | "deleted") {
        // Inspect before opening, which would itself discard abandoned candidates.
        for name in [
            LIBRARY_FILE,
            SETTINGS_FILE,
            PENDING_LIBRARY,
            PENDING_SETTINGS,
            STORAGE_DIR,
            CACHE_DIR,
            ".saola-delete-pending",
        ] {
            assert!(!root.join(name).try_exists()?, "remaining entry: {name}");
        }
        let profile = Profile::open(Some(root.to_owned()))?;
        assert!(profile.history().is_empty() && profile.bookmarks().is_empty());
    } else {
        let profile = Profile::open(Some(root.to_owned()))?;
        check_library(&profile, case == "replaced");
        checked_settings(&profile, case == "settings-replaced");
        assert_eq!(fs::read(root.join(STORAGE_DIR).join("site"))?, b"site");
        assert_eq!(fs::read(root.join(CACHE_DIR).join("cached"))?, b"cache");
        for entry in fs::read_dir(root)? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            assert!(!name.starts_with(LIBRARY_UPDATE_PREFIX));
            assert!(!name.starts_with(SETTINGS_UPDATE_PREFIX));
        }
    }
    assert_eq!(fs::read_to_string(root.join(NOTES))?, case);
    Ok(())
}

#[test]
fn profile_recovery_checkpoints() -> io::Result<()> {
    if let Some(step) = env::var_os("SAOLA_RECOVERY_STEP") {
        let requested = env::var("SAOLA_RECOVERY_CASE").expect("missing recovery case");
        let case = CASES
            .into_iter()
            .find(|&name| name == requested)
            .expect("unknown recovery case");
        let root = PathBuf::from(format!("saola-recovery-{case}"));
        if step == "prepare" {
            return prepare(&root, case);
        }
        assert!(profile_entry_exists(&root, true)?);
        assert!(profile_entry_exists(&root.join(NOTES), false)?);
        assert_eq!(fs::read_to_string(root.join(NOTES))?, case);
        return match step.to_str() {
            Some("interrupt" | "hold") => interrupt(&root, case),
            Some("verify") => verify(&root, case),
            _ => panic!("unknown recovery step"),
        };
    }

    let directory = tempfile::tempdir()?;
    for case in CASES {
        for step in ["prepare", "interrupt", "verify"] {
            let output = Command::new(env::current_exe()?)
                .args(["--exact", "profile::recovery::profile_recovery_checkpoints"])
                .current_dir(directory.path())
                .env("SAOLA_RECOVERY_CASE", case)
                .env("SAOLA_RECOVERY_STEP", step)
                .output()?;
            let expected = if step == "interrupt" { INTERRUPTED } else { 0 };
            assert_eq!(
                output.status.code(),
                Some(expected),
                "{case} {step}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
    Ok(())
}
