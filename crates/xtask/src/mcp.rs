//! Zero-dependency stdio MCP (Model Context Protocol, JSON-RPC 2.0) server (`cargo factory mcp`).
//!
//! Exposes 7 structured Software Factory tools directly to any MCP-capable harness (Pi, Codex,
//! Claude Code, OpenHands, DeepSeek Harness) without spawning extra containers.

use crate::compiler::{self, GenerateOptions};
use crate::context::{self, ContextRequest};
use crate::spec;
use crate::tx;
use crate::verify;
use anyhow::Result;
use chrono::Utc;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// Run the newline-delimited JSON-RPC 2.0 MCP server on stdin/stdout.
pub fn run_stdio_server(root: &Path) -> Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let raw = line?;
        if raw.trim().is_empty() {
            continue;
        }
        if let Some(resp) = handle_jsonrpc_message(root, &raw) {
            writeln!(stdout, "{}", serde_json::to_string(&resp)?)?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Process a single JSON-RPC 2.0 frame and return an optional response payload.
///
/// Returns `None` for notifications (requests without an `id` or `notifications/*`).
#[must_use]
pub fn handle_jsonrpc_message(root: &Path, raw: &str) -> Option<Value> {
    let req: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("parse error: {e}") }
            }));
        }
    };

    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let id = req.get("id").cloned();

    // Notifications carry no `id` or start with `notifications/`.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let resp_id = id.unwrap_or(Value::Null);
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "rust-software-factory",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        })),
        "ping" => Some(json!({ "jsonrpc": "2.0", "id": resp_id, "result": {} })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": { "tools": tool_definitions() }
        })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (text, is_error) = dispatch_tool(root, name, &args);
            Some(json!({
                "jsonrpc": "2.0",
                "id": resp_id,
                "result": {
                    "content": [{ "type": "text", "text": text }],
                    "isError": is_error
                }
            }))
        }
        other => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "error": {
                "code": -32601,
                "message": format!("method not found: {other}")
            }
        })),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "factory_context",
            "description": "Assemble a token-budgeted AST v2 context bundle with matching micro-card, exemplar, and ranked pitfalls.",
            "inputSchema": {
                "type": "object",
                "required": ["task"],
                "properties": {
                    "task": { "type": "string" },
                    "focus": { "type": "string" },
                    "budget": { "type": "integer", "default": 4000 }
                }
            }
        },
        {
            "name": "factory_verify",
            "description": "Run repository quality gates and return compact JSON with error_fingerprint and repair_hints.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fast": { "type": "boolean", "default": true },
                    "max_errors": { "type": "integer", "default": 10 }
                }
            }
        },
        {
            "name": "factory_validate_spec",
            "description": "Validate declarative FeatureSpec YAML/JSON files against specs/schema.json.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "spec": { "type": "string" },
                    "all": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "factory_generate",
            "description": "Compile a FeatureSpec into migration, DB repo, API routes, jobs, and UI (dry-run unless apply=true).",
            "inputSchema": {
                "type": "object",
                "required": ["spec"],
                "properties": {
                    "spec": { "type": "string" },
                    "apply": { "type": "boolean", "default": false },
                    "only": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_doctor",
            "description": "Check .env, .env.example, contracts, and required workspace files.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "factory_pitfall_record",
            "description": "Append a solved error card to docs/context/PITFALLS_LEDGER.md.",
            "inputSchema": {
                "type": "object",
                "required": ["symptom", "cause", "fix"],
                "properties": {
                    "symptom": { "type": "string" },
                    "cause": { "type": "string" },
                    "fix": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_tx_status",
            "description": "List active Git worktree transactions under .factory-tx/.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

fn dispatch_tool(root: &Path, name: &str, args: &Value) -> (String, bool) {
    match name {
        "factory_context" => {
            let task = args.get("task").and_then(Value::as_str).unwrap_or("");
            let focus = args.get("focus").and_then(Value::as_str);
            let budget = args
                .get("budget")
                .and_then(Value::as_u64)
                .map_or(4000, |v| usize::try_from(v).unwrap_or(4000));
            match context::build_context(
                root,
                &ContextRequest {
                    task,
                    focus,
                    budget_tokens: budget,
                    include_exemplars: true,
                },
            ) {
                Ok(bundle) => (bundle.to_markdown(), false),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_verify" => {
            let fast = args.get("fast").and_then(Value::as_bool).unwrap_or(true);
            let max_errors = args
                .get("max_errors")
                .and_then(Value::as_u64)
                .map_or(10, |v| usize::try_from(v).unwrap_or(10));
            let report = verify::run_verify(root, max_errors, fast, false);
            let text = serde_json::to_string_pretty(&report).unwrap_or_default();
            (text, !report.all_ok)
        }
        "factory_validate_spec" => {
            let spec_arg = args.get("spec").and_then(Value::as_str);
            let targets: Vec<PathBuf> = if let Some(rel) = spec_arg {
                vec![root.join(rel)]
            } else {
                compiler::discover_spec_files(root)
            };
            let mut results = Vec::new();
            let mut any_err = false;
            for p in targets {
                let label = p.strip_prefix(root).unwrap_or(&p).display().to_string();
                match spec::parse_spec_file(&p).and_then(|s| spec::validate_spec(&s)) {
                    Ok(warnings) => {
                        results.push(json!({ "file": label, "ok": true, "warnings": warnings }));
                    }
                    Err(e) => {
                        any_err = true;
                        results.push(json!({ "file": label, "ok": false, "error": e.to_string() }));
                    }
                }
            }
            (
                serde_json::to_string_pretty(&results).unwrap_or_default(),
                any_err,
            )
        }
        "factory_generate" => {
            let Some(rel) = args.get("spec").and_then(Value::as_str) else {
                return ("missing required argument: spec".to_string(), true);
            };
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let only = args.get("only").and_then(Value::as_str).map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect::<BTreeSet<_>>()
            });
            let path = root.join(rel);
            let result = spec::parse_spec_file(&path).and_then(|parsed| {
                spec::validate_spec(&parsed)?;
                compiler::compile_entity_spec(
                    root,
                    &parsed,
                    &GenerateOptions {
                        dry_run: !apply,
                        only,
                    },
                )
            });
            match result {
                Ok(lines) => (lines.join("\n"), false),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_doctor" => {
            let report = json!({
                "env_example_exists": root.join(".env.example").exists(),
                "env_exists": root.join(".env").exists(),
                "specs_schema_exists": root.join("specs/schema.json").exists(),
                "openapi_contracts_present": root.join("contracts/openapi/api-gateway.json").exists(),
                "generated_ts_present": root.join("ui/src/generated/api-gateway.d.ts").exists(),
                "open_transactions": tx::tx_status(root).map(|v| v.len()).unwrap_or(0)
            });
            (
                serde_json::to_string_pretty(&report).unwrap_or_default(),
                false,
            )
        }
        "factory_pitfall_record" => {
            let symptom = args.get("symptom").and_then(Value::as_str).unwrap_or("");
            let cause = args.get("cause").and_then(Value::as_str).unwrap_or("");
            let fix = args.get("fix").and_then(Value::as_str).unwrap_or("");
            if symptom.trim().is_empty() || cause.trim().is_empty() || fix.trim().is_empty() {
                return (
                    "symptom, cause, and fix must be non-empty".to_string(),
                    true,
                );
            }
            let path = root.join("docs/context/PITFALLS_LEDGER.md");
            let mut existing = fs::read_to_string(&path).unwrap_or_default();
            let date = Utc::now().format("%Y-%m-%d");
            existing.push_str(&format!("| {date} | {symptom} | {cause} | {fix} |\n"));
            match fs::write(&path, existing) {
                Ok(()) => (format!("Recorded pitfall in {}", path.display()), false),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_tx_status" => match tx::tx_status(root) {
            Ok(list) => (
                serde_json::to_string_pretty(&list).unwrap_or_default(),
                false,
            ),
            Err(e) => (e.to_string(), true),
        },
        other => (format!("unknown tool: {other}"), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn initialize_and_notification_follow_mcp_protocol() {
        let root = workspace_root();
        let init = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .expect("init response");
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(
            init["result"]["serverInfo"]["name"],
            "rust-software-factory"
        );

        assert!(
            handle_jsonrpc_message(
                &root,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .is_none()
        );
    }

    #[test]
    fn tools_list_exposes_all_seven_tools() {
        let root = workspace_root();
        let resp = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .expect("list response");
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 7);
    }

    #[test]
    fn tools_call_validates_specs_and_handles_unknown_tool() {
        let root = workspace_root();
        let ok = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"factory_validate_spec","arguments":{"all":true}}}"#,
        )
        .expect("validate response");
        assert_eq!(ok["result"]["isError"], false);

        let ctx = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"factory_context","arguments":{"task":"Add job","focus":"app-jobs","budget":1200}}}"#,
        )
        .expect("context response");
        assert_eq!(ctx["result"]["isError"], false);

        let bad = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"does_not_exist","arguments":{}}}"#,
        )
        .expect("unknown tool response");
        assert_eq!(bad["result"]["isError"], true);
    }
}
