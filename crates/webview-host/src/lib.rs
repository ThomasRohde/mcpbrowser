//! Windows Edge WebView2 COM host for `Ternlet`.
//!
//! All WebView2 COM interfaces live strictly on the Win32 UI thread (the same
//! foreground thread GPUI renders on). Events are emitted over an unbounded
//! channel whose receiver can be `.await`ed directly inside GPUI's foreground
//! executor.

pub mod canvas;
#[cfg(windows)]
pub mod closing;
#[cfg(windows)]
mod links;
pub mod security;
#[cfg(windows)]
mod viewport;
#[cfg(windows)]
pub use viewport::Cutout;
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
    SearchTabs,
    TabContext,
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
    Agents,
    OpenTools,
    ToggleDock,
    ToggleBookmarksBar,
    AddFavorite,
    ManageFavorites,
    FocusFavorites,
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

/// Which WebView2 child process failed, from `ICoreWebView2::ProcessFailed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessFailureKind {
    /// The shared browser process exited. Every WebView2 control is closed and must be recreated.
    BrowserProcessExited,
    /// The main-frame renderer exited. WebView2 shows an error page; `Reload` recovers.
    RenderProcessExited,
    /// The main-frame renderer stopped responding. Raised again about every 15 s while hung.
    RenderProcessUnresponsive,
    /// A subframe renderer exited. The main frame still works.
    FrameRenderProcessExited,
    /// The GPU process exited. WebView2 restarts it by itself.
    GpuProcessExited,
    /// Any other helper process exited (utility, sandbox, plugin).
    Other(i32),
}

impl ProcessFailureKind {
    /// Map a raw `COREWEBVIEW2_PROCESS_FAILED_KIND` value.
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::BrowserProcessExited,
            1 => Self::RenderProcessExited,
            2 => Self::RenderProcessUnresponsive,
            3 => Self::FrameRenderProcessExited,
            6 => Self::GpuProcessExited,
            other => Self::Other(other),
        }
    }

    /// True when the tab's page is gone or frozen and needs a reload.
    pub fn needs_page_recovery(self) -> bool {
        matches!(
            self,
            Self::RenderProcessExited | Self::RenderProcessUnresponsive
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BrowserProcessExited => "WebView2 browser process exited",
            Self::RenderProcessExited => "page renderer crashed",
            Self::RenderProcessUnresponsive => "page renderer stopped responding",
            Self::FrameRenderProcessExited => "a frame renderer crashed",
            Self::GpuProcessExited => "WebView2 GPU process exited",
            Self::Other(_) => "a WebView2 helper process exited",
        }
    }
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

/// Visual attention state displayed on the Windows taskbar icon via `ITaskbarList3`
/// overlay badges, progress-bar highlight, and optional `FlashWindowEx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskbarAttention {
    /// No pending agent attention; clear overlay icon, progress bar, and taskbar flash.
    #[default]
    None,
    /// Agent is waiting on user approval or an in-page HITL confirmation (amber numbered badge + amber bar).
    ApprovalNeeded(usize),
    /// Agent finished responding while the window was unfocused (cyan dot badge until window regains focus).
    AgentFinished,
}

