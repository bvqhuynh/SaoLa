use std::env;
use std::os::windows::fs::OpenOptionsExt;
use std::rc::Weak;
use std::time::Duration;

use saola_core::LoadState;
use saola_engine::{DeviceIntPoint, DeviceIntRect, DevicePoint};
use winit::dpi::LogicalPosition;
use winit::event::{DeviceId, ElementState, MouseButton};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::chrome::LibrarySection;
use crate::settings::{Language, Preferences, SearchEngine, ThemeMode};

use super::*;

mod content;

#[test]
#[ignore = "requires a native Windows display and the loopback navigation fixture"]
fn browser_lifecycle_on_loopback() -> AppResult<()> {
    let start = address::parse(&env::var("SAOLA_NAVIGATION_FIXTURE")?)?;
    if start.host_str() != Some("127.0.0.1") {
        return Err("navigation fixture must use the loopback address".into());
    }
    let second = start.join("next.html")?;
    let permissions = start.join("permissions.html")?;
    let origins = start.join("origins.html")?;
    let profile_dir = tempfile::tempdir()?;
    let profile_path = profile_dir.path().to_path_buf();
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| "could not install the TLS crypto provider")?;
    let event_loop = EventLoop::with_user_event().with_any_thread(true).build()?;
    let mut probe = NavigationProbe {
        browser: Browser {
            proxy: event_loop.create_proxy(),
            initial_url: start.clone(),
            capture: None,
            profile: Some(Profile::open(Some(profile_path.clone()))?),
            session: None,
            redraw_at: None,
            result: Ok(()),
        },
        start,
        second,
        permissions,
        origins,
        phase: Phase::Start,
        checks: content::ContentChecks::default(),
        deadline: Instant::now() + Duration::from_secs(60),
        screenshot: env::var_os("SAOLA_TEST_WINDOW_FRAME").map(PathBuf::from),
    };
    event_loop.run_app(&mut probe)?;
    probe.browser.result?;
    if !matches!(probe.phase, Phase::Done) {
        return Err("the native navigation probe exited before all checks completed".into());
    }
    let profile = Profile::open(Some(profile_path))?;
    assert!(profile.history().is_empty());
    assert!(profile.bookmarked(probe.second.as_str()));
    assert_eq!(
        Settings::open(profile.settings_path()).preferences(),
        Preferences {
            theme: ThemeMode::Dark,
            language: Language::Vietnamese,
            search_engine: SearchEngine::Bing,
            search_suggestions: false,
            record_history: false,
        },
    );
    probe.checks.finish()
}

#[derive(Debug)]
enum Phase {
    Start,
    Resize {
        original_width: u32,
    },
    PageZoom {
        ratio: Rc<Cell<Option<f64>>>,
    },
    Second,
    Back,
    Forward,
    Reload,
    Click,
    VerifyClick,
    NewTab {
        previous: TabId,
    },
    DropTab {
        previous: TabId,
        delegate: Weak<dyn WebViewDelegate>,
    },
    ReplaceLastTab {
        previous: TabId,
        delegate: Weak<dyn WebViewDelegate>,
    },
    ReopenedViaShortcut,
    ReopenedViaMenu,
    DuplicatedTab {
        source: TabId,
    },
    RevisitRemovedHistory,
    VerifyNewTabs,
    FittedTabs {
        first: TabId,
    },
    OverflowingTabs {
        first: TabId,
    },
    SecurityChecks,
    ReloadAfterCrash,
    OriginChecks,
    FilePickerDismissed,
    HistoryRecordingPaused {
        expected_visits: usize,
    },
    Updates(content::Update),
    Content(content::Probe),
    OpenTlsFixture,
    Https {
        url: Url,
    },
    InspectHttps {
        url: Url,
        opened: Instant,
    },
    HttpsInOtherTab {
        url: Url,
        original: TabId,
    },
    HttpsCleared {
        url: Url,
    },
    HttpsRestored {
        url: Url,
    },
    FrameParent {
        url: Url,
    },
    FrameLoaded {
        frame: Url,
    },
    FrameAsDocument {
        url: Url,
    },
    Done,
}

struct NavigationProbe {
    browser: Browser,
    start: Url,
    second: Url,
    permissions: Url,
    origins: Url,
    phase: Phase,
    checks: content::ContentChecks,
    deadline: Instant,
    screenshot: Option<PathBuf>,
}

