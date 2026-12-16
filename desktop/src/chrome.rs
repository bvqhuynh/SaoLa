use std::sync::Arc;
use std::time::Instant;

use egui::{
    Align, Button, Color32, Frame, Id, Key, KeyboardShortcut, Layout, Margin, Modifiers, Panel,
    Rect, RichText, Stroke, TextEdit, Visuals, vec2,
};
use egui_glow::EguiGlow;
use euclid::default::{Point2D, Rect as PixelRect, Size2D};
use saola_core::{LoadState, Tab, TabId};
use servo::{OffscreenRenderingContext, RenderingContext, WindowRenderingContext};
use url::Url;
use winit::event::{Ime, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Theme, Window};

use crate::address;
use crate::profile::Profile;
use crate::settings::{Settings, SettingsIssue, ThemeMode};
use crate::window::{BrowserEvent, TabView};

mod icons;
mod library;
mod page_zoom;
mod settings_dialog;
mod suggestion_list;
mod text;

use icons::Icon;
use library::Library;
pub(crate) use library::LibrarySection;
pub(crate) use page_zoom::PageZoom;
use suggestion_list::SuggestionList;
use text::Text;

const NEW_TAB_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::T);
const REOPEN_TAB_SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::T);
const HISTORY_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::H);
const SITE_INFORMATION: &str = "site-information";

pub enum Command {
    Navigate(Url),
    Back,
    Forward,
    Reload,
    NewTab,
    DuplicateTab(TabId),
    ReopenClosedTab,
    SelectTab(TabId),
    CycleTab { backward: bool },
    CloseTab(TabId),
    ChangePageZoom(PageZoom),
    ToggleBookmark,
    ClearHistory,
    RemoveHistoryEntry(String),
}

pub struct ChromeOutput {
    pub page: Rect,
    pub command: Option<Command>,
    pub keyboard_in_chrome: bool,
    pub record_history: bool,
}

pub struct ChromeState<'a> {
    pub active: &'a Tab,
    pub(crate) tabs: &'a [TabView],
    pub profile: &'a Profile,
    pub profile_error: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub can_reopen_tab: bool,
    pub certificate_sha256: Option<[u8; 32]>,
    pub blocked_mixed_content: bool,
    pub page_zoom: u16,
}

pub struct Chrome {
    gui: EguiGlow,
    address: String,
    address_focused: bool,
    address_composing: bool,
    suggestions: SuggestionList,
    focus_address_next: bool,
    error: Option<address::AddressError>,
    library: Library,
    about_open: bool,
    settings: Settings,
    settings_open: bool,
    system_theme: Theme,
    visible_tab: Option<TabId>,
}

