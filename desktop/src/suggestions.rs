use std::thread;
use std::time::Duration;

use http_body_util::{BodyExt, Empty, Limited};
use hyper::body::Bytes;
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use rustls_platform_verifier::ConfigVerifierExt;
use serde_json::Value;
use tokio::{runtime, sync::watch, time};
use url::Url;
use winit::event_loop::EventLoopProxy;

use crate::address;
use crate::settings::SearchEngine;
use crate::window::BrowserEvent;

const DEBOUNCE: Duration = Duration::from_millis(300);
const TIMEOUT: Duration = Duration::from_secs(3);
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const MAX_QUERY_BYTES: usize = 512;
pub(crate) const MAX_RESULTS: usize = 5;

#[derive(Clone)]
pub(crate) struct Request {
    pub id: u64,
    url: Url,
}

impl Request {
    pub fn new(id: u64, text: &str, engine: SearchEngine) -> Option<Self> {
        let query = address::search_terms(text)?;
        if query.len() > MAX_QUERY_BYTES
            || query.chars().take(2).count() < 2
            || query.contains(['@', '\\'])
            || query.contains("://")
            || query.chars().any(char::is_control)
        {
            return None;
        }
        let (endpoint, parameter, format) = match engine {
            SearchEngine::DuckDuckGo => ("https://duckduckgo.com/ac/", "q", Some(("type", "list"))),
            SearchEngine::Google => (
                "https://suggestqueries.google.com/complete/search",
                "q",
                Some(("client", "firefox")),
            ),
            SearchEngine::Bing => ("https://www.bing.com/osjson.aspx", "query", None),
        };
        let mut url = Url::parse(endpoint).expect("suggestion endpoints are valid URLs");
        url.query_pairs_mut().append_pair(parameter, query);
        if let Some((name, value)) = format {
            url.query_pairs_mut().append_pair(name, value);
        }
        Some(Self { id, url })
    }
}

pub(crate) fn start(proxy: EventLoopProxy<BrowserEvent>) -> watch::Sender<Option<Request>> {
    let (sender, mut receiver) = watch::channel::<Option<Request>>(None);
    let _ = thread::Builder::new().name("saola-suggestions".into()).spawn(move || {
        let Ok(runtime) = runtime::Builder::new_current_thread().enable_all().build() else {
            return;
        };
        runtime.block_on(async move {
            let Ok(tls) = rustls::ClientConfig::with_platform_verifier() else {
                return;
            };
            let connector = HttpsConnectorBuilder::new()
                .with_tls_config(tls)
                .https_only()
                .enable_http1()
                .build();
            let client = Client::builder(TokioExecutor::new()).build::<_, Empty<Bytes>>(connector);
            loop {
                let request = receiver.borrow_and_update().clone();
                if let Some(request) = request {
                    let fetch = async {
                        time::sleep(DEBOUNCE).await;
                        time::timeout(TIMEOUT, async {
                            let response = client.get(request.url.as_str().parse().ok()?).await.ok()?;
                            if !response.status().is_success() {
                                return None;
                            }
                            let body = Limited::new(response.into_body(), MAX_RESPONSE_BYTES);
                            let bytes = body.collect().await.ok()?.to_bytes();
                            Some(parse_response(&bytes))
                        }).await.ok().flatten().unwrap_or_default()
                    };
                    tokio::select! {
                        biased;
                        changed = receiver.changed() => {
                            if changed.is_err() { break; }
                            continue;
                        }
                        entries = fetch => {
                            if proxy.send_event(BrowserEvent::SearchSuggestions { id: request.id, entries }).is_err() {
                                break;
                            }
                        }
                    }
                }
                if receiver.changed().await.is_err() {
                    break;
                }
            }
        });
    });
    sender
}

fn parse_response(bytes: &[u8]) -> Vec<String> {
    let Ok(response) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let Some(items) = response.get(1).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut results = Vec::<String>::new();
    for item in items.iter().filter_map(Value::as_str).map(str::trim) {
        if !item.is_empty()
            && item.len() <= MAX_QUERY_BYTES
            && !item.chars().any(char::is_control)
            && !results.iter().any(|entry| entry == item)
        {
            results.push(item.to_owned());
        }
        if results.len() == MAX_RESULTS {
            break;
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestion_requests_use_the_selected_provider_and_skip_address_input() {
        for (engine, host, parameter) in [
            (SearchEngine::DuckDuckGo, "duckduckgo.com", "q"),
            (SearchEngine::Google, "suggestqueries.google.com", "q"),
            (SearchEngine::Bing, "www.bing.com", "query"),
        ] {
            let request = Request::new(1, "trình duyệt & Rust", engine).unwrap();
            assert_eq!(request.url.scheme(), "https");
            assert_eq!(request.url.host_str(), Some(host));
            assert_eq!(
                request.url.query_pairs().next().unwrap(),
                (parameter.into(), "trình duyệt & Rust".into())
            );
        }
        for input in [
            "",
            "a",
            "example.com",
            "localhost:8000",
            "https://example.com",
            "account@example.com",
            "open https://example.com",
            "C:\\Users",
            "javascript:alert(1)",
        ] {
            assert!(
                Request::new(1, input, SearchEngine::DuckDuckGo).is_none(),
                "{input}"
            );
        }
    }

    #[test]
    fn parses_bounded_plain_text_suggestions() {
        let response = br#"["ru",[" rust ","rust",null,"","bad\ntext","rust lang","rust embedded","rust book","rust cli","rust fmt","ignored"],{"extra":true}]"#;
        assert_eq!(
            parse_response(response),
            [
                "rust",
                "rust lang",
                "rust embedded",
                "rust book",
                "rust cli"
            ]
        );
        assert!(parse_response(b"<html>").is_empty());
        assert!(parse_response(br#"["ru",{"wrong":"shape"}]"#).is_empty());
    }
}