impl NavigationProbe {
    fn advance(&mut self) -> AppResult<()> {
        let Some(session) = &mut self.browser.session else {
            return Ok(());
        };
        let has_loaded = |url: &Url| {
            let tab = session.active().state.borrow();
            tab.url == url.as_str() && tab.load_state() == LoadState::Idle
        };
        self.phase = match self.phase {
            Phase::Start if has_loaded(&self.start) => {
                session.chrome.test_key(
                    egui::Key::T,
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                );
                session.redraw()?;
                assert_eq!(session.tabs.len(), 1);
                if let Some(output) = &self.screenshot {
                    save_window(session, output)?;
                }
                chrome_click(session, LogicalPosition::new(126.0, 59.0))?;
                assert!(session.chrome.test_site_information_open());
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("site-information.png"))?;
                }
                session
                    .chrome
                    .test_key(egui::Key::Escape, egui::Modifiers::NONE);
                session.redraw()?;
                assert!(!session.chrome.test_site_information_open());
                let original_width = session.page_surface.size().width;
                let _ = session
                    .window
                    .request_inner_size(LogicalSize::new(700, 480));
                Phase::Resize { original_width }
            }
            Phase::Resize { original_width }
                if session.page_surface.size().width < original_width =>
            {
                session.chrome.test_shortcut(egui::Key::Equals);
                session.redraw()?;
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 110);
                chrome_click(session, LogicalPosition::new(676.0, 59.0))?;
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("zoom-menu.png"))?;
                }
                chrome_click(session, LogicalPosition::new(608.0, 277.0))?;
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 125);
                session
                    .chrome
                    .test_key(egui::Key::Escape, egui::Modifiers::NONE);
                session.redraw()?;
                let ratio = Rc::new(Cell::new(None));
                read_page_pixel_ratio(&session.active().view, &ratio);
                Phase::PageZoom { ratio }
            }
            Phase::PageZoom { ref ratio } => {
                let Some(measured) = ratio.take() else {
                    return Ok(());
                };
                assert!(
                    measured.is_finite(),
                    "Could not read the fixture's devicePixelRatio"
                );
                let expected = f64::from(session.active().view.hidpi_scale_factor().get()) * 1.25;
                if (measured - expected).abs() > 0.01 {
                    read_page_pixel_ratio(&session.active().view, ratio);
                    return Ok(());
                }
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("zoomed.png"))?;
                }
                session.chrome.test_shortcut(egui::Key::Minus);
                session.redraw()?;
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 110);
                session.chrome.test_shortcut(egui::Key::Num0);
                session.redraw()?;
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 100);
                session.execute(Command::Navigate(self.second.clone()));
                Phase::Second
            }
            Phase::Second if has_loaded(&self.second) && session.active().view.can_go_back() => {
                session.execute(Command::Back);
                Phase::Back
            }
            Phase::Back if has_loaded(&self.start) && session.active().view.can_go_forward() => {
                session.execute(Command::Forward);
                Phase::Forward
            }
            Phase::Forward if has_loaded(&self.second) => {
                session.execute(Command::Reload);
                Phase::Reload
            }
            Phase::Reload if has_loaded(&self.second) => {
                session.execute(Command::Navigate(self.start.clone()));
                Phase::Click
            }
            Phase::Click if has_loaded(&self.start) => {
                page_click(session, DevicePoint::new(20.0, 88.0));
                Phase::VerifyClick
            }
            Phase::VerifyClick if has_loaded(&self.second) => {
                session.chrome.test_shortcut(egui::Key::D);
                session.redraw()?;
                assert!(session.profile.borrow().bookmarked(self.second.as_str()));
                let width = session.page_surface.size().width;
                let menu = LogicalPosition::new(676.0, 59.0);
                chrome_click(session, menu)?;
                chrome_click(session, LogicalPosition::new(520.0, 138.0))?;
                assert_eq!(
                    session.chrome.test_library_section(),
                    Some(LibrarySection::History)
                );
                assert!(session.page_surface.size().width < width);
                chrome_click(session, menu)?;
                chrome_click(session, LogicalPosition::new(520.0, 162.0))?;
                assert_eq!(
                    session.chrome.test_library_section(),
                    Some(LibrarySection::Bookmarks)
                );
                session.chrome.test_shortcut(egui::Key::H);
                session.redraw()?;
                assert_eq!(
                    session.chrome.test_library_section(),
                    Some(LibrarySection::History)
                );
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("library.png"))?;
                }
                let previous = session.active().state.borrow().id;
                chrome_click(session, LogicalPosition::new(190.0, 19.0))?;
                assert_eq!(session.tabs.len(), 2);
                Phase::NewTab { previous }
            }
            Phase::NewTab { previous } if has_loaded(&blank_address()) => {
                assert_eq!(session.tabs.len(), 2);
                let new_tab_id = session.active().state.borrow().id;
                session
                    .chrome
                    .test_key(egui::Key::Tab, egui::Modifiers::CTRL);
                session.redraw()?;
                assert_eq!(session.active().state.borrow().id, previous);
                session.chrome.test_key(
                    egui::Key::Plus,
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                );
                session.redraw()?;
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 110);
                session.chrome.test_key(
                    egui::Key::Tab,
                    egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                );
                session.redraw()?;
                assert_eq!(session.active().state.borrow().id, new_tab_id);
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 100);
                session
                    .chrome
                    .test_key(egui::Key::Tab, egui::Modifiers::CTRL);
                session.redraw()?;
                assert_eq!(session.active().state.borrow().id, previous);
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 110);
                session.chrome.test_shortcut(egui::Key::Num0);
                session.redraw()?;
                session.chrome.test_key(
                    egui::Key::Tab,
                    egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                );
                session.redraw()?;
                assert_eq!(session.active().state.borrow().id, new_tab_id);
                session
                    .chrome
                    .on_window_event(&session.window, &WindowEvent::Focused(true));
                assert!(session.chrome.test_preferences().0.search_suggestions);
                chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
                session.chrome.test_text("rust web");
                session.redraw()?;
                let old_request = session.chrome.test_suggestion_generation();
                chrome_click(session, LogicalPosition::new(676.0, 59.0))?;
                chrome_click(session, LogicalPosition::new(520.0, 196.0))?;
                assert!(session.chrome.test_settings_open());
                chrome_click(session, LogicalPosition::new(205.0, 306.0))?;
                assert!(!session.chrome.test_preferences().0.search_suggestions);
                assert!(
                    !session
                        .chrome
                        .receive_suggestions(old_request, vec!["stale".into()])
                );
                chrome_click(session, LogicalPosition::new(60.0, 59.0))?;
                session.chrome.reset_address();
                chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
                session.chrome.test_text("rust web");
                session.redraw()?;
                assert!(!session.chrome.test_has_suggestion_request());
                assert_eq!(
                    submit_address(session)?.as_str(),
                    "https://duckduckgo.com/?q=rust+web"
                );
                session.chrome.reset_address();
                chrome_click(session, LogicalPosition::new(676.0, 59.0))?;
                chrome_click(session, LogicalPosition::new(520.0, 196.0))?;
                assert!(session.chrome.test_settings_open());
                assert!(!session.chrome.test_preferences().0.search_suggestions);
                chrome_click(session, LogicalPosition::new(205.0, 306.0))?;
                assert_eq!(session.chrome.test_preferences().0, Preferences::default());
                chrome_click(session, LogicalPosition::new(60.0, 59.0))?;
                check_search_suggestions(session, self.screenshot.as_deref())?;
                chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
                session.chrome.test_text("fixture");
                session.redraw()?;
                let query = session.chrome.test_suggestion_generation();
                session
                    .chrome
                    .test_key(egui::Key::ArrowDown, egui::Modifiers::NONE);
                session.redraw()?;
                assert!(
                    session
                        .chrome
                        .receive_suggestions(query, vec!["fixture search".into()])
                );
                assert_eq!(submit_address(session)?, self.second);
                session.chrome.reset_address();
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("new-tab.png"))?;
                    use winit::window::Theme;
                    let original = session.window.theme().unwrap_or(Theme::Light);
                    session
                        .chrome
                        .on_window_event(&session.window, &WindowEvent::ThemeChanged(Theme::Dark));
                    save_window(session, &output.with_extension("dark.png"))?;
                    session
                        .chrome
                        .on_window_event(&session.window, &WindowEvent::ThemeChanged(original));
                }
                let new_tab = session.active();
                let id = new_tab.state.borrow().id;
                assert_ne!(id, previous);
                let delegate = Rc::downgrade(&new_tab.view.delegate());
                session.execute(Command::SelectTab(previous));
                assert_eq!(session.active().state.borrow().id, previous);
                chrome_click(session, LogicalPosition::new(318.0, 19.0))?;
                assert_eq!(session.tabs.len(), 1);
                Phase::DropTab { previous, delegate }
            }
            Phase::DropTab {
                previous,
                ref delegate,
            } if delegate.upgrade().is_none() => {
                assert_eq!(session.tabs.len(), 1);
                assert_eq!(session.active().state.borrow().id, previous);
                assert!(has_loaded(&self.second));
                session.active().view.set_page_zoom(1.25);
                let delegate = Rc::downgrade(&session.active().view.delegate());
                session.execute(Command::CloseTab(previous));
                Phase::ReplaceLastTab { previous, delegate }
            }
            Phase::ReplaceLastTab {
                previous,
                ref delegate,
            } if delegate.upgrade().is_none() && has_loaded(&blank_address()) => {
                assert_eq!(session.tabs.len(), 1);
                assert_ne!(session.active().state.borrow().id, previous);
                session.chrome.test_key(
                    egui::Key::T,
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                );
                session.redraw()?;
                assert_eq!(session.tabs.len(), 2);
                assert_eq!(session.selected, 0);
                assert_ne!(session.active().state.borrow().id, previous);
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 125);
                Phase::ReopenedViaShortcut
            }
            Phase::ReopenedViaShortcut if has_loaded(&self.second) => {
                let id = session.active().state.borrow().id;
                session.execute(Command::CloseTab(id));
                chrome_click(session, LogicalPosition::new(676.0, 59.0))?;
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("reopen-menu.png"))?;
                }
                chrome_click(session, LogicalPosition::new(540.0, 114.0))?;
                assert_eq!(session.tabs.len(), 2);
                assert_eq!(session.selected, 0);
                Phase::ReopenedViaMenu
            }
            Phase::ReopenedViaMenu if has_loaded(&self.second) => {
                let source = session.active().state.borrow().id;
                let blank = session.tabs[1].state.borrow().id;
                session.execute(Command::SelectTab(blank));
                let clipboard = session.chrome.test_capture_clipboard();
                let tab_menu = LogicalPosition::new(40.0, 19.0);
                chrome_click_button(session, tab_menu, MouseButton::Right)?;
                assert_eq!(session.active().state.borrow().id, blank);
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("tab-menu.png"))?;
                }
                chrome_click(session, LogicalPosition::new(65.0, 60.0))?;
                assert_eq!(clipboard.try_recv()?.as_str(), self.second.as_str());
                assert_eq!(session.active().state.borrow().id, blank);
                chrome_click_button(session, tab_menu, MouseButton::Right)?;
                chrome_click(session, LogicalPosition::new(65.0, 34.0))?;
                assert_eq!(session.tabs.len(), 3);
                assert_eq!(session.selected, 1);
                assert_eq!(session.tabs[0].state.borrow().id, source);
                assert_ne!(session.active().state.borrow().id, source);
                assert_eq!(session.tabs[2].state.borrow().id, blank);
                assert_eq!(PageZoom::percent(session.active().view.page_zoom()), 125);
                Phase::DuplicatedTab { source }
            }
            Phase::DuplicatedTab { source } if has_loaded(&self.second) => {
                chrome_click_button(
                    session,
                    LogicalPosition::new(204.0, 19.0),
                    MouseButton::Right,
                )?;
                chrome_click(session, LogicalPosition::new(234.0, 88.0))?;
                assert_eq!(session.tabs.len(), 2);
                assert!(session.index_of(source).is_some());
                session.execute(Command::SelectTab(source));
                let id = session.active().state.borrow().id;
                session.execute(Command::CloseTab(id));
                assert!(session.closed_tabs.iter().any(|tab| tab.url == self.second));
                session.chrome.test_shortcut(egui::Key::H);
                session.redraw()?;
                assert_eq!(
                    session.chrome.test_library_section(),
                    Some(LibrarySection::History)
                );
                assert_eq!(
                    session.profile.borrow().history()[0].url,
                    self.second.as_str()
                );
                chrome_click(session, LogicalPosition::new(673.0, 276.0))?;
                assert!(!session.profile_error.get());
                assert!(session.closed_tabs.iter().all(|tab| tab.url != self.second));
                assert!(session.profile.borrow().bookmarked(self.second.as_str()));
                assert!(
                    session
                        .profile
                        .borrow()
                        .history()
                        .iter()
                        .all(|page| page.url != self.second.as_str())
                );
                session.execute(Command::Navigate(self.second.clone()));
                Phase::RevisitRemovedHistory
            }
            Phase::RevisitRemovedHistory if has_loaded(&self.second) => {
                assert!(
                    session
                        .profile
                        .borrow()
                        .history()
                        .iter()
                        .any(|page| page.url == self.second.as_str())
                );
                let id = session.active().state.borrow().id;
                session.execute(Command::CloseTab(id));
                chrome_click(session, LogicalPosition::new(676.0, 59.0))?;
                chrome_click(session, LogicalPosition::new(520.0, 90.0))?;
                assert_eq!(session.tabs.len(), 2);
                Phase::VerifyNewTabs
            }
            Phase::VerifyNewTabs if has_loaded(&blank_address()) => {
                let first = session.tabs[0].state.borrow().id;
                assert_ne!(session.active().state.borrow().id, first);
                chrome_click(session, LogicalPosition::new(676.0, 59.0))?;
                chrome_click(session, LogicalPosition::new(520.0, 196.0))?;
                assert!(session.chrome.test_settings_open());
                assert_eq!(session.chrome.test_preferences().0, Preferences::default());
                chrome_click(session, LogicalPosition::new(330.0, 148.0))?;
                assert_eq!(session.chrome.test_preferences().1, egui::Theme::Dark);
                session.chrome.on_window_event(
                    &session.window,
                    &WindowEvent::ThemeChanged(winit::window::Theme::Light),
                );
                assert_eq!(session.chrome.test_preferences().1, egui::Theme::Dark);
                chrome_click(session, LogicalPosition::new(219.0, 148.0))?;
                assert_eq!(session.chrome.test_preferences().0.theme, ThemeMode::System);
                assert_eq!(session.chrome.test_preferences().1, egui::Theme::Light);
                chrome_click(session, LogicalPosition::new(279.0, 148.0))?;
                assert_eq!(session.chrome.test_preferences().0.theme, ThemeMode::Light);
                chrome_click(session, LogicalPosition::new(330.0, 148.0))?;
                chrome_click(session, LogicalPosition::new(375.0, 270.0))?;
                assert_eq!(
                    session.chrome.test_preferences().0.search_engine,
                    SearchEngine::Bing
                );
                chrome_click(session, LogicalPosition::new(292.0, 209.0))?;
                assert_eq!(
                    session.chrome.test_preferences().0.language,
                    Language::Vietnamese
                );
                let toggle = LogicalPosition::new(205.0, 306.0);
                for enabled in [false, true, false] {
                    chrome_click(session, toggle)?;
                    assert_eq!(
                        session.chrome.test_preferences().0.search_suggestions,
                        enabled
                    );
                }
                assert!(!session.closed_tabs.is_empty());
                let path = session.profile.borrow().settings_path().unwrap();
                let saved = std::fs::read(&path)?;
                // Allow reads and writes, but hold the old file against replacement.
                let held = std::fs::File::options()
                    .read(true)
                    .share_mode(3)
                    .open(&path)?;
                chrome_click(session, LogicalPosition::new(205.0, 340.0))?;
                assert!(!session.chrome.test_preferences().0.record_history);
                assert!(!session.profile.borrow().records_history());
                assert!(session.closed_tabs.is_empty());
                assert_eq!(std::fs::read(&path)?, saved);
                chrome_click(session, LogicalPosition::new(60.0, 59.0))?;
                assert!(!session.chrome.test_settings_open());
                chrome_click(session, LogicalPosition::new(80.0, 88.0))?;
                assert!(session.chrome.test_settings_open());
                let retry = LogicalPosition::new(410.0, 420.0);
                chrome_click(session, retry)?;
                assert_eq!(std::fs::read(&path)?, saved);
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("settings-save-error.png"))?;
                }
                drop(held);
                chrome_click(session, retry)?;
                assert!(session.chrome.test_settings_open());
                let choices = session.chrome.test_preferences().0;
                assert!(!choices.record_history && !choices.search_suggestions);
                assert_eq!(Settings::open(Some(path)).preferences(), choices);
                session.redraw()?;
                session.redraw()?;
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("settings-vi.png"))?;
                }
                chrome_click(session, LogicalPosition::new(60.0, 59.0))?;
                assert!(!session.chrome.test_settings_open());
                chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
                // Let egui finish transferring focus out of the popup before typing.
                session.redraw()?;
                session.chrome.test_text("saola browser");
                session.redraw()?;
                assert!(!session.chrome.test_has_suggestion_request());
                let url = submit_address(session)?;
                assert_eq!(url.as_str(), "https://www.bing.com/search?q=saola+browser");
                session.chrome.reset_address();
                for (key, expected) in [
                    (egui::Key::ArrowDown, &self.second),
                    (egui::Key::ArrowUp, &self.start),
                ] {
                    chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
                    session.chrome.test_text("fixture");
                    session.redraw()?;
                    assert!(!session.chrome.test_has_suggestion_request());
                    session.chrome.test_key(key, egui::Modifiers::NONE);
                    session.redraw()?;
                    if key == egui::Key::ArrowDown
                        && let Some(output) = &self.screenshot
                    {
                        save_window(session, &output.with_extension("suggestions-local.png"))?;
                    }
                    assert_eq!(submit_address(session)?, *expected);
                    session.chrome.reset_address();
                }
                for _ in 0..4 {
                    session.execute(Command::NewTab);
                }
                Phase::FittedTabs { first }
            }
            Phase::FittedTabs { first } if has_loaded(&blank_address()) => {
                assert_eq!(session.tabs.len(), 6);
                session.redraw()?;
                for (key, index) in [
                    (egui::Key::Num1, 0),
                    (egui::Key::Num2, 1),
                    (egui::Key::Num3, 2),
                    (egui::Key::Num9, 2),
                    (egui::Key::Num6, 5),
                ] {
                    session.chrome.test_key(key, egui::Modifiers::CTRL);
                    session.redraw()?;
                    assert_eq!(session.selected, index);
                }
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("tabs-fit.png"))?;
                }
                // Both the first tab and the trailing add button fit after the tabs shrink.
                chrome_click(session, LogicalPosition::new(40.0, 19.0))?;
                assert_eq!(session.active().state.borrow().id, first);
                chrome_click(session, LogicalPosition::new(672.0, 19.0))?;
                assert_eq!(session.tabs.len(), 7);
                Phase::OverflowingTabs { first }
            }
            Phase::OverflowingTabs { first } if has_loaded(&blank_address()) => {
                session.redraw()?;
                session
                    .chrome
                    .test_key(egui::Key::Num1, egui::Modifiers::CTRL);
                session.redraw()?;
                assert_eq!(session.active().state.borrow().id, first);
                session
                    .chrome
                    .test_key(egui::Key::Num7, egui::Modifiers::CTRL);
                session.redraw()?;
                assert_eq!(session.selected, 6);
                session.redraw()?;
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("tabs-overflow.png"))?;
                }
                // The selected last tab and its trailing add button scroll into view together.
                chrome_click(session, LogicalPosition::new(672.0, 19.0))?;
                assert_eq!(session.tabs.len(), 8);
                for tab_count in [7, 6] {
                    chrome_click(session, LogicalPosition::new(638.0, 19.0))?;
                    assert_eq!(session.tabs.len(), tab_count);
                }
                chrome_click(session, LogicalPosition::new(40.0, 19.0))?;
                assert_eq!(session.active().state.borrow().id, first);
                // Close the other tabs from right to left, preserving the original tab.
                while session.tabs.len() > 1 {
                    let last = session.tabs.last().unwrap().state.borrow().id;
                    session.execute(Command::CloseTab(last));
                }
                session.execute(Command::Navigate(self.permissions.clone()));
                Phase::SecurityChecks
            }
            Phase::SecurityChecks if has_loaded(&self.permissions) => {
                let active = session.active();
                let state = active.state.borrow();
                match state.title.as_deref() {
                    Some("Browser API checks passed") => (),
                    Some("Checking browser APIs") | None => return Ok(()),
                    Some(title) => {
                        return Err(format!("unexpected security test result: {title}").into());
                    }
                }
                drop(state);
                let view = active.view.clone();
                view.delegate()
                    .notify_crashed(view, "test notification".into(), None);
                assert_eq!(active.state.borrow().load_state(), LoadState::Failed);
                session.execute(Command::Reload);
                assert_eq!(
                    session.active().state.borrow().load_state(),
                    LoadState::Loading
                );
                Phase::ReloadAfterCrash
            }
            Phase::ReloadAfterCrash if has_loaded(&self.permissions) => {
                session.execute(Command::Navigate(self.origins.clone()));
                Phase::OriginChecks
            }
            Phase::OriginChecks if has_loaded(&self.origins) => {
                let state = session.active().state();
                match state.title.as_deref() {
                    Some("Origin checks passed") => {
                        drop(state);
                        page_click(session, DevicePoint::new(25.0, 88.0));
                        Phase::FilePickerDismissed
                    }
                    Some("Checking origins") | None => return Ok(()),
                    Some(title) => {
                        return Err(format!("unexpected origin test result: {title}").into());
                    }
                }
            }
            Phase::FilePickerDismissed if session.dismissed_file_picker.get() => {
                assert!(
                    session
                        .profile
                        .borrow()
                        .history()
                        .iter()
                        .any(|page| page.url == self.second.as_str())
                );
                let expected_visits = session.profile.borrow().history().len();
                let mut private_visit = self.second.clone();
                private_visit.set_query(Some("history-paused"));
                session.execute(Command::Navigate(private_visit));
                Phase::HistoryRecordingPaused { expected_visits }
            }
            Phase::HistoryRecordingPaused { expected_visits }
                if session.active().state().url.ends_with("?history-paused")
                    && session.active().state().load_state() == LoadState::Idle =>
            {
                let history = session.profile.borrow();
                assert_eq!(history.history().len(), expected_visits);
                assert!(
                    history
                        .history()
                        .iter()
                        .all(|page| !page.url.ends_with("?history-paused"))
                );
                drop(history);
                let id = session.active().state().id;
                session.execute(Command::CloseTab(id));
                assert!(session.closed_tabs.is_empty());
                session.execute(Command::ClearHistory);
                assert!(!session.profile_error.get());
                assert!(session.profile.borrow().history().is_empty());
                assert!(session.closed_tabs.is_empty());
                session.open_tab(self.start.join("updates.html")?, None);
                Phase::Updates(content::Update::Initial)
            }
            Phase::Updates(ref mut update) => {
                if !update.advance(session, self.screenshot.as_deref(), &mut self.checks)? {
                    return Ok(());
                }
                let id = session.active().state().id;
                session.execute(Command::CloseTab(id));
                session.open_tab(self.start.join("content.html?vp9")?, None);
                Phase::Content(content::Probe::default())
            }
            Phase::Content(ref mut probe) => {
                if !probe.advance(session, self.screenshot.as_deref(), &mut self.checks)? {
                    return Ok(());
                }
                let first_clip = session.active().state().url.ends_with("?vp9");
                let id = session.active().state().id;
                session.execute(Command::CloseTab(id));
                if first_clip {
                    session.open_tab(self.start.join("content.html?mp4")?, None);
                    Phase::Content(content::Probe::default())
                } else if env::var_os("SAOLA_TEST_TLS_URL").is_some() {
                    Phase::OpenTlsFixture
                } else {
                    Phase::Done
                }
            }
            Phase::OpenTlsFixture if has_loaded(&blank_address()) => {
                let url = Url::parse(&env::var("SAOLA_TEST_TLS_URL")?)?;
                assert_eq!(url.scheme(), "https");
                assert_eq!(url.host_str(), Some("127.0.0.1"));
                session.execute(Command::Navigate(url.clone()));
                Phase::Https { url }
            }
            Phase::Https { ref url } if has_loaded(url) => {
                chrome_click(session, LogicalPosition::new(126.0, 59.0))?;
                assert!(session.chrome.test_site_information_open());
                Phase::InspectHttps {
                    url: url.clone(),
                    opened: Instant::now(),
                }
            }
            Phase::InspectHttps { ref url, opened }
                if self.screenshot.is_none() || opened.elapsed() >= Duration::from_millis(250) =>
            {
                if let Some(output) = &self.screenshot {
                    save_window(session, &output.with_extension("https.png"))?;
                }
                session
                    .chrome
                    .test_key(egui::Key::Escape, egui::Modifiers::NONE);
                session.redraw()?;
                let original = session.active().state().id;
                session.execute(Command::NewTab);
                Phase::HttpsInOtherTab {
                    url: url.clone(),
                    original,
                }
            }
            Phase::HttpsInOtherTab { ref url, original } if has_loaded(&blank_address()) => {
                session.execute(Command::SelectTab(original));
                assert_eq!(session.active().state().url, url.as_str());
                session.execute(Command::Navigate(self.start.clone()));
                Phase::HttpsCleared { url: url.clone() }
            }
            Phase::HttpsCleared { ref url } if has_loaded(&self.start) => {
                session.execute(Command::Back);
                Phase::HttpsRestored { url: url.clone() }
            }
            Phase::HttpsRestored { ref url } if has_loaded(url) => {
                let url = url.join("index.html")?;
                session.execute(Command::Navigate(url.clone()));
                Phase::FrameParent { url }
            }
            Phase::FrameParent { ref url } if has_loaded(url) => {
                let port: u16 = env::var("SAOLA_TEST_FRAME_PORT")?.parse()?;
                let frame = Url::parse(&format!("https://127.0.0.1:{port}/mixed-frame.html"))?;
                assert_ne!(frame.origin(), url.origin());
                let script = format!(
                    "const frame = document.createElement('iframe'); frame.onload = () => document.title = 'Frame loaded'; frame.src = '{frame}'; void document.body.append(frame);"
                );
                session.active().view.evaluate_javascript(&script, |_| {});
                Phase::FrameLoaded { frame }
            }
            Phase::FrameLoaded { ref frame }
                if session.active().state().title.as_deref() == Some("Frame loaded") =>
            {
                session.execute(Command::Navigate(frame.clone()));
                Phase::FrameAsDocument { url: frame.clone() }
            }
            Phase::FrameAsDocument { ref url } if has_loaded(url) => {
                assert_eq!(
                    session.active().state().title.as_deref(),
                    Some("HTTPS frame fixture")
                );
                Phase::Done
            }
            _ => return Ok(()),
        };
        session.pump_servo();
        Ok(())
    }
}

