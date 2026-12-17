//! Address bar predictions from local browsing history.
//!
//! As you type in the address bar, [`predict`] ranks history entries by how
//! often and how recently you visited them ("frecency") and by how well they
//! match the typed text. It returns a dropdown list and, when the best URL
//! starts with what you typed, an inline completion for the address bar.

use chrono::{DateTime, Utc};

use crate::storage::HistoryEntry;

/// One row in the address bar dropdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlSuggestion {
    pub url: String,
    pub title: String,
}

/// Text to complete inline in the address bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineCompletion {
    /// The full text to show: what was typed, followed by the predicted rest.
    pub text: String,
    /// The URL to open when the completed text is submitted. It is the shown
    /// text with the visited page's scheme in front (so `intranet` opens
    /// `http://intranet` and not `https://`), unless a scheme was typed.
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prediction {
    pub inline: Option<InlineCompletion>,
    pub suggestions: Vec<UrlSuggestion>,
}

/// Rank `entries` for the `typed` address bar text.
///
/// Inline completion stops at the end of the host while the typed text is
/// still inside the host (`git` completes to `github.com`), and completes to
/// the full URL once the typed text goes past it.
pub fn predict(
    entries: &[HistoryEntry],
    typed: &str,
    now: DateTime<Utc>,
    limit: usize,
) -> Prediction {
    let typed_trim = typed.trim_start();
    if typed_trim.trim().is_empty() || limit == 0 {
        return Prediction::default();
    }
    let has_space = typed_trim.contains(char::is_whitespace);
    // Lowercase only ASCII so that byte offsets stay the same as in the URL.
    let typed_lower = typed_trim.to_ascii_lowercase();
    let needle = strip_scheme(&typed_lower);
    let terms: Vec<String> = typed_trim
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .collect();

    // (score, entry index, inline candidate)
    let mut scored: Vec<(f64, usize, Option<InlineCompletion>)> = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        let url_lower = entry.url.to_ascii_lowercase();
        let title_lower = entry.title.to_lowercase();

        let mut inline = None;
        let quality = if !has_space {
            if let Some(found) = prefix_completion(&entry.url, &url_lower, typed_trim, needle) {
                inline = Some(found);
                10.0
            } else if word_start_match(&url_lower, needle)
                || word_start_match(&title_lower, &terms[0])
            {
                2.0
            } else if url_lower.contains(needle) || title_lower.contains(&terms[0]) {
                1.0
            } else {
                continue;
            }
        } else if terms
            .iter()
            .all(|t| url_lower.contains(t.as_str()) || title_lower.contains(t.as_str()))
        {
            1.0
        } else {
            continue;
        };

        scored.push((quality * frecency(entry, now), idx, inline));
    }

    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            // Shorter URLs first on a tie: the home page before a deep link.
            .then_with(|| entries[a.1].url.len().cmp(&entries[b.1].url.len()))
    });

    let inline = scored.iter().find_map(|(_, _, inline)| inline.clone());

    let mut seen: Vec<String> = Vec::new();
    let mut suggestions = Vec::new();
    for (_, idx, _) in &scored {
        let entry = &entries[*idx];
        let key = dedupe_key(&entry.url);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        suggestions.push(UrlSuggestion {
            url: entry.url.clone(),
            title: entry.title.clone(),
        });
        if suggestions.len() >= limit {
            break;
        }
    }

    Prediction {
        inline,
        suggestions,
    }
}

/// Frecency: visit count weighted by how recent the last visit was.
fn frecency(entry: &HistoryEntry, now: DateTime<Utc>) -> f64 {
    let age_days = (now - entry.last_visited).num_hours().max(0) as f64 / 24.0;
    let recency = if age_days < 4.0 {
        100.0
    } else if age_days < 14.0 {
        70.0
    } else if age_days < 31.0 {
        50.0
    } else if age_days < 90.0 {
        30.0
    } else {
        10.0
    };
    entry.visit_count.clamp(1, 100) as f64 * recency
}

