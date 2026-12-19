//! ICoreWebView2Controller::Close tears down the controller immediately,
//! skipping beforeunload. Ask the page to close first. Only the engine's
//! WindowCloseRequested during this individual request authorizes teardown.
//! Never dismiss, handle, or accept a JavaScript dialog on the user's behalf.
use std::{cell::RefCell, rc::Rc};
use tokio::sync::oneshot;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceiver},
    WindowCloseRequestedEventHandler, take_pwstr,
};
use windows_core::{PWSTR, Result, w};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDecision {
    Allow,
    Stay,
    Unavailable,
}

type Sender = Rc<RefCell<Option<oneshot::Sender<CloseDecision>>>>;
fn signal(done: &Sender, decision: CloseDecision) {
    if let Some(tx) = done.borrow_mut().take() {
        let _ = tx.send(decision);
    }
}
pub struct CloseRequest {
    view: ICoreWebView2,
    token: i64,
    dialogs: Option<(ICoreWebView2DevToolsProtocolEventReceiver, i64)>,
    opening: Option<(ICoreWebView2DevToolsProtocolEventReceiver, i64)>,
    result: oneshot::Receiver<CloseDecision>,
}
impl CloseRequest {
    pub(crate) fn new(view: ICoreWebView2, reveal: impl Fn() + 'static) -> Result<Self> {
        let (tx, result) = oneshot::channel();
        let done = Rc::new(RefCell::new(Some(tx)));
        let allowed = done.clone();
        let event = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            signal(&allowed, CloseDecision::Allow);
            Ok(())
        }));
        let mut token = 0;
        unsafe {
            view.add_WindowCloseRequested(&event, &mut token)?;
        }
        let mut request = Self {
            view,
            token,
            dialogs: None,
            opening: None,
            result,
        };
        request.watch_dialogs(done.clone(), reveal)?;
        let completed =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, _| {
                if status.is_err() {
                    signal(&done, CloseDecision::Unavailable);
                }
                Ok(())
            }));
        unsafe {
            request
                .view
                .CallDevToolsProtocolMethod(w!("Page.close"), w!("{}"), &completed)?;
        }
        Ok(request)
    }
    fn watch_dialogs(&mut self, done: Sender, reveal: impl Fn() + 'static) -> Result<()> {
        // A hidden controller's native prompt can be hidden too, leaving
        // the owner disabled. Make the actual page visible for the dialog.
        let receiver = unsafe {
            self.view
                .GetDevToolsProtocolEventReceiver(w!("Page.javascriptDialogOpening"))?
        };
        let event = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, _| {
            reveal();
            Ok(())
        }));
        let mut token = 0;
        unsafe {
            receiver.add_DevToolsProtocolEventReceived(&event, &mut token)?;
        }
        self.opening = Some((receiver, token));
        let receiver = unsafe {
            self.view
                .GetDevToolsProtocolEventReceiver(w!("Page.javascriptDialogClosed"))?
        };
        let event = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut raw = PWSTR::null();
                unsafe {
                    args.ParameterObjectAsJson(&mut raw)?;
                }
                // A dismissed dialog is reason to stop, never reason to close.
                if serde_json::from_str::<serde_json::Value>(&take_pwstr(raw))
                    .is_ok_and(|v| v["result"] == false)
                {
                    signal(&done, CloseDecision::Stay);
                }
            }
            Ok(())
        }));
        let mut token = 0;
        unsafe {
            receiver.add_DevToolsProtocolEventReceived(&event, &mut token)?;
        }
        self.dialogs = Some((receiver, token));
        let callback = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            self.view
                .CallDevToolsProtocolMethod(w!("Page.enable"), w!("{}"), &callback)
        }
    }
    pub async fn wait(mut self) -> CloseDecision {
        (&mut self.result).await.unwrap_or(CloseDecision::Stay)
    }
}
impl Drop for CloseRequest {
    fn drop(&mut self) {
        unsafe {
            let _ = self.view.remove_WindowCloseRequested(self.token);
            if let Some((receiver, token)) = self.opening.take() {
                let _ = receiver.remove_DevToolsProtocolEventReceived(token);
            }
            if let Some((receiver, token)) = self.dialogs.take() {
                let _ = receiver.remove_DevToolsProtocolEventReceived(token);
            }
        }
    }
}
