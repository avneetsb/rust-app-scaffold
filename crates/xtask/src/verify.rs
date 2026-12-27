//! Compact verifier v4 with Clippy JSON parsing, read-only OpenAPI drift check,
//! in-process env/migration checks, error-code-preserving fingerprinting, and `--repair-hints`.

use crate::migrations_lint::{self, MigrationSeverity};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Actionable single-step repair instruction derived from a failed check.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RepairHint {
    /// Stable repair code (e.g. `CLIPPY_UNWRAP`, `DOCS_FRESHNESS`).
    pub code: String,
    /// Check name that triggered the hint.
    pub check: String,
    /// Concise root cause explanation.
    pub cause: String,
    /// Exact next action for the agent or operator.
    pub action: String,
    /// Optional micro-card path under `.agent/cards/`.
    pub card: Option<String>,
}

/// Outcome of a single verification gate.
#[derive(Debug, Clone, Serialize)]
pub struct CheckOutcome {
    /// Gate identifier (e.g. `arch`, `clippy`, `test`).
    pub name: String,
    /// `true` when the gate exited 0.
    pub ok: bool,
    /// Short summary string.
    pub summary: String,
    /// Bounded actionable diagnostic lines.
    pub errors: Vec<String>,
}

/// Aggregated verification report suitable for CLI output and MCP tool responses.
#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    /// `true` when every executed check passed.
    pub all_ok: bool,
    /// Deterministic fingerprint (`"ok"` when passing) for 2-strike loop escalation.
    pub error_fingerprint: String,
    /// Individual check outcomes.
    pub checks: Vec<CheckOutcome>,
    /// Deduplicated repair hints inferred from failed checks.
    pub repair_hints: Vec<RepairHint>,
}

/// Execute all configured repository checks and compute fingerprint + repair hints.
#[must_use]
pub fn run_verify(root: &Path, max_errors: usize, fast: bool, include_ui: bool) -> VerifyReport {
    let mut checks = vec![
        run_check(
            root,
            "arch",
            "./scripts/check-architecture.sh",
            &[],
            max_errors,
        ),
        run_check(root, "docs", "./scripts/check-docs.sh", &[], max_errors),
        run_check(
            root,
            "docs_fresh",
            "./scripts/check-docs-freshness.sh",
            &[],
            max_errors,
        ),
        run_check(
            root,
            "lifecycle",
            "./scripts/check-lifecycle.sh",
            &[],
            max_errors,
        ),
        check_env_sync(root, max_errors),
        check_migrations(root, max_errors),
        run_check(
            root,
            "fmt",
            "cargo",
            &["fmt", "--all", "--", "--check"],
            max_errors,
        ),
        run_clippy_json(root, max_errors),
        run_check(
            root,
            "test",
            "cargo",
            &["test", "--workspace", "--all-targets", "--quiet"],
            max_errors,
        ),
    ];

    if !fast {
        checks.push(run_check(
            root,
            "benches",
            "cargo",
            &["check", "--workspace", "--benches"],
            max_errors,
        ));
        if cargo_deny_available() {
            checks.push(run_check(
                root,
                "deny",
                "cargo",
                &["deny", "check", "advisories", "bans", "licenses", "sources"],
                max_errors,
            ));
        } else {
            checks.push(CheckOutcome {
                name: "deny".to_string(),
                ok: true,
                summary: "skipped (cargo-deny not installed)".to_string(),
                errors: Vec::new(),
            });
        }
        checks.push(check_openapi_drift(root, max_errors));
    }

    if include_ui {
        let ui_dir = root.join("ui");
        let mount = format!("{}:/app", ui_dir.display());
        checks.push(run_check(
            root,
            "ui",
            "docker",
            &[
                "run",
                "--rm",
                "-v",
                &mount,
                "-w",
                "/app",
                "node:22-alpine",
                "sh",
                "-c",
                "[ -d node_modules ] || npm ci --no-audit --no-fund; npm run typecheck && npm run lint",
            ],
            max_errors,
        ));
    }

    let all_ok = checks.iter().all(|c| c.ok);
    let error_fingerprint = if all_ok {
        "ok".to_string()
    } else {
        compute_error_fingerprint(&checks)
    };
    let repair_hints = derive_repair_hints(&checks);

    VerifyReport {
        all_ok,
        error_fingerprint,
        checks,
        repair_hints,
    }
}

