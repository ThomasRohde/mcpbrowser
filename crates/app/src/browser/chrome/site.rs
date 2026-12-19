//! Identity belongs to the committed tab, never to the editor's draft.
//! The parsed origin is also the boundary for asynchronous engine reports.
use super::*;
use reqwest::Url;
use webview_host::security::{Certificate, Connection, Permission};

#[derive(Default, Debug, Clone)]
pub(in crate::browser) struct Evidence {
    pub document: u64,
    pub connection: Connection,
}
impl Evidence {
    pub(in crate::browser) fn start(&mut self, document: u64) {
        self.document = document;
        self.connection = Connection::Unknown;
    }
    pub(in crate::browser) fn receive(
        &mut self,
        document: u64,
        current: &str,
        initial: &str,
        source: &str,
        state: Connection,
    ) {
        if document == 0
            || self.document != document
            || matches!(
                self.connection,
                Connection::Failed | Connection::CertificateError
            )
        {
            return;
        }
        let Some(origin) = web_origin(current) else {
            return;
        };
        if origin.starts_with("https://")
            && web_origin(initial).as_ref() == Some(&origin)
            && web_origin(source).as_ref() == Some(&origin)
        {
            self.connection = state;
        }
    }
}

fn web_origin(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Blank,
    Internal,
    Canvas,
    File,
    Local,
    Http,
    Https,
    Other,
}