impl Chrome {
    pub fn new(
        event_loop: &ActiveEventLoop,
        window: &Window,
        surface: &WindowRenderingContext,
        proxy: EventLoopProxy<BrowserEvent>,
        settings: Settings,
    ) -> Self {
        let gui = EguiGlow::new(
            event_loop,
            surface.glow_gl_api(),
            None,
            Some(window.scale_factor() as f32),
            true,
        );
        let suggestions = SuggestionList::new(proxy.clone());
        gui.egui_ctx
            .options_mut(|options| options.zoom_with_keyboard = false);
        gui.egui_ctx.set_request_repaint_callback(move |request| {
            if let Some(deadline) = Instant::now().checked_add(request.delay) {
                let _ = proxy.send_event(BrowserEvent::RedrawAt(deadline));
            }
        });
        for (theme, dark) in [(egui::Theme::Light, false), (egui::Theme::Dark, true)] {
            gui.egui_ctx.set_visuals_of(theme, chrome_visuals(dark));
        }
        let system_theme = window.theme().unwrap_or(Theme::Light);
        set_theme(&gui.egui_ctx, settings.preferences().theme, system_theme);
        text::configure_fonts(&gui.egui_ctx, settings.preferences().language);
        Self {
            gui,
            address: String::new(),
            address_focused: false,
            address_composing: false,
            suggestions,
            focus_address_next: false,
            error: None,
            library: Library::default(),
            about_open: false,
            settings,
            settings_open: false,
            system_theme,
            visible_tab: None,
        }
    }

    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::ThemeChanged(theme) => {
                self.system_theme = *theme;
                set_theme(
                    &self.gui.egui_ctx,
                    self.settings.preferences().theme,
                    *theme,
                );
                window.request_redraw();
            }
            WindowEvent::Resized(_) => self.visible_tab = None,
            WindowEvent::Ime(Ime::Preedit(text, _)) if self.address_focused => {
                self.address_composing = !text.is_empty();
                self.suggestions.clear();
            }
            WindowEvent::Ime(Ime::Commit(_) | Ime::Disabled) => self.address_composing = false,
            WindowEvent::Focused(false) => {
                self.address_composing = false;
                self.suggestions.clear();
            }
            _ => (),
        }
        let result = self.gui.on_window_event(window, event);
        if result.repaint {
            window.request_redraw();
        }
        result.consumed || self.about_open || self.settings_open || self.library.confirming_clear()
    }

    pub fn focus_address(&mut self) {
        self.focus_address_next = true;
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_shortcut(&mut self, key: Key) {
        self.test_key(key, Modifiers::COMMAND);
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.gui
                .egui_winit
                .egui_input_mut()
                .events
                .push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
        }
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_text(&mut self, text: &str) {
        self.gui
            .egui_winit
            .egui_input_mut()
            .events
            .push(egui::Event::Text(text.to_owned()));
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_capture_clipboard(&self) -> std::sync::mpsc::Receiver<String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.gui.egui_ctx.on_end_pass(
            "capture clipboard",
            Arc::new(move |context| {
                context.output_mut(|output| {
                    output.commands.retain(|command| {
                        if let egui::OutputCommand::CopyText(text) = command {
                            let _ = sender.send(text.clone());
                            return false;
                        }
                        true
                    });
                });
            }),
        );
        receiver
    }

    #[cfg(all(test, target_os = "windows"))]
    #[track_caller]
    pub(crate) fn test_suggestion_generation(&self) -> u64 {
        self.suggestions.test_generation().unwrap_or_else(|| {
            panic!(
                "No suggestion request for {:?}, focused={}, composing={}",
                self.address, self.address_focused, self.address_composing
            )
        })
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_has_suggestion_request(&self) -> bool {
        self.suggestions.test_generation().is_some()
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_library_section(&self) -> Option<LibrarySection> {
        self.library.visible_section()
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_settings_open(&self) -> bool {
        self.settings_open
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_site_information_open(&self) -> bool {
        egui::Popup::is_id_open(&self.gui.egui_ctx, Id::unique(SITE_INFORMATION))
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn test_preferences(&self) -> (crate::settings::Preferences, egui::Theme) {
        (self.settings.preferences(), self.gui.egui_ctx.theme())
    }

    pub fn reset_address(&mut self) {
        self.error = None;
        self.address_focused = false;
        self.address_composing = false;
        self.suggestions.clear();
        self.gui
            .egui_ctx
            .memory_mut(|memory| memory.surrender_focus(Id::unique("address")));
    }

    pub(crate) fn receive_suggestions(&mut self, id: u64, entries: Vec<String>) -> bool {
        self.suggestions.receive(id, entries)
    }

    pub fn frame(
        &mut self,
        window: &Window,
        surface: &OffscreenRenderingContext,
        state: ChromeState<'_>,
    ) -> ChromeOutput {
        let tab = state.active;
        if !self.address_focused && self.error.is_none() {
            if tab.url == "about:blank" {
                self.address.clear();
            } else {
                self.address.clone_from(&tab.url);
            }
        }
        let reveal_tab = self.visible_tab.replace(tab.id) != Some(tab.id);
        let web_address = address::web_address(&tab.url);
        if reveal_tab || web_address.is_none() {
            egui::Popup::close_id(&self.gui.egui_ctx, Id::unique(SITE_INFORMATION));
        }
        let mut page = Rect::NOTHING;
        let mut command = None;
        let rendering = surface.render_to_parent_callback().map(Arc::new);
        let address_id = Id::unique("address");
        let address = &mut self.address;
        let address_focused = &mut self.address_focused;
        let address_composing = &mut self.address_composing;
        let suggestions = &mut self.suggestions;
        let error = &mut self.error;
        let library = &mut self.library;
        let about_open = &mut self.about_open;
        let settings_open = &mut self.settings_open;
        let settings_issue = self.settings.issue();
        let preferences = self.settings.preferences();
        let mut next_preferences = preferences;
        let mut retry_save = false;
        let text = text::strings(preferences.language);
        let mut focus_requested = std::mem::take(&mut self.focus_address_next);
        let can_bookmark = web_address.is_some();
        let bookmarked = can_bookmark && state.profile.bookmarked(&tab.url);

        self.gui.run(window, |root| {
            if !*about_open && !*settings_open && !library.confirming_clear() {
                root.input_mut(|input| {
                    focus_requested |= input.consume_key(Modifiers::COMMAND, Key::L);
                    if input.consume_shortcut(&HISTORY_SHORTCUT) {
                        library.open(LibrarySection::History);
                    }
                    if can_bookmark && input.consume_key(Modifiers::COMMAND, Key::D) {
                        command = Some(Command::ToggleBookmark);
                    }
                    if input.consume_key(Modifiers::COMMAND, Key::R)
                        || input.consume_key(Modifiers::NONE, Key::F5)
                    {
                        command = Some(Command::Reload);
                    }
                    if input.consume_shortcut(&REOPEN_TAB_SHORTCUT) {
                        command = Some(Command::ReopenClosedTab);
                    } else if input.consume_shortcut(&NEW_TAB_SHORTCUT) {
                        command = Some(Command::NewTab);
                    }
                    if input.consume_key(Modifiers::COMMAND, Key::W) {
                        command = Some(Command::CloseTab(tab.id));
                    }
                    if !input.modifiers.alt {
                        if input.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) {
                            command = Some(Command::CycleTab { backward: true });
                        } else if input.consume_key(Modifiers::CTRL, Key::Tab) {
                            command = Some(Command::CycleTab { backward: false });
                        }
                        if let Some(zoom) = page_zoom::shortcut(input) {
                            command = Some(Command::ChangePageZoom(zoom));
                        }
                    }
                    if let Some(index) = numbered_tab_shortcut(input)
                        && let Some(view) = state.tabs.get(index)
                    {
                        let id = view.state().id;
                        if id != tab.id {
                            command = Some(Command::SelectTab(id));
                        }
                    }
                    if input.consume_key(Modifiers::ALT, Key::ArrowLeft) && state.can_go_back {
                        command = Some(Command::Back);
                    }
                    if input.consume_key(Modifiers::ALT, Key::ArrowRight) && state.can_go_forward {
                        command = Some(Command::Forward);
                    }
                });
            }
            tab_strip(root, &state, reveal_tab, &mut command, text);
            Panel::top("navigation")
                .frame(
                    Frame::new()
                        .fill(root.visuals().window_fill)
                        .inner_margin(Margin::symmetric(9, 6)),
                )
                .show(root, |ui| {
                    let mut submit = false;
                    let mut chosen_suggestion = None;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icons::button(ui, Icon::Back, text.back, state.can_go_back, false)
                            .clicked()
                        {
                            command = Some(Command::Back);
                        }
                        if icons::button(
                            ui,
                            Icon::Forward,
                            text.forward,
                            state.can_go_forward,
                            false,
                        )
                        .clicked()
                        {
                            command = Some(Command::Forward);
                        }
                        if icons::button(ui, Icon::Reload, text.reload, true, false).clicked() {
                            command = Some(Command::Reload);
                        }
                        ui.add_space(3.0);
                        if let Some(address) = &web_address {
                            site_information(ui, address, &state, text);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let menu = icons::button(ui, Icon::Menu, text.menu, true, false);
                            egui::Popup::menu(&menu)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    let shortcut = ui.ctx().format_shortcut(&NEW_TAB_SHORTCUT);
                                    if ui
                                        .add(Button::new(text.new_tab).shortcut_text(shortcut))
                                        .clicked()
                                    {
                                        command = Some(Command::NewTab);
                                        ui.close();
                                    }
                                    let shortcut = ui.ctx().format_shortcut(&REOPEN_TAB_SHORTCUT);
                                    if ui
                                        .add_enabled(
                                            state.can_reopen_tab,
                                            Button::new(text.reopen_closed_tab)
                                                .shortcut_text(shortcut),
                                        )
                                        .clicked()
                                    {
                                        command = Some(Command::ReopenClosedTab);
                                        ui.close();
                                    }
                                    let shortcut = ui.ctx().format_shortcut(&HISTORY_SHORTCUT);
                                    if ui
                                        .add(Button::new(text.history).shortcut_text(shortcut))
                                        .clicked()
                                    {
                                        library.open(LibrarySection::History);
                                        ui.close();
                                    }
                                    if ui.button(text.bookmarks).clicked() {
                                        library.open(LibrarySection::Bookmarks);
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button(text.settings).clicked() {
                                        *settings_open = true;
                                        ui.close();
                                    }
                                    if ui.button(text.about).clicked() {
                                        *about_open = true;
                                        ui.close();
                                    }
                                    ui.separator();
                                    if let Some(zoom) = page_zoom::menu(ui, state.page_zoom, text) {
                                        command = Some(Command::ChangePageZoom(zoom));
                                    }
                                });
                            if ui
                                .add(
                                    Button::selectable(library.is_open(), text.library)
                                        .min_size(vec2(54.0, 28.0)),
                                )
                                .on_hover_text(text.library_tooltip)
                                .clicked()
                            {
                                library.toggle();
                            }
                            let bookmark_label = if bookmarked {
                                text.remove_bookmark
                            } else {
                                text.add_bookmark
                            };
                            if icons::button(
                                ui,
                                Icon::Bookmark,
                                bookmark_label,
                                can_bookmark,
                                bookmarked,
                            )
                            .clicked()
                            {
                                command = Some(Command::ToggleBookmark);
                            }
                            submit = ui
                                .add(Button::new(text.go).min_size(vec2(38.0, 28.0)))
                                .clicked();
                            if focus_requested || *settings_open || *about_open {
                                suggestions.clear();
                            }
                            if ui.memory(|memory| memory.has_focus(address_id)) {
                                chosen_suggestion = suggestions.keyboard(ui);
                            }
                            let field = ui.add_sized(
                                [ui.available_width(), 28.0],
                                TextEdit::singleline(address)
                                    .id(address_id)
                                    .hint_text(text.address_hint),
                            );
                            field.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::TextInput,
                                    true,
                                    text.address_field,
                                )
                            });
                            if focus_requested {
                                field.request_focus();
                                if let Some(mut state) = TextEdit::load_state(ui.ctx(), address_id)
                                {
                                    use egui::text::{CCursor, CCursorRange};
                                    state.cursor.set_char_range(Some(CCursorRange::two(
                                        CCursor::new(0),
                                        CCursor::new(address.chars().count()),
                                    )));
                                    state.store(ui.ctx(), address_id);
                                }
                            }
                            if field.changed() {
                                *error = None;
                                if !*address_composing {
                                    suggestions.update(
                                        address,
                                        state.profile,
                                        preferences
                                            .search_suggestions
                                            .then_some(preferences.search_engine),
                                    );
                                }
                                chosen_suggestion = None;
                            }
                            chosen_suggestion =
                                suggestions.popup(&field, text).or(chosen_suggestion.take());
                            submit |= field.lost_focus()
                                && ui.input(|input| input.key_pressed(Key::Enter));
                            *address_focused = field.has_focus() || focus_requested;
                            if !*address_focused {
                                *address_composing = false;
                                suggestions.clear();
                            }
                        });
                    });

                    if submit || chosen_suggestion.is_some() {
                        suggestions.clear();
                        let engine = preferences.search_engine;
                        let target = match chosen_suggestion {
                            Some(suggestion) => Ok(suggestion.destination(engine)),
                            None => address::resolve_input(address, engine),
                        };
                        match target {
                            Ok(url) => {
                                ui.memory_mut(|memory| memory.surrender_focus(address_id));
                                *address_focused = false;
                                *error = None;
                                command = Some(Command::Navigate(url));
                            }
                            Err(invalid) => *error = Some(invalid),
                        }
                    }
                    if let Some(invalid) = error.as_ref() {
                        let message = match invalid {
                            address::AddressError::Invalid => text.invalid_address,
                            address::AddressError::Unsupported => text.unsupported_address,
                        };
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    } else if state.profile_error {
                        ui.colored_label(ui.visuals().error_fg_color, text.profile_error);
                    } else {
                        match tab.load_state() {
                            LoadState::Stopped => {
                                ui.label(text.stopped);
                            }
                            LoadState::Failed => {
                                ui.colored_label(ui.visuals().error_fg_color, text.page_failed);
                            }
                            LoadState::Idle | LoadState::Loading => (),
                        }
                    }
                    if !*settings_open && matches!(settings_issue, Some(SettingsIssue::Save)) {
                        let label = egui::RichText::new(text.unsaved_settings)
                            .color(ui.visuals().error_fg_color);
                        if ui.button(label).clicked() {
                            *settings_open = true;
                        }
                    }
                    let (line, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 2.0), egui::Sense::hover());
                    if tab.load_state() == LoadState::Loading {
                        ui.painter()
                            .rect_filled(line, 1.0, ui.visuals().selection.stroke.color);
                    }
                });
            library.show(root, state.profile, &mut command, text);
            page = root.available_rect_before_wrap();
            if tab.url == "about:blank" && tab.requested_url().is_none() {
                new_tab_page(root, page, library, &mut focus_requested, text);
            } else if let Some(render) = rendering.as_ref() {
                // The Servo callback takes physical coordinates measured from the bottom.
                root.painter().add(egui::PaintCallback {
                    rect: page,
                    callback: Arc::new(egui_glow::CallbackFn::new({
                        let render = Arc::clone(render);
                        move |info, painter| {
                            let rect = info.viewport_in_pixels();
                            render(
                                painter.gl(),
                                PixelRect::new(
                                    Point2D::new(rect.left_px, rect.from_bottom_px),
                                    Size2D::new(rect.width_px, rect.height_px),
                                ),
                            );
                        }
                    })),
                });
            }
            if *about_open {
                *about_open = !about_dialog(root.ctx(), text);
            }
            if *settings_open {
                match settings_dialog::show(root.ctx(), text, &mut next_preferences, settings_issue)
                {
                    settings_dialog::Action::None => (),
                    settings_dialog::Action::Close => *settings_open = false,
                    settings_dialog::Action::RetrySave => retry_save = true,
                }
            }
        });
        if next_preferences != preferences || retry_save {
            if next_preferences.search_suggestions != preferences.search_suggestions {
                self.suggestions.clear();
            }
            self.settings.update(next_preferences);
            if next_preferences.theme != preferences.theme {
                set_theme(
                    &self.gui.egui_ctx,
                    next_preferences.theme,
                    self.system_theme,
                );
            }
            if next_preferences.language != preferences.language {
                text::configure_fonts(&self.gui.egui_ctx, next_preferences.language);
            }
            window.request_redraw();
        }
        self.focus_address_next = focus_requested && !self.address_focused;
        ChromeOutput {
            page,
            command,
            record_history: next_preferences.record_history,
            keyboard_in_chrome: self.address_focused
                || self.about_open
                || self.settings_open
                || self.library.confirming_clear()
                || self.gui.egui_ctx.egui_wants_keyboard_input(),
        }
    }

    pub fn paint(&mut self, window: &Window) {
        self.gui.paint(window);
    }

    pub fn destroy(&mut self) {
        self.gui.destroy();
    }
}

