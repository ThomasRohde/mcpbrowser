use webmcp_protocol::BridgeConfig;

/// Raw JavaScript runtime injected at document creation in WebView2.
pub const BRIDGE_JS: &str = include_str!("bridge.js");

/// Bundled HTML playground for testing imperative, declarative, HITL, and legacy WebMCP APIs.
pub const PLAYGROUND_HTML: &str = include_str!("../../../fixtures/playground/index.html");

/// Build the full bootstrap script including initial `BridgeConfig`.
pub fn build_init_script(config: &BridgeConfig) -> String {
    let config_json = serde_json::to_string(config).unwrap_or_else(|_| "{}".to_string());
    format!(
        "window.__MCPBROWSER_INITIAL_CONFIG__ = {config_json};\n{BRIDGE_JS}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_script_embeds_config_and_bridge() {
        let script = build_init_script(&BridgeConfig::default());
        assert!(script.contains("__MCPBROWSER_INITIAL_CONFIG__"));
        assert!(script.contains("document.modelContext") || script.contains("modelContext"));
        assert!(PLAYGROUND_HTML.contains("toolname="));
        assert!(PLAYGROUND_HTML.contains("registerTool"));
    }
}
