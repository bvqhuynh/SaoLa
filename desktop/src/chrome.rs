use std::sync::Arc;
use std::time::Instant;

use egui::{Button, Color32, Frame, Id, Key, Layout, Modifiers, Panel, Rect, TextEdit, Visuals};
use egui_glow::EguiGlow;
use euclid::default::{Point2D, Rect as PixelRect, Size2D};
use saola_core::{LoadState, Tab, TabId};
use servo::{OffscreenRenderingContext, RenderingContext, WindowRenderingContext};
use url::Url;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Theme, Window};

use crate::address;
use crate::profile::{Profile, SavedPage};
use crate::window::{BrowserEvent, TabView};

pub enum Command {
    Navigate(Url),
    Back,
    Forward,
    Reload,
    NewTab,
    SelectTab(TabId),
    CloseTab(TabId),
    ToggleBookmark,
    ClearHistory,
}

pub struct ChromeOutput {
    pub page: Rect,
    pub command: Option<Command>,
    pub address_focused: bool,
}

pub struct ChromeState<'a> {
    pub active: &'a Tab,
    pub(crate) tabs: &'a [TabView],
    pub profile: &'a Profile,
    pub profile_error: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

pub struct Chrome {
    gui: EguiGlow,
    address: String,
    address_focused: bool,
    error: Option<address::AddressError>,
}

impl Chrome {
    pub fn new(
        event_loop: &ActiveEventLoop,
        window: &Window,
        surface: &WindowRenderingContext,
        proxy: EventLoopProxy<BrowserEvent>,
    ) -> Self {
        let gui = EguiGlow::new(
            event_loop,
            surface.glow_gl_api(),
            None,
            Some(window.scale_factor() as f32),
            true,
        );
        gui.egui_ctx.set_request_repaint_callback(move |request| {
            if let Some(deadline) = Instant::now().checked_add(request.delay) {
                let _ = proxy.send_event(BrowserEvent::RedrawAt(deadline));
            }
        });
        let mut visuals = if window.theme() == Some(Theme::Dark) {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.selection.bg_fill = if visuals.dark_mode {
            Color32::from_rgb(40, 106, 99)
        } else {
            Color32::from_rgb(178, 228, 217)
        };
        gui.egui_ctx.set_visuals(visuals);
        Self {
            gui,
            address: String::new(),
            address_focused: false,
            error: None,
        }
    }

    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let result = self.gui.on_window_event(window, event);
        if result.repaint {
            window.request_redraw();
        }
        result.consumed
    }

    pub fn reset_address(&mut self) {
        self.error = None;
        self.address_focused = false;
        self.gui
            .egui_ctx
            .memory_mut(|memory| memory.surrender_focus(Id::unique("address")));
    }

    pub fn frame(
        &mut self,
        window: &Window,
        surface: &OffscreenRenderingContext,
        state: ChromeState<'_>,
    ) -> ChromeOutput {
        let tab = state.active;
        if !self.address_focused && self.error.is_none() {
            self.address.clone_from(&tab.url);
        }
        let mut page = Rect::NOTHING;
        let mut command = None;
        let rendering = surface.render_to_parent_callback().map(Arc::new);
        let address_id = Id::unique("address");
        let address = &mut self.address;
        let address_focused = &mut self.address_focused;
        let error = &mut self.error;

        self.gui.run(window, |root| {
            let focus_address =
                root.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::L));
            let reload = root.input_mut(|input| {
                input.consume_key(Modifiers::COMMAND, Key::R)
                    || input.consume_key(Modifiers::NONE, Key::F5)
            });
            if reload {
                command = Some(Command::Reload);
            }
            if root.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::T)) {
                command = Some(Command::NewTab);
            }
            if root.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::W)) {
                command = Some(Command::CloseTab(tab.id));
            }
            tab_strip(root, &state, &mut command);
            Panel::top("navigation")
                .frame(
                    Frame::new()
                        .fill(root.visuals().window_fill)
                        .inner_margin(8.0),
                )
                .show(root, |ui| {
                    let mut submit = false;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add_enabled(state.can_go_back, Button::new("Back"))
                            .clicked()
                        {
                            command = Some(Command::Back);
                        }
                        if ui
                            .add_enabled(state.can_go_forward, Button::new("Forward"))
                            .clicked()
                        {
                            command = Some(Command::Forward);
                        }
                        if ui.button("Reload").clicked() {
                            command = Some(Command::Reload);
                        }
                        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                            submit = ui.button("Go").clicked();
                            let field = ui.add_sized(
                                [ui.available_width(), 25.0],
                                TextEdit::singleline(address)
                                    .id(address_id)
                                    .hint_text("Enter an address"),
                            );
                            if focus_address {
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
                            }
                            submit |= field.lost_focus()
                                && ui.input(|input| input.key_pressed(Key::Enter));
                            *address_focused = field.has_focus() || focus_address;
                        });
                    });

                    if submit {
                        match address::parse(address) {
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
                        ui.colored_label(ui.visuals().error_fg_color, invalid.to_string());
                    } else if state.profile_error {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            "Could not save profile data.",
                        );
                    } else {
                        match tab.load_state() {
                            LoadState::Loading => {
                                ui.label("Loading…");
                            }
                            LoadState::Stopped => {
                                ui.label("Navigation stopped.");
                            }
                            LoadState::Failed => {
                                ui.colored_label(
                                    ui.visuals().error_fg_color,
                                    "The page stopped responding.",
                                );
                            }
                            LoadState::Idle => (),
                        }
                    }
                });
            page = root.available_rect_before_wrap();
            if let Some(render) = rendering.as_ref() {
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
        });
        ChromeOutput {
            page,
            command,
            address_focused: self.address_focused,
        }
    }

    pub fn paint(&mut self, window: &Window) {
        self.gui.paint(window);
    }

    pub fn destroy(&mut self) {
        self.gui.destroy();
    }
}

