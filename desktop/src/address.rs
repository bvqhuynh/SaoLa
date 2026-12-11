use std::fmt;

use url::{ParseError, Url};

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
    url.as_str() == "about:blank"
        || matches!(url.scheme(), "http" | "https")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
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
