#![forbid(unsafe_code)]

/// Engine-independent tab identity. Not a security boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    /// The address reported as committed by the engine.
    pub url: String,
    pub title: Option<String>,
    requested_url: Option<String>,
    load_state: LoadState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadState {
    Idle,
    Loading,
    Stopped,
    Failed,
}

impl Tab {
    pub fn new(id: TabId) -> Self {
        Self {
            id,
            url: "about:blank".into(),
            title: None,
            requested_url: None,
            load_state: LoadState::Idle,
        }
    }

    pub fn request(&mut self, url: String) {
        self.requested_url = Some(url);
        self.start_load();
    }

    pub fn requested_url(&self) -> Option<&str> {
        self.requested_url.as_deref()
    }

    pub fn commit(&mut self, url: String) {
        self.url = url;
    }

    pub fn load_state(&self) -> LoadState {
        self.load_state
    }

    pub fn start_load(&mut self) {
        self.load_state = LoadState::Loading;
    }

    pub fn finish_load(&mut self) {
        self.requested_url = None;
        if self.load_state != LoadState::Failed {
            self.load_state = LoadState::Idle;
        }
    }

    pub fn fail_load(&mut self) {
        self.requested_url = None;
        self.load_state = LoadState::Failed;
    }

    pub fn stop_load(&mut self) {
        self.requested_url = None;
        self.load_state = LoadState::Stopped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tab_is_blank() {
        let tab = Tab::new(TabId(1));
        assert_eq!(tab.url, "about:blank");
        assert_eq!(tab.id, TabId(1));
    }

    #[test]
    fn request_preserves_the_committed_address_until_the_engine_commits() {
        let mut tab = Tab::new(TabId(1));
        tab.request("https://example.com/start".into());
        assert_eq!(tab.url, "about:blank");
        assert_eq!(tab.requested_url(), Some("https://example.com/start"));
        assert_eq!(tab.load_state(), LoadState::Loading);

        tab.commit("https://example.org/redirect".into());
        tab.finish_load();
        assert_eq!(tab.url, "https://example.org/redirect");
        assert_eq!(tab.requested_url(), None);
        assert_eq!(tab.load_state(), LoadState::Idle);
    }

    #[test]
    fn stopped_navigation_keeps_the_current_page() {
        let mut tab = Tab::new(TabId(1));
        tab.commit("https://example.com/current".into());
        tab.request("https://example.com/attachment".into());
        tab.stop_load();

        assert_eq!(tab.url, "https://example.com/current");
        assert_eq!(tab.requested_url(), None);
        assert_eq!(tab.load_state(), LoadState::Stopped);
    }
}