fn cargo_deny_available() -> bool {
    Command::new("cargo")
        .args(["deny", "--version"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn check_env_sync(root: &Path, max_errors: usize) -> CheckOutcome {
    match crate::check_env_sync_in_process(root) {
        Ok(missing) if missing.is_empty() => CheckOutcome {
            name: "env_sync".to_string(),
            ok: true,
            summary: "ok".to_string(),
            errors: Vec::new(),
        },
        Ok(missing) => {
            let errors = missing
                .into_iter()
                .take(max_errors)
                .map(|k| format!("[ENV-SYNC DRIFT] Missing key '{k}' in .env"))
                .collect();
            CheckOutcome {
                name: "env_sync".to_string(),
                ok: false,
                summary: "drift detected".to_string(),
                errors,
            }
        }
        Err(err) => CheckOutcome {
            name: "env_sync".to_string(),
            ok: false,
            summary: "failed".to_string(),
            errors: vec![format!("[ENV-SYNC DRIFT] {err}")],
        },
    }
}

fn check_migrations(root: &Path, max_errors: usize) -> CheckOutcome {
    match migrations_lint::lint_migrations(root) {
        Ok(report) if report.error_count == 0 => CheckOutcome {
            name: "migrations".to_string(),
            ok: true,
            summary: format!("ok ({} scanned)", report.files_scanned),
            errors: Vec::new(),
        },
        Ok(report) => {
            let errors = report
                .findings
                .into_iter()
                .filter(|f| f.severity == MigrationSeverity::Error)
                .take(max_errors)
                .map(|f| {
                    format!(
                        "[MIGRATION ERROR] {}:{} ({}) — {}",
                        f.file, f.line, f.rule, f.message
                    )
                })
                .collect();
            CheckOutcome {
                name: "migrations".to_string(),
                ok: false,
                summary: format!("{} error(s)", report.error_count),
                errors,
            }
        }
        Err(err) => CheckOutcome {
            name: "migrations".to_string(),
            ok: false,
            summary: "failed".to_string(),
            errors: vec![format!("[MIGRATION ERROR] {err}")],
        },
    }
}

/// Parse `cargo clippy --message-format=json` lines into bounded `error[code]: msg (file:line:col)` strings.
#[must_use]
pub fn parse_clippy_json_output(stdout: &str, max_errors: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut errors = Vec::new();
    for line in stdout.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if val.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg_obj) = val.get("message") else {
            continue;
        };
        let level = msg_obj.get("level").and_then(Value::as_str).unwrap_or("");
        if level != "error" && level != "warning" {
            continue;
        }
        let text = msg_obj.get("message").and_then(Value::as_str).unwrap_or("");
        let code = msg_obj
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(Value::as_str)
            .unwrap_or("compiler");
        let loc = msg_obj
            .get("spans")
            .and_then(Value::as_array)
            .and_then(|spans| {
                spans
                    .iter()
                    .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
                    .or_else(|| spans.first())
            })
            .map(|s| {
                let file = s.get("file_name").and_then(Value::as_str).unwrap_or("?");
                let line_n = s.get("line_start").and_then(Value::as_u64).unwrap_or(0);
                let col_n = s.get("column_start").and_then(Value::as_u64).unwrap_or(0);
                format!("{file}:{line_n}:{col_n}")
            })
            .unwrap_or_default();
        let formatted = if loc.is_empty() {
            format!("{level}[{code}]: {text}")
        } else {
            format!("{level}[{code}]: {text} ({loc})")
        };
        if seen.insert(formatted.clone()) {
            errors.push(formatted);
            if errors.len() >= max_errors {
                break;
            }
        }
    }
    errors
}

fn run_clippy_json(root: &Path, max_errors: usize) -> CheckOutcome {
    let out = Command::new("cargo")
        .args([
            "clippy",
            "--workspace",
            "--all-targets",
            "--message-format=json",
            "--",
            "-D",
            "warnings",
        ])
        .current_dir(root)
        .output();
    match out {
        Ok(o) if o.status.success() => CheckOutcome {
            name: "clippy".to_string(),
            ok: true,
            summary: "ok".to_string(),
            errors: Vec::new(),
        },
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout);
            let mut errors = parse_clippy_json_output(&stdout, max_errors);
            if errors.is_empty() {
                let stderr = String::from_utf8_lossy(&o.stderr);
                errors = extract_actionable_lines(&stderr, max_errors);
            }
            CheckOutcome {
                name: "clippy".to_string(),
                ok: false,
                summary: format!("failed (exit {:?})", o.status.code()),
                errors,
            }
        }
        Err(err) => CheckOutcome {
            name: "clippy".to_string(),
            ok: false,
            summary: format!("spawn error: {err}"),
            errors: vec![err.to_string()],
        },
    }
}