fn save_window(session: &mut Session, path: &std::path::Path) -> AppResult<()> {
    session.redraw()?;
    session.redraw()?;
    let size = session.surface.size();
    let bounds = DeviceIntRect::new(
        DeviceIntPoint::origin(),
        DeviceIntPoint::new(size.width as i32, size.height as i32),
    );
    session
        .surface
        .read_to_image(bounds)
        .ok_or("could not read native frame")?
        .save(path)?;
    Ok(())
}

fn read_page_pixel_ratio(view: &WebView, ratio: &Rc<Cell<Option<f64>>>) {
    let ratio = Rc::clone(ratio);
    view.evaluate_javascript("window.devicePixelRatio", move |result| {
        let value = match result {
            Ok(saola_engine::JSValue::Number(number)) => number,
            _ => f64::NAN,
        };
        ratio.set(Some(value));
    });
}

fn check_search_suggestions(
    session: &mut Session,
    screenshot: Option<&std::path::Path>,
) -> AppResult<()> {
    session
        .chrome
        .on_window_event(&session.window, &WindowEvent::Focused(true));
    chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
    session.chrome.test_text("rust");
    session.redraw()?;
    let stale = session.chrome.test_suggestion_generation();
    session.chrome.test_text(" web");
    session.redraw()?;
    let current = session.chrome.test_suggestion_generation();
    assert!(
        !session
            .chrome
            .receive_suggestions(stale, vec!["outdated result".into()])
    );
    assert!(session.chrome.receive_suggestions(
        current,
        vec!["rust web framework".into(), "rust web server".into()]
    ));
    for key in [egui::Key::ArrowDown, egui::Key::ArrowUp] {
        session.chrome.test_key(key, egui::Modifiers::NONE);
        session.redraw()?;
    }
    if let Some(output) = screenshot {
        save_window(session, &output.with_extension("suggestions.png"))?;
    }
    let url = submit_address(session)?;
    assert_eq!(url.as_str(), "https://duckduckgo.com/?q=rust+web+server");

    chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
    session.chrome.test_text("rust");
    session.redraw()?;
    let current = session.chrome.test_suggestion_generation();
    assert!(
        session
            .chrome
            .receive_suggestions(current, vec!["rust compiler".into()])
    );
    session.redraw()?;
    move_chrome_pointer(session, LogicalPosition::new(160.0, 98.0));
    session.redraw()?;
    chrome_pointer_button(session, ElementState::Pressed, MouseButton::Left);
    session.redraw()?;
    chrome_pointer_button(session, ElementState::Released, MouseButton::Left);
    let Some(Command::Navigate(url)) = session.chrome_frame().command else {
        return Err("Clicking the suggestion did not submit it".into());
    };
    assert_eq!(url.as_str(), "https://duckduckgo.com/?q=rust+compiler");

    chrome_click(session, LogicalPosition::new(260.0, 59.0))?;
    session.chrome.test_text("rust");
    session.redraw()?;
    let current = session.chrome.test_suggestion_generation();
    session
        .chrome
        .test_key(egui::Key::Escape, egui::Modifiers::NONE);
    session.redraw()?;
    assert!(
        !session
            .chrome
            .receive_suggestions(current, vec!["dismissed".into()])
    );
    session.chrome.reset_address();
    Ok(())
}

