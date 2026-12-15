//! Windows Edge WebView2 COM host for `mcpbrowser`.
//!
//! All WebView2 COM interfaces live strictly on the Win32 UI thread (the same
//! foreground thread GPUI renders on). Events are emitted over an unbounded
//! channel whose receiver can be `.await`ed directly inside GPUI's foreground
//! executor.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::{Context, Result};
use tokio::sync::mpsc;
use webmcp_protocol::{BridgeConfig, BridgeToHostMessage, HostToBridgeMessage, TabId};

/// Pixel bounds (physical pixels relative to parent HWND client area).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Global browser shortcuts intercepted from WebView2 (or triggered via GPUI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserShortcut {
    CommandPalette,
    FocusUrlBar,
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    SelectTab(usize),
    Back,
    Forward,
    Reload,
    FocusAgent,
    OpenTools,
    ToggleDock,
    OpenDevTools,
}

/// Events emitted by the WebView2 host back to the GPUI application.
#[derive(Debug, Clone)]
pub enum HostEvent {
    EnvironmentReady,
    EnvironmentError(String),
    TabReady {
        tab_id: TabId,
    },
    NavigationStarting {
        tab_id: TabId,
        url: String,
    },
    NavigationCompleted {
        tab_id: TabId,
        success: bool,
    },
    SourceChanged {
        tab_id: TabId,
        url: String,
    },
    TitleChanged {
        tab_id: TabId,
        title: String,
    },
    HistoryChanged {
        tab_id: TabId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    NewWindowRequested {
        source_tab_id: TabId,
        url: String,
    },
    BridgeMessage {
        tab_id: TabId,
        message: BridgeToHostMessage,
    },
    CdpResult {
        tab_id: TabId,
        request_id: String,
        method: String,
        result: std::result::Result<String, String>,
    },
    AcceleratorShortcut(BrowserShortcut),
    TabError {
        tab_id: TabId,
        message: String,
    },
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT, CreateCoreWebView2EnvironmentWithOptions,
        ICoreWebView2, ICoreWebView2_13, ICoreWebView2Controller, ICoreWebView2Environment,
        ICoreWebView2EnvironmentOptions,
    };
    use webview2_com::{
        AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
        CallDevToolsProtocolMethodCompletedHandler, CoreWebView2EnvironmentOptions,
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, DocumentTitleChangedEventHandler,
        HistoryChangedEventHandler, NavigationCompletedEventHandler,
        NavigationStartingEventHandler, NewWindowRequestedEventHandler, SourceChangedEventHandler,
        WebMessageReceivedEventHandler, take_pwstr,
    };
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, SetFocus, VK_CONTROL, VK_F5, VK_F12, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT,
        VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SendMessageW,
        WM_SETICON,
    };
    use windows_core::{HSTRING, Interface, PCWSTR, PWSTR};

    struct PendingTab {
        tab_id: TabId,
        initial_url: String,
    }

    struct LiveTab {
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
    }

    struct HostInner {
        parent_hwnd: HWND,
        config: BridgeConfig,
        dark_mode: bool,
        native_webmcp_flag_active: bool,
        environment: Option<ICoreWebView2Environment>,
        tabs: HashMap<TabId, LiveTab>,
        pending_tabs: Vec<PendingTab>,
        active_tab: Option<TabId>,
        last_bounds: PhysicalRect,
        viewport_visible: bool,
        event_tx: mpsc::UnboundedSender<HostEvent>,
    }

    /// UI-thread handle managing one WebView2 environment and multiple tab controllers.
    #[derive(Clone)]
    pub struct WebViewHost {
        inner: Rc<RefCell<HostInner>>,
    }

    impl WebViewHost {
        /// Create a new WebView2 environment asynchronously bound to `parent_hwnd`.
        pub fn new(
            parent_hwnd_raw: *mut c_void,
            user_data_dir: PathBuf,
            config: BridgeConfig,
        ) -> Result<(Self, mpsc::UnboundedReceiver<HostEvent>)> {
            let (event_tx, event_rx) = mpsc::unbounded_channel();
            let parent_hwnd = HWND(parent_hwnd_raw);
            apply_window_icon(parent_hwnd);

            let inner = Rc::new(RefCell::new(HostInner {
                parent_hwnd,
                config: config.clone(),
                dark_mode: true,
                native_webmcp_flag_active: config.enable_native_webmcp_flag,
                environment: None,
                tabs: HashMap::new(),
                pending_tabs: Vec::new(),
                active_tab: None,
                last_bounds: PhysicalRect::default(),
                viewport_visible: true,
                event_tx: event_tx.clone(),
            }));

            let _ = std::fs::create_dir_all(&user_data_dir);
            let user_data_hstring = HSTRING::from(user_data_dir.to_string_lossy().as_ref());

            let options = CoreWebView2EnvironmentOptions::default();
            if config.enable_native_webmcp_flag {
                unsafe {
                    options.set_additional_browser_arguments(
                        "--enable-features=WebMCPTesting".to_string(),
                    );
                }
            }
            let options_iface: ICoreWebView2EnvironmentOptions = options.into();

            let inner_for_env = inner.clone();
            let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |result, environment| {
                    if let Err(err) = result {
                        let _ = inner_for_env
                            .borrow()
                            .event_tx
                            .send(HostEvent::EnvironmentError(err.to_string()));
                        return Ok(());
                    }

                    let Some(env) = environment else {
                        let _ = inner_for_env.borrow().event_tx.send(
                            HostEvent::EnvironmentError(
                                "WebView2 environment returned None".to_string(),
                            ),
                        );
                        return Ok(());
                    };

                    let pending: Vec<PendingTab> = {
                        let mut guard = inner_for_env.borrow_mut();
                        guard.environment = Some(env.clone());
                        let _ = guard.event_tx.send(HostEvent::EnvironmentReady);
                        std::mem::take(&mut guard.pending_tabs)
                    };

                    for req in pending {
                        spawn_tab_controller(inner_for_env.clone(), &env, req.tab_id, req.initial_url);
                    }

                    Ok(())
                },
            ));

            unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    PCWSTR(user_data_hstring.as_ptr()),
                    &options_iface,
                    &handler,
                )
                .context("CreateCoreWebView2EnvironmentWithOptions failed")?;
            }

            Ok((Self { inner }, event_rx))
        }

        /// Create a new WebView2 controller for `tab_id` and navigate to `initial_url`.
        pub fn create_tab(&self, tab_id: TabId, initial_url: String) {
            let env_opt = {
                let mut guard = self.inner.borrow_mut();
                if guard.active_tab.is_none() {
                    guard.active_tab = Some(tab_id);
                }
                if let Some(env) = guard.environment.clone() {
                    Some(env)
                } else {
                    guard.pending_tabs.push(PendingTab {
                        tab_id,
                        initial_url: initial_url.clone(),
                    });
                    None
                }
            };

            if let Some(env) = env_opt {
                spawn_tab_controller(self.inner.clone(), &env, tab_id, initial_url);
            }
        }

        /// Switch the visible WebView2 controller to `tab_id`.
        pub fn set_active_tab(&self, tab_id: TabId) {
            let mut guard = self.inner.borrow_mut();
            guard.active_tab = Some(tab_id);
            let visible = guard.viewport_visible;
            let bounds = guard.last_bounds;
            for (&id, tab) in &guard.tabs {
                let show = visible && id == tab_id;
                unsafe {
                    let _ = tab.controller.SetIsVisible(show);
                    if show && bounds.width > 0 && bounds.height > 0 {
                        let _ = tab.controller.SetBounds(to_rect(bounds));
                    }
                }
            }
        }

        /// Close and destroy the WebView2 controller for `tab_id`.
        pub fn close_tab(&self, tab_id: TabId) {
            let mut guard = self.inner.borrow_mut();
            guard.pending_tabs.retain(|t| t.tab_id != tab_id);
            if let Some(tab) = guard.tabs.remove(&tab_id) {
                unsafe {
                    let _ = tab.controller.Close();
                }
            }
            if guard.active_tab == Some(tab_id) {
                guard.active_tab = None;
            }
        }

        /// Synchronize the active tab's child HWND bounds to match the GPUI viewport rect.
        pub fn set_bounds(&self, bounds: PhysicalRect) {
            let mut guard = self.inner.borrow_mut();
            if guard.last_bounds == bounds {
                return;
            }
            guard.last_bounds = bounds;
            if let Some(active) = guard.active_tab {
                if let Some(tab) = guard.tabs.get(&active) {
                    if bounds.width > 0 && bounds.height > 0 {
                        unsafe {
                            let _ = tab.controller.SetBounds(to_rect(bounds));
                        }
                    }
                }
            }
        }

        /// Temporarily hide/show the active WebView2 controller (e.g., if a modal opens).
        pub fn set_viewport_visible(&self, visible: bool) {
            let mut guard = self.inner.borrow_mut();
            if guard.viewport_visible == visible {
                return;
            }
            guard.viewport_visible = visible;
            let active = guard.active_tab;
            for (&id, tab) in &guard.tabs {
                unsafe {
                    let _ = tab.controller.SetIsVisible(visible && Some(id) == active);
                }
            }
        }

        pub fn navigate(&self, tab_id: TabId, url: &str) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                let h = HSTRING::from(url);
                unsafe {
                    if let Err(err) = tab.webview.Navigate(PCWSTR(h.as_ptr())) {
                        let _ = guard.event_tx.send(HostEvent::TabError {
                            tab_id,
                            message: format!("Navigate failed: {err}"),
                        });
                    }
                }
            }
        }

        pub fn go_back(&self, tab_id: TabId) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.GoBack();
                }
            }
        }

        pub fn go_forward(&self, tab_id: TabId) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.GoForward();
                }
            }
        }

        pub fn reload(&self, tab_id: TabId) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.Reload();
                }
            }
        }

        pub fn open_devtools(&self, tab_id: TabId) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.OpenDevToolsWindow();
                }
            }
        }

        /// Returns whether the active WebView2 environment was created with
        /// `--enable-features=WebMCPTesting`.
        pub fn native_webmcp_flag_active(&self) -> bool {
            self.inner.borrow().native_webmcp_flag_active
        }

        /// Execute a Chrome DevTools Protocol (CDP) method on `tab_id` asynchronously.
        /// Result arrives via `HostEvent::CdpResult`.
        pub fn call_devtools_protocol_method(
            &self,
            tab_id: TabId,
            request_id: String,
            method: &str,
            params_json: &str,
        ) {
            let guard = self.inner.borrow();
            let tx = guard.event_tx.clone();
            let Some(tab) = guard.tabs.get(&tab_id) else {
                let _ = tx.send(HostEvent::CdpResult {
                    tab_id,
                    request_id,
                    method: method.to_string(),
                    result: Err(format!("Tab {tab_id} is not ready")),
                });
                return;
            };

            let method_owned = method.to_string();
            let method_h = HSTRING::from(method);
            let params_h = HSTRING::from(params_json);
            let req_id_cb = request_id.clone();
            let method_cb = method_owned.clone();

            let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |res, result_json| {
                    let payload = match res {
                        Ok(()) => Ok(result_json),
                        Err(err) => Err(err.to_string()),
                    };
                    let _ = tx.send(HostEvent::CdpResult {
                        tab_id,
                        request_id: req_id_cb,
                        method: method_cb,
                        result: payload,
                    });
                    Ok(())
                },
            ));

            unsafe {
                if let Err(err) = tab.webview.CallDevToolsProtocolMethod(
                    PCWSTR(method_h.as_ptr()),
                    PCWSTR(params_h.as_ptr()),
                    &handler,
                ) {
                    let _ = guard.event_tx.send(HostEvent::CdpResult {
                        tab_id,
                        request_id,
                        method: method_owned,
                        result: Err(err.to_string()),
                    });
                }
            }
        }

        /// Send a structured `HostToBridgeMessage` to the injected JS WebMCP runtime.
        pub fn send_bridge_message(&self, tab_id: TabId, msg: &HostToBridgeMessage) -> Result<()> {
            let json = serde_json::to_string(msg)?;
            let guard = self.inner.borrow();
            let Some(tab) = guard.tabs.get(&tab_id) else {
                anyhow::bail!("Tab {tab_id} is not initialized yet");
            };
            let h = HSTRING::from(json.as_str());
            unsafe {
                tab.webview
                    .PostWebMessageAsJson(PCWSTR(h.as_ptr()))
                    .context("PostWebMessageAsJson failed")?;
            }
            Ok(())
        }

        /// Return Win32 focus from the WebView2 child HWND back to the parent GPUI window.
        pub fn focus_host_window(&self) {
            let parent_hwnd = self.inner.borrow().parent_hwnd;
            unsafe {
                let _ = SetFocus(Some(parent_hwnd));
            }
        }

        /// Synchronize Windows DWM dark border and WebView2 `prefers-color-scheme` across all tabs.
        pub fn set_color_scheme(&self, dark: bool) {
            let (parent_hwnd, webviews): (HWND, Vec<ICoreWebView2>) = {
                let mut guard = self.inner.borrow_mut();
                guard.dark_mode = dark;
                (
                    guard.parent_hwnd,
                    guard.tabs.values().map(|t| t.webview.clone()).collect(),
                )
            };
            apply_dwm_dark_mode(parent_hwnd, dark);
            for wv in webviews {
                apply_webview_color_scheme(&wv, dark);
            }
        }

        /// Update bridge compatibility settings and broadcast to all live tabs.
        pub fn update_bridge_config(&self, config: BridgeConfig) {
            let msg = HostToBridgeMessage::UpdateConfig {
                enable_legacy_navigator_compat: config.enable_legacy_navigator_compat,
                enable_declarative_forms: config.enable_declarative_forms,
            };
            let tab_ids: Vec<TabId> = {
                let mut guard = self.inner.borrow_mut();
                guard.config = config;
                guard.tabs.keys().copied().collect()
            };
            for tab_id in tab_ids {
                let _ = self.send_bridge_message(tab_id, &msg);
            }
        }
    }

    fn to_rect(b: PhysicalRect) -> RECT {
        RECT {
            left: b.x,
            top: b.y,
            right: b.x + b.width,
            bottom: b.y + b.height,
        }
    }

    fn spawn_tab_controller(
        inner: Rc<RefCell<HostInner>>,
        env: &ICoreWebView2Environment,
        tab_id: TabId,
        initial_url: String,
    ) {
        let parent_hwnd = inner.borrow().parent_hwnd;
        let inner_cb = inner.clone();

        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                if let Err(err) = result {
                    let _ = inner_cb.borrow().event_tx.send(HostEvent::TabError {
                        tab_id,
                        message: format!("CreateCoreWebView2Controller failed: {err}"),
                    });
                    return Ok(());
                }

                let Some(controller) = controller else {
                    let _ = inner_cb.borrow().event_tx.send(HostEvent::TabError {
                        tab_id,
                        message: "WebView2 controller returned None".to_string(),
                    });
                    return Ok(());
                };

                let webview = match unsafe { controller.CoreWebView2() } {
                    Ok(wv) => wv,
                    Err(err) => {
                        let _ = inner_cb.borrow().event_tx.send(HostEvent::TabError {
                            tab_id,
                            message: format!("CoreWebView2() failed: {err}"),
                        });
                        return Ok(());
                    }
                };

                configure_webview(&webview);
                let dark_mode = inner_cb.borrow().dark_mode;
                apply_webview_color_scheme(&webview, dark_mode);
                attach_controller_events(inner_cb.clone(), &controller);
                attach_webview_events(inner_cb.clone(), tab_id, &webview);

                let (is_active, bounds, config, event_tx) = {
                    let mut guard = inner_cb.borrow_mut();
                    let is_active = guard.viewport_visible && guard.active_tab == Some(tab_id);
                    let bounds = guard.last_bounds;
                    let config = guard.config.clone();
                    let tx = guard.event_tx.clone();
                    guard.tabs.insert(
                        tab_id,
                        LiveTab {
                            controller: controller.clone(),
                            webview: webview.clone(),
                        },
                    );
                    (is_active, bounds, config, tx)
                };

                unsafe {
                    if bounds.width > 0 && bounds.height > 0 {
                        let _ = controller.SetBounds(to_rect(bounds));
                    }
                    let _ = controller.SetIsVisible(is_active);
                }

                // Inject the WebMCP JS bridge BEFORE navigating to the initial URL.
                let init_script = webmcp_bridge_js::build_init_script(&config);
                let init_script_h = HSTRING::from(init_script.as_str());
                let webview_for_nav = webview.clone();
                let url_for_nav = initial_url.clone();
                let tx_for_script = event_tx.clone();

                let script_handler =
                    AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                        move |res, _script_id| {
                            if let Err(err) = res {
                                let _ = tx_for_script.send(HostEvent::TabError {
                                    tab_id,
                                    message: format!(
                                        "AddScriptToExecuteOnDocumentCreated failed: {err}"
                                    ),
                                });
                            }
                            let _ = tx_for_script.send(HostEvent::TabReady { tab_id });
                            if !url_for_nav.is_empty() {
                                let h = HSTRING::from(url_for_nav.as_str());
                                unsafe {
                                    let _ = webview_for_nav.Navigate(PCWSTR(h.as_ptr()));
                                }
                            }
                            Ok(())
                        },
                    ));

                unsafe {
                    let _ = webview.AddScriptToExecuteOnDocumentCreated(
                        PCWSTR(init_script_h.as_ptr()),
                        &script_handler,
                    );
                }

                Ok(())
            },
        ));

        unsafe {
            if let Err(err) = env.CreateCoreWebView2Controller(parent_hwnd, &handler) {
                let _ = inner.borrow().event_tx.send(HostEvent::TabError {
                    tab_id,
                    message: format!("CreateCoreWebView2Controller call failed: {err}"),
                });
            }
        }
    }

    fn apply_window_icon(hwnd: HWND) {
        unsafe {
            let Ok(hinstance) = GetModuleHandleW(PCWSTR::null()) else {
                return;
            };
            // `winresource` embeds the primary application icon at resource ID 1.
            let icon_res = PCWSTR(1usize as *const u16);
            if let Ok(big) = LoadImageW(
                Some(hinstance.into()),
                icon_res,
                IMAGE_ICON,
                32,
                32,
                LR_SHARED | LR_DEFAULTSIZE,
            ) {
                if !big.is_invalid() {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(ICON_BIG as usize)),
                        Some(LPARAM(big.0 as isize)),
                    );
                }
            }
            if let Ok(small) = LoadImageW(
                Some(hinstance.into()),
                icon_res,
                IMAGE_ICON,
                16,
                16,
                LR_SHARED,
            ) {
                if !small.is_invalid() {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(ICON_SMALL as usize)),
                        Some(LPARAM(small.0 as isize)),
                    );
                }
            }
        }
    }

    fn apply_dwm_dark_mode(hwnd: HWND, dark: bool) {
        let value = windows_core::BOOL::from(dark);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&value as *const windows_core::BOOL).cast(),
                std::mem::size_of::<windows_core::BOOL>() as u32,
            );
        }
    }

    fn apply_webview_color_scheme(webview: &ICoreWebView2, dark: bool) {
        let scheme = if dark {
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
        } else {
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT
        };
        if let Ok(wv13) = webview.cast::<ICoreWebView2_13>() {
            if let Ok(profile) = unsafe { wv13.Profile() } {
                let _ = unsafe { profile.SetPreferredColorScheme(scheme) };
            }
        }
    }

    fn attach_controller_events(
        inner: Rc<RefCell<HostInner>>,
        controller: &ICoreWebView2Controller,
    ) {
        let tx = inner.borrow().event_tx.clone();
        let parent_hwnd = inner.borrow().parent_hwnd;
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_ctrl, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut vkey = 0u32;
            unsafe {
                if args.KeyEventKind(&mut kind).is_err() || args.VirtualKey(&mut vkey).is_err() {
                    return Ok(());
                }
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }

            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;

            let shortcut = map_virtual_key_to_shortcut(vkey, ctrl, shift, alt);
            if let Some(sc) = shortcut {
                let _ = unsafe { args.SetHandled(true) };
                if matches!(
                    sc,
                    BrowserShortcut::CommandPalette
                        | BrowserShortcut::FocusUrlBar
                        | BrowserShortcut::FocusAgent
                        | BrowserShortcut::OpenTools
                        | BrowserShortcut::ToggleDock
                ) {
                    unsafe {
                        let _ = SetFocus(Some(parent_hwnd));
                    }
                }
                let _ = tx.send(HostEvent::AcceleratorShortcut(sc));
            }
            Ok(())
        }));

        let mut token = 0i64;
        unsafe {
            let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
        }
    }

    pub(super) fn map_virtual_key_to_shortcut(
        vkey: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> Option<BrowserShortcut> {
        // Function keys
        if !ctrl && !alt && !shift {
            if vkey == VK_F5.0 as u32 {
                return Some(BrowserShortcut::Reload);
            }
            if vkey == VK_F12.0 as u32 {
                return Some(BrowserShortcut::OpenDevTools);
            }
        }

        // Alt navigation shortcuts
        if alt && !ctrl && !shift {
            if vkey == VK_LEFT.0 as u32 {
                return Some(BrowserShortcut::Back);
            }
            if vkey == VK_RIGHT.0 as u32 {
                return Some(BrowserShortcut::Forward);
            }
            if vkey == b'D' as u32 {
                return Some(BrowserShortcut::FocusUrlBar);
            }
        }

        // Ctrl / Ctrl+Shift browser & AI shortcuts
        if ctrl && !alt {
            if vkey == VK_TAB.0 as u32 {
                return Some(if shift {
                    BrowserShortcut::PrevTab
                } else {
                    BrowserShortcut::NextTab
                });
            }
            if !shift && (b'1' as u32..=b'9' as u32).contains(&vkey) {
                return Some(BrowserShortcut::SelectTab((vkey - b'1' as u32) as usize));
            }
            match (vkey, shift) {
                (k, false) if k == b'K' as u32 => return Some(BrowserShortcut::CommandPalette),
                (k, false) if k == b'L' as u32 => return Some(BrowserShortcut::FocusUrlBar),
                (k, false) if k == b'T' as u32 => return Some(BrowserShortcut::NewTab),
                (k, false) if k == b'W' as u32 => return Some(BrowserShortcut::CloseTab),
                (k, false) if k == b'R' as u32 => return Some(BrowserShortcut::Reload),
                (k, false) if k == b'B' as u32 => return Some(BrowserShortcut::ToggleDock),
                (k, false) if k == b'I' as u32 => return Some(BrowserShortcut::FocusAgent),
                (k, true) if k == b'I' as u32 => return Some(BrowserShortcut::OpenTools),
                _ => {}
            }
        }

        None
    }

    fn configure_webview(webview: &ICoreWebView2) {
        unsafe {
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetAreDevToolsEnabled(true);
                let _ = settings.SetIsScriptEnabled(true);
                let _ = settings.SetIsWebMessageEnabled(true);
                let _ = settings.SetIsStatusBarEnabled(false);
                let _ = settings.SetAreDefaultContextMenusEnabled(true);
            }
        }
    }

    fn attach_webview_events(
        inner: Rc<RefCell<HostInner>>,
        tab_id: TabId,
        webview: &ICoreWebView2,
    ) {
        let tx = inner.borrow().event_tx.clone();

        // 1. WebMessageReceived (JS Bridge -> Rust)
        {
            let tx = tx.clone();
            let handler = WebMessageReceivedEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut raw = PWSTR::null();
                if unsafe { args.WebMessageAsJson(&mut raw) }.is_ok() {
                    let json = take_pwstr(raw);
                    match serde_json::from_str::<BridgeToHostMessage>(&json) {
                        Ok(message) => {
                            let _ = tx.send(HostEvent::BridgeMessage { tab_id, message });
                        }
                        Err(err) => {
                            tracing::debug!(
                                "Ignoring non-bridge WebMessage on {tab_id}: {err} (raw: {json})"
                            );
                        }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_WebMessageReceived(&handler, &mut token);
            }
        }

        // 2. NavigationStarting
        {
            let tx = tx.clone();
            let handler = NavigationStartingEventHandler::create(Box::new(move |_wv, args| {
                if let Some(args) = args {
                    let mut raw = PWSTR::null();
                    if unsafe { args.Uri(&mut raw) }.is_ok() {
                        let url = take_pwstr(raw);
                        let _ = tx.send(HostEvent::NavigationStarting { tab_id, url });
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NavigationStarting(&handler, &mut token);
            }
        }

        // 3. NavigationCompleted
        {
            let tx = tx.clone();
            let handler = NavigationCompletedEventHandler::create(Box::new(move |_wv, args| {
                let mut success = false;
                if let Some(args) = args {
                    let mut ok = windows_core::BOOL::from(false);
                    if unsafe { args.IsSuccess(&mut ok) }.is_ok() {
                        success = ok.as_bool();
                    }
                }
                let _ = tx.send(HostEvent::NavigationCompleted { tab_id, success });
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NavigationCompleted(&handler, &mut token);
            }
        }

        // 4. SourceChanged
        {
            let tx = tx.clone();
            let handler = SourceChangedEventHandler::create(Box::new(move |wv, _args| {
                if let Some(wv) = wv {
                    let mut raw = PWSTR::null();
                    if unsafe { wv.Source(&mut raw) }.is_ok() {
                        let url = take_pwstr(raw);
                        let _ = tx.send(HostEvent::SourceChanged { tab_id, url });
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_SourceChanged(&handler, &mut token);
            }
        }

        // 5. DocumentTitleChanged
        {
            let tx = tx.clone();
            let handler = DocumentTitleChangedEventHandler::create(Box::new(move |wv, _args| {
                if let Some(wv) = wv {
                    let mut raw = PWSTR::null();
                    if unsafe { wv.DocumentTitle(&mut raw) }.is_ok() {
                        let title = take_pwstr(raw);
                        let _ = tx.send(HostEvent::TitleChanged { tab_id, title });
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_DocumentTitleChanged(&handler, &mut token);
            }
        }

        // 6. HistoryChanged
        {
            let tx = tx.clone();
            let handler = HistoryChangedEventHandler::create(Box::new(move |wv, _args| {
                if let Some(wv) = wv {
                    let mut back = windows_core::BOOL::from(false);
                    let mut fwd = windows_core::BOOL::from(false);
                    let _ = unsafe { wv.CanGoBack(&mut back) };
                    let _ = unsafe { wv.CanGoForward(&mut fwd) };
                    let _ = tx.send(HostEvent::HistoryChanged {
                        tab_id,
                        can_go_back: back.as_bool(),
                        can_go_forward: fwd.as_bool(),
                    });
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_HistoryChanged(&handler, &mut token);
            }
        }

        // 7. NewWindowRequested -> redirect to our browser tab manager
        {
            let tx = tx.clone();
            let handler = NewWindowRequestedEventHandler::create(Box::new(move |_wv, args| {
                if let Some(args) = args {
                    let mut raw = PWSTR::null();
                    if unsafe { args.Uri(&mut raw) }.is_ok() {
                        let url = take_pwstr(raw);
                        let _ = unsafe { args.SetHandled(true) };
                        let _ = tx.send(HostEvent::NewWindowRequested {
                            source_tab_id: tab_id,
                            url,
                        });
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NewWindowRequested(&handler, &mut token);
            }
        }
    }
}

#[cfg(windows)]
pub use win::WebViewHost;

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F5, VK_F12, VK_LEFT, VK_RIGHT, VK_TAB};

    #[test]
    fn shortcut_mapper_handles_browser_and_agent_keys() {
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'K' as u32, true, false, false),
            Some(BrowserShortcut::CommandPalette)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'L' as u32, true, false, false),
            Some(BrowserShortcut::FocusUrlBar)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'D' as u32, false, false, true),
            Some(BrowserShortcut::FocusUrlBar)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'I' as u32, true, false, false),
            Some(BrowserShortcut::FocusAgent)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'I' as u32, true, true, false),
            Some(BrowserShortcut::OpenTools)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(VK_TAB.0 as u32, true, true, false),
            Some(BrowserShortcut::PrevTab)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'3' as u32, true, false, false),
            Some(BrowserShortcut::SelectTab(2))
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(VK_LEFT.0 as u32, false, false, true),
            Some(BrowserShortcut::Back)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(VK_RIGHT.0 as u32, false, false, true),
            Some(BrowserShortcut::Forward)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(VK_F5.0 as u32, false, false, false),
            Some(BrowserShortcut::Reload)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(VK_F12.0 as u32, false, false, false),
            Some(BrowserShortcut::OpenDevTools)
        );
        assert_eq!(
            win::map_virtual_key_to_shortcut(b'A' as u32, true, false, false),
            None
        );
    }
}
