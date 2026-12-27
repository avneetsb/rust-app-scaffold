//! Atomic Git worktree transaction manager (`cargo factory tx`).
//!
//! Isolates autonomous agent edits inside `.factory-tx/<slug>` on branch `tx/<slug>` so failed
//! or drifting runs can be aborted cleanly without touching the user's working tree.

use crate::verify;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Ephemeral agent loop / eval scratch files removed before committing a transaction PR.
const EPHEMERAL_FILES: &[&str] = &[
    ".agent-prompt.md",
    ".verify-feedback.json",
    ".eval-prompt.md",
    ".verify.json",
];

/// Persisted metadata for an open worktree transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxRecord {
    /// Transaction slug identifier.
    pub name: String,
    /// Dedicated git branch (`tx/<name>`).
    pub branch: String,
    /// Relative worktree path (`.factory-tx/<name>`).
    pub worktree_path: String,
    /// Base branch where the transaction originated.
    pub base_branch: String,
    /// Base commit SHA when opened.
    pub base_commit: String,
    /// Creation timestamp (UTC).
    pub created_at: DateTime<Utc>,
}

/// Live status summary for one transaction.
#[derive(Debug, Clone, Serialize)]
pub struct TxStatusEntry {
    /// Transaction metadata.
    pub record: TxRecord,
    /// Whether the worktree directory still exists.
    pub worktree_exists: bool,
    /// Count of modified/untracked files inside the worktree.
    pub changed_files: usize,
}

fn tx_dir(root: &Path) -> PathBuf {
    root.join(".factory-tx")
}

fn meta_path(root: &Path, name: &str) -> PathBuf {
    tx_dir(root).join(format!("{name}.json"))
}

/// Validate transaction slug (`^[a-z0-9][a-z0-9_-]{0,31}$`).
pub fn validate_tx_slug(raw: &str) -> Result<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 32 {
        anyhow::bail!("transaction slug '{s}' must be 1..=32 characters");
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap_or('-');
    if !(first.is_ascii_lowercase() || first.is_ascii_digit())
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        anyhow::bail!("transaction slug '{s}' must match ^[a-z0-9][a-z0-9_-]{{0,31}}$");
    }
    Ok(s.to_string())
}