/// Pure read-only OpenAPI drift check comparing in-memory `--dump-openapi` output
/// against committed `contracts/openapi/*.json` files without mutating disk.
fn check_openapi_drift(root: &Path, max_errors: usize) -> CheckOutcome {
    let contracts_dir = root.join("contracts/openapi");
    let services_dir = root.join("services");
    let mut services = Vec::new();
    if let Ok(entries) = fs::read_dir(&services_dir) {
        for entry in entries.flatten() {
            let main_rs = entry.path().join("src/main.rs");
            if let Ok(src) = fs::read_to_string(&main_rs)
                && src.contains("--dump-openapi")
            {
                services.push(entry.file_name().to_string_lossy().to_string());
            }
        }
    }
    services.sort();

    let mut drifted = Vec::new();
    for svc in services {
        let out = Command::new("cargo")
            .args(["run", "--quiet", "--bin", &svc, "--", "--dump-openapi"])
            .current_dir(root)
            .output();
        match out {
            Ok(o) if o.status.success() => {
                let committed_path = contracts_dir.join(format!("{svc}.json"));
                let committed = fs::read(&committed_path).ok();
                if committed.as_deref() != Some(o.stdout.as_slice()) {
                    drifted.push(format!(
                        "[OPENAPI DRIFT] contracts/openapi/{svc}.json does not match live `--dump-openapi` output"
                    ));
                }
            }
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr);
                drifted.push(format!(
                    "[OPENAPI DRIFT] failed to dump OpenAPI for {svc}: {}",
                    stderr.trim()
                ));
            }
            Err(err) => {
                drifted.push(format!(
                    "[OPENAPI DRIFT] spawn error dumping OpenAPI for {svc}: {err}"
                ));
            }
        }
    }

    if drifted.is_empty() {
        CheckOutcome {
            name: "openapi_drift".to_string(),
            ok: true,
            summary: "ok".to_string(),
            errors: Vec::new(),
        }
    } else {
        let total = drifted.len();
        drifted.truncate(max_errors);
        CheckOutcome {
            name: "openapi_drift".to_string(),
            ok: false,
            summary: format!("{total} contract(s) drifted"),
            errors: drifted,
        }
    }
}

fn run_check(
    root: &Path,
    name: &str,
    prog: &str,
    args: &[&str],
    max_errors: usize,
) -> CheckOutcome {
    let out = Command::new(prog).args(args).current_dir(root).output();
    match out {
        Ok(o) if o.status.success() => CheckOutcome {
            name: name.to_string(),
            ok: true,
            summary: "ok".to_string(),
            errors: Vec::new(),
        },
        Ok(o) => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            let errors = extract_actionable_lines(&combined, max_errors);
            CheckOutcome {
                name: name.to_string(),
                ok: false,
                summary: format!("failed (exit {:?})", o.status.code()),
                errors,
            }
        }
        Err(err) => CheckOutcome {
            name: name.to_string(),
            ok: false,
            summary: format!("spawn error: {err}"),
            errors: vec![err.to_string()],
        },
    }
}

/// Extract compact, actionable error lines while stripping build progress noise.
#[must_use]
pub fn extract_actionable_lines(raw: &str, max_errors: usize) -> Vec<String> {
    let mut picked: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            l.starts_with("error")
                || l.starts_with("--> ")
                || l.contains("error[")
                || l.contains("[ARCH ERROR]")
                || l.contains("[DOCS ERROR]")
                || l.contains("[DOCS-FRESHNESS ERROR]")
                || l.contains("[ENV-SYNC DRIFT]")
                || l.contains("[LIFECYCLE ERROR]")
                || l.contains("[MIGRATION ERROR]")
                || l.contains("[OPENAPI DRIFT]")
                || l.contains("FAILED")
                || l.contains("panicked at")
                || l.contains("assertion")
                || l.starts_with("thread '")
                || l.starts_with("Diff in ")
        })
        .take(max_errors)
        .map(ToString::to_string)
        .collect();

    if picked.is_empty() {
        picked = raw
            .lines()
            .rev()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(max_errors.min(5))
            .map(ToString::to_string)
            .collect();
        picked.reverse();
    }
    picked
}

