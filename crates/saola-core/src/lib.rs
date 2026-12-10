#![forbid(unsafe_code)]

/// Engine-independent tab identity. Not a security boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub url: String,
}

impl Tab {
    pub fn new(id: TabId) -> Self {
        Self {
            id,
            url: "about:blank".into(),
        }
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
}
