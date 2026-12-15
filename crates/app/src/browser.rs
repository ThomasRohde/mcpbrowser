use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use agent_host::{
    AgentEvent, AgentKind, AgentSessionHandle, SessionSelector, SessionSelectorRole,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::bubble::{Bubble, BubbleVariant};
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants as _};
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::message::{
    Message, MessageAlignment, MessageContent, MessageFooter, MessageHeader,
};
use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::component::shimmer::ShimmerText;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, Theme, ThemeMode,
    TitleBar, h_resizable, resizable_panel,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mcp_hub::{
    BrowserSnapshot, McpCommand, McpHubHandle, TabExposurePolicy, TabSummary, TabToolsSnapshot,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;
use webmcp_protocol::{
    BridgeConfig, BridgeToHostMessage, HostToBridgeMessage, TabId, ToolDescriptor,
    ToolInvocationResult, ToolSource, TraceEvent, TraceKind,
};
use webview_host::{BrowserShortcut, HostEvent, WebViewHost};

use crate::report::WebMcpReport;
use crate::settings::{AppSettings, Bookmark};
use crate::webview_element::WebViewViewport;

gpui_kit::actions!(
    mcpbrowser,
    [
        OpenCommandPalette,
        FocusUrlBar,
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        SelectTab7,
        SelectTab8,
        SelectTab9,
        GoBack,
        GoForward,
        ReloadPage,
        FocusAgentChat,
        OpenToolsInspector,
        ToggleSideDock,
        OpenDevTools,
        EscapePressed,
    ]
);

pub fn bind_browser_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-k", OpenCommandPalette, None),
        KeyBinding::new("ctrl-l", FocusUrlBar, None),
        KeyBinding::new("alt-d", FocusUrlBar, None),
        KeyBinding::new("ctrl-t", NewTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new("ctrl-1", SelectTab1, None),
        KeyBinding::new("ctrl-2", SelectTab2, None),
        KeyBinding::new("ctrl-3", SelectTab3, None),
        KeyBinding::new("ctrl-4", SelectTab4, None),
        KeyBinding::new("ctrl-5", SelectTab5, None),
        KeyBinding::new("ctrl-6", SelectTab6, None),
        KeyBinding::new("ctrl-7", SelectTab7, None),
        KeyBinding::new("ctrl-8", SelectTab8, None),
        KeyBinding::new("ctrl-9", SelectTab9, None),
        KeyBinding::new("alt-left", GoBack, None),
        KeyBinding::new("alt-right", GoForward, None),
        KeyBinding::new("ctrl-r", ReloadPage, None),
        KeyBinding::new("f5", ReloadPage, None),
        KeyBinding::new("ctrl-i", FocusAgentChat, None),
        KeyBinding::new("ctrl-shift-i", OpenToolsInspector, None),
        KeyBinding::new("ctrl-b", ToggleSideDock, None),
        KeyBinding::new("f12", OpenDevTools, None),
        KeyBinding::new("escape", EscapePressed, Some("Browser")),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Agent,
    Tools,
    Trace,
    Settings,
}

impl InspectorTab {
    fn index(self) -> usize {
        match self {
            Self::Agent => 0,
            Self::Tools => 1,
            Self::Trace => 2,
            Self::Settings => 3,
        }
    }

    fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Agent,
            1 => Self::Tools,
            2 => Self::Trace,
            _ => Self::Settings,
        }
    }
}

#[derive(Debug, Clone)]
struct TabState {
    id: TabId,
    title: String,
    url: String,
    origin: String,
    can_go_back: bool,
    can_go_forward: bool,
    loading: bool,
    ready: bool,
    native_doc_api: bool,
    native_nav_api: bool,
    tools: Vec<ToolDescriptor>,
    selected_tool: Option<String>,
    in_flight_call_id: Option<String>,
    pending_hitl: Option<String>,
    last_result: Option<ToolInvocationResult>,
}

impl TabState {
    fn new(id: TabId, url: String) -> Self {
        Self {
            id,
            title: "New Tab".to_string(),
            url,
            origin: String::new(),
            can_go_back: false,
            can_go_forward: false,
            loading: true,
            ready: false,
            native_doc_api: false,
            native_nav_api: false,
            tools: Vec::new(),
            selected_tool: None,
            in_flight_call_id: None,
            pending_hitl: None,
            last_result: None,
        }
    }
}

struct PendingApproval {
    call_id: String,
    tab_id: TabId,
    tool_name: String,
    origin: String,
    arguments: serde_json::Value,
    response_tx: oneshot::Sender<Result<ToolInvocationResult, String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunnerMode {
    Form,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SchemaFieldKind {
    Text,
    Number,
    Integer,
    Boolean,
    Enum(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
struct SchemaField {
    name: String,
    kind: SchemaFieldKind,
    required: bool,
    description: Option<String>,
    default_value: Option<serde_json::Value>,
}

fn extract_schema_fields(schema: &serde_json::Value) -> Vec<SchemaField> {
    let mut fields = Vec::new();
    let required_set: HashSet<String> = schema
        .get("required")
        .and_then(|r| r.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let Some(props) = schema.get("properties").and_then(|p| p.as_object()) else {
        return fields;
    };

    for (name, prop) in props {
        let description = prop
            .get("description")
            .and_then(|d| d.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let default_value = prop.get("default").cloned();

        let kind = if let Some(enum_arr) = prop.get("enum").and_then(|e| e.as_array()) {
            let vals: Vec<String> = enum_arr
                .iter()
                .filter_map(|v| match v {
                    serde_json::Value::String(s) => Some(s.clone()),
                    other => Some(other.to_string()),
                })
                .collect();
            if vals.is_empty() {
                SchemaFieldKind::Text
            } else {
                SchemaFieldKind::Enum(vals)
            }
        } else {
            match prop.get("type").and_then(|t| t.as_str()) {
                Some("boolean") => SchemaFieldKind::Boolean,
                Some("integer") => SchemaFieldKind::Integer,
                Some("number") => SchemaFieldKind::Number,
                _ => SchemaFieldKind::Text,
            }
        };

        fields.push(SchemaField {
            name: name.clone(),
            kind,
            required: required_set.contains(name),
            description,
            default_value,
        });
    }

    // Keep required fields first, then alphabetical for deterministic UI layout
    fields.sort_by(|a, b| b.required.cmp(&a.required).then_with(|| a.name.cmp(&b.name)));
    fields
}

#[derive(Debug, Clone)]
enum PaletteAction {
    OpenTool(String),
    SwitchTab(TabId),
    NavigateUrl(String),
    SelectAgent(AgentKind),
    ToggleTheme,
    ToggleDock,
    ToggleBookmark,
    NewTab,
    NewChat,
    RescanTools,
    RunCdpProbe,
    OpenDevTools,
    ExportMarkdown,
    ExportJson,
    FocusUrl,
    FocusAgent,
}

#[derive(Debug, Clone)]
struct SavedChatSession {
    id: usize,
    title: String,
    agent: AgentKind,
    entries: Vec<ChatEntry>,
}

#[derive(Debug, Clone)]
enum ChatEntry {
    User {
        id: usize,
        text: String,
    },
    Assistant {
        id: usize,
        text: String,
        prompt_text: Option<String>,
        created_at: String,
    },
    ToolCall {
        id: usize,
        tool_call_id: String,
        bridge_call_id: Option<String>,
        title: String,
        raw_tool_name: String,
        status: String,
        arguments: Option<serde_json::Value>,
        result: Option<String>,
        duration_ms: Option<u64>,
        ok: Option<bool>,
    },
    Notice {
        text: String,
        is_error: bool,
    },
}

pub struct BrowserApp {
    playground_url: String,
    runtime: Arc<tokio::runtime::Runtime>,
    mcp_hub: McpHubHandle,
    root_focus: FocusHandle,
    app_logo: Arc<gpui_kit::Image>,

    settings_path: PathBuf,
    settings: AppSettings,
    settings_saved_notice: Option<String>,

    webview_host: Option<WebViewHost>,
    host_error: Option<String>,
    env_ready: bool,
    cdp_probe_output: Option<String>,

    tabs: Vec<TabState>,
    active_tab_id: TabId,
    next_tab_id: u64,

    url_input: Entity<InputState>,
    args_input: Entity<TextareaState>,
    prompt_input: Entity<TextareaState>,
    custom_cmd_input: Entity<InputState>,
    custom_args_input: Entity<InputState>,
    custom_env_input: Entity<TextareaState>,
    system_ctx_input: Entity<TextareaState>,
    direct_url_input: Entity<InputState>,
    direct_model_input: Entity<InputState>,
    direct_key_input: Entity<InputState>,
    chat_scroller: Entity<MessageScrollerState>,
    command_state: Entity<CommandState>,
    command_palette_open: bool,
    _subscriptions: Vec<Subscription>,

    inspector_open: bool,
    inspector_tab: InspectorTab,
    traces: Vec<TraceEvent>,
    report_notice: Option<String>,
    last_action_summary: Option<String>,
    status_toast: Option<(String, bool)>,

    // MCP <-> WebView2 bridge routing & HITL
    pending_mcp_calls: HashMap<String, oneshot::Sender<Result<ToolInvocationResult, String>>>,
    pending_approvals: Vec<PendingApproval>,
    copied_notice: Option<String>,
    copied_message_id: Option<usize>,

    // Embedded agent state
    agent_session: Option<AgentSessionHandle>,
    agent_status: String,
    agent_connected_name: Option<String>,
    agent_selectors: Vec<SessionSelector>,
    agent_busy: bool,
    queued_prompt: Option<String>,
    last_user_prompt: Option<String>,
    chat_entries: Vec<ChatEntry>,
    chat_history: Vec<SavedChatSession>,
    next_session_id: usize,
    expanded_tool_calls: HashSet<usize>,
    next_chat_id: usize,

    // Schema Form Runner state
    runner_mode: RunnerMode,
    form_fields: Vec<SchemaField>,
    form_text_inputs: HashMap<String, Entity<InputState>>,
    form_bool_values: HashMap<String, bool>,
    form_enum_values: HashMap<String, String>,
}

impl BrowserApp {
    pub fn new(
        playground_url: String,
        runtime: Arc<tokio::runtime::Runtime>,
        mcp_hub: McpHubHandle,
        mcp_cmd_rx: Option<mpsc::UnboundedReceiver<McpCommand>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings_path = AppSettings::default_path();
        let settings = AppSettings::load_from(&settings_path);

        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search or enter URL (e.g. https://...)")
                .default_value(playground_url.clone())
        });

        let args_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("{\n  \"param\": \"value\"\n}")
                .default_value("{}")
        });

        let prompt_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .submit_on_enter(true)
                .placeholder("Ask anything about this page...")
        });
        let chat_scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let command_state = cx.new(|cx| CommandState::new(window, cx));
        let root_focus = cx.focus_handle();
        let app_logo = Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Png,
            include_bytes!("../../../assets/mcpbrowser-logo.png").to_vec(),
        ));