fn site_information(ui: &mut egui::Ui, address: &Url, state: &ChromeState<'_>, text: &Text) {
    let (protocol, description) = if address.scheme() == "https" {
        ("HTTPS", text.https_description)
    } else {
        ("HTTP", text.http_description)
    };
    let button = ui
        .add(Button::new(RichText::new(protocol).size(10.5).strong()).frame_when_inactive(false))
        .on_hover_text(text.site_information);
    egui::Popup::menu(&button)
        .id(Id::unique(SITE_INFORMATION))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let width = (ui.ctx().content_rect().width() - 32.0).clamp(32.0, 260.0);
            ui.set_width(width);
            ui.heading(text.site_information);
            ui.label(RichText::new(address.origin().ascii_serialization()).strong())
                .on_hover_text(address.as_str());
            ui.label(description);
            if state.blocked_mixed_content {
                ui.colored_label(ui.visuals().warn_fg_color, text.blocked_mixed_content);
            }
            if address.scheme() == "https" {
                ui.separator();
                ui.strong(text.certificate_fingerprint);
                if let Some(digest) = state.certificate_sha256 {
                    use std::fmt::Write;
                    let mut fingerprint = String::with_capacity(64);
                    for byte in digest {
                        write!(fingerprint, "{byte:02X}").unwrap();
                    }
                    ui.add(
                        egui::Label::new(RichText::new(fingerprint).monospace())
                            .wrap()
                            .selectable(true),
                    );
                } else {
                    ui.weak(text.certificate_unavailable);
                }
            }
            ui.separator();
            ui.label(text.site_permissions);
        });
}