fn tab_strip(root: &mut egui::Ui, state: &ChromeState<'_>, command: &mut Option<Command>) {
    Panel::top("tabs")
        .frame(
            Frame::new()
                .fill(root.visuals().panel_fill)
                .inner_margin(6.0),
        )
        .show(root, |ui| {
            ui.horizontal(|ui| {
                if ui.button("New tab").on_hover_text("Ctrl+T").clicked() {
                    *command = Some(Command::NewTab);
                }
                ui.menu_button("Library", |ui| library_menu(ui, state, command));
                egui::ScrollArea::horizontal()
                    .id_salt("tab-strip")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for view in state.tabs {
                                let tab = view.state();
                                let title = tab
                                    .title
                                    .as_deref()
                                    .filter(|title| !title.is_empty())
                                    .unwrap_or_else(|| {
                                        if tab.url == "about:blank" {
                                            "New tab"
                                        } else {
                                            tab.url.as_str()
                                        }
                                    });
                                let end = title
                                    .char_indices()
                                    .nth(28)
                                    .map_or(title.len(), |(offset, _)| offset);
                                ui.push_id(tab.id.0, |ui| {
                                    if ui
                                        .add(Button::selectable(
                                            tab.id == state.active.id,
                                            &title[..end],
                                        ))
                                        .on_hover_ui(|ui| {
                                            ui.label(title);
                                        })
                                        .clicked()
                                    {
                                        *command = Some(Command::SelectTab(tab.id));
                                    }
                                    if ui
                                        .small_button("Close")
                                        .on_hover_ui(|ui| {
                                            ui.label(format!("Close {title}"));
                                        })
                                        .clicked()
                                    {
                                        *command = Some(Command::CloseTab(tab.id));
                                    }
                                });
                            }
                        });
                    });
            });
        });
}

fn library_menu(ui: &mut egui::Ui, state: &ChromeState<'_>, command: &mut Option<Command>) {
    let profile = state.profile;
    ui.label(if profile.is_persistent() {
        "Saved profile"
    } else {
        "Temporary session"
    });
    let url = &state.active.url;
    let can_bookmark = Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
    let label = if profile.bookmarked(url) {
        "Remove bookmark"
    } else {
        "Bookmark this page"
    };
    if ui.add_enabled(can_bookmark, Button::new(label)).clicked() {
        *command = Some(Command::ToggleBookmark);
        ui.close();
    }
    ui.add_enabled_ui(!profile.history().is_empty(), |ui| {
        ui.menu_button("Clear history…", |ui| {
            ui.label("Remove all entries from this profile’s History list?");
            if ui.button("Clear history").clicked() {
                *command = Some(Command::ClearHistory);
                ui.close();
            }
        });
    });
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            library_section(ui, "Bookmarks", profile.bookmarks(), command);
            library_section(ui, "History", profile.history(), command);
        });
}

fn library_section(
    ui: &mut egui::Ui,
    heading: &str,
    pages: &[SavedPage],
    command: &mut Option<Command>,
) {
    ui.separator();
    ui.heading(heading);
    if pages.is_empty() {
        ui.label("None yet");
    }
    for page in pages {
        if ui.button(page.label()).on_hover_text(&page.url).clicked() {
            if let Ok(address) = address::parse(&page.url) {
                *command = Some(Command::Navigate(address));
            }
            ui.close();
        }
    }
}
