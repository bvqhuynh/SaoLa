use std::cell::{Cell, Ref, RefCell};
use std::collections::VecDeque;
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use euclid::Scale;
use saola_core::{Tab, TabId};
use servo::{
    Cursor, EmbedderControl, EventLoopWaker, LoadStatus, NavigationRequest,
    OffscreenRenderingContext, Opts, PermissionRequest, RenderingContext, Servo, ServoBuilder,
    WebView, WebViewBuilder, WebViewDelegate, WindowRenderingContext,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorIcon, Window, WindowId};

use crate::address;
use crate::chrome::{Chrome, ChromeOutput, ChromeState, Command, PageZoom};
use crate::input::PageInput;
use crate::profile::{Profile, SavedPage};
use crate::settings::Settings;

#[cfg(all(test, target_os = "windows"))]
mod navigation_test;

type AppResult<T> = Result<T, Box<dyn Error>>;

pub fn run(url: Url, capture: Option<PathBuf>, profile: Profile) -> AppResult<()> {
    require_patched_sqlite()?;
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| "could not install the TLS crypto provider")?;
    let event_loop = EventLoop::with_user_event().build()?;
    let mut browser = Browser {
        proxy: event_loop.create_proxy(),
        initial_url: url,
        capture,
        profile: Some(profile),
        session: None,
        redraw_at: None,
        result: Ok(()),
    };
    event_loop.run_app(&mut browser)?;
    browser.result
}

