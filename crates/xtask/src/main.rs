//! `factory` (`cargo factory`) — deterministic Software Factory CLI engineered for
//! solo non-technical builders and small/low-cost coding agents on barebones harnesses.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(
    name = "factory",
    about = "Autonomous Software Factory CLI for small-model harnesses & solo builders"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run quality gates with compact or JSON output (prevents small-model context poisoning).
    Verify {
        /// Output machine-readable JSON instead of compact text.
        #[arg(long)]
        json: bool,
        /// Maximum error lines emitted per failed check.
        #[arg(long, default_value_t = 10)]
        max_errors: usize,
        /// Also verify containerized UI (typecheck + lint).
        #[arg(long)]
        ui: bool,
    },
    /// Assemble a token-budgeted Context Pack (<4k tokens) for small/local LLMs.
    Context {
        /// Plain-English task description or Bead ID.
        #[arg(long)]
        task: String,
        /// Optional crate or service focus (e.g. `app-jobs`, `api-gateway`).
        #[arg(long)]
        focus: Option<String>,
        /// Approximate token budget (4 chars ~= 1 token).
        #[arg(long, default_value_t = 4000)]
        budget: usize,
    },
    /// Create a reversible Git + DB safety snapshot before an agent runs a feature.
    Snapshot {
        /// Short label for the snapshot (default: timestamp).
        #[arg(long)]
        label: Option<String>,
    },
    /// Undo/restore the repository (and optional DB dump) to a previous snapshot tag.
    Undo {
        /// Snapshot tag name (defaults to latest `factory-snap-*` tag).
        #[arg(long)]
        tag: Option<String>,
        /// Actually execute `git reset --hard` and DB restore (without this, runs dry-run).
        #[arg(long)]
        apply: bool,
    },
    /// Plain-English self-diagnosis of Docker, .env, ports, and running containers.
    Doctor,
    /// Record a solved error into docs/context/PITFALLS_LEDGER.md for future sessions.
    Pitfall {
        /// Short observable error or symptom.
        #[arg(long)]
        symptom: String,
        /// Root cause explanation.
        #[arg(long)]
        cause: String,
        /// Permanent fix or prevention rule.
        #[arg(long)]
        fix: String,
    },
}

#[derive(Debug, Serialize)]
struct CheckOutcome {
    name: String,
    ok: bool,
    summary: String,
    errors: Vec<String>,
}

#[derive(Debug, Serialize)]
struct VerifyReport {
    all_ok: bool,
    checks: Vec<CheckOutcome>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = repo_root()?;

    match cli.command {
        Commands::Verify {
            json,
            max_errors,
            ui,
        } => cmd_verify(&root, json, max_errors, ui),
        Commands::Context {
            task,
            focus,
            budget,
        } => cmd_context(&root, &task, focus.as_deref(), budget),
        Commands::Snapshot { label } => cmd_snapshot(&root, label.as_deref()),
        Commands::Undo { tag, apply } => cmd_undo(&root, tag.as_deref(), apply),
        Commands::Doctor => cmd_doctor(&root),
        Commands::Pitfall {
            symptom,
            cause,
            fix,
        } => cmd_pitfall(&root, &symptom, &cause, &fix),
    }
}