fn git_output(cwd: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("failed to run git {}", args.join(" ")))?;
    if !out.status.success() {
        anyhow::bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn run_cmd(cwd: &Path, prog: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(prog)
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("failed to run {prog} {}", args.join(" ")))?;
    if !out.status.success() {
        anyhow::bail!(
            "{prog} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn load_record(root: &Path, raw_name: &str) -> Result<(String, TxRecord, PathBuf)> {
    let name = validate_tx_slug(raw_name)?;
    let meta_file = meta_path(root, &name);
    let raw =
        fs::read_to_string(&meta_file).with_context(|| format!("unknown transaction '{name}'"))?;
    let record: TxRecord = serde_json::from_str(&raw)?;
    let wt_abs = root.join(&record.worktree_path);
    Ok((name, record, wt_abs))
}

/// Resolve the worktree path for an existing transaction slug.
pub fn tx_workdir(root: &Path, raw_name: &str) -> Result<PathBuf> {
    let (_name, _record, wt_abs) = load_record(root, raw_name)?;
    if !wt_abs.is_dir() {
        anyhow::bail!("transaction worktree missing: {}", wt_abs.display());
    }
    Ok(wt_abs)
}

/// Rewrite `.factory-tx/<name>/.git` to use a relative `gitdir:` path so the worktree
/// works seamlessly across both macOS host and Linux Docker bind mounts (`/workspace`).
fn rewrite_worktree_gitdir_relative(root: &Path, name: &str, wt_abs: &Path) {
    let dot_git = wt_abs.join(".git");
    let Ok(orig) = fs::read_to_string(&dot_git) else {
        return;
    };
    let trimmed = orig.trim();
    let Some(target) = trimmed.strip_prefix("gitdir:") else {
        return;
    };
    let target_trimmed = target.trim();
    let expected_suffix = format!(".git/worktrees/{name}");
    if !target_trimmed.ends_with(&expected_suffix) {
        return;
    }
    let rel_content = format!("gitdir: ../../.git/worktrees/{name}\n");
    if fs::write(&dot_git, &rel_content).is_err() {
        return;
    }
    let check_ok =
        git_output(wt_abs, &["rev-parse", "--is-inside-work-tree"]).is_ok_and(|s| s == "true");
    if !check_ok {
        let _ = fs::write(&dot_git, orig);
        return;
    }
    // Keep the reverse gitdir link portable only if git accepts it too.
    let reverse_path = root.join(".git/worktrees").join(name).join("gitdir");
    if let Ok(rev_orig) = fs::read_to_string(&reverse_path) {
        let rel_back = format!("../../../.factory-tx/{name}/.git\n");
        if fs::write(&reverse_path, &rel_back).is_ok() {
            let still_ok = git_output(wt_abs, &["rev-parse", "--is-inside-work-tree"])
                .is_ok_and(|s| s == "true");
            if !still_ok {
                let _ = fs::write(&reverse_path, rev_orig);
            }
        }
    }
}

fn verify_worktree(root: &Path, name: &str, record: &TxRecord, wt_abs: &Path) -> Result<()> {
    // Always execute the trusted main-repo policy proxy against the worktree.
    let policy_script = root.join("scripts/policy-proxy.sh");
    let policy_out = Command::new(&policy_script)
        .args([
            "--workdir",
            &wt_abs.display().to_string(),
            "--base",
            &record.base_commit,
        ])
        .current_dir(root)
        .output()
        .with_context(|| {
            format!(
                "failed to execute trusted policy-proxy at {}",
                policy_script.display()
            )
        })?;
    if !policy_out.status.success() {
        anyhow::bail!(
            "policy-proxy failed in tx '{name}': {}",
            String::from_utf8_lossy(&policy_out.stderr).trim()
        );
    }

    let report = verify::run_verify(wt_abs, 10, false, false);
    if !report.all_ok {
        anyhow::bail!(
            "verification failed in tx '{name}' (fingerprint={})",
            report.error_fingerprint
        );
    }
    Ok(())
}

fn remove_ephemeral_untracked(wt_abs: &Path) {
    for rel in EPHEMERAL_FILES {
        let p = wt_abs.join(rel);
        if p.is_file() {
            let tracked = Command::new("git")
                .args(["ls-files", "--error-unmatch", rel])
                .current_dir(wt_abs)
                .output()
                .is_ok_and(|o| o.status.success());
            if !tracked {
                let _ = fs::remove_file(p);
            }
        }
    }
}

/// Open a new isolated Git worktree transaction at `.factory-tx/<name>`.
#[cfg(test)]
pub fn tx_begin(root: &Path, raw_name: &str) -> Result<TxRecord> {
    tx_begin_with_origin(root, raw_name, false)
}

/// Open a new isolated Git worktree transaction, optionally branching from fetched `origin/main`.
pub fn tx_begin_with_origin(root: &Path, raw_name: &str, from_origin: bool) -> Result<TxRecord> {
    let name = validate_tx_slug(raw_name)?;
    let dir = tx_dir(root);
    fs::create_dir_all(&dir)?;

    let wt_rel = format!(".factory-tx/{name}");
    let wt_abs = root.join(&wt_rel);
    if wt_abs.exists() || meta_path(root, &name).exists() {
        anyhow::bail!("transaction '{name}' already exists (abort or commit it first)");
    }

    let base_ref = if from_origin {
        if git_output(root, &["fetch", "origin", "main"]).is_ok() {
            "origin/main"
        } else {
            eprintln!(
                "[TX WARN] Failed to fetch origin/main; falling back to local HEAD for tx '{name}'."
            );
            "HEAD"
        }
    } else {
        "HEAD"
    };

    let base_branch = if base_ref == "origin/main" {
        "main".to_string()
    } else {
        git_output(root, &["rev-parse", "--abbrev-ref", "HEAD"])?
    };
    let base_commit = git_output(root, &["rev-parse", base_ref])?;
    let branch = format!("tx/{name}");

    git_output(root, &["worktree", "add", "-b", &branch, &wt_rel, base_ref])?;
    rewrite_worktree_gitdir_relative(root, &name, &wt_abs);

    let record = TxRecord {
        name: name.clone(),
        branch,
        worktree_path: wt_rel,
        base_branch,
        base_commit,
        created_at: Utc::now(),
    };
    fs::write(
        meta_path(root, &name),
        serde_json::to_string_pretty(&record)?,
    )?;
    Ok(record)
}

/// List all open worktree transactions and their dirty file counts.
pub fn tx_status(root: &Path) -> Result<Vec<TxStatusEntry>> {
    let dir = tx_dir(root);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(&dir)?.flatten() {
        let p = item.path();
        if p.extension().is_some_and(|e| e == "json")
            && let Ok(raw) = fs::read_to_string(&p)
            && let Ok(record) = serde_json::from_str::<TxRecord>(&raw)
        {
            let wt_abs = root.join(&record.worktree_path);
            let exists = wt_abs.exists();
            let changed_files = if exists {
                git_output(&wt_abs, &["status", "--porcelain"])
                    .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
                    .unwrap_or(0)
            } else {
                0
            };
            entries.push(TxStatusEntry {
                record,
                worktree_exists: exists,
                changed_files,
            });
        }
    }
    entries.sort_by(|a, b| a.record.name.cmp(&b.record.name));
    Ok(entries)
}

/// Commit changes inside a transaction worktree, merge into its base branch, and clean up.
///
/// Refuses merging directly into `main` unless `allow_local_main` is explicitly true.
pub fn tx_commit(
    root: &Path,
    raw_name: &str,
    message: &str,
    skip_verify: bool,
    allow_local_main: bool,
) -> Result<String> {
    let (name, record, wt_abs) = load_record(root, raw_name)?;
    if record.base_branch == "main" && !allow_local_main {
        anyhow::bail!(
            "refusing to merge tx '{name}' directly into protected 'main'; use `cargo factory tx pr {name} --title \"...\"` (or pass --allow-local-main for local-only scratch repos)"
        );
    }
    if !wt_abs.exists() {
        anyhow::bail!("transaction worktree missing: {}", wt_abs.display());
    }

    remove_ephemeral_untracked(&wt_abs);
    if !skip_verify {
        verify_worktree(root, &name, &record, &wt_abs)?;
    }

    let status = git_output(&wt_abs, &["status", "--porcelain"])?;
    if !status.trim().is_empty() {
        git_output(&wt_abs, &["add", "-A"])?;
        git_output(&wt_abs, &["commit", "-m", message])?;
    }

    let commit_sha = git_output(&wt_abs, &["rev-parse", "HEAD"])?;
    if record.base_branch != "HEAD" {
        git_output(root, &["checkout", &record.base_branch])?;
    }
    git_output(
        root,
        &[
            "merge",
            "--no-ff",
            &record.branch,
            "-m",
            &format!("tx({name}): {message}"),
        ],
    )?;

    cleanup_tx(root, &record);
    Ok(commit_sha)
}

/// Parameters for opening or updating a pull request from a worktree transaction.
#[derive(Debug, Clone)]
pub struct TxPrOptions<'a> {
    /// Pull request title (Conventional Commit).
    pub title: &'a str,
    /// Optional pull request body.
    pub body: Option<&'a str>,
    /// Open as a draft pull request.
    pub draft: bool,
    /// Enable GitHub auto-merge (squash + delete branch) after creating/updating PR.
    pub auto_merge: bool,
    /// Skip policy-proxy and fast verification before pushing.
    pub skip_verify: bool,
}

/// Verify, commit dirty changes, push `tx/<name>`, and open/update a PR targeting `main`.
pub fn tx_pr(root: &Path, raw_name: &str, opts: &TxPrOptions<'_>) -> Result<String> {
    let (name, record, wt_abs) = load_record(root, raw_name)?;
    if !wt_abs.exists() {
        anyhow::bail!("transaction worktree missing: {}", wt_abs.display());
    }

    remove_ephemeral_untracked(&wt_abs);
    if !opts.skip_verify {
        verify_worktree(root, &name, &record, &wt_abs)?;
    }

    let status = git_output(&wt_abs, &["status", "--porcelain"])?;
    if !status.trim().is_empty() {
        git_output(&wt_abs, &["add", "-A"])?;
        git_output(&wt_abs, &["commit", "-m", opts.title])?;
    }

    let ahead = git_output(
        &wt_abs,
        &[
            "rev-list",
            "--count",
            &format!("{}..HEAD", record.base_commit),
        ],
    )
    .unwrap_or_else(|_| "1".to_string());
    if ahead.trim() == "0" {
        anyhow::bail!(
            "refusing to open PR for tx '{name}': 0 commits ahead of base {}",
            record.base_commit
        );
    }

    git_output(
        &wt_abs,
        &["push", "--force-with-lease", "-u", "origin", &record.branch],
    )?;

    let existing = run_cmd(
        &wt_abs,
        "gh",
        &[
            "pr",
            "list",
            "--head",
            &record.branch,
            "--state",
            "open",
            "--json",
            "url",
            "--jq",
            ".[0].url // \"\"",
        ],
    )?;

    let pr_url = if existing.is_empty() {
        let mut args = vec![
            "pr",
            "create",
            "--base",
            "main",
            "--head",
            &record.branch,
            "--title",
            opts.title,
        ];
        let body_text = opts
            .body
            .unwrap_or("Opened via `cargo factory tx pr` from an isolated worktree transaction.");
        args.push("--body");
        args.push(body_text);
        if opts.draft {
            args.push("--draft");
        }
        run_cmd(&wt_abs, "gh", &args)?
    } else {
        let mut edit_args = vec!["pr", "edit", &record.branch, "--title", opts.title];
        if let Some(body_text) = opts.body {
            edit_args.push("--body");
            edit_args.push(body_text);
        }
        run_cmd(&wt_abs, "gh", &edit_args)?;
        existing
    };

    if opts.auto_merge {
        // Align with pr-automerge.yml label policy (best-effort if label is absent in a fork).
        let _ = run_cmd(
            &wt_abs,
            "gh",
            &["pr", "edit", &record.branch, "--add-label", "auto-merge"],
        );
        run_cmd(
            &wt_abs,
            "gh",
            &[
                "pr",
                "merge",
                &record.branch,
                "--auto",
                "--squash",
                "--delete-branch",
            ],
        )?;
    }

    Ok(pr_url)
}

/// Fetch `origin main` and rebase `tx/<name>` onto `origin/main` inside its worktree.
pub fn tx_sync(root: &Path, raw_name: &str) -> Result<String> {
    let (name, _record, wt_abs) = load_record(root, raw_name)?;
    if !wt_abs.exists() {
        anyhow::bail!("transaction worktree missing: {}", wt_abs.display());
    }
    let dirty = git_output(&wt_abs, &["status", "--porcelain"])?;
    if !dirty.trim().is_empty() {
        anyhow::bail!(
            "transaction '{name}' has uncommitted changes; commit or stash them before running `tx sync`"
        );
    }
    git_output(&wt_abs, &["fetch", "origin", "main"])?;
    if let Err(err) = git_output(&wt_abs, &["rebase", "origin/main"]) {
        let _ = git_output(&wt_abs, &["rebase", "--abort"]);
        anyhow::bail!(
            "rebase conflict syncing tx '{name}' onto origin/main (rebase aborted cleanly): {err}"
        );
    }
    git_output(&wt_abs, &["rev-parse", "HEAD"])
}

/// Garbage-collect orphaned transactions whose worktrees are missing or whose PRs/commits merged.
///
/// Never deletes a freshly opened worktree (where `HEAD == base_commit`) or a worktree with
/// uncommitted changes unless its PR is explicitly `MERGED` or `CLOSED`.
pub fn tx_gc(root: &Path) -> Result<Vec<String>> {
    let entries = tx_status(root)?;
    let has_origin_main = git_output(root, &["rev-parse", "--verify", "origin/main"]).is_ok();
    let mut cleaned = Vec::new();

    for entry in entries {
        let rec = &entry.record;
        let should_clean = if !entry.worktree_exists {
            true
        } else {
            let pr_state = run_cmd(
                root,
                "gh",
                &[
                    "pr",
                    "list",
                    "--head",
                    &rec.branch,
                    "--state",
                    "all",
                    "--json",
                    "state",
                    "--jq",
                    ".[0].state // \"\"",
                ],
            )
            .unwrap_or_default();
            if pr_state == "MERGED" || pr_state == "CLOSED" {
                true
            } else if entry.changed_files > 0 || pr_state == "OPEN" || !has_origin_main {
                false
            } else {
                let branch_head = git_output(root, &["rev-parse", &rec.branch]).unwrap_or_default();
                !branch_head.is_empty()
                    && branch_head != rec.base_commit
                    && git_output(
                        root,
                        &["merge-base", "--is-ancestor", &rec.branch, "origin/main"],
                    )
                    .is_ok()
            }
        };

        if should_clean {
            cleanup_tx(root, rec);
            cleaned.push(rec.name.clone());
        }
    }
    Ok(cleaned)
}

/// Abort a transaction cleanly, removing its worktree, temporary branch, and metadata file.
pub fn tx_abort(root: &Path, raw_name: &str) -> Result<()> {
    let name = validate_tx_slug(raw_name)?;
    let meta_file = meta_path(root, &name);
    let wt_rel = format!(".factory-tx/{name}");
    let wt_abs = root.join(&wt_rel);
    let branch = format!("tx/{name}");
    let branch_exists = git_output(
        root,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")],
    )
    .is_ok();

    if !meta_file.exists() && !wt_abs.exists() && !branch_exists {
        anyhow::bail!("unknown transaction '{name}'");
    }

    let record = fs::read_to_string(&meta_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<TxRecord>(&raw).ok())
        .unwrap_or(TxRecord {
            name: name.clone(),
            branch,
            worktree_path: wt_rel,
            base_branch: String::new(),
            base_commit: String::new(),
            created_at: Utc::now(),
        });
    cleanup_tx(root, &record);
    Ok(())
}

fn cleanup_tx(root: &Path, record: &TxRecord) {
    let _ = Command::new("git")
        .args(["worktree", "remove", "--force", &record.worktree_path])
        .current_dir(root)
        .output();
    let wt_abs = root.join(&record.worktree_path);
    if wt_abs.exists() {
        let _ = fs::remove_dir_all(&wt_abs);
    }
    let _ = Command::new("git")
        .args(["worktree", "prune"])
        .current_dir(root)
        .output();
    let _ = Command::new("git")
        .args(["branch", "-D", &record.branch])
        .current_dir(root)
        .output();
    let _ = fs::remove_file(meta_path(root, &record.name));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_temp_repo(prefix: &str) -> PathBuf {
        let tmp = std::env::temp_dir().join(format!(
            "{prefix}_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("mkdir tmp");

        git_output(&tmp, &["init", "-b", "main"]).expect("git init");
        git_output(&tmp, &["config", "user.email", "test@example.com"]).expect("email");
        git_output(&tmp, &["config", "user.name", "Test"]).expect("name");
        fs::write(tmp.join("README.md"), "hello\n").expect("write readme");
        git_output(&tmp, &["add", "."]).expect("add");
        git_output(&tmp, &["commit", "-m", "init"]).expect("commit");
        tmp
    }

    #[test]
    fn slug_validation_accepts_safe_and_rejects_unsafe() {
        assert!(validate_tx_slug("feat-1_ok").is_ok());
        assert!(validate_tx_slug("../escape").is_err());
        assert!(validate_tx_slug("UPPER").is_err());
        assert!(validate_tx_slug("").is_err());
    }

    #[test]
    fn tx_begin_status_and_abort_round_trip() {
        let tmp = init_temp_repo("factory_tx_test");
        let rec = tx_begin(&tmp, "smoke-tx").expect("tx begin");
        assert_eq!(rec.branch, "tx/smoke-tx");
        let wt_abs = tmp.join(&rec.worktree_path);
        assert!(wt_abs.exists());

        // Ensure relative gitdir rewrite keeps git commands healthy in the worktree.
        let dot_git = fs::read_to_string(wt_abs.join(".git")).expect("read .git file");
        assert!(
            dot_git.contains("../../.git/worktrees/smoke-tx"),
            "expected relative gitdir, got: {dot_git}"
        );
        assert_eq!(
            git_output(&wt_abs, &["rev-parse", "--is-inside-work-tree"]).expect("worktree check"),
            "true"
        );

        fs::write(wt_abs.join("scratch.txt"), "data").expect("write scratch");
        let list = tx_status(&tmp).expect("tx status");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].changed_files, 1);

        tx_abort(&tmp, "smoke-tx").expect("tx abort");
        assert!(tx_status(&tmp).expect("status after abort").is_empty());
        assert!(!wt_abs.exists());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tx_commit_refuses_direct_merge_to_main_without_flag() {
        let tmp = init_temp_repo("factory_tx_main_guard");
        let _rec = tx_begin(&tmp, "guard-tx").expect("tx begin");
        let err = tx_commit(&tmp, "guard-tx", "feat: test", true, false)
            .expect_err("must refuse direct merge to main");
        assert!(
            err.to_string().contains("tx pr"),
            "error should guide user to tx pr, got: {err}"
        );
        tx_abort(&tmp, "guard-tx").expect("abort");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tx_gc_cleans_orphaned_metadata() {
        let tmp = init_temp_repo("factory_tx_gc");
        let dir = tx_dir(&tmp);
        fs::create_dir_all(&dir).expect("mkdir .factory-tx");
        let orphan = TxRecord {
            name: "orphan-tx".to_string(),
            branch: "tx/orphan-tx".to_string(),
            worktree_path: ".factory-tx/orphan-tx".to_string(),
            base_branch: "main".to_string(),
            base_commit: "0000000".to_string(),
            created_at: Utc::now(),
        };
        fs::write(
            meta_path(&tmp, "orphan-tx"),
            serde_json::to_string_pretty(&orphan).expect("json"),
        )
        .expect("write orphan json");

        let cleaned = tx_gc(&tmp).expect("tx gc");
        assert_eq!(cleaned, vec!["orphan-tx".to_string()]);
        assert!(tx_status(&tmp).expect("status").is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tx_gc_preserves_fresh_and_dirty_worktrees() {
        let tmp = init_temp_repo("factory_tx_gc_preserve");
        let head = git_output(&tmp, &["rev-parse", "HEAD"]).expect("head");
        // Simulate origin/main pointing at HEAD so ancestor check would trigger without the guard.
        git_output(&tmp, &["update-ref", "refs/remotes/origin/main", &head])
            .expect("set origin/main");

        let fresh = tx_begin(&tmp, "fresh-tx").expect("begin fresh");
        let dirty = tx_begin(&tmp, "dirty-tx").expect("begin dirty");
        fs::write(tmp.join(&dirty.worktree_path).join("wip.txt"), "work").expect("write wip");

        let cleaned = tx_gc(&tmp).expect("tx gc");
        assert!(
            cleaned.is_empty(),
            "tx_gc must never delete fresh or dirty worktrees, deleted: {cleaned:?}"
        );
        assert!(tmp.join(&fresh.worktree_path).exists());
        assert!(tmp.join(&dirty.worktree_path).exists());

        tx_abort(&tmp, "fresh-tx").expect("abort fresh");
        tx_abort(&tmp, "dirty-tx").expect("abort dirty");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tx_abort_errors_on_unknown_slug() {
        let tmp = init_temp_repo("factory_tx_abort_unknown");
        let err = tx_abort(&tmp, "does-not-exist").expect_err("must error on unknown slug");
        assert!(err.to_string().contains("unknown transaction"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