fn numbered_tab_shortcut(input: &mut egui::InputState) -> Option<usize> {
    const KEYS: [Key; 9] = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];

    let mut selected = None;
    input.events.retain(|event| {
        if let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
            && modifiers.matches_exact(Modifiers::CTRL)
            && !modifiers.mac_cmd
            && let Some(index) = KEYS.iter().position(|digit| digit == key)
        {
            selected = Some(index);
            false
        } else {
            true
        }
    });
    selected
}

fn tab_strip(
    root: &mut egui::Ui,
    state: &ChromeState<'_>,
    reveal_tab: bool,
    command: &mut Option<Command>,
    text: &Text,
) {
    const TAB_GAP: f32 = 4.0;
    const MIN_TAB_WIDTH: f32 = 104.0;
    const MAX_TAB_WIDTH: f32 = 162.0;

    Panel::top("tabs")
        .frame(
            Frame::new()
                .fill(root.visuals().panel_fill)
                .inner_margin(Margin::symmetric(9, 5)),
        )
        .show(root, |ui| {
            let tab_count = state.tabs.len().max(1) as f32;
            let tab_width = ((ui.available_width() - icons::BUTTON_WIDTH) / tab_count - TAB_GAP)
                .floor()
                .clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH);
            egui::ScrollArea::horizontal()
                .id_salt("tab-strip")
                .animated(false)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TAB_GAP;
                        let mut selected_rect = None;
                        let mut last_rect = Rect::NOTHING;
                        for view in state.tabs {
                            let tab = view.state();
                            let selected = tab.id == state.active.id;
                            last_rect = ui
                                .push_id(tab.id.0, |ui| {
                                    show_tab(ui, &tab, tab_width, selected, command, text)
                                })
                                .inner;
                            if selected {
                                selected_rect = Some(last_rect);
                            }
                        }
                        let add = icons::button(ui, Icon::Add, text.new_tab_tooltip, true, false);
                        if add.clicked() {
                            *command = Some(Command::NewTab);
                        }
                        if reveal_tab && let Some(selected) = selected_rect {
                            if selected == last_rect {
                                ui.scroll_to_rect(selected.union(add.rect), Some(Align::Max));
                            } else {
                                ui.scroll_to_rect(selected, Some(Align::Center));
                            }
                        }
                    });
                });
        });
}

