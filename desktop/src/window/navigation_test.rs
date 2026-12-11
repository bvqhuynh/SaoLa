use std::env;
use std::rc::Weak;

use saola_core::LoadState;
use servo::{DeviceIntPoint, DeviceIntRect, DevicePoint};
use winit::event::{DeviceId, ElementState, MouseButton};
use winit::platform::windows::EventLoopBuilderExtWindows;

use super::*;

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
        deadline: Instant::now() + Duration::from_secs(45),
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
    Ok(())
}

#[derive(Debug)]
enum Phase {
    Start,
    Resize {
        original_width: u32,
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
    VerifyNewTabs,
    SecurityChecks,
    ReloadAfterCrash,
    OriginChecks,
    FilePickerDismissed,
    Done,
}

struct NavigationProbe {
    browser: Browser,
    start: Url,
    second: Url,
    permissions: Url,
    origins: Url,
    phase: Phase,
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
                if let Some(output) = self.screenshot.take() {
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
                        .save(output)?;
                }
                let original_width = session.page_surface.size().width;
                let _ = session
                    .window
                    .request_inner_size(LogicalSize::new(700, 480));
                Phase::Resize { original_width }
            }
            Phase::Resize { original_width }
                if session.page_surface.size().width < original_width =>
            {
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
                session.execute(Command::ToggleBookmark);
                let previous = session.active().state.borrow().id;
                session.execute(Command::NewTab);
                Phase::NewTab { previous }
            }
            Phase::NewTab { previous } if has_loaded(&blank_address()) => {
                assert_eq!(session.tabs.len(), 2);
                let new_tab = session.active();
                let id = new_tab.state.borrow().id;
                assert_ne!(id, previous);
                let delegate = Rc::downgrade(&new_tab.view.delegate());
                session.execute(Command::SelectTab(previous));
                assert_eq!(session.active().state.borrow().id, previous);
                session.execute(Command::CloseTab(id));
                Phase::DropTab { previous, delegate }
            }
            Phase::DropTab {
                previous,
                ref delegate,
            } if delegate.upgrade().is_none() => {
                assert_eq!(session.tabs.len(), 1);
                assert_eq!(session.active().state.borrow().id, previous);
                assert!(has_loaded(&self.second));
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
                session.execute(Command::NewTab);
                Phase::VerifyNewTabs
            }
            Phase::VerifyNewTabs if has_loaded(&blank_address()) => {
                let active = session.active().state.borrow().id;
                let previous = session.tabs[0].state.borrow().id;
                assert_ne!(active, previous);
                session.execute(Command::CloseTab(active));
                assert_eq!(session.tabs.len(), 1);
                assert_eq!(session.active().state.borrow().id, previous);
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
                session.execute(Command::ClearHistory);
                assert!(!session.profile_error.get());
                assert!(session.profile.borrow().history().is_empty());
                Phase::Done
            }
            _ => return Ok(()),
        };
        session.servo.spin_event_loop();
        Ok(())
    }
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
            let wake = match event_loop.control_flow() {
                ControlFlow::WaitUntil(time) => time.min(self.deadline),
                _ => self.deadline,
            };
            event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
        }
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.browser.exiting(event_loop);
    }
}