        let custom_cmd_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. agy, npx, or C:\\path\\to\\agent.exe")
                .default_value(settings.custom_agent.command.clone())
        });

        let custom_args_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. acp --stdio")
                .default_value(settings.custom_agent.args.clone())
        });

        let custom_env_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("KEY=VALUE (one per line)")
                .default_value(settings.custom_agent.env_lines.clone())
        });

        let system_ctx_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Optional extra instructions prepended to every agent prompt...")
                .default_value(settings.custom_agent.system_context.clone())
        });

        let direct_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://generativelanguage.googleapis.com/v1beta/openai or http://localhost:11434/v1")
                .default_value(settings.direct_api.base_url.clone())
        });

        let direct_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. gemini-2.5-flash, gpt-4.1-mini, qwen3:8b")
                .default_value(settings.direct_api.model.clone())
        });

        let direct_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Optional (falls back to GEMINI_API_KEY / OPENAI_API_KEY)")
                .default_value(settings.direct_api.api_key.clone())
        });

        let url_sub = cx.subscribe_in(&url_input, window, |this, state, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let raw = state.read(cx).value().to_string();
                this.navigate_active_to(&raw, window, cx);
            }
        });

        let prompt_sub = cx.subscribe_in(&prompt_input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.send_agent_prompt(None, window, cx);
            }
        });

        let first_tab_id = TabId(1);
        let first_tab = TabState::new(first_tab_id, playground_url.clone());

        let (webview_host, host_error, event_rx) =
            init_webview_host(window, settings.bridge_config.clone());

        if let Some(host) = &webview_host {
            host.set_color_scheme(settings.dark_mode);
            host.create_tab(first_tab_id, playground_url.clone());
            host.set_active_tab(first_tab_id);
        }

        if let Some(mut rx) = event_rx {
            cx.spawn_in(window, async move |this, cx| {
                while let Some(ev) = rx.recv().await {
                    let keep_going = this
                        .update_in(cx, |app, window, cx| {
                            app.handle_host_event(ev, window, cx);
                        })
                        .is_ok();
                    if !keep_going {
                        break;
                    }
                }
            })
            .detach();
        }

        if let Some(mut cmd_rx) = mcp_cmd_rx {
            cx.spawn_in(window, async move |this, cx| {
                while let Some(cmd) = cmd_rx.recv().await {
                    let keep_going = this
                        .update_in(cx, |app, window, cx| {
                            app.handle_mcp_command(cmd, window, cx);
                        })
                        .is_ok();
                    if !keep_going {
                        break;
                    }
                }
            })
            .detach();
        }

        let mut app = Self {
            playground_url,
            runtime,
            mcp_hub,
            root_focus,
            app_logo,
            settings_path,
            settings,
            settings_saved_notice: None,
            webview_host,
            host_error,
            env_ready: false,
            cdp_probe_output: None,
            tabs: vec![first_tab],
            active_tab_id: first_tab_id,
            next_tab_id: 2,
            url_input,
            args_input,
            prompt_input,
            custom_cmd_input,
            custom_args_input,
            custom_env_input,
            system_ctx_input,
            direct_url_input,
            direct_model_input,
            direct_key_input,
            chat_scroller,
            command_state,
            command_palette_open: false,
            _subscriptions: vec![url_sub, prompt_sub],
            inspector_open: true,
            inspector_tab: InspectorTab::Agent,
            traces: Vec::new(),
            report_notice: None,
            last_action_summary: None,
            status_toast: None,
            pending_mcp_calls: HashMap::new(),
            pending_approvals: Vec::new(),
            copied_notice: None,
            copied_message_id: None,
            agent_session: None,
            agent_status: "Offline".to_string(),
            agent_connected_name: None,
            agent_selectors: Vec::new(),
            agent_busy: false,
            queued_prompt: None,
            last_user_prompt: None,
            chat_entries: Vec::new(),
            chat_history: Vec::new(),
            next_session_id: 1,
            expanded_tool_calls: HashSet::new(),
            next_chat_id: 1,
            runner_mode: RunnerMode::Form,
            form_fields: Vec::new(),
            form_text_inputs: HashMap::new(),
            form_bool_values: HashMap::new(),
            form_enum_values: HashMap::new(),
        };

        app.sync_mcp_hub();
        app.push_trace(
            first_tab_id,
            TraceKind::BridgeInit,
            format!(
                "Internal WebMCP bridge ready (external endpoint {})",
                app.mcp_hub.endpoint_url()
            ),
            None,
        );

        app
    }

    fn save_settings(&self) {
        self.settings.save_to(&self.settings_path);
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.dark_mode = !self.settings.dark_mode;
        let mode = if self.settings.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, Some(window), cx);
        if let Some(host) = &self.webview_host {
            host.set_color_scheme(self.settings.dark_mode);
        }
        self.save_settings();
        cx.notify();
    }

    fn push_chat_entry(&mut self, entry: ChatEntry, cx: &mut Context<Self>) {
        self.chat_entries.push(entry);
        self.chat_scroller.update(cx, |scroller, cx| {
            scroller.append(1, cx);
        });
    }

    fn archive_current_chat(&mut self) {
        if self.chat_entries.is_empty() {
            return;
        }
        let title = self
            .chat_entries
            .iter()
            .find_map(|e| match e {
                ChatEntry::User { text, .. } => Some(truncate_str(text.trim(), 42)),
                _ => None,
            })
            .unwrap_or_else(|| "Agent Session".to_string());
        let id = self.next_session_id;
        self.next_session_id += 1;
        self.chat_history.insert(
            0,
            SavedChatSession {
                id,
                title,
                agent: self.settings.selected_agent,
                entries: std::mem::take(&mut self.chat_entries),
            },
        );
        if self.chat_history.len() > 12 {
            self.chat_history.truncate(12);
        }
    }

    fn start_new_chat(&mut self, cx: &mut Context<Self>) {
        self.archive_current_chat();
        self.expanded_tool_calls.clear();
        self.copied_message_id = None;
        self.chat_scroller.update(cx, |scroller, cx| {
            scroller.reset(0, cx);
        });
        self.set_status_toast("Started new chat (previous saved to History)", false, cx);
    }

    fn restore_chat_session(&mut self, session_id: usize, cx: &mut Context<Self>) {
        let Some(pos) = self.chat_history.iter().position(|s| s.id == session_id) else {
            return;
        };
        let restored = self.chat_history.remove(pos);
        self.archive_current_chat();
        self.chat_entries = restored.entries;
        self.expanded_tool_calls.clear();
        self.copied_message_id = None;
        let len = self.chat_entries.len();
        self.chat_scroller.update(cx, |scroller, cx| {
            scroller.reset(len, cx);
        });
        self.set_status_toast(format!("Restored chat · {}", restored.title), false, cx);
    }

    fn toggle_tool_call_expanded(&mut self, entry_id: usize, row_ix: usize, cx: &mut Context<Self>) {
        if !self.expanded_tool_calls.remove(&entry_id) {
            self.expanded_tool_calls.insert(entry_id);
        }
        self.chat_scroller.update(cx, |scroller, cx| {
            let count = scroller.item_count();
            if row_ix < count {
                scroller.remeasure_items(row_ix..row_ix + 1, cx);
            }
        });
        cx.notify();
    }

    fn open_tool_in_inspector(
        &mut self,
        tool_name: String,
        args: Option<serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.inspector_open = true;
        self.inspector_tab = InspectorTab::Tools;
        self.select_tool(tool_name.clone(), window, cx);
        if let Some(val) = args {
            if let Some(tool) = self
                .active_tab()
                .and_then(|t| t.tools.iter().find(|tool| tool.name == tool_name))
                .cloned()
            {
                self.sync_form_from_tool(&tool, Some(&val), window, cx);
            }
            if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                self.args_input.update(cx, |s, cx| {
                    s.set_value(pretty, window, cx);
                });
            }
        }
        cx.notify();
    }

    fn sync_form_from_tool(
        &mut self,
        tool: &ToolDescriptor,
        initial_args: Option<&serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = extract_schema_fields(&tool.input_schema);
        let sample = initial_args
            .cloned()
            .unwrap_or_else(|| tool.sample_arguments());

        self.form_text_inputs.clear();
        self.form_bool_values.clear();
        self.form_enum_values.clear();

        for field in &fields {
            let val = sample
                .get(&field.name)
                .or(field.default_value.as_ref());
            match &field.kind {
                SchemaFieldKind::Boolean => {
                    let b = val.and_then(|v| v.as_bool()).unwrap_or(false);
                    self.form_bool_values.insert(field.name.clone(), b);
                }
                SchemaFieldKind::Enum(opts) => {
                    let chosen = val
                        .and_then(|v| v.as_str().map(String::from))
                        .or_else(|| opts.first().cloned())
                        .unwrap_or_default();
                    self.form_enum_values.insert(field.name.clone(), chosen);
                }
                SchemaFieldKind::Text | SchemaFieldKind::Number | SchemaFieldKind::Integer => {
                    let initial_str = match val {
                        Some(serde_json::Value::String(s)) => s.clone(),
                        Some(serde_json::Value::Number(n)) => n.to_string(),
                        Some(serde_json::Value::Null) | None => String::new(),
                        Some(other) => other.to_string(),
                    };
                    let placeholder = match &field.kind {
                        SchemaFieldKind::Integer => "integer",
                        SchemaFieldKind::Number => "number",
                        _ => field.description.as_deref().unwrap_or("value"),
                    }
                    .to_string();
                    let entity = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(placeholder)
                            .default_value(initial_str)
                    });
                    self.form_text_inputs.insert(field.name.clone(), entity);
                }
            }
        }
        self.form_fields = fields;
    }

    fn build_args_from_form(&self, cx: &App) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for field in &self.form_fields {
            match &field.kind {
                SchemaFieldKind::Boolean => {
                    let b = self.form_bool_values.get(&field.name).copied().unwrap_or(false);
                    map.insert(field.name.clone(), serde_json::Value::Bool(b));
                }
                SchemaFieldKind::Enum(_) => {
                    if let Some(v) = self.form_enum_values.get(&field.name) {
                        if !v.is_empty() || field.required {
                            map.insert(field.name.clone(), serde_json::Value::String(v.clone()));
                        }
                    }
                }
                SchemaFieldKind::Integer => {
                    if let Some(inp) = self.form_text_inputs.get(&field.name) {
                        let raw = inp.read(cx).value().trim().to_string();
                        if let Ok(n) = raw.parse::<i64>() {
                            map.insert(field.name.clone(), serde_json::json!(n));
                        } else if !raw.is_empty() {
                            map.insert(field.name.clone(), serde_json::Value::String(raw));
                        }
                    }
                }
                SchemaFieldKind::Number => {
                    if let Some(inp) = self.form_text_inputs.get(&field.name) {
                        let raw = inp.read(cx).value().trim().to_string();
                        if let Ok(n) = raw.parse::<f64>() {
                            if let Some(num) = serde_json::Number::from_f64(n) {
                                map.insert(field.name.clone(), serde_json::Value::Number(num));
                            }
                        } else if !raw.is_empty() {
                            map.insert(field.name.clone(), serde_json::Value::String(raw));
                        }
                    }
                }
                SchemaFieldKind::Text => {
                    if let Some(inp) = self.form_text_inputs.get(&field.name) {
                        let raw = inp.read(cx).value().to_string();
                        if !raw.is_empty() || field.required {
                            map.insert(field.name.clone(), serde_json::Value::String(raw));
                        }
                    }
                }
            }
        }
        serde_json::Value::Object(map)
    }

    fn switch_runner_mode(
        &mut self,
        mode: RunnerMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.runner_mode == mode {
            return;
        }
        if mode == RunnerMode::Json && !self.form_fields.is_empty() {
            let val = self.build_args_from_form(cx);
            if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                self.args_input.update(cx, |s, cx| {
                    s.set_value(pretty, window, cx);
                });
            }
        } else if mode == RunnerMode::Form {
            let raw = self.args_input.read(cx).value().to_string();
            let parsed = serde_json::from_str::<serde_json::Value>(&raw).ok();
            if let Some(tool) = self.active_tab().and_then(|t| {
                t.selected_tool
                    .as_ref()
                    .and_then(|n| t.tools.iter().find(|tool| &tool.name == n))
                    .cloned()
            }) {
                self.sync_form_from_tool(&tool, parsed.as_ref(), window, cx);
            }
        }
        self.runner_mode = mode;
        cx.notify();
    }

    fn highlight_tool_in_page(&mut self, tool_name: String, cx: &mut Context<Self>) {
        let tab_id = self.active_tab_id;
        if let Some(host) = &self.webview_host {
            let _ = host.send_bridge_message(
                tab_id,
                &HostToBridgeMessage::HighlightTool {
                    tool_name: tool_name.clone(),
                },
            );
            self.set_status_toast(format!("Highlighted <form toolname=\"{tool_name}\"> in page"), false, cx);
        }
    }

    fn apply_agent_selector(
        &mut self,
        is_mode: bool,
        config_id: String,
        choice_id: String,
        choice_name: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = &self.agent_session {
            if is_mode {
                handle.set_mode(choice_id.clone());
            } else {
                handle.set_config_option(config_id.clone(), choice_id.clone());
            }
            for sel in &mut self.agent_selectors {
                if (is_mode && sel.is_mode) || (!is_mode && sel.config_id == config_id) {
                    sel.current_id = choice_id.clone();
                }
            }
            self.set_status_toast(format!("Switched to {choice_name}"), false, cx);
        }
    }

    fn focus_url_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(host) = &self.webview_host {
            host.focus_host_window();
        }
        window.activate_window();
        self.url_input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn focus_agent_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(host) = &self.webview_host {
            host.focus_host_window();
        }
        self.inspector_open = true;
        self.inspector_tab = InspectorTab::Agent;
        window.activate_window();
        self.prompt_input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn switch_tab_by_offset(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            return;
        }
        let cur = self
            .tabs
            .iter()
            .position(|t| t.id == self.active_tab_id)
            .unwrap_or(0) as isize;
        let len = self.tabs.len() as isize;
        let next = ((cur + delta) % len + len) % len;
        let target_id = self.tabs[next as usize].id;
        self.switch_tab(target_id, window, cx);
    }

    fn select_tab_by_index(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let target = if idx == 8 {
            self.tabs.last().map(|t| t.id)
        } else {
            self.tabs.get(idx).map(|t| t.id)
        };
        if let Some(id) = target {
            self.switch_tab(id, window, cx);
        }
    }

    fn set_status_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.status_toast = Some((msg.into(), is_error));
        cx.notify();
    }

    fn is_url_bookmarked(&self, url: &str) -> bool {
        self.settings.bookmarks.iter().any(|b| b.url == url)
    }

    fn toggle_bookmark_active(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().cloned() else {
            return;
        };
        let url = tab.url.trim().to_string();
        if url.is_empty() || url == "about:blank" {
            return;
        }
        if let Some(pos) = self.settings.bookmarks.iter().position(|b| b.url == url) {
            let removed = self.settings.bookmarks.remove(pos);
            self.save_settings();
            self.set_status_toast(format!("Removed bookmark · {}", removed.title), false, cx);
        } else {
            let title = if tab.title.trim().is_empty() || tab.title == "New Tab" {
                url.clone()
            } else {
                tab.title.clone()
            };
            self.settings.bookmarks.push(Bookmark {
                title: title.clone(),
                url,
            });
            self.save_settings();
            self.set_status_toast(format!("Bookmarked · {title}"), false, cx);
        }
    }

    fn remove_bookmark(&mut self, url: &str, cx: &mut Context<Self>) {
        self.settings.bookmarks.retain(|b| b.url != url);
        self.save_settings();
        self.set_status_toast("Bookmark removed", false, cx);
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(host) = &self.webview_host {
            host.focus_host_window();
            host.set_viewport_visible(false);
        }
        self.command_palette_open = true;
        window.activate_window();
        self.command_state.update(cx, |state, cx| {
            state.set_query("", window, cx);
        });
        let state_handle = self.command_state.clone();
        cx.defer_in(window, move |_this, window, cx| {
            state_handle.update(cx, |state, cx| {
                state.focus(window, cx);
            });
        });
        cx.notify();
    }

    fn close_command_palette(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.command_palette_open {
            return;
        }
        self.command_palette_open = false;
        if let Some(host) = &self.webview_host {
            host.set_viewport_visible(true);
        }
        cx.notify();
    }

    fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette_open {
            self.close_command_palette(window, cx);
        } else {
            self.open_command_palette(window, cx);
        }
    }

    fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_command_palette(window, cx);
        match action {
            PaletteAction::OpenTool(name) => {
                self.open_tool_in_inspector(name, None, window, cx);
            }
            PaletteAction::SwitchTab(tab_id) => {
                self.switch_tab(tab_id, window, cx);
            }
            PaletteAction::NavigateUrl(url) => {
                self.navigate_active_to(&url, window, cx);
            }
            PaletteAction::SelectAgent(kind) => {
                self.select_agent(kind, cx);
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Agent;
                self.set_status_toast(format!("Agent -> {}", kind.display_name()), false, cx);
            }
            PaletteAction::ToggleTheme => self.toggle_theme(window, cx),
            PaletteAction::ToggleDock => {
                self.inspector_open = !self.inspector_open;
                cx.notify();
            }
            PaletteAction::ToggleBookmark => self.toggle_bookmark_active(cx),
            PaletteAction::NewTab => {
                let url = self.playground_url.clone();
                self.open_new_tab(url, window, cx);
            }
            PaletteAction::NewChat => {
                self.start_new_chat(cx);
                self.focus_agent_chat(window, cx);
            }
            PaletteAction::RescanTools => {
                self.refresh_active_tools(cx);
                self.set_status_toast("Rescanned page WebMCP tools", false, cx);
            }
            PaletteAction::RunCdpProbe => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Settings;
                self.run_cdp_webmcp_probe(cx);
            }
            PaletteAction::OpenDevTools => {
                if let Some(host) = &self.webview_host {
                    host.open_devtools(self.active_tab_id);
                }
            }
            PaletteAction::ExportMarkdown => self.export_report(false, cx),
            PaletteAction::ExportJson => self.export_report(true, cx),
            PaletteAction::FocusUrl => self.focus_url_bar(window, cx),
            PaletteAction::FocusAgent => self.focus_agent_chat(window, cx),
        }
    }

    fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette_open {
            self.close_command_palette(window, cx);
            return;
        }
        if self.agent_busy {
            if let Some(handle) = &self.agent_session {
                handle.cancel_turn();
            }
            self.queued_prompt = None;
            cx.notify();
        }
    }

    fn handle_shortcut(
        &mut self,
        shortcut: BrowserShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active_id = self.active_tab_id;
        match shortcut {
            BrowserShortcut::CommandPalette => {
                self.toggle_command_palette(window, cx);
            }
            BrowserShortcut::FocusUrlBar => self.focus_url_bar(window, cx),
            BrowserShortcut::NewTab => {
                let url = self.playground_url.clone();
                self.open_new_tab(url, window, cx);
            }
            BrowserShortcut::CloseTab => self.close_tab(active_id, window, cx),
            BrowserShortcut::NextTab => self.switch_tab_by_offset(1, window, cx),
            BrowserShortcut::PrevTab => self.switch_tab_by_offset(-1, window, cx),
            BrowserShortcut::SelectTab(idx) => self.select_tab_by_index(idx, window, cx),
            BrowserShortcut::Back => {
                if let Some(host) = &self.webview_host {
                    host.go_back(active_id);
                }
            }
            BrowserShortcut::Forward => {
                if let Some(host) = &self.webview_host {
                    host.go_forward(active_id);
                }
            }
            BrowserShortcut::Reload => {
                if let Some(host) = &self.webview_host {
                    host.reload(active_id);
                }
            }
            BrowserShortcut::FocusAgent => self.focus_agent_chat(window, cx),
            BrowserShortcut::OpenTools => {
                if let Some(host) = &self.webview_host {
                    host.focus_host_window();
                }
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Tools;
                cx.notify();
            }
            BrowserShortcut::ToggleDock => {
                self.inspector_open = !self.inspector_open;
                cx.notify();
            }
            BrowserShortcut::OpenDevTools => {
                if let Some(host) = &self.webview_host {
                    host.open_devtools(active_id);
                }
            }
        }
    }

    fn active_tab(&self) -> Option<&TabState> {
        self.tabs.iter().find(|t| t.id == self.active_tab_id)
    }

    fn active_tab_mut(&mut self) -> Option<&mut TabState> {
        let id = self.active_tab_id;
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn tab_mut(&mut self, id: TabId) -> Option<&mut TabState> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn sync_mcp_hub(&self) {
        let active = self.active_tab();
        let snapshot = BrowserSnapshot {
            active_tab: self.active_tab_id,
            active_url: active.map(|t| t.url.clone()).unwrap_or_default(),
            active_title: active.map(|t| t.title.clone()).unwrap_or_default(),
            active_origin: active.map(|t| t.origin.clone()).unwrap_or_default(),
            active_tools: active.map(|t| t.tools.clone()).unwrap_or_default(),
            tabs: self
                .tabs
                .iter()
                .map(|t| TabSummary {
                    id: t.id,
                    title: t.title.clone(),
                    url: t.url.clone(),
                    origin: t.origin.clone(),
                    tool_count: t.tools.len(),
                    active: t.id == self.active_tab_id,
                })
                .collect(),
            all_tab_tools: self
                .tabs
                .iter()
                .map(|t| TabToolsSnapshot {
                    id: t.id,
                    title: t.title.clone(),
                    url: t.url.clone(),
                    origin: t.origin.clone(),
                    tools: t.tools.clone(),
                })
                .collect(),
            exposure_policy: self.settings.tab_exposure_policy,
        };
        self.mcp_hub.update_snapshot(snapshot);
    }

    fn push_trace(
        &mut self,
        tab_id: TabId,
        kind: TraceKind,
        summary: impl Into<String>,
        detail: Option<serde_json::Value>,
    ) {
        self.traces
            .insert(0, TraceEvent::new(tab_id, kind, summary, detail));
        if self.traces.len() > 250 {
            self.traces.truncate(250);
        }
    }

    fn normalize_url(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return "about:blank".to_string();
        }
        if trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("file://")
            || trimmed.starts_with("about:")
        {
            trimmed.to_string()
        } else if trimmed.starts_with("localhost") || trimmed.starts_with("127.0.0.1") {
            format!("http://{trimmed}")
        } else {
            format!("https://{trimmed}")
        }
    }

    fn navigate_active_to(&mut self, raw_url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let url = Self::normalize_url(raw_url);
        let tab_id = self.active_tab_id;
        if let Some(tab) = self.tab_mut(tab_id) {
            tab.url = url.clone();
            tab.loading = true;
            tab.tools.clear();
            tab.selected_tool = None;
            tab.pending_hitl = None;
        }
        self.url_input.update(cx, |s, cx| {
            s.set_value(url.clone(), window, cx);
        });
        if let Some(host) = &self.webview_host {
            host.navigate(tab_id, &url);
        }
        self.sync_mcp_hub();
        self.push_trace(
            tab_id,
            TraceKind::Navigation,
            format!("Navigate -> {url}"),
            None,
        );
        cx.notify();
    }

    fn open_new_tab(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let tab_id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let normalized = Self::normalize_url(&url);
        self.tabs.push(TabState::new(tab_id, normalized.clone()));
        self.active_tab_id = tab_id;

        if let Some(host) = &self.webview_host {
            host.create_tab(tab_id, normalized.clone());
            host.set_active_tab(tab_id);
        }

        self.url_input.update(cx, |s, cx| {
            s.set_value(normalized.clone(), window, cx);
        });
        self.sync_mcp_hub();
        self.push_trace(
            tab_id,
            TraceKind::Navigation,
            format!("Opened tab -> {normalized}"),
            None,
        );
        cx.notify();
    }

    fn switch_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab_id == tab_id {
            return;
        }
        self.active_tab_id = tab_id;
        if let Some(host) = &self.webview_host {
            host.set_active_tab(tab_id);
        }
        if let Some(tab) = self.active_tab().cloned() {
            self.url_input.update(cx, |s, cx| {
                s.set_value(tab.url.clone(), window, cx);
            });
            if let Some(tool_name) = &tab.selected_tool {
                if let Some(tool) = tab.tools.iter().find(|t| &t.name == tool_name) {
                    self.sync_form_from_tool(tool, None, window, cx);
                    let sample = serde_json::to_string_pretty(&tool.sample_arguments())
                        .unwrap_or_else(|_| "{}".to_string());
                    self.args_input.update(cx, |s, cx| {
                        s.set_value(sample, window, cx);
                    });
                }
            } else {
                self.form_fields.clear();
                self.form_text_inputs.clear();
                self.form_bool_values.clear();
                self.form_enum_values.clear();
            }
        }
        self.sync_mcp_hub();
        cx.notify();
    }

    fn close_tab(&mut self, tab_id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            return;
        }
        let idx = self.tabs.iter().position(|t| t.id == tab_id);
        self.tabs.retain(|t| t.id != tab_id);
        if let Some(host) = &self.webview_host {
            host.close_tab(tab_id);
        }
        if self.active_tab_id == tab_id {
            let next_idx = idx.unwrap_or(0).min(self.tabs.len() - 1);
            let next_id = self.tabs[next_idx].id;
            self.switch_tab(next_id, window, cx);
        } else {
            self.sync_mcp_hub();
            cx.notify();
        }
    }

    fn select_tool(&mut self, tool_name: String, window: &mut Window, cx: &mut Context<Self>) {
        let mut selected_desc = None;
        if let Some(tab) = self.active_tab_mut() {
            tab.selected_tool = Some(tool_name.clone());
            if let Some(tool) = tab.tools.iter().find(|t| t.name == tool_name) {
                selected_desc = Some(tool.clone());
            }
        }
        if let Some(tool) = selected_desc {
            self.sync_form_from_tool(&tool, None, window, cx);
            if let Ok(sample) = serde_json::to_string_pretty(&tool.sample_arguments()) {
                self.args_input.update(cx, |s, cx| {
                    s.set_value(sample, window, cx);
                });
            }
        }
        cx.notify();
    }

    fn invoke_selected_tool(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().cloned() else {
            return;
        };
        let Some(tool_name) = tab.selected_tool.clone() else {
            return;
        };

        let parsed_args = if self.runner_mode == RunnerMode::Form && !self.form_fields.is_empty() {
            self.build_args_from_form(cx)
        } else {
            let raw_args = self.args_input.read(cx).value().to_string();
            if raw_args.trim().is_empty() {
                serde_json::json!({})
            } else {
                match serde_json::from_str::<serde_json::Value>(&raw_args) {
                    Ok(v) => v,
                    Err(err) => {
                        let tab_id = tab.id;
                        if let Some(t) = self.tab_mut(tab_id) {
                            t.last_result = Some(ToolInvocationResult {
                                call_id: "invalid-json".to_string(),
                                tool_name: tool_name.clone(),
                                ok: false,
                                content: Vec::new(),
                                raw_result: None,
                                error: Some(format!("Invalid JSON arguments: {err}")),
                                duration_ms: 0,
                            });
                        }
                        cx.notify();
                        return;
                    }
                }
            }
        };

        let call_id = Uuid::new_v4().to_string();
        let msg = HostToBridgeMessage::InvokeTool {
            call_id: call_id.clone(),
            tool_name: tool_name.clone(),
            arguments: parsed_args.clone(),
        };

        if let Some(host) = &self.webview_host {
            match host.send_bridge_message(tab.id, &msg) {
                Ok(()) => {
                    if let Some(t) = self.tab_mut(tab.id) {
                        t.in_flight_call_id = Some(call_id);
                        t.pending_hitl = None;
                    }
                    self.push_trace(
                        tab.id,
                        TraceKind::InvocationStart,
                        format!("Manual invoke '{tool_name}'"),
                        Some(parsed_args),
                    );
                }
                Err(err) => {
                    self.push_trace(
                        tab.id,
                        TraceKind::Error,
                        format!("Failed to invoke '{tool_name}': {err}"),
                        None,
                    );
                }
            }
        }
        cx.notify();
    }

    fn cancel_in_flight(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().cloned() else {
            return;
        };
        let Some(call_id) = tab.in_flight_call_id.clone() else {
            return;
        };
        if let Some(host) = &self.webview_host {
            let _ = host.send_bridge_message(
                tab.id,
                &HostToBridgeMessage::CancelInvocation { call_id },
            );
        }
        cx.notify();
    }

    fn refresh_active_tools(&mut self, cx: &mut Context<Self>) {
        let tab_id = self.active_tab_id;
        if let Some(host) = &self.webview_host {
            let _ = host.send_bridge_message(tab_id, &HostToBridgeMessage::RefreshTools);
        }
        cx.notify();
    }

    fn toggle_legacy_compat(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.bridge_config.enable_legacy_navigator_compat = enabled;
        self.save_settings();
        if let Some(host) = &self.webview_host {
            host.update_bridge_config(self.settings.bridge_config.clone());
        }
        self.push_trace(
            self.active_tab_id,
            TraceKind::BridgeInit,
            format!(
                "Legacy navigator.modelContext compat {}",
                if enabled { "ENABLED" } else { "DISABLED" }
            ),
            None,
        );
        cx.notify();
    }

    fn toggle_declarative_forms(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.bridge_config.enable_declarative_forms = enabled;
        self.save_settings();
        if let Some(host) = &self.webview_host {
            host.update_bridge_config(self.settings.bridge_config.clone());
        }
        self.push_trace(
            self.active_tab_id,
            TraceKind::BridgeInit,
            format!(
                "Declarative <form toolname> scanning {}",
                if enabled { "ENABLED" } else { "DISABLED" }
            ),
            None,
        );
        cx.notify();
    }

    fn toggle_native_webmcp_flag(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.bridge_config.enable_native_webmcp_flag = enabled;
        self.save_settings();
        self.push_trace(
            self.active_tab_id,
            TraceKind::BridgeInit,
            format!(
                "Chromium --enable-features=WebMCPTesting set to {} (restart browser to apply)",
                if enabled { "ON" } else { "OFF" }
            ),
            None,
        );
        cx.notify();
    }

    fn run_cdp_webmcp_probe(&mut self, cx: &mut Context<Self>) {
        let tab_id = self.active_tab_id;
        let Some(host) = &self.webview_host else {
            self.cdp_probe_output = Some("WebView2 host not ready.".to_string());
            cx.notify();
            return;
        };

        self.cdp_probe_output = Some("Running CDP probe...".to_string());
        let expr = r#"JSON.stringify({
            userAgent: navigator.userAgent,
            hasDocumentModelContext: Boolean(document.modelContext),
            hasNavigatorModelContext: Boolean(navigator.modelContext),
            documentContextKeys: document.modelContext ? Object.keys(document.modelContext) : [],
            bridgeInstalled: Boolean(window.__MCPBROWSER_BRIDGE_INSTALLED__),
            declarativeFormCount: document.querySelectorAll('form[toolname]').length
        }, null, 2)"#;

        let params = serde_json::json!({
            "expression": expr,
            "returnByValue": true
        })
        .to_string();

        host.call_devtools_protocol_method(
            tab_id,
            Uuid::new_v4().to_string(),
            "Runtime.evaluate",
            &params,
        );
        self.push_trace(
            tab_id,
            TraceKind::BridgeInit,
            "Dispatched CDP Runtime.evaluate WebMCP probe",
            None,
        );
        cx.notify();
    }

    fn set_exposure_policy(&mut self, policy: TabExposurePolicy, cx: &mut Context<Self>) {
        self.settings.tab_exposure_policy = policy;
        self.save_settings();
        self.sync_mcp_hub();
        self.push_trace(
            self.active_tab_id,
            TraceKind::BridgeInit,
            format!("Multi-tab context policy -> {}", policy.label()),
            None,
        );
        cx.notify();
    }

    fn build_current_report(&self) -> WebMcpReport {
        let tab = self.active_tab();
        let native_flag = self
            .webview_host
            .as_ref()
            .is_some_and(|h| h.native_webmcp_flag_active());
        WebMcpReport::build(
            tab.map(|t| t.title.clone()).unwrap_or_default(),
            tab.map(|t| t.url.clone()).unwrap_or_default(),
            tab.map(|t| t.origin.clone()).unwrap_or_default(),
            tab.is_some_and(|t| t.native_doc_api),
            tab.is_some_and(|t| t.native_nav_api),
            native_flag,
            tab.map(|t| t.tools.clone()).unwrap_or_default(),
            self.traces.clone(),
        )
    }

    fn export_report(&mut self, as_json: bool, cx: &mut Context<Self>) {
        let report = self.build_current_report();
        let reports_dir = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("reports");
        let res = if as_json {
            report.save_json(&reports_dir)
        } else {
            report.save_markdown(&reports_dir)
        };
        match res {
            Ok(path) => {
                let msg = format!("Saved report -> {}", path.display());
                self.report_notice = Some(msg.clone());
                self.set_status_toast(msg, false, cx);
            }
            Err(err) => {
                let msg = format!("Export failed: {err}");
                self.report_notice = Some(msg.clone());
                self.set_status_toast(msg, true, cx);
            }
        }
    }

    fn save_custom_profile_from_inputs(&mut self, cx: &mut Context<Self>) {
        self.settings.custom_agent.command = self.custom_cmd_input.read(cx).value().to_string();
        self.settings.custom_agent.args = self.custom_args_input.read(cx).value().to_string();
        self.settings.custom_agent.env_lines = self.custom_env_input.read(cx).value().to_string();
        self.settings.custom_agent.system_context =
            self.system_ctx_input.read(cx).value().to_string();
        self.settings.direct_api.base_url = self.direct_url_input.read(cx).value().to_string();
        self.settings.direct_api.model = self.direct_model_input.read(cx).value().to_string();
        self.settings.direct_api.api_key = self.direct_key_input.read(cx).value().to_string();
        self.save_settings();
        self.settings_saved_notice = Some("Settings saved".to_string());
        self.set_status_toast("Settings saved", false, cx);
    }

    // --- Internal Bridge Command Handling & HITL Approval ---

    fn handle_mcp_command(&mut self, cmd: McpCommand, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            McpCommand::Navigate { url, response_tx } => {
                let normalized = Self::normalize_url(&url);
                self.navigate_active_to(&normalized, window, cx);
                let _ = response_tx.send(Ok(normalized));
            }
            McpCommand::SwitchTab {
                tab_id,
                response_tx,
            } => {
                if self.tabs.iter().any(|t| t.id == tab_id) {
                    self.switch_tab(tab_id, window, cx);
                    let _ = response_tx.send(Ok(format!("Switched to {tab_id}")));
                } else {
                    let _ = response_tx.send(Err(format!("Tab {tab_id} does not exist")));
                }
            }
            McpCommand::InvokePageTool {
                call_id,
                tab_id,
                tool_name,
                arguments,
                origin,
                read_only_hint,
                response_tx,
            } => {
                if self.settings.denied_origins.contains(&origin) {
                    self.push_trace(
                        tab_id,
                        TraceKind::UserInteraction,
                        format!("Blocked '{tool_name}' — origin {origin} is blocked"),
                        None,
                    );
                    let _ = response_tx.send(Err(format!(
                        "Execution of '{tool_name}' blocked because origin {origin} is denied."
                    )));
                    cx.notify();
                    return;
                }

                let auto_allowed = (self.settings.auto_approve_readonly && read_only_hint)
                    || self.settings.approved_origins.contains(&origin);

                if auto_allowed {
                    self.dispatch_mcp_tool_call(
                        call_id,
                        tab_id,
                        tool_name,
                        arguments,
                        response_tx,
                        cx,
                    );
                } else {
                    self.push_trace(
                        tab_id,
                        TraceKind::UserInteraction,
                        format!("Approval required before executing '{tool_name}' on {origin}"),
                        Some(arguments.clone()),
                    );
                    self.pending_approvals.push(PendingApproval {
                        call_id,
                        tab_id,
                        tool_name,
                        origin,
                        arguments,
                        response_tx,
                    });
                    self.inspector_open = true;
                    self.inspector_tab = InspectorTab::Agent;
                }
                cx.notify();
            }
        }
    }

    fn dispatch_mcp_tool_call(
        &mut self,
        call_id: String,
        tab_id: TabId,
        tool_name: String,
        arguments: serde_json::Value,
        response_tx: oneshot::Sender<Result<ToolInvocationResult, String>>,
        cx: &mut Context<Self>,
    ) {
        // Attach arguments & bridge_call_id to the matching in-flight chat tool card if present
        let mut updated_row_ix = None;
        for (ix, entry) in self.chat_entries.iter_mut().enumerate().rev() {
            if let ChatEntry::ToolCall {
                bridge_call_id,
                raw_tool_name,
                arguments: entry_args,
                ..
            } = entry
            {
                if bridge_call_id.is_none()
                    && (raw_tool_name == &tool_name || raw_tool_name.ends_with(&tool_name))
                {
                    *bridge_call_id = Some(call_id.clone());
                    *entry_args = Some(arguments.clone());
                    updated_row_ix = Some(ix);
                    break;
                }
            }
        }
        if let Some(ix) = updated_row_ix {
            self.chat_scroller.update(cx, |scroller, cx| {
                if ix < scroller.item_count() {
                    scroller.remeasure_items(ix..ix + 1, cx);
                }
            });
        }

        let msg = HostToBridgeMessage::InvokeTool {
            call_id: call_id.clone(),
            tool_name: tool_name.clone(),
            arguments: arguments.clone(),
        };

        if let Some(host) = &self.webview_host {
            match host.send_bridge_message(tab_id, &msg) {
                Ok(()) => {
                    self.pending_mcp_calls.insert(call_id.clone(), response_tx);
                    if let Some(tab) = self.tab_mut(tab_id) {
                        tab.in_flight_call_id = Some(call_id);
                    }
                    self.push_trace(
                        tab_id,
                        TraceKind::InvocationStart,
                        format!("Agent invoke '{tool_name}'"),
                        Some(arguments),
                    );
                }
                Err(err) => {
                    let _ = response_tx.send(Err(format!("WebView2 dispatch failed: {err}")));
                }
            }
        } else {
            let _ = response_tx.send(Err("WebView2 host is not initialized".to_string()));
        }
    }

    fn resolve_approval(
        &mut self,
        call_id: &str,
        approve: bool,
        remember_origin: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(pos) = self
            .pending_approvals
            .iter()
            .position(|a| a.call_id == call_id)
        else {
            return;
        };
        let req = self.pending_approvals.remove(pos);

        if approve {
            if remember_origin && !req.origin.is_empty() {
                self.settings.denied_origins.remove(&req.origin);
                self.settings.approved_origins.insert(req.origin.clone());
                self.save_settings();
            }
            self.dispatch_mcp_tool_call(
                req.call_id,
                req.tab_id,
                req.tool_name,
                req.arguments,
                req.response_tx,
                cx,
            );
        } else {
            if remember_origin && !req.origin.is_empty() {
                self.settings.approved_origins.remove(&req.origin);
                self.settings.denied_origins.insert(req.origin.clone());
                self.save_settings();
            }
            let _ = req.response_tx.send(Err(format!(
                "User denied execution of WebMCP tool '{}'",
                req.tool_name
            )));
        }
        cx.notify();
    }

    // --- Embedded Agent Session Control ---

    fn select_agent(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        self.settings.selected_agent = kind;
        self.save_settings();
        cx.notify();
    }

    fn connect_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(existing) = self.agent_session.take() {
            existing.shutdown();
        }

        self.settings.custom_agent.command = self.custom_cmd_input.read(cx).value().to_string();
        self.settings.custom_agent.args = self.custom_args_input.read(cx).value().to_string();
        self.settings.custom_agent.env_lines = self.custom_env_input.read(cx).value().to_string();
        self.settings.custom_agent.system_context =
            self.system_ctx_input.read(cx).value().to_string();
        self.settings.direct_api.base_url = self.direct_url_input.read(cx).value().to_string();
        self.settings.direct_api.model = self.direct_model_input.read(cx).value().to_string();
        self.settings.direct_api.api_key = self.direct_key_input.read(cx).value().to_string();

        let kind = self.settings.selected_agent;
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let custom_prof = Some(self.settings.custom_agent.clone());
        let direct_api = Some(self.settings.direct_api.clone());

        let _guard = self.runtime.enter();
        match agent_host::spawn_agent_session(
            kind,
            self.mcp_hub.clone(),
            cwd,
            custom_prof,
            direct_api,
            true,
        ) {
            Ok((handle, mut ev_rx)) => {
                self.agent_session = Some(handle);
                self.agent_status = format!("Connecting {}...", kind.short_label());
                self.agent_connected_name = None;
                self.agent_busy = false;

                cx.spawn_in(window, async move |this, cx| {
                    while let Some(ev) = ev_rx.recv().await {
                        let keep_going = this
                            .update_in(cx, |app, _window, cx| {
                                app.handle_agent_event(ev, cx);
                            })
                            .is_ok();
                        if !keep_going {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(err) => {
                self.agent_status = "Failed".to_string();
                self.agent_busy = false;
                self.queued_prompt = None;
                self.push_chat_entry(
                    ChatEntry::Notice {
                        text: format!("Failed to launch {}: {err}", kind.display_name()),
                        is_error: true,
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn disconnect_agent(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.agent_session.take() {
            handle.shutdown();
        }
        self.agent_connected_name = None;
        self.agent_selectors.clear();
        self.agent_busy = false;
        self.queued_prompt = None;
        self.agent_status = "Offline".to_string();
        cx.notify();
    }

    fn build_agent_prompt_payload(&self, trimmed: &str) -> String {
        let mut prefix = String::new();
        let extra_ctx = self.settings.custom_agent.system_context.trim();
        if !extra_ctx.is_empty() {
            prefix.push_str("[Instructions: ");
            prefix.push_str(extra_ctx);
            prefix.push_str("]\n");
        }
        if let Some(tab) = self.active_tab() {
            let names: Vec<&str> = tab.tools.iter().map(|t| t.name.as_str()).collect();
            prefix.push_str(&format!(
                "[mcpbrowser active page: \"{}\" ({}) | WebMCP tools: {}]\n\n",
                tab.title,
                tab.url,
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            ));
        }
        format!("{prefix}{trimmed}")
    }

    fn send_agent_prompt(
        &mut self,
        text_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.agent_busy {
            return;
        }
        let user_text = match text_override {
            Some(t) => t,
            None => {
                let raw = self.prompt_input.read(cx).value().to_string();
                self.prompt_input.update(cx, |s, cx| {
                    s.set_value(String::new(), window, cx);
                });
                raw
            }
        };
        let trimmed = user_text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }

        let id = self.next_chat_id;
        self.next_chat_id += 1;
        self.last_user_prompt = Some(trimmed.clone());
        self.push_chat_entry(
            ChatEntry::User {
                id,
                text: trimmed.clone(),
            },
            cx,
        );

        // Zero-friction auto-connect: if offline, connect and dispatch on SessionReady
        if self.agent_session.is_none() {
            self.queued_prompt = Some(trimmed);
            self.agent_busy = true;
            self.connect_agent(window, cx);
            if self.agent_session.is_some() {
                self.agent_busy = true;
            }
            cx.notify();
            return;
        }

        // If connecting (session spawned but not yet SessionReady), queue it cleanly
        if self.agent_connected_name.is_none() {
            self.queued_prompt = Some(trimmed);
            self.agent_busy = true;
            cx.notify();
            return;
        }

        self.dispatch_prompt_now(&trimmed, cx);
        cx.notify();
    }

    fn dispatch_prompt_now(&mut self, trimmed: &str, cx: &mut Context<Self>) {
        let payload = self.build_agent_prompt_payload(trimmed);
        let Some(handle) = &self.agent_session else {
            self.agent_busy = false;
            return;
        };
        self.agent_busy = true;
        self.agent_status = "Thinking...".to_string();
        if let Err(err) = handle.send_prompt(payload) {
            self.agent_busy = false;
            self.push_chat_entry(
                ChatEntry::Notice {
                    text: format!("Failed to send prompt: {err}"),
                    is_error: true,
                },
                cx,
            );
        }
    }

    fn handle_agent_event(&mut self, event: AgentEvent, cx: &mut Context<Self>) {
        match event {
            AgentEvent::Status(msg) => {
                self.agent_status = msg;
            }
            AgentEvent::SessionReady {
                agent_name,
                selectors,
                ..
            } => {
                self.agent_connected_name = Some(agent_name.clone());
                self.agent_selectors = selectors;
                self.agent_status = format!("Connected · {agent_name}");
                if let Some(pending) = self.queued_prompt.take() {
                    self.dispatch_prompt_now(&pending, cx);
                }
            }
            AgentEvent::SelectorsUpdated(selectors) => {
                self.agent_selectors = selectors;
            }
            AgentEvent::TextDelta(delta) => {
                if let Some(ChatEntry::Assistant { text, .. }) = self.chat_entries.last_mut() {
                    text.push_str(&delta);
                    let last_ix = self.chat_entries.len() - 1;
                    self.chat_scroller.update(cx, |scroller, cx| {
                        if last_ix < scroller.item_count() {
                            scroller.remeasure_items(last_ix..last_ix + 1, cx);
                        }
                    });
                } else {
                    let id = self.next_chat_id;
                    self.next_chat_id += 1;
                    let prompt_text = self.last_user_prompt.clone();
                    let created_at = chrono::Local::now().format("%H:%M").to_string();
                    self.push_chat_entry(
                        ChatEntry::Assistant {
                            id,
                            text: delta,
                            prompt_text,
                            created_at,
                        },
                        cx,
                    );
                }
            }
            AgentEvent::ThoughtDelta(_) => {
                self.agent_status = "Reasoning...".to_string();
            }
            AgentEvent::ToolCallStarted {
                tool_call_id,
                title,
                name,
            } => {
                let clean = clean_tool_display_name(name.as_deref(), &title);
                self.agent_status = format!("Running {clean}...");
                let id = self.next_chat_id;
                self.next_chat_id += 1;
                self.push_chat_entry(
                    ChatEntry::ToolCall {
                        id,
                        tool_call_id,
                        bridge_call_id: None,
                        title: clean.clone(),
                        raw_tool_name: clean,
                        status: "Running".to_string(),
                        arguments: None,
                        result: None,
                        duration_ms: None,
                        ok: None,
                    },
                    cx,
                );
            }
            AgentEvent::ToolCallUpdated {
                tool_call_id,
                status,
            } => {
                let mut updated_ix = None;
                for (ix, entry) in self.chat_entries.iter_mut().enumerate().rev() {
                    if let ChatEntry::ToolCall {
                        tool_call_id: id,
                        status: st,
                        ..
                    } = entry
                    {
                        if id == &tool_call_id {
                            *st = status;
                            updated_ix = Some(ix);
                            break;
                        }
                    }
                }
                if let Some(ix) = updated_ix {
                    self.chat_scroller.update(cx, |scroller, cx| {
                        if ix < scroller.item_count() {
                            scroller.remeasure_items(ix..ix + 1, cx);
                        }
                    });
                }
            }
            AgentEvent::TurnCompleted { .. } => {
                self.agent_busy = false;
                self.agent_status = self
                    .agent_connected_name
                    .as_ref()
                    .map(|n| format!("Connected · {n}"))
                    .unwrap_or_else(|| "Connected".to_string());
            }
            AgentEvent::Error(err) => {
                self.agent_busy = false;
                self.queued_prompt = None;
                self.agent_status = "Error".to_string();
                self.push_chat_entry(
                    ChatEntry::Notice {
                        text: err,
                        is_error: true,
                    },
                    cx,
                );
            }
            AgentEvent::Disconnected => {
                self.agent_session = None;
                self.agent_connected_name = None;
                self.agent_selectors.clear();
                self.agent_busy = false;
                self.queued_prompt = None;
                self.agent_status = "Offline".to_string();
            }
        }
        cx.notify();
    }

    // --- WebView2 Host Events ---

    fn handle_host_event(&mut self, event: HostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HostEvent::EnvironmentReady => {
                self.env_ready = true;
                let native_flag = self
                    .webview_host
                    .as_ref()
                    .is_some_and(|h| h.native_webmcp_flag_active());
                self.push_trace(
                    self.active_tab_id,
                    TraceKind::BridgeInit,
                    format!(
                        "Edge WebView2 ready (WebMCPTesting flag: {})",
                        if native_flag { "ON" } else { "OFF" }
                    ),
                    None,
                );
            }
            HostEvent::EnvironmentError(err) => {
                self.host_error = Some(err.clone());
                self.push_trace(self.active_tab_id, TraceKind::Error, err, None);
            }
            HostEvent::TabReady { tab_id } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.ready = true;
                }
            }
            HostEvent::NavigationStarting { tab_id, url } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.loading = true;
                    tab.url = url.clone();
                    tab.tools.clear();
                    tab.selected_tool = None;
                    tab.pending_hitl = None;
                    tab.in_flight_call_id = None;
                }
                if tab_id == self.active_tab_id {
                    self.url_input.update(cx, |s, cx| {
                        s.set_value(url.clone(), window, cx);
                    });
                }
                self.sync_mcp_hub();
            }
            HostEvent::NavigationCompleted { tab_id, success } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.loading = false;
                }
                if !success {
                    self.push_trace(
                        tab_id,
                        TraceKind::Error,
                        "Navigation completed with error",
                        None,
                    );
                }
            }
            HostEvent::SourceChanged { tab_id, url } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.url = url.clone();
                }
                if tab_id == self.active_tab_id {
                    self.url_input.update(cx, |s, cx| {
                        s.set_value(url, window, cx);
                    });
                }
                self.sync_mcp_hub();
            }
            HostEvent::TitleChanged { tab_id, title } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.title = if title.trim().is_empty() {
                        tab.url.clone()
                    } else {
                        title
                    };
                }
                self.sync_mcp_hub();
            }
            HostEvent::HistoryChanged {
                tab_id,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                }
            }
            HostEvent::NewWindowRequested { url, .. } => {
                self.open_new_tab(url, window, cx);
                return;
            }
            HostEvent::CdpResult {
                tab_id,
                method,
                result,
                ..
            } => match result {
                Ok(raw_json) => {
                    let formatted = extract_cdp_eval_pretty(&raw_json);
                    self.cdp_probe_output = Some(formatted);
                    self.push_trace(
                        tab_id,
                        TraceKind::BridgeInit,
                        format!("CDP {method} succeeded"),
                        serde_json::from_str(&raw_json).ok(),
                    );
                }
                Err(err) => {
                    self.cdp_probe_output = Some(format!("CDP {method} error: {err}"));
                    self.push_trace(
                        tab_id,
                        TraceKind::Error,
                        format!("CDP {method} failed: {err}"),
                        None,
                    );
                }
            },
            HostEvent::AcceleratorShortcut(shortcut) => {
                self.handle_shortcut(shortcut, window, cx);
                return;
            }
            HostEvent::TabError { tab_id, message } => {
                self.push_trace(tab_id, TraceKind::Error, message, None);
            }
            HostEvent::BridgeMessage { tab_id, message } => {
                self.handle_bridge_message(tab_id, message, window, cx);
            }
        }
        cx.notify();
    }

    fn handle_bridge_message(
        &mut self,
        tab_id: TabId,
        msg: BridgeToHostMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match msg {
            BridgeToHostMessage::BridgeReady {
                url,
                origin,
                native_document_model_context,
                native_navigator_model_context,
            } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.url = url.clone();
                    tab.origin = origin.clone();
                    tab.native_doc_api = native_document_model_context;
                    tab.native_nav_api = native_navigator_model_context;
                }
                self.sync_mcp_hub();
                self.push_trace(
                    tab_id,
                    TraceKind::BridgeInit,
                    format!("Bridge active on {origin}"),
                    None,
                );
            }
            BridgeToHostMessage::ToolsSnapshot { url, origin, tools } => {
                let is_active_tab = tab_id == self.active_tab_id;
                let mut auto_selected_tool = None;
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.url = url;
                    tab.origin = origin;
                    tab.tools = tools;
                    let still_valid = tab
                        .selected_tool
                        .as_ref()
                        .is_some_and(|name| tab.tools.iter().any(|t| &t.name == name));
                    if !still_valid {
                        tab.selected_tool = tab.tools.first().map(|t| t.name.clone());
                        if is_active_tab {
                            auto_selected_tool = tab.tools.first().cloned();
                        }
                    }
                }
                if let Some(first) = auto_selected_tool {
                    self.sync_form_from_tool(&first, None, window, cx);
                    if let Ok(sample) = serde_json::to_string_pretty(&first.sample_arguments()) {
                        self.args_input.update(cx, |s, cx| {
                            s.set_value(sample, window, cx);
                        });
                    }
                }
                self.sync_mcp_hub();
            }
            BridgeToHostMessage::InvocationResult(res) => {
                let summary = if res.ok {
                    format!("'{}' succeeded ({} ms)", res.tool_name, res.duration_ms)
                } else {
                    format!(
                        "'{}' failed ({} ms): {}",
                        res.tool_name,
                        res.duration_ms,
                        res.error.as_deref().unwrap_or("unknown error")
                    )
                };
                let detail = res.raw_result.clone();
                self.last_action_summary = Some(format!("{} · {} ms", res.tool_name, res.duration_ms));

                let formatted_output = if let Some(err) = &res.error {
                    err.clone()
                } else if let Some(raw) = &res.raw_result {
                    serde_json::to_string_pretty(raw).unwrap_or_else(|_| raw.to_string())
                } else {
                    serde_json::to_string_pretty(&res.content).unwrap_or_default()
                };

                let mut matched_row_ix = None;
                for (ix, entry) in self.chat_entries.iter_mut().enumerate().rev() {
                    if let ChatEntry::ToolCall {
                        bridge_call_id,
                        raw_tool_name,
                        result,
                        duration_ms,
                        ok,
                        status,
                        ..
                    } = entry
                    {
                        let matches_call = bridge_call_id.as_deref() == Some(res.call_id.as_str());
                        let matches_name = result.is_none()
                            && (raw_tool_name == &res.tool_name
                                || raw_tool_name.ends_with(&res.tool_name));
                        if matches_call || matches_name {
                            *result = Some(formatted_output.clone());
                            *duration_ms = Some(res.duration_ms);
                            *ok = Some(res.ok);
                            if status == "Running" {
                                *status = if res.ok {
                                    "Completed".to_string()
                                } else {
                                    "Failed".to_string()
                                };
                            }
                            matched_row_ix = Some(ix);
                            break;
                        }
                    }
                }
                if let Some(ix) = matched_row_ix {
                    self.chat_scroller.update(cx, |scroller, cx| {
                        if ix < scroller.item_count() {
                            scroller.remeasure_items(ix..ix + 1, cx);
                        }
                    });
                }

                if let Some(tx) = self.pending_mcp_calls.remove(&res.call_id) {
                    let _ = tx.send(Ok(res.clone()));
                }

                if let Some(tab) = self.tab_mut(tab_id) {
                    if tab.in_flight_call_id.as_deref() == Some(res.call_id.as_str()) {
                        tab.in_flight_call_id = None;
                    }
                    tab.pending_hitl = None;
                    tab.last_result = Some(res);
                }
                self.push_trace(tab_id, TraceKind::InvocationResult, summary, detail);
            }
            BridgeToHostMessage::UserInteractionRequested {
                tool_name, message, ..
            } => {
                let prompt = message.unwrap_or_else(|| {
                    format!("Tool '{tool_name}' is waiting for your confirmation inside the page.")
                });
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.pending_hitl = Some(prompt.clone());
                }
                self.push_trace(tab_id, TraceKind::UserInteraction, prompt, None);
            }
            BridgeToHostMessage::UserInteractionCompleted { tool_name, .. } => {
                if let Some(tab) = self.tab_mut(tab_id) {
                    tab.pending_hitl = None;
                }
                self.push_trace(
                    tab_id,
                    TraceKind::UserInteraction,
                    format!("User interaction completed for '{tool_name}'"),
                    None,
                );
            }
            BridgeToHostMessage::Trace {
                kind,
                summary,
                detail,
            } => {
                self.push_trace(tab_id, kind, summary, detail);
            }
        }
    }

    // --- Redesigned Chrome & UI ---

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let playground_url = self.playground_url.clone();
        let is_dark = self.settings.dark_mode;
        let app_logo = self.app_logo.clone();

        TitleBar::new().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .h_full()
                .pr_2()
                .gap_2()
                // Left: App logo + brand mark + interactive browser tabs (occluded from window drag)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .pr_2()
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(img(app_logo).size(px(18.0)).rounded_sm())
                                .child("mcpbrowser"),
                        )
                        .child(
                            div()
                                .occlude()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .flex()
                                .items_center()
                                .gap_1()
                                .children(self.tabs.iter().map(|tab| {
                                    let id = tab.id;
                                    let is_active = id == self.active_tab_id;
                                    let tool_count = tab.tools.len();
                                    let title = truncate_str(&tab.title, 24);
                                    let can_close = self.tabs.len() > 1;

                                    div()
                                        .id(SharedString::from(format!("tab-{}", id.0)))
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .h(px(26.0))
                                        .px_2()
                                        .rounded_md()
                                        .cursor_pointer()
                                        .text_xs()
                                        .bg(if is_active {
                                            theme.background
                                        } else {
                                            gpui_kit::transparent_black()
                                        })
                                        .hover(|s| {
                                            if is_active {
                                                s
                                            } else {
                                                s.bg(theme.secondary.opacity(0.6))
                                            }
                                        })
                                        .text_color(if is_active {
                                            theme.foreground
                                        } else {
                                            theme.muted_foreground
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.switch_tab(id, window, cx);
                                        }))
                                        .child(
                                            Icon::new(IconName::Globe)
                                                .size(px(12.0))
                                                .text_color(if is_active {
                                                    theme.primary
                                                } else {
                                                    theme.muted_foreground
                                                }),
                                        )
                                        .child(title)
                                        .when(tool_count > 0, |this| {
                                            this.child(
                                                div()
                                                    .px(px(5.0))
                                                    .rounded_full()
                                                    .bg(theme.success.opacity(0.18))
                                                    .text_color(theme.success)
                                                    .text_xs()
                                                    .child(format!("{tool_count}")),
                                            )
                                        })
                                        .when(can_close, |this| {
                                            this.child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "close-tab-{}",
                                                        id.0
                                                    )))
                                                    .p(px(2.0))
                                                    .rounded_sm()
                                                    .hover(|s| s.bg(theme.danger.opacity(0.2)))
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.close_tab(id, window, cx);
                                                        },
                                                    ))
                                                    .child(Icon::new(IconName::X).size(px(11.0))),
                                            )
                                        })
                                }))
                                .child(
                                    Button::new("new-tab")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Plus)
                                        .tooltip("New Tab (Ctrl+T)")
                                        .on_click(cx.listener({
                                            let url = playground_url.clone();
                                            move |this, _, window, cx| {
                                                this.open_new_tab(url.clone(), window, cx);
                                            }
                                        })),
                                ),
                        ),
                )
                // Flexible draggable spacer in the center of the title bar
                .child(div().flex_1().h_full())
                // Right: Playground shortcut + Light/Dark theme switch (occluded so clicks always fire!)
                .child(
                    div()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("open-playground")
                                .xsmall()
                                .ghost()
                                .icon(IconName::Compass)
                                .label("Playground")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.navigate_active_to(&playground_url, window, cx);
                                })),
                        )
                        .child(
                            Button::new("toggle-theme")
                                .xsmall()
                                .ghost()
                                .icon(if is_dark { IconName::Sun } else { IconName::Moon })
                                .tooltip(if is_dark {
                                    "Switch to Light Theme"
                                } else {
                                    "Switch to Dark Theme"
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        ),
                ),
        )
    }

    fn render_nav_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.active_tab();
        let can_back = active.is_some_and(|t| t.can_go_back);
        let can_fwd = active.is_some_and(|t| t.can_go_forward);
        let tool_count = active.map_or(0, |t| t.tools.len());
        let active_url = active.map(|t| t.url.clone()).unwrap_or_default();
        let is_bookmarked = self.is_url_bookmarked(&active_url);
        let active_id = self.active_tab_id;
        let inspector_open = self.inspector_open;

        div()
            .flex()
            .items_center()
            .h(px(42.0))
            .px_3()
            .gap_2()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("nav-back")
                            .small()
                            .ghost()
                            .icon(IconName::ArrowLeft)
                            .tooltip("Back")
                            .disabled(!can_back)
                            .on_click(cx.listener(move |this, _, _, _| {
                                if let Some(host) = &this.webview_host {
                                    host.go_back(active_id);
                                }
                            })),
                    )
                    .child(
                        Button::new("nav-fwd")
                            .small()
                            .ghost()
                            .icon(IconName::ArrowRight)
                            .tooltip("Forward")
                            .disabled(!can_fwd)
                            .on_click(cx.listener(move |this, _, _, _| {
                                if let Some(host) = &this.webview_host {
                                    host.go_forward(active_id);
                                }
                            })),
                    )
                    .child(
                        Button::new("nav-reload")
                            .small()
                            .ghost()
                            .icon(IconName::RotateCw)
                            .tooltip("Reload")
                            .on_click(cx.listener(move |this, _, _, _| {
                                if let Some(host) = &this.webview_host {
                                    host.reload(active_id);
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.url_input).small()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("btn-bookmark-toggle")
                            .small()
                            .ghost()
                            .icon(
                                Icon::new(IconName::Star).text_color(if is_bookmarked {
                                    theme.warning
                                } else {
                                    theme.muted_foreground
                                }),
                            )
                            .tooltip(if is_bookmarked {
                                "Remove Bookmark"
                            } else {
                                "Bookmark Page"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_bookmark_active(cx);
                            })),
                    )
                    .child(
                        Button::new("btn-command-palette")
                            .small()
                            .ghost()
                            .icon(IconName::Search)
                            .tooltip("Command Palette (Ctrl+K)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_command_palette(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("webmcp-badge-btn")
                            .flex()
                            .items_center()
                            .gap_1()
                            .h(px(26.0))
                            .px_2()
                            .rounded_full()
                            .cursor_pointer()
                            .text_xs()
                            .font_medium()
                            .bg(if tool_count > 0 {
                                theme.success.opacity(0.14)
                            } else {
                                theme.secondary
                            })
                            .text_color(if tool_count > 0 {
                                theme.success
                            } else {
                                theme.muted_foreground
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.inspector_open = true;
                                this.inspector_tab = InspectorTab::Tools;
                                cx.notify();
                            }))
                            .child(Icon::new(IconName::Sparkles).size(px(12.0)))
                            .child(format!(
                                "{tool_count} {}",
                                if tool_count == 1 { "tool" } else { "tools" }
                            )),
                    )
                    .child(
                        Button::new("btn-devtools")
                            .small()
                            .ghost()
                            .icon(IconName::Code)
                            .tooltip("Open Edge DevTools")
                            .on_click(cx.listener(move |this, _, _, _| {
                                if let Some(host) = &this.webview_host {
                                    host.open_devtools(active_id);
                                }
                            })),
                    )
                    .child(
                        Button::new("btn-toggle-dock")
                            .small()
                            .ghost()
                            .icon(if inspector_open {
                                IconName::PanelRightClose
                            } else {
                                IconName::PanelRightOpen
                            })
                            .tooltip(if inspector_open {
                                "Hide Side Panel"
                            } else {
                                "Show Side Panel"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.inspector_open = !this.inspector_open;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_inspector_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active_tab = self.inspector_tab;
        let tool_count = self.active_tab().map_or(0, |t| t.tools.len());
        let approval_count = self.pending_approvals.len();

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.sidebar)
            .border_l_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        TabBar::new("dock-tabs")
                            .segmented()
                            .small()
                            .selected_index(active_tab.index())
                            .on_click(cx.listener(|this, idx: &usize, _, cx| {
                                this.inspector_tab = InspectorTab::from_index(*idx);
                                cx.notify();
                            }))
                            .child(Tab::new().label(if approval_count > 0 {
                                format!("Agent ({approval_count}!)")
                            } else {
                                "Agent".to_string()
                            }))
                            .child(Tab::new().label(format!("Tools ({tool_count})")))
                            .child(Tab::new().label("Trace"))
                            .child(Tab::new().label("Settings")),
                    )
                    .child(
                        Button::new("insp-rescan")
                            .xsmall()
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .tooltip("Rescan page WebMCP tools")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_active_tools(cx);
                            })),
                    ),
            )
            .child(match active_tab {
                InspectorTab::Agent => self.render_agent_panel(cx).into_any_element(),
                InspectorTab::Tools => self.render_tools_inspector(cx).into_any_element(),
                InspectorTab::Trace => self.render_trace_inspector(cx).into_any_element(),
                InspectorTab::Settings => self.render_settings_panel(cx).into_any_element(),
            })
    }

    fn render_agent_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_connected = self.agent_session.is_some();
        let selected = self.settings.selected_agent;
        let busy = self.agent_busy;
        let auto_ro = self.settings.auto_approve_readonly;
        let app_entity = cx.entity().clone();

        let all_agents = [
            AgentKind::Antigravity,
            AgentKind::GitHubCopilot,
            AgentKind::ClaudeCode,
            AgentKind::OpenAiCodex,
            AgentKind::DirectApi,
            AgentKind::CustomAcp,
        ];

        let model_sel = self
            .agent_selectors
            .iter()
            .find(|s| s.role == SessionSelectorRole::Model)
            .cloned();
        let thinking_sel = self
            .agent_selectors
            .iter()
            .find(|s| s.role == SessionSelectorRole::ThinkingLevel)
            .cloned();
        let mode_sel = self
            .agent_selectors
            .iter()
            .find(|s| s.role == SessionSelectorRole::Mode)
            .cloned();
        let other_sels: Vec<SessionSelector> = self
            .agent_selectors
            .iter()
            .filter(|s| s.role == SessionSelectorRole::Other)
            .cloned()
            .collect();

        let model_primary_label = model_sel
            .as_ref()
            .and_then(|s| s.current_name().map(String::from))
            .unwrap_or_else(|| selected.short_label().to_string());
        let thinking_sub_label = thinking_sel
            .as_ref()
            .and_then(|s| s.current_name().map(String::from));
        let mode_button_label = mode_sel
            .as_ref()
            .and_then(|s| s.current_name().map(String::from))
            .unwrap_or_else(|| {
                if auto_ro {
                    "Auto".to_string()
                } else {
                    "Ask".to_string()
                }
            });

        let history_items: Vec<(usize, String, &'static str, usize)> = self
            .chat_history
            .iter()
            .map(|s| (s.id, s.title.clone(), s.agent.short_label(), s.entries.len()))
            .collect();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .overflow_hidden()
            // Ultra-clean single-line Agent top bar (replaces the wall of pills!)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .h(px(34.0))
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(7.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(if is_connected {
                                        theme.success
                                    } else {
                                        theme.muted_foreground.opacity(0.45)
                                    }),
                            )
                            .child(
                                Button::new("agent-top-menu")
                                    .xsmall()
                                    .ghost()
                                    .dropdown_caret(true)
                                    .label(selected.short_label())
                                    .dropdown_menu_with_anchor(Anchor::TopLeft, {
                                        let entity = app_entity.clone();
                                        move |menu, _, _| {
                                            let mut m = menu.min_w(px(210.0)).label("AI Agent");
                                            for kind in all_agents {
                                                let e = entity.clone();
                                                m = m.item(
                                                    PopupMenuItem::new(kind.display_name())
                                                        .checked(selected == kind)
                                                        .on_click(move |_, _, cx| {
                                                            e.update(cx, |this, cx| {
                                                                this.select_agent(kind, cx);
                                                            });
                                                        }),
                                                );
                                            }
                                            m = m.separator();
                                            let e = entity.clone();
                                            if is_connected {
                                                m = m.item(
                                                    PopupMenuItem::new("Disconnect Agent")
                                                        .icon(IconName::X)
                                                        .danger()
                                                        .on_click(move |_, _, cx| {
                                                            e.update(cx, |this, cx| {
                                                                this.disconnect_agent(cx);
                                                            });
                                                        }),
                                                );
                                            } else {
                                                m = m.item(
                                                    PopupMenuItem::new(format!(
                                                        "Connect {}",
                                                        selected.short_label()
                                                    ))
                                                    .icon(IconName::Plug)
                                                    .on_click(move |_, window, cx| {
                                                        e.update(cx, |this, cx| {
                                                            this.connect_agent(window, cx);
                                                        });
                                                    }),
                                                );
                                            }
                                            m
                                        }
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(if is_connected {
                                        if busy {
                                            self.agent_status.clone()
                                        } else {
                                            "Ready".to_string()
                                        }
                                    } else {
                                        "Offline".to_string()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .when(!history_items.is_empty(), |d| {
                                let count = history_items.len();
                                let items = history_items.clone();
                                let entity = app_entity.clone();
                                d.child(
                                    Button::new("btn-chat-history-menu")
                                        .xsmall()
                                        .ghost()
                                        .dropdown_caret(true)
                                        .label(format!("{count}"))
                                        .tooltip("Recent Chat Sessions")
                                        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                                            let mut m = menu.min_w(px(240.0)).label("Recent Sessions");
                                            for (sid, title, agent_lbl, msgs) in &items {
                                                let sid = *sid;
                                                let e = entity.clone();
                                                m = m.item(
                                                    PopupMenuItem::new(format!(
                                                        "{} · {} ({msgs})",
                                                        truncate_str(title, 28),
                                                        agent_lbl
                                                    ))
                                                    .on_click(move |_, _, cx| {
                                                        e.update(cx, |this, cx| {
                                                            this.restore_chat_session(sid, cx);
                                                        });
                                                    }),
                                                );
                                            }
                                            let e = entity.clone();
                                            m.separator().item(
                                                PopupMenuItem::new("Clear History")
                                                    .icon(IconName::X)
                                                    .danger()
                                                    .on_click(move |_, _, cx| {
                                                        e.update(cx, |this, cx| {
                                                            this.chat_history.clear();
                                                            cx.notify();
                                                        });
                                                    }),
                                            )
                                        }),
                                )
                            })
                            .when(!self.chat_entries.is_empty(), |d| {
                                d.child(
                                    Button::new("btn-new-chat")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Plus)
                                        .tooltip("New Chat")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.start_new_chat(cx);
                                        })),
                                )
                            })
                            .child(if is_connected {
                                Button::new("btn-agent-disconnect")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::X)
                                    .tooltip("Disconnect Agent")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.disconnect_agent(cx);
                                    }))
                            } else {
                                Button::new("btn-agent-connect")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Plug)
                                    .tooltip(format!("Connect {}", selected.short_label()))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.connect_agent(window, cx);
                                    }))
                            }),
                    ),
            )
            // Inline HITL Approval Cards (surface above transcript when a mutating tool needs approval)
            .when(!self.pending_approvals.is_empty(), |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .px_3()
                        .pt_2()
                        .children(self.pending_approvals.iter().map(|req| {
                            let call_id = req.call_id.clone();
                            let args_pretty = serde_json::to_string_pretty(&req.arguments)
                                .unwrap_or_else(|_| "{}".to_string());
                            div()
                                .p_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(theme.warning.opacity(0.55))
                                .bg(theme.warning.opacity(0.10))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.warning)
                                        .child(Icon::new(IconName::Shield).size(px(13.0)))
                                        .child(format!(
                                            "Allow `{}` on {}?",
                                            req.tool_name, req.origin
                                        )),
                                )
                                .child(
                                    div()
                                        .p_2()
                                        .rounded_md()
                                        .bg(theme.background)
                                        .text_xs()
                                        .text_color(theme.foreground)
                                        .child(args_pretty),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "approve-once-{}",
                                                call_id
                                            )))
                                            .xsmall()
                                            .primary()
                                            .label("Allow Once")
                                            .on_click(cx.listener({
                                                let cid = call_id.clone();
                                                move |this, _, _, cx| {
                                                    this.resolve_approval(&cid, true, false, cx);
                                                }
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "allow-origin-{}",
                                                call_id
                                            )))
                                            .xsmall()
                                            .outline()
                                            .label("Always Allow Origin")
                                            .on_click(cx.listener({
                                                let cid = call_id.clone();
                                                move |this, _, _, cx| {
                                                    this.resolve_approval(&cid, true, true, cx);
                                                }
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "deny-once-{}",
                                                call_id
                                            )))
                                            .xsmall()
                                            .danger()
                                            .label("Deny")
                                            .on_click(cx.listener({
                                                let cid = call_id.clone();
                                                move |this, _, _, cx| {
                                                    this.resolve_approval(&cid, false, false, cx);
                                                }
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "deny-origin-{}",
                                                call_id
                                            )))
                                            .xsmall()
                                            .ghost()
                                            .label("Block Origin")
                                            .on_click(cx.listener({
                                                let cid = call_id.clone();
                                                move |this, _, _, cx| {
                                                    this.resolve_approval(&cid, false, true, cx);
                                                }
                                            })),
                                        ),
                                )
                        })),
                )
            })
            // Auto-scrolling MessageScroller + Collapsible Tool Cards + MessageFooter
            .child(if self.chat_entries.is_empty() {
                div()
                    .id("agent-chat-empty")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .overflow_y_scroll()
                    .px_3()
                    .py_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .py_8()
                            .px_3()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(36.0))
                                    .rounded_full()
                                    .bg(theme.primary.opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Bot)
                                            .size(px(18.0))
                                            .text_color(theme.primary),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child("WebMCP Agent Assistant"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_center()
                                    .text_color(theme.muted_foreground)
                                    .child(if is_connected {
                                        "Connected to the active webpage. Try one of these:"
                                    } else {
                                        "Pick an agent above and send a prompt — it connects automatically."
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .w_full()
                                    .gap_1()
                                    .pt_1()
                                    .child(
                                        Button::new("quick-prompt-1")
                                            .small()
                                            .outline()
                                            .label("Filter headphones under $400")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.send_agent_prompt(
                                                    Some("Use the active webpage's WebMCP tools to filter headphones under $400 and summarize the results in a neat table.".into()),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(
                                        Button::new("quick-prompt-2")
                                            .small()
                                            .outline()
                                            .label("Add Oslo ANC to cart & check total")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.send_agent_prompt(
                                                    Some("Add 2 units of SKU NA-BT400 to the shopping cart using WebMCP tools, then read the cart total.".into()),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(
                                        Button::new("quick-prompt-3")
                                            .small()
                                            .outline()
                                            .label("Search high-priority support tickets")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.send_agent_prompt(
                                                    Some("Use the declarative search_support_tickets WebMCP form tool to find high-priority open tickets.".into()),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            } else {
                let app_entity = cx.entity().clone();
                let sidebar_bg = theme.sidebar;
                MessageScroller::new(
                    "agent-chat-scroller",
                    self.chat_scroller.clone(),
                    move |ix, _window, cx| {
                        let app = app_entity.read(cx);
                        let Some(entry) = app.chat_entries.get(ix).cloned() else {
                            return div().into_any_element();
                        };
                        let theme = cx.theme().clone();
                        let agent_label = app.settings.selected_agent.short_label();
                        let is_busy = app.agent_busy;
                        let copied_id = app.copied_message_id;
                        let active_has_tool = |name: &str| {
                            app.active_tab()
                                .is_some_and(|t| t.tools.iter().any(|tool| tool.name == name))
                        };

                        match entry {
                            ChatEntry::User { id, text } => div()
                                .px_3()
                                .py_1()
                                .child(
                                    Message::new()
                                        .id(SharedString::from(format!("msg-user-{id}")))
                                        .alignment(MessageAlignment::End)
                                        .content(
                                            MessageContent::new().bubble(
                                                Bubble::new()
                                                    .with_variant(BubbleVariant::Tinted)
                                                    .child(div().text_sm().child(text)),
                                            ),
                                        ),
                                )
                                .into_any_element(),
                            ChatEntry::Assistant {
                                id,
                                text,
                                prompt_text,
                                created_at,
                            } => {
                                let text_for_copy = text.clone();
                                let entity_copy = app_entity.clone();
                                let entity_retry = app_entity.clone();
                                let is_copied = copied_id == Some(id);

                                div()
                                    .px_3()
                                    .py_1()
                                    .child(
                                        Message::new()
                                            .id(SharedString::from(format!("msg-assistant-{id}")))
                                            .alignment(MessageAlignment::Start)
                                            .header(
                                                MessageHeader::new().child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(theme.muted_foreground)
                                                        .child(
                                                            Icon::new(IconName::Bot).size(px(12.0)),
                                                        )
                                                        .child(agent_label),
                                                ),
                                            )
                                            .content(
                                                MessageContent::new().bubble(
                                                    Bubble::new()
                                                        .with_variant(BubbleVariant::Ghost)
                                                        .child(
                                                            TextView::markdown(
                                                                SharedString::from(format!(
                                                                    "md-{id}"
                                                                )),
                                                                text,
                                                            )
                                                            .selectable(true)
                                                            .text_sm(),
                                                        ),
                                                ),
                                            )
                                            .footer(
                                                MessageFooter::new()
                                                    .child(
                                                        Button::new(SharedString::from(format!(
                                                            "copy-msg-{id}"
                                                        )))
                                                        .xsmall()
                                                        .ghost()
                                                        .icon(if is_copied {
                                                            IconName::Check
                                                        } else {
                                                            IconName::Copy
                                                        })
                                                        .tooltip(if is_copied {
                                                            "Copied"
                                                        } else {
                                                            "Copy Markdown"
                                                        })
                                                        .on_click(move |_, _, cx| {
                                                            cx.write_to_clipboard(
                                                                ClipboardItem::new_string(
                                                                    text_for_copy.clone(),
                                                                ),
                                                            );
                                                            entity_copy.update(cx, |this, cx| {
                                                                this.copied_message_id = Some(id);
                                                                cx.notify();
                                                            });
                                                        }),
                                                    )
                                                    .when_some(prompt_text, |footer, prompt| {
                                                        footer.child(
                                                            Button::new(SharedString::from(
                                                                format!("retry-msg-{id}"),
                                                            ))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::RotateCw)
                                                            .disabled(is_busy)
                                                            .tooltip("Retry prompt")
                                                            .on_click(move |_, window, cx| {
                                                                let p = prompt.clone();
                                                                entity_retry.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        this.send_agent_prompt(
                                                                            Some(p),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .pl_1()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .child(created_at),
                                                    ),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            ChatEntry::ToolCall {
                                id,
                                title,
                                raw_tool_name,
                                status,
                                arguments,
                                result,
                                duration_ms,
                                ok,
                                ..
                            } => {
                                let is_expanded = app.expanded_tool_calls.contains(&id);
                                let is_done =
                                    ok == Some(true) || status.eq_ignore_ascii_case("completed");
                                let is_failed =
                                    ok == Some(false) || status.eq_ignore_ascii_case("failed");
                                let can_open_in_tools = active_has_tool(&raw_tool_name);
                                let entity_toggle = app_entity.clone();
                                let entity_open = app_entity.clone();
                                let args_pretty = arguments.as_ref().map(|v| {
                                    serde_json::to_string_pretty(v)
                                        .unwrap_or_else(|_| v.to_string())
                                });
                                let args_for_open = arguments.clone();

                                div()
                                    .px_3()
                                    .py(px(3.0))
                                    .child(
                                        Collapsible::new()
                                            .open(is_expanded)
                                            .motion_id(SharedString::from(format!(
                                                "tool-call-motion-{id}"
                                            )))
                                            .rounded_md()
                                            .border_1()
                                            .border_color(theme.border.opacity(0.65))
                                            .bg(theme.secondary.opacity(0.45))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "tool-call-row-{id}"
                                                    )))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_2()
                                                    .px_2()
                                                    .py(px(5.0))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .hover(|s| s.bg(theme.secondary.opacity(0.8)))
                                                    .on_click(move |_, _, cx| {
                                                        entity_toggle.update(cx, |this, cx| {
                                                            this.toggle_tool_call_expanded(
                                                                id, ix, cx,
                                                            );
                                                        });
                                                    })
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .min_w_0()
                                                            .child(
                                                                Icon::new(if is_done {
                                                                    IconName::Check
                                                                } else if is_failed {
                                                                    IconName::X
                                                                } else {
                                                                    IconName::Wrench
                                                                })
                                                                .size(px(12.0))
                                                                .text_color(if is_done {
                                                                    theme.success
                                                                } else if is_failed {
                                                                    theme.danger
                                                                } else {
                                                                    theme.primary
                                                                }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .font_medium()
                                                                    .text_color(theme.foreground)
                                                                    .truncate()
                                                                    .child(title),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .flex_shrink_0()
                                                            .when_some(duration_ms, |d, ms| {
                                                                d.child(
                                                                    div()
                                                                        .text_color(
                                                                            theme.muted_foreground,
                                                                        )
                                                                        .child(format!("{ms} ms")),
                                                                )
                                                            })
                                                            .child(
                                                                div()
                                                                    .text_color(if is_done {
                                                                        theme.success
                                                                    } else if is_failed {
                                                                        theme.danger
                                                                    } else {
                                                                        theme.muted_foreground
                                                                    })
                                                                    .child(status),
                                                            )
                                                            .child(
                                                                Icon::new(if is_expanded {
                                                                    IconName::ChevronDown
                                                                } else {
                                                                    IconName::ChevronRight
                                                                })
                                                                .size(px(12.0))
                                                                .text_color(theme.muted_foreground),
                                                            ),
                                                    ),
                                            )
                                            .content(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_2()
                                                    .px_2()
                                                    .pb_2()
                                                    .pt_1()
                                                    .border_t_1()
                                                    .border_color(theme.border.opacity(0.5))
                                                    .text_xs()
                                                    .when_some(args_pretty, |d, args_str| {
                                                        d.child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap_1()
                                                                .child(
                                                                    div()
                                                                        .text_color(
                                                                            theme.muted_foreground,
                                                                        )
                                                                        .child("Arguments"),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .p_2()
                                                                        .rounded_sm()
                                                                        .bg(theme.background)
                                                                        .text_color(
                                                                            theme.foreground,
                                                                        )
                                                                        .child(args_str),
                                                                ),
                                                        )
                                                    })
                                                    .when_some(result, |d, res_str| {
                                                        d.child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap_1()
                                                                .child(
                                                                    div()
                                                                        .text_color(
                                                                            theme.muted_foreground,
                                                                        )
                                                                        .child("Result"),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .p_2()
                                                                        .rounded_sm()
                                                                        .bg(theme.background)
                                                                        .text_color(
                                                                            theme.foreground,
                                                                        )
                                                                        .child(truncate_str(
                                                                            &res_str, 900,
                                                                        )),
                                                                ),
                                                        )
                                                    })
                                                    .when(
                                                        arguments.is_none() && ok.is_none(),
                                                        |d| {
                                                            d.child(
                                                                div()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .child("Executed via agent MCP runtime."),
                                                            )
                                                        },
                                                    )
                                                    .when(can_open_in_tools, |d| {
                                                        d.child(
                                                            div().flex().justify_end().child(
                                                                Button::new(SharedString::from(
                                                                    format!(
                                                                        "open-tool-runner-{id}"
                                                                    ),
                                                                ))
                                                                .xsmall()
                                                                .outline()
                                                                .icon(IconName::ExternalLink)
                                                                .label("Open in Tools")
                                                                .on_click(move |_, window, cx| {
                                                                    let name =
                                                                        raw_tool_name.clone();
                                                                    let args =
                                                                        args_for_open.clone();
                                                                    entity_open.update(
                                                                        cx,
                                                                        |this, cx| {
                                                                            this.open_tool_in_inspector(
                                                                                name,
                                                                                args,
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    );
                                                                }),
                                                            ),
                                                        )
                                                    }),
                                            ),
                                    )
                                    .into_any_element()
                            }
                            ChatEntry::Notice { text, is_error } => div()
                                .px_3()
                                .py_1()
                                .child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(if is_error {
                                            theme.danger.opacity(0.12)
                                        } else {
                                            theme.secondary.opacity(0.45)
                                        })
                                        .text_xs()
                                        .text_color(if is_error {
                                            theme.danger
                                        } else {
                                            theme.muted_foreground
                                        })
                                        .child(text),
                                )
                                .into_any_element(),
                        }
                    },
                )
                .with_bottom_fade(sidebar_bg)
                .flex_1()
                .into_any_element()
            })
            // Subtle pinned streaming indicator while agent is active
            .when(busy, |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .text_xs()
                        .child(
                            Icon::new(IconName::Sparkles)
                                .size(px(12.0))
                                .text_color(theme.primary),
                        )
                        .child(ShimmerText::new(self.agent_status.clone())),
                )
            })
            // Antigravity / Codex-style rounded bottom composer with clean upward menus
            .child(
                div()
                    .px_3()
                    .pb_3()
                    .pt_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .px_3()
                            .py_2()
                            .rounded_xl()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .child(
                                Textarea::new(&self.prompt_input)
                                    .appearance(false)
                                    .bordered(false)
                                    .small()
                                    .h(px(56.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_1()
                                    .pt_1()
                                    // Left controls: `+` menu + `✨ Model Thinking ⌄` menu
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .min_w_0()
                                            .child(
                                                Button::new("composer-plus-menu")
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Plus)
                                                    .tooltip("Actions & Agents")
                                                    .dropdown_menu_with_anchor(
                                                        Anchor::BottomLeft,
                                                        {
                                                            let entity = app_entity.clone();
                                                            move |menu, _, _| {
                                                                let e_new = entity.clone();
                                                                let e_scan = entity.clone();
                                                                let e_tools = entity.clone();
                                                                let mut m = menu
                                                                    .min_w(px(210.0))
                                                                    .item(
                                                                        PopupMenuItem::new(
                                                                            "New Chat",
                                                                        )
                                                                        .icon(IconName::Plus)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e_new.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.start_new_chat(cx);
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    )
                                                                    .item(
                                                                        PopupMenuItem::new(
                                                                            "Rescan Page WebMCP Tools",
                                                                        )
                                                                        .icon(IconName::RefreshCw)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e_scan.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.refresh_active_tools(cx);
                                                                                        this.set_status_toast(
                                                                                            "Rescanned WebMCP tools",
                                                                                            false,
                                                                                            cx,
                                                                                        );
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    )
                                                                    .item(
                                                                        PopupMenuItem::new(
                                                                            "Inspect Tools",
                                                                        )
                                                                        .icon(IconName::Wrench)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e_tools.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.inspector_tab = InspectorTab::Tools;
                                                                                        cx.notify();
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    )
                                                                    .separator()
                                                                    .label("AI Agent");
                                                                for kind in all_agents {
                                                                    let e = entity.clone();
                                                                    m = m.item(
                                                                        PopupMenuItem::new(
                                                                            kind.display_name(),
                                                                        )
                                                                        .checked(selected == kind)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.select_agent(kind, cx);
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    );
                                                                }
                                                                m
                                                            }
                                                        },
                                                    ),
                                            )
                                            .child(
                                                Button::new("composer-model-menu")
                                                    .xsmall()
                                                    .ghost()
                                                    .dropdown_caret(true)
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_1()
                                                            .min_w_0()
                                                            .child(
                                                                Icon::new(IconName::Sparkles)
                                                                    .size(px(12.0))
                                                                    .text_color(theme.primary),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .text_color(theme.foreground)
                                                                    .truncate()
                                                                    .child(truncate_str(
                                                                        &model_primary_label,
                                                                        22,
                                                                    )),
                                                            )
                                                            .when_some(
                                                                thinking_sub_label.clone(),
                                                                |d, lvl| {
                                                                    d.child(
                                                                        div()
                                                                            .text_xs()
                                                                            .text_color(
                                                                                theme.muted_foreground,
                                                                            )
                                                                            .child(lvl),
                                                                    )
                                                                },
                                                            ),
                                                    )
                                                    .dropdown_menu_with_anchor(
                                                        Anchor::BottomLeft,
                                                        {
                                                            let entity = app_entity.clone();
                                                            let model_s = model_sel.clone();
                                                            let think_s = thinking_sel.clone();
                                                            let others = other_sels.clone();
                                                            move |menu, _, _| {
                                                                let mut m = menu
                                                                    .min_w(px(230.0))
                                                                    .max_h(px(380.0));
                                                                if let Some(sel) = &model_s {
                                                                    m = m.label(sel.label.clone());
                                                                    for ch in &sel.choices {
                                                                        let e = entity.clone();
                                                                        let cid =
                                                                            sel.config_id.clone();
                                                                        let is_m = sel.is_mode;
                                                                        let ch_id = ch.id.clone();
                                                                        let ch_name =
                                                                            ch.name.clone();
                                                                        let active =
                                                                            ch.id == sel.current_id;
                                                                        m = m.item(
                                                                            PopupMenuItem::new(
                                                                                ch.name.clone(),
                                                                            )
                                                                            .checked(active)
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    e.update(
                                                                                        cx,
                                                                                        |this, cx| {
                                                                                            this.apply_agent_selector(
                                                                                                is_m,
                                                                                                cid.clone(),
                                                                                                ch_id.clone(),
                                                                                                ch_name.clone(),
                                                                                                cx,
                                                                                            );
                                                                                        },
                                                                                    );
                                                                                },
                                                                            ),
                                                                        );
                                                                    }
                                                                }
                                                                if let Some(sel) = &think_s {
                                                                    m = m
                                                                        .separator()
                                                                        .label(sel.label.clone());
                                                                    for ch in &sel.choices {
                                                                        let e = entity.clone();
                                                                        let cid =
                                                                            sel.config_id.clone();
                                                                        let is_m = sel.is_mode;
                                                                        let ch_id = ch.id.clone();
                                                                        let ch_name =
                                                                            ch.name.clone();
                                                                        let active =
                                                                            ch.id == sel.current_id;
                                                                        m = m.item(
                                                                            PopupMenuItem::new(
                                                                                ch.name.clone(),
                                                                            )
                                                                            .checked(active)
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    e.update(
                                                                                        cx,
                                                                                        |this, cx| {
                                                                                            this.apply_agent_selector(
                                                                                                is_m,
                                                                                                cid.clone(),
                                                                                                ch_id.clone(),
                                                                                                ch_name.clone(),
                                                                                                cx,
                                                                                            );
                                                                                        },
                                                                                    );
                                                                                },
                                                                            ),
                                                                        );
                                                                    }
                                                                }
                                                                for sel in &others {
                                                                    m = m
                                                                        .separator()
                                                                        .label(sel.label.clone());
                                                                    for ch in &sel.choices {
                                                                        let e = entity.clone();
                                                                        let cid =
                                                                            sel.config_id.clone();
                                                                        let is_m = sel.is_mode;
                                                                        let ch_id = ch.id.clone();
                                                                        let ch_name =
                                                                            ch.name.clone();
                                                                        let active =
                                                                            ch.id == sel.current_id;
                                                                        m = m.item(
                                                                            PopupMenuItem::new(
                                                                                ch.name.clone(),
                                                                            )
                                                                            .checked(active)
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    e.update(
                                                                                        cx,
                                                                                        |this, cx| {
                                                                                            this.apply_agent_selector(
                                                                                                is_m,
                                                                                                cid.clone(),
                                                                                                ch_id.clone(),
                                                                                                ch_name.clone(),
                                                                                                cx,
                                                                                            );
                                                                                        },
                                                                                    );
                                                                                },
                                                                            ),
                                                                        );
                                                                    }
                                                                }
                                                                m = m.separator().label("Agent");
                                                                for kind in all_agents {
                                                                    let e = entity.clone();
                                                                    m = m.item(
                                                                        PopupMenuItem::new(
                                                                            kind.display_name(),
                                                                        )
                                                                        .checked(selected == kind)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.select_agent(kind, cx);
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    );
                                                                }
                                                                m
                                                            }
                                                        },
                                                    ),
                                            ),
                                    )
                                    // Right controls: `🛡️ Mode ⌄` menu + circular Send / Stop button
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .flex_shrink_0()
                                            .child(
                                                Button::new("composer-mode-menu")
                                                    .xsmall()
                                                    .ghost()
                                                    .dropdown_caret(true)
                                                    .icon(IconName::Shield)
                                                    .label(mode_button_label)
                                                    .dropdown_menu_with_anchor(
                                                        Anchor::BottomRight,
                                                        {
                                                            let entity = app_entity.clone();
                                                            let mode_s = mode_sel.clone();
                                                            move |menu, _, _| {
                                                                let mut m = menu.min_w(px(215.0));
                                                                if let Some(sel) = &mode_s {
                                                                    m = m.label("Agent Mode");
                                                                    for ch in &sel.choices {
                                                                        let e = entity.clone();
                                                                        let cid =
                                                                            sel.config_id.clone();
                                                                        let is_m = sel.is_mode;
                                                                        let ch_id = ch.id.clone();
                                                                        let ch_name =
                                                                            ch.name.clone();
                                                                        let active =
                                                                            ch.id == sel.current_id;
                                                                        m = m.item(
                                                                            PopupMenuItem::new(
                                                                                ch.name.clone(),
                                                                            )
                                                                            .checked(active)
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    e.update(
                                                                                        cx,
                                                                                        |this, cx| {
                                                                                            this.apply_agent_selector(
                                                                                                is_m,
                                                                                                cid.clone(),
                                                                                                ch_id.clone(),
                                                                                                ch_name.clone(),
                                                                                                cx,
                                                                                            );
                                                                                        },
                                                                                    );
                                                                                },
                                                                            ),
                                                                        );
                                                                    }
                                                                    m = m.separator();
                                                                }
                                                                let e_auto = entity.clone();
                                                                let e_ask = entity.clone();
                                                                m.label("WebMCP Tool Safety")
                                                                    .item(
                                                                        PopupMenuItem::new(
                                                                            "Auto-approve readOnly",
                                                                        )
                                                                        .checked(auto_ro)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e_auto.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.settings.auto_approve_readonly = true;
                                                                                        this.save_settings();
                                                                                        this.set_status_toast(
                                                                                            "Auto-approve readOnly ON",
                                                                                            false,
                                                                                            cx,
                                                                                        );
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    )
                                                                    .item(
                                                                        PopupMenuItem::new(
                                                                            "Ask before every tool",
                                                                        )
                                                                        .checked(!auto_ro)
                                                                        .on_click(
                                                                            move |_, _, cx| {
                                                                                e_ask.update(
                                                                                    cx,
                                                                                    |this, cx| {
                                                                                        this.settings.auto_approve_readonly = false;
                                                                                        this.save_settings();
                                                                                        this.set_status_toast(
                                                                                            "Ask before every tool",
                                                                                            false,
                                                                                            cx,
                                                                                        );
                                                                                    },
                                                                                );
                                                                            },
                                                                        ),
                                                                    )
                                                            }
                                                        },
                                                    ),
                                            )
                                            .child(if busy {
                                                Button::new("btn-cancel-agent")
                                                    .small()
                                                    .danger()
                                                    .rounded(ButtonRounded::Size(px(999.0)))
                                                    .icon(IconName::Square)
                                                    .tooltip("Stop (Esc)")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(h) = &this.agent_session {
                                                            h.cancel_turn();
                                                        }
                                                        this.queued_prompt = None;
                                                        cx.notify();
                                                    }))
                                            } else {
                                                Button::new("btn-send-prompt")
                                                    .small()
                                                    .primary()
                                                    .rounded(ButtonRounded::Size(px(999.0)))
                                                    .icon(IconName::ArrowRight)
                                                    .tooltip("Send (Enter · Shift+Enter newline)")
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.send_agent_prompt(
                                                                None, window, cx,
                                                            );
                                                        },
                                                    ))
                                            }),
                                    ),
                            ),
                    ),
            )
    }

    fn render_tools_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tab = self.active_tab();
        let tools = tab.map(|t| t.tools.clone()).unwrap_or_default();
        let selected_name = tab.and_then(|t| t.selected_tool.clone());
        let selected_tool = selected_name
            .as_ref()
            .and_then(|name| tools.iter().find(|t| &t.name == name))
            .cloned();
        let pending_hitl = tab.and_then(|t| t.pending_hitl.clone());
        let in_flight = tab.and_then(|t| t.in_flight_call_id.clone());
        let last_result = tab.and_then(|t| t.last_result.clone());
        let runner_mode = self.runner_mode;
        let has_form_fields = !self.form_fields.is_empty();

        let report_summary = if !tools.is_empty() {
            let r = self.build_current_report();
            let pass = r.findings.iter().filter(|f| f.severity == "PASS").count();
            let warn = r.findings.iter().filter(|f| f.severity == "WARN").count();
            Some((pass, warn))
        } else {
            None
        };

        div()
            .id("tools-inspector-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .overflow_y_scroll()
            .p_3()
            .gap_3()
            // Live Conformance Scorecard strip
            .when_some(report_summary, |this, (pass, warn)| {
                let all_good = warn == 0;
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(if all_good {
                            theme.success.opacity(0.4)
                        } else {
                            theme.warning.opacity(0.45)
                        })
                        .bg(if all_good {
                            theme.success.opacity(0.08)
                        } else {
                            theme.warning.opacity(0.08)
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .font_medium()
                                .text_color(if all_good {
                                    theme.success
                                } else {
                                    theme.warning
                                })
                                .child(Icon::new(IconName::Shield).size(px(13.0)))
                                .child(if all_good {
                                    format!("Conformance · {pass}/{pass} checks passed")
                                } else {
                                    format!("Conformance · {pass} passed · {warn} warnings")
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new("score-export-md")
                                        .xsmall()
                                        .ghost()
                                        .label("MD")
                                        .tooltip("Export Conformance Report (Markdown)")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_report(false, cx);
                                        })),
                                )
                                .child(
                                    Button::new("score-export-json")
                                        .xsmall()
                                        .ghost()
                                        .label("JSON")
                                        .tooltip("Export Conformance Report (JSON)")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_report(true, cx);
                                        })),
                                ),
                        ),
                )
            })
            .when_some(pending_hitl, |this, prompt| {
                this.child(
                    div()
                        .p_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.warning.opacity(0.6))
                        .bg(theme.warning.opacity(0.12))
                        .text_xs()
                        .text_color(theme.warning)
                        .child(format!("Waiting for page interaction: {prompt}")),
                )
            })
            .when(tools.is_empty(), |this| {
                this.child(
                    div()
                        .py_8()
                        .px_4()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(IconName::Wrench)
                                .size(px(20.0))
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .text_color(theme.foreground)
                                .child("No WebMCP tools on this page"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_center()
                                .text_color(theme.muted_foreground)
                                .child("Expose tools via document.modelContext.registerTool() or declarative <form toolname=\"...\">."),
                        ),
                )
            })
            .when(!tools.is_empty(), |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(tools.iter().map(|tool| {
                            let is_sel = selected_name.as_deref() == Some(tool.name.as_str());
                            let name = tool.name.clone();
                            let desc = tool.description.clone();
                            let source_label = tool.source.badge_label();
                            let read_only = tool.is_read_only();
                            let is_decl = tool.source == ToolSource::DeclarativeForm;

                            div()
                                .id(SharedString::from(format!("tool-card-{}", tool.name)))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_2()
                                .rounded_lg()
                                .cursor_pointer()
                                .border_1()
                                .border_color(if is_sel {
                                    theme.primary.opacity(0.7)
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .bg(if is_sel {
                                    theme.primary.opacity(0.10)
                                } else {
                                    theme.background
                                })
                                .hover(|s| {
                                    if is_sel {
                                        s
                                    } else {
                                        s.bg(theme.secondary.opacity(0.6))
                                    }
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_tool(name.clone(), window, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_medium()
                                                .text_color(theme.foreground)
                                                .child(tool.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded_full()
                                                        .bg(theme.secondary)
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(source_label),
                                                )
                                                .when(read_only, |d| {
                                                    d.child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded_full()
                                                            .bg(theme.success.opacity(0.16))
                                                            .text_xs()
                                                            .text_color(theme.success)
                                                            .child("readOnly"),
                                                    )
                                                })
                                                .when(is_decl && tool.auto_submit, |d| {
                                                    d.child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded_full()
                                                            .bg(theme.info.opacity(0.16))
                                                            .text_xs()
                                                            .text_color(theme.info)
                                                            .child("autoSubmit"),
                                                    )
                                                }),
                                        ),
                                )
                                .when(!desc.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(desc),
                                    )
                                })
                        })),
                )
            })
            .when_some(selected_tool, |this, tool| {
                let schema_pretty = serde_json::to_string_pretty(&tool.input_schema)
                    .unwrap_or_else(|_| "{}".to_string());
                let schema_md = format!("```json\n{schema_pretty}\n```");
                let is_running = in_flight.is_some();
                let is_declarative = tool.source == ToolSource::DeclarativeForm;
                let tool_name_for_hi = tool.name.clone();
                let tool_for_reset = tool.clone();
                let show_form = runner_mode == RunnerMode::Form && has_form_fields;
                let form_fields = self.form_fields.clone();

                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(theme.foreground)
                                                .truncate()
                                                .child(format!("Run `{}`", tool.name)),
                                        )
                                        .when(has_form_fields, |d| {
                                            d.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .rounded_md()
                                                    .bg(theme.secondary)
                                                    .p(px(2.0))
                                                    .child(
                                                        div()
                                                            .id("mode-btn-form")
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded_sm()
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .bg(if show_form {
                                                                theme.background
                                                            } else {
                                                                gpui_kit::transparent_black()
                                                            })
                                                            .text_color(if show_form {
                                                                theme.foreground
                                                            } else {
                                                                theme.muted_foreground
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.switch_runner_mode(
                                                                        RunnerMode::Form,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child("Form"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("mode-btn-json")
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded_sm()
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .bg(if !show_form {
                                                                theme.background
                                                            } else {
                                                                gpui_kit::transparent_black()
                                                            })
                                                            .text_color(if !show_form {
                                                                theme.foreground
                                                            } else {
                                                                theme.muted_foreground
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.switch_runner_mode(
                                                                        RunnerMode::Json,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child("JSON"),
                                                    ),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .when(is_declarative, |d| {
                                            d.child(
                                                Button::new("btn-highlight-form")
                                                    .xsmall()
                                                    .ghost()
                                                    .icon(IconName::Search)
                                                    .tooltip("Scroll to & highlight <form> in page")
                                                    .label("Highlight")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.highlight_tool_in_page(
                                                            tool_name_for_hi.clone(),
                                                            cx,
                                                        );
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("btn-reset-sample")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::RotateCw)
                                                .tooltip("Reset arguments to schema sample")
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let t = tool_for_reset.clone();
                                                    this.sync_form_from_tool(&t, None, window, cx);
                                                    if let Ok(sample) = serde_json::to_string_pretty(
                                                        &t.sample_arguments(),
                                                    ) {
                                                        this.args_input.update(cx, |s, cx| {
                                                            s.set_value(sample, window, cx);
                                                        });
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                        .when(is_running, |d| {
                                            d.child(
                                                Button::new("btn-cancel-tool")
                                                    .xsmall()
                                                    .danger()
                                                    .icon(IconName::Square)
                                                    .label("Cancel")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.cancel_in_flight(cx);
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("btn-run-tool")
                                                .xsmall()
                                                .primary()
                                                .icon(IconName::Play)
                                                .disabled(is_running)
                                                .label(if is_running { "Running" } else { "Run" })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.invoke_selected_tool(cx);
                                                })),
                                        ),
                                ),
                        )
                        // Schema Form Runner OR Raw JSON Textarea
                        .child(if show_form {
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children(form_fields.into_iter().map(|field| {
                                    let fname = field.name.clone();
                                    let label_text = if field.required {
                                        format!("{} *", field.name)
                                    } else {
                                        field.name.clone()
                                    };
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_xs()
                                                .child(
                                                    div()
                                                        .font_medium()
                                                        .text_color(theme.foreground)
                                                        .child(label_text),
                                                )
                                                .when_some(field.description.clone(), |d, desc| {
                                                    d.child(
                                                        div()
                                                            .text_color(theme.muted_foreground)
                                                            .truncate()
                                                            .child(truncate_str(&desc, 38)),
                                                    )
                                                }),
                                        )
                                        .child(match &field.kind {
                                            SchemaFieldKind::Boolean => {
                                                let checked = self
                                                    .form_bool_values
                                                    .get(&fname)
                                                    .copied()
                                                    .unwrap_or(false);
                                                let key = fname.clone();
                                                Switch::new(SharedString::from(format!(
                                                    "form-bool-{fname}"
                                                )))
                                                .small()
                                                .checked(checked)
                                                .label(if checked { "true" } else { "false" })
                                                .on_click(cx.listener(move |this, val, _, cx| {
                                                    this.form_bool_values
                                                        .insert(key.clone(), *val);
                                                    cx.notify();
                                                }))
                                                .into_any_element()
                                            }
                                            SchemaFieldKind::Enum(opts) => {
                                                let current = self
                                                    .form_enum_values
                                                    .get(&fname)
                                                    .cloned()
                                                    .unwrap_or_default();
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap_1()
                                                    .children(opts.iter().map(|opt| {
                                                        let is_sel = opt == &current;
                                                        let key = fname.clone();
                                                        let val = opt.clone();
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "form-enum-{fname}-{opt}"
                                                            )))
                                                            .px_2()
                                                            .py(px(3.0))
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .text_xs()
                                                            .bg(if is_sel {
                                                                theme.primary
                                                            } else {
                                                                theme.secondary
                                                            })
                                                            .text_color(if is_sel {
                                                                theme.primary_foreground
                                                            } else {
                                                                theme.foreground
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.form_enum_values.insert(
                                                                        key.clone(),
                                                                        val.clone(),
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(opt.clone())
                                                    }))
                                                    .into_any_element()
                                            }
                                            SchemaFieldKind::Text
                                            | SchemaFieldKind::Number
                                            | SchemaFieldKind::Integer => {
                                                if let Some(inp) = self.form_text_inputs.get(&fname)
                                                {
                                                    Input::new(inp).small().into_any_element()
                                                } else {
                                                    div().into_any_element()
                                                }
                                            }
                                        })
                                }))
                                .into_any_element()
                        } else {
                            Textarea::new(&self.args_input)
                                .small()
                                .h(px(96.0))
                                .into_any_element()
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Input Schema"),
                        )
                        .child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.secondary.opacity(0.45))
                                .child(
                                    TextView::markdown(
                                        SharedString::from(format!("schema-md-{}", tool.name)),
                                        schema_md,
                                    )
                                    .selectable(true)
                                    .text_xs(),
                                ),
                        ),
                )
            })
            .when_some(last_result, |this, res| {
                let is_json = res.error.is_none();
                let payload = if let Some(err) = &res.error {
                    err.clone()
                } else if let Some(raw) = &res.raw_result {
                    serde_json::to_string_pretty(raw).unwrap_or_else(|_| raw.to_string())
                } else {
                    serde_json::to_string_pretty(&res.content).unwrap_or_default()
                };

                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(if res.ok {
                            theme.success.opacity(0.5)
                        } else {
                            theme.danger.opacity(0.5)
                        })
                        .bg(theme.background)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .child(
                                    div()
                                        .font_semibold()
                                        .text_color(if res.ok {
                                            theme.success
                                        } else {
                                            theme.danger
                                        })
                                        .child(format!(
                                            "{} · {}",
                                            if res.ok { "Result" } else { "Error" },
                                            res.tool_name
                                        )),
                                )
                                .child(
                                    div()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("{} ms", res.duration_ms)),
                                ),
                        )
                        .child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.secondary.opacity(0.45))
                                .child(if is_json {
                                    TextView::markdown(
                                        SharedString::from(format!("res-md-{}", res.call_id)),
                                        format!("```json\n{payload}\n```"),
                                    )
                                    .selectable(true)
                                    .text_xs()
                                    .into_any_element()
                                } else {
                                    div()
                                        .text_xs()
                                        .text_color(theme.danger)
                                        .child(payload)
                                        .into_any_element()
                                }),
                        ),
                )
            })
    }

    fn render_trace_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let report_notice = self.report_notice.clone();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.muted_foreground)
                            .child("TRACE & CONFORMANCE"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                Button::new("btn-export-md")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Download)
                                    .label("MD")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.export_report(false, cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-export-json")
                                    .xsmall()
                                    .outline()
                                    .label("JSON")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.export_report(true, cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-copy-report")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Copy)
                                    .tooltip("Copy Markdown Report")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let md = this.build_current_report().to_markdown();
                                        cx.write_to_clipboard(ClipboardItem::new_string(md));
                                        this.report_notice =
                                            Some("Copied conformance report".into());
                                        this.set_status_toast(
                                            "Copied conformance report",
                                            false,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("btn-clear-trace")
                                    .xsmall()
                                    .ghost()
                                    .label("Clear")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.traces.clear();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .when_some(report_notice, |d, note| {
                d.child(div().text_xs().text_color(theme.success).child(note))
            })
            .child(
                div()
                    .id("trace-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .overflow_y_scroll()
                    .gap_1()
                    .children(self.traces.iter().map(|ev| {
                        let ts = ev.timestamp.format("%H:%M:%S").to_string();
                        let badge_color = match ev.kind {
                            TraceKind::Error => theme.danger,
                            TraceKind::UserInteraction => theme.warning,
                            TraceKind::InvocationResult | TraceKind::ToolRegistered => theme.success,
                            _ => theme.primary,
                        };
                        div()
                            .p_2()
                            .rounded_md()
                            .bg(theme.background)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .px(px(5.0))
                                                    .rounded_sm()
                                                    .bg(badge_color.opacity(0.16))
                                                    .text_color(badge_color)
                                                    .child(ev.kind.label()),
                                            )
                                            .child(
                                                div()
                                                    .text_color(theme.muted_foreground)
                                                    .child(ev.tab_id.to_string()),
                                            ),
                                    )
                                    .child(div().text_color(theme.muted_foreground).child(ts)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .child(ev.summary.clone()),
                            )
                    })),
            )
    }

    fn render_settings_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let cfg = &self.settings.bridge_config;
        let native_active_now = self
            .webview_host
            .as_ref()
            .is_some_and(|h| h.native_webmcp_flag_active());
        let restart_needed = native_active_now != cfg.enable_native_webmcp_flag;
        let approved: Vec<String> = self.settings.approved_origins.iter().cloned().collect();
        let denied: Vec<String> = self.settings.denied_origins.iter().cloned().collect();
        let cdp_output = self.cdp_probe_output.clone();
        let saved_notice = self.settings_saved_notice.clone();
        let mcp_url = self.mcp_hub.endpoint_url().to_string();
        let mcp_json = self.mcp_hub.mcp_json_snippet();
        let copied_notice = self.copied_notice.clone();

        div()
            .id("settings-panel-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .overflow_y_scroll()
            .p_3()
            .gap_3()
            // Section 1: Appearance & WebMCP Engine
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.background)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.muted_foreground)
                            .child("APPEARANCE & WEBMCP ENGINE"),
                    )
                    .child(
                        Switch::new("set-dark-mode")
                            .small()
                            .checked(self.settings.dark_mode)
                            .label("Dark theme")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_theme(window, cx);
                            })),
                    )
                    .child(
                        Switch::new("set-legacy-compat")
                            .small()
                            .checked(cfg.enable_legacy_navigator_compat)
                            .label("Legacy navigator.modelContext compat")
                            .on_click(cx.listener(|this, checked, _, cx| {
                                this.toggle_legacy_compat(*checked, cx);
                            })),
                    )
                    .child(
                        Switch::new("set-decl-forms")
                            .small()
                            .checked(cfg.enable_declarative_forms)
                            .label("Declarative <form toolname> scanner")
                            .on_click(cx.listener(|this, checked, _, cx| {
                                this.toggle_declarative_forms(*checked, cx);
                            })),
                    )
                    .child(
                        Switch::new("set-native-flag")
                            .small()
                            .checked(cfg.enable_native_webmcp_flag)
                            .label("Chromium --enable-features=WebMCPTesting")
                            .on_click(cx.listener(|this, checked, _, cx| {
                                this.toggle_native_webmcp_flag(*checked, cx);
                            })),
                    )
                    .when(restart_needed, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme.warning)
                                .child("Restart mcpbrowser to apply WebView2 engine flag."),
                        )
                    })
                    .child(
                        Button::new("btn-cdp-probe")
                            .xsmall()
                            .outline()
                            .icon(IconName::Activity)
                            .label("Probe Native WebMCP via CDP")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.run_cdp_webmcp_probe(cx);
                            })),
                    )
                    .when_some(cdp_output, |d, out| {
                        d.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.secondary.opacity(0.6))
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(out),
                        )
                    }),
            )
            // Section 2: Multi-Tab Context Policy
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.background)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.muted_foreground)
                            .child("MULTI-TAB CONTEXT POLICY"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                Button::new("policy-active-only")
                                    .xsmall()
                                    .when(
                                        self.settings.tab_exposure_policy
                                            == TabExposurePolicy::ActiveTabOnly,
                                        |b| b.primary(),
                                    )
                                    .when(
                                        self.settings.tab_exposure_policy
                                            != TabExposurePolicy::ActiveTabOnly,
                                        |b| b.outline(),
                                    )
                                    .label("Active Tab Only")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_exposure_policy(
                                            TabExposurePolicy::ActiveTabOnly,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("policy-all-tabs")
                                    .xsmall()
                                    .when(
                                        self.settings.tab_exposure_policy
                                            == TabExposurePolicy::AllTabsNamespaced,
                                        |b| b.primary(),
                                    )
                                    .when(
                                        self.settings.tab_exposure_policy
                                            != TabExposurePolicy::AllTabsNamespaced,
                                        |b| b.outline(),
                                    )
                                    .label("All Tabs (Namespaced)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_exposure_policy(
                                            TabExposurePolicy::AllTabsNamespaced,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            // Section 3: Origin Permission Memory
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.background)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.muted_foreground)
                                    .child("ORIGIN PERMISSION MEMORY"),
                            )
                            .when(!approved.is_empty() || !denied.is_empty(), |d| {
                                d.child(
                                    Button::new("btn-clear-origins")
                                        .xsmall()
                                        .ghost()
                                        .label("Clear All")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.approved_origins.clear();
                                            this.settings.denied_origins.clear();
                                            this.save_settings();
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .when(approved.is_empty() && denied.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("No saved origin rules yet."),
                        )
                    })
                    .children(approved.into_iter().map(|origin| {
                        let orig_for_rm = origin.clone();
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.success.opacity(0.12))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.success)
                                    .child(format!("ALLOW · {origin}")),
                            )
                            .child(
                                Button::new(SharedString::from(format!("rm-allow-{origin}")))
                                    .xsmall()
                                    .ghost()
                                    .label("Revoke")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.settings.approved_origins.remove(&orig_for_rm);
                                        this.save_settings();
                                        cx.notify();
                                    })),
                            )
                    }))
                    .children(denied.into_iter().map(|origin| {
                        let orig_for_rm = origin.clone();
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.danger.opacity(0.12))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(format!("BLOCK · {origin}")),
                            )
                            .child(
                                Button::new(SharedString::from(format!("rm-deny-{origin}")))
                                    .xsmall()
                                    .ghost()
                                    .label("Revoke")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.settings.denied_origins.remove(&orig_for_rm);
                                        this.save_settings();
                                        cx.notify();
                                    })),
                            )
                    })),
            )
            // Section 4: Direct OpenAI-Compatible API & Custom ACP
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.background)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.muted_foreground)
                                    .child("DIRECT LLM API & CUSTOM AGENT"),
                            )
                            .child(
                                Button::new("btn-save-profile")
                                    .xsmall()
                                    .primary()
                                    .label("Save")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_custom_profile_from_inputs(cx);
                                    })),
                            ),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Direct API Base URL"))
                    .child(Input::new(&self.direct_url_input).small())
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Direct API Model"))
                    .child(Input::new(&self.direct_model_input).small())
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Direct API Key (optional)"))
                    .child(Input::new(&self.direct_key_input).small())
                    .child(div().text_xs().text_color(theme.muted_foreground).pt_2().child("Custom ACP Command"))
                    .child(Input::new(&self.custom_cmd_input).small())
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Custom ACP Arguments"))
                    .child(Input::new(&self.custom_args_input).small())
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Custom ACP Env (KEY=VALUE)"))
                    .child(Textarea::new(&self.custom_env_input).small().h(px(54.0)))
                    .child(div().text_xs().text_color(theme.muted_foreground).child("Extra System Context"))
                    .child(Textarea::new(&self.system_ctx_input).small().h(px(58.0)))
                    .when_some(saved_notice, |d, note| {
                        d.child(div().text_xs().text_color(theme.success).child(note))
                    }),
            )
            // Section 5: Advanced — External MCP Bridge (tucked out of the chat UI!)
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.background)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.muted_foreground)
                            .child("ADVANCED · EXTERNAL AGENT BRIDGE"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Internal WebMCP→MCP adapter lets CLI/ACP agents call webpage tools. You can also attach external IDEs via this local endpoint:"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(mcp_url.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .child(
                                        Button::new("btn-copy-mcp-url")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::Copy)
                                            .label("URL")
                                            .on_click(cx.listener({
                                                let url = mcp_url.clone();
                                                move |this, _, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(url.clone()),
                                                    );
                                                    this.copied_notice =
                                                        Some("Copied endpoint URL".into());
                                                    this.set_status_toast(
                                                        "Copied MCP endpoint URL",
                                                        false,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("btn-copy-mcp-json")
                                            .xsmall()
                                            .outline()
                                            .label("JSON")
                                            .on_click(cx.listener({
                                                let snippet = mcp_json.clone();
                                                move |this, _, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(snippet.clone()),
                                                    );
                                                    this.copied_notice =
                                                        Some("Copied MCP JSON".into());
                                                    this.set_status_toast(
                                                        "Copied MCP JSON snippet",
                                                        false,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .when_some(copied_notice, |d, note| {
                        d.child(div().text_xs().text_color(theme.primary).child(note))
                    }),
            )
    }

    fn render_bookmarks_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let bookmarks = self.settings.bookmarks.clone();

        div()
            .flex()
            .items_center()
            .h(px(28.0))
            .px_3()
            .gap_1()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border)
            .overflow_hidden()
            .children(bookmarks.into_iter().enumerate().map(|(ix, bm)| {
                let url_nav = bm.url.clone();
                let url_rm = bm.url.clone();
                let label = truncate_str(&bm.title, 26);

                div()
                    .id(SharedString::from(format!("bm-chip-{ix}")))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(2.0))
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .hover(|s| s.bg(theme.secondary).text_color(theme.foreground))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate_active_to(&url_nav, window, cx);
                    }))
                    .child(
                        Icon::new(IconName::Star)
                            .size(px(11.0))
                            .text_color(theme.warning),
                    )
                    .child(label)
                    .child(
                        div()
                            .id(SharedString::from(format!("bm-rm-{ix}")))
                            .p(px(1.0))
                            .rounded_sm()
                            .hover(|s| s.bg(theme.danger.opacity(0.2)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_bookmark(&url_rm, cx);
                            }))
                            .child(Icon::new(IconName::X).size(px(10.0))),
                    )
            }))
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tab = self.active_tab();
        let origin_label = tab
            .map(|t| {
                if !t.origin.is_empty() {
                    t.origin.clone()
                } else {
                    t.url.clone()
                }
            })
            .unwrap_or_else(|| "about:blank".to_string());
        let is_https = tab.is_some_and(|t| t.url.starts_with("https://"));
        let native_active = self
            .webview_host
            .as_ref()
            .is_some_and(|h| h.native_webmcp_flag_active());
        let engine_label = if native_active {
            "Native WebMCP"
        } else {
            "JS Shim"
        };
        let is_connected = self.agent_session.is_some();
        let policy_label = match self.settings.tab_exposure_policy {
            TabExposurePolicy::ActiveTabOnly => "Active Tab",
            TabExposurePolicy::AllTabsNamespaced => "All Tabs",
        };
        let center_text = if let Some((msg, is_err)) = &self.status_toast {
            Some((msg.clone(), *is_err))
        } else {
            self.last_action_summary
                .as_ref()
                .map(|s| (s.clone(), false))
        };

        StatusBar::new()
            .left(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(if is_https {
                                    IconName::Lock
                                } else {
                                    IconName::Globe
                                })
                                .size(px(11.0))
                                .text_color(if is_https {
                                    theme.success
                                } else {
                                    theme.muted_foreground
                                }),
                            )
                            .child(truncate_str(&origin_label, 42)),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(theme.secondary)
                            .text_color(if native_active {
                                theme.success
                            } else {
                                theme.muted_foreground
                            })
                            .child(engine_label),
                    ),
            )
            .when_some(center_text, |bar, (text, is_err)| {
                bar.child(
                    div()
                        .text_color(if is_err {
                            theme.danger
                        } else {
                            theme.foreground
                        })
                        .truncate()
                        .child(text),
                )
            })
            .right(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("status-agent-pill")
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.focus_agent_chat(window, cx);
                            }))
                            .child(
                                div()
                                    .size(px(7.0))
                                    .rounded_full()
                                    .bg(if is_connected {
                                        theme.success
                                    } else {
                                        theme.muted_foreground.opacity(0.5)
                                    }),
                            )
                            .child(format!(
                                "{} · {}",
                                self.settings.selected_agent.short_label(),
                                if is_connected {
                                    self.agent_selectors
                                        .iter()
                                        .find(|s| s.role == SessionSelectorRole::Model)
                                        .or_else(|| self.agent_selectors.first())
                                        .and_then(|s| s.current_name())
                                        .unwrap_or("Ready")
                                } else {
                                    "Offline"
                                }
                            )),
                    )
                    .child(
                        div()
                            .id("status-policy-pill")
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let next = match this.settings.tab_exposure_policy {
                                    TabExposurePolicy::ActiveTabOnly => {
                                        TabExposurePolicy::AllTabsNamespaced
                                    }
                                    TabExposurePolicy::AllTabsNamespaced => {
                                        TabExposurePolicy::ActiveTabOnly
                                    }
                                };
                                this.set_exposure_policy(next, cx);
                            }))
                            .child(policy_label),
                    )
                    .child(
                        div()
                            .id("status-palette-hint")
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_command_palette(window, cx);
                            }))
                            .child(Kbd::label("Ctrl+K"))
                            .child("Commands"),
                    ),
            )
    }

    fn render_command_palette_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let app_entity = cx.entity().clone();
        let app_entity_cancel = cx.entity().clone();

        let mut action_matrix: Vec<Vec<PaletteAction>> = Vec::new();
        let mut command = Command::new(&self.command_state)
            .placeholder("Search WebMCP tools, tabs, bookmarks, agents, or actions...")
            .highlight_matches(true)
            .max_h(px(360.0));

        // Section: Active Page WebMCP Tools
        if let Some(tab) = self.active_tab() {
            if !tab.tools.is_empty() {
                let mut group = CommandGroup::new().label("WebMCP Tools (Active Tab)");
                let mut actions = Vec::new();
                for tool in &tab.tools {
                    let desc = if tool.description.is_empty() {
                        "Inspect & invoke WebMCP tool".to_string()
                    } else {
                        truncate_str(&tool.description, 48)
                    };
                    group = group.item(
                        CommandItem::new()
                            .label(format!("{} — {}", tool.name, desc))
                            .icon(IconName::Wrench)
                            .keywords([tool.name.clone(), tool.description.clone(), "tool".into()]),
                    );
                    actions.push(PaletteAction::OpenTool(tool.name.clone()));
                }
                command = command.group(group);
                action_matrix.push(actions);
            }
        }

        // Section: Open Tabs
        {
            let mut group = CommandGroup::new().label("Tabs");
            let mut actions = Vec::new();
            for tab in &self.tabs {
                let active_mark = if tab.id == self.active_tab_id {
                    " (active)"
                } else {
                    ""
                };
                group = group.item(
                    CommandItem::new()
                        .label(format!(
                            "{}{} · {} tools",
                            truncate_str(&tab.title, 36),
                            active_mark,
                            tab.tools.len()
                        ))
                        .icon(IconName::Globe)
                        .checked(tab.id == self.active_tab_id)
                        .keywords([tab.url.clone(), "tab".into()]),
                );
                actions.push(PaletteAction::SwitchTab(tab.id));
            }
            command = command.group(group);
            action_matrix.push(actions);
        }

        // Section: Bookmarks & Playground
        {
            let mut group = CommandGroup::new().label("Bookmarks & Pages");
            let mut actions = Vec::new();
            group = group.item(
                CommandItem::new()
                    .label("Open WebMCP Playground (Nordic Audio Studio)")
                    .icon(IconName::Compass)
                    .keywords(["playground", "fixture", "demo", "nordic"]),
            );
            actions.push(PaletteAction::NavigateUrl(self.playground_url.clone()));

            for bm in &self.settings.bookmarks {
                group = group.item(
                    CommandItem::new()
                        .label(format!("{} ({})", bm.title, truncate_str(&bm.url, 38)))
                        .icon(IconName::Star)
                        .keywords([bm.url.clone(), "bookmark".into()]),
                );
                actions.push(PaletteAction::NavigateUrl(bm.url.clone()));
            }
            command = command.group(group);
            action_matrix.push(actions);
        }

        // Section: Switch AI Agent
        {
            let mut group = CommandGroup::new().label("Switch AI Agent");
            let mut actions = Vec::new();
            for kind in [
                AgentKind::Antigravity,
                AgentKind::GitHubCopilot,
                AgentKind::ClaudeCode,
                AgentKind::OpenAiCodex,
                AgentKind::DirectApi,
                AgentKind::CustomAcp,
            ] {
                group = group.item(
                    CommandItem::new()
                        .label(format!("Use {}", kind.display_name()))
                        .icon(IconName::Bot)
                        .checked(self.settings.selected_agent == kind)
                        .keywords([kind.short_label(), "agent"]),
                );
                actions.push(PaletteAction::SelectAgent(kind));
            }
            command = command.group(group);
            action_matrix.push(actions);
        }

        // Section: Browser & Developer Actions
        {
            let is_dark = self.settings.dark_mode;
            let mut group = CommandGroup::new().label("Actions");
            let entries: Vec<(String, IconName, Vec<&str>, PaletteAction)> = vec![
                (
                    if is_dark {
                        "Switch to Light Theme".to_string()
                    } else {
                        "Switch to Dark Theme".to_string()
                    },
                    if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    },
                    vec!["theme", "dark", "light", "appearance"],
                    PaletteAction::ToggleTheme,
                ),
                (
                    "Focus Agent Chat (Ctrl+I)".to_string(),
                    IconName::Bot,
                    vec!["agent", "chat", "prompt"],
                    PaletteAction::FocusAgent,
                ),
                (
                    "New Agent Chat".to_string(),
                    IconName::Plus,
                    vec!["clear", "reset", "chat"],
                    PaletteAction::NewChat,
                ),
                (
                    "Focus URL Bar (Ctrl+L)".to_string(),
                    IconName::Globe,
                    vec!["url", "address", "navigate"],
                    PaletteAction::FocusUrl,
                ),
                (
                    "New Tab (Ctrl+T)".to_string(),
                    IconName::Plus,
                    vec!["tab", "open"],
                    PaletteAction::NewTab,
                ),
                (
                    "Toggle Bookmark for Current Page".to_string(),
                    IconName::Star,
                    vec!["bookmark", "star", "favorite"],
                    PaletteAction::ToggleBookmark,
                ),
                (
                    "Toggle Side Panel (Ctrl+B)".to_string(),
                    IconName::PanelRightClose,
                    vec!["sidebar", "dock", "panel"],
                    PaletteAction::ToggleDock,
                ),
                (
                    "Rescan Page WebMCP Tools".to_string(),
                    IconName::RefreshCw,
                    vec!["rescan", "refresh", "tools"],
                    PaletteAction::RescanTools,
                ),
                (
                    "Run CDP Native WebMCP Probe".to_string(),
                    IconName::Activity,
                    vec!["cdp", "probe", "diagnostics"],
                    PaletteAction::RunCdpProbe,
                ),
                (
                    "Open Edge DevTools (F12)".to_string(),
                    IconName::Code,
                    vec!["devtools", "inspect", "console"],
                    PaletteAction::OpenDevTools,
                ),
                (
                    "Export Conformance Report (Markdown)".to_string(),
                    IconName::Download,
                    vec!["export", "report", "markdown"],
                    PaletteAction::ExportMarkdown,
                ),
                (
                    "Export Conformance Report (JSON)".to_string(),
                    IconName::Download,
                    vec!["export", "report", "json"],
                    PaletteAction::ExportJson,
                ),
            ];
            let mut actions = Vec::new();
            for (label, icon, kws, act) in entries {
                group = group.item(CommandItem::new().label(label).icon(icon).keywords(kws));
                actions.push(act);
            }
            command = command.group(group);
            action_matrix.push(actions);
        }

        command = command
            .on_confirm(move |path, window, cx| {
                if let Some(action) = action_matrix
                    .get(path.section)
                    .and_then(|sec| sec.get(path.row))
                    .cloned()
                {
                    app_entity.update(cx, |this, cx| {
                        this.execute_palette_action(action, window, cx);
                    });
                }
            })
            .on_cancel(move |window, cx| {
                app_entity_cancel.update(cx, |this, cx| {
                    this.close_command_palette(window, cx);
                });
            })
            .footer(|_, _, cx| {
                let theme = cx.theme().clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Kbd::label("↑↓"))
                            .child("navigate")
                            .child(Kbd::label("Enter"))
                            .child("run"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(Kbd::label("Esc"))
                            .child("close"),
                    )
            });

        div()
            .id("command-palette-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui_kit::black().opacity(0.45))
            .flex()
            .items_start()
            .justify_center()
            .pt(px(84.0))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_command_palette(window, cx);
            }))
            .child(
                div()
                    .id("command-palette-card")
                    .w(px(580.0))
                    .max_w(px(620.0))
                    .rounded_xl()
                    .shadow_lg()
                    .bg(theme.popover)
                    .on_click(|_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(command),
            )
    }
}

