//! `factory` (`cargo factory`) — deterministic Software Factory CLI engineered for
//! solo non-technical builders and small/low-cost coding agents on barebones harnesses.

#![allow(clippy::print_stdout, clippy::print_stderr)]

mod context;
mod graph;
mod mcp;
mod migrations_lint;
mod patch;
mod tx;
mod verify;

use xtask::{compiler, spec};

use anyhow::{Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::collections::BTreeSet;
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
        /// Include actionable single-step repair hints in text output (always included in --json).
        #[arg(long)]
        repair_hints: bool,
        /// Maximum error lines emitted per failed check.
        #[arg(long, default_value_t = 10)]
        max_errors: usize,
        /// Fast inner-loop mode (skips benches and cargo-deny).
        #[arg(long)]
        fast: bool,
        /// Also verify containerized UI (typecheck + lint).
        #[arg(long)]
        ui: bool,
    },
    /// Generate an Argon2id PHC password hash for `OWNER_PASSWORD_HASH`.
    HashPassword {
        /// Plaintext password to hash.
        #[arg(long)]
        password: String,
    },
    /// Assemble a token-budgeted AST v4 Context Pack (<4k tokens) for small/local LLMs.
    Context {
        /// Plain-English task description or Bead ID.
        #[arg(long)]
        task: String,
        /// Optional crate, service, or `ui` focus (e.g. `app-jobs`, `api-gateway`, `ui`).
        #[arg(long)]
        focus: Option<String>,
        /// Approximate token budget (4 chars ~= 1 token).
        #[arg(long, default_value_t = 4000)]
        budget: usize,
        /// Output structured JSON bundle instead of Markdown.
        #[arg(long)]
        json: bool,
        /// Omit matching golden exemplar section.
        #[arg(long)]
        no_exemplars: bool,
    },
    /// Pure-Rust workspace dependency and symbol impact analyzer.
    Graph {
        /// Symbol identifier to scan for definitions and references.
        #[arg(long)]
        symbol: Option<String>,
        /// Package/crate name to inspect dependencies and transitive dependents.
        #[arg(long = "crate")]
        package: Option<String>,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Atomic Git worktree transaction manager for safe autonomous agent edits.
    Tx {
        #[command(subcommand)]
        action: TxAction,
    },
    /// Run zero-dependency stdio MCP v3 (JSON-RPC 2.0) server exposing 22 factory tools.
    Mcp,
    /// Remove a previously compiled FeatureSpec's generated files and anchor blocks.
    Uncompile {
        /// Path to the `FeatureSpec` YAML file.
        #[arg(long)]
        spec: PathBuf,
        /// Actually delete generated files and strip anchor blocks (dry-run otherwise).
        #[arg(long)]
        apply: bool,
    },
    /// Apply a forgiving, atomic search-replace patch to a single file inside the workspace.
    Patch {
        /// Relative file path inside the workspace.
        #[arg(long)]
        file: String,
        /// Exact or whitespace-trimmed text block to replace.
        #[arg(long)]
        find: String,
        /// Replacement text block.
        #[arg(long)]
        replace: String,
        /// Preview match strategy and line number without writing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Analyze SeaORM migrations (`up()`) for destructive SQL operations.
    CheckMigrations {
        /// Emit machine-readable JSON report.
        #[arg(long)]
        json: bool,
        /// Treat warnings as errors.
        #[arg(long)]
        strict: bool,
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
    /// Export offline OpenAPI 3.1 contracts from all HTTP microservices into contracts/openapi/.
    OpenapiExport,
    /// Generate @generated TypeScript types in ui/src/generated/ from contracts/openapi/ via Docker.
    CodegenTs,
    /// Deterministically scaffold a hexagonal JobHandler + unit test stub (zero LLM boilerplate).
    ScaffoldJob {
        /// Snake-case job name (e.g. `nightly_summary`).
        #[arg(long)]
        name: String,
        /// Print generated file without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Validate declarative FeatureSpec YAML/JSON files (`specs/schema.json`).
    ValidateSpec {
        /// Path to a single spec file.
        #[arg(long)]
        spec: Option<PathBuf>,
        /// Validate all specs discovered under `specs/`.
        #[arg(long)]
        all: bool,
        /// Emit machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Compile a declarative FeatureSpec into full-stack code (dry-run by default; pass --apply).
    Generate {
        /// Path to the FeatureSpec YAML/JSON file.
        #[arg(long)]
        spec: PathBuf,
        /// Actually write files and patch anchors (default is dry-run).
        #[arg(long)]
        apply: bool,
        /// Comma-separated layer subset (migration,db,api,job,ui).
        #[arg(long)]
        only: Option<String>,
    },
    /// Deterministically scaffold a thin, observable OpenAPI 3.1 microservice.
    ScaffoldService {
        /// Kebab-case service name (e.g. `billing`).
        #[arg(long)]
        name: String,
        /// Internal HTTP port (e.g. `3005`).
        #[arg(long)]
        port: u16,
        /// Ingress route prefix (e.g. `/billing`).
        #[arg(long)]
        route: String,
        /// Actually write files and patch anchors (default is dry-run).
        #[arg(long)]
        apply: bool,
    },
    /// Deterministically scaffold a hexagonal port adapter stub.
    ScaffoldAdapter {
        /// Port crate (`auth`, `storage`, `notify`, `cache`, `events`, `ml`).
        #[arg(long)]
        port: String,
        /// Snake-case adapter name (e.g. `telegram`).
        #[arg(long)]
        name: String,
        /// Actually write file (default is dry-run).
        #[arg(long)]
        apply: bool,
    },
    /// Deterministically scaffold a standalone `shadcn/ui` page wired into `ui/src/App.tsx`.
    ScaffoldUiPage {
        /// Snake-case page identifier (e.g. `analytics`).
        #[arg(long)]
        name: String,
        /// Display title (e.g. `Analytics`).
        #[arg(long)]
        title: String,
        /// Actually write files and patch anchors (default is dry-run).
        #[arg(long)]
        apply: bool,
    },
    /// Deterministically scaffold a reversible SeaORM migration (or full stack with --full-stack).
    ScaffoldEntity {
        /// Snake-case singular entity name (e.g. `expense`).
        #[arg(long)]
        name: String,
        /// Comma-separated `field:type` specs (types: string,text,i64,f64,bool,uuid,date,timestamp,json).
        #[arg(long)]
        fields: String,
        /// Generate migration, DB repo, API routes, and UI view via the spec compiler.
        #[arg(long)]
        full_stack: bool,
        /// Print generated output without writing to disk.
        #[arg(long)]
        dry_run: bool,
    },
    /// Non-destructively sync missing active keys from .env.example into .env.
    EnvSync {
        /// Check for drift without modifying .env (exits non-zero when keys are missing).
        #[arg(long)]
        check: bool,
        /// With --check, fail if .env does not exist (default allows missing .env in CI).
        #[arg(long)]
        require_env: bool,
    },
}

#[derive(Subcommand)]
enum TxAction {
    /// Open an isolated worktree transaction at `.factory-tx/<name>`.
    Begin {
        /// Transaction slug (`^[a-z0-9][a-z0-9_-]{0,31}$`).
        name: String,
        /// Fetch `origin main` first and branch from `origin/main` when available.
        #[arg(long)]
        from_origin: bool,
    },
    /// List open worktree transactions and dirty file counts.
    Status,
    /// Verify, commit, merge into base branch, and remove the transaction worktree.
    Commit {
        /// Transaction slug.
        name: String,
        /// Commit message.
        #[arg(long, short)]
        message: String,
        /// Skip policy-proxy and fast verification checks (use with care).
        #[arg(long)]
        skip_verify: bool,
        /// Permit local merge into `main` (refused by default under strict PR-only rulesets).
        #[arg(long)]
        allow_local_main: bool,
    },
    /// Verify, push `tx/<name>`, and open/update a GitHub pull request targeting `main`.
    Pr {
        /// Transaction slug.
        name: String,
        /// Conventional Commit pull request title.
        #[arg(long)]
        title: String,
        /// Optional pull request body markdown.
        #[arg(long)]
        body: Option<String>,
        /// Open pull request as draft.
        #[arg(long)]
        draft: bool,
        /// Enable GitHub auto-merge (squash + delete branch).
        #[arg(long)]
        auto_merge: bool,
        /// Skip policy-proxy and fast verification checks before pushing.
        #[arg(long)]
        skip_verify: bool,
    },
    /// Fetch `origin main` and rebase `tx/<name>` onto `origin/main`.
    Sync {
        /// Transaction slug.
        name: String,
    },
    /// Remove orphaned, merged, or closed worktree transactions.
    Gc,
    /// Abort and remove a transaction worktree and temporary branch.
    Abort {
        /// Transaction slug.
        name: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = work_root()?;
    let primary_root = tx_root().unwrap_or_else(|_| root.clone());

    match cli.command {
        Commands::Verify {
            json,
            repair_hints,
            max_errors,
            fast,
            ui,
        } => cmd_verify(&root, json, repair_hints, max_errors, fast, ui),
        Commands::HashPassword { password } => {
            let hash = app_auth::hash_password(&password)?;
            println!("{hash}");
            Ok(())
        }
        Commands::Context {
            task,
            focus,
            budget,
            json,
            no_exemplars,
        } => {
            let bundle = context::build_context(
                &root,
                &context::ContextRequest {
                    task: &task,
                    focus: focus.as_deref(),
                    budget_tokens: budget,
                    include_exemplars: !no_exemplars,
                },
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&bundle)?);
            } else {
                println!("{}", bundle.to_markdown());
            }
            Ok(())
        }
        Commands::Graph {
            symbol,
            package,
            json,
        } => cmd_graph(&root, symbol.as_deref(), package.as_deref(), json),
        Commands::Tx { action } => match action {
            TxAction::Begin { name, from_origin } => {
                let rec = tx::tx_begin_with_origin(&primary_root, &name, from_origin)?;
                println!("{}", serde_json::to_string_pretty(&rec)?);
                Ok(())
            }
            TxAction::Status => {
                let list = tx::tx_status(&primary_root)?;
                println!("{}", serde_json::to_string_pretty(&list)?);
                Ok(())
            }
            TxAction::Commit {
                name,
                message,
                skip_verify,
                allow_local_main,
            } => {
                let sha = tx::tx_commit(
                    &primary_root,
                    &name,
                    &message,
                    skip_verify,
                    allow_local_main,
                )?;
                println!("[TX COMMIT OK] Merged '{name}' ({sha})");
                Ok(())
            }
            TxAction::Pr {
                name,
                title,
                body,
                draft,
                auto_merge,
                skip_verify,
            } => {
                let url = tx::tx_pr(
                    &primary_root,
                    &name,
                    &tx::TxPrOptions {
                        title: &title,
                        body: body.as_deref(),
                        draft,
                        auto_merge,
                        skip_verify,
                    },
                )?;
                println!("[TX PR OK] {url}");
                Ok(())
            }
            TxAction::Sync { name } => {
                let sha = tx::tx_sync(&primary_root, &name)?;
                println!("[TX SYNC OK] Rebased '{name}' onto origin/main ({sha})");
                Ok(())
            }
            TxAction::Gc => {
                let cleaned = tx::tx_gc(&primary_root)?;
                println!("{}", serde_json::to_string_pretty(&cleaned)?);
                Ok(())
            }
            TxAction::Abort { name } => {
                tx::tx_abort(&primary_root, &name)?;
                println!("[TX ABORT OK] Removed '{name}'");
                Ok(())
            }
        },
        Commands::Mcp => mcp::run_stdio_server(&primary_root),
        Commands::Uncompile {
            spec: spec_path,
            apply,
        } => {
            let parsed = spec::parse_spec_file(&spec_path)?;
            spec::validate_spec(&parsed)?;
            let actions = compiler::uncompile_entity_spec(&root, &parsed, !apply)?;
            for line in actions {
                println!("{line}");
            }
            Ok(())
        }
        Commands::Patch {
            file,
            find,
            replace,
            dry_run,
        } => {
            let res = patch::apply_search_replace(&root, &file, &find, &replace, dry_run)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
            Ok(())
        }
        Commands::CheckMigrations { json, strict } => {
            let report = migrations_lint::lint_migrations(&root)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "[CHECK-MIGRATIONS] scanned {} file(s): {} error(s), {} warning(s)",
                    report.files_scanned, report.error_count, report.warning_count
                );
                for f in &report.findings {
                    let tag = match f.severity {
                        migrations_lint::MigrationSeverity::Error => "[MIGRATION ERROR]",
                        migrations_lint::MigrationSeverity::Warning => "[MIGRATION WARN]",
                    };
                    println!("  {tag} {}:{} ({}) — {}", f.file, f.line, f.rule, f.message);
                }
            }
            if report.error_count > 0 || (strict && report.warning_count > 0) {
                anyhow::bail!("migration safety check failed");
            }
            Ok(())
        }
        Commands::Snapshot { label } => cmd_snapshot(&root, label.as_deref()),
        Commands::Undo { tag, apply } => cmd_undo(&root, tag.as_deref(), apply),
        Commands::Doctor => cmd_doctor(&root),
        Commands::Pitfall {
            symptom,
            cause,
            fix,
        } => cmd_pitfall(&root, &symptom, &cause, &fix),
        Commands::OpenapiExport => cmd_openapi_export(&root),
        Commands::CodegenTs => cmd_codegen_ts(&root),
        Commands::ScaffoldJob { name, dry_run } => cmd_scaffold_job(&root, &name, dry_run),
        Commands::ValidateSpec { spec, all, json } => {
            cmd_validate_spec(&root, spec.as_deref(), all, json)
        }
        Commands::Generate { spec, apply, only } => {
            cmd_generate(&root, &spec, !apply, only.as_deref())
        }
        Commands::ScaffoldService {
            name,
            port,
            route,
            apply,
        } => {
            for line in compiler::scaffold_service(&root, &name, port, &route, !apply)? {
                println!("{line}");
            }
            Ok(())
        }
        Commands::ScaffoldAdapter { port, name, apply } => {
            for line in compiler::scaffold_adapter(&root, &port, &name, !apply)? {
                println!("{line}");
            }
            Ok(())
        }
        Commands::ScaffoldUiPage { name, title, apply } => {
            for line in compiler::scaffold_ui_page(&root, &name, &title, !apply)? {
                println!("{line}");
            }
            Ok(())
        }
        Commands::ScaffoldEntity {
            name,
            fields,
            full_stack,
            dry_run,
        } => {
            if full_stack {
                cmd_scaffold_entity_full_stack(&root, &name, &fields, dry_run)
            } else {
                cmd_scaffold_entity(&root, &name, &fields, dry_run)
            }
        }
        Commands::EnvSync { check, require_env } => cmd_env_sync(&root, check, require_env),
    }
}

fn work_root() -> Result<PathBuf> {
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

/// Resolve the primary repository root (parent of `--git-common-dir`) so `cargo factory tx`
/// commands work identically whether executed from the main checkout or inside `.factory-tx/<slug>`.
fn tx_root() -> Result<PathBuf> {
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        && out.status.success()
    {
        let common_dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if let Some(parent) = common_dir.parent()
            && parent.join("Cargo.toml").exists()
        {
            return Ok(parent.to_path_buf());
        }
    }
    work_root()
}

fn cmd_graph(
    root: &Path,
    symbol: Option<&str>,
    package: Option<&str>,
    json_out: bool,
) -> Result<()> {
    if let Some(sym) = symbol {
        let report = graph::symbol_impact(root, sym)?;
        if json_out {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            println!(
                "=== Symbol Impact: `{}` ===\nDefinitions: {}\nReferences : {}\nDirect pkgs: {}\nTransitive : {}",
                report.query,
                report.definitions.len(),
                report.references.len(),
                report.direct_packages.join(", "),
                report.transitive_dependents.join(", ")
            );
            for d in &report.definitions {
                println!("  DEF {}:{}  {}", d.file, d.line, d.snippet);
            }
            for r in report.references.iter().take(25) {
                println!("  REF {}:{}  {}", r.file, r.line, r.snippet);
            }
        }
        return Ok(());
    }
    let g = graph::build_workspace_graph(root)?;
    if let Some(pkg) = package {
        let deps = g.dependencies.get(pkg).cloned().unwrap_or_default();
        let rev = g.dependents.get(pkg).cloned().unwrap_or_default();
        let trans = graph::transitive_dependents(&g, &[pkg.to_string()]);
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "package": pkg,
                    "dependencies": deps,
                    "direct_dependents": rev,
                    "transitive_dependents": trans,
                }))?
            );
        } else {
            println!(
                "=== Package Graph: `{pkg}` ===\nDependencies         : {}\nDirect dependents    : {}\nTransitive dependents: {}",
                deps.join(", "),
                rev.join(", "),
                trans.join(", ")
            );
        }
        return Ok(());
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&g)?);
    } else {
        for (pkg, deps) in &g.dependencies {
            println!("{pkg:20} -> [{}]", deps.join(", "));
        }
    }
    Ok(())
}

