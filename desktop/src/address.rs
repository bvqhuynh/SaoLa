use std::fmt;

use url::{ParseError, Url};

use crate::settings::SearchEngine;

#[derive(Debug)]
pub enum AddressError {
    Invalid,
    Unsupported,
}

impl fmt::Display for AddressError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Invalid => "Enter a valid web address.",
            Self::Unsupported => "Use an HTTP or HTTPS address without embedded credentials.",
        })
    }
}

impl std::error::Error for AddressError {}

pub fn is_address(url: &Url) -> bool {
    url.as_str() == "about:blank" || is_web_address(url)
}

pub fn is_web_address(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn web_address(text: &str) -> Option<Url> {
    Url::parse(text).ok().filter(is_web_address)
}

pub fn allows_page_navigation(url: &Url) -> bool {
    is_address(url) || matches!(url.scheme(), "data" | "blob") || url.as_str() == "about:srcdoc"
}

pub fn parse(text: &str) -> Result<Url, AddressError> {
    let text = text.trim();
    if text.is_empty()
        || text.starts_with(['/', '\\', '?', '#'])
        || text.chars().any(char::is_whitespace)
    {
        return Err(AddressError::Invalid);
    }
    let parsed = match Url::parse(text) {
        Ok(url) if is_address(&url) => return Ok(url),
        Ok(_) if !scheme_is_host_and_port(text) => return Err(AddressError::Unsupported),
        Ok(_) | Err(ParseError::RelativeUrlWithoutBase) => Url::parse(&format!("https://{text}")),
        Err(error) => Err(error),
    }
    .map_err(|_| AddressError::Invalid)?;
    is_address(&parsed)
        .then_some(parsed)
        .ok_or(AddressError::Unsupported)
}

pub fn resolve_input(text: &str, engine: SearchEngine) -> Result<Url, AddressError> {
    match search_terms(text) {
        Some(query) => Ok(search_url(query, engine)),
        None => parse(text),
    }
}

pub fn search_terms(text: &str) -> Option<&str> {
    let text = text.trim();
    let first = text.split_whitespace().next().unwrap_or_default();
    let looks_like_address = text.is_empty()
        || first.starts_with(['/', '\\', '?', '#', '['])
        || first.contains("://")
        || Url::parse(first).is_ok()
        || text == first
            && (first.eq_ignore_ascii_case("localhost")
                || first.contains(['.', '/', '\\', ':', '@']));
    (!looks_like_address).then_some(text)
}

pub fn search_url(text: &str, engine: SearchEngine) -> Url {
    let mut url = Url::parse(engine.endpoint()).expect("search engine endpoints are valid URLs");
    url.query_pairs_mut().append_pair("q", text);
    url
}

fn scheme_is_host_and_port(text: &str) -> bool {
    text.split_once(':').is_some_and(|(host, rest)| {
        (host == "localhost" || host.contains('.'))
            && rest.split(['/', '?', '#']).next().is_some_and(|port| {
                !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_web_addresses_and_defaults_bare_hosts_to_https() {
        for (input, expected) in [
            (" about:blank ", "about:blank"),
            ("example.com/path", "https://example.com/path"),
            ("localhost:8080/path", "https://localhost:8080/path"),
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080/"),
        ] {
            assert_eq!(parse(input).unwrap().as_str(), expected);
        }
    }

    #[test]
    fn rejects_external_schemes_credentials_and_incomplete_input() {
        for input in [
            "javascript:alert(1)",
            "file:///secret",
            "custom://open",
            "https://account:secret@example.com/",
            "/relative/path",
            "//example.com/",
            "two words",
            "",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn address_bar_search_encodes_queries_for_the_selected_engine() {
        let query = "C++ và Rust & Servo?";
        for (engine, host, path) in [
            (SearchEngine::default(), "duckduckgo.com", "/"),
            (SearchEngine::Google, "www.google.com", "/search"),
            (SearchEngine::Bing, "www.bing.com", "/search"),
        ] {
            let url = resolve_input(query, engine).unwrap();
            assert_eq!(url.scheme(), "https");
            assert_eq!(url.host_str(), Some(host));
            assert_eq!(url.path(), path);
            assert_eq!(
                url.query_pairs().collect::<Vec<_>>(),
                [("q".into(), query.into())]
            );
        }
        assert_eq!(
            resolve_input("servo", SearchEngine::default())
                .unwrap()
                .host_str(),
            Some("duckduckgo.com")
        );
    }

    #[test]
    fn address_bar_keeps_direct_navigation_and_rejects_unsafe_input() {
        let engine = SearchEngine::Bing;
        for input in [
            "about:blank",
            "example.com/path",
            "localhost",
            "localhost:8080",
            "https://example.com/?q=hello",
        ] {
            assert_eq!(resolve_input(input, engine).unwrap(), parse(input).unwrap());
        }
        for input in [
            " ",
            "http://",
            "file:///secret",
            "javascript: alert(1)",
            "https://user:secret@example.com/",
            "user:secret@example.com",
        ] {
            assert!(resolve_input(input, engine).is_err(), "{input}");
        }
    }

    #[test]
    fn page_navigation_keeps_embedded_documents_and_denies_external_schemes() {
        for input in [
            "data:text/html,ok",
            "blob:https://example.com/id",
            "about:srcdoc",
        ] {
            assert!(allows_page_navigation(&Url::parse(input).unwrap()));
        }
        for input in [
            "file:///local-test.txt",
            "mailto:review@example.com",
            "saola-fixture://open",
            "https://account:secret@example.com/",
        ] {
            assert!(!allows_page_navigation(&Url::parse(input).unwrap()));
        }
    }
}