impl Render for BrowserApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let webview_host = self.webview_host.clone();
        let host_error = self.host_error.clone();
        let env_ready = self.env_ready;

        let viewport_panel = div()
            .relative()
            .size_full()
            .bg(theme.background)
            .child(WebViewViewport::new(webview_host))
            .when_some(host_error, |this, err| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .child(
                            div()
                                .p_4()
                                .rounded_lg()
                                .border_1()
                                .border_color(theme.danger)
                                .bg(theme.danger.opacity(0.15))
                                .text_sm()
                                .text_color(theme.danger)
                                .child(format!("WebView2 Error: {err}")),
                        ),
                )
            })
            .when(!env_ready && self.host_error.is_none(), |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Starting Microsoft Edge WebView2..."),
                )
            });

        div()
            .key_context("Browser")
            .track_focus(&self.root_focus)
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.handle_shortcut(BrowserShortcut::CommandPalette, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusUrlBar, window, cx| {
                this.handle_shortcut(BrowserShortcut::FocusUrlBar, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.handle_shortcut(BrowserShortcut::NewTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.handle_shortcut(BrowserShortcut::CloseTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.handle_shortcut(BrowserShortcut::NextTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                this.handle_shortcut(BrowserShortcut::PrevTab, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab1, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(0), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab2, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(1), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab3, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(2), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab4, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(3), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab5, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(4), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab6, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(5), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab7, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(6), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab8, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(7), window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab9, window, cx| {
                this.handle_shortcut(BrowserShortcut::SelectTab(8), window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                this.handle_shortcut(BrowserShortcut::Back, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                this.handle_shortcut(BrowserShortcut::Forward, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ReloadPage, window, cx| {
                this.handle_shortcut(BrowserShortcut::Reload, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusAgentChat, window, cx| {
                this.handle_shortcut(BrowserShortcut::FocusAgent, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenToolsInspector, window, cx| {
                this.handle_shortcut(BrowserShortcut::OpenTools, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSideDock, window, cx| {
                this.handle_shortcut(BrowserShortcut::ToggleDock, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDevTools, window, cx| {
                this.handle_shortcut(BrowserShortcut::OpenDevTools, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EscapePressed, window, cx| {
                this.handle_escape(window, cx);
            }))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.render_title_bar(cx))
            .child(self.render_nav_bar(cx))
            .when(!self.settings.bookmarks.is_empty(), |d| {
                d.child(self.render_bookmarks_bar(cx))
            })
            .child(
                div().flex_1().w_full().overflow_hidden().child(if self.inspector_open {
                    h_resizable("main-browser-split")
                        .child(resizable_panel().child(viewport_panel))
                        .child(
                            resizable_panel()
                                .size(px(460.0))
                                .size_range(px(320.0)..px(820.0))
                                .child(self.render_inspector_panel(cx)),
                        )
                        .into_any_element()
                } else {
                    viewport_panel.into_any_element()
                }),
            )
            .child(self.render_status_bar(cx))
            .when(self.command_palette_open, |d| {
                d.child(self.render_command_palette_overlay(cx))
            })
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Strip noisy internal MCP prefixes (e.g. `mcp_mcpbrowser_filter_products` -> `filter_products`)
/// so tool cards inside the Agent Chat stay crisp and human-readable.
fn clean_tool_display_name(name: Option<&str>, title: &str) -> String {
    let raw = name.unwrap_or(title);
    for prefix in ["mcp_mcpbrowser_", "mcpbrowser__", "mcpbrowser_"] {
        if let Some(stripped) = raw.strip_prefix(prefix) {
            return stripped.to_string();
        }
    }
    raw.to_string()
}

fn extract_cdp_eval_pretty(raw_json: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_json) {
        if let Some(s) = val
            .get("result")
            .and_then(|r| r.get("value"))
            .and_then(|v| v.as_str())
        {
            return s.to_string();
        }
        return serde_json::to_string_pretty(&val).unwrap_or_else(|_| raw_json.to_string());
    }
    raw_json.to_string()
}

fn init_webview_host(
    window: &Window,
    config: BridgeConfig,
) -> (
    Option<WebViewHost>,
    Option<String>,
    Option<mpsc::UnboundedReceiver<HostEvent>>,
) {
    let raw_hwnd = match HasWindowHandle::window_handle(window) {
        Ok(handle) => match handle.as_raw() {
            RawWindowHandle::Win32(win32) => win32.hwnd.get() as *mut std::ffi::c_void,
            other => {
                return (
                    None,
                    Some(format!("Unsupported raw window handle: {other:?}")),
                    None,
                );
            }
        },
        Err(err) => {
            return (
                None,
                Some(format!("Failed to obtain Win32 HWND: {err}")),
                None,
            );
        }
    };

    let user_data_dir = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".mcpbrowser-userdata");

    match WebViewHost::new(raw_hwnd, user_data_dir, config) {
        Ok((host, rx)) => (Some(host), None, Some(rx)),
        Err(err) => (None, Some(err.to_string()), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn extract_schema_fields_handles_types_enums_and_required_order() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "maxPrice": { "type": "number", "description": "Maximum USD price" },
                "category": { "type": "string", "enum": ["all", "headphones", "speakers"] },
                "inStockOnly": { "type": "boolean", "default": true },
                "qty": { "type": "integer", "default": 1 }
            },
            "required": ["category", "qty"]
        });

        let fields = extract_schema_fields(&schema);
        assert_eq!(fields.len(), 4);
        assert!(fields[0].required);
        assert_eq!(fields[0].name, "category");
        assert!(matches!(fields[0].kind, SchemaFieldKind::Enum(ref v) if v.len() == 3));
        assert!(fields[1].required);
        assert_eq!(fields[1].name, "qty");
        assert_eq!(fields[1].kind, SchemaFieldKind::Integer);
        assert!(!fields[2].required);
        assert_eq!(fields[2].name, "inStockOnly");
        assert_eq!(fields[2].kind, SchemaFieldKind::Boolean);
        assert!(!fields[3].required);
        assert_eq!(fields[3].name, "maxPrice");
        assert_eq!(fields[3].kind, SchemaFieldKind::Number);
    }
}
