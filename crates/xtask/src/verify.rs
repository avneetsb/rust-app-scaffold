//! Compact verifier with deterministic error fingerprinting and actionable `--repair-hints`.

use serde::Serialize;
use std::collections::HashSet;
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
        run_check(
            root,
            "env_sync",
            "cargo",
            &["factory", "env-sync", "--check"],
            max_errors,
        ),
        run_check(
            root,
            "migrations",
            "cargo",
            &["factory", "check-migrations"],
            max_errors,
        ),
        run_check(
            root,
            "fmt",
            "cargo",
            &["fmt", "--all", "--", "--check"],
            max_errors,
        ),
        run_check(
            root,
            "clippy",
            "cargo",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--message-format=short",
                "--",
                "-D",
                "warnings",
            ],
            max_errors,
        ),
        run_check(
            root,
            "test",
            "cargo",
            &["test", "--workspace", "--quiet"],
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
                "npm run typecheck && npm run lint",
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

fn snapshot_openapi_dir(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut map = std::collections::BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "json")
            && let Some(name) = p.file_name().and_then(|n| n.to_str())
            && let Ok(bytes) = std::fs::read(&p)
        {
            map.insert(name.to_string(), bytes);
        }
    }
    map
}

fn check_openapi_drift(root: &Path, max_errors: usize) -> CheckOutcome {
    let dir = root.join("contracts/openapi");
    let before = snapshot_openapi_dir(&dir);
    let out = Command::new("cargo")
        .args(["factory", "openapi-export"])
        .current_dir(root)
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let after = snapshot_openapi_dir(&dir);
            let mut drifted = Vec::new();
            for (name, after_bytes) in &after {
                if before.get(name) != Some(after_bytes) {
                    drifted.push(format!(
                        "[OPENAPI DRIFT] contracts/openapi/{name} changed after openapi-export"
                    ));
                }
            }
            for name in before.keys() {
                if !after.contains_key(name) {
                    drifted.push(format!(
                        "[OPENAPI DRIFT] contracts/openapi/{name} was removed by openapi-export"
                    ));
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
                drifted.truncate(max_errors);
                CheckOutcome {
                    name: "openapi_drift".to_string(),
                    ok: false,
                    summary: format!("{} contract(s) drifted", drifted.len()),
                    errors: drifted,
                }
            }
        }
        Ok(o) => {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            CheckOutcome {
                name: "openapi_drift".to_string(),
                ok: false,
                summary: format!("failed (exit {:?})", o.status.code()),
                errors: extract_actionable_lines(&combined, max_errors),
            }
        }
        Err(err) => CheckOutcome {
            name: "openapi_drift".to_string(),
            ok: false,
            summary: format!("spawn error: {err}"),
            errors: vec![err.to_string()],
        },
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
                || l.contains("[ARCH ERROR]")
                || l.contains("[DOCS ERROR]")
                || l.contains("[DOCS-FRESHNESS ERROR]")
                || l.contains("[ENV-SYNC DRIFT]")
                || l.contains("[LIFECYCLE ERROR]")
                || l.contains("[MIGRATION ERROR]")
                || l.contains("[OPENAPI DRIFT]")
                || l.contains("FAILED")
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

/// Compute a deterministic FNV-1a fingerprint ignoring line/column numbers so repeated
/// identical failures trigger 2-strike escalation reliably.
#[must_use]
pub fn compute_error_fingerprint(checks: &[CheckOutcome]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for chk in checks.iter().filter(|c| !c.ok) {
        hash_bytes(&mut hash, chk.name.as_bytes());
        hash_bytes(&mut hash, b"\n");
        for line in chk.errors.iter().take(5) {
            let normalized: String = line.chars().filter(|c| !c.is_ascii_digit()).collect();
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
            None,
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
    fn fingerprint_is_stable_across_line_number_shifts() {
        let a = vec![CheckOutcome {
            name: "clippy".into(),
            ok: false,
            summary: "failed".into(),
            errors: vec!["src/lib.rs:12:5: error[E0425]: missing foo".into()],
        }];
        let b = vec![CheckOutcome {
            name: "clippy".into(),
            ok: false,
            summary: "failed".into(),
            errors: vec!["src/lib.rs:99:18: error[E0425]: missing foo".into()],
        }];
        assert_eq!(compute_error_fingerprint(&a), compute_error_fingerprint(&b));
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