fn cmd_verify(
    root: &Path,
    json_out: bool,
    show_hints: bool,
    max_errors: usize,
    fast: bool,
    include_ui: bool,
) -> Result<()> {
    let report = verify::run_verify(root, max_errors, fast, include_ui);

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
        if show_hints && !report.repair_hints.is_empty() {
            println!("Repair hints (fingerprint={}):", report.error_fingerprint);
            for hint in &report.repair_hints {
                let card = hint
                    .card
                    .as_deref()
                    .map_or_else(String::new, |c| format!(" [card: {c}]"));
                println!("  HINT [{}]: {}{card}", hint.code, hint.action);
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
        #[allow(clippy::exit)]
        std::process::exit(1);
    }
    Ok(())
}

pub(crate) fn cmd_snapshot(root: &Path, label: Option<&str>) -> Result<()> {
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

    // Best-effort DB dump when Docker DB container is running (uses container env vars).
    let dump_path = snap_dir.join(format!("{tag}.dump"));
    let db_out = Command::new("docker")
        .args([
            "compose",
            "exec",
            "-T",
            "db",
            "sh",
            "-c",
            "pg_dump -U \"$POSTGRES_USER\" -Fc \"$POSTGRES_DB\"",
        ])
        .current_dir(root)
        .output();
    match db_out {
        Ok(o) if o.status.success() && !o.stdout.is_empty() => {
            fs::write(&dump_path, o.stdout)?;
            println!(
                "[SNAPSHOT OK] Git tag `{tag}` + DB dump `{}`",
                dump_path.display()
            );
        }
        _ => {
            println!("[SNAPSHOT OK] Git tag `{tag}` (DB container not running; skipped DB dump)");
        }
    }
    Ok(())
}

fn cmd_undo(root: &Path, tag: Option<&str>, apply: bool) -> Result<()> {
    let target_tag = match tag {
        Some(t) => validate_snapshot_tag(t)?,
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
            validate_snapshot_tag(&first)?
        }
    };

    let dump_path = root.join(".snapshots").join(format!("{target_tag}.dump"));
    if !apply {
        println!("[DRY-RUN] Would reset workspace to snapshot tag `{target_tag}`.");
        if dump_path.exists() {
            println!("[DRY-RUN] Would restore DB dump `{}`.", dump_path.display());
        }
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
    if dump_path.exists() {
        let dump_bytes = fs::read(&dump_path)?;
        let mut child = Command::new("docker")
            .args([
                "compose",
                "exec",
                "-T",
                "db",
                "sh",
                "-c",
                "pg_restore -U \"$POSTGRES_USER\" -d \"$POSTGRES_DB\" --clean --if-exists",
            ])
            .stdin(std::process::Stdio::piped())
            .current_dir(root)
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(&dump_bytes)?;
        }
        let restore_status = child.wait()?;
        if !restore_status.success() {
            anyhow::bail!(
                "DB restore from '{}' failed (exit {restore_status}); git working tree was reset to '{target_tag}'",
                dump_path.display()
            );
        }
        println!("[UNDO OK] Restored DB from `{}`.", dump_path.display());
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

    let env_path = root.join(".env");
    let example_path = root.join(".env.example");
    if env_path.exists() {
        let missing = compute_missing_env_entries(&example_path, &env_path)?;
        if missing.is_empty() {
            println!("2. Environment   : OK (.env present and synced with .env.example)");
        } else {
            let keys: Vec<String> = missing.iter().map(|(k, _)| k.clone()).collect();
            println!(
                "2. Environment   : DRIFT ({} missing key(s) vs .env.example: {}) -> Run `cargo factory env-sync`",
                keys.len(),
                keys.join(", ")
            );
        }
    } else {
        println!(
            "2. Environment   : MISSING .env -> Run `cargo factory env-sync` or `make bootstrap`"
        );
    }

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

fn escape_markdown_cell(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ").replace('|', "\\|")
}

/// Safely append an escaped pitfall entry to `docs/context/PITFALLS_LEDGER.md`.
pub(crate) fn append_pitfall(
    root: &Path,
    symptom: &str,
    cause: &str,
    fix: &str,
) -> Result<PathBuf> {
    let path = root.join("docs/context/PITFALLS_LEDGER.md");
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    if !existing.is_empty() && !existing.ends_with('\n') {
        existing.push('\n');
    }
    let date = Utc::now().format("%Y-%m-%d");
    let row = format!(
        "| {date} | {} | {} | {} |\n",
        escape_markdown_cell(symptom.trim()),
        escape_markdown_cell(cause.trim()),
        escape_markdown_cell(fix.trim()),
    );
    existing.push_str(&row);
    fs::write(&path, existing)?;
    Ok(path)
}

fn cmd_pitfall(root: &Path, symptom: &str, cause: &str, fix: &str) -> Result<()> {
    let path = append_pitfall(root, symptom, cause, fix)?;
    println!("[PITFALL RECORDED] Added entry to {}", path.display());
    Ok(())
}

fn validate_snapshot_tag(raw: &str) -> Result<String> {
    let s = raw.trim();
    if !s.starts_with("factory-snap-")
        || s.len() > 80
        || !s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_' || b == b'.'
        })
    {
        anyhow::bail!(
            "invalid snapshot tag '{s}': must start with 'factory-snap-' and contain only [a-z0-9._-]"
        );
    }
    Ok(s.to_string())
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

fn cmd_openapi_export(root: &Path) -> Result<()> {
    let out_dir = root.join("contracts/openapi");
    fs::create_dir_all(&out_dir)?;

    let mut services = Vec::new();
    let services_dir = root.join("services");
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

    for svc in services {
        let out = Command::new("cargo")
            .args(["run", "--quiet", "--bin", &svc, "--", "--dump-openapi"])
            .current_dir(root)
            .output()
            .with_context(|| format!("failed to export OpenAPI for {svc}"))?;
        if !out.status.success() {
            anyhow::bail!(
                "OpenAPI dump failed for {svc}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let dest = out_dir.join(format!("{svc}.json"));
        fs::write(&dest, out.stdout)?;
        println!("[OPENAPI OK] Wrote {}", dest.display());
    }
    Ok(())
}

#[derive(Debug, Serialize)]
struct SpecValidationReport {
    file: String,
    ok: bool,
    warnings: Vec<String>,
    error: Option<String>,
}

fn cmd_validate_spec(root: &Path, spec_path: Option<&Path>, all: bool, json: bool) -> Result<()> {
    let targets: Vec<PathBuf> = if let Some(p) = spec_path {
        vec![if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }]
    } else if all {
        compiler::discover_spec_files(root)
    } else {
        anyhow::bail!("pass either --spec <path> or --all");
    };

    let mut reports = Vec::with_capacity(targets.len());
    let mut any_failed = false;
    for path in targets {
        let label = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        match spec::parse_spec_file(&path).and_then(|s| spec::validate_spec(&s)) {
            Ok(warnings) => reports.push(SpecValidationReport {
                file: label,
                ok: true,
                warnings,
                error: None,
            }),
            Err(err) => {
                any_failed = true;
                reports.push(SpecValidationReport {
                    file: label,
                    ok: false,
                    warnings: Vec::new(),
                    error: Some(err.to_string()),
                });
            }
        }
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&reports)?);
    } else {
        for r in &reports {
            if r.ok {
                println!("[SPEC OK] {}", r.file);
                for w in &r.warnings {
                    println!("  warn: {w}");
                }
            } else {
                eprintln!(
                    "[SPEC FAIL] {}: {}",
                    r.file,
                    r.error.as_deref().unwrap_or("unknown")
                );
            }
        }
    }

    if any_failed {
        #[allow(clippy::exit)]
        std::process::exit(1);
    }
    Ok(())
}