fn require_patched_sqlite() -> AppResult<()> {
    if rusqlite::version_number() < 3_054_001 {
        return Err(format!(
            "SaoLa requires SQLite 3.54.1 or newer. Detected {}. Build with scripts/desktop.ps1.",
            rusqlite::version(),
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn linked_sqlite_meets_the_application_baseline() -> AppResult<()> {
    println!("Linked SQLite {}", rusqlite::version());
    require_patched_sqlite()
}

pub(crate) enum BrowserEvent {
    ServoWake,
    RedrawAt(Instant),
    TabClosed(TabId),
    SearchSuggestions { id: u64, entries: Vec<String> },
    CaptureFinished(Result<(), String>),
}

#[derive(Clone)]
struct ServoWaker(EventLoopProxy<BrowserEvent>);

impl EventLoopWaker for ServoWaker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        let _ = self.0.send_event(BrowserEvent::ServoWake);
    }
}

struct Browser {
    proxy: EventLoopProxy<BrowserEvent>,
    initial_url: Url,
    capture: Option<PathBuf>,
    profile: Option<Profile>,
    session: Option<Session>,
    redraw_at: Option<Instant>,
    result: AppResult<()>,
}

impl ApplicationHandler<BrowserEvent> for Browser {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some(profile) = self.profile.take() else {
            return;
        };
        match Session::open(
            event_loop,
            self.proxy.clone(),
            self.initial_url.clone(),
            self.capture.take(),
            profile,
        ) {
            Ok(session) => self.session = Some(session),
            Err(error) => {
                self.result = Err(error);
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: BrowserEvent) {
        match event {
            BrowserEvent::ServoWake => {
                if let Some(session) = &self.session {
                    session.pump_servo();
                }
            }
            BrowserEvent::RedrawAt(deadline) => {
                self.redraw_at = Some(
                    self.redraw_at
                        .map_or(deadline, |current| current.min(deadline)),
                );
            }
            BrowserEvent::TabClosed(id) => {
                if let Some(session) = &mut self.session {
                    session.execute(Command::CloseTab(id));
                }
            }
            BrowserEvent::SearchSuggestions { id, entries } => {
                if let Some(session) = &mut self.session
                    && session.chrome.receive_suggestions(id, entries)
                {
                    session.window.request_redraw();
                }
            }
            BrowserEvent::CaptureFinished(result) => {
                self.result = result.map_err(Into::into);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| session.window.id() == id)
        else {
            return;
        };
        let consumed = session.chrome.on_window_event(&session.window, &event);
        session
            .input
            .window_event(&session.tabs[session.selected].view, &event, consumed);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                session.surface.resize(size);
                session.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                for tab in &session.tabs {
                    tab.view
                        .set_hidpi_scale_factor(Scale::new(scale_factor as f32));
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = session.redraw() {
                    self.result = Err(error);
                    event_loop.exit();
                }
            }
            _ => (),
        }
        session.pump_servo();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(session) = &self.session else { return };
        let now = Instant::now();
        if self.redraw_at.is_some_and(|deadline| deadline <= now) {
            session.window.request_redraw();
            self.redraw_at = None;
        }
        let next = match (self.redraw_at, session.active().view.animating()) {
            (Some(deadline), true) => Some(deadline.min(now + Duration::from_millis(16))),
            (None, true) => Some(now + Duration::from_millis(16)),
            (deadline, false) => deadline,
        };
        self.redraw_at = next;
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.session.take();
    }
}

struct Session {
    tabs: Vec<TabView>,
    closed_tabs: VecDeque<ClosedTab>,
    servo: Servo,
    page_surface: Rc<OffscreenRenderingContext>,
    surface: Rc<WindowRenderingContext>,
    window: Rc<Window>,
    chrome: Chrome,
    input: PageInput,
    selected: usize,
    next_tab_id: u64,
    active_id: Rc<Cell<TabId>>,
    profile: Rc<RefCell<Profile>>,
    profile_error: Rc<Cell<bool>>,
    #[cfg(all(test, target_os = "windows"))]
    dismissed_file_picker: Rc<Cell<bool>>,
    proxy: EventLoopProxy<BrowserEvent>,
}

const MAX_CLOSED_TABS: usize = 16;

struct ClosedTab {
    url: Url,
    index: usize,
    zoom: f32,
}

pub(crate) struct TabView {
    view: WebView,
    state: Rc<RefCell<Tab>>,
}

impl TabView {
    pub(crate) fn state(&self) -> Ref<'_, Tab> {
        self.state.borrow()
    }

    fn web_address(&self) -> Option<Url> {
        address::web_address(&self.state().url)
    }
}

impl Session {
    fn open(
        event_loop: &ActiveEventLoop,
        proxy: EventLoopProxy<BrowserEvent>,
        url: Url,
        capture: Option<PathBuf>,
        mut profile: Profile,
    ) -> AppResult<Self> {
        let window = Rc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("SaoLa")
                    .with_inner_size(LogicalSize::new(1024, 700))
                    .with_min_inner_size(LogicalSize::new(420, 240)),
            )?,
        );
        let surface = Rc::new(
            WindowRenderingContext::new(
                event_loop.display_handle()?,
                window.window_handle()?,
                window.inner_size(),
            )
            .map_err(|error| format!("could not create the rendering context: {error:?}"))?,
        );
        surface
            .make_current()
            .map_err(|error| format!("could not activate the rendering context: {error:?}"))?;
        let builder = ServoBuilder::default()
            .opts(Opts {
                hard_fail: false,
                #[cfg(all(test, target_os = "windows"))]
                certificate_path: std::env::var("SAOLA_TEST_TLS_ROOT").ok(),
                storage_directory: profile.storage_directory(),
                cache_directory: profile.cache_directory(),
                ..Opts::default()
            })
            .event_loop_waker(Box::new(ServoWaker(proxy.clone())));
        // Expose a fixture-only API so the browser test can reach the permission delegate.
        #[cfg(all(test, target_os = "windows"))]
        let builder = builder.preferences(servo::Preferences {
            dom_geolocation_enabled: true,
            dom_geolocation_test_position_enabled: true,
            ..servo::Preferences::default()
        });
        let servo = builder.build();
        servo.setup_logging();

        let page_surface = Rc::new(surface.offscreen_context(window.inner_size()));
        let settings = Settings::open(profile.settings_path());
        profile.set_record_history(settings.preferences().record_history);
        let chrome = Chrome::new(event_loop, &window, &surface, proxy.clone(), settings);
        let mut session = Self {
            tabs: Vec::new(),
            closed_tabs: VecDeque::new(),
            servo,
            page_surface,
            surface,
            window,
            chrome,
            input: PageInput::default(),
            selected: 0,
            next_tab_id: 1,
            active_id: Rc::new(Cell::new(TabId(1))),
            profile: Rc::new(RefCell::new(profile)),
            profile_error: Rc::new(Cell::new(false)),
            #[cfg(all(test, target_os = "windows"))]
            dismissed_file_picker: Rc::new(Cell::new(false)),
            proxy,
        };
        let focus_initial_address = url.as_str() == "about:blank" && capture.is_none();
        session.open_tab(url, capture);
        if focus_initial_address {
            session.chrome.focus_address();
        }
        Ok(session)
    }

    fn pump_servo(&self) {
        // A blocked request can change the open site popup without a new page frame.
        let view = &self.active().view;
        let blocked = view.blocked_mixed_content();
        self.servo.spin_event_loop();
        if blocked != view.blocked_mixed_content() {
            self.window.request_redraw();
        }
    }

    fn redraw(&mut self) -> AppResult<()> {
        self.surface
            .make_current()
            .map_err(|error| format!("could not activate the rendering context: {error:?}"))?;
        self.tabs[self.selected].view.paint();
        let frame = self.chrome_frame();
        if self.profile.borrow().records_history() != frame.record_history {
            self.profile
                .borrow_mut()
                .set_record_history(frame.record_history);
            if !frame.record_history {
                self.closed_tabs.clear();
            }
        }
        let view = &self.tabs[self.selected].view;
        self.surface.prepare_for_rendering();
        self.chrome.paint(&self.window);
        self.surface.present();

        let size = self
            .input
            .set_viewport(frame.page, self.window.scale_factor());
        if self.page_surface.size() != size {
            view.resize(size);
        }
        view.set_focused(self.window.has_focus() && !frame.keyboard_in_chrome);
        if let Some(command) = frame.command {
            self.execute(command);
        }
        Ok(())
    }

    fn chrome_frame(&mut self) -> ChromeOutput {
        let active = &self.tabs[self.selected];
        self.chrome.frame(
            &self.window,
            &self.page_surface,
            ChromeState {
                active: &active.state(),
                tabs: &self.tabs,
                profile: &self.profile.borrow(),
                profile_error: self.profile_error.get(),
                can_go_back: active.view.can_go_back(),
                can_go_forward: active.view.can_go_forward(),
                can_reopen_tab: !self.closed_tabs.is_empty(),
                certificate_sha256: active.view.document_certificate_sha256(),
                blocked_mixed_content: active.view.blocked_mixed_content(),
                page_zoom: PageZoom::percent(active.view.page_zoom()),
            },
        )
    }

    fn execute(&mut self, command: Command) {
        let active = self.active();
        match command {
            Command::Navigate(address) => {
                active.state.borrow_mut().request(address.to_string());
                active.view.load(address);
            }
            Command::Back if active.view.can_go_back() => {
                active.state.borrow_mut().start_load();
                active.view.go_back(1);
            }
            Command::Forward if active.view.can_go_forward() => {
                active.state.borrow_mut().start_load();
                active.view.go_forward(1);
            }
            Command::Reload => {
                active.state.borrow_mut().start_load();
                active.view.reload();
            }
            Command::NewTab => {
                self.open_tab(blank_address(), None);
                self.chrome.focus_address();
            }
            Command::DuplicateTab(id) => {
                if let Some(index) = self.index_of(id)
                    && let Some(url) = self.tabs[index].web_address()
                {
                    let zoom = self.tabs[index].view.page_zoom();
                    self.open_tab_at(index + 1, url, None);
                    self.active().view.set_page_zoom(zoom);
                }
            }
            Command::ReopenClosedTab => {
                if let Some(closed) = self.closed_tabs.pop_back() {
                    self.open_tab_at(closed.index.min(self.tabs.len()), closed.url, None);
                    self.active().view.set_page_zoom(closed.zoom);
                }
            }
            Command::SelectTab(id) => {
                if let Some(index) = self.index_of(id) {
                    self.select_tab(index);
                }
            }
            Command::CycleTab { backward } if self.tabs.len() > 1 => {
                let index = if backward {
                    self.selected.checked_sub(1).unwrap_or(self.tabs.len() - 1)
                } else {
                    (self.selected + 1) % self.tabs.len()
                };
                self.select_tab(index);
            }
            Command::CloseTab(id) => self.close_tab(id),
            Command::ChangePageZoom(zoom) => {
                let current = PageZoom::percent(active.view.page_zoom());
                active
                    .view
                    .set_page_zoom(f32::from(zoom.target(current)) / 100.0);
            }
            Command::ToggleBookmark => {
                if let Some(page) = saved_page(&active.view) {
                    self.profile_error
                        .set(self.profile.borrow_mut().toggle_bookmark(page).is_err());
                }
            }
            Command::ClearHistory => {
                let result = self.profile.borrow_mut().clear_history();
                self.profile_error.set(result.is_err());
                if result.is_ok() {
                    self.closed_tabs.clear();
                }
            }
            Command::RemoveHistoryEntry(url) => {
                let result = self.profile.borrow_mut().remove_history_entry(&url);
                self.profile_error.set(result.is_err());
                if result.is_ok() {
                    self.closed_tabs.retain(|tab| tab.url.as_str() != url);
                }
            }
            _ => (),
        }
        self.window.request_redraw();
    }

    fn active(&self) -> &TabView {
        &self.tabs[self.selected]
    }

    fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.state.borrow().id == id)
    }

    fn open_tab(&mut self, url: Url, capture: Option<PathBuf>) {
        self.open_tab_at(self.tabs.len(), url, capture);
    }

    fn open_tab_at(&mut self, index: usize, url: Url, capture: Option<PathBuf>) {
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let state = Rc::new(RefCell::new(Tab::new(id)));
        state.borrow_mut().request(url.to_string());
        let view = WebViewBuilder::new(&self.servo, self.page_surface.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(self.window.scale_factor() as f32))
            .delegate(Rc::new(PageDelegate {
                id,
                active_id: self.active_id.clone(),
                window: self.window.clone(),
                proxy: self.proxy.clone(),
                capture: RefCell::new(capture),
                tab: state.clone(),
                profile: self.profile.clone(),
                profile_error: self.profile_error.clone(),
                #[cfg(all(test, target_os = "windows"))]
                dismissed_file_picker: self.dismissed_file_picker.clone(),
            }))
            .build();
        if !self.tabs.is_empty() && index <= self.selected {
            self.selected += 1;
        }
        self.tabs.insert(index, TabView { view, state });
        self.select_tab(index);
    }

    fn select_tab(&mut self, index: usize) {
        if self.selected != index {
            self.active().view.set_focused(false);
            self.active().view.hide();
            self.selected = index;
        }
        self.show_active();
    }

    fn show_active(&mut self) {
        let tab = self.active();
        self.active_id.set(tab.state.borrow().id);
        tab.view.show();
        tab.view.set_focused(self.window.has_focus());
        self.chrome.reset_address();
        self.input.reset_pointer();
        self.window.request_redraw();
    }

    fn close_tab(&mut self, id: TabId) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let tab = &self.tabs[index];
        if self.profile.borrow().records_history()
            && let Some(url) = tab.web_address()
        {
            if self.closed_tabs.len() == MAX_CLOSED_TABS {
                self.closed_tabs.pop_front();
            }
            self.closed_tabs.push_back(ClosedTab {
                url,
                index,
                zoom: tab.view.page_zoom(),
            });
        }
        if self.tabs.len() == 1 {
            self.open_tab(blank_address(), None);
        }
        let was_selected = index == self.selected;
        self.tabs.remove(index);
        if was_selected {
            self.selected = index.min(self.tabs.len() - 1);
            self.show_active();
        } else if index < self.selected {
            self.selected -= 1;
        }
    }
}

