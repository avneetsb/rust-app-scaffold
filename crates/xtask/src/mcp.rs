//! Zero-dependency stdio MCP (Model Context Protocol, JSON-RPC 2.0) server (`cargo factory mcp`).
//!
//! Exposes 14 structured Software Factory tools directly to any MCP-capable harness (Pi, Codex,
//! Claude Code, OpenHands, DeepSeek Harness) without spawning extra containers.

use crate::compiler::{self, GenerateOptions};
use crate::context::{self, ContextRequest};
use crate::migrations_lint;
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
use std::process::Command;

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
        },
        {
            "name": "factory_check_migrations",
            "description": "Analyze SeaORM migrations (up()) for destructive SQL statements.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "factory_env_sync",
            "description": "Check or non-destructively append missing .env.example keys into .env.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "apply": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "factory_openapi_export",
            "description": "Export OpenAPI 3.1 JSON snapshots into contracts/openapi/.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "factory_policy_check",
            "description": "Run ./scripts/policy-proxy.sh against tracked and untracked edits.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "factory_tx_begin",
            "description": "Open an isolated Git worktree transaction at .factory-tx/<name>.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "from_origin": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "factory_tx_pr",
            "description": "Verify, push tx/<name>, and open/update a GitHub pull request targeting main.",
            "inputSchema": {
                "type": "object",
                "required": ["name", "title"],
                "properties": {
                    "name": { "type": "string" },
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "draft": { "type": "boolean", "default": false },
                    "auto_merge": { "type": "boolean", "default": false },
                    "skip_verify": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "factory_tx_abort",
            "description": "Abort and remove a Git worktree transaction and temporary branch.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" }
                }
            }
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
        "factory_check_migrations" => match migrations_lint::lint_migrations(root) {
            Ok(report) => (
                serde_json::to_string_pretty(&report).unwrap_or_default(),
                report.error_count > 0,
            ),
            Err(e) => (e.to_string(), true),
        },
        "factory_env_sync" => {
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let cmd_args: &[&str] = if apply {
                &["factory", "env-sync"]
            } else {
                &["factory", "env-sync", "--check"]
            };
            run_subprocess_tool(root, "cargo", cmd_args)
        }
        "factory_openapi_export" => {
            run_subprocess_tool(root, "cargo", &["factory", "openapi-export"])
        }
        "factory_policy_check" => run_subprocess_tool(root, "./scripts/policy-proxy.sh", &[]),
        "factory_tx_begin" => {
            let Some(name) = args.get("name").and_then(Value::as_str) else {
                return ("missing required argument: name".to_string(), true);
            };
            let from_origin = args
                .get("from_origin")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            match tx::tx_begin_with_origin(root, name, from_origin) {
                Ok(rec) => (
                    serde_json::to_string_pretty(&rec).unwrap_or_default(),
                    false,
                ),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_tx_pr" => {
            let Some(name) = args.get("name").and_then(Value::as_str) else {
                return ("missing required argument: name".to_string(), true);
            };
            let Some(title) = args.get("title").and_then(Value::as_str) else {
                return ("missing required argument: title".to_string(), true);
            };
            let opts = tx::TxPrOptions {
                title,
                body: args.get("body").and_then(Value::as_str),
                draft: args.get("draft").and_then(Value::as_bool).unwrap_or(false),
                auto_merge: args
                    .get("auto_merge")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                skip_verify: args
                    .get("skip_verify")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            };
            match tx::tx_pr(root, name, &opts) {
                Ok(url) => (url, false),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_tx_abort" => {
            let Some(name) = args.get("name").and_then(Value::as_str) else {
                return ("missing required argument: name".to_string(), true);
            };
            match tx::tx_abort(root, name) {
                Ok(()) => (format!("[TX ABORT OK] Removed '{name}'"), false),
                Err(e) => (e.to_string(), true),
            }
        }
        other => (format!("unknown tool: {other}"), true),
    }
}

fn run_subprocess_tool(root: &Path, prog: &str, args: &[&str]) -> (String, bool) {
    match Command::new(prog).args(args).current_dir(root).output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let combined = format!("{stdout}{stderr}").trim().to_string();
            (combined, !out.status.success())
        }
        Err(e) => (format!("failed to run {prog}: {e}"), true),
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
    fn tools_list_exposes_all_fourteen_tools() {
        let root = workspace_root();
        let resp = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .expect("list response");
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 14);
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        for required in [
            "factory_check_migrations",
            "factory_env_sync",
            "factory_openapi_export",
            "factory_policy_check",
            "factory_tx_begin",
            "factory_tx_pr",
            "factory_tx_abort",
        ] {
            assert!(
                names.contains(&required),
                "missing MCP tool '{required}' in {names:?}"
            );
        }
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

        let mig = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"factory_check_migrations","arguments":{}}}"#,
        )
        .expect("migrations check response");
        assert_eq!(mig["result"]["isError"], false);

        let policy = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"factory_policy_check","arguments":{}}}"#,
        )
        .expect("policy check response");
        assert!(policy["result"]["content"][0]["text"].is_string());
    }
}
