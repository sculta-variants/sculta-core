//! Shared MCP JSON-RPC 2.0 / stdio server, 4-tool schema token budget enforcement,
//! and standardized process exit codes.
//!
//! Conforms to `docs/00-suite-charter.md` §4.1–§4.2.
//!
//! [`serve_stdio`] requires the default-on `native` feature. Pure-memory dispatch
//! (`handle_jsonrpc_value`) and schema validation remain available on `wasm32`.

#[cfg(feature = "native")]
use std::io::{self, BufRead, Write};

use sculta_proof::base64_encode;
use serde::Serialize;
use serde_json::{Value, json};

/// Maximum allowed MCP schema token budget per exposed tool (`eval`, `inspect`, `tx`, `export`).
pub const MAX_SCHEMA_TOKENS_PER_TOOL: usize = 1000;

/// Mandatory four tool names in canonical order.
pub const REQUIRED_TOOLS: [&str; 4] = ["eval", "inspect", "tx", "export"];

/// Standardized process exit codes across all `sculta-*` binaries.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitCode {
    /// Evaluation and deterministic lints succeeded (warnings allowed).
    Success = 0,
    /// Syntax, type, evaluation, or domain kernel failure.
    EvalError = 1,
    /// CLI usage, missing input file, or filesystem I/O error.
    CliIoError = 2,
    /// Compilation succeeded, but a strict structural lint invariant failed.
    StrictLintFailure = 3,
}

impl ExitCode {
    /// Returns the numeric process exit code.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }
}

impl From<ExitCode> for std::process::ExitCode {
    fn from(value: ExitCode) -> Self {
        Self::from(value.code())
    }
}

/// JSON Schema definition for one MCP tool.
#[derive(Debug, Clone, Serialize)]
pub struct ToolDef {
    /// Tool name (one of `eval`, `inspect`, `tx`, `export`).
    pub name: &'static str,
    /// Concise tool description.
    pub description: String,
    /// JSON Schema object for tool arguments.
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

/// Estimates serialized schema token footprint conservatively (`max(bytes/3, lexical_tokens)`).
#[must_use]
pub fn estimate_schema_tokens(tools: &[ToolDef]) -> usize {
    let serialized = serde_json::to_string(tools).unwrap_or_default();
    let byte_est = serialized.len().div_ceil(3);
    let lexical_est = count_lexical_tokens(&serialized);
    byte_est.max(lexical_est)
}

fn count_lexical_tokens(s: &str) -> usize {
    let mut count = 0_usize;
    let mut in_word = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if !in_word {
                count += 1;
                in_word = true;
            }
        } else {
            in_word = false;
            if !ch.is_whitespace() {
                count += 1;
            }
        }
    }
    count
}

/// Validates that `tools` contains exactly `["eval", "inspect", "tx", "export"]`
/// and fits within `max_total_tokens`, returning the estimated token count.
pub fn validate_tool_suite(tools: &[ToolDef], max_total_tokens: usize) -> Result<usize, String> {
    if tools.len() != REQUIRED_TOOLS.len() {
        return Err(format!(
            "expected exactly {} tools ({REQUIRED_TOOLS:?}), got {}",
            REQUIRED_TOOLS.len(),
            tools.len()
        ));
    }
    for (tool, expected) in tools.iter().zip(REQUIRED_TOOLS.iter()) {
        if tool.name != *expected {
            return Err(format!(
                "expected tool `{expected}` at this position, got `{}`",
                tool.name
            ));
        }
    }

    let tokens = estimate_schema_tokens(tools);
    if tokens > max_total_tokens {
        return Err(format!(
            "MCP tool suite schema uses ~{tokens} tokens, exceeding budget of {max_total_tokens}"
        ));
    }
    Ok(tokens)
}

/// Result returned by a backend tool invocation.
#[derive(Debug, Clone)]
pub struct ToolCallResult {
    /// Whether the tool call represents an error.
    pub is_error: bool,
    /// Primary text/JSON payload returned to the client.
    pub text: String,
    /// Optional inline PNG images attached to the MCP response.
    pub png_blocks: Vec<Vec<u8>>,
}