fn cmd_generate(root: &Path, spec_path: &Path, dry_run: bool, only: Option<&str>) -> Result<()> {
    let full_path = if spec_path.is_absolute() {
        spec_path.to_path_buf()
    } else {
        root.join(spec_path)
    };
    let parsed = spec::parse_spec_file(&full_path)?;
    let warnings = spec::validate_spec(&parsed)?;
    for w in warnings {
        eprintln!("[SPEC WARN] {w}");
    }
    let layer_filter = only.map(|raw| {
        raw.split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect::<BTreeSet<_>>()
    });
    let opts = compiler::GenerateOptions {
        dry_run,
        only: layer_filter,
    };
    for line in compiler::compile_entity_spec(root, &parsed, &opts)? {
        println!("{line}");
    }
    if dry_run {
        println!("[NEXT] Re-run with --apply to write files and patch anchors.");
    } else {
        println!(
            "[GENERATE OK] Compiled '{}' — run `make contracts` and `cargo factory verify --fast --json`.",
            parsed.entity
        );
    }
    Ok(())
}

fn cmd_scaffold_entity_full_stack(
    root: &Path,
    name: &str,
    fields: &str,
    dry_run: bool,
) -> Result<()> {
    let mut parsed_fields = Vec::new();
    for raw in fields.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut parts = raw.splitn(2, ':');
        let col = spec::validate_snake_ident(parts.next().unwrap_or("value"), "column name")?;
        let ty = match parts.next().unwrap_or("string").trim() {
            "text" => spec::FieldType::Text,
            "i64" => spec::FieldType::I64,
            "f64" => spec::FieldType::F64,
            "bool" => spec::FieldType::Bool,
            "uuid" => spec::FieldType::Uuid,
            "date" => spec::FieldType::Date,
            "timestamp" => spec::FieldType::Timestamp,
            "json" => spec::FieldType::Json,
            _ => spec::FieldType::String,
        };
        parsed_fields.push(spec::FieldSpec {
            name: col,
            field_type: ty,
            nullable: false,
            unique: false,
            indexed: false,
            default: None,
            max_len: None,
            references: None,
            values: Vec::new(),
        });
    }
    let entity_spec = spec::FeatureSpec {
        version: 1,
        entity: name.trim().to_string(),
        table: None,
        description: format!("Scaffolded full-stack entity '{name}'"),
        fields: parsed_fields,
        searchable: false,
        embeddable: false,
        workflow: None,
        api: spec::ApiSpec::default(),
        jobs: Vec::new(),
        ui: spec::UiSpec::default(),
    };
    spec::validate_spec(&entity_spec)?;
    let opts = compiler::GenerateOptions {
        dry_run,
        only: None,
    };
    for line in compiler::compile_entity_spec(root, &entity_spec, &opts)? {
        println!("{line}");
    }
    Ok(())
}