#[track_caller]
fn submit_address(session: &mut Session) -> AppResult<Url> {
    session
        .chrome
        .test_key(egui::Key::Enter, egui::Modifiers::NONE);
    match session.chrome_frame().command {
        Some(Command::Navigate(url)) => Ok(url),
        _ => Err(format!(
            "Enter did not submit the address field at test line {}",
            std::panic::Location::caller().line()
        )
        .into()),
    }
}

fn chrome_click(session: &mut Session, point: LogicalPosition<f64>) -> AppResult<()> {
    chrome_click_button(session, point, MouseButton::Left)
}

fn chrome_click_button(
    session: &mut Session,
    point: LogicalPosition<f64>,
    button: MouseButton,
) -> AppResult<()> {
    session.redraw()?;
    move_chrome_pointer(session, point);
    session.redraw()?;
    for state in [ElementState::Pressed, ElementState::Released] {
        chrome_pointer_button(session, state, button);
        session.redraw()?;
    }
    Ok(())
}

fn move_chrome_pointer(session: &mut Session, point: LogicalPosition<f64>) {
    let device_id = DeviceId::dummy();
    let position = point.to_physical(session.window.scale_factor());
    session.chrome.on_window_event(
        &session.window,
        &WindowEvent::CursorMoved {
            device_id,
            position,
        },
    );
}