/// If `url` (without scheme, or without scheme and `www.`) starts with
/// `needle`, return the inline completion for it.
fn prefix_completion(
    url: &str,
    url_lower: &str,
    typed: &str,
    needle: &str,
) -> Option<InlineCompletion> {
    if needle.is_empty() {
        return None;
    }
    let no_scheme = strip_scheme(url_lower);
    let no_www = no_scheme.strip_prefix("www.").unwrap_or(no_scheme);
    let form = if no_www.starts_with(needle) {
        no_www
    } else if no_scheme.starts_with(needle) {
        no_scheme
    } else {
        return None;
    };
    // `form` is a suffix of `url_lower`, which has the same byte length as `url`.
    let form_start = url.len() - form.len();
    let host_end = form.find(['/', '?', '#']).unwrap_or(form.len());
    let mut end = if needle.len() <= host_end {
        host_end
    } else {
        form.len()
    };
    // Drop only the root path's slash (`github.com/`). A trailing slash in a
    // deeper path or a query value is part of the address and stays.
    if end == form.len() && end > needle.len() && end == host_end + 1 && form.ends_with('/') {
        end -= 1;
    }
    if end <= needle.len() {
        return None;
    }
    let rest = &url[form_start + needle.len()..form_start + end];
    let text = format!("{typed}{rest}");
    // Open exactly what is shown, so a typed scheme or typed path casing wins.
    // Without a typed scheme, keep the visited page's scheme (and `www.`).
    let url = if typed.contains("://") {
        text.clone()
    } else {
        format!("{}{text}", &url[..form_start])
    };
    Some(InlineCompletion { text, url })
}

/// True when `needle` starts a word in `haystack` (after `.`, `/`, `-`, a space, ...).
fn word_start_match(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    haystack.match_indices(needle).any(|(i, _)| {
        i == 0
            || haystack[..i]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_alphanumeric())
    })
}

fn strip_scheme(url: &str) -> &str {
    url.split_once("://").map(|(_, rest)| rest).unwrap_or(url)
}