impl ToolCallResult {
    /// Constructs a successful text-only result.
    #[must_use]
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            is_error: false,
            text: text.into(),
            png_blocks: Vec::new(),
        }
    }

    /// Constructs a successful result with inline PNG image attachments.
    #[must_use]
    pub fn ok_with_pngs(text: impl Into<String>, png_blocks: Vec<Vec<u8>>) -> Self {
        Self {
            is_error: false,
            text: text.into(),
            png_blocks,
        }
    }

    /// Constructs an error result.
    #[must_use]
    pub fn err(text: impl Into<String>) -> Self {
        Self {
            is_error: true,
            text: text.into(),
            png_blocks: Vec::new(),
        }
    }
}

/// Domain backend driven by the generic JSON-RPC 2.0 stdio MCP server.
pub trait McpBackend {
    /// Server name reported during MCP `initialize`.
    fn server_name(&self) -> &str;
    /// Server version reported during MCP `initialize`.
    fn server_version(&self) -> &str;
    /// Returns the 4 exposed tools (`eval`, `inspect`, `tx`, `export`).
    fn tools(&self) -> Vec<ToolDef>;
    /// Executes a named tool call with parsed JSON arguments.
    fn call_tool(&mut self, name: &str, args: Value) -> ToolCallResult;
}

/// Dispatches a JSON-RPC 2.0 request or batch against `backend`.
///
/// Returns `None` for a notification or a batch containing only notifications.
pub fn handle_jsonrpc_value<B: McpBackend>(backend: &mut B, req: Value) -> Option<Value> {
    let Value::Array(requests) = req else {
        return handle_jsonrpc_request(backend, req);
    };
    if requests.is_empty() {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "invalid request: empty batch",
        ));
    }

    let responses: Vec<_> = requests
        .into_iter()
        .filter_map(|request| handle_jsonrpc_request(backend, request))
        .collect();
    (!responses.is_empty()).then_some(Value::Array(responses))
}

fn handle_jsonrpc_request<B: McpBackend>(backend: &mut B, req: Value) -> Option<Value> {
    let Value::Object(req) = req else {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "invalid request: expected JSON-RPC request object",
        ));
    };
    let id = req.get("id");
    if id.is_some_and(|id| !matches!(id, Value::String(_) | Value::Number(_) | Value::Null)) {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "invalid request: id must be string, number, or null",
        ));
    }
    let Some(method) = req.get("method").and_then(Value::as_str) else {
        return Some(jsonrpc_error(
            id.cloned().unwrap_or(Value::Null),
            -32600,
            "invalid request: missing or non-string method",
        ));
    };

    if method == "notifications/initialized" {
        return None;
    }

    let req_id = id?.clone();
    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": backend.server_name(),
                    "version": backend.server_version(),
                }
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": { "tools": backend.tools() }
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(jsonrpc_error(req_id, -32602, "missing tool name"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let outcome = backend.call_tool(name, args);

            let mut content = vec![json!({
                "type": "text",
                "text": outcome.text,
            })];
            for png in &outcome.png_blocks {
                content.push(json!({
                    "type": "image",
                    "data": base64_encode(png),
                    "mimeType": "image/png",
                }));
            }

            Some(json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "content": content,
                    "isError": outcome.is_error,
                }
            }))
        }
        other => Some(jsonrpc_error(
            req_id,
            -32601,
            &format!("method not found: {other}"),
        )),
    }
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