/// Cache the URL decomposition until the active URL actually changes. URL
/// parsing strips userinfo from the origin and uses ASCII IDNA host labels.
#[derive(Default)]
pub(super) struct Location {
    pub(super) raw: String,
    pub(super) favorite_key: String,
    pub prefix: String,
    pub host: String,
    pub suffix: String,
    pub address: String,
    pub origin: String,
    kind: Kind,
}
impl Location {
    fn new(raw: &str, favorites_base: &str, playground: &str) -> Self {
        let mut value = Self {
            raw: raw.to_owned(),
            favorite_key: favorites::destination_key(playground_server::persistent_url(
                raw, playground,
            )),
            ..Default::default()
        };
        let internal = if raw == NEW_TAB_URL || raw.is_empty() || raw == "about:blank" {
            value.origin = if raw == "about:blank" {
                "Blank page"
            } else {
                "New tab"
            }
            .into();
            if raw == "about:blank" {
                value.address = raw.into();
            }
            return value;
        } else if webview_host::canvas::is_canvas(raw) {
            Some((Kind::Canvas, "Built-in Canvas", canvas::address(raw)))
        } else if favorites::is_favorites_url(raw, favorites_base) {
            Some((
                Kind::Internal,
                "Favorites",
                favorites::FAVORITES_ALIAS.to_owned(),
            ))
        } else if playground_server::persistent_url(raw, playground)
            == playground_server::PLAYGROUND_ALIAS
        {
            Some((
                Kind::Internal,
                "WebMCP Playground",
                playground_server::PLAYGROUND_ALIAS.to_owned(),
            ))
        } else {
            None
        };
        if let Some((kind, label, address)) = internal {
            value.kind = kind;
            value.origin = label.into();
            value.prefix = "ternlet://".into();
            value.host = address
                .strip_prefix("ternlet://")
                .unwrap_or(&address)
                .to_owned();
            value.address = address;
            return value;
        }
        value.kind = Kind::Other;
        value.address = line(raw);
        value.origin = "Other address".into();
        if let Ok(mut url) = Url::parse(raw) {
            value.origin = format!("{}:", url.scheme());
            if url.scheme() == "file" {
                value.kind = Kind::File;
                value.origin = "Local file".into();
            } else if matches!(url.scheme(), "http" | "https") {
                let _ = url.set_username("");
                let _ = url.set_password(None);
                let name = url
                    .host_str()
                    .unwrap_or("")
                    .trim_matches(['[', ']'])
                    .trim_end_matches('.');
                let local = name == "localhost"
                    || name.ends_with(".localhost")
                    || name
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback());
                value.kind = if local {
                    Kind::Local
                } else if url.scheme() == "https" {
                    Kind::Https
                } else {
                    Kind::Http
                };
                value.origin = url.origin().ascii_serialization();
                value.prefix = format!("{}://", url.scheme());
                value.host = value.origin[value.prefix.len()..].to_string();
                value.suffix = truncate_str(
                    url.as_str().strip_prefix(&value.origin).unwrap_or_default(),
                    400,
                );
                value.address = url.into();
            }
        }
        value
    }

    pub(super) fn web(&self) -> bool {
        matches!(self.kind, Kind::Local | Kind::Https | Kind::Http)
    }

    fn presentation(&self, tab: &TabState) -> Presentation {
        use IconName::{
            CircleAlert, FileText, House, Info, Laptop, Lock, PanelTop, RefreshCw, Search,
            ShieldAlert, TriangleAlert,
        };
        let show = |icon, title, detail, warning| Presentation {
            icon,
            title,
            detail,
            warning,
        };
        if tab.creation_error.is_some() || tab.evidence.connection == Connection::Failed {
            return show(
                CircleAlert,
                "Couldn’t load the page",
                "The destination did not finish loading. Check the address and try again.",
                true,
            );
        }
        if tab.loading {
            return show(
                RefreshCw,
                "Connecting…",
                "Waiting for the browser to finish loading this page.",
                false,
            );
        }
        if tab.evidence.connection == Connection::CertificateError {
            return show(
                ShieldAlert,
                "Certificate error",
                "The browser could not verify the certificate. Avoid entering passwords or other sensitive information.",
                true,
            );
        }
        match self.kind {
            Kind::Blank => show(
                Search,
                "No website open",
                "Type a web address or a search in the address bar.",
                false,
            ),
            Kind::Canvas => show(
                PanelTop,
                "Built into Ternlet",
                "This Canvas runs inside Ternlet and uses this profile’s local storage.",
                false,
            ),
            Kind::Internal => show(
                House,
                "Ternlet page",
                "This page is served by Ternlet on this device.",
                false,
            ),
            Kind::File => show(
                FileText,
                "File on this device",
                "This address opens a file. Website connection details do not apply.",
                false,
            ),
            Kind::Local if self.prefix == "http://" => show(
                Laptop,
                "Local connection",
                "This address points to your computer. The local service uses unencrypted HTTP.",
                false,
            ),
            Kind::Http => show(
                TriangleAlert,
                "Connection is not encrypted",
                "This site uses HTTP. Avoid entering passwords or payment details.",
                true,
            ),
            Kind::Local | Kind::Https => match &tab.evidence.connection {
                Connection::Encrypted(_) => show(
                    Lock,
                    if self.kind == Kind::Local {
                        "Encrypted local connection"
                    } else {
                        "Connection is encrypted"
                    },
                    "The browser verified this connection. Check the address before sharing personal information.",
                    false,
                ),
                Connection::Degraded { mixed: true, .. } => show(
                    ShieldAlert,
                    "Mixed content",
                    "The browser detected insecure content on this page. Avoid sharing sensitive information.",
                    true,
                ),
                Connection::Degraded { .. } => show(
                    ShieldAlert,
                    "Connection warning",
                    "The browser reported a security issue. Avoid sharing sensitive information.",
                    true,
                ),
                _ => show(
                    Info,
                    "Connection details unavailable",
                    "This address uses HTTPS. The browser has not confirmed the current connection details.",
                    false,
                ),
            },
            Kind::Other => show(
                Info,
                "Connection details unavailable",
                "The browser has no connection report for this type of address.",
                false,
            ),
        }
    }
}

pub(super) struct Presentation {
    pub icon: IconName,
    pub title: &'static str,
    pub detail: &'static str,
    pub warning: bool,
}
impl Presentation {
    pub(super) fn color(&self, cx: &App) -> Hsla {
        if self.warning {
            if cx.theme().is_dark() {
                rgb(0xffb598).into()
            } else {
                rgb(0xa4391d).into()
            }
        } else {
            cx.theme().foreground
        }
    }
}
enum Permissions {
    NotApplicable,
    Waiting,
    Unavailable,
    Read(Vec<Permission>),
}
pub(super) struct SitePanel {
    id: TabId,
    focus: FocusHandle,
    document: u64,
    request: u64,
    permissions: Permissions,
    details: bool,
    header: String,
}

fn cert_line(cert: &Certificate) -> String {
    let date = |n| {
        chrono::DateTime::<chrono::Utc>::from_timestamp(n, 0)
            .map(|t| t.format("%d %b %Y").to_string())
            .unwrap_or_else(|| "Unknown".into())
    };
    format!(
        "{}  ·  Valid {} – {}",
        line(&cert.cipher),
        date(cert.valid_from),
        date(cert.valid_to)
    )
}