/// Events emitted by the WebView2 host back to the GPUI application.
#[derive(Debug, Clone)]
pub enum HostEvent {
    EnvironmentReady,
    EnvironmentError(String),
    TabReady {
        tab_id: TabId,
    },
    TabCreationFailed {
        tab_id: TabId,
        message: String,
    },
    NavigationStarting {
        tab_id: TabId,
        url: String,
        document: u64,
    },
    ConnectionChanged {
        tab_id: TabId,
        document: u64,
        initial: String,
        source: String,
        state: security::Connection,
    },
    PermissionsRead {
        tab_id: TabId,
        request: u64,
        origin: String,
        permissions: Option<Vec<security::Permission>>,
    },
    /// The renderer has committed a new document. Downloads never reach this point.
    ContentLoading {
        tab_id: TabId,
    },
    NavigationCompleted {
        tab_id: TabId,
        success: bool,
        document: u64,
        connection: security::Connection,
        /// A download can cancel navigation while leaving the old document live.
        retained_source: Option<String>,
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
        /// The page URL when the favicon changed. The tab may have navigated away
        /// by the time the icon bytes arrive.
        page_url: String,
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
        tab_id: TabId,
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
        background: bool,
    },
    CanvasGesture {
        tab_id: TabId,
        source_url: String,
        document: u64,
    },
    BridgeMessage {
        tab_id: TabId,
        message: BridgeToHostMessage,
    },
    /// An `internalRequest` from a page, with the URL of the document that sent it
    /// (read from WebView2, not from the page), so the app can trust only its own pages.
    InternalRequest {
        tab_id: TabId,
        source_url: String,
        request_id: String,
        op: String,
        args: serde_json::Value,
    },
    CdpResult {
        tab_id: TabId,
        request_id: String,
        method: String,
        result: std::result::Result<String, String>,
    },
    /// The native WebView2 child took keyboard focus from the browser controls.
    WebViewFocused,
    CloseDialog(TabId),
    AcceleratorShortcut(BrowserShortcut),
    /// A WebView2 process for this tab failed (crash, hang, or GPU reset).
    ProcessFailed {
        tab_id: TabId,
        kind: ProcessFailureKind,
        /// Process exit code when the args expose it (`ICoreWebView2ProcessFailedEventArgs2`).
        exit_code: Option<i32>,
    },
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
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT, COREWEBVIEW2_WEB_ERROR_STATUS,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED, COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
        CreateCoreWebView2EnvironmentWithOptions,
        ICoreWebView2, ICoreWebView2_2, ICoreWebView2_4, ICoreWebView2_8, ICoreWebView2_11,
        ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2Controller, ICoreWebView2Environment,
        ICoreWebView2Environment9, ICoreWebView2Environment10, ICoreWebView2EnvironmentOptions,
        ICoreWebView2ProcessFailedEventArgs2,
    };
    use webview2_com::{
        AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
        BytesReceivedChangedEventHandler, CallDevToolsProtocolMethodCompletedHandler,
        ContentLoadingEventHandler, ContextMenuRequestedEventHandler, CoreWebView2EnvironmentOptions,
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, CustomItemSelectedEventHandler,
        DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
        ExecuteScriptCompletedHandler, FaviconChangedEventHandler, FocusChangedEventHandler,
        GetFaviconCompletedHandler,
        HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
        NavigationCompletedEventHandler, NavigationStartingEventHandler,
        NewWindowRequestedEventHandler, ProcessFailedEventHandler, SourceChangedEventHandler,
        StateChangedEventHandler,
        WebMessageReceivedEventHandler, ZoomFactorChangedEventHandler, take_pwstr,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateBitmap, CreateDIBSection,
        DIB_RGB_COLORS, DeleteObject,
    };
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, SetFocus, VK_CONTROL, VK_F5, VK_F12, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT,
        VK_F10, VK_NEXT, VK_PRIOR, VK_TAB,
    };
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use anyhow::bail;
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NOCONFIRMATION, FOF_NOERRORUI,
        FOF_WANTNUKEWARNING,
        FOLDERID_Downloads, ITaskbarList3, KF_FLAG_DEFAULT, SHFILEOPSTRUCTW, SHFileOperationW,
        SHGetKnownFolderPath, TBPF_NOPROGRESS, TBPF_PAUSED, TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, FLASHW_STOP,
        FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetCursorPos,
        GetForegroundWindow, HICON, HMENU, ICON_BIG, ICON_SMALL, ICONINFO, IMAGE_ICON, IsChild,
        LR_DEFAULTSIZE, LR_SHARED, LoadImageW, MB_ICONASTERISK, MF_CHECKED, MF_DISABLED, MF_GRAYED,
        MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SW_RESTORE, SendMessageW,
        SetForegroundWindow, ShowWindow, TPM_LEFTALIGN, TPM_LEFTBUTTON, TPM_NONOTIFY,
        TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_TOPALIGN, TrackPopupMenuEx, WM_NULL, WM_SETICON,
    };
    use windows_core::{HSTRING, Interface, PCSTR, PCWSTR, PWSTR};

    /// Keep a request alive until both its controller and bridge are ready.
    /// Identity matters: returning to a New Tab and navigating again can reuse a TabId.
    #[derive(Clone)]
    struct PendingTab {
        tab_id: TabId,
        initial_url: Rc<RefCell<String>>,
        in_private: bool,
    }

    impl PendingTab {
        fn new(tab_id: TabId, initial_url: String, in_private: bool) -> Self {
            Self {
                tab_id,
                initial_url: Rc::new(RefCell::new(initial_url)),
                in_private,
            }
        }

        fn matches(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.initial_url, &other.initial_url)
        }

        fn finish(&self, pending: &mut Vec<PendingTab>) -> Option<String> {
            let index = pending.iter().position(|tab| self.matches(tab))?;
            pending.remove(index);
            Some(self.initial_url.take())
        }
    }

    #[cfg(test)]
    mod pending_tests {
        use super::*;

        #[test]
        fn pending_controller_uses_latest_url_once_after_bridge_is_ready() {
            let request = PendingTab::new(TabId(1), "https://first.test".into(), false);
            let mut queue = vec![request.clone()];
            queue[0].initial_url.replace("https://latest.test".into());
            assert_eq!(request.finish(&mut queue).as_deref(), Some("https://latest.test"));
            assert!(queue.is_empty());
            assert_eq!(request.finish(&mut queue), None);
        }

        #[test]
        fn late_controller_or_bridge_callback_cannot_steal_a_reused_tab() {
            let id = TabId(1);
            let old = PendingTab::new(id, "https://closed.test".into(), true);
            let mut queue = vec![old.clone()];
            queue.retain(|t| t.tab_id != id);
            let new = PendingTab::new(id, "https://new.test".into(), true);
            queue.push(new.clone());
            assert!(!queue.iter().any(|t| old.matches(t)));
            assert_eq!(old.finish(&mut queue), None);
            assert_eq!(new.finish(&mut queue).as_deref(), Some("https://new.test"));
        }
    }

    struct LiveTab {
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
        in_private: bool,
        canvas: bool,
        published: Rc<RefCell<canvas::PublishedNavigation>>,
        bridge_script: Rc<RefCell<BridgeScript>>,
    }

    /// Settings changes can arrive faster than WebView2 installs startup scripts.
    /// Keep the last working script until the newer installation succeeds.
    #[derive(Default)]
    struct BridgeScript {
        requested: u64,
        installed: Option<(u64, String)>,
    }

    impl BridgeScript {
        fn request(&mut self) -> u64 {
            self.requested += 1;
            self.requested
        }

        fn obsolete_id(&mut self, version: u64, id: String) -> Option<String> {
            if self.installed.as_ref().is_some_and(|(current, _)| *current > version) {
                return Some(id);
            }
            self.installed.replace((version, id)).map(|(_, old)| old)
        }

        fn installed(&mut self, view: &ICoreWebView2, version: u64, id: String) {
            if let Some(old) = self.obsolete_id(version, id) {
                let old = HSTRING::from(old.as_str());
                if let Err(err) = unsafe {
                    view.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(old.as_ptr()))
                } {
                    tracing::warn!("Could not retire the previous WebMCP startup script: {err}");
                }
            }
        }
    }

    #[test]
    fn out_of_order_bridge_installations_keep_the_latest_configuration() {
        let mut scripts = BridgeScript::default();
        let older = scripts.request();
        let newer = scripts.request();
        assert_eq!(scripts.obsolete_id(newer, "latest".into()), None);
        assert_eq!(scripts.obsolete_id(0, "initial".into()).as_deref(), Some("initial"));
        assert_eq!(scripts.obsolete_id(older, "old".into()).as_deref(), Some("old"));
        let next = scripts.request();
        assert_eq!(scripts.obsolete_id(next, "next".into()).as_deref(), Some("latest"));
    }

    struct HostInner {
        parent_hwnd: HWND,
        page_plane: viewport::Viewport,
        companion_plane: viewport::Viewport,
        popup: Option<Cutout>,
        config: BridgeConfig,
        dark_mode: bool,
        native_webmcp_flag_active: bool,
        environment: Option<ICoreWebView2Environment>,
        tabs: HashMap<TabId, LiveTab>,
        pending_tabs: Vec<PendingTab>,
        pending_cookies: Vec<CookieSpec>,
        active_tab: Option<TabId>,
        last_bounds: PhysicalRect,
        companion_bounds: Option<PhysicalRect>,
        captures: HashMap<TabId, usize>,
        viewport_visible: bool,
        taskbar: Option<ITaskbarList3>,
        last_taskbar_attention: TaskbarAttention,
        /// Folder for new downloads. `None` means the system Downloads folder.
        download_folder: Option<PathBuf>,
        event_tx: mpsc::UnboundedSender<HostEvent>,
    }

    /// UI-thread handle managing one WebView2 environment and multiple tab controllers.
    #[derive(Clone)]
    pub struct WebViewHost {
        inner: Rc<RefCell<HostInner>>,
    }

    /// Hidden WebView2 controllers stop producing compositor frames. During
    /// capture render the viewport fully outside the parent client area, without
    /// changing the active controller, focus, or the user's visible viewport.
    pub struct CaptureLease(WebViewHost, TabId);

    impl Drop for CaptureLease {
        fn drop(&mut self) {
            let mut state = self.0.inner.borrow_mut();
            if let Some(count) = state.captures.get_mut(&self.1) {
                *count -= 1;
                if *count == 0 {
                    state.captures.remove(&self.1);
                    state.layout_tab(self.1);
                }
            }
        }
    }

    impl HostInner {
        fn arrange_planes(&self) {
            let page = self.viewport_visible && self.active_tab.is_some_and(|id| self.tabs.contains_key(&id));
            self.page_plane.arrange(page.then_some(self.last_bounds), self.popup);
            self.companion_plane.arrange(self.companion_bounds.filter(|_| self.tabs.contains_key(&TabId(0))), self.popup);
        }

        fn layout_tab(&self, id: TabId) {
            let Some(tab) = self.tabs.get(&id) else { return };
            let companion = id == TabId(0) && tab.canvas;
            let visible = if companion { self.companion_bounds.is_some() }
                else { self.viewport_visible && self.active_tab == Some(id) };
            let mut bounds = if companion { self.companion_bounds.unwrap_or_default() } else { self.last_bounds };
            let capture = self.captures.contains_key(&id);
            if capture && !visible {
                bounds.x = -bounds.width - 1;
            }
            unsafe {
                if (visible || capture) && bounds.width > 0 && bounds.height > 0 {
                    if tab.controller.SetBounds(to_rect(bounds)).is_ok() {
                        let _ = tab.controller.SetIsVisible(true);
                        let _ = tab.controller.NotifyParentWindowPositionChanged();
                        return;
                    }
                }
                let _ = tab.controller.SetIsVisible(false);
            }
        }
    }

    impl WebViewHost {
        pub fn capture_lease(&self, id: TabId) -> CaptureLease {
            let mut state = self.inner.borrow_mut();
            *state.captures.entry(id).or_default() += 1;
            state.layout_tab(id);
            CaptureLease(self.clone(), id)
        }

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
                page_plane: viewport::Viewport::new(parent_hwnd)?,
                companion_plane: viewport::Viewport::new(parent_hwnd)?,
                popup: None,
                config: config.clone(),
                dark_mode: true,
                native_webmcp_flag_active: config.enable_native_webmcp_flag,
                environment: None,
                tabs: HashMap::new(),
                pending_tabs: Vec::new(),
                pending_cookies: Vec::new(),
                active_tab: None,
                last_bounds: PhysicalRect::default(),
                companion_bounds: None,
                captures: HashMap::new(),
                viewport_visible: true,
                taskbar: None,
                last_taskbar_attention: TaskbarAttention::None,
                download_folder: None,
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
                        guard.pending_tabs.clone()
                    };

                    for req in pending {
                        spawn_tab_controller(inner_for_env.clone(), &env, req);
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
            let request = PendingTab::new(tab_id, initial_url, in_private);
            let env_opt = {
                let mut guard = self.inner.borrow_mut();
                if guard.active_tab.is_none() && tab_id != TabId(0) {
                    guard.active_tab = Some(tab_id);
                }
                guard.pending_tabs.push(request.clone());
                guard.environment.clone()
            };

            if let Some(env) = env_opt {
                spawn_tab_controller(self.inner.clone(), &env, request);
            }
        }

        /// Query just the active document's saved site decisions, on demand.
        pub fn read_site_permissions(&self, id: TabId, request: u64, origin: String) -> bool {
            let inner = self.inner.borrow();
            inner.tabs.get(&id).filter(|tab| !tab.canvas).is_some_and(|tab| {
                security::engine::permissions(&tab.webview, id, request, origin, inner.event_tx.clone()).is_ok()
            })
        }

        // Otherwise hiding a focused WebView can leave Win32 focus on its
        // non-interactive clipping parent. Do this before hiding the HWND
        // and without borrowing HostInner across a synchronous focus change.
        fn release_plane_focus(&self, companion: bool) -> bool {
            use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
            use windows::Win32::UI::WindowsAndMessaging::IsChild;
            let (parent, plane) = {
                let inner = self.inner.borrow();
                let viewport = if companion { &inner.companion_plane } else { &inner.page_plane };
                (inner.parent_hwnd, viewport.hwnd)
            };
            unsafe {
                let focus = GetFocus();
                if focus == plane || (!focus.is_invalid() && IsChild(plane, focus).as_bool()) {
                    let _ = SetFocus(Some(parent));
                    return true;
                }
            }
            false
        }

        /// Switch the visible WebView2 controller to `tab_id`.
        pub fn set_active_tab(&self, tab_id: TabId) {
            let switching = self.inner.borrow().active_tab != Some(tab_id);
            let transfer_focus = switching && self.release_plane_focus(false);
            let mut guard = self.inner.borrow_mut();
            let previous = guard.active_tab.replace(tab_id);
            guard.arrange_planes();
            if let Some(id) = previous.filter(|id| *id != tab_id) {
                guard.layout_tab(id);
            }
            guard.layout_tab(tab_id);
            drop(guard);
            if transfer_focus { self.focus_page(tab_id); }
        }

        /// Install one-shot listeners only for a user-initiated close.
        pub fn request_page_close(&self, id: TabId) -> Option<closing::CloseRequest> {
            let (view, tx) = {
                let inner = self.inner.borrow();
                (inner.tabs.get(&id)?.webview.clone(), inner.event_tx.clone())
            };
            closing::CloseRequest::new(view, move || {
                let _ = tx.send(HostEvent::CloseDialog(id));
            }).ok()
        }

        /// Close and destroy the WebView2 controller for `tab_id`.
        pub fn close_tab(&self, tab_id: TabId) {
            if tab_id == TabId(0) || self.inner.borrow().active_tab == Some(tab_id) {
                self.release_plane_focus(tab_id == TabId(0));
            }
            let mut guard = self.inner.borrow_mut();
            guard.pending_tabs.retain(|t| t.tab_id != tab_id);
            let tab = guard.tabs.remove(&tab_id);
            if guard.active_tab == Some(tab_id) {
                guard.active_tab = None;
            }
            // Close can itself trigger callbacks.
            guard.arrange_planes();
            drop(guard);
            if let Some(tab) = tab {
                unsafe {
                    let _ = tab.controller.Close();
                }
            }
        }

        /// Controller zero is reserved for the companion. It is never a tab
        /// in the workspace or an addressable target on either MCP channel.
        pub fn set_companion_bounds(&self, bounds: Option<PhysicalRect>) {
            if bounds.is_none() && self.inner.borrow().companion_bounds.is_some() {
                self.release_plane_focus(true);
            }
            let mut state = self.inner.borrow_mut();
            if state.companion_bounds != bounds {
                state.companion_bounds = bounds;
                state.arrange_planes();
                state.layout_tab(TabId(0));
            }
        }

        /// Synchronize the active tab's child HWND bounds to match the GPUI viewport rect.
        pub fn set_bounds(&self, bounds: PhysicalRect) {
            let mut guard = self.inner.borrow_mut();
            if guard.last_bounds == bounds {
                return;
            }
            guard.last_bounds = bounds;
            guard.arrange_planes();
            if let Some(active) = guard.active_tab {
                guard.layout_tab(active);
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

        /// Position a GPUI surface above the page without hiding the page.
        pub fn set_chrome_popup(&self, popup: Option<Cutout>) {
            let mut state = self.inner.borrow_mut();
            if state.popup != popup {
                state.popup = popup;
                state.arrange_planes();
            }
        }

        /// Temporarily hide/show the active WebView2 controller (e.g., if a modal opens).
        pub fn set_viewport_visible(&self, visible: bool) {
            if !visible && self.inner.borrow().viewport_visible {
                self.release_plane_focus(false);
            }
            let mut guard = self.inner.borrow_mut();
            if guard.viewport_visible == visible {
                return;
            }
            guard.viewport_visible = visible;
            guard.arrange_planes();
            if let Some(id) = guard.active_tab {
                guard.layout_tab(id);
            }
        }

        pub fn navigate(&self, tab_id: TabId, url: &str) {
            // Never reuse a controller across the boundary, even during startup.
            let replace = {
                let state = self.inner.borrow();
                let previous = state.tabs.get(&tab_id).map(|t|(t.canvas,t.in_private))
                    .or_else(||state.pending_tabs.iter().find(|t| t.tab_id == tab_id)
                        .map(|t|(canvas::is_canvas(&t.initial_url.borrow()),t.in_private)));
                previous.filter(|(was,_)| *was != canvas::is_canvas(url))
                    .map(|(_,private)|(private,state.active_tab==Some(tab_id)))
            };
            if let Some((private,active)) = replace {
                self.close_tab(tab_id);
                self.create_tab_with_options(tab_id,url.into(),private);
                if active {self.set_active_tab(tab_id);}
                return;
            }
            let guard = self.inner.borrow();
            if let Some(request) = guard.pending_tabs.iter().find(|t| t.tab_id == tab_id) {
                request.initial_url.replace(url.to_string());
                return;
            }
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
            if let Some(tab) = guard.tabs.get(&tab_id).filter(|tab| !tab.canvas) {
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

        /// Returns `true` if `Ternlet` (or any of its child WebView2 HWNDs) is currently the
        /// foreground Windows window.
        pub fn is_window_foreground(&self) -> bool {
            let parent = self.inner.borrow().parent_hwnd;
            unsafe {
                let fg = GetForegroundWindow();
                if fg.0.is_null() {
                    return false;
                }
                fg == parent || IsChild(parent, fg).as_bool()
            }
        }

        /// Play the native Windows notification chime (non-blocking; respects Volume Mixer & Focus Assist).
        pub fn play_attention_sound(&self) {
            let alias = HSTRING::from("SystemNotification");
            unsafe {
                let played = PlaySoundW(
                    PCWSTR(alias.as_ptr()),
                    None,
                    SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
                )
                .as_bool();
                if !played {
                    let _ = MessageBeep(MB_ICONASTERISK);
                }
            }
        }

        /// Update the Windows taskbar icon overlay badge, attention highlight bar, and (when in the
        /// background) gentle taskbar button flash.
        pub fn set_taskbar_attention(
            &self,
            attention: TaskbarAttention,
            flash_if_background: bool,
        ) {
            let is_fg = self.is_window_foreground();
            let mut guard = self.inner.borrow_mut();
            let parent = guard.parent_hwnd;

            if guard.taskbar.is_none() {
                unsafe {
                    if let Ok(tb) =
                        CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                    {
                        if tb.HrInit().is_ok() {
                            guard.taskbar = Some(tb);
                        }
                    }
                }
            }

            if guard.last_taskbar_attention != attention {
                guard.last_taskbar_attention = attention;
                if let Some(tb) = &guard.taskbar {
                    unsafe {
                        match attention {
                            TaskbarAttention::None => {
                                let _ = tb.SetOverlayIcon(parent, HICON::default(), PCWSTR::null());
                                let _ = tb.SetProgressState(parent, TBPF_NOPROGRESS);
                            }
                            TaskbarAttention::ApprovalNeeded(count) => {
                                let desc = HSTRING::from(format!(
                                    "Agent needs your approval ({count} pending)"
                                ));
                                if let Some(hicon) = create_taskbar_badge_hicon(attention) {
                                    let _ = tb.SetOverlayIcon(
                                        parent,
                                        hicon,
                                        PCWSTR(desc.as_ptr()),
                                    );
                                    let _ = DestroyIcon(hicon);
                                }
                                let _ = tb.SetProgressState(parent, TBPF_PAUSED);
                                let _ = tb.SetProgressValue(parent, 100, 100);
                            }
                            TaskbarAttention::AgentFinished => {
                                let desc = HSTRING::from("Agent finished responding");
                                if let Some(hicon) = create_taskbar_badge_hicon(attention) {
                                    let _ = tb.SetOverlayIcon(
                                        parent,
                                        hicon,
                                        PCWSTR(desc.as_ptr()),
                                    );
                                    let _ = DestroyIcon(hicon);
                                }
                                let _ = tb.SetProgressState(parent, TBPF_NOPROGRESS);
                            }
                        }
                    }
                }
            }

            unsafe {
                match attention {
                    TaskbarAttention::None => {
                        let fi = FLASHWINFO {
                            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                            hwnd: parent,
                            dwFlags: FLASHW_STOP,
                            uCount: 0,
                            dwTimeout: 0,
                        };
                        let _ = FlashWindowEx(&fi);
                    }
                    TaskbarAttention::ApprovalNeeded(_) | TaskbarAttention::AgentFinished => {
                        if flash_if_background && !is_fg {
                            let flashes = if matches!(attention, TaskbarAttention::ApprovalNeeded(_))
                            {
                                3
                            } else {
                                2
                            };
                            let fi = FLASHWINFO {
                                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                                hwnd: parent,
                                dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
                                uCount: flashes,
                                dwTimeout: 0,
                            };
                            let _ = FlashWindowEx(&fi);
                        }
                    }
                }
            }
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
            let Some(tab) = guard.tabs.get(&tab_id).filter(|tab| !tab.canvas) else {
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

        /// Check the controller again before replying to a delayed request
        /// from a built-in page. Its navigation event may still be queued.
        pub fn document_source(&self, id: TabId) -> Option<String> {
            let state = self.inner.borrow();
            let tab = state.tabs.get(&id)?;
            let mut raw = PWSTR::null();
            unsafe { tab.webview.Source(&mut raw) }
                .ok()
                .map(|_| take_pwstr(raw))
        }

        pub fn canvas_active(&self, id: TabId) -> bool {
            let state = self.inner.borrow();
            let Some(tab) = state.tabs.get(&id).filter(|t|t.canvas && !t.in_private) else {return false;};
            let mut raw = PWSTR::null();
            unsafe { tab.webview.Source(&mut raw).is_ok() && canvas::is_canvas(&take_pwstr(raw)) }
        }

        /// Recheck the live controller at dispatch time, after queued events.
        pub fn canvas_source(&self, id: TabId, expected: &str) -> Option<u64> {
            let state = self.inner.borrow();
            let tab = state.tabs.get(&id)?;
            if tab.canvas || tab.in_private || !canvas::is_published(expected)
                || tab.webview.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_20>().is_err()
            {
                return None;
            }
            let mut raw = PWSTR::null();
            unsafe { tab.webview.Source(&mut raw) }.ok()?;
            if take_pwstr(raw) != expected { return None; }
            tab.published.borrow().document
        }

        pub fn canvas_destination(&self, id: TabId) -> bool {
            let state = self.inner.borrow();
            let Some(tab) = state.tabs.get(&id).filter(|t| t.canvas && !t.in_private) else {return false;};
            let mut raw = PWSTR::null();
            unsafe { tab.webview.Source(&mut raw).is_ok() && take_pwstr(raw) == canvas::RECEIVE }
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

        pub fn focus_page(&self, id: TabId) {
            use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
            let controller = {
                let inner = self.inner.borrow();
                if inner.active_tab != Some(id) || !inner.viewport_visible { return; }
                inner.tabs.get(&id).map(|t| t.controller.clone())
            };
            if let Some(controller) = controller {
                let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
            }
        }

        /// Return Win32 focus from the WebView2 child HWND back to the parent GPUI window.
        pub fn focus_host_window(&self) {
            let parent_hwnd = self.inner.borrow().parent_hwnd;
            unsafe {
                let _ = SetFocus(Some(parent_hwnd));
            }
        }

        /// Restore and focus the main `Ternlet` window (e.g., on Edge Companion Extension handoff).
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

        /// Save new downloads in `folder` for every tab, now and later.
        /// `None` restores the system Downloads folder.
        pub fn set_download_folder(&self, folder: Option<PathBuf>) {
            let webviews: Vec<ICoreWebView2> = {
                let mut guard = self.inner.borrow_mut();
                guard.download_folder = folder.clone();
                guard.tabs.values().map(|t| t.webview.clone()).collect()
            };
            for wv in webviews {
                apply_webview_download_folder(&wv, folder.as_deref());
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
            let script = HSTRING::from(links::init_script(&config).as_str());
            let tabs: Vec<_> = {
                let mut guard = self.inner.borrow_mut();
                guard.config = config;
                guard.tabs.iter().map(|(&id, tab)| {
                    (id, tab.webview.clone(), tab.bridge_script.clone())
                }).collect()
            };
            for (tab_id, webview, state) in tabs {
                let _ = self.send_bridge_message(tab_id, &msg);
                // PostWebMessage updates only the current document. Replace the
                // bootstrap too so navigation and reload use the new settings.
                let version = state.borrow_mut().request();
                let installed_view = webview.clone();
                let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                    move |result, id| {
                        match result {
                            Ok(()) => state.borrow_mut().installed(&installed_view, version, id),
                            Err(err) => tracing::warn!("Could not update WebMCP on {tab_id}: {err}"),
                        }
                        Ok(())
                    },
                ));
                if let Err(err) = unsafe {
                    webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(script.as_ptr()), &handler)
                } {
                    tracing::warn!("Could not schedule WebMCP update on {tab_id}: {err}");
                }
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

    fn fail_tab_creation(inner: &RefCell<HostInner>, request: &PendingTab, message: String) {
        let mut guard = inner.borrow_mut();
        if request.finish(&mut guard.pending_tabs).is_some() {
            let _ = guard.event_tx.send(HostEvent::TabCreationFailed {
                tab_id: request.tab_id,
                message,
            });
        }
    }

    fn spawn_tab_controller(
        inner: Rc<RefCell<HostInner>>,
        env: &ICoreWebView2Environment,
        request: PendingTab,
    ) {
        let tab_id = request.tab_id;
        let in_private = request.in_private;
        let pending = request.clone();
        let parent_hwnd = if tab_id == TabId(0) {
            inner.borrow().companion_plane.hwnd
        } else {
            inner.borrow().page_plane.hwnd
        };
        let inner_cb = inner.clone();
        let env_for_menu = env.clone();

        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                if !inner_cb.borrow().pending_tabs.iter().any(|t| pending.matches(t)) {
                    if let Some(controller) = controller {
                        let _ = unsafe { controller.Close() };
                    }
                    return Ok(());
                }
                if let Err(err) = result {
                    fail_tab_creation(&inner_cb, &pending, format!("Could not create tab: {err}"));
                    return Ok(());
                }

                let Some(controller) = controller else {
                    fail_tab_creation(&inner_cb, &pending, "Missing WebView2 controller".into());
                    return Ok(());
                };

                let webview = match unsafe { controller.CoreWebView2() } {
                    Ok(wv) => wv,
                    Err(err) => {
                        let _ = unsafe { controller.Close() };
                        fail_tab_creation(&inner_cb, &pending, format!("Could not open page: {err}"));
                        return Ok(());
                    }
                };

                configure_webview(&webview);
                let dark_mode = inner_cb.borrow().dark_mode;
                apply_webview_color_scheme(&webview, dark_mode);
                let download_folder = inner_cb.borrow().download_folder.clone();
                apply_webview_download_folder(&webview, download_folder.as_deref());
                attach_controller_events(inner_cb.clone(), tab_id, &controller);
                let canvas = !in_private && canvas::is_canvas(&pending.initial_url.borrow());
                if canvas && canvas::attach(&webview,&env_for_menu).is_err() {
                    let _ = unsafe { controller.Close() };
                    fail_tab_creation(&inner_cb,&pending,"Canvas unavailable. Open a regular tab.".into());
                    return Ok(());
                }
                let published = Rc::new(RefCell::new(canvas::PublishedNavigation::default()));
                attach_webview_events(inner_cb.clone(), tab_id, &webview, &env_for_menu, canvas, published.clone());

                let bridge_script = Rc::new(RefCell::new(BridgeScript::default()));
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
                            canvas,
                            published,
                            bridge_script: bridge_script.clone(),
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

                inner_cb.borrow().arrange_planes();
                if tab_id == TabId(0) { inner_cb.borrow().layout_tab(tab_id); }
                // Inject the WebMCP JS bridge BEFORE navigating to the initial URL.
                let init_script = links::init_script(&config);
                let init_script_h = HSTRING::from(init_script.as_str());
                let webview_for_nav = webview.clone();
                let inner_for_nav = inner_cb.clone();
                let request_for_nav = pending.clone();
                let tx_for_script = event_tx.clone();

                let script_handler =
                    AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                        move |res, script_id| {
                            let Some(url_for_nav) = request_for_nav
                                .finish(&mut inner_for_nav.borrow_mut().pending_tabs)
                            else {
                                return Ok(());
                            };
                            if let Err(err) = res {
                                let _ = tx_for_script.send(HostEvent::TabError {
                                    tab_id,
                                    message: format!(
                                        "AddScriptToExecuteOnDocumentCreated failed: {err}"
                                    ),
                                });
                            } else {
                                bridge_script.borrow_mut().installed(&webview_for_nav, 0, script_id);
                            }
                            let _ = tx_for_script.send(HostEvent::TabReady { tab_id });
                            if !url_for_nav.is_empty() {
                                let h = HSTRING::from(url_for_nav.as_str());
                                if let Err(err) = unsafe { webview_for_nav.Navigate(PCWSTR(h.as_ptr())) } {
                                    let _ = tx_for_script.send(HostEvent::TabError {
                                        tab_id,
                                        message: format!("Navigate failed: {err}"),
                                    });
                                }
                            }
                            Ok(())
                        },
                    ));

                unsafe {
                    if let Err(err) = webview.AddScriptToExecuteOnDocumentCreated(
                        PCWSTR(init_script_h.as_ptr()),
                        &script_handler,
                    ) {
                        let tab = inner_cb.borrow_mut().tabs.remove(&tab_id);
                        if let Some(tab) = tab {
                            let _ = tab.controller.Close();
                        }
                        fail_tab_creation(&inner_cb, &pending, format!("Could not start page bridge: {err}"));
                    }
                }

                Ok(())
            },
        ));

        unsafe {
            let create_res = if in_private {
                let env10 = match env.cast::<ICoreWebView2Environment10>() {
                    Ok(e) => e,
                    Err(err) => {
                        fail_tab_creation(&inner, &request, format!("InPrivate mode unavailable: {err}"));
                        return;
                    }
                };
                let opts = match env10.CreateCoreWebView2ControllerOptions() {
                    Ok(o) => o,
                    Err(err) => {
                        fail_tab_creation(&inner, &request, format!("Could not configure InPrivate: {err}"));
                        return;
                    }
                };
                if let Err(err) = opts.SetIsInPrivateModeEnabled(true) {
                    fail_tab_creation(&inner, &request, format!("Failed to enable InPrivate mode: {err}"));
                    return;
                }
                env10.CreateCoreWebView2ControllerWithOptions(parent_hwnd, &opts, &handler)
            } else {
                env.CreateCoreWebView2Controller(parent_hwnd, &handler)
            };
            if let Err(err) = create_res {
                fail_tab_creation(&inner, &request, format!("Could not create tab: {err}"));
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

    fn apply_webview_download_folder(webview: &ICoreWebView2, folder: Option<&Path>) {
        let Some(folder) = folder
            .map(Path::to_path_buf)
            .or_else(system_downloads_folder)
        else {
            return;
        };
        let _ = std::fs::create_dir_all(&folder);
        let folder = HSTRING::from(folder.to_string_lossy().as_ref());
        if let Ok(wv13) = webview.cast::<ICoreWebView2_13>() {
            if let Ok(profile) = unsafe { wv13.Profile() } {
                let _ = unsafe { profile.SetDefaultDownloadFolderPath(PCWSTR(folder.as_ptr())) };
            }
        }
    }

    /// The user's Downloads folder (the Windows known folder, so a moved folder is found too).
    pub fn system_downloads_folder() -> Option<PathBuf> {
        let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }.ok()?;
        let path = take_pwstr(raw);
        (!path.is_empty()).then(|| PathBuf::from(path))
    }

    /// Move a file to the Recycle Bin, so the user can restore it. If Windows cannot
    /// recycle it (a drive with no Recycle Bin, or a file too large for it), Windows asks
    /// before it deletes the file for good; if the user says no, this returns an error.
    pub fn move_to_recycle_bin(path: &Path) -> Result<()> {
        // pFrom must end with two NULs.
        let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
        from.extend([0, 0]);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            // FOF_WANTNUKEWARNING overrides FOF_NOCONFIRMATION when the file
            // would be deleted for good instead of recycled.
            fFlags: (FOF_ALLOWUNDO
                | FOF_NOCONFIRMATION
                | FOF_WANTNUKEWARNING
                | FOF_NOERRORUI
                | FOF_NO_CONNECTED_ELEMENTS)
                .0 as u16,
            ..Default::default()
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 {
            bail!("SHFileOperationW failed with code {code}");
        }
        if op.fAnyOperationsAborted.as_bool() {
            bail!("the delete was cancelled");
        }
        Ok(())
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
                        | BrowserShortcut::AddFavorite
                        | BrowserShortcut::FocusFavorites
                        | BrowserShortcut::SearchTabs
                        | BrowserShortcut::TabContext
                        | BrowserShortcut::ManageFavorites
                        | BrowserShortcut::FindInPage
                        | BrowserShortcut::Downloads
                        | BrowserShortcut::FocusAgent
                        | BrowserShortcut::Agents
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

        // A child HWND receiving focus does not change GPUI's logical focus.
        {
            let tx = inner.borrow().event_tx.clone();
            let handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
                let _ = tx.send(HostEvent::WebViewFocused);
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = controller.add_GotFocus(&handler, &mut token);
            }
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

        if alt && !ctrl && shift && vkey == b'B' as u32 {
            return Some(BrowserShortcut::FocusFavorites);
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
                (k, false) if k == VK_NEXT.0 as u32 => return Some(BrowserShortcut::NextTab),
                (k, false) if k == VK_PRIOR.0 as u32 => return Some(BrowserShortcut::PrevTab),
                (k, true) if k == VK_F10.0 as u32 => return Some(BrowserShortcut::TabContext),
                (k, true) if k == b'A' as u32 => return Some(BrowserShortcut::SearchTabs),
                (k, false) if k == b'D' as u32 => return Some(BrowserShortcut::AddFavorite),
                (k, true) if k == b'O' as u32 => return Some(BrowserShortcut::ManageFavorites),
                (k, false) if k == b'K' as u32 => return Some(BrowserShortcut::CommandPalette),
                (k, false) if k == b'L' as u32 => return Some(BrowserShortcut::FocusUrlBar),
                (k, false) if k == b'T' as u32 => return Some(BrowserShortcut::NewTab),
                (k, true) if k == b'N' as u32 => return Some(BrowserShortcut::NewInPrivateTab),
                (k, true) if k == b'T' as u32 => return Some(BrowserShortcut::ReopenClosedTab),
                (k, false) if k == b'W' as u32 => return Some(BrowserShortcut::CloseTab),
                (k, false) if k == b'R' as u32 => return Some(BrowserShortcut::Reload),
                (k, false) if k == b'F' as u32 => return Some(BrowserShortcut::FindInPage),
                (k, false) if k == b'J' as u32 => return Some(BrowserShortcut::Downloads),
                (k, _) if k == 0xBB || k == 0x6B => return Some(BrowserShortcut::ZoomIn),
                (k, false) if k == 0xBD || k == 0x6D => return Some(BrowserShortcut::ZoomOut),
                (k, false) if k == b'0' as u32 || k == 0x60 => {
                    return Some(BrowserShortcut::ZoomReset);
                }
                (k, false) if k == b'B' as u32 => return Some(BrowserShortcut::ToggleDock),
                (k, true) if k == b'B' as u32 => return Some(BrowserShortcut::ToggleBookmarksBar),
                (k, true) if k == b'K' as u32 => return Some(BrowserShortcut::Agents),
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
        canvas: bool,
        published: Rc<RefCell<canvas::PublishedNavigation>>,
    ) {
        let tx = inner.borrow().event_tx.clone();

        // 1. WebMessageReceived (JS Bridge -> Rust)
        let link = Rc::new(RefCell::new(links::Gesture::default()));
        {
            let tx = tx.clone();
            let link = link.clone();
            let handler = WebMessageReceivedEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut raw = PWSTR::null();
                if unsafe { args.WebMessageAsJson(&mut raw) }.is_ok() {
                    let json = take_pwstr(raw);
                    if json.starts_with('"') && link.borrow_mut().observe(&json) {
                        return Ok(());
                    }
                    match serde_json::from_str::<BridgeToHostMessage>(&json) {
                        Ok(BridgeToHostMessage::InternalRequest {
                            request_id,
                            op,
                            args: req_args,
                        }) => {
                            let mut src = PWSTR::null();
                            let source_url = if unsafe { args.Source(&mut src) }.is_ok() {
                                take_pwstr(src)
                            } else {
                                String::new()
                            };
                            if canvas::public_operation(&op) {
                                if canvas || !canvas::is_published(&source_url) || request_id.len() > 80 {
                                    return Ok(());
                                }
                            } else if op.starts_with("canvas.") && (!canvas || !canvas::is_canvas(&source_url)) {
                                return Ok(());
                            }
                            let _ = tx.send(HostEvent::InternalRequest {
                                tab_id,
                                source_url,
                                request_id,
                                op,
                                args: req_args,
                            });
                        }
                        Ok(message) => {
                            let _ = tx.send(HostEvent::BridgeMessage { tab_id, message });
                        }
                        // Parse errors may quote untrusted document content.
                        Err(_) => tracing::debug!("Ignoring non-bridge WebMessage on {tab_id}"),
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
        let latest_navigation = Rc::new(std::cell::Cell::new(None));
        let error_navigation = Rc::new(std::cell::Cell::new(None));
        let security = Rc::new(RefCell::new(security::engine::Observer::default()));
        {
            let tx = tx.clone();
            let latest = latest_navigation.clone();
            let published = published.clone();
            let observer = security.clone();
            let link = link.clone();
            let handler = NavigationStartingEventHandler::create(Box::new(move |wv, args| {
                link.borrow_mut().clear();
                if let Some(args) = args {
                    let mut id = 0;
                    latest.set(unsafe { args.NavigationId(&mut id) }.ok().map(|_| id));
                    let mut raw = PWSTR::null();
                    if unsafe { args.Uri(&mut raw) }.is_ok() {
                        let url = take_pwstr(raw);
                        if canvas != canvas::is_canvas(&url) {
                            unsafe { args.SetCancel(true)?; }
                            return Ok(());
                        }
                        published.borrow_mut().start(latest.get(), &url);
                        let document = observer.borrow_mut().begin(wv.as_ref());
                        let _ = tx.send(HostEvent::NavigationStarting { tab_id, url, document });
                    } else if canvas {
                        unsafe { args.SetCancel(true)?; }
                    }
                }
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_NavigationStarting(&handler, &mut token);
            }
        }

        {
            let tx = tx.clone();
            let published = published.clone();
            let error_navigation = error_navigation.clone();
            let handler = ContentLoadingEventHandler::create(Box::new(move |view, args| {
                let mut id = 0;
                let mut raw = PWSTR::null();
                let mut error_page = windows_core::BOOL::from(true);
                let committed = args.and_then(|a| unsafe {
                    a.IsErrorPage(&mut error_page).ok()?;
                    a.NavigationId(&mut id).ok()?;
                    if error_page.as_bool() {
                        error_navigation.set(Some(id));
                        None
                    } else {
                        Some(id)
                    }
                });
                let url = view.and_then(|v| unsafe { v.Source(&mut raw) }.ok().map(|_| take_pwstr(raw)));
                published.borrow_mut().commit(committed, url.as_deref().unwrap_or(""));
                let _ = tx.send(HostEvent::ContentLoading { tab_id });
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_ContentLoading(&handler, &mut token);
            }
        }

        // 3. NavigationCompleted
        {
            let tx = tx.clone();
            let handler = NavigationCompletedEventHandler::create(Box::new(move |wv, args| {
                let mut success = false;
                let mut canceled = false;
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                if let Some(args) = args {
                    // A superseded request can complete after the next one has started.
                    let mut id = 0;
                    let identified = unsafe { args.NavigationId(&mut id) }.is_ok();
                    if identified
                        && latest_navigation.get().is_some_and(|latest| latest != id)
                    {
                        return Ok(());
                    }
                    let error_page = identified && error_navigation.get() == Some(id);
                    let mut ok = windows_core::BOOL::from(false);
                    if unsafe { args.IsSuccess(&mut ok) }.is_ok() {
                        success = ok.as_bool() && !error_page;
                    }
                    if !success {
                        // WebView2 reports an attachment as CONNECTION_ABORTED before
                        // it delivers DownloadStarting, even in a fresh controller.
                        canceled = unsafe { args.WebErrorStatus(&mut status) }.is_ok()
                            && !error_page
                            && matches!(status, COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                                | COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED);
                    }
                }
                // Preserve genuine network failures for retry, including on the first load.
                let retained_source = if !canceled {
                    None
                } else {
                    wv.as_ref().and_then(|wv| {
                        let mut raw = PWSTR::null();
                        unsafe { wv.Source(&mut raw) }.ok().map(|_| take_pwstr(raw))
                    })
                };
                let document = security.borrow().document.get();
                let connection = if success || retained_source.is_some() {
                    security::Connection::Unknown
                } else {
                    security::engine::problem(status)
                };
                let _ = tx.send(HostEvent::NavigationCompleted {
                    tab_id, success, retained_source, document, connection,
                });
                if !canvas && (success || canceled) {
                    if let Some(view) = wv {
                        if let Err(e) = security.borrow_mut().observe(&view, tab_id, tx.clone()) {
                            tracing::debug!("Cannot observe WebView2 connection information: {e}");
                        }
                    }
                }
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
            let handler = NewWindowRequestedEventHandler::create(Box::new(move |wv, args| {
                if let Some(args) = args {
                    let mut raw = PWSTR::null();
                    if unsafe { args.Uri(&mut raw) }.is_ok() {
                        let url = take_pwstr(raw);
                        let _ = unsafe { args.SetHandled(true) };
                        if url == canvas::OPEN {
                            if let Some(document) = published.borrow().document {
                                if let Some(source_url) = wv.and_then(|view| canvas::gesture(&view, &args).ok().flatten()) {
                                    let _ = tx.send(HostEvent::CanvasGesture {tab_id, source_url, document});
                                }
                            }
                            return Ok(());
                        }
                        let mut initiated = windows_core::BOOL::from(false);
                        let _ = unsafe { args.IsUserInitiated(&mut initiated) };
                        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                        let background = link.borrow_mut().background(initiated.as_bool(), &url, ctrl, shift);
                        let _ = tx.send(HostEvent::NewWindowRequested {
                            source_tab_id: tab_id,
                            url,
                            background,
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
                    let mut raw = PWSTR::null();
                    let page_url = if unsafe { wv.Source(&mut raw) }.is_ok() {
                        take_pwstr(raw)
                    } else {
                        String::new()
                    };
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
                                                page_url: page_url.clone(),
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

        // 9b. ProcessFailed -> let the app fail in-flight tool calls and recover the page
        {
            let tx = tx.clone();
            let handler = ProcessFailedEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut raw_kind = Default::default();
                if unsafe { args.ProcessFailedKind(&mut raw_kind) }.is_err() {
                    return Ok(());
                }
                let kind = ProcessFailureKind::from_raw(raw_kind.0);
                let exit_code = args
                    .cast::<ICoreWebView2ProcessFailedEventArgs2>()
                    .ok()
                    .and_then(|a2| {
                        let mut code = 0i32;
                        unsafe { a2.ExitCode(&mut code) }.ok().map(|_| code)
                    });
                tracing::warn!("WebView2 process failure on {tab_id}: {kind:?} exit={exit_code:?}");
                let _ = tx.send(HostEvent::ProcessFailed {
                    tab_id,
                    kind,
                    exit_code,
                });
                Ok(())
            }));
            let mut token = 0i64;
            unsafe {
                let _ = webview.add_ProcessFailed(&handler, &mut token);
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
                        tab_id,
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
                                        tab_id,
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
                                        tab_id,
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
            let host = Rc::downgrade(&inner);
            let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_wv, args| {
                // Private selections must never enter a persisted agent conversation.
                if !host.upgrade().is_some_and(|inner| {
                    inner.borrow().tabs.get(&tab_id).is_some_and(|tab| !tab.in_private)
                }) {
                    return Ok(());
                }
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

    /// Render a crisp 16×16 BGRA (top-down, straight alpha) taskbar overlay badge.
    pub(crate) fn render_taskbar_badge_bgra(attention: TaskbarAttention) -> Vec<u8> {
        const SIZE: usize = 16;
        let mut buf = vec![0u8; SIZE * SIZE * 4];
        let (fill_rgb, ring_rgb, glyph): ((u8, u8, u8), (u8, u8, u8), Option<char>) =
            match attention {
                TaskbarAttention::None => return buf,
                TaskbarAttention::ApprovalNeeded(count) => {
                    let ch = match count {
                        0 | 1 => '1',
                        2 => '2',
                        3 => '3',
                        4 => '4',
                        5 => '5',
                        6 => '6',
                        7 => '7',
                        8 => '8',
                        9 => '9',
                        _ => '+',
                    };
                    ((245, 158, 11), (120, 53, 15), Some(ch))
                }
                TaskbarAttention::AgentFinished => ((56, 189, 248), (12, 74, 110), None),
            };

        let center = 7.5f32;
        let outer_r = 7.3f32;
        let inner_r = 6.0f32;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = x as f32 - center;
                let dy = y as f32 - center;
                let dist = (dx * dx + dy * dy).sqrt();
                let alpha = (outer_r + 0.5 - dist).clamp(0.0, 1.0);
                if alpha <= 0.0 {
                    continue;
                }
                let (r, g, b) = if dist <= inner_r {
                    fill_rgb
                } else {
                    ring_rgb
                };
                let idx = (y * SIZE + x) * 4;
                buf[idx] = b;
                buf[idx + 1] = g;
                buf[idx + 2] = r;
                buf[idx + 3] = (alpha * 255.0).round() as u8;
            }
        }

        if let Some(ch) = glyph {
            // Crisp 5x7 bitmap glyph centered in the 16x16 circle (top-left at (5, 4)).
            let rows: [u8; 7] = match ch {
                '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
                '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
                '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
                '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
                '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
                '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
                '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
                '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
                '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
                _ => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
            };
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5usize {
                    if (bits & (1 << (4 - rx))) != 0 {
                        let px_x = 5 + rx;
                        let px_y = 4 + ry;
                        let idx = (px_y * SIZE + px_x) * 4;
                        buf[idx] = 255;
                        buf[idx + 1] = 255;
                        buf[idx + 2] = 255;
                        buf[idx + 3] = 255;
                    }
                }
            }
        } else {
            // Subtle white inner dot for AgentFinished
            for y in 6..10usize {
                for x in 6..10usize {
                    let dx = x as f32 - center;
                    let dy = y as f32 - center;
                    if (dx * dx + dy * dy).sqrt() <= 2.1 {
                        let idx = (y * SIZE + x) * 4;
                        buf[idx] = 255;
                        buf[idx + 1] = 255;
                        buf[idx + 2] = 255;
                        buf[idx + 3] = 255;
                    }
                }
            }
        }
        buf
    }

    fn create_taskbar_badge_hicon(attention: TaskbarAttention) -> Option<HICON> {
        let pixels = render_taskbar_badge_bgra(attention);
        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 16,
                    biHeight: -16, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits_ptr: *mut c_void = std::ptr::null_mut();
            let hbm_color =
                CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
            if bits_ptr.is_null() {
                let _ = DeleteObject(hbm_color.into());
                return None;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits_ptr as *mut u8, pixels.len());

            let hbm_mask = CreateBitmap(16, 16, 1, 1, None);
            let icon_info = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: hbm_mask,
                hbmColor: hbm_color,
            };
            let hicon = CreateIconIndirect(&icon_info).ok();
            let _ = DeleteObject(hbm_color.into());
            let _ = DeleteObject(hbm_mask.into());
            hicon
        }
    }
}

#[cfg(windows)]
pub use win::{CaptureLease, WebViewHost, move_to_recycle_bin, system_downloads_folder};

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F5, VK_F12, VK_LEFT, VK_RIGHT, VK_TAB};

    #[test]
    fn shortcut_mapper_handles_browser_and_agent_keys() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_F10, VK_NEXT, VK_PRIOR};
        for (vk, shift, key) in [
            (VK_NEXT.0 as u32, false, BrowserShortcut::NextTab),
            (VK_PRIOR.0 as u32, false, BrowserShortcut::PrevTab),
            (VK_F10.0 as u32, true, BrowserShortcut::TabContext),
            (b'A' as u32, true, BrowserShortcut::SearchTabs),
            (b'K' as u32, true, BrowserShortcut::Agents),
            (b'D' as u32, false, BrowserShortcut::AddFavorite),
            (b'O' as u32, true, BrowserShortcut::ManageFavorites),
        ] {
            assert_eq!(win::map_virtual_key_to_shortcut(vk,true,shift,false), Some(key));
            assert_eq!(win::map_virtual_key_to_shortcut(vk,true,shift,true), None);
        }
        // On US keyboards a literal '+' requires Shift on the equals key.
        for shifted in [true, false] {
            assert_eq!(
                win::map_virtual_key_to_shortcut(0xBB, true, shifted, false),
                Some(BrowserShortcut::ZoomIn)
            );
        }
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

    #[test]
    fn taskbar_badge_renders_distinct_approval_and_finished_icons() {
        let approval_1 = win::render_taskbar_badge_bgra(TaskbarAttention::ApprovalNeeded(1));
        let approval_many = win::render_taskbar_badge_bgra(TaskbarAttention::ApprovalNeeded(12));
        let finished = win::render_taskbar_badge_bgra(TaskbarAttention::AgentFinished);
        assert_eq!(approval_1.len(), 16 * 16 * 4);
        assert_eq!(approval_many.len(), 16 * 16 * 4);
        assert_eq!(finished.len(), 16 * 16 * 4);
        // Corner pixel (0,0) is fully transparent
        assert_eq!(approval_1[3], 0);
        assert_eq!(finished[3], 0);
        // Center pixel (7,7) is opaque
        let center_alpha = approval_1[(7 * 16 + 7) * 4 + 3];
        assert_eq!(center_alpha, 255);
        assert_ne!(approval_1, approval_many);
        assert_ne!(approval_1, finished);
    }
}

#[cfg(test)]
mod process_failure_tests {
    use super::ProcessFailureKind;

    #[test]
    fn process_failure_kind_maps_webview2_values() {
        assert_eq!(ProcessFailureKind::from_raw(0), ProcessFailureKind::BrowserProcessExited);
        assert_eq!(ProcessFailureKind::from_raw(1), ProcessFailureKind::RenderProcessExited);
        assert_eq!(
            ProcessFailureKind::from_raw(2),
            ProcessFailureKind::RenderProcessUnresponsive
        );
        assert_eq!(
            ProcessFailureKind::from_raw(3),
            ProcessFailureKind::FrameRenderProcessExited
        );
        assert_eq!(ProcessFailureKind::from_raw(6), ProcessFailureKind::GpuProcessExited);
        assert_eq!(ProcessFailureKind::from_raw(9), ProcessFailureKind::Other(9));
    }

    #[test]
    fn only_main_frame_renderer_failures_need_page_recovery() {
        assert!(ProcessFailureKind::RenderProcessExited.needs_page_recovery());
        assert!(ProcessFailureKind::RenderProcessUnresponsive.needs_page_recovery());
        assert!(!ProcessFailureKind::GpuProcessExited.needs_page_recovery());
        assert!(!ProcessFailureKind::FrameRenderProcessExited.needs_page_recovery());
        assert!(!ProcessFailureKind::BrowserProcessExited.needs_page_recovery());
    }
}
