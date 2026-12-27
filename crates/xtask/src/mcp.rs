//! Zero-dependency stdio MCP v2 (JSON-RPC 2.0) server (`cargo factory mcp`).
//!
//! Exposes 20 structured Software Factory tools, MCP `resources/*`, MCP `prompts/*`,
//! strict path-traversal jailing, optional `tx` worktree scoping across tools, dynamic
//! protocol version negotiation, bounded outputs, and 2-strike verify escalation.

use crate::context::{self, ContextRequest};
use crate::graph;
use crate::migrations_lint;
use crate::patch;
use crate::tx;
use crate::verify;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use xtask::{compiler, spec};

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18"];
const LATEST_PROTOCOL_VERSION: &str = "2025-06-18";
const SUBPROCESS_TIMEOUT_SECS: u64 = 300;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;

/// Per-session state tracking repeated verification failures for 2-strike escalation.
#[derive(Debug, Default)]
pub struct McpSessionState {
    last_verify_fp: Option<String>,
    verify_streak: usize,
}

/// Run the newline-delimited JSON-RPC 2.0 MCP server on stdin/stdout.
pub fn run_stdio_server(root: &Path) -> Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut state = McpSessionState::default();
    for line in stdin.lock().lines() {
        let raw = line?;
        if raw.trim().is_empty() {
            continue;
        }
        if let Some(resp) = handle_jsonrpc_message_with_state(root, &raw, &mut state) {
            writeln!(stdout, "{}", serde_json::to_string(&resp)?)?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Process a single JSON-RPC 2.0 frame with a fresh session state (convenience helper for tests).
#[cfg(test)]
#[must_use]
pub fn handle_jsonrpc_message(root: &Path, raw: &str) -> Option<Value> {
    let mut state = McpSessionState::default();
    handle_jsonrpc_message_with_state(root, raw, &mut state)
}

/// Process a single JSON-RPC 2.0 frame and return an optional response payload.
///
/// Returns `None` for notifications (requests without an `id` or `notifications/*`).
#[must_use]
pub fn handle_jsonrpc_message_with_state(
    root: &Path,
    raw: &str,
    state: &mut McpSessionState,
) -> Option<Value> {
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

    if !req.is_object() {
        return Some(invalid_request(
            Value::Null,
            "request must be a JSON object",
        ));
    }
    let id = req.get("id").cloned();
    if req.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(invalid_request(
            id.unwrap_or(Value::Null),
            "jsonrpc field must equal \"2.0\"",
        ));
    }
    let Some(method) = req.get("method").and_then(Value::as_str) else {
        return Some(invalid_request(
            id.unwrap_or(Value::Null),
            "method must be a string",
        ));
    };

    // Notifications carry no `id` or start with `notifications/`.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let resp_id = id.unwrap_or(Value::Null);
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(LATEST_PROTOCOL_VERSION);
            let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                LATEST_PROTOCOL_VERSION
            };
            Some(json!({
                "jsonrpc": "2.0",
                "id": resp_id,
                "result": {
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": "rust-software-factory",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }))
        }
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
            let (text, is_error) = dispatch_tool(root, name, &args, state);
            Some(json!({
                "jsonrpc": "2.0",
                "id": resp_id,
                "result": {
                    "content": [{ "type": "text", "text": truncate_output(&text) }],
                    "isError": is_error
                }
            }))
        }
        "resources/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": { "resources": resource_definitions(root) }
        })),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match read_resource(root, uri) {
                Ok(text) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": resp_id,
                    "result": {
                        "contents": [{
                            "uri": uri,
                            "mimeType": if uri.ends_with("schema") { "application/json" } else { "text/markdown" },
                            "text": truncate_output(&text)
                        }]
                    }
                })),
                Err(e) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": resp_id,
                    "error": { "code": -32002, "message": e.to_string() }
                })),
            }
        }
        "prompts/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": resp_id,
            "result": { "prompts": prompt_definitions() }
        })),
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match render_prompt(name, &args) {
                Ok(desc_and_msgs) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": resp_id,
                    "result": desc_and_msgs
                })),
                Err(e) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": resp_id,
                    "error": { "code": -32602, "message": e.to_string() }
                })),
            }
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