/// Normalize a diagnostic line for fingerprinting: strip line/column numbers (`:123`)
/// and hex addresses (`0x1a2b`) while preserving compiler error codes such as `E0308`.
fn normalize_for_fingerprint(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        // Strip `:123` (line/column references).
        if bytes[i] == b':' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            out.push(':');
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            continue;
        }
        // Strip `0x...` hex pointers/hashes.
        if bytes[i] == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
        {
            out.push_str("0x");
            i += 2;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            continue;
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Compute a deterministic FNV-1a fingerprint ignoring line/column numbers while keeping
/// Rust error codes intact so repeated identical failures trigger 2-strike escalation reliably.
#[must_use]
pub fn compute_error_fingerprint(checks: &[CheckOutcome]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for chk in checks.iter().filter(|c| !c.ok) {
        hash_bytes(&mut hash, chk.name.as_bytes());
        hash_bytes(&mut hash, b"\n");
        for line in chk.errors.iter().take(5) {
            let normalized = normalize_for_fingerprint(line);
            hash_bytes(&mut hash, normalized.as_bytes());
            hash_bytes(&mut hash, b"\n");
        }
    }
    format!("{hash:016x}")
}

fn hash_bytes(state: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *state ^= u64::from(b);
        *state = state.wrapping_mul(0x0100_0000_01b3);
    }
}