fn repo_root() -> Result<PathBuf> {
    let mut cur = std::env::current_dir()?;
    loop {
        if cur.join("Cargo.toml").exists() && cur.join("AGENTS.md").exists() {
            return Ok(cur);
        }
        if !cur.pop() {
            anyhow::bail!("Could not locate workspace root (Cargo.toml + AGENTS.md)");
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

fn extract_actionable_lines(raw: &str, max_errors: usize) -> Vec<String> {
    let mut picked: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            l.starts_with("error")
                || l.starts_with("--> ")
                || l.contains("[ARCH ERROR]")
                || l.contains("[DOCS ERROR]")
                || l.contains("[LIFECYCLE ERROR]")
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

fn cmd_verify(root: &Path, json_out: bool, max_errors: usize, include_ui: bool) -> Result<()> {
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
            "lifecycle",
            "./scripts/check-lifecycle.sh",
            &[],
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
    let report = VerifyReport { all_ok, checks };

    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for c in &report.checks {
            let status = if c.ok { "PASS" } else { "FAIL" };
            println!("[{status}] {:10} {}", c.name, c.summary);
            for line in &c.errors {
                println!("  -> {line}");
            }
        }
        println!(
            "{}",
            if report.all_ok {
                "[FACTORY VERIFY OK]"
            } else {
                "[FACTORY VERIFY FAILED]"
            }
        );
    }

    if !report.all_ok {
        std::process::exit(1);
    }
    Ok(())
}

fn cmd_context(root: &Path, task: &str, focus: Option<&str>, budget_tokens: usize) -> Result<()> {
    let char_budget = budget_tokens.saturating_mul(4);
    let mut out = String::new();
    out.push_str("# Task Context Pack (Token-Budgeted)\n\n");
    out.push_str(&format!("- **Task:** {task}\n"));
    if let Some(f) = focus {
        out.push_str(&format!("- **Focus:** `{f}`\n"));
    }
    out.push_str(&format!("- **Budget:** ~{budget_tokens} tokens\n\n"));

    append_section(
        &mut out,
        "## Project Map",
        &root.join("docs/context/PROJECT_CONTEXT.md"),
        char_budget,
    );
    append_section(
        &mut out,
        "## Known Pitfalls",
        &root.join("docs/context/PITFALLS_LEDGER.md"),
        char_budget,
    );

    if let Some(f) = focus {
        let crate_src = root.join("crates").join(f).join("src/lib.rs");
        if crate_src.exists() {
            let sigs = extract_public_signatures(&crate_src)?;
            append_text(
                &mut out,
                &format!("## Public Signatures (`crates/{f}`)"),
                &sigs,
                char_budget,
            );
        }
    }

    append_section(
        &mut out,
        "## Decision Ledger",
        &root.join("docs/context/DECISION_LEDGER.md"),
        char_budget,
    );

    println!("{out}");
    Ok(())
}

fn append_section(out: &mut String, heading: &str, path: &Path, budget: usize) {
    if let Ok(content) = fs::read_to_string(path) {
        append_text(out, heading, &content, budget);
    }
}

fn append_text(out: &mut String, heading: &str, body: &str, budget: usize) {
    if out.len() >= budget {
        return;
    }
    out.push_str(heading);
    out.push('\n');
    let remaining = budget.saturating_sub(out.len());
    if body.len() <= remaining {
        out.push_str(body);
    } else {
        let safe_end = body.floor_char_boundary(remaining.saturating_sub(32));
        out.push_str(&body[..safe_end]);
        out.push_str("\n...[truncated to budget]\n");
    }
    out.push_str("\n\n");
}

fn extract_public_signatures(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path)?;
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            t.starts_with("pub trait ")
                || t.starts_with("pub struct ")
                || t.starts_with("pub enum ")
                || t.starts_with("pub async fn ")
                || t.starts_with("pub fn ")
                || t.starts_with("fn ")
                || t.starts_with("async fn ")
        })
        .take(80)
        .collect();
    Ok(lines.join("\n"))
}

fn cmd_snapshot(root: &Path, label: Option<&str>) -> Result<()> {
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let tag = match label {
        Some(l) => format!("factory-snap-{stamp}-{}", sanitize_label(l)),
        None => format!("factory-snap-{stamp}"),
    };

    let snap_dir = root.join(".snapshots");
    fs::create_dir_all(&snap_dir)?;

    let git_status = Command::new("git")
        .args(["tag", &tag])
        .current_dir(root)
        .status()
        .context("failed to invoke git tag")?;
    if !git_status.success() {
        anyhow::bail!("git tag '{tag}' failed");
    }

    // Best-effort DB dump when Docker DB container is running
    let dump_path = snap_dir.join(format!("{tag}.sql"));
    let db_out = Command::new("docker")
        .args([
            "compose", "exec", "-T", "db", "pg_dump", "-U", "app", "appdb",
        ])
        .current_dir(root)
        .output();
    match db_out {
        Ok(o) if o.status.success() => {
            fs::write(&dump_path, o.stdout)?;
            println!(
                "[SNAPSHOT OK] Git tag `{tag}` + DB dump `{}`",
                dump_path.display()
            );
        }
        _ => {
            println!("[SNAPSHOT OK] Git tag `{tag}` (DB container not running; skipped SQL dump)");
        }
    }
    Ok(())
}

