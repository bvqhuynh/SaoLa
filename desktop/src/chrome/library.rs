use egui::{
    Align, Button, Frame, Id, Layout, Margin, Modal, Panel, RichText, ScrollArea, TextEdit, Ui,
    vec2,
};

use super::text::Text;
use super::{Command, Icon, icons};
use crate::address;
use crate::profile::{Profile, SavedPage};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LibrarySection {
    #[default]
    Bookmarks,
    History,
}

#[derive(Default)]
pub(super) struct Library {
    open: bool,
    section: LibrarySection,
    query: String,
    confirm_clear: bool,
}

impl Library {
    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn visible_section(&self) -> Option<LibrarySection> {
        self.open.then_some(self.section)
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn confirming_clear(&self) -> bool {
        self.confirm_clear
    }

    pub(super) fn toggle(&mut self) {
        self.open = !self.open;
    }

    pub(super) fn open(&mut self, section: LibrarySection) {
        self.open = true;
        if self.section != section {
            self.query.clear();
            self.section = section;
        }
    }

    pub(super) fn show(
        &mut self,
        root: &mut Ui,
        profile: &Profile,
        command: &mut Option<Command>,
        text: &Text,
    ) {
        if !self.open {
            return;
        }
        let width = (root.available_width() * 0.38).clamp(184.0, 304.0);
        Panel::right("library")
            .resizable(false)
            .exact_size(width)
            .frame(
                Frame::new()
                    .fill(root.visuals().window_fill)
                    .inner_margin(Margin::same(12)),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(text.library);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icons::button(ui, Icon::Close, text.close_library, true, false).clicked()
                        {
                            self.open = false;
                        }
                    });
                });
                ui.weak(if profile.is_persistent() {
                    text.saved_profile
                } else {
                    text.temporary_session
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    for (section, label) in [
                        (LibrarySection::Bookmarks, text.bookmarks),
                        (LibrarySection::History, text.history),
                    ] {
                        if ui
                            .add(
                                Button::selectable(self.section == section, label)
                                    .min_size(vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.open(section);
                        }
                    }
                });
                ui.add_space(6.0);
                let pages = match self.section {
                    LibrarySection::Bookmarks => profile.bookmarks(),
                    LibrarySection::History => profile.history(),
                };
                if !pages.is_empty() {
                    ui.add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text(text.filter_pages)
                            .desired_width(f32::INFINITY),
                    );
                }
                if self.section == LibrarySection::History && !pages.is_empty() {
                    ui.add_space(4.0);
                    if ui.button(text.clear_history_action).clicked() {
                        self.confirm_clear = true;
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                let query = self.query.trim().to_lowercase();
                ScrollArea::vertical()
                    .id_salt(self.section == LibrarySection::History)
                    .show(ui, |ui| {
                        if pages.is_empty() {
                            ui.add_space(8.0);
                            ui.weak(match self.section {
                                LibrarySection::Bookmarks => text.empty_bookmarks,
                                LibrarySection::History => text.empty_history,
                            });
                            return;
                        }
                        let mut found = false;
                        for page in pages.iter().filter(|page| page.matches_query(&query)) {
                            found = true;
                            if let Some(action) = page_row(ui, page, self.section, text) {
                                *command = Some(action);
                            }
                        }
                        if !found {
                            ui.weak(text.no_matches);
                        }
                    });
            });

        if self.confirm_clear {
            let modal = Modal::new(Id::unique("confirm-clear-history")).show(root.ctx(), |ui| {
                ui.set_width(280.0);
                ui.heading(text.clear_history_title);
                ui.label(text.clear_history_prompt);
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let clear = ui
                        .button(
                            RichText::new(text.clear_history).color(ui.visuals().error_fg_color),
                        )
                        .clicked();
                    let cancel = ui.button(text.cancel).clicked();
                    (clear, cancel)
                })
                .inner
            });
            let (clear, cancel) = modal.inner;
            if clear {
                self.query.clear();
                *command = Some(Command::ClearHistory);
            }
            if clear || cancel || modal.should_close() {
                self.confirm_clear = false;
            }
        }
    }
}

fn page_row(
    ui: &mut Ui,
    page: &SavedPage,
    section: LibrarySection,
    text: &Text,
) -> Option<Command> {
    let size = vec2(ui.available_width(), 29.0);
    ui.push_id(&page.url, |ui| {
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            if section == LibrarySection::History
                && icons::button(ui, Icon::Close, text.remove_history_entry, true, false).clicked()
            {
                return Some(Command::RemoveHistoryEntry(page.url.clone()));
            }
            let open = Button::new((page.label(), egui::Atom::grow()))
                .truncate()
                .frame_when_inactive(false);
            if ui
                .add_sized(vec2(ui.available_width(), size.y), open)
                .on_hover_text(&page.url)
                .clicked()
            {
                return address::parse(&page.url).ok().map(Command::Navigate);
            }
            None
        })
        .inner
    })
    .inner
}