fn cmd_codegen_ts(root: &Path) -> Result<()> {
    let contracts_dir = root.join("contracts/openapi");
    if !contracts_dir.exists() {
        cmd_openapi_export(root)?;
    }
    let gen_dir = root.join("ui/src/generated");
    fs::create_dir_all(&gen_dir)?;

    let mount = format!("{}:/work", root.display());
    let script = r#"
set -e
BIN="/work/ui/node_modules/.bin/openapi-typescript"
for spec in /work/contracts/openapi/*.json; do
  base=$(basename "$spec" .json)
  out="/work/ui/src/generated/${base}.d.ts"
  echo "// @generated — DO NOT EDIT. Regenerate via \`cargo factory codegen-ts\`." > "$out"
  if [ -x "$BIN" ]; then
    "$BIN" "$spec" >> "$out"
  else
    npx --yes openapi-typescript@7.6.1 "$spec" >> "$out"
  fi
  chmod 0644 "$out"
done
"#;
    let status = Command::new("docker")
        .args([
            "run",
            "--rm",
            "-v",
            &mount,
            "-w",
            "/work",
            "node:22-alpine",
            "sh",
            "-c",
            script,
        ])
        .current_dir(root)
        .status()
        .context("failed to run containerized openapi-typescript")?;
    if !status.success() {
        anyhow::bail!("openapi-typescript codegen failed inside node:22-alpine");
    }
    println!("[CODEGEN TS OK] Generated TypeScript OpenAPI types in ui/src/generated/");
    Ok(())
}

fn to_pascal(snake: &str) -> String {
    snake
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn validate_snake_ident(raw: &str, label: &str) -> Result<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 48 {
        anyhow::bail!("{label} '{s}' must be 1..=48 characters");
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap_or('_');
    if !first.is_ascii_lowercase()
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        anyhow::bail!("{label} '{s}' must match ^[a-z][a-z0-9_]*$");
    }
    Ok(s.to_string())
}

fn pluralize(singular: &str) -> String {
    if singular.ends_with('y')
        && !singular.ends_with("ay")
        && !singular.ends_with("ey")
        && !singular.ends_with("oy")
    {
        format!("{}ies", &singular[..singular.len() - 1])
    } else if singular.ends_with('s') || singular.ends_with('x') {
        format!("{singular}es")
    } else {
        format!("{singular}s")
    }
}

fn cmd_scaffold_job(root: &Path, name: &str, dry_run: bool) -> Result<()> {
    let name = validate_snake_ident(name, "job name")?;
    let pascal = to_pascal(&name);
    let code = format!(
        r#"//! Generated JobHandler for `{name}`. Fill only inside FACTORY_FILL markers.

use app_core::AppResult;
use crate::{{JobContext, JobHandler}};
use async_trait::async_trait;

/// Background job handler `{pascal}Handler`.
pub struct {pascal}Handler;

#[async_trait]
impl JobHandler for {pascal}Handler {{
    fn kind(&self) -> &str {{
        "app.{name}"
    }}

    async fn execute(
        &self,
        ctx: JobContext,
        payload: serde_json::Value,
    ) -> AppResult<serde_json::Value> {{
        if ctx.is_cancelled().await? {{
            return Ok(serde_json::json!({{ "cancelled": true }}));
        }}
        // FACTORY_FILL_BEGIN({name})
        ctx.report_progress(100, "completed").await?;
        Ok(serde_json::json!({{ "job": "{name}", "input": payload }}))
        // FACTORY_FILL_END({name})
    }}
}}
"#
    );

    let dest = root.join(format!("crates/app-jobs/src/job_{name}.rs"));
    if dry_run {
        println!("[DRY-RUN] Would write {}:\n{code}", dest.display());
    } else {
        fs::write(&dest, code)?;
        println!(
            "[SCAFFOLD OK] Created {} — add `pub mod job_{name};` and register `{pascal}Handler`",
            dest.display()
        );
    }
    Ok(())
}

fn cmd_scaffold_entity(root: &Path, name: &str, fields: &str, dry_run: bool) -> Result<()> {
    let name = validate_snake_ident(name, "entity name")?;
    let table = pluralize(&name);
    let mut cols = Vec::new();
    for spec in fields.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut parts = spec.splitn(2, ':');
        let col = validate_snake_ident(parts.next().unwrap_or("value"), "column name")?;
        let ty = parts.next().unwrap_or("string").trim();
        let sql_ty = match ty {
            "text" => "TEXT NOT NULL DEFAULT ''",
            "i64" => "BIGINT NOT NULL DEFAULT 0",
            "f64" => "DOUBLE PRECISION NOT NULL DEFAULT 0",
            "bool" => "BOOLEAN NOT NULL DEFAULT FALSE",
            "json" => "JSONB NOT NULL DEFAULT '{}'::jsonb",
            _ => "VARCHAR(255) NOT NULL DEFAULT ''",
        };
        cols.push(format!("                    {col} {sql_ty},"));
    }

    let mig_dir = root.join("crates/app-migrations/src");
    let next_num = fs::read_dir(&mig_dir)?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('m'))
        .count()
        + 1;
    let mod_stem = format!("m{next_num:04}_create_{table}");
    let file_name = format!("{mod_stem}.rs");
    let code = format!(
        r##"use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {{
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {{
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE IF NOT EXISTS {table} (
                    id UUID PRIMARY KEY,
{cols}
                    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                );
                CREATE INDEX IF NOT EXISTS idx_{table}_created_at ON {table} (created_at DESC);
                "#,
            )
            .await?;
        Ok(())
    }}

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {{
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS {table};")
            .await?;
        Ok(())
    }}
}}
"##,
        cols = cols.join("\n")
    );

    let dest = mig_dir.join(&file_name);
    if dry_run {
        println!("[DRY-RUN] Would write {}:\n{code}", dest.display());
    } else {
        fs::write(&dest, code)?;
        // Auto-register module in crates/app-migrations/src/lib.rs so arch-tests stay green.
        let lib_path = mig_dir.join("lib.rs");
        let mut lib_src = fs::read_to_string(&lib_path)?;
        if !lib_src.contains(&format!("mod {mod_stem};")) {
            lib_src = lib_src.replace(
                "/// Root workspace migrator",
                &format!("mod {mod_stem};\n\n/// Root workspace migrator"),
            );
            lib_src = lib_src.replace(
                "        ]\n    }",
                &format!("            Box::new({mod_stem}::Migration),\n        ]\n    }}"),
            );
            fs::write(&lib_path, lib_src)?;
        }
        println!(
            "[SCAFFOLD OK] Created {} and registered in crates/app-migrations/src/lib.rs",
            dest.display()
        );
    }
    Ok(())
}

fn parse_active_env_lines(content: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cleaned = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        if let Some((key, _val)) = cleaned.split_once('=') {
            let k = key.trim();
            if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                entries.push((k.to_string(), line.to_string()));
            }
        }
    }
    entries
}

fn find_missing_env_entries(example_content: &str, env_content: &str) -> Vec<(String, String)> {
    let existing_keys: std::collections::HashSet<String> = parse_active_env_lines(env_content)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    parse_active_env_lines(example_content)
        .into_iter()
        .filter(|(k, _)| !existing_keys.contains(k))
        .collect()
}

fn compute_missing_env_entries(
    example_path: &Path,
    env_path: &Path,
) -> Result<Vec<(String, String)>> {
    let example = fs::read_to_string(example_path)
        .with_context(|| format!("failed to read {}", example_path.display()))?;
    let env = fs::read_to_string(env_path)
        .with_context(|| format!("failed to read {}", env_path.display()))?;
    Ok(find_missing_env_entries(&example, &env))
}

/// In-process `.env` drift check reused by `verify::run_verify` and `mcp::factory_doctor`.
pub(crate) fn check_env_sync_in_process(root: &Path) -> Result<Vec<String>> {
    let example_path = root.join(".env.example");
    let env_path = root.join(".env");
    if !example_path.exists() {
        anyhow::bail!("Missing {}", example_path.display());
    }
    if !env_path.exists() {
        return Ok(Vec::new());
    }
    let missing = compute_missing_env_entries(&example_path, &env_path)?;
    Ok(missing.into_iter().map(|(k, _)| k).collect())
}

pub(crate) fn cmd_env_sync(root: &Path, check_only: bool, require_env: bool) -> Result<()> {
    let example_path = root.join(".env.example");
    let env_path = root.join(".env");

    if !example_path.exists() {
        anyhow::bail!("Missing {}", example_path.display());
    }

    if !env_path.exists() {
        if check_only {
            if require_env {
                anyhow::bail!(".env does not exist (run `cargo factory env-sync`)");
            }
            println!("[ENV-SYNC OK] .env not present (skipped; pass --require-env to enforce).");
            return Ok(());
        }
        fs::copy(&example_path, &env_path).with_context(|| {
            format!(
                "failed to copy {} to {}",
                example_path.display(),
                env_path.display()
            )
        })?;
        println!("[ENV-SYNC OK] Created .env from .env.example.");
        return Ok(());
    }

    let missing = compute_missing_env_entries(&example_path, &env_path)?;
    if missing.is_empty() {
        println!("[ENV-SYNC OK] .env contains all active keys from .env.example.");
        return Ok(());
    }

    if check_only {
        eprintln!("[ENV-SYNC DRIFT] Missing {} key(s) in .env:", missing.len());
        for (k, _) in &missing {
            eprintln!("  - {k}");
        }
        eprintln!("Run `cargo factory env-sync` to append them non-destructively.");
        #[allow(clippy::exit)]
        std::process::exit(1);
    }

    let mut content = fs::read_to_string(&env_path)?;
    if !content.ends_with('\n') {
        content.push('\n');
    }
    let stamp = Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    content.push_str(&format!("\n# Synced from .env.example ({stamp})\n"));
    for (_, raw_line) in &missing {
        content.push_str(raw_line);
        content.push('\n');
    }
    fs::write(&env_path, content)?;
    println!(
        "[ENV-SYNC OK] Appended {} missing key(s) to .env without modifying existing values.",
        missing.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_label_keeps_safe_slug() {
        assert_eq!(
            sanitize_label("Before Auth Feature!"),
            "before-auth-feature-"
        );
    }

    #[test]
    fn find_missing_env_entries_ignores_comments_and_existing_keys() {
        let example = "# Comment\nA=1\n# OPTIONAL=2\nB=hello\nC=\n";
        let current = "A=custom_override\n";
        let missing = find_missing_env_entries(example, current);
        let keys: Vec<&str> = missing.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["B", "C"]);
        assert_eq!(missing[0].1, "B=hello");
        assert_eq!(missing[1].1, "C=");
    }
}