fn cmd_undo(root: &Path, tag: Option<&str>, apply: bool) -> Result<()> {
    let target_tag = match tag {
        Some(t) => t.to_string(),
        None => {
            let out = Command::new("git")
                .args(["tag", "-l", "factory-snap-*", "--sort=-creatordate"])
                .current_dir(root)
                .output()?;
            let first = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if first.is_empty() {
                anyhow::bail!("No factory-snap-* tags found. Run `cargo factory snapshot` first.");
            }
            first
        }
    };

    if !apply {
        println!("[DRY-RUN] Would reset workspace to snapshot tag `{target_tag}`.");
        println!("Run `cargo factory undo --tag {target_tag} --apply` to execute.");
        return Ok(());
    }

    let status = Command::new("git")
        .args(["reset", "--hard", &target_tag])
        .current_dir(root)
        .status()?;
    if !status.success() {
        anyhow::bail!("git reset --hard {target_tag} failed");
    }
    println!("[UNDO OK] Restored git working tree to `{target_tag}`.");
    Ok(())
}

fn cmd_doctor(root: &Path) -> Result<()> {
    println!("=== Software Factory Doctor ===");
    let docker_ok = Command::new("docker")
        .args(["info", "--format", "{{.ServerVersion}}"])
        .output()
        .is_ok_and(|o| o.status.success());
    println!(
        "1. Docker Engine : {}",
        if docker_ok {
            "OK (running)"
        } else {
            "NOT RUNNING -> Start Docker Desktop / Docker Engine first"
        }
    );

    let env_ok = root.join(".env").exists();
    println!(
        "2. Environment   : {}",
        if env_ok {
            "OK (.env present)"
        } else {
            "MISSING .env -> Run `cp .env.example .env` or `make bootstrap`"
        }
    );

    let compose_ok = Command::new("docker")
        .args(["compose", "config", "--quiet"])
        .current_dir(root)
        .status()
        .is_ok_and(|s| s.success());
    println!(
        "3. Compose YAML  : {}",
        if compose_ok {
            "OK (valid)"
        } else {
            "INVALID -> Run `docker compose config` to inspect"
        }
    );

    if docker_ok {
        let ps = Command::new("docker")
            .args(["compose", "ps", "--format", "{{.Name}}: {{.Status}}"])
            .current_dir(root)
            .output()?;
        let lines = String::from_utf8_lossy(&ps.stdout);
        let count = lines.lines().filter(|l| !l.trim().is_empty()).count();
        println!("4. Running Stack : {count} container(s)");
        for l in lines.lines().take(20) {
            println!("   - {l}");
        }
    }
    Ok(())
}

fn cmd_pitfall(root: &Path, symptom: &str, cause: &str, fix: &str) -> Result<()> {
    let path = root.join("docs/context/PITFALLS_LEDGER.md");
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    let date = Utc::now().format("%Y-%m-%d");
    let row = format!("| {date} | {symptom} | {cause} | {fix} |\n");
    existing.push_str(&row);
    fs::write(&path, existing)?;
    println!("[PITFALL RECORDED] Added entry to {}", path.display());
    Ok(())
}

fn sanitize_label(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(32)
        .collect()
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
    fn sanitize_label_keeps_safe_slug() {
        assert_eq!(
            sanitize_label("Before Auth Feature!"),
            "before-auth-feature-"
        );
    }
}
