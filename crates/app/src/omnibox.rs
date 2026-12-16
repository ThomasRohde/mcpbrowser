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
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return NEW_TAB_URL.to_string();
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
        || lower.starts_with("mcpbrowser://")
    {
        return trimmed.to_string();
    }

    // Never treat input containing whitespace as a bare hostname
    if !trimmed.contains(char::is_whitespace) {
        if lower == "localhost"
            || lower.starts_with("localhost:")
            || lower.starts_with("localhost/")
            || lower.starts_with("127.0.0.1")
            || lower.starts_with("[::1]")
            || is_ipv4_host(&lower)
        {
            return format!("http://{trimmed}");
        }

        // Check for domain-like host (contains '.', non-empty labels, plausible TLD)
        let host_part = trimmed.split('/').next().unwrap_or("");
        let host_no_port = host_part.split(':').next().unwrap_or("");
        if let Some((_, tld)) = host_no_port.rsplit_once('.') {
            if !host_no_port.starts_with('.')
                && !host_no_port.contains("..")
                && tld.len() >= 2
                && tld.chars().all(|c| c.is_ascii_alphabetic())
            {
                return format!("https://{trimmed}");
            }
        }
    }

    engine.search_url(trimmed)
}

fn is_ipv4_host(lower: &str) -> bool {
    let host_part = lower.split('/').next().unwrap_or("");
    let host_no_port = host_part.split(':').next().unwrap_or("");
    let parts: Vec<&str> = host_no_port.split('.').collect();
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
    fn omnibox_distinguishes_urls_localhost_and_search_queries() {
        assert_eq!(
            resolve_omnibox_input("https://example.com/a", SearchEngine::Google),
            "https://example.com/a"
        );
        assert_eq!(
            resolve_omnibox_input("github.com/ThomasRohde/mcpbrowser", SearchEngine::Google),
            "https://github.com/ThomasRohde/mcpbrowser"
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
