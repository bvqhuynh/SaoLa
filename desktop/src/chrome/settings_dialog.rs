use egui::{Align, Context, Id, Layout, Modal, RichText, ScrollArea, Ui};

use super::text::Text;
use crate::settings::{Language, Preferences, SearchEngine, SettingsIssue, ThemeMode};

pub(super) enum Action {
    None,
    Close,
    RetrySave,
}

pub(super) fn show(
    context: &Context,
    text: &Text,
    preferences: &mut Preferences,
    issue: Option<SettingsIssue>,
) -> Action {
    let modal = Modal::new(Id::unique("settings-dialog")).show(context, |ui| {
        ui.set_width(320.0);
        ui.heading(text.settings);
        ui.add_space(8.0);
        ScrollArea::vertical()
            .max_height((context.content_rect().height() - 100.0).max(50.0))
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                choices(
                    ui,
                    text.appearance,
                    &mut preferences.theme,
                    [
                        (ThemeMode::System, text.system),
                        (ThemeMode::Light, text.light),
                        (ThemeMode::Dark, text.dark),
                    ],
                );
                ui.add_space(12.0);
                choices(
                    ui,
                    text.language,
                    &mut preferences.language,
                    [
                        (Language::English, "English"),
                        (Language::Vietnamese, "Tiếng Việt"),
                    ],
                );
                ui.add_space(12.0);
                choices(
                    ui,
                    text.search_engine,
                    &mut preferences.search_engine,
                    [
                        (SearchEngine::DuckDuckGo, "DuckDuckGo"),
                        (SearchEngine::Google, "Google"),
                        (SearchEngine::Bing, "Bing"),
                    ],
                );
                ui.add_space(6.0);
                ui.checkbox(&mut preferences.search_suggestions, text.search_suggestions)
                    .on_hover_text(text.search_suggestions_help);
                ui.add_space(8.0);
                ui.checkbox(&mut preferences.record_history, text.record_history)
                    .on_hover_text(text.record_history_help);
                if let Some(issue) = issue {
                    ui.add_space(10.0);
                    let message = match issue {
                        SettingsIssue::Read => text.settings_read_error,
                        SettingsIssue::Save => text.settings_save_error,
                    };
                    ui.colored_label(ui.visuals().error_fg_color, message);
                }
            });
        ui.add_space(12.0);
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(text.close).clicked() {
                Action::Close
            } else if matches!(issue, Some(SettingsIssue::Save))
                && ui.button(text.retry_save).clicked()
            {
                Action::RetrySave
            } else {
                Action::None
            }
        })
        .inner
    });
    if modal.should_close() {
        Action::Close
    } else {
        modal.inner
    }
}

fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    selected: &mut T,
    choices: impl IntoIterator<Item = (T, &'static str)>,
) {
    ui.label(RichText::new(label).strong());
    ui.horizontal_wrapped(|ui| {
        for (value, label) in choices {
            ui.selectable_value(selected, value, label);
        }
    });
}