fn blank_address() -> Url {
    Url::parse("about:blank").expect("about:blank is a valid URL")
}

fn saved_page(view: &WebView) -> Option<SavedPage> {
    let url = view.url()?;
    if !address::is_web_address(&url) {
        return None;
    }
    Some(SavedPage {
        url: url.to_string(),
        title: view.page_title(),
    })
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.surface.make_current().is_ok() {
            self.chrome.destroy();
        }
    }
}

struct PageDelegate {
    id: TabId,
    active_id: Rc<Cell<TabId>>,
    window: Rc<Window>,
    proxy: EventLoopProxy<BrowserEvent>,
    capture: RefCell<Option<PathBuf>>,
    tab: Rc<RefCell<Tab>>,
    profile: Rc<RefCell<Profile>>,
    profile_error: Rc<Cell<bool>>,
    #[cfg(all(test, target_os = "windows"))]
    dismissed_file_picker: Rc<Cell<bool>>,
}

impl WebViewDelegate for PageDelegate {
    fn notify_new_frame_ready(&self, _: WebView) {
        if self.id == self.active_id.get() {
            self.window.request_redraw();
        }
    }

    fn notify_url_changed(&self, _: WebView, address: Url) {
        self.tab.borrow_mut().commit(address.to_string());
        self.window.request_redraw();
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        self.tab.borrow_mut().title = title;
        self.window.request_redraw();
    }

