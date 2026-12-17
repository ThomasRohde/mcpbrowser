use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Unique identifier for a browser tab within a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

impl std::fmt::Display for TabId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "tab-{}", self.0)
    }
}

/// How a WebMCP tool was discovered on the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolSource {
    /// Registered via `document.modelContext.registerTool(...)`.
    ImperativeDocument,
    /// Registered via legacy `navigator.modelContext.registerTool(...)` or `provideContext(...)`.
    ImperativeNavigatorLegacy,
    /// Discovered from a declarative `<form toolname="...">` element.
    DeclarativeForm,
    /// Discovered from Chromium's native WebMCP engine via CDP.
    NativeCdp,
    /// AI-synthesized custom site tool cached per origin and executed via CSP-proof CDP.
    CustomCached,
}

impl ToolSource {
    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::ImperativeDocument => "document.modelContext",
            Self::ImperativeNavigatorLegacy => "navigator (legacy)",
            Self::DeclarativeForm => "<form> declarative",
            Self::NativeCdp => "native CDP",
            Self::CustomCached => "Custom (AI)",
        }
    }

    pub fn is_custom(&self) -> bool {
        matches!(self, Self::CustomCached)
    }
}

/// Authoring payload for an AI-synthesized custom WebMCP tool cached per site origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomToolSpec {
    pub name: String,
    pub description: String,
    #[serde(default = "default_object_schema")]
    pub input_schema: Value,
    #[serde(default)]
    pub annotations: ToolAnnotations,
    /// Async JavaScript function body receiving `(args)` and returning a JSON-serializable result.
    pub code: String,
}

impl CustomToolSpec {
    pub fn to_descriptor(&self, origin: &str) -> ToolDescriptor {
        ToolDescriptor {
            name: self.name.clone(),
            description: self.description.clone(),
            input_schema: self.input_schema.clone(),
            output_schema: None,
            annotations: self.annotations.clone(),
            source: ToolSource::CustomCached,
            auto_submit: false,
            origin: origin.to_string(),
        }
    }
}

/// Standard WebMCP / MCP tool annotations.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// Metadata for a single WebMCP tool exposed by a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    #[serde(default = "default_object_schema")]
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    #[serde(default)]
    pub annotations: ToolAnnotations,
    pub source: ToolSource,
    /// True if this is a declarative form with the `toolautosubmit` attribute.
    #[serde(default)]
    pub auto_submit: bool,
    /// Page origin (`https://example.com` or `http://127.0.0.1:PORT`) where the tool lives.
    #[serde(default)]
    pub origin: String,
}

fn default_object_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {}
    })
}

impl ToolDescriptor {
    pub fn is_read_only(&self) -> bool {
        self.annotations.read_only_hint.unwrap_or(false)
    }

    /// Seed the manual runner with required arguments and declared defaults.
    /// Optional values like zero, an empty array or false can change a call's meaning.
    pub fn sample_arguments(&self) -> Value {
        let mut map = serde_json::Map::new();
        let required = self.input_schema["required"].as_array();
        if let Some(props) = self
            .input_schema
            .get("properties")
            .and_then(|p| p.as_object())
        {
            for (key, prop) in props {
                let sample = if let Some(default_val) = prop.get("default") {
                    default_val.clone()
                } else if !required.is_some_and(|keys| keys.iter().any(|k| k.as_str() == Some(key)))
                {
                    continue;
                } else if let Some(enum_vals) = prop.get("enum").and_then(|e| e.as_array()) {
                    enum_vals
                        .first()
                        .cloned()
                        .unwrap_or(Value::String(String::new()))
                } else {
                    match prop.get("type").and_then(|t| t.as_str()) {
                        Some("number") | Some("integer") => serde_json::json!(0),
                        Some("boolean") => Value::Bool(false),
                        Some("array") => Value::Array(Vec::new()),
                        Some("object") => Value::Object(serde_json::Map::new()),
                        Some("null") => Value::Null,
                        None if prop.get("items").is_some() => Value::Array(Vec::new()),
                        None if prop.get("properties").is_some() => {
                            Value::Object(serde_json::Map::new())
                        }
                        _ => Value::String(String::new()),
                    }
                };
                map.insert(key.clone(), sample);
            }
        }
        Value::Object(map)
    }
}