impl BrowserApp {
    pub(in crate::browser) fn refresh_location(&mut self) {
        if let Some(tab) = self.active_tab() {
            if self.chrome.location.raw != tab.url {
                let next = Location::new(&tab.url, &self.favorites_base_url, &self.playground_url);
                if self.chrome.location.origin != next.origin
                    && matches!(self.chrome.panel, Some(Panel::Site(_)))
                {
                    self.chrome.panel = None;
                }
                self.chrome.location = next;
            }
        }
    }
    pub(in crate::browser) fn current_address(&self) -> String {
        let Some(tab) = self.active_tab() else {
            return String::new();
        };
        if tab.url == self.chrome.location.raw {
            return self.chrome.location.address.clone();
        }
        Location::new(&tab.url, &self.favorites_base_url, &self.playground_url).address
    }
    pub(super) fn presentation(&self) -> Presentation {
        self.active_tab()
            .map(|t| self.chrome.location.presentation(t))
            .unwrap_or(Presentation {
                icon: IconName::Search,
                title: "No website open",
                detail: "",
                warning: false,
            })
    }
    pub(in crate::browser) fn status_identity(&self, cx: &App) -> (String, IconName, Hsla) {
        let page = self.presentation();
        let loc = &self.chrome.location;
        let prefix = if self.active_tab().is_some_and(|t| t.is_inprivate) {
            "InPrivate · "
        } else {
            ""
        };
        let label = if loc.web() && loc.host.len() > 36 {
            format!("…{}", &loc.host[loc.host.len() - 34..])
        } else {
            loc.origin.clone()
        };
        (
            format!("{prefix}{label}"),
            page.icon,
            if page.warning {
                page.color(cx)
            } else {
                cx.theme().muted_foreground
            },
        )
    }
    pub(in crate::browser) fn dismiss_site(&mut self, cx: &mut Context<Self>) {
        if matches!(self.chrome.panel, Some(Panel::Site(_))) {
            self.chrome.panel = None;
            cx.notify();
        }
    }
    pub(in crate::browser) fn open_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_panel(window, cx);
        self.refresh_location();
        let Some(tab) = self.active_tab() else {
            return;
        };
        let id = tab.id;
        let document = tab.evidence.document;
        let read = !tab.loading
            && tab.creation_error.is_none()
            && self.chrome.location.web()
            && !matches!(
                tab.evidence.connection,
                Connection::Failed | Connection::CertificateError
            );
        self.chrome.request = self.chrome.request.wrapping_add(1);
        let request = self.chrome.request;
        let permissions = if !read {
            Permissions::NotApplicable
        } else if self.webview_host.as_ref().is_some_and(|h| {
            h.read_site_permissions(id, request, self.chrome.location.origin.clone())
        }) {
            Permissions::Waiting
        } else {
            Permissions::Unavailable
        };
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.chrome.panel = Some(Panel::Site(SitePanel {
            id,
            focus,
            document,
            request,
            permissions,
            details: false,
            header: wrap_origin(&self.chrome.location.origin, window),
        }));
    }
    pub(in crate::browser) fn permissions_read(
        &mut self,
        id: TabId,
        request: u64,
        origin: String,
        permissions: Option<Vec<Permission>>,
        cx: &mut Context<Self>,
    ) {
        let doc = self.active_tab().map(|t| t.evidence.document);
        let Some(Panel::Site(panel)) = &mut self.chrome.panel else {
            return;
        };
        if panel.id == id
            && self.active_tab_id == id
            && doc == Some(panel.document)
            && panel.request == request
            && origin == self.chrome.location.origin
        {
            panel.permissions = permissions
                .map(Permissions::Read)
                .unwrap_or(Permissions::Unavailable);
            cx.notify();
        }
    }
    fn agent_permission(&self, tab: &TabState) -> &'static str {
        if tab.is_inprivate {
            return "Unavailable in InPrivate";
        }
        let scope = self.tab_site_scope(tab);
        let settings = &self.settings;
        if [&scope, &tab.origin]
            .iter()
            .any(|key| settings.denied_origins.contains(*key))
        {
            return "Blocked for this site";
        }
        if tab.needs_site_access() {
            return "Enable site tools on the page";
        }
        if tab.tools.is_empty() {
            return "No tools reported";
        }
        if [&scope, &tab.origin]
            .iter()
            .any(|key| settings.approved_origins.contains(*key))
        {
            return "Saved approval for this site";
        }
        if settings.auto_approve_readonly {
            "Read-only tools can run automatically"
        } else {
            "Ask before running tools"
        }
    }
    pub(super) fn render_site(&self, panel: &SitePanel, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let page = self.presentation();
        let loc = &self.chrome.location;
        let Some(tab) = self
            .active_tab()
            .filter(|t| t.id == panel.id && t.evidence.document == panel.document)
        else {
            return div().into_any_element();
        };
        let cert = match &tab.evidence.connection {
            Connection::Encrypted(cert)
            | Connection::Degraded {
                certificate: Some(cert),
                ..
            } if !tab.loading => Some(cert),
            _ => None,
        };
        let details = cert.is_some() && panel.details;
        let permissions = match &panel.permissions {
            Permissions::Read(v) if v.is_empty() => "No saved site exceptions".to_owned(),
            Permissions::Read(v) => v
                .iter()
                .map(|p| {
                    format!(
                        "{} {}",
                        p.name,
                        if p.allowed { "allowed" } else { "blocked" }
                    )
                })
                .collect::<Vec<_>>()
                .join(" · "),
            Permissions::Waiting => "Reading site permissions…".into(),
            Permissions::Unavailable => "Saved decisions unavailable".into(),
            Permissions::NotApplicable => "No active website permissions to show".into(),
        };
        let count = tab.tools.len();
        let agent = if tab.is_inprivate {
            "WebMCP".into()
        } else {
            format!(
                "WebMCP  ·  {count} {}",
                if count == 1 { "tool" } else { "tools" }
            )
        };
        let origin = loc.origin.clone();
        let show_permissions = !matches!(panel.permissions, Permissions::NotApplicable);
        let show_tools = loc.kind != Kind::Blank
            && loc.kind != Kind::File
            && !matches!(
                tab.evidence.connection,
                Connection::Failed | Connection::CertificateError
            );
        let muted = theme.muted_foreground;
        let body = div()
            .id("site-info-body")
            .role(Role::Dialog)
            .aria_label(format!("Site information · {}", loc.origin))
            .tab_group()
            .tab_stop(false)
            .flex()
            .flex_col()
            .w_full()
            .flex_none()
            .pb(px(if show_tools { 15. } else { 5. }))
            .text_size(px(13.))
            .line_height(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(15.))
                    .min_h(px(48.))
                    .py(px(9.))
                    .flex_none()
                    .child(
                        Icon::new(page.icon)
                            .size(px(17.))
                            .text_color(page.color(cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(if loc.origin.len() > 26 { 14. } else { 15. }))
                            .line_height(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(panel.header.clone()),
                    )
                    .when(loc.web(), |d| {
                        d.child(
                            Button::new("copy-origin")
                                .xsmall()
                                .ghost()
                                .icon(IconName::Copy)
                                .tooltip("Copy origin")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        origin.clone(),
                                    ));
                                    this.set_status_toast("Origin copied", false, cx);
                                })),
                        )
                    })
                    .child(
                        Button::new("close-site")
                            .xsmall()
                            .ghost()
                            .icon(IconName::X)
                            .tooltip("Close")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dismiss_panel(window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .mx(px(15.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(page.color(cx))
                            .child(page.title),
                    )
                    .child(div().mt(px(3.)).text_color(muted).child(page.detail))
                    .when_some(cert, |d, cert| {
                        d.child(
                            div()
                                .id("show-cert")
                                .mt(px(7.))
                                .h(px(26.))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_color(theme.primary)
                                .cursor_pointer()
                                .role(Role::Button)
                                .aria_label("Certificate details")
                                .aria_expanded(details)
                                .tab_index(0)
                                .focus_visible(|d| d.bg(theme.primary.opacity(0.13)))
                                .hover(|d| d.bg(theme.secondary))
                                .child(
                                    Icon::new(if details {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    })
                                    .size(px(14.)),
                                )
                                .child("Certificate")
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .truncate()
                                        .child(line(&cert.protocol)),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(Panel::Site(p)) = &mut this.chrome.panel {
                                        p.details = !p.details;
                                        cx.notify();
                                    }
                                })),
                        )
                        .when(details, |d| {
                            d.child(
                                div()
                                    .id("certificate-fields")
                                    .max_h(px(92.))
                                    .overflow_y_scroll()
                                    .mt(px(6.))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(theme.secondary)
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .child(format!("Issued to {}", line(&cert.subject)))
                                    .child(div().child(format!("Issued by {}", line(&cert.issuer))))
                                    .child(div().child(cert_line(cert))),
                            )
                        })
                    }),
            )
            .when(show_permissions, |b| {
                b.child(
                    div()
                        .mx(px(15.))
                        .py(px(10.))
                        .border_t_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child("Website permissions"),
                        )
                        .child(
                            div()
                                .id("permission-summary")
                                .max_h(px(36.))
                                .overflow_y_scroll()
                                .text_color(muted)
                                .child(permissions),
                        ),
                )
            })
            .when(show_tools, |b| {
                b.child(
                    div()
                        .mx(px(15.))
                        .pt(px(9.))
                        .border_t_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().font_weight(FontWeight::MEDIUM).child(agent))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .when(!tab.is_inprivate, |d| {
                                            d.child(
                                                Button::new("site-tools")
                                                    .xsmall()
                                                    .ghost()
                                                    .label("Page tools")
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.dismiss_panel(window, cx);
                                                            this.inspector_open = true;
                                                            this.show_drawer(DrawerTab::Tools);
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                        })
                                        .child(
                                            Button::new("site-access")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Settings)
                                                .tooltip("WebMCP settings")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.dismiss_panel(window, cx);
                                                    this.open_settings_section(
                                                        SettingsSection::WebMcp,
                                                        cx,
                                                    );
                                                })),
                                        ),
                                ),
                        )
                        .child(div().text_color(muted).child(self.agent_permission(tab))),
                )
            });
        body.focus_trap("site-info-body", &panel.focus)
            .into_any_element()
    }
}