/// Infer deduplicated, actionable [`RepairHint`] records from failed check outputs.
#[must_use]
pub fn derive_repair_hints(checks: &[CheckOutcome]) -> Vec<RepairHint> {
    let rules: &[(&str, &str, &str, &str, Option<&str>)] = &[
        (
            "unwrap_used",
            "CLIPPY_UNWRAP",
            "Production code called .unwrap()/.expect()/panic!().",
            "Propagate errors with `?` and `AppError` / `AppResult` instead.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "expect_used",
            "CLIPPY_UNWRAP",
            "Production code called .unwrap()/.expect()/panic!().",
            "Propagate errors with `?` and `AppError` / `AppResult` instead.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "await_holding_lock",
            "CLIPPY_AWAIT_LOCK",
            "A synchronous lock guard was held across an `.await` point.",
            "Drop the guard before `.await` or switch to `tokio::sync::RwLock`/`Mutex`.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "too_many_arguments",
            "CLIPPY_TOO_MANY_ARGS",
            "Function exceeded the Clippy argument limit (6).",
            "Group related parameters into a typed request or context struct.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "missing_docs",
            "MISSING_DOCS",
            "A public item is missing a rustdoc `///` comment.",
            "Add concise `///` doc comments to all `pub` structs, fields, enums, traits, and fns.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "E0432",
            "UNRESOLVED_IMPORT",
            "Module or crate import could not be resolved.",
            "Add the missing workspace dependency to the crate's `Cargo.toml` or use `crate::`.",
            None,
        ),
        (
            "E0433",
            "UNRESOLVED_IMPORT",
            "Module or crate path could not be resolved.",
            "Add the missing workspace dependency to the crate's `Cargo.toml` or import the symbol.",
            None,
        ),
        (
            "no_format_sql_injection",
            "SQL_INJECTION_GUARD",
            "Detected `format!` SQL interpolation inside a statement call.",
            "Use parameterized `Statement::from_sql_and_values` placeholders (`$1`, `$2`).",
            Some(".agent/cards/safe-migration.md"),
        ),
        (
            "ui_components_do_not_call_raw_fetch",
            "UI_RAW_FETCH",
            "A UI component called raw `fetch()` directly.",
            "Add a typed method to `ui/src/lib/api.ts` using `@/generated/` DTO types.",
            Some(".agent/cards/add-ui-component.md"),
        ),
        (
            "[ARCH ERROR]",
            "ARCH_RULE",
            "Architecture or pooling guardrail failed.",
            "Route DB/Redis/HTTP/NATS clients through `crates/app-pools` and avoid cross-service imports.",
            None,
        ),
        (
            "[DOCS-FRESHNESS ERROR]",
            "DOCS_FRESHNESS",
            "Code/config/infra changed without matching documentation update.",
            "Update the relevant doc (`PROJECT_CONTEXT.md`, `MIGRATION.md`, `docs/README.md`, or `CHANGELOG.md`).",
            None,
        ),
        (
            "[ENV-SYNC DRIFT]",
            "ENV_SYNC",
            "Local `.env` or `.env.example` drifted from `AppConfig`.",
            "Add missing keys to `.env.example` and run `cargo factory env-sync`.",
            None,
        ),
        (
            "env_example_covers_all_app_config_fields",
            "ENV_SYNC",
            "An `AppConfig` field is missing from `.env.example`.",
            "Document the corresponding uppercase key in `.env.example` and run `cargo factory env-sync`.",
            None,
        ),
        (
            "Diff in ",
            "RUSTFMT",
            "Formatting does not match `rustfmt`.",
            "Run `cargo fmt --all` and re-verify.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "E0038",
            "DYN_COMPAT",
            "Trait is not dyn-compatible (cannot be used as `dyn Trait`).",
            "Avoid generic methods or `Self` returns without `where Self: Sized` on trait objects.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "E0308",
            "TYPE_MISMATCH",
            "Expression type did not match the expected type.",
            "Align return/argument types (check `Option`/`Result`, borrows, and integer widths).",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "E0599",
            "METHOD_NOT_FOUND",
            "Method or associated item does not exist on the receiver type.",
            "Query `cargo factory graph --symbol <name>` to verify the real exported API and imports.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "E0425",
            "VALUE_NOT_FOUND",
            "Identifier or value is not in scope.",
            "Check symbol spelling, crate visibility (`pub`/`pub(crate)`), and missing `use` statements.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "no_raw_env_var",
            "RAW_ENV_VAR",
            "Direct `std::env::var` call detected outside `crates/app-config`.",
            "Add the field to `AppConfig` + `.env.example` and pass `&AppConfig` or hydrated field.",
            Some(".agent/cards/add-config.md"),
        ),
        (
            "[MIGRATION ERROR]",
            "MIGRATION_DESTRUCTIVE",
            "SeaORM migration `up()` contains potentially destructive SQL.",
            "Use additive expand-and-contract migrations in `up()` and keep reversals inside `down()`.",
            Some(".agent/cards/safe-migration.md"),
        ),
        (
            "contracts/openapi/",
            "OPENAPI_DRIFT",
            "OpenAPI JSON snapshots drifted from the current `utoipa` routes.",
            "Run `make contracts` (`openapi-export` + `codegen-ts`) and commit updated contract files.",
            Some(".agent/cards/add-endpoint.md"),
        ),
        (
            "too_many_lines",
            "TOO_MANY_LINES",
            "Function exceeded Clippy's line-length heuristic.",
            "Extract focused helper functions to keep handlers thin and readable.",
            Some(".agent/cards/fix-clippy.md"),
        ),
        (
            "[POLICY ERROR]",
            "POLICY_VIOLATION",
            "Safe-edit policy proxy rejected a protected or @generated file edit.",
            "Revert unauthorized guardrail/@generated edits and stay within task scope.",
            Some(".agent/cards/worktree-pr.md"),
        ),
        (
            "error[license",
            "CARGO_DENY",
            "Dependency license, advisory, ban, or source violated `deny.toml`.",
            "Replace with a free permissive OSS dependency passing `cargo deny check`.",
            None,
        ),
        (
            "error[vulnerability]",
            "CARGO_DENY",
            "Dependency has a known RustSec vulnerability.",
            "Upgrade the dependency or swap to a maintained pure-Rust alternative.",
            None,
        ),
    ];

    let mut seen = HashSet::new();
    let mut hints = Vec::new();
    for chk in checks.iter().filter(|c| !c.ok) {
        let blob = chk.errors.join("\n");
        for &(needle, code, cause, action, card) in rules {
            if blob.contains(needle) && seen.insert(code) {
                hints.push(RepairHint {
                    code: code.to_string(),
                    check: chk.name.clone(),
                    cause: cause.to_string(),
                    action: action.to_string(),
                    card: card.map(ToString::to_string),
                });
            }
        }
        if chk.name == "deny" && seen.insert("CARGO_DENY") {
            hints.push(RepairHint {
                code: "CARGO_DENY".to_string(),
                check: chk.name.clone(),
                cause: "OSS license, advisory, ban, or source policy check failed.".to_string(),
                action: "Run `cargo deny check advisories bans licenses sources` and remediate."
                    .to_string(),
                card: None,
            });
        }
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_actionable_lines_trims_noise() {
        let noisy = "Compiling foo v1.0\nCompiling bar v2.0\nerror[E0425]: cannot find value\n  --> src/lib.rs:12:5\n";
        let out = extract_actionable_lines(noisy, 5);
        assert_eq!(out.len(), 2);
        assert!(out[0].starts_with("error[E0425]"));
    }

    #[test]
    fn parse_clippy_json_output_formats_codes_and_locations() {
        let raw = r#"{"reason":"build-script-executed"}
{"reason":"compiler-message","message":{"level":"error","message":"used `unwrap()` on a `Result` value","code":{"code":"clippy::unwrap_used"},"spans":[{"file_name":"crates/app-core/src/lib.rs","line_start":42,"column_start":9,"is_primary":true}]}}
{"reason":"compiler-message","message":{"level":"error","message":"mismatched types","code":{"code":"E0308"},"spans":[{"file_name":"src/main.rs","line_start":7,"column_start":5,"is_primary":true}]}}
"#;
        let lines = parse_clippy_json_output(raw, 10);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("error[clippy::unwrap_used]"));
        assert!(lines[0].contains("(crates/app-core/src/lib.rs:42:9)"));
        assert!(lines[1].contains("error[E0308]"));
    }

    #[test]
    fn derive_repair_hints_maps_common_failures_and_dedups() {
        let checks = vec![
            CheckOutcome {
                name: "clippy".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec![
                    "error: used unwrap_used".into(),
                    "error: used expect_used".into(),
                ],
            },
            CheckOutcome {
                name: "fmt".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec!["Diff in crates/app-core/src/lib.rs:10".into()],
            },
            CheckOutcome {
                name: "docs_fresh".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec!["[DOCS-FRESHNESS ERROR] missing doc update".into()],
            },
            CheckOutcome {
                name: "test".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec!["ui_components_do_not_call_raw_fetch FAILED".into()],
            },
        ];
        let hints = derive_repair_hints(&checks);
        let codes: Vec<&str> = hints.iter().map(|h| h.code.as_str()).collect();
        assert_eq!(
            codes,
            vec!["CLIPPY_UNWRAP", "RUSTFMT", "DOCS_FRESHNESS", "UI_RAW_FETCH"]
        );
    }

    #[test]
    fn fingerprint_distinguishes_error_codes_but_ignores_line_shifts() {
        let a = vec![CheckOutcome {
            name: "clippy".into(),
            ok: false,
            summary: "failed".into(),
            errors: vec!["error[E0425]: missing foo (src/lib.rs:12:5)".into()],
        }];
        let b = vec![CheckOutcome {
            name: "clippy".into(),
            ok: false,
            summary: "failed".into(),
            errors: vec!["error[E0425]: missing foo (src/lib.rs:99:18)".into()],
        }];
        let c = vec![CheckOutcome {
            name: "clippy".into(),
            ok: false,
            summary: "failed".into(),
            errors: vec!["error[E0308]: missing foo (src/lib.rs:12:5)".into()],
        }];
        assert_eq!(compute_error_fingerprint(&a), compute_error_fingerprint(&b));
        assert_ne!(compute_error_fingerprint(&a), compute_error_fingerprint(&c));
    }

    #[test]
    fn derive_repair_hints_covers_v3_rules() {
        let checks = vec![
            CheckOutcome {
                name: "clippy".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec![
                    "error[E0038]: trait is not dyn compatible".into(),
                    "error[E0308]: mismatched types".into(),
                    "error: clippy::too_many_lines".into(),
                ],
            },
            CheckOutcome {
                name: "migrations".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec!["[MIGRATION ERROR] DROP TABLE in up()".into()],
            },
            CheckOutcome {
                name: "openapi_drift".into(),
                ok: false,
                summary: "failed".into(),
                errors: vec!["[OPENAPI DRIFT] contracts/openapi/api-gateway.json changed".into()],
            },
        ];
        let hints = derive_repair_hints(&checks);
        let codes: Vec<&str> = hints.iter().map(|h| h.code.as_str()).collect();
        for expected in [
            "DYN_COMPAT",
            "TYPE_MISMATCH",
            "TOO_MANY_LINES",
            "MIGRATION_DESTRUCTIVE",
            "OPENAPI_DRIFT",
        ] {
            assert!(
                codes.contains(&expected),
                "missing repair hint '{expected}' in {codes:?}"
            );
        }
    }
}