fn invalid_request(id: Value, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": -32600, "message": message }
    })
}

fn truncate_output(text: &str) -> String {
    if text.len() <= MAX_OUTPUT_BYTES {
        return text.to_string();
    }
    let marker = "\n...[output truncated at 32 KiB]";
    let cut = text.floor_char_boundary(MAX_OUTPUT_BYTES.saturating_sub(marker.len()));
    format!("{}{marker}", &text[..cut])
}

/// Safely resolve a caller-supplied relative path jailed strictly inside `base`.
fn resolve_safe_path(base: &Path, rel: &str) -> Result<PathBuf> {
    if rel.trim().is_empty() || rel.contains('\0') {
        anyhow::bail!("path must be non-empty and contain no NUL bytes");
    }
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        anyhow::bail!("absolute paths are forbidden: '{rel}'");
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            anyhow::bail!("path traversal forbidden: '{rel}'");
        }
    }
    let joined = base.join(rel_path);
    let canon_base = base.canonicalize()?;
    if joined.exists() {
        let canon_target = joined.canonicalize()?;
        if !canon_target.starts_with(&canon_base) {
            anyhow::bail!("path escapes workspace root: '{rel}'");
        }
        return Ok(canon_target);
    }
    for ancestor in joined.ancestors() {
        if ancestor.exists() {
            let canon_anc = ancestor.canonicalize()?;
            if !canon_anc.starts_with(&canon_base) {
                anyhow::bail!("path ancestor escapes workspace root: '{rel}'");
            }
            break;
        }
        if ancestor == base {
            break;
        }
    }
    Ok(joined)
}

fn resolve_target_root(root: &Path, args: &Value) -> Result<PathBuf> {
    match args.get("tx").and_then(Value::as_str) {
        Some(slug) if !slug.trim().is_empty() => tx::tx_workdir(root, slug),
        _ => Ok(root.to_path_buf()),
    }
}

fn resource_definitions(root: &Path) -> Value {
    let mut items = vec![
        json!({ "uri": "factory://context/project", "name": "PROJECT_CONTEXT.md", "mimeType": "text/markdown" }),
        json!({ "uri": "factory://context/decisions", "name": "DECISION_LEDGER.md", "mimeType": "text/markdown" }),
        json!({ "uri": "factory://context/pitfalls", "name": "PITFALLS_LEDGER.md", "mimeType": "text/markdown" }),
        json!({ "uri": "factory://spec/schema", "name": "specs/schema.json", "mimeType": "application/json" }),
    ];
    for (prefix, dir_rel) in [
        ("factory://cards/", ".agent/cards"),
        ("factory://exemplars/", "docs/exemplars"),
    ] {
        if let Ok(entries) = fs::read_dir(root.join(dir_rel)) {
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.ends_with(".md").then_some(n)
                })
                .collect();
            names.sort();
            for n in names {
                let stem = n.trim_end_matches(".md");
                items.push(json!({
                    "uri": format!("{prefix}{stem}"),
                    "name": format!("{dir_rel}/{n}"),
                    "mimeType": "text/markdown"
                }));
            }
        }
    }
    Value::Array(items)
}

fn read_resource(root: &Path, uri: &str) -> Result<String> {
    let rel = match uri {
        "factory://context/project" => "docs/context/PROJECT_CONTEXT.md".to_string(),
        "factory://context/decisions" => "docs/context/DECISION_LEDGER.md".to_string(),
        "factory://context/pitfalls" => "docs/context/PITFALLS_LEDGER.md".to_string(),
        "factory://spec/schema" => "specs/schema.json".to_string(),
        other if other.starts_with("factory://cards/") => {
            let name = other.trim_start_matches("factory://cards/");
            format!(".agent/cards/{name}.md")
        }
        other if other.starts_with("factory://exemplars/") => {
            let name = other.trim_start_matches("factory://exemplars/");
            format!("docs/exemplars/{name}.md")
        }
        other => anyhow::bail!("unknown resource URI: {other}"),
    };
    let path = resolve_safe_path(root, &rel)?;
    Ok(fs::read_to_string(path)?)
}

