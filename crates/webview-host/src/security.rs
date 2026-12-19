//! Observe the current main document, never override certificate decisions.
//! This is an in-process WebView2 CDP receiver, independent of page scripts,
//! the WebMCP bridge and any remote debugging port.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Unknown,
    Encrypted(Certificate),
    Degraded {
        mixed: bool,
        certificate: Option<Certificate>,
    },
    CertificateError,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    pub protocol: String,
    pub cipher: String,
    pub issuer: String,
    pub subject: String,
    pub valid_from: i64,
    pub valid_to: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permission {
    pub name: &'static str,
    pub allowed: bool,
}

// Do not retain the certificate chain, raw CDP events or other origins.
// A URL scheme, a successful load and a certificate alone are all
// insufficient for showing a verified encrypted connection.
fn visible_security(json: &str) -> Connection {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(json) else {
        return Connection::Unknown;
    };
    let v = &data["visibleSecurityState"];
    let c = &v["certificateSecurityState"];
    let state = v["securityState"].as_str().unwrap_or("");
    if c["certificateNetworkError"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
    {
        return Connection::CertificateError;
    }
    let certificate = (|| {
        let text = |key: &str| c[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        Some(Certificate {
            protocol: text("protocol")?,
            cipher: text("cipher")?,
            issuer: text("issuer")?,
            subject: c["subjectName"].as_str().unwrap_or("").into(),
            valid_from: c["validFrom"].as_f64()? as i64,
            valid_to: c["validTo"].as_f64()? as i64,
        })
    })();
    let issues = v["securityStateIssueIds"].as_array();
    // Chromium can refresh its built-in network error document without
    // another failed NavigationCompleted (observed for a DNS retry).
    if issues.is_some_and(|list| list.iter().any(|issue| issue == "is-error-page")) {
        return Connection::Failed;
    }
    let mixed = issues.is_some_and(|list| {
        list.iter()
            .filter_map(|s| s.as_str())
            .any(|s| s.contains("mixed-content"))
    });
    let weak = [
        "certificateHasWeakSignature",
        "certificateHasSha1Signature",
        "obsoleteSslProtocol",
        "obsoleteSslKeyExchange",
        "obsoleteSslCipher",
        "obsoleteSslSignature",
    ]
    .iter()
    .any(|key| c[*key] == true)
        || c["modernSSL"] == false;
    if weak
        || issues.is_some_and(|list| !list.is_empty())
        || matches!(state, "insecure" | "insecure-broken" | "neutral")
    {
        return Connection::Degraded { mixed, certificate };
    }
    if state == "secure" && issues.is_some() {
        if let Some(cert) = certificate {
            return Connection::Encrypted(cert);
        }
    }
    Connection::Unknown
}

#[cfg(windows)]
pub(super) mod engine {
    use super::*;
    use crate::{HostEvent, TabId};
    use std::{
        cell::Cell,
        rc::Rc,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tokio::sync::mpsc::UnboundedSender;
    use webview2_com::{
        CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
        GetNonDefaultPermissionSettingsCompletedHandler, Microsoft::Web::WebView2::Win32::*,
        take_pwstr,
    };
    use windows_core::{Interface, PCWSTR, PWSTR, Result, w};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    pub fn problem(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> Connection {
        match status {
            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
            | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
            | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS => {
                Connection::CertificateError
            }
            _ => Connection::Failed,
        }
    }

    fn source(view: &ICoreWebView2) -> Option<String> {
        let mut raw = PWSTR::null();
        unsafe { view.Source(&mut raw) }
            .ok()
            .map(|_| take_pwstr(raw))
    }
    fn call(view: &ICoreWebView2, method: PCWSTR) -> Result<()> {
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|result, _| {
            if let Err(e) = result {
                tracing::debug!("WebView2 security details unavailable: {e}");
            }
            Ok(())
        }));
        unsafe { view.CallDevToolsProtocolMethod(method, w!("{}"), &done) }
    }

    // One observer at most per controller. A new receiver is bound only
    // after navigation succeeds. Security.enable then requests a snapshot
    // of the current page, followed by updates (e.g. mixed subresources).
    #[derive(Default)]
    pub(crate) struct Observer {
        pub document: Rc<Cell<u64>>,
        subscription: Option<(ICoreWebView2DevToolsProtocolEventReceiver, i64)>,
    }
    impl Observer {
        pub fn begin(&mut self, view: Option<&ICoreWebView2>) -> u64 {
            let document = NEXT.fetch_add(1, Ordering::Relaxed);
            self.document.set(document);
            if let Some((receiver, token)) = self.subscription.take() {
                let _ = unsafe { receiver.remove_DevToolsProtocolEventReceived(token) };
                if let Some(view) = view {
                    let _ = call(view, w!("Security.disable"));
                }
            }
            document
        }
        pub fn observe(
            &mut self,
            view: &ICoreWebView2,
            tab_id: TabId,
            tx: UnboundedSender<HostEvent>,
        ) -> Result<()> {
            let Some(url) = source(view).filter(|s| s.starts_with("https://")) else {
                return Ok(());
            };
            let document = self.document.get();
            if document == 0 || self.subscription.is_some() {
                return Ok(());
            }
            let current = self.document.clone();
            let receiver = unsafe {
                view.GetDevToolsProtocolEventReceiver(w!("Security.visibleSecurityStateChanged"))?
            };
            let handler =
                DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |wv, args| {
                    if current.get() != document {
                        return Ok(());
                    }
                    let (Some(wv), Some(args)) = (wv, args) else {
                        return Ok(());
                    };
                    // Include both the completed source and current source. The UI
                    // compares their parsed origins with the live tab independently.
                    let Some(now) = source(&wv) else {
                        return Ok(());
                    };
                    let mut raw = PWSTR::null();
                    if unsafe { args.ParameterObjectAsJson(&mut raw) }.is_ok() {
                        let state = visible_security(&take_pwstr(raw));
                        let _ = tx.send(HostEvent::ConnectionChanged {
                            tab_id,
                            document,
                            initial: url.clone(),
                            source: now,
                            state,
                        });
                    }
                    Ok(())
                }));
            let mut token = 0;
            unsafe {
                receiver.add_DevToolsProtocolEventReceived(&handler, &mut token)?;
            }
            self.subscription = Some((receiver, token));
            call(view, w!("Security.enable"))
        }
    }

    fn read_permissions(
        list: ICoreWebView2PermissionSettingCollectionView,
        origin: &str,
    ) -> Result<Vec<Permission>> {
        let mut count = 0;
        let mut result = Vec::new();
        unsafe {
            list.Count(&mut count)?;
            for i in 0..count {
                let setting = list.GetValueAtIndex(i)?;
                let mut raw = PWSTR::null();
                setting.PermissionOrigin(&mut raw)?;
                if take_pwstr(raw).trim_end_matches('/') != origin {
                    continue;
                }
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                let mut state = COREWEBVIEW2_PERMISSION_STATE::default();
                setting.PermissionKind(&mut kind)?;
                setting.PermissionState(&mut state)?;
                let name = match kind {
                    COREWEBVIEW2_PERMISSION_KIND_CAMERA => "Camera",
                    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => "Microphone",
                    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => "Location",
                    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => "Notifications",
                    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => "Clipboard",
                    COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => "Downloads",
                    COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => "Files",
                    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => "Autoplay",
                    COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => "Window placement",
                    COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => "Sensors",
                    COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => "Local fonts",
                    COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => "MIDI",
                    _ => "Other permission",
                };
                if matches!(
                    state,
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW | COREWEBVIEW2_PERMISSION_STATE_DENY
                ) {
                    result.push(Permission {
                        name,
                        allowed: state == COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                    });
                }
            }
        }
        Ok(result)
    }

    pub(crate) fn permissions(
        view: &ICoreWebView2,
        tab_id: TabId,
        request: u64,
        origin: String,
        tx: UnboundedSender<HostEvent>,
    ) -> Result<()> {
        let profile = unsafe { view.cast::<ICoreWebView2_13>()?.Profile()? }
            .cast::<ICoreWebView2Profile4>()?;
        let done = GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
            move |status, list| {
                let permissions = status
                    .ok()
                    .and(list)
                    .and_then(|list| read_permissions(list, &origin).ok());
                let _ = tx.send(HostEvent::PermissionsRead {
                    tab_id,
                    request,
                    origin,
                    permissions,
                });
                Ok(())
            },
        ));
        unsafe { profile.GetNonDefaultPermissionSettings(&done) }
    }
}

