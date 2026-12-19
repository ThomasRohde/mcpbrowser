pub mod transfer;

use serde::{Deserialize, Serialize};

use crate::storage::NEW_TAB_URL;

/// Configurable default search engine for the Smart Omnibox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Perplexity,
    Kagi,
}

impl SearchEngine {
    pub const ALL: [Self; 5] = [
        Self::Google,
        Self::DuckDuckGo,
        Self::Bing,
        Self::Perplexity,
        Self::Kagi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Bing => "Bing",
            Self::Perplexity => "Perplexity",
            Self::Kagi => "Kagi",
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let encoded = url_encode(query);
        match self {
            Self::Google => format!("https://www.google.com/search?q={encoded}"),
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded}"),
            Self::Bing => format!("https://www.bing.com/search?q={encoded}"),
            Self::Perplexity => format!("https://www.perplexity.ai/search?q={encoded}"),
            Self::Kagi => format!("https://kagi.com/search?q={encoded}"),
        }
    }
}

/// Classify an Omnibox entry as either a direct URL navigation or a web search query.
pub fn resolve_omnibox_input(raw: &str, engine: SearchEngine) -> String {
    direct_destination(raw).unwrap_or_else(|| engine.search_url(raw.trim()))
}

fn direct_destination(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(NEW_TAB_URL.to_string());
    }

    if let Some(url) = crate::storage::new_tab_alias(trimmed) {
        return Some(url);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
        || lower.starts_with("ternlet://")
    {
        return Some(trimmed.to_string());
    }

    // Never treat input containing whitespace as a bare hostname
    if !trimmed.contains(char::is_whitespace) {
        // A query or fragment can follow the host directly. It belongs to the
        // destination and must not be sent to a search provider.
        let authority = lower.split(['/', '?', '#']).next().unwrap_or("");
        let host_no_port = authority.split(':').next().unwrap_or("");
        if host_no_port == "localhost"
            || authority == "[::1]"
            || authority.starts_with("[::1]:")
            || is_ipv4_host(host_no_port)
        {
            return Some(format!("http://{trimmed}"));
        }

        // Check for domain-like host (contains '.', non-empty labels, plausible TLD)
        if let Some((_, tld)) = host_no_port.rsplit_once('.') {
            if !host_no_port.starts_with('.')
                && !host_no_port.contains("..")
                && tld.len() >= 2
                && tld.chars().all(|c| c.is_ascii_alphabetic())
            {
                return Some(format!("https://{trimmed}"));
            }
        }
    }

    None
}

fn is_ipv4_host(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok())
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push('+'),
            b => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_and_fragment_without_a_path_stay_on_the_intended_host() {
        for (address, scheme) in [
            ("example.com?token=Secret#Details", "https"),
            ("example.com#doc=Project01", "https"),
            ("localhost?preview=1", "http"),
            ("192.168.10.1#status", "http"),
            ("[::1]:3000?x=1", "http"),
            ("127.0.0.1.example.org?x=1", "https"),
        ] {
            assert_eq!(
                resolve_omnibox_input(address, SearchEngine::Google),
                format!("{scheme}://{address}")
            );
        }
        assert_eq!(
            resolve_omnibox_input("search?site=example.com", SearchEngine::Google),
            SearchEngine::Google.search_url("search?site=example.com")
        );
    }

    #[test]
    fn omnibox_distinguishes_urls_localhost_and_search_queries() {
        assert_eq!(
            resolve_omnibox_input("https://example.com/a", SearchEngine::Google),
            "https://example.com/a"
        );
        assert_eq!(
            resolve_omnibox_input("github.com/ThomasRohde/ternlet", SearchEngine::Google),
            "https://github.com/ThomasRohde/ternlet"
        );
        assert_eq!(
            resolve_omnibox_input("localhost:3000/app", SearchEngine::Google),
            "http://localhost:3000/app"
        );
        assert_eq!(
            resolve_omnibox_input("192.168.1.50:8080", SearchEngine::Google),
            "http://192.168.1.50:8080"
        );
        assert_eq!(
            resolve_omnibox_input("webmcp spec w3c", SearchEngine::DuckDuckGo),
            "https://duckduckgo.com/?q=webmcp+spec+w3c"
        );
        assert_eq!(
            resolve_omnibox_input("rust", SearchEngine::Google),
            "https://www.google.com/search?q=rust"
        );
        assert_eq!(
            resolve_omnibox_input("", SearchEngine::Google),
            NEW_TAB_URL
        );
    }
}