// Keep the full authority visible, even for long subdomains. The exact
// serialized origin (without presentation line breaks) is used for Copy.
fn wrap_origin(origin: &str, window: &Window) -> String {
    // Measured once on opening. Prefer breaking at a DNS label, but never
    // allow a single unbroken label to cover Copy or lose the final suffix.
    let mut style = window.text_style();
    style.font_weight = FontWeight::SEMIBOLD;
    let size = if origin.len() > 26 { 14. } else { 15. };
    let shaped = window.text_system().shape_line(
        origin.to_owned().into(),
        px(size),
        &[style.to_run(origin.len())],
        None,
    );
    let mut start = 0;
    let mut output = String::new();
    while let Some(limit) = shaped.index_for_x(shaped.x_for_index(start) + px(232.)) {
        if limit <= start || !origin.is_char_boundary(limit) {
            break;
        }
        let end = origin[start..limit]
            .rfind('.')
            .filter(|&i| i > (limit - start) / 2)
            .map_or(limit, |i| start + i + 1);
        output.push_str(&origin[start..end]);
        output.push('\n');
        start = end;
    }
    output.push_str(&origin[start..]);
    output
}

#[cfg(test)]
mod tests {
    use super::{Connection, Evidence, Kind, Location};
    #[test]
    fn security_snapshots_are_bound_to_one_document_and_one_origin() {
        let mut evidence = Evidence::default();
        evidence.start(8);
        let url = "https://a.org/first";
        for (ticket, start, source) in [
            (7, url, url),
            (8, "https://b.org/", url),
            (8, url, "http://a.org/"),
            (8, url, "https://a.org:8080/"),
        ] {
            evidence.receive(ticket, url, start, source, Connection::CertificateError);
            assert_eq!(evidence.connection, Connection::Unknown);
        }
        evidence.receive(
            8,
            url,
            url,
            "https://a.org/other#ok",
            Connection::CertificateError,
        );
        assert_eq!(evidence.connection, Connection::CertificateError);
        evidence.start(9);
        assert_eq!(evidence.connection, Connection::Unknown);
    }
    #[test]
    fn url_display_shows_real_authority_without_credentials() {
        let loc = |url| Location::new(url, "http://127.0.0.1:1", "http://127.0.0.1:2/");
        let spoof = loc("https://bank.example:password@other.example:8043/a?b#c");
        assert_eq!(spoof.host, "other.example:8043");
        assert_eq!(spoof.address, "https://other.example:8043/a?b#c");
        assert_eq!(loc("http://[::1]:90/").kind, Kind::Local);
        assert_eq!(loc("http://localhost.example/").kind, Kind::Http);
        assert_eq!(loc("http://127.0.0.1:1/favorites").kind, Kind::Internal);
        assert_eq!(loc("http://127.0.0.1:2/").kind, Kind::Internal);
        assert_eq!(loc("file:///C:/test.txt").kind, Kind::File);
        assert_eq!(loc(webview_host::canvas::CANVAS).kind, Kind::Canvas);
        assert_eq!(
            loc("https://canvas.ternlet.invalid.example/").kind,
            Kind::Https
        );
    }
}