fn chrome_pointer_button(session: &mut Session, state: ElementState, button: MouseButton) {
    session.chrome.on_window_event(
        &session.window,
        &WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button,
        },
    );
}

fn page_click(session: &mut Session, point: DevicePoint) {
    let view = &session.tabs[session.selected].view;
    let scale = view.hidpi_scale_factor().get();
    let position = session
        .input
        .window_position(DevicePoint::new(point.x * scale, point.y * scale));
    let device_id = DeviceId::dummy();
    session.input.window_event(
        view,
        &WindowEvent::CursorMoved {
            device_id,
            position,
        },
        false,
    );
    for state in [ElementState::Pressed, ElementState::Released] {
        session.input.window_event(
            view,
            &WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            },
            false,
        );
    }
}

impl ApplicationHandler<BrowserEvent> for NavigationProbe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.browser.resumed(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: BrowserEvent) {
        self.browser.user_event(event_loop, event);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.browser.window_event(event_loop, id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Winit can deliver another callback while exit is pending. Replaying
        // a phase that already changed settings can obscure the original error.
        if self.browser.result.is_err() {
            event_loop.exit();
            return;
        }
        let result = if Instant::now() >= self.deadline {
            Err(format!("native navigation did not finish phase {:?}", self.phase).into())
        } else {
            self.advance()
        };
        if let Err(error) = result {
            self.browser.result = Err(error);
            event_loop.exit();
        } else if matches!(self.phase, Phase::Done) {
            event_loop.exit();
        } else {
            self.browser.about_to_wait(event_loop);
            let deadline = match self.phase {
                Phase::InspectHttps { opened, .. } => {
                    self.deadline.min(opened + Duration::from_millis(250))
                }
                _ => self.deadline,
            };
            let deadline = self.checks.deadline().unwrap_or(deadline).min(deadline);
            let wake = match event_loop.control_flow() {
                ControlFlow::WaitUntil(time) => time.min(deadline),
                _ => deadline,
            };
            event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
        }
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.browser.exiting(event_loop);
    }
}
