//! Keep the page's JSON separate from its text rendering until the caller is known.
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::Value;
use webmcp_protocol::{ToolContentBlock, ToolInvocationResult};

#[derive(Debug)]
pub(super) struct ToolOutput {
    pub text: String,
    structured: Option<Value>,
    png: Option<String>,
}

impl ToolOutput {
    pub fn plain(text: String) -> Self {
        Self {
            text,
            structured: None,
            png: None,
        }
    }

    pub fn screenshot(text: String, png: Option<String>) -> Self {
        Self {
            png,
            ..Self::plain(text)
        }
    }

    pub fn into_mcp(self) -> CallToolResult {
        let mut content = vec![ContentBlock::text(self.text)];
        if let Some(data) = self.png {
            content.push(ContentBlock::image(data, "image/png"));
        }
        let mut result = CallToolResult::success(content);
        result.structured_content = self.structured;
        result
    }

    pub fn page(result: ToolInvocationResult, has_schema: bool) -> Result<Self, String> {
        // The JS bridge retains the return value alongside its display blocks.
        // An explicit MCP envelope can have a summary unlike its structured data.
        let mut raw = result.raw_result;
        let mut structured = None;
        let mut failed = !result.ok;
        if let Some(Value::Object(obj)) = &mut raw {
            if obj.get("content").is_some_and(Value::is_array)
                && obj.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "content" | "structuredContent" | "isError" | "_meta" | "resultType"
                    )
                })
            {
                failed |= obj.get("isError").and_then(Value::as_bool) == Some(true);
                structured = obj.remove("structuredContent");
            } else if obj.len() == 1 && obj.get("structuredContent").is_some_and(Value::is_object) {
                structured = obj.remove("structuredContent");
            } else if has_schema {
                structured = raw.take();
            }
        }

        // The WebMCP bridge preserves image blocks as JSON. Promote only
        // Canvas's explicit PNG envelope, never ordinary JSON tool data.
        let mut content = result.content;
        let mut png = None;
        if !failed
            && result.tool_name == "canvas_capture"
            && !has_schema
            && let [
                ToolContentBlock::Text { .. },
                ToolContentBlock::Json { data },
            ] = content.as_slice()
            && data["type"] == "image"
            && data["mimeType"] == "image/png"
            && let Some(encoded) = data["data"].as_str()
        {
            if encoded.len() > 4_000_000
                || !super::base64_decode_simple(encoded)
                    .is_ok_and(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
            {
                return Err("Invalid Canvas PNG.".into());
            }
            png = Some(encoded.to_owned());
            content.pop();
        }
        let single_block = content.len() == 1;
        let text = if content.is_empty() {
            result
                .error
                .or_else(|| structured.as_ref().or(raw.as_ref()).map(pretty))
                .unwrap_or_else(|| "OK".into())
        } else {
            content
                .into_iter()
                .map(|block| match block {
                    ToolContentBlock::Text { text } => text,
                    ToolContentBlock::Json { data } => pretty(&data),
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        if failed {
            return Err(text);
        }
        // A single serialized JSON block can also be the only available value.
        // Never reinterpret ordinary text from a tool with no output schema.
        if has_schema && structured.is_none() && single_block {
            structured = serde_json::from_str(&text).ok();
        }
        if has_schema && !structured.as_ref().is_some_and(Value::is_object) {
            return Err(format!(
                "Tool '{}' declared an output schema but returned no JSON object.",
                result.tool_name
            ));
        }
        Ok(Self {
            text,
            structured,
            png,
        })
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inline_png_keeps_text_metadata_and_supports_file_only_clients() {
        let metadata = json!({"tabId":1,"path":"test.png","bytes":68});
        let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
        for include in [false, true] {
            let out = ToolOutput::screenshot(metadata.to_string(), include.then(|| data.into()));
            let wire = serde_json::to_value(out.into_mcp()).unwrap();
            assert_eq!(wire["content"][0]["text"], metadata.to_string());
            assert!(wire.get("structuredContent").is_none());
            assert_eq!(
                wire["content"].as_array().unwrap().len(),
                if include { 2 } else { 1 }
            );
            if include {
                assert_eq!(wire["content"][1]["type"], "image");
                assert_eq!(wire["content"][1]["mimeType"], "image/png");
                assert_eq!(wire["content"][1]["data"], data);
            }
        }
    }

    fn page(raw: Option<Value>, text: &str) -> ToolInvocationResult {
        ToolInvocationResult {
            call_id: "one".into(),
            tool_name: "get_parts".into(),
            ok: true,
            content: vec![ToolContentBlock::Text { text: text.into() }],
            raw_result: raw,
            error: None,
            duration_ms: 0,
        }
    }

    #[test]
    fn canvas_capture_delivers_png_without_base64_in_text() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
        let mut result = page(None, "viewport");
        result.tool_name = "canvas_capture".into();
        result.content.push(ToolContentBlock::Json {
            data: json!({"type":"image","mimeType":"image/png","data":png}),
        });
        let wire =
            serde_json::to_value(ToolOutput::page(result, false).unwrap().into_mcp()).unwrap();
        assert_eq!(wire["content"][0]["text"], "viewport");
        assert_eq!(wire["content"][1]["type"], "image");
        assert_eq!(wire["content"][1]["data"], png);
    }

    #[test]
    fn keeps_the_page_object_and_the_original_display_text() {
        let data = json!({"content":["user data"],"parts":[{"id":"bell","active":false,"time":null}],"nextOffset":0});
        let out = ToolOutput::page(page(Some(data.clone()), "One part"), true).unwrap();
        assert_eq!(out.text, "One part");
        let wire = serde_json::to_value(out.into_mcp()).unwrap();
        assert_eq!(wire["structuredContent"], data);
        assert_eq!(wire["content"][0]["text"], "One part");
    }

    #[test]
    fn explicit_structured_content_is_not_wrapped_twice() {
        let data = json!({"families":[],"total":0});
        let envelope =
            json!({"content":[{"type":"text","text":"No matches"}],"structuredContent":data});
        for has_schema in [true, false] {
            let out =
                ToolOutput::page(page(Some(envelope.clone()), "No matches"), has_schema).unwrap();
            assert_eq!(out.text, "No matches");
            assert_eq!(out.into_mcp().structured_content, Some(data.clone()));
        }
    }

    #[test]
    fn accepts_one_object_block_when_no_raw_object_is_available() {
        let data = json!({"ok":true,"nested":[1,2,null]});
        let mut res = page(None, &data.to_string());
        assert_eq!(
            ToolOutput::page(res.clone(), true).unwrap().structured,
            Some(data.clone())
        );
        res.content = vec![ToolContentBlock::Json { data: data.clone() }];
        assert_eq!(
            ToolOutput::page(res.clone(), true).unwrap().structured,
            Some(data.clone())
        );
        res.content.clear();
        res.raw_result = Some(data.clone());
        let out = ToolOutput::page(res, true).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&out.text).unwrap(), data);
        assert_eq!(out.structured, Some(data));
    }

    #[test]
    fn text_only_tools_and_builtins_keep_their_original_output() {
        let t = r#"{"literal":true}"#;
        for out in [
            ToolOutput::plain(t.into()),
            ToolOutput::page(page(Some(json!({"literal":true})), t), false).unwrap(),
        ] {
            assert_eq!(out.text, t);
            let wire = serde_json::to_value(out.into_mcp()).unwrap();
            assert!(wire.get("structuredContent").is_none());
        }
    }

    #[test]
    fn malformed_success_is_an_error_and_real_errors_keep_their_message() {
        for text in ["not JSON", "null", "[]"] {
            let err = ToolOutput::page(page(None, text), true).unwrap_err();
            assert!(err.contains("get_parts"));
        }
        let mut failure = page(None, "access revoked");
        failure.ok = false;
        assert_eq!(
            ToolOutput::page(failure, true).unwrap_err(),
            "access revoked"
        );
        let envelope = json!({"content":[{"type":"text","text":"denied"}],"isError":true});
        assert_eq!(
            ToolOutput::page(page(Some(envelope), "denied"), true).unwrap_err(),
            "denied"
        );
        let domain_error = json!({"error":"NO_PART","message":"Choose a part."});
        assert_eq!(
            ToolOutput::page(page(Some(domain_error.clone()), "Choose a part."), true)
                .unwrap()
                .structured,
            Some(domain_error)
        );
    }
}
