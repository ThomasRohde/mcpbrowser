//! Untrusted clipboard and drag data pass through this classifier *before*
//! being offered to chrome. Internal commands are never valid drop payloads.
use super::direct_destination;
use reqwest::Url;
use std::path::Path;

pub const MAX_UNITS: usize = 32_768;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transfer {
    Web(String),
    Text(String),
    Local(String),
}

impl Transfer {
    pub fn value(&self) -> &str {
        match self {
            Self::Web(v) | Self::Text(v) | Self::Local(v) => v,
        }
    }

    pub fn from_text(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() || raw.len() > MAX_UNITS ||
            raw.chars().any(|c| (c.is_control() && !c.is_whitespace())
                || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}' | '\u{feff}')) {
            return None;
        }
        let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        // Drive, device and share paths must never be treated as search terms.
        if text.contains('\\') || text.starts_with('/') {
            return None;
        }
        if let Some(resolved) = direct_destination(&text) {
            if text.contains(char::is_whitespace) {
                return None;
            }
            let url = Url::parse(&resolved).ok()?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.has_host()
                || !url.username().is_empty()
                || url.password().is_some()
                || url
                    .host_str()?
                    .trim_end_matches('.')
                    .eq_ignore_ascii_case("canvas.ternlet.invalid")
            {
                return None;
            }
            return Some(Self::Web(url.into()));
        }
        // Reject scheme-like, multiline URL and obfuscated script inputs.
        // Plain text is only put in the editor. Searching requires a separate action.
        if let Some((head, _)) = text.split_once(':') {
            if head
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || "+-.".contains(c))
            {
                return None;
            }
        }
        Some(Self::Text(text))
    }

    /// Only CF_HDROP supplies local paths. Never resolve a shortcut, read the
    /// contents or give a file name to a search provider.
    pub fn from_file(path: &Path) -> Option<Self> {
        let path_text = path.to_str()?;
        let bytes = path_text.as_bytes();
        if !path.is_absolute()
            || bytes.len() < 4
            || !bytes[0].is_ascii_alphabetic()
            || bytes[1] != b':'
            || bytes[2] != b'\\'
            || path_text[2..].contains(':')
            || path_text.contains(['\r', '\n', '\0'])
        {
            return None;
        }
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "pdf" | "txt" | "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif"
        ) {
            return None;
        }
        let url = Url::from_file_path(path).ok()?;
        Some(Self::Local(url.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::Transfer;
    use std::path::Path;

    #[test]
    fn drag_is_an_explicit_web_address_or_an_unsubmitted_query() {
        for (text, url) in [
            ("example.com?draft=true", "https://example.com/?draft=true"),
            ("http://localhost:8500/notes", "http://localhost:8500/notes"),
            ("https://example.org/a#b", "https://example.org/a#b"),
        ] {
            assert_eq!(Transfer::from_text(text), Some(Transfer::Web(url.into())));
        }
        assert_eq!(
            Transfer::from_text("  København\n design "),
            Some(Transfer::Text("København design".into()))
        );
        assert_eq!(
            Transfer::from_text("spring dinner"),
            Some(Transfer::Text("spring dinner".into()))
        );
    }

    #[test]
    fn unsafe_drag_and_paste_never_resolve_as_implicit_search() {
        for bad in [
            "",
            "JaVaScRiPt:alert(1)",
            "java\nscript:alert(1)",
            "data:text/html,test",
            "shell:appsFolder",
            "about:blank",
            "ternlet://favorites",
            "mcpbrowser://playground",
            "https://canvas.ternlet.invalid/#doc=1",
            "https://canvas.ternlet.invalid./",
            "file:///C:/test.txt",
            r"\\server\file.txt",
            r"C:\report.docx",
            "https://safe.org@other.org",
            "https://user:pass@example.com",
            "https://good.org/\u{202e}test",
            "http://",
            "mailto:a@b.com",
            "https://a.com\nhttps://b.com",
            "blob:https://example.org/",
            "ms-settings:display",
        ] {
            assert!(Transfer::from_text(bad).is_none(), "{bad}");
        }
        assert!(Transfer::from_text(&"x".repeat(32769)).is_none());
    }

    #[test]
    fn local_documents_are_distinct_from_file_urls_and_shortcuts() {
        assert_eq!(
            Transfer::from_file(Path::new(r"C:\My files\map #1.pdf")),
            Some(Transfer::Local(
                "file:///C:/My%20files/map%20%231.pdf".into()
            ))
        );
        for file in [
            r"\\server\test.pdf",
            r"C:\a.pdf.exe",
            r"C:\x.url",
            r"C:\a.lnk",
            r"C:\a:stream.txt",
            r"C:\a.hta",
            "relative.png",
        ] {
            assert!(Transfer::from_file(Path::new(file)).is_none());
        }
    }
}
