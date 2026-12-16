use egui::{Align, Button, Key, Layout, Modifiers, Popup, Response, Ui, vec2};
use tokio::sync::watch;
use url::Url;
use winit::event_loop::EventLoopProxy;

use super::{LibrarySection, Text};
use crate::address;
use crate::profile::Profile;
use crate::settings::SearchEngine;
use crate::suggestions::{self, MAX_RESULTS, Request};
use crate::window::BrowserEvent;

#[derive(Clone)]
pub(super) enum Suggestion {
    Search(String),
    Page {
        label: String,
        url: Url,
        section: LibrarySection,
    },
}

impl Suggestion {
    pub(super) fn destination(&self, engine: SearchEngine) -> Url {
        match self {
            Self::Search(query) => address::search_url(query, engine),
            Self::Page { url, .. } => url.clone(),
        }
    }
}

pub(super) struct SuggestionList {
    proxy: EventLoopProxy<BrowserEvent>,
    worker: Option<watch::Sender<Option<Request>>>,
    generation: u64,
    pending_request: bool,
    entries: Vec<Suggestion>,
    selected: Option<usize>,
}

impl SuggestionList {
    pub(super) fn new(proxy: EventLoopProxy<BrowserEvent>) -> Self {
        Self {
            proxy,
            worker: None,
            generation: 0,
            pending_request: false,
            entries: Vec::new(),
            selected: None,
        }
    }

    pub(super) fn clear(&mut self) {
        if self.pending_request
            && let Some(worker) = &self.worker
        {
            let _ = worker.send(None);
        }
        self.pending_request = false;
        self.entries.clear();
        self.selected = None;
    }

    pub(super) fn update(
        &mut self,
        address: &str,
        profile: &Profile,
        engine: Option<SearchEngine>,
    ) {
        self.clear();
        self.entries = local_suggestions(address, profile);
        self.generation = self.generation.wrapping_add(1);
        if self.entries.len() < MAX_RESULTS
            && let Some(request) =
                engine.and_then(|engine| Request::new(self.generation, address, engine))
        {
            self.pending_request = true;
            if !cfg!(test) {
                let worker = self
                    .worker
                    .get_or_insert_with(|| suggestions::start(self.proxy.clone()));
                let _ = worker.send(Some(request));
            }
        }
    }

    pub(super) fn receive(&mut self, id: u64, entries: Vec<String>) -> bool {
        if !self.pending_request || id != self.generation {
            return false;
        }
        self.pending_request = false;
        let remaining = MAX_RESULTS - self.entries.len();
        self.entries
            .extend(entries.into_iter().take(remaining).map(Suggestion::Search));
        true
    }

    pub(super) fn keyboard(&mut self, ui: &Ui) -> Option<Suggestion> {
        if !self.pending_request && self.entries.is_empty() {
            return None;
        }
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                self.clear();
                return None;
            }
            let count = self.entries.len();
            if count == 0 {
                return None;
            }
            if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                self.selected = Some(self.selected.map_or(0, |selected| (selected + 1) % count));
            }
            if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                self.selected = Some(
                    self.selected
                        .map_or(count - 1, |selected| (selected + count - 1) % count),
                );
            }
            if let Some(selected) = self.selected
                && input.consume_key(Modifiers::NONE, Key::Enter)
            {
                return self.entries.get(selected).cloned();
            }
            None
        })
    }

    pub(super) fn popup(&self, field: &Response, text: &Text) -> Option<Suggestion> {
        if self.entries.is_empty() || !(field.has_focus() || field.lost_focus()) {
            return None;
        }
        Popup::from_response(field)
            .layout(Layout::top_down_justified(Align::Min))
            .gap(4.0)
            .width(field.rect.width())
            .show(|ui| {
                let margin =
                    ui.spacing().menu_margin.sum().x + 2.0 * ui.visuals().window_stroke().width;
                ui.set_min_width((field.rect.width() - margin).max(0.0));
                ui.spacing_mut().item_spacing.y = 2.0;
                for (index, entry) in self.entries.iter().enumerate() {
                    let (label, source, tooltip) = match entry {
                        Suggestion::Search(query) => (query.as_str(), None, query.as_str()),
                        Suggestion::Page {
                            label,
                            url,
                            section,
                        } => {
                            let source = match section {
                                LibrarySection::Bookmarks => text.bookmarks,
                                LibrarySection::History => text.history,
                            };
                            (label.as_str(), Some(source), url.as_str())
                        }
                    };
                    let selected = self.selected == Some(index);
                    let button = match source {
                        Some(source) => Button::selectable(selected, label).shortcut_text(source),
                        None => Button::selectable(selected, (label, egui::Atom::grow())),
                    };
                    if ui
                        .add(button.truncate().min_size(vec2(0.0, 26.0)))
                        .on_hover_text(tooltip)
                        .clicked()
                    {
                        return Some(entry.clone());
                    }
                }
                None
            })
            .and_then(|response| response.inner)
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn test_generation(&self) -> Option<u64> {
        self.pending_request.then_some(self.generation)
    }
}

fn local_suggestions(address: &str, profile: &Profile) -> Vec<Suggestion> {
    let query = address.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let bookmarks = profile
        .bookmarks()
        .iter()
        .rev()
        .map(|page| (page, LibrarySection::Bookmarks));
    let history = profile
        .history()
        .iter()
        .map(|page| (page, LibrarySection::History));
    let mut entries = Vec::new();
    for (page, section) in bookmarks
        .chain(history)
        .filter(|(page, _)| page.matches_query(&query))
    {
        let Ok(url) = Url::parse(&page.url) else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https")
            || !address::is_address(&url)
            || entries.iter().any(
                |entry| matches!(entry, Suggestion::Page { url: existing, .. } if *existing == url),
            )
        {
            continue;
        }
        let label = match (
            page.title.as_deref().filter(|title| !title.is_empty()),
            url.host_str(),
        ) {
            (Some(title), Some(host)) => format!("{title} · {host}"),
            _ => url.as_str().to_owned(),
        };
        entries.push(Suggestion::Page {
            label,
            url,
            section,
        });
        if entries.len() == MAX_RESULTS {
            break;
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::SavedPage;

    #[test]
    fn profile_matches_titles_and_urls_with_bookmarks_first() -> std::io::Result<()> {
        let mut profile = Profile::open(None)?;
        let bookmark = SavedPage {
            url: "https://example.com/guide".into(),
            title: Some("Fixture guide".into()),
        };
        profile.toggle_bookmark(bookmark.clone())?;
        profile.visit(bookmark)?;
        profile.visit(SavedPage {
            url: "https://example.com/fixture".into(),
            title: None,
        })?;
        profile.visit(SavedPage {
            url: "javascript:fixture".into(),
            title: None,
        })?;
        profile.visit(SavedPage {
            url: "https://user:fixture@example.com/".into(),
            title: None,
        })?;

        let entries = local_suggestions(" FIXTURE ", &profile);
        let [
            Suggestion::Page {
                section: LibrarySection::Bookmarks,
                url: bookmark,
                ..
            },
            Suggestion::Page {
                section: LibrarySection::History,
                url: visit,
                ..
            },
        ] = entries.as_slice()
        else {
            panic!("Expected one bookmark and one matching visit");
        };
        assert_eq!(bookmark.path(), "/guide");
        assert_eq!(visit.path(), "/fixture");
        assert!(local_suggestions("  ", &profile).is_empty());
        Ok(())
    }
}
