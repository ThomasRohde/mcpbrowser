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
use webmcp_protocol::{
    BridgeConfig, BridgeToHostMessage, CookieSameSite, CookieSpec, HostToBridgeMessage, TabId,
};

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
    NewInPrivateTab,
    ReopenClosedTab,
    CloseTab,
    NextTab,
    PrevTab,
    SelectTab(usize),
    Back,
    Forward,
    Reload,
    FindInPage,
    Downloads,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    FocusAgent,
    OpenTools,
    ToggleDock,
    ToggleBookmarksBar,
    OpenDevTools,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    InProgress,
    Completed,
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageContextAction {
    AskAgentSelection(String),
    SummarizePage,
}

/// Native Win32 popup menu entry that floats above WebView2 child HWNDs without airspace clipping.
#[derive(Debug, Clone)]
pub enum NativeMenuItem {
    /// Selectable command item (`id` must be > 0; 0 means cancelled).
    Action {
        id: u32,
        label: String,
        checked: bool,
        enabled: bool,
    },
    /// Disabled section header label.
    Header(String),
    /// Horizontal divider line.
    Separator,
    /// Cascading submenu (used e.g. for bookmark folders).
    Submenu {
        label: String,
        items: Vec<NativeMenuItem>,
    },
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
    FaviconChanged {
        tab_id: TabId,
        png_bytes: Vec<u8>,
    },
    AudioStateChanged {
        tab_id: TabId,
        playing: bool,
    },
    ZoomFactorChanged {
        tab_id: TabId,
        zoom_factor: f64,
    },
    DownloadUpdated {
        id: String,
        filename: String,
        path: String,
        received_bytes: i64,
        total_bytes: i64,
        state: DownloadState,
    },
    ContextMenuAction {
        tab_id: TabId,
        action: PageContextAction,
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
        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
        COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
        COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT, CreateCoreWebView2EnvironmentWithOptions,
        ICoreWebView2, ICoreWebView2_2, ICoreWebView2_4, ICoreWebView2_8, ICoreWebView2_11,
        ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2Controller, ICoreWebView2Environment,
        ICoreWebView2Environment9, ICoreWebView2Environment10, ICoreWebView2EnvironmentOptions,
    };
    use webview2_com::{
        AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
        BytesReceivedChangedEventHandler, CallDevToolsProtocolMethodCompletedHandler,
        ContextMenuRequestedEventHandler, CoreWebView2EnvironmentOptions,
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, CustomItemSelectedEventHandler,
        DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
        ExecuteScriptCompletedHandler, FaviconChangedEventHandler, GetFaviconCompletedHandler,
        HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
        NavigationCompletedEventHandler, NavigationStartingEventHandler,
        NewWindowRequestedEventHandler, SourceChangedEventHandler, StateChangedEventHandler,
        WebMessageReceivedEventHandler, ZoomFactorChangedEventHandler, take_pwstr,
    };
    use windows::Win32::System::Com::IStream;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, SetFocus, VK_CONTROL, VK_F5, VK_F12, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT,
        VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, ICON_BIG, ICON_SMALL,
        IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, MF_CHECKED, MF_DISABLED, MF_GRAYED,
        MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SW_RESTORE, SendMessageW,
        SetForegroundWindow, ShowWindow, TPM_LEFTALIGN, TPM_LEFTBUTTON, TPM_NONOTIFY,
        TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_TOPALIGN, TrackPopupMenuEx, WM_NULL, WM_SETICON,
    };
    use windows_core::{HSTRING, Interface, PCSTR, PCWSTR, PWSTR};

    struct PendingTab {
        tab_id: TabId,
        initial_url: String,
        in_private: bool,
    }

    struct LiveTab {
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
        in_private: bool,
    }

    struct HostInner {
        parent_hwnd: HWND,
        config: BridgeConfig,
        dark_mode: bool,
        native_webmcp_flag_active: bool,
        environment: Option<ICoreWebView2Environment>,
        tabs: HashMap<TabId, LiveTab>,
        pending_tabs: Vec<PendingTab>,
        pending_cookies: Vec<CookieSpec>,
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
                pending_cookies: Vec::new(),
                active_tab: None,
                last_bounds: PhysicalRect::default(),
                viewport_visible: true,
                event_tx: event_tx.clone(),
            }));

            let _ = std::fs::create_dir_all(&user_data_dir);
            let user_data_hstring = HSTRING::from(user_data_dir.to_string_lossy().as_ref());

            let options = CoreWebView2EnvironmentOptions::default();
            unsafe {
                // Enable seamless Windows OS Primary Account SSO (Entra ID / Microsoft 365 / enterprise portals)
                options.set_allow_single_sign_on_using_os_primary_account(true);
                if config.enable_native_webmcp_flag {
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
                        spawn_tab_controller(
                            inner_for_env.clone(),
                            &env,
                            req.tab_id,
                            req.initial_url,
                            req.in_private,
                        );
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
            self.create_tab_with_options(tab_id, initial_url, false);
        }

        /// Create a new WebView2 controller (optionally in ephemeral InPrivate mode).
        pub fn create_tab_with_options(&self, tab_id: TabId, initial_url: String, in_private: bool) {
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
                        in_private,
                    });
                    None
                }
            };

            if let Some(env) = env_opt {
                spawn_tab_controller(self.inner.clone(), &env, tab_id, initial_url, in_private);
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
                        let _ = tab.controller.NotifyParentWindowPositionChanged();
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
                            let _ = tab.controller.NotifyParentWindowPositionChanged();
                        }
                    }
                }
            }
        }

        /// Notify every live WebView2 controller that the parent window moved, maximized,
        /// restored, or changed monitor/DPI.
        pub fn notify_parent_window_position_changed(&self) {
            let guard = self.inner.borrow();
            for tab in guard.tabs.values() {
                unsafe {
                    let _ = tab.controller.NotifyParentWindowPositionChanged();
                }
            }
        }

        /// Force-reapply the last known viewport bounds and parent-window position notification
        /// to the active WebView2 controller (bypassing deduplication), useful right after
        /// maximize/restore transitions settle.
        pub fn sync_active_bounds(&self) {
            let guard = self.inner.borrow();
            let bounds = guard.last_bounds;
            for tab in guard.tabs.values() {
                unsafe {
                    let _ = tab.controller.NotifyParentWindowPositionChanged();
                }
            }
            if guard.viewport_visible && bounds.width > 0 && bounds.height > 0 {
                if let Some(active) = guard.active_tab {
                    if let Some(tab) = guard.tabs.get(&active) {
                        unsafe {
                            let _ = tab.controller.SetBounds(to_rect(bounds));
                            let _ = tab.controller.NotifyParentWindowPositionChanged();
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
            let bounds = guard.last_bounds;
            for (&id, tab) in &guard.tabs {
                let show = visible && Some(id) == active;
                unsafe {
                    let _ = tab.controller.SetIsVisible(show);
                    if show && bounds.width > 0 && bounds.height > 0 {
                        let _ = tab.controller.SetBounds(to_rect(bounds));
                        let _ = tab.controller.NotifyParentWindowPositionChanged();
                    }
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

        pub fn set_tab_muted(&self, tab_id: TabId, muted: bool) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                if let Ok(wv8) = tab.webview.cast::<ICoreWebView2_8>() {
                    unsafe {
                        let _ = wv8.SetIsMuted(muted);
                    }
                }
            }
        }

        pub fn set_zoom_factor(&self, tab_id: TabId, zoom_factor: f64) {
            let clamped = zoom_factor.clamp(0.25, 4.0);
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.controller.SetZoomFactor(clamped);
                }
            }
        }

        pub fn execute_script(&self, tab_id: TabId, script: &str) {
            let guard = self.inner.borrow();
            if let Some(tab) = guard.tabs.get(&tab_id) {
                let h = HSTRING::from(script);
                let handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
                unsafe {
                    let _ = tab.webview.ExecuteScript(PCWSTR(h.as_ptr()), &handler);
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

        /// Restore and focus the main `mcpbrowser` window (e.g., on Edge Companion Extension handoff).
        pub fn bring_to_front(&self) {
            let parent_hwnd = self.inner.borrow().parent_hwnd;
            unsafe {
                let _ = ShowWindow(parent_hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(parent_hwnd);
            }
        }

        /// Inject cookies into the active regular WebView2 profile via `ICoreWebView2CookieManager`.
        /// Explicitly avoids InPrivate controllers; if no regular WebView2 tab has initialized yet,
        /// queues the cookies to be injected immediately before the first regular tab navigates.
        pub fn inject_cookies(&self, cookies: Vec<CookieSpec>) -> usize {
            if cookies.is_empty() {
                return 0;
            }
            let webview_opt = {
                let mut guard = self.inner.borrow_mut();
                if let Some(wv) = guard
                    .tabs
                    .values()
                    .find(|t| !t.in_private)
                    .map(|t| t.webview.clone())
                {
                    Some(wv)
                } else {
                    let count = cookies.len();
                    guard.pending_cookies.extend(cookies);
                    return count;
                }
            };
            if let Some(wv) = webview_opt {
                apply_cookies_to_webview(&wv, &cookies)
            } else {
                0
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
            apply_native_menu_theme(dark);
            for wv in webviews {
                apply_webview_color_scheme(&wv, dark);
            }
        }

        /// Display a native Win32 popup menu anchored at physical client coordinates
        /// (or the current cursor position when `None`). Because Win32 popup menus use a
        /// top-level `#32768` HWND, they float cleanly above WebView2 child HWNDs without
        /// airspace clipping.
        ///
        /// Call outside any GPUI `App` borrow (for example, inside `cx.spawn_in` before
        /// calling `this.update_in`).
        pub fn show_popup_menu(
            &self,
            client_anchor: Option<(i32, i32)>,
            align_right: bool,
            items: &[NativeMenuItem],
        ) -> Option<u32> {
            let (parent_hwnd, dark_mode) = {
                let guard = self.inner.borrow();
                (guard.parent_hwnd, guard.dark_mode)
            };

            apply_native_menu_theme(dark_mode);

            unsafe {
                let hmenu = build_win32_menu(items)?;
                let mut pt = POINT::default();
                if let Some((cx, cy)) = client_anchor {
                    pt.x = cx;
                    pt.y = cy;
                    let _ = ClientToScreen(parent_hwnd, &mut pt);
                } else {
                    let _ = GetCursorPos(&mut pt);
                }

                let _ = SetForegroundWindow(parent_hwnd);
                let align_flag = if align_right {
                    TPM_RIGHTALIGN
                } else {
                    TPM_LEFTALIGN
                };
                let flags = (TPM_RETURNCMD
                    | TPM_NONOTIFY
                    | TPM_LEFTBUTTON
                    | TPM_TOPALIGN
                    | align_flag)
                    .0;
                let cmd = TrackPopupMenuEx(hmenu, flags, pt.x, pt.y, parent_hwnd, None);
                let _ = PostMessageW(Some(parent_hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                let _ = DestroyMenu(hmenu);

                if cmd.0 > 0 {
                    Some(cmd.0 as u32)
                } else {
                    None
                }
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
        in_private: bool,
    ) {
        let parent_hwnd = inner.borrow().parent_hwnd;
        let inner_cb = inner.clone();
        let env_for_menu = env.clone();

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
                attach_controller_events(inner_cb.clone(), tab_id, &controller);
                attach_webview_events(inner_cb.clone(), tab_id, &webview, &env_for_menu);

                let (is_active, bounds, config, event_tx, pending_cookies) = {
                    let mut guard = inner_cb.borrow_mut();
                    let is_active = guard.viewport_visible && guard.active_tab == Some(tab_id);
                    let bounds = guard.last_bounds;
                    let config = guard.config.clone();
                    let tx = guard.event_tx.clone();
                    let pending_cookies = if in_private {
                        Vec::new()
                    } else {
                        std::mem::take(&mut guard.pending_cookies)
                    };
                    guard.tabs.insert(
                        tab_id,
                        LiveTab {
                            controller: controller.clone(),
                            webview: webview.clone(),
                            in_private,
                        },
                    );
                    (is_active, bounds, config, tx, pending_cookies)
                };

                if !pending_cookies.is_empty() {
                    let _ = apply_cookies_to_webview(&webview, &pending_cookies);
                }

                unsafe {
                    if bounds.width > 0 && bounds.height > 0 {
                        let _ = controller.SetBounds(to_rect(bounds));
                    }
                    let _ = controller.SetIsVisible(is_active);
                    let _ = controller.NotifyParentWindowPositionChanged();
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
            let create_res = if in_private {
                let env10 = match env.cast::<ICoreWebView2Environment10>() {
                    Ok(e) => e,
                    Err(err) => {
                        let _ = inner.borrow().event_tx.send(HostEvent::TabError {
                            tab_id,
                            message: format!(
                                "InPrivate mode unavailable on this WebView2 Runtime (Environment10 unsupported): {err}"
                            ),
                        });
                        return;
                    }
                };
                let opts = match env10.CreateCoreWebView2ControllerOptions() {
                    Ok(o) => o,
                    Err(err) => {
                        let _ = inner.borrow().event_tx.send(HostEvent::TabError {
                            tab_id,
                            message: format!(
                                "Failed to create InPrivate controller options: {err}"
                            ),
                        });
                        return;
                    }
                };
                if let Err(err) = opts.SetIsInPrivateModeEnabled(true) {
                    let _ = inner.borrow().event_tx.send(HostEvent::TabError {
                        tab_id,
                        message: format!("Failed to enable InPrivate mode: {err}"),
                    });
                    return;
                }
                env10.CreateCoreWebView2ControllerWithOptions(parent_hwnd, &opts, &handler)
            } else {
                env.CreateCoreWebView2Controller(parent_hwnd, &handler)
            };
            if let Err(err) = create_res {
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

    fn apply_cookies_to_webview(webview: &ICoreWebView2, cookies: &[CookieSpec]) -> usize {
        let Ok(wv2) = webview.cast::<ICoreWebView2_2>() else {
            return 0;
        };
        let Ok(manager) = (unsafe { wv2.CookieManager() }) else {
            return 0;
        };
        let mut applied = 0usize;
        for spec in cookies {
            if spec.name.is_empty() || spec.domain.is_empty() {
                continue;
            }
            let is_host_cookie = spec.name.starts_with("__Host-");
            let is_secure_cookie = is_host_cookie || spec.name.starts_with("__Secure-");
            let effective_domain = if is_host_cookie {
                spec.domain.trim_start_matches('.')
            } else {
                spec.domain.as_str()
            };
            let effective_path = if is_host_cookie || spec.path.is_empty() {
                "/"
            } else {
                spec.path.as_str()
            };
            let effective_secure = spec.is_secure || is_secure_cookie;
            let same_site = match spec.same_site {
                CookieSameSite::None if effective_secure => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
                CookieSameSite::None => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
                CookieSameSite::Lax => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
                CookieSameSite::Strict => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
            };

            let name_h = HSTRING::from(spec.name.as_str());
            let val_h = HSTRING::from(spec.value.as_str());
            let domain_h = HSTRING::from(effective_domain);
            let path_h = HSTRING::from(effective_path);
            unsafe {
                if let Ok(cookie) = manager.CreateCookie(
                    PCWSTR(name_h.as_ptr()),
                    PCWSTR(val_h.as_ptr()),
                    PCWSTR(domain_h.as_ptr()),
                    PCWSTR(path_h.as_ptr()),
                ) {
                    if let Some(exp) = spec.expires_unix {
                        if exp.is_finite() && exp > 0.0 {
                            let _ = cookie.SetExpires(exp);
                        }
                    }
                    let _ = cookie.SetIsHttpOnly(spec.is_http_only);
                    let _ = cookie.SetIsSecure(effective_secure);
                    let _ = cookie.SetSameSite(same_site);
                    if manager.AddOrUpdateCookie(&cookie).is_ok() {
                        applied += 1;
                    }
                }
            }
        }
        applied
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
        tab_id: TabId,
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
                        | BrowserShortcut::FindInPage
                        | BrowserShortcut::Downloads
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

        // ZoomFactorChanged
        {
            let tx_zoom = inner.borrow().event_tx.clone();
            let zoom_handler = ZoomFactorChangedEventHandler::create(Box::new(move |ctrl, _| {
                if let Some(ctrl) = ctrl {
                    let mut factor = 1.0f64;
                    if unsafe { ctrl.ZoomFactor(&mut factor) }.is_ok() {
                        let _ = tx_zoom.send(HostEvent::ZoomFactorChanged {
                            tab_id,
                            zoom_factor: factor,
                        });
                    }
                }
                Ok(())
            }));
            let mut ztoken = 0i64;
            unsafe {
                let _ = controller.add_ZoomFactorChanged(&zoom_handler, &mut ztoken);
            }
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
                (k, true) if k == b'N' as u32 => return Some(BrowserShortcut::NewInPrivateTab),
                (k, true) if k == b'T' as u32 => return Some(BrowserShortcut::ReopenClosedTab),
                (k, false) if k == b'W' as u32 => return Some(BrowserShortcut::CloseTab),
                (k, false) if k == b'R' as u32 => return Some(BrowserShortcut::Reload),
                (k, false) if k == b'F' as u32 => return Some(BrowserShortcut::FindInPage),
                (k, false) if k == b'J' as u32 => return Some(BrowserShortcut::Downloads),
                (k, false) if k == 0xBB || k == 0x6B => return Some(BrowserShortcut::ZoomIn),
                (k, false) if k == 0xBD || k == 0x6D => return Some(BrowserShortcut::ZoomOut),
                (k, false) if k == b'0' as u32 || k == 0x60 => {
                    return Some(BrowserShortcut::ZoomReset);
                }
                (k, false) if k == b'B' as u32 => return Some(BrowserShortcut::ToggleDock),
                (k, true) if k == b'B' as u32 => return Some(BrowserShortcut::ToggleBookmarksBar),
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
        env: &ICoreWebView2Environment,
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

        // 8. FaviconChanged + PNG stream fetch
        if let Ok(wv15) = webview.cast::<ICoreWebView2_15>() {
            let tx = tx.clone();
            let handler = FaviconChangedEventHandler::create(Box::new(move |wv, _args| {
                if let Some(wv) = wv {
                    if let Ok(wv15_inner) = wv.cast::<ICoreWebView2_15>() {
                        let tx_get = tx.clone();
                        let get_handler =
                            GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                                if hr.is_ok() {
                                    if let Some(stream) = stream {
                                        let bytes = read_istream_bytes(&stream);
                                        if !bytes.is_empty() {
                                            let _ = tx_get.send(HostEvent::FaviconChanged {
                                                tab_id,
                                                png_bytes: bytes,
                                            });
                                        }
                                    }
                                }
                                Ok(())
                            }));
                        unsafe {
                            let _ = wv15_inner
                                .GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &get_handler);
                        }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = wv15.add_FaviconChanged(&handler, &mut token);
            }
        }

        // 9. IsDocumentPlayingAudioChanged
        if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
            let tx = tx.clone();
            let handler =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |wv, _args| {
                    if let Some(wv) = wv {
                        if let Ok(wv8_inner) = wv.cast::<ICoreWebView2_8>() {
                            let mut playing = windows_core::BOOL::from(false);
                            if unsafe { wv8_inner.IsDocumentPlayingAudio(&mut playing) }.is_ok() {
                                let _ = tx.send(HostEvent::AudioStateChanged {
                                    tab_id,
                                    playing: playing.as_bool(),
                                });
                            }
                        }
                    }
                    Ok(())
                }));
            let mut token = 0i64;
            unsafe {
                let _ = wv8.add_IsDocumentPlayingAudioChanged(&handler, &mut token);
            }
        }

        // 10. DownloadStarting -> native GPUI Download Manager
        if let Ok(wv4) = webview.cast::<ICoreWebView2_4>() {
            static DOWNLOAD_SEQ: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(1);
            let tx = tx.clone();
            let handler = DownloadStartingEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let _ = unsafe { args.SetHandled(true) };
                let mut raw_path = PWSTR::null();
                let path = if unsafe { args.ResultFilePath(&mut raw_path) }.is_ok() {
                    take_pwstr(raw_path)
                } else {
                    String::new()
                };
                let filename = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("download")
                    .to_string();
                let dl_id = format!(
                    "dl-{}",
                    DOWNLOAD_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                );

                if let Ok(op) = unsafe { args.DownloadOperation() } {
                    let mut total = 0i64;
                    let _ = unsafe { op.TotalBytesToReceive(&mut total) };
                    let _ = tx.send(HostEvent::DownloadUpdated {
                        id: dl_id.clone(),
                        filename: filename.clone(),
                        path: path.clone(),
                        received_bytes: 0,
                        total_bytes: total,
                        state: DownloadState::InProgress,
                    });

                    // BytesReceivedChanged
                    {
                        let tx_b = tx.clone();
                        let id_b = dl_id.clone();
                        let name_b = filename.clone();
                        let path_b = path.clone();
                        let bytes_handler =
                            BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                                if let Some(op) = op {
                                    let mut rec = 0i64;
                                    let mut tot = 0i64;
                                    let _ = unsafe { op.BytesReceived(&mut rec) };
                                    let _ = unsafe { op.TotalBytesToReceive(&mut tot) };
                                    let _ = tx_b.send(HostEvent::DownloadUpdated {
                                        id: id_b.clone(),
                                        filename: name_b.clone(),
                                        path: path_b.clone(),
                                        received_bytes: rec,
                                        total_bytes: tot,
                                        state: DownloadState::InProgress,
                                    });
                                }
                                Ok(())
                            }));
                        let mut btok = 0i64;
                        unsafe {
                            let _ = op.add_BytesReceivedChanged(&bytes_handler, &mut btok);
                        }
                    }

                    // StateChanged
                    {
                        let tx_s = tx.clone();
                        let id_s = dl_id.clone();
                        let name_s = filename.clone();
                        let path_s = path.clone();
                        let state_handler =
                            StateChangedEventHandler::create(Box::new(move |op, _| {
                                if let Some(op) = op {
                                    let mut st = COREWEBVIEW2_DOWNLOAD_STATE::default();
                                    let mut rec = 0i64;
                                    let mut tot = 0i64;
                                    let _ = unsafe { op.State(&mut st) };
                                    let _ = unsafe { op.BytesReceived(&mut rec) };
                                    let _ = unsafe { op.TotalBytesToReceive(&mut tot) };
                                    let mapped = if st == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                                        DownloadState::Completed
                                    } else if st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                                        DownloadState::Interrupted
                                    } else {
                                        DownloadState::InProgress
                                    };
                                    let _ = tx_s.send(HostEvent::DownloadUpdated {
                                        id: id_s.clone(),
                                        filename: name_s.clone(),
                                        path: path_s.clone(),
                                        received_bytes: rec,
                                        total_bytes: tot,
                                        state: mapped,
                                    });
                                }
                                Ok(())
                            }));
                        let mut stok = 0i64;
                        unsafe {
                            let _ = op.add_StateChanged(&state_handler, &mut stok);
                        }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = wv4.add_DownloadStarting(&handler, &mut token);
            }
        }

        // 11. ContextMenuRequested -> inject "Ask AI Agent about selection" & "Summarize page"
        if let (Ok(wv11), Ok(env9)) = (
            webview.cast::<ICoreWebView2_11>(),
            env.cast::<ICoreWebView2Environment9>(),
        ) {
            let tx = tx.clone();
            let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Ok(items) = (unsafe { args.MenuItems() }) else {
                    return Ok(());
                };
                let selection_text = if let Ok(target) = unsafe { args.ContextMenuTarget() } {
                    let mut has_sel = windows_core::BOOL::from(false);
                    if unsafe { target.HasSelection(&mut has_sel) }.is_ok() && has_sel.as_bool() {
                        let mut raw = PWSTR::null();
                        if unsafe { target.SelectionText(&mut raw) }.is_ok() {
                            let text = take_pwstr(raw);
                            let trimmed = text.trim().to_string();
                            if !trimmed.is_empty() {
                                Some(trimmed)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                let mut insert_idx = 0u32;

                if let Some(sel) = selection_text {
                    let label = HSTRING::from("Ask AI Agent about selection");
                    if let Ok(item) = unsafe {
                        env9.CreateContextMenuItem(
                            PCWSTR(label.as_ptr()),
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                        )
                    } {
                        let tx_click = tx.clone();
                        let sel_clone = sel.clone();
                        let click_handler = CustomItemSelectedEventHandler::create(Box::new(
                            move |_sender, _args| {
                                let _ = tx_click.send(HostEvent::ContextMenuAction {
                                    tab_id,
                                    action: PageContextAction::AskAgentSelection(sel_clone.clone()),
                                });
                                Ok(())
                            },
                        ));
                        let mut tok = 0i64;
                        unsafe {
                            let _ = item.add_CustomItemSelected(&click_handler, &mut tok);
                            let _ = items.InsertValueAtIndex(insert_idx, &item);
                        }
                        insert_idx += 1;
                    }
                }

                // Always offer "Summarize page with AI Agent"
                {
                    let label = HSTRING::from("Summarize page with AI Agent");
                    if let Ok(item) = unsafe {
                        env9.CreateContextMenuItem(
                            PCWSTR(label.as_ptr()),
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                        )
                    } {
                        let tx_click = tx.clone();
                        let click_handler = CustomItemSelectedEventHandler::create(Box::new(
                            move |_sender, _args| {
                                let _ = tx_click.send(HostEvent::ContextMenuAction {
                                    tab_id,
                                    action: PageContextAction::SummarizePage,
                                });
                                Ok(())
                            },
                        ));
                        let mut tok = 0i64;
                        unsafe {
                            let _ = item.add_CustomItemSelected(&click_handler, &mut tok);
                            let _ = items.InsertValueAtIndex(insert_idx, &item);
                        }
                        insert_idx += 1;
                    }
                }

                // Separator below AI entries
                if insert_idx > 0 {
                    let empty = HSTRING::from("");
                    if let Ok(sep) = unsafe {
                        env9.CreateContextMenuItem(
                            PCWSTR(empty.as_ptr()),
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
                        )
                    } {
                        unsafe {
                            let _ = items.InsertValueAtIndex(insert_idx, &sep);
                        }
                    }
                }

                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = wv11.add_ContextMenuRequested(&handler, &mut token);
            }
        }
    }

    fn escape_menu_label(raw: &str) -> HSTRING {
        HSTRING::from(raw.replace('&', "&&"))
    }

    unsafe fn build_win32_menu(items: &[NativeMenuItem]) -> Option<HMENU> {
        let hmenu = unsafe { CreatePopupMenu().ok()? };
        for item in items {
            match item {
                NativeMenuItem::Separator => {
                    let _ = unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null()) };
                }
                NativeMenuItem::Header(text) => {
                    let label = escape_menu_label(text);
                    let _ = unsafe {
                        AppendMenuW(
                            hmenu,
                            MF_STRING | MF_DISABLED | MF_GRAYED,
                            0,
                            PCWSTR(label.as_ptr()),
                        )
                    };
                }
                NativeMenuItem::Action {
                    id,
                    label,
                    checked,
                    enabled,
                } => {
                    let mut flags = MF_STRING;
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    if !*enabled {
                        flags |= MF_DISABLED | MF_GRAYED;
                    }
                    let text = escape_menu_label(label);
                    let _ = unsafe {
                        AppendMenuW(hmenu, flags, *id as usize, PCWSTR(text.as_ptr()))
                    };
                }
                NativeMenuItem::Submenu { label, items: sub } => {
                    if let Some(sub_hmenu) = unsafe { build_win32_menu(sub) } {
                        let text = escape_menu_label(label);
                        if unsafe {
                            AppendMenuW(
                                hmenu,
                                MF_POPUP | MF_STRING,
                                sub_hmenu.0 as usize,
                                PCWSTR(text.as_ptr()),
                            )
                        }
                        .is_err()
                        {
                            let _ = unsafe { DestroyMenu(sub_hmenu) };
                        }
                    }
                }
            }
        }
        Some(hmenu)
    }

    /// Synchronize Win32 native popup menu light/dark theme via `uxtheme.dll`
    /// (`SetPreferredAppMode` ordinal 135 + `FlushMenuThemes` ordinal 136).
    fn apply_native_menu_theme(dark: bool) {
        unsafe {
            let dll = HSTRING::from("uxtheme.dll");
            let Ok(hmod) = LoadLibraryW(PCWSTR(dll.as_ptr())) else {
                return;
            };
            if let Some(proc) = GetProcAddress(hmod, PCSTR(135usize as *const u8)) {
                let set_preferred_app_mode: extern "system" fn(i32) -> i32 =
                    std::mem::transmute(proc);
                // 2 = ForceDark, 3 = ForceLight
                let _ = set_preferred_app_mode(if dark { 2 } else { 3 });
            }
            if let Some(proc) = GetProcAddress(hmod, PCSTR(136usize as *const u8)) {
                let flush_menu_themes: extern "system" fn() = std::mem::transmute(proc);
                flush_menu_themes();
            }
        }
    }

    fn read_istream_bytes(stream: &IStream) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let mut read = 0u32;
            let hr = unsafe { stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read)) };
            if hr.is_err() || read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() > 256 * 1024 {
                break;
            }
        }
        out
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