/// Configuration controlling how the injected WebMCP runtime behaves in WebView2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeConfig {
    /// Expose `navigator.modelContext` legacy alias (`provideContext`, `clearContext`, `unregisterTool`).
    pub enable_legacy_navigator_compat: bool,
    /// Scan DOM for declarative `<form toolname="...">` elements.
    pub enable_declarative_forms: bool,
    /// Pass `--enable-features=WebMCPTesting` to WebView2 on environment creation.
    pub enable_native_webmcp_flag: bool,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            enable_legacy_navigator_compat: true,
            enable_declarative_forms: true,
            enable_native_webmcp_flag: false,
        }
    }
}

/// Content item returned by a WebMCP tool execution (aligned with MCP ToolResult content).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToolContentBlock {
    Text {
        text: String,
    },
    Json {
        data: Value,
    },
}

/// Result of executing a WebMCP tool in the browser page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInvocationResult {
    pub call_id: String,
    pub tool_name: String,
    pub ok: bool,
    #[serde(default)]
    pub content: Vec<ToolContentBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// Messages sent FROM the injected page JS bridge TO the Rust host via `window.chrome.webview.postMessage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BridgeToHostMessage {
    /// Bridge initialized on a new document.
    BridgeReady {
        url: String,
        origin: String,
        native_document_model_context: bool,
        native_navigator_model_context: bool,
    },
    /// Full snapshot of currently registered tools in the document.
    ToolsSnapshot {
        url: String,
        origin: String,
        /// Advisory only. A matching control grants no authority.
        #[serde(default)]
        has_site_tools_control: bool,
        tools: Vec<ToolDescriptor>,
    },
    /// Tool execution finished (success or error).
    InvocationResult(ToolInvocationResult),
    /// A tool called `client.requestUserInteraction(...)` and is paused awaiting human interaction.
    UserInteractionRequested {
        call_id: String,
        tool_name: String,
        message: Option<String>,
    },
    /// The `client.requestUserInteraction(...)` callback resolved or rejected.
    UserInteractionCompleted {
        call_id: String,
        tool_name: String,
    },
    /// Diagnostic / lifecycle telemetry event from the bridge.
    Trace {
        kind: TraceKind,
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<Value>,
    },
    /// Request from a built-in mcpbrowser page (for example the Favorites page) to the host.
    /// The host checks the sending document's URL and ignores requests from other pages.
    InternalRequest {
        request_id: String,
        op: String,
        #[serde(default)]
        args: Value,
    },
}

/// Messages sent FROM the Rust host TO the injected page JS bridge via `PostWebMessageAsJson`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum HostToBridgeMessage {
    /// Invoke a registered tool by name with JSON arguments.
    InvokeTool {
        call_id: String,
        tool_name: String,
        arguments: Value,
    },
    /// Abort an in-flight tool execution via its `AbortSignal`.
    CancelInvocation { call_id: String },
    /// Ask the bridge to rescan declarative forms and re-emit a `ToolsSnapshot`.
    RefreshTools,
    /// Update bridge compatibility flags dynamically on the current document.
    UpdateConfig {
        enable_legacy_navigator_compat: bool,
        enable_declarative_forms: bool,
    },
    /// Scroll to and briefly highlight a declarative `<form toolname>` in the page.
    HighlightTool { tool_name: String },
    /// Reply to an `InternalRequest` from a built-in mcpbrowser page.
    InternalResponse {
        request_id: String,
        ok: bool,
        #[serde(default)]
        result: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Push notification to a built-in mcpbrowser page (for example `favoritesChanged`).
    InternalEvent {
        name: String,
        #[serde(default)]
        data: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TraceKind {
    BridgeInit,
    ToolRegistered,
    ToolUnregistered,
    DeclarativeScan,
    WaitForTools,
    InvocationStart,
    InvocationResult,
    UserInteraction,
    Navigation,
    Error,
}

impl TraceKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::BridgeInit => "BRIDGE",
            Self::ToolRegistered => "REGISTER",
            Self::ToolUnregistered => "UNREGISTER",
            Self::DeclarativeScan => "FORM",
            Self::WaitForTools => "WAIT",
            Self::InvocationStart => "CALL",
            Self::InvocationResult => "RESULT",
            Self::UserInteraction => "HITL",
            Self::Navigation => "NAV",
            Self::Error => "ERROR",
        }
    }
}

/// Timestamped entry displayed in the Protocol Trace inspector panel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEvent {
    pub id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub tab_id: TabId,
    pub kind: TraceKind,
    pub summary: String,
    pub detail: Option<Value>,
}

impl TraceEvent {
    pub fn new(
        tab_id: TabId,
        kind: TraceKind,
        summary: impl Into<String>,
        detail: Option<Value>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            tab_id,
            kind,
            summary: summary.into(),
            detail,
        }
    }
}