/// `http://www.x.com/` and `https://x.com` are one row in the dropdown.
fn dedupe_key(url: &str) -> String {
    let no_scheme = strip_scheme(url);
    let host_end = no_scheme.find(['/', '?', '#']).unwrap_or(no_scheme.len());
    // Only the host is case-insensitive; paths and queries keep their case.
    let host = no_scheme[..host_end].to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    // Only a bare root path (`x.com/`) equals `x.com`; other slashes stay.
    let rest = &no_scheme[host_end..];
    let rest = if rest == "/" { "" } else { rest };
    format!("{host}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn entry(
        url: &str,
        title: &str,
        visits: u64,
        days_ago: i64,
        now: DateTime<Utc>,
    ) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: title.into(),
            visit_count: visits,
            last_visited: now - Duration::days(days_ago),
        }
    }

    #[test]
    fn completes_host_first_then_full_url() {
        let now = Utc::now();
        let entries = vec![entry(
            "https://github.com/ThomasRohde/mcpbrowser",
            "mcpbrowser",
            5,
            1,
            now,
        )];
        let p = predict(&entries, "gi", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "github.com");
        assert_eq!(inline.url, "https://github.com");

        let p = predict(&entries, "github.com/T", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "github.com/ThomasRohde/mcpbrowser");
        assert_eq!(inline.url, "https://github.com/ThomasRohde/mcpbrowser");
    }

    #[test]
    fn keeps_typed_case_scheme_and_www() {
        let now = Utc::now();
        let entries = vec![
            entry("https://www.rust-lang.org/", "Rust", 3, 1, now),
            entry("http://intranet.local:8080/home", "Intranet", 3, 1, now),
        ];
        let p = predict(&entries, "RU", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "RUst-lang.org");
        assert_eq!(inline.url, "https://www.RUst-lang.org");

        let p = predict(&entries, "www.ru", now, 8);
        assert_eq!(p.inline.unwrap().text, "www.rust-lang.org");

        let p = predict(&entries, "https://ru", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "https://rust-lang.org");
        assert_eq!(inline.url, "https://rust-lang.org");

        // A typed scheme is never replaced by the visited one.
        let p = predict(&entries, "https://intra", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "https://intranet.local:8080");
        assert_eq!(inline.url, "https://intranet.local:8080");

        let p = predict(&entries, "intra", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "intranet.local:8080");
        assert_eq!(inline.url, "http://intranet.local:8080");
    }

    #[test]
    fn opens_the_typed_path_casing() {
        let now = Utc::now();
        let entries = vec![entry("https://example.com/FooBar", "Foo", 1, 1, now)];
        let p = predict(&entries, "example.com/foo", now, 8);
        let inline = p.inline.unwrap();
        assert_eq!(inline.text, "example.com/fooBar");
        assert_eq!(inline.url, "https://example.com/fooBar");
    }

    #[test]
    fn ranks_by_frequency_and_recency() {
        let now = Utc::now();
        let entries = vec![
            entry("https://docs.rs/old", "Old", 50, 200, now),
            entry("https://docs.rs/new", "New", 4, 1, now),
            entry("https://docs.rs/often", "Often", 40, 2, now),
        ];
        let p = predict(&entries, "docs", now, 8);
        let urls: Vec<&str> = p.suggestions.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://docs.rs/often",
                "https://docs.rs/old",
                "https://docs.rs/new"
            ]
        );
    }

    #[test]
    fn prefix_matches_beat_substring_matches() {
        let now = Utc::now();
        let entries = vec![
            entry("https://example.com/github-tips", "Tips", 5, 1, now),
            entry("https://github.com/", "GitHub", 2, 1, now),
        ];
        let p = predict(&entries, "github", now, 8);
        assert_eq!(p.suggestions[0].url, "https://github.com/");
        assert_eq!(p.inline.unwrap().text, "github.com");
    }

    #[test]
    fn matches_titles_and_multiple_words() {
        let now = Utc::now();
        let entries = vec![
            entry("https://x.test/a", "WebMCP Playground", 1, 1, now),
            entry("https://x.test/b", "Something else", 1, 1, now),
        ];
        let p = predict(&entries, "playground", now, 8);
        assert_eq!(p.suggestions.len(), 1);
        assert!(p.inline.is_none());

        let p = predict(&entries, "webmcp play", now, 8);
        assert_eq!(p.suggestions.len(), 1);
        assert_eq!(p.suggestions[0].url, "https://x.test/a");
        assert!(p.inline.is_none());
    }

    #[test]
    fn dedupes_and_limits() {
        let now = Utc::now();
        let entries = vec![
            entry("https://example.com/", "A", 3, 1, now),
            entry("http://www.example.com", "B", 2, 1, now),
            entry("https://example.com/1", "1", 1, 1, now),
            entry("https://example.com/2", "2", 1, 1, now),
        ];
        let p = predict(&entries, "exa", now, 2);
        assert_eq!(p.suggestions.len(), 2);
        assert_eq!(p.suggestions[0].url, "https://example.com/");
        assert_ne!(p.suggestions[1].url, "http://www.example.com");
    }

    #[test]
    fn keeps_urls_that_differ_only_in_path_case() {
        let now = Utc::now();
        let entries = vec![
            entry("https://example.com/Foo", "A", 1, 1, now),
            entry("https://EXAMPLE.com/foo/", "B", 1, 1, now),
            entry("http://www.example.com/foo/", "C", 1, 1, now),
        ];
        let p = predict(&entries, "example.com/", now, 8);
        assert_eq!(p.suggestions.len(), 2);

        let entries = vec![
            entry("https://example.com/?next=/docs/", "A", 1, 1, now),
            entry("https://example.com/?next=/docs", "B", 1, 1, now),
        ];
        assert_eq!(
            predict(&entries, "example.com/", now, 8).suggestions.len(),
            2
        );
    }

    #[test]
    fn keeps_trailing_slash_in_paths_and_queries() {
        let now = Utc::now();
        let entries = vec![
            entry("https://example.com/?next=/docs/", "A", 1, 1, now),
            entry("https://rust.test/book/", "B", 1, 1, now),
        ];
        let p = predict(&entries, "example.com/?next=/d", now, 8);
        assert_eq!(p.inline.unwrap().url, "https://example.com/?next=/docs/");
        let p = predict(&entries, "rust.test/b", now, 8);
        assert_eq!(p.inline.unwrap().url, "https://rust.test/book/");
    }

    #[test]
    fn fully_typed_host_does_not_complete_a_deep_link() {
        let now = Utc::now();
        let entries = vec![entry("https://example.com/deep/page", "Deep", 3, 1, now)];
        assert_eq!(
            predict(&entries, "example.co", now, 8).inline.unwrap().text,
            "example.com"
        );
        assert!(predict(&entries, "example.com", now, 8).inline.is_none());
        assert_eq!(
            predict(&entries, "example.com/", now, 8)
                .inline
                .unwrap()
                .text,
            "example.com/deep/page"
        );
    }

    #[test]
    fn no_completion_when_fully_typed_or_empty() {
        let now = Utc::now();
        let entries = vec![entry("https://github.com/", "GitHub", 1, 1, now)];
        assert!(predict(&entries, "github.com", now, 8).inline.is_none());
        assert!(predict(&entries, "github.com/", now, 8).inline.is_none());
        assert_eq!(predict(&entries, "  ", now, 8), Prediction::default());
    }
}