fn tab_title<'a>(tab: &'a Tab, text: &Text) -> &'a str {
    if tab.url == "about:blank" {
        text.new_tab
    } else {
        tab.title
            .as_deref()
            .filter(|title| !title.is_empty())
            .unwrap_or(&tab.url)
    }
}

fn show_tab(
    ui: &mut egui::Ui,
    tab: &Tab,
    width: f32,
    selected: bool,
    command: &mut Option<Command>,
    text: &Text,
) -> Rect {
    const TRAILING_PADDING: i8 = 4;

    let title = tab_title(tab, text);
    let fill = if selected {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().window_fill
    };
    let response = Frame::new()
        .fill(fill)
        .corner_radius(6)
        .inner_margin(Margin {
            right: TRAILING_PADDING,
            ..Margin::ZERO
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let label = ui
                .add_sized(
                    vec2(
                        width - icons::BUTTON_WIDTH - f32::from(TRAILING_PADDING),
                        28.0,
                    ),
                    Button::selectable(selected, (title, egui::Atom::grow()))
                        .truncate()
                        .fill(Color32::TRANSPARENT)
                        .frame_when_inactive(false),
                )
                .on_hover_text(title);
            let close = icons::button(ui, Icon::Close, text.close_tab, true, false);
            if close.clicked() || label.middle_clicked() || close.middle_clicked() {
                *command = Some(Command::CloseTab(tab.id));
            } else if label.clicked() {
                *command = Some(Command::SelectTab(tab.id));
            }
        })
        .response;
    response.container_context_menu(|ui| {
        let address = address::web_address(&tab.url);
        if ui
            .add_enabled(address.is_some(), Button::new(text.duplicate_tab))
            .clicked()
        {
            *command = Some(Command::DuplicateTab(tab.id));
            ui.close();
        }
        if ui
            .add_enabled(address.is_some(), Button::new(text.copy_tab_address))
            .clicked()
            && let Some(address) = address
        {
            ui.ctx().copy_text(address.into());
            ui.close();
        }
        ui.separator();
        if ui.button(text.close_tab).clicked() {
            *command = Some(Command::CloseTab(tab.id));
            ui.close();
        }
    });
    response.rect
}