#[cfg(test)]
mod tests {
    use super::{Connection, visible_security};
    use serde_json::json;

    #[test]
    fn only_a_complete_unimpaired_engine_report_is_encrypted() {
        let mut event = json!({"visibleSecurityState":{
            "securityState":"secure","securityStateIssueIds":[],
            "certificateSecurityState":{"protocol":"TLS 1.3","cipher":"AES_128_GCM","issuer":"Test CA",
                "subjectName":"example.org","validFrom":1700000000,"validTo":1900000000,"modernSSL":true}
        }});
        let read = |v: &serde_json::Value| visible_security(&v.to_string());
        assert!(matches!(read(&event), Connection::Encrypted(_)));
        event["visibleSecurityState"]["securityStateIssueIds"] = json!(["mixed-content-displayed"]);
        assert!(matches!(
            read(&event),
            Connection::Degraded { mixed: true, .. }
        ));
        event["visibleSecurityState"]["securityStateIssueIds"] = json!(["is-error-page"]);
        assert_eq!(read(&event), Connection::Failed);
        event["visibleSecurityState"]["securityStateIssueIds"] = json!([]);
        event["visibleSecurityState"]["certificateSecurityState"]["certificateHasWeakSignature"] =
            json!(true);
        assert!(matches!(
            read(&event),
            Connection::Degraded { mixed: false, .. }
        ));
        event["visibleSecurityState"]["certificateSecurityState"]["certificateNetworkError"] =
            json!("net::ERR_CERT_DATE_INVALID");
        assert_eq!(read(&event), Connection::CertificateError);
        event["visibleSecurityState"]["certificateSecurityState"] = json!(null);
        assert_eq!(read(&event), Connection::Unknown);
        assert_eq!(visible_security("bad response"), Connection::Unknown);
        assert_eq!(visible_security("{}"), Connection::Unknown);
    }
}