/// SameSite attribute for a browser cookie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CookieSameSite {
    None,
    #[default]
    Lax,
    Strict,
}

/// Canonical browser cookie descriptor used by Edge import, companion extension handoff,
/// and WebView2 `ICoreWebView2CookieManager` injection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieSpec {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    /// Unix timestamp in seconds (fractional allowed), or `None` for a session cookie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_unix: Option<f64>,
    #[serde(default)]
    pub is_http_only: bool,
    #[serde(default)]
    pub is_secure: bool,
    #[serde(default)]
    pub same_site: CookieSameSite,
}

fn default_cookie_path() -> String {
    "/".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_request_and_response_use_camel_case_wire_names() {
        let raw = r#"{"type":"internalRequest","requestId":"r1","op":"favorites.list","args":{"folder":"Dev"}}"#;
        let msg: BridgeToHostMessage = serde_json::from_str(raw).unwrap();
        assert_eq!(
            msg,
            BridgeToHostMessage::InternalRequest {
                request_id: "r1".into(),
                op: "favorites.list".into(),
                args: serde_json::json!({"folder": "Dev"}),
            }
        );
        let reply = HostToBridgeMessage::InternalResponse {
            request_id: "r1".into(),
            ok: false,
            result: Value::Null,
            error: Some("nope".into()),
        };
        let json = serde_json::to_value(&reply).unwrap();
        assert_eq!(json["type"], "internalResponse");
        assert_eq!(json["requestId"], "r1");
        assert_eq!(json["error"], "nope");
    }

    #[test]
    fn roundtrip_bridge_to_host_snapshot() {
        let msg = BridgeToHostMessage::ToolsSnapshot {
            has_site_tools_control: true,
            url: "http://127.0.0.1:4567/".into(),
            origin: "http://127.0.0.1:4567".into(),
            tools: vec![ToolDescriptor {
                name: "search_flights".into(),
                description: "Search flights".into(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "origin": { "type": "string", "default": "CPH" },
                        "passengers": { "type": "integer" },
                        "directOnly": { "type": "boolean" }
                    },
                    "required": ["origin"]
                }),
                output_schema: None,
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    ..Default::default()
                },
                source: ToolSource::DeclarativeForm,
                auto_submit: true,
                origin: "http://127.0.0.1:4567".into(),
            }],
        };

        let json = serde_json::to_string(&msg).expect("serialize");
        let parsed: BridgeToHostMessage = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, msg);
    }

    #[test]
    fn sample_arguments_populates_schema_defaults() {
        let tool = ToolDescriptor {
            name: "filter_products".into(),
            description: "Filter catalog".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "category": { "type": "string", "enum": ["audio", "displays"] },
                    "maxPrice": { "type": "number", "default": 499 },
                    "inStockOnly": { "type": "boolean" },
                    "ids": { "type": "array" },
                    "offset": { "type": "integer" },
                    "preview": { "type": "boolean" },
                    "details": { "type": "object" },
                    "ranges": { "type": "array", "default": [[1,2]] },
                    "sort": { "enum": ["name", "price"] }
                },
                "required": ["category", "inStockOnly", "ids"]
            }),
            output_schema: None,
            annotations: ToolAnnotations::default(),
            source: ToolSource::ImperativeDocument,
            auto_submit: false,
            origin: "http://127.0.0.1:4567".into(),
        };

        let sample = tool.sample_arguments();
        assert_eq!(
            sample,
            serde_json::json!({
                "category":"audio", "maxPrice":499, "inStockOnly":false, "ids":[], "ranges":[[1,2]]
            })
        );
    }

    #[test]
    fn roundtrip_host_to_bridge_invoke() {
        let msg = HostToBridgeMessage::InvokeTool {
            call_id: "call-123".into(),
            tool_name: "add_to_cart".into(),
            arguments: serde_json::json!({ "sku": "SKU-42", "qty": 2 }),
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"callId\""), "expected camelCase callId in {json}");
        assert!(json.contains("\"toolName\""), "expected camelCase toolName in {json}");
        let parsed: HostToBridgeMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, msg);

        let hi = HostToBridgeMessage::HighlightTool {
            tool_name: "search_support_tickets".into(),
        };
        let hi_json = serde_json::to_string(&hi).unwrap();
        assert!(hi_json.contains("\"highlightTool\""));
        assert!(hi_json.contains("\"toolName\""));
        let hi_parsed: HostToBridgeMessage = serde_json::from_str(&hi_json).unwrap();
        assert_eq!(hi_parsed, hi);
    }
}