fn new_tab_page(
    root: &mut egui::Ui,
    page: Rect,
    library: &mut Library,
    focus_address: &mut bool,
    text: &Text,
) {
    root.painter()
        .rect_filled(page, 0.0, root.visuals().window_fill);
    root.scope_builder(
        egui::UiBuilder::new()
            .max_rect(page)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.set_clip_rect(page);
            ui.add_space((page.height() * 0.30).clamp(20.0, 152.0));
            ui.label(RichText::new("SaoLa").size(38.0).strong());
            ui.add_space(10.0);
            if ui
                .button(text.address_hint)
                .on_hover_text("Ctrl+L")
                .clicked()
            {
                *focus_address = true;
            }
            ui.add_space(8.0);
            let (shortcuts, _) = ui.allocate_exact_size(vec2(150.0, 28.0), egui::Sense::hover());
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(shortcuts)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    if ui.button(text.bookmarks).clicked() {
                        library.open(LibrarySection::Bookmarks);
                    }
                    if ui.button(text.history).clicked() {
                        library.open(LibrarySection::History);
                    }
                },
            );
        },
    );
}

fn about_dialog(context: &egui::Context, text: &Text) -> bool {
    let modal = egui::Modal::new(Id::unique("about-saola")).show(context, |ui| {
        ui.set_width(260.0);
        ui.heading(text.about);
        ui.add_space(6.0);
        ui.label(format!("{} {}", text.version, env!("CARGO_PKG_VERSION")));
        let revision = include_str!("../../servo-revision.txt").trim();
        ui.label(format!("Servo {}", &revision[..12]))
            .on_hover_text(revision);
        ui.add_space(16.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.button(text.close).clicked()
        })
        .inner
    });
    modal.inner || modal.should_close()
}