fn prompt_definitions() -> Value {
    json!([
        {
            "name": "implement_feature",
            "description": "Guided isolated-worktree workflow to implement a feature from context pack to verified PR.",
            "arguments": [
                { "name": "task", "description": "Feature goal", "required": true },
                { "name": "slug", "description": "Worktree tx slug", "required": true }
            ]
        },
        {
            "name": "fix_verification_failure",
            "description": "Repair a verifier failure using compact repair hints without touching guardrails.",
            "arguments": [
                { "name": "fingerprint", "description": "Error fingerprint", "required": true }
            ]
        },
        {
            "name": "add_migration",
            "description": "Safe additive SeaORM migration workflow passing check-migrations.",
            "arguments": [
                { "name": "table", "description": "Target table name", "required": true }
            ]
        },
        {
            "name": "open_worktree_pr",
            "description": "Verify and open a Conventional Commit PR from an isolated tx worktree.",
            "arguments": [
                { "name": "slug", "description": "Worktree tx slug", "required": true },
                { "name": "title", "description": "Conventional Commit PR title", "required": true }
            ]
        }
    ])
}

fn render_prompt(name: &str, args: &Value) -> Result<Value> {
    let get = |k: &str, def: &'static str| -> String {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or(def)
            .to_string()
    };
    let (desc, text) = match name {
        "implement_feature" => (
            "Implement feature in an isolated tx worktree",
            format!(
                "1. Call `factory_tx_begin(name=\"{slug}\")`.\n2. Call `factory_context(task=\"{task}\", tx=\"{slug}\")`.\n3. Reuse existing crates/helpers and check `factory_graph` before adding new symbols.\n4. Edit only inside `.factory-tx/{slug}` and never touch protected guardrail files.\n5. Run `factory_policy_check(tx=\"{slug}\")` and `factory_verify(tx=\"{slug}\", fast=true)` until green.\n6. Open a PR via `factory_tx_pr(name=\"{slug}\", title=\"feat(...): ...\")`.",
                task = get("task", "<goal>"),
                slug = get("slug", "feat-task")
            ),
        ),
        "fix_verification_failure" => (
            "Fix a failing verifier check minimally",
            format!(
                "Fix verifier failure `{fp}` using the emitted `repair_hints`. Never weaken guardrails or add unwrap/expect/panic. Re-run `factory_verify(fast=true)`.",
                fp = get("fingerprint", "unknown")
            ),
        ),
        "add_migration" => (
            "Create a safe reversible additive migration",
            format!(
                "Create an additive SeaORM migration for `{table}` with `IF NOT EXISTS` and reversible `down()`. Register it in `crates/app-migrations/src/lib.rs`, document it in `docs/MIGRATION.md`, and run `factory_check_migrations`.",
                table = get("table", "items")
            ),
        ),
        "open_worktree_pr" => (
            "Open a verified PR from an isolated tx worktree",
            format!(
                "Run `factory_policy_check(tx=\"{slug}\")` and `factory_verify(tx=\"{slug}\")`, then call `factory_tx_pr(name=\"{slug}\", title=\"{title}\")`.",
                slug = get("slug", "feat-task"),
                title = get("title", "feat(scope): summary")
            ),
        ),
        other => anyhow::bail!("unknown prompt: {other}"),
    };
    Ok(json!({
        "description": desc,
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }]
    }))
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "factory_context",
            "description": "Assemble a token-budgeted AST v4 context bundle with matching micro-cards, exemplar, and ranked pitfalls.",
            "inputSchema": {
                "type": "object",
                "required": ["task"],
                "properties": {
                    "task": { "type": "string" },
                    "focus": { "type": "string" },
                    "budget": { "type": "integer", "default": 4000 },
                    "tx": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_verify",
            "description": "Run repository quality gates and return compact JSON with error_fingerprint, repair_hints, and 2-strike escalation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fast": { "type": "boolean", "default": true },
                    "max_errors": { "type": "integer", "default": 10 },
                    "tx": { "type": "string" }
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
                    "all": { "type": "boolean", "default": true },
                    "tx": { "type": "string" }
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
                    "only": { "type": "string" },
                    "tx": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_doctor",
            "description": "Check .env drift, .env.example, compose YAML, contracts, migrations, and open transactions.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "factory_pitfall_record",
            "description": "Safely append an escaped solved error card to docs/context/PITFALLS_LEDGER.md.",
            "inputSchema": {
                "type": "object",
                "required": ["symptom", "cause", "fix"],
                "properties": {
                    "symptom": { "type": "string" },
                    "cause": { "type": "string" },
                    "fix": { "type": "string" },
                    "tx": { "type": "string" }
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
            "description": "Analyze SeaORM migrations (up()) via syn AST for destructive SQL statements.",
            "inputSchema": {
                "type": "object",
                "properties": { "tx": { "type": "string" } }
            }
        },
        {
            "name": "factory_env_sync",
            "description": "Check or non-destructively append missing .env.example keys into .env.",
            "inputSchema": {
                "type": "object",
                "properties": { "apply": { "type": "boolean", "default": false } }
            }
        },
        {
            "name": "factory_openapi_export",
            "description": "Export OpenAPI 3.1 JSON snapshots into contracts/openapi/.",
            "inputSchema": {
                "type": "object",
                "properties": { "tx": { "type": "string" } }
            }
        },
        {
            "name": "factory_policy_check",
            "description": "Run trusted ./scripts/policy-proxy.sh against tracked, committed, and untracked edits.",
            "inputSchema": {
                "type": "object",
                "properties": { "tx": { "type": "string" } }
            }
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
            "description": "Always-verified push of tx/<name> and open/update of a GitHub pull request targeting main (skip_verify/auto_merge disabled for safety).",
            "inputSchema": {
                "type": "object",
                "required": ["name", "title"],
                "properties": {
                    "name": { "type": "string" },
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "draft": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "factory_tx_abort",
            "description": "Abort and remove a Git worktree transaction and temporary branch.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": { "name": { "type": "string" } }
            }
        },
        {
            "name": "factory_tx_sync",
            "description": "Fetch origin/main and rebase tx/<name> cleanly (auto-aborts on conflicts).",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": { "name": { "type": "string" } }
            }
        },
        {
            "name": "factory_tx_gc",
            "description": "Garbage-collect orphaned or merged worktree transactions safely.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "factory_graph",
            "description": "Pure-Rust workspace dependency & symbol blast-radius analyzer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "crate": { "type": "string" },
                    "tx": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_scaffold_job",
            "description": "Deterministically scaffold a hexagonal JobHandler stub (dry-run by default).",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "apply": { "type": "boolean", "default": false },
                    "tx": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_scaffold_service",
            "description": "Deterministically scaffold an auth-protected, observable OpenAPI 3.1 microservice (dry-run by default).",
            "inputSchema": {
                "type": "object",
                "required": ["name", "port", "route"],
                "properties": {
                    "name": { "type": "string" },
                    "port": { "type": "integer" },
                    "route": { "type": "string" },
                    "apply": { "type": "boolean", "default": false },
                    "tx": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_snapshot",
            "description": "Create a reversible Git + DB safety snapshot tag before risky edits.",
            "inputSchema": {
                "type": "object",
                "properties": { "label": { "type": "string" } }
            }
        },
        {
            "name": "factory_patch",
            "description": "Apply a forgiving, atomic search-replace patch to a single file inside the workspace (blocks secrets and protected guardrails).",
            "inputSchema": {
                "type": "object",
                "required": ["file", "find", "replace"],
                "properties": {
                    "file": { "type": "string" },
                    "find": { "type": "string" },
                    "replace": { "type": "string" },
                    "dry_run": { "type": "boolean", "default": false },
                    "tx": { "type": "string" }
                }
            }
        },
        {
            "name": "factory_uncompile",
            "description": "Remove a compiled FeatureSpec's generated files and anchor blocks (dry-run by default).",
            "inputSchema": {
                "type": "object",
                "required": ["spec"],
                "properties": {
                    "spec": { "type": "string" },
                    "apply": { "type": "boolean", "default": false },
                    "tx": { "type": "string" }
                }
            }
        }
    ])
}

fn dispatch_tool(
    root: &Path,
    name: &str,
    args: &Value,
    state: &mut McpSessionState,
) -> (String, bool) {
    let target_root = match resolve_target_root(root, args) {
        Ok(p) => p,
        Err(e) => return (e.to_string(), true),
    };

    match name {
        "factory_context" => {
            let task = args.get("task").and_then(Value::as_str).unwrap_or("");
            let focus = args.get("focus").and_then(Value::as_str);
            if let Some(f) = focus
                && (f.contains('/') || f.contains('\\') || f.contains(".."))
            {
                return (format!("invalid focus identifier: '{f}'"), true);
            }
            let budget = args
                .get("budget")
                .and_then(Value::as_u64)
                .map_or(4000, |v| usize::try_from(v).unwrap_or(4000));
            match context::build_context(
                &target_root,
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
            let report = verify::run_verify(&target_root, max_errors, fast, false);
            let mut value = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
            if report.all_ok {
                state.last_verify_fp = None;
                state.verify_streak = 0;
            } else {
                let fp = report.error_fingerprint.clone();
                if state.last_verify_fp.as_deref() == Some(fp.as_str()) {
                    state.verify_streak += 1;
                } else {
                    state.last_verify_fp = Some(fp);
                    state.verify_streak = 1;
                }
                if state.verify_streak >= 2
                    && let Some(obj) = value.as_object_mut()
                {
                    obj.insert("escalation_recommended".to_string(), json!(true));
                    obj.insert(
                        "consecutive_identical_failures".to_string(),
                        json!(state.verify_streak),
                    );
                    obj.insert(
                        "escalation_note".to_string(),
                        json!("2-strike rule triggered: same error_fingerprint repeated. Escalate to a stronger model or review docs/context/PITFALLS_LEDGER.md."),
                    );
                }
            }
            (
                serde_json::to_string_pretty(&value).unwrap_or_default(),
                !report.all_ok,
            )
        }
        "factory_validate_spec" => {
            let spec_arg = args.get("spec").and_then(Value::as_str);
            let all_flag = args.get("all").and_then(Value::as_bool).unwrap_or(true);
            let targets: Vec<PathBuf> = if let Some(rel) = spec_arg {
                match resolve_safe_path(&target_root, rel) {
                    Ok(p) => vec![p],
                    Err(e) => return (e.to_string(), true),
                }
            } else if all_flag {
                compiler::discover_spec_files(&target_root)
            } else {
                return ("pass 'spec' or set 'all': true".to_string(), true);
            };
            let mut results = Vec::new();
            let mut any_err = false;
            for p in targets {
                let label = p
                    .strip_prefix(&target_root)
                    .unwrap_or(&p)
                    .display()
                    .to_string();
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
            let path = match resolve_safe_path(&target_root, rel) {
                Ok(p) => p,
                Err(e) => return (e.to_string(), true),
            };
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let only = args.get("only").and_then(Value::as_str).map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect::<BTreeSet<_>>()
            });
            let result = spec::parse_spec_file(&path).and_then(|parsed| {
                spec::validate_spec(&parsed)?;
                compiler::compile_entity_spec(
                    &target_root,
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
            let missing_env = crate::check_env_sync_in_process(root).unwrap_or_default();
            let migrations_count = migrations_lint::lint_migrations(root)
                .map(|r| r.files_scanned)
                .unwrap_or(0);
            let report = json!({
                "env_example_exists": root.join(".env.example").exists(),
                "env_exists": root.join(".env").exists(),
                "missing_env_keys": missing_env,
                "compose_yaml_exists": root.join("compose.yaml").exists(),
                "specs_schema_exists": root.join("specs/schema.json").exists(),
                "openapi_contracts_present": root.join("contracts/openapi/api-gateway.json").exists(),
                "generated_ts_present": root.join("ui/src/generated/api-gateway.d.ts").exists(),
                "migrations_count": migrations_count,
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
            match crate::append_pitfall(&target_root, symptom, cause, fix) {
                Ok(path) => (format!("Recorded pitfall in {}", path.display()), false),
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
        "factory_check_migrations" => match migrations_lint::lint_migrations(&target_root) {
            Ok(report) => (
                serde_json::to_string_pretty(&report).unwrap_or_default(),
                report.error_count > 0,
            ),
            Err(e) => (e.to_string(), true),
        },
        "factory_env_sync" => {
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            match crate::cmd_env_sync(root, !apply, false) {
                Ok(()) => (
                    if apply {
                        "[ENV-SYNC OK] Synced .env non-destructively.".to_string()
                    } else {
                        "[ENV-SYNC OK] Checked .env against .env.example.".to_string()
                    },
                    false,
                ),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_openapi_export" => {
            run_subprocess_tool(&target_root, "cargo", &["factory", "openapi-export"])
        }
        "factory_policy_check" => {
            let script = root.join("scripts/policy-proxy.sh");
            let workdir = target_root.display().to_string();
            run_subprocess_tool(
                root,
                &script.display().to_string(),
                &["--workdir", &workdir, "--base", "origin/main"],
            )
        }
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
            // Always verify and never auto-merge from an LLM MCP call.
            let opts = tx::TxPrOptions {
                title,
                body: args.get("body").and_then(Value::as_str),
                draft: args.get("draft").and_then(Value::as_bool).unwrap_or(false),
                auto_merge: false,
                skip_verify: false,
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
        "factory_tx_sync" => {
            let Some(name) = args.get("name").and_then(Value::as_str) else {
                return ("missing required argument: name".to_string(), true);
            };
            match tx::tx_sync(root, name) {
                Ok(sha) => (format!("[TX SYNC OK] Rebased '{name}' ({sha})"), false),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_tx_gc" => match tx::tx_gc(root) {
            Ok(cleaned) => (
                serde_json::to_string_pretty(&cleaned).unwrap_or_default(),
                false,
            ),
            Err(e) => (e.to_string(), true),
        },
        "factory_graph" => {
            if let Some(symbol) = args.get("symbol").and_then(Value::as_str) {
                match graph::symbol_impact(&target_root, symbol) {
                    Ok(report) => (
                        serde_json::to_string_pretty(&report).unwrap_or_default(),
                        false,
                    ),
                    Err(e) => (e.to_string(), true),
                }
            } else {
                match graph::build_workspace_graph(&target_root) {
                    Ok(g) => {
                        if let Some(pkg) = args.get("crate").and_then(Value::as_str) {
                            let deps = g.dependencies.get(pkg).cloned().unwrap_or_default();
                            let direct_rev = g.dependents.get(pkg).cloned().unwrap_or_default();
                            let transitive = graph::transitive_dependents(&g, &[pkg.to_string()]);
                            (
                                serde_json::to_string_pretty(&json!({
                                    "package": pkg,
                                    "dependencies": deps,
                                    "direct_dependents": direct_rev,
                                    "transitive_dependents": transitive
                                }))
                                .unwrap_or_default(),
                                false,
                            )
                        } else {
                            (serde_json::to_string_pretty(&g).unwrap_or_default(), false)
                        }
                    }
                    Err(e) => (e.to_string(), true),
                }
            }
        }
        "factory_scaffold_job" => {
            let Some(job_name) = args.get("name").and_then(Value::as_str) else {
                return ("missing required argument: name".to_string(), true);
            };
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let mut cmd_args = vec!["factory", "scaffold-job", "--name", job_name];
            if !apply {
                cmd_args.push("--dry-run");
            }
            run_subprocess_tool(&target_root, "cargo", &cmd_args)
        }
        "factory_scaffold_service" => {
            let Some(svc_name) = args.get("name").and_then(Value::as_str) else {
                return ("missing required argument: name".to_string(), true);
            };
            let Some(port) = args.get("port").and_then(Value::as_u64) else {
                return ("missing required argument: port".to_string(), true);
            };
            let Some(route) = args.get("route").and_then(Value::as_str) else {
                return ("missing required argument: route".to_string(), true);
            };
            let Ok(port_u16) = u16::try_from(port) else {
                return ("port must fit in u16 (1..=65535)".to_string(), true);
            };
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            match compiler::scaffold_service(&target_root, svc_name, port_u16, route, !apply) {
                Ok(lines) => (lines.join("\n"), false),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_snapshot" => {
            let label = args.get("label").and_then(Value::as_str);
            match crate::cmd_snapshot(root, label) {
                Ok(()) => (
                    format!(
                        "[SNAPSHOT OK] Created safety snapshot{}",
                        label.map_or_else(String::new, |l| format!(" ({l})"))
                    ),
                    false,
                ),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_patch" => {
            let Some(file) = args.get("file").and_then(Value::as_str) else {
                return ("missing required argument: file".to_string(), true);
            };
            let Some(find) = args.get("find").and_then(Value::as_str) else {
                return ("missing required argument: find".to_string(), true);
            };
            let Some(replace) = args.get("replace").and_then(Value::as_str) else {
                return ("missing required argument: replace".to_string(), true);
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match patch::apply_search_replace(&target_root, file, find, replace, dry_run) {
                Ok(res) => (
                    serde_json::to_string_pretty(&res).unwrap_or_default(),
                    false,
                ),
                Err(e) => (e.to_string(), true),
            }
        }
        "factory_uncompile" => {
            let Some(rel) = args.get("spec").and_then(Value::as_str) else {
                return ("missing required argument: spec".to_string(), true);
            };
            let path = match resolve_safe_path(&target_root, rel) {
                Ok(p) => p,
                Err(e) => return (e.to_string(), true),
            };
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            match spec::parse_spec_file(&path)
                .and_then(|s| compiler::uncompile_entity_spec(&target_root, &s, !apply))
            {
                Ok(lines) => (lines.join("\n"), false),
                Err(e) => (e.to_string(), true),
            }
        }
        other => (format!("unknown tool: {other}"), true),
    }
}

use compiler::GenerateOptions;

fn run_subprocess_tool(root: &Path, prog: &str, args: &[&str]) -> (String, bool) {
    let mut cmd = Command::new(prog);
    cmd.args(args)
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if std::env::var_os("CARGO_TARGET_DIR").is_none()
        && let Some(parent_target) = root
            .parent()
            .and_then(Path::parent)
            .filter(|_| root.to_string_lossy().contains(".factory-tx"))
            .map(|p| p.join("target"))
    {
        cmd.env("CARGO_TARGET_DIR", parent_target);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (format!("failed to run {prog}: {e}"), true),
    };
    let deadline = Instant::now() + Duration::from_secs(SUBPROCESS_TIMEOUT_SECS);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return match child.wait_with_output() {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        let stderr = String::from_utf8_lossy(&out.stderr);
                        let combined = format!("{stdout}{stderr}").trim().to_string();
                        (truncate_output(&combined), !out.status.success())
                    }
                    Err(e) => (format!("failed to read output from {prog}: {e}"), true),
                };
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (
                        format!("{prog} timed out after {SUBPROCESS_TIMEOUT_SECS}s"),
                        true,
                    );
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return (format!("failed waiting on {prog}: {e}"), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn initialize_negotiates_protocol_version_and_capabilities() {
        let root = workspace_root();
        let init = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        )
        .expect("init response");
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(init["result"]["capabilities"]["resources"].is_object());
        assert!(init["result"]["capabilities"]["prompts"].is_object());

        let fallback = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}"#,
        )
        .expect("fallback init");
        assert_eq!(fallback["result"]["protocolVersion"], "2025-06-18");

        let bad_ver = handle_jsonrpc_message(&root, r#"{"jsonrpc":"1.0","id":3,"method":"ping"}"#)
            .expect("invalid request");
        assert_eq!(bad_ver["error"]["code"], -32600);

        assert!(
            handle_jsonrpc_message(
                &root,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .is_none()
        );
    }

    #[test]
    fn tools_list_exposes_twenty_tools_and_locks_down_tx_pr() {
        let root = workspace_root();
        let resp = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        )
        .expect("list response");
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 22);
        assert!(tools.iter().any(|t| t["name"] == "factory_patch"));
        assert!(tools.iter().any(|t| t["name"] == "factory_uncompile"));

        let tx_pr_tool = tools
            .iter()
            .find(|t| t["name"] == "factory_tx_pr")
            .expect("factory_tx_pr present");
        let props = &tx_pr_tool["inputSchema"]["properties"];
        assert!(
            props.get("skip_verify").is_none(),
            "MCP factory_tx_pr must not expose skip_verify"
        );
        assert!(
            props.get("auto_merge").is_none(),
            "MCP factory_tx_pr must not expose auto_merge"
        );
    }

    #[test]
    fn path_traversal_rejected_and_resources_prompts_work() {
        let root = workspace_root();
        let esc = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"factory_validate_spec","arguments":{"spec":"../Cargo.toml"}}}"#,
        )
        .expect("escape response");
        assert_eq!(esc["result"]["isError"], true);
        assert!(
            esc["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .contains("traversal")
        );

        let res_list = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":11,"method":"resources/list","params":{}}"#,
        )
        .expect("resources list");
        assert!(
            res_list["result"]["resources"]
                .as_array()
                .expect("arr")
                .iter()
                .any(|r| r["uri"] == "factory://context/project")
        );

        let res_read = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":12,"method":"resources/read","params":{"uri":"factory://spec/schema"}}"#,
        )
        .expect("resources read");
        assert!(
            res_read["result"]["contents"][0]["text"]
                .as_str()
                .unwrap_or("")
                .contains("FeatureSpec")
        );

        let prompts = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":13,"method":"prompts/list","params":{}}"#,
        )
        .expect("prompts list");
        assert_eq!(
            prompts["result"]["prompts"].as_array().expect("arr").len(),
            4
        );

        let graph_resp = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"factory_graph","arguments":{"crate":"app-core"}}}"#,
        )
        .expect("graph response");
        assert_eq!(graph_resp["result"]["isError"], false);
        assert!(
            graph_resp["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .contains("app-db")
        );

        let bad_val = handle_jsonrpc_message(
            &root,
            r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"factory_validate_spec","arguments":{"all":false}}}"#,
        )
        .expect("validate all=false");
        assert_eq!(bad_val["result"]["isError"], true);
    }

    #[test]
    fn resolve_safe_path_blocks_absolute_and_parent_escapes() {
        let root = workspace_root();
        assert!(resolve_safe_path(&root, "/etc/passwd").is_err());
        assert!(resolve_safe_path(&root, "../secret").is_err());
        assert!(resolve_safe_path(&root, "specs/../../Cargo.toml").is_err());
        assert!(resolve_safe_path(&root, "specs/schema.json").is_ok());
    }
}