/// Runs a newline-delimited JSON-RPC 2.0 MCP server over stdin/stdout.
///
/// Requires the `native` feature.
#[cfg(feature = "native")]
pub fn serve_stdio<B: McpBackend>(backend: &mut B) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => handle_jsonrpc_value(backend, req),
            Err(err) => Some(jsonrpc_error(
                Value::Null,
                -32700,
                &format!("parse error: {err}"),
            )),
        };

        if let Some(resp) = response {
            serde_json::to_writer(&mut out, &resp).map_err(io::Error::other)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        ExitCode, MAX_SCHEMA_TOKENS_PER_TOOL, McpBackend, ToolCallResult, ToolDef,
        handle_jsonrpc_value, validate_tool_suite,
    };

    struct DummyBackend;

    impl McpBackend for DummyBackend {
        fn server_name(&self) -> &str {
            "dummy"
        }

        fn server_version(&self) -> &str {
            "0.1.0"
        }

        fn tools(&self) -> Vec<ToolDef> {
            ["eval", "inspect", "tx", "export"]
                .into_iter()
                .map(|name| ToolDef {
                    name,
                    description: format!("{name} tool"),
                    input_schema: json!({ "type": "object", "properties": {} }),
                })
                .collect()
        }

        fn call_tool(&mut self, name: &str, _args: Value) -> ToolCallResult {
            if name == "eval" {
                ToolCallResult::ok_with_pngs("{\"ok\":true}", vec![vec![1, 2, 3]])
            } else {
                ToolCallResult::err("unsupported")
            }
        }
    }

    struct NoCallsBackend;

    impl McpBackend for NoCallsBackend {
        fn server_name(&self) -> &str {
            panic!("unexpected server_name call");
        }

        fn server_version(&self) -> &str {
            panic!("unexpected server_version call");
        }

        fn tools(&self) -> Vec<ToolDef> {
            panic!("unexpected tools call");
        }

        fn call_tool(&mut self, name: &str, _args: Value) -> ToolCallResult {
            panic!("unexpected tool call: {name}");
        }
    }

    #[test]
    fn exit_codes_match_charter() {
        assert_eq!(ExitCode::Success.code(), 0);
        assert_eq!(ExitCode::EvalError.code(), 1);
        assert_eq!(ExitCode::CliIoError.code(), 2);
        assert_eq!(ExitCode::StrictLintFailure.code(), 3);
        assert_eq!(MAX_SCHEMA_TOKENS_PER_TOOL, 1000);
    }

    #[test]
    fn validate_tool_suite_enforces_count_names_and_budget() {
        let backend = DummyBackend;
        let tools = backend.tools();
        let tokens = validate_tool_suite(&tools, 950).unwrap();
        assert!(tokens > 0 && tokens <= 950);

        let mut extra = tools.clone();
        extra.push(ToolDef {
            name: "extra",
            description: String::from("forbidden"),
            input_schema: json!({}),
        });
        assert!(validate_tool_suite(&extra, 950).is_err());

        assert!(validate_tool_suite(&tools, 5).is_err());
    }

    #[test]
    fn jsonrpc_rejects_non_request_values() {
        let expected = json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": {
                "code": -32600,
                "message": "invalid request: expected JSON-RPC request object"
            }
        });
        for request in [json!(5), json!(null), json!("str"), json!(true)] {
            let response = handle_jsonrpc_value(&mut DummyBackend, request.clone());
            assert_eq!(response.as_ref(), Some(&expected), "request: {request}");
        }
    }

    #[test]
    fn jsonrpc_rejects_an_empty_batch() {
        assert_eq!(
            handle_jsonrpc_value(&mut DummyBackend, json!([])),
            Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32600, "message": "invalid request: empty batch" }
            }))
        );
    }

    #[test]
    fn jsonrpc_rejects_missing_or_non_string_methods_and_preserves_valid_ids() {
        for (request, expected_id) in [
            (json!({}), Value::Null),
            (json!({ "jsonrpc": "2.0", "id": 1 }), json!(1)),
            (
                json!({ "jsonrpc": "2.0", "id": 1, "method": 123 }),
                json!(1),
            ),
            (json!({ "id": "req", "method": null }), json!("req")),
            (json!({ "id": null }), Value::Null),
            (json!({ "method": 123 }), Value::Null),
        ] {
            assert_eq!(
                handle_jsonrpc_value(&mut DummyBackend, request.clone()),
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": expected_id,
                    "error": {
                        "code": -32600,
                        "message": "invalid request: missing or non-string method"
                    }
                })),
                "request: {request}"
            );
        }
    }

    #[test]
    fn jsonrpc_rejects_invalid_ids_before_dispatch() {
        let expected = json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": {
                "code": -32600,
                "message": "invalid request: id must be string, number, or null"
            }
        });
        let mut backend = NoCallsBackend;
        let mut batch = Vec::new();
        for id in [json!(true), json!(false), json!({}), json!([])] {
            for mut request in [
                json!({ "jsonrpc": "2.0", "method": "ping" }),
                json!({
                    "jsonrpc": "2.0",
                    "method": "tools/call",
                    "params": { "name": "inspect" }
                }),
                json!({ "jsonrpc": "2.0" }),
            ] {
                request["id"] = id.clone();
                assert_eq!(
                    handle_jsonrpc_value(&mut backend, request.clone()).as_ref(),
                    Some(&expected),
                    "request: {request}"
                );
                batch.push(request);
            }
        }
        let expected_batch = vec![expected; batch.len()];
        assert_eq!(
            handle_jsonrpc_value(&mut backend, Value::Array(batch)),
            Some(Value::Array(expected_batch))
        );
    }

    #[test]
    fn jsonrpc_echoes_valid_ids() {
        for id in [Value::Null, json!(42), json!(1.25), json!("req")] {
            assert_eq!(
                handle_jsonrpc_value(
                    &mut NoCallsBackend,
                    json!({ "jsonrpc": "2.0", "id": id, "method": "ping" })
                ),
                Some(json!({ "jsonrpc": "2.0", "id": id, "result": {} }))
            );
        }
    }

    #[test]
    fn jsonrpc_batch_returns_only_responses_in_request_order() {
        let batch = json!([
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            5,
            { "jsonrpc": "2.0", "method": "notifications/initialized" }
        ]);
        assert_eq!(
            handle_jsonrpc_value(&mut DummyBackend, batch),
            Some(json!([
                { "jsonrpc": "2.0", "id": 1, "result": {} },
                {
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {
                        "code": -32600,
                        "message": "invalid request: expected JSON-RPC request object"
                    }
                }
            ]))
        );
    }

    #[test]
    fn jsonrpc_rejects_nested_batches() {
        for batch in [
            json!([[]]),
            json!([[{ "jsonrpc": "2.0", "id": 1, "method": "ping" }]]),
        ] {
            assert_eq!(
                handle_jsonrpc_value(&mut DummyBackend, batch),
                Some(json!([{
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {
                        "code": -32600,
                        "message": "invalid request: expected JSON-RPC request object"
                    }
                }]))
            );
        }
    }

    #[test]
    fn jsonrpc_notifications_produce_no_response() {
        let notifications = [
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "method": "ping" }),
        ];
        for notification in &notifications {
            assert_eq!(
                handle_jsonrpc_value(&mut NoCallsBackend, notification.clone()),
                None
            );
        }
        assert_eq!(
            handle_jsonrpc_value(&mut NoCallsBackend, json!(notifications)),
            None
        );
    }

    #[test]
    fn jsonrpc_handles_initialize_list_and_inline_png_call() {
        let mut backend = DummyBackend;

        let init = handle_jsonrpc_value(
            &mut backend,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
        )
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");

        assert!(
            handle_jsonrpc_value(
                &mut backend,
                json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            )
            .is_none()
        );

        let list = handle_jsonrpc_value(
            &mut backend,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);

        let call = handle_jsonrpc_value(
            &mut backend,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "eval", "arguments": {} }
            }),
        )
        .unwrap();
        assert_eq!(call["result"]["isError"], false);
        let content = call["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/png");
        assert_eq!(content[1]["data"], "AQID");
    }
}