fn set_theme(context: &egui::Context, mode: ThemeMode, system: Theme) {
    context.set_theme(match mode {
        ThemeMode::System if system == Theme::Dark => egui::Theme::Dark,
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light | ThemeMode::System => egui::Theme::Light,
    });
}

fn chrome_visuals(dark: bool) -> Visuals {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let (toolbar, tabs, field, ink, outline, selected, accent) = if dark {
        (
            (30, 37, 39),
            (22, 29, 31),
            (19, 25, 27),
            (228, 237, 236),
            (65, 78, 80),
            (36, 77, 69),
            (124, 219, 196),
        )
    } else {
        (
            (250, 252, 251),
            (230, 237, 235),
            (242, 246, 245),
            (27, 42, 42),
            (184, 198, 194),
            (207, 231, 223),
            (30, 106, 90),
        )
    };
    let color = |(r, g, b)| Color32::from_rgb(r, g, b);
    visuals.window_fill = color(toolbar);
    visuals.panel_fill = color(tabs);
    visuals.extreme_bg_color = color(field);
    visuals.override_text_color = Some(color(ink));
    visuals.window_stroke = Stroke::new(1.0, color(outline));
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(outline));
    visuals.widgets.inactive.fg_stroke.color = color(ink);
    visuals.widgets.inactive.weak_bg_fill = color(tabs);
    visuals.widgets.hovered.weak_bg_fill = color(selected);
    visuals.widgets.hovered.bg_stroke.color = color(outline);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, color(accent));
    visuals.widgets.active.weak_bg_fill = color(selected);
    visuals.selection.bg_fill = color(selected);
    visuals.selection.stroke = Stroke::new(1.5, color(accent));
    visuals
}