    fn notify_closed(&self, _: WebView) {
        let _ = self.proxy.send_event(BrowserEvent::TabClosed(self.id));
    }

    fn notify_traversal_complete(&self, _: WebView, _: servo::TraversalId) {
        self.tab.borrow_mut().finish_load();
        self.window.request_redraw();
    }

    fn notify_cursor_changed(&self, _: WebView, cursor: Cursor) {
        if self.id != self.active_id.get() {
            return;
        }
        self.window.set_cursor(match cursor {
            Cursor::Pointer => CursorIcon::Pointer,
            Cursor::Text => CursorIcon::Text,
            Cursor::Crosshair => CursorIcon::Crosshair,
            Cursor::Wait => CursorIcon::Wait,
            Cursor::NotAllowed => CursorIcon::NotAllowed,
            _ => CursorIcon::Default,
        });
    }

    fn notify_crashed(&self, _: WebView, _: String, _: Option<String>) {
        self.tab.borrow_mut().fail_load();
        self.window.request_redraw();
    }

    fn notify_load_status_changed(&self, view: WebView, status: LoadStatus) {
        match status {
            LoadStatus::Started => self.tab.borrow_mut().start_load(),
            LoadStatus::Complete => self.tab.borrow_mut().finish_load(),
            LoadStatus::Stopped => {
                self.tab.borrow_mut().stop_load();
                if self.capture.borrow_mut().take().is_some() {
                    let _ = self.proxy.send_event(BrowserEvent::CaptureFinished(Err(
                        "Navigation stopped before a page could be captured.".into(),
                    )));
                }
            }
            LoadStatus::HeadParsed => (),
        }
        self.window.request_redraw();
        if status != LoadStatus::Complete {
            return;
        }
        let record_history = self.profile.borrow().records_history();
        if record_history && let Some(page) = saved_page(&view) {
            self.profile_error
                .set(self.profile.borrow_mut().visit(page).is_err());
        }
        if let Some(path) = self.capture.borrow_mut().take() {
            let proxy = self.proxy.clone();
            view.take_screenshot(None, move |image| {
                let result = image
                    .map_err(|error| format!("Servo capture failed: {error:?}"))
                    .and_then(|image| image.save(&path).map_err(|error| error.to_string()));
                let _ = proxy.send_event(BrowserEvent::CaptureFinished(result));
            });
        }
    }

    fn request_navigation(&self, _: WebView, request: NavigationRequest) {
        if address::allows_page_navigation(&request.url) {
            request.allow();
        } else {
            request.deny();
        }
    }

    fn request_permission(&self, _: WebView, request: PermissionRequest) {
        request.deny();
    }

    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        if let EmbedderControl::FilePicker(picker) = control {
            picker.dismiss();
            #[cfg(all(test, target_os = "windows"))]
            self.dismissed_file_picker.set(true);
        }
    }
}
