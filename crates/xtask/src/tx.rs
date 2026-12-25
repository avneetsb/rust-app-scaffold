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

/// Open a new isolated Git worktree transaction at `.factory-tx/<name>`.
pub fn tx_begin(root: &Path, raw_name: &str) -> Result<TxRecord> {
    let name = validate_tx_slug(raw_name)?;
    let dir = tx_dir(root);
    fs::create_dir_all(&dir)?;

    let wt_rel = format!(".factory-tx/{name}");
    let wt_abs = root.join(&wt_rel);
    if wt_abs.exists() || meta_path(root, &name).exists() {
        anyhow::bail!("transaction '{name}' already exists (abort or commit it first)");
    }

    let base_branch = git_output(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let base_commit = git_output(root, &["rev-parse", "HEAD"])?;
    let branch = format!("tx/{name}");

    git_output(root, &["worktree", "add", "-b", &branch, &wt_rel, "HEAD"])?;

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
pub fn tx_commit(root: &Path, raw_name: &str, message: &str, skip_verify: bool) -> Result<String> {
    let name = validate_tx_slug(raw_name)?;
    let meta_file = meta_path(root, &name);
    let raw =
        fs::read_to_string(&meta_file).with_context(|| format!("unknown transaction '{name}'"))?;
    let record: TxRecord = serde_json::from_str(&raw)?;
    let wt_abs = root.join(&record.worktree_path);
    if !wt_abs.exists() {
        anyhow::bail!("transaction worktree missing: {}", wt_abs.display());
    }

    if !skip_verify {
        let policy = Command::new("./scripts/policy-proxy.sh")
            .current_dir(&wt_abs)
            .output();
        if let Ok(out) = policy
            && !out.status.success()
        {
            anyhow::bail!(
                "policy-proxy failed in tx '{name}': {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        let report = verify::run_verify(&wt_abs, 10, true, false);
        if !report.all_ok {
            anyhow::bail!(
                "verification failed in tx '{name}' (fingerprint={})",
                report.error_fingerprint
            );
        }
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

/// Abort a transaction cleanly, removing its worktree, temporary branch, and metadata file.
pub fn tx_abort(root: &Path, raw_name: &str) -> Result<()> {
    let name = validate_tx_slug(raw_name)?;
    let meta_file = meta_path(root, &name);
    let record = fs::read_to_string(&meta_file)
        .ok()
        .and_then(|raw| serde_json::from_str::<TxRecord>(&raw).ok())
        .unwrap_or(TxRecord {
            name: name.clone(),
            branch: format!("tx/{name}"),
            worktree_path: format!(".factory-tx/{name}"),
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

    #[test]
    fn slug_validation_accepts_safe_and_rejects_unsafe() {
        assert!(validate_tx_slug("feat-1_ok").is_ok());
        assert!(validate_tx_slug("../escape").is_err());
        assert!(validate_tx_slug("UPPER").is_err());
        assert!(validate_tx_slug("").is_err());
    }

    #[test]
    fn tx_begin_status_and_abort_round_trip() {
        let tmp = std::env::temp_dir().join(format!(
            "factory_tx_test_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(1)
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("mkdir tmp");

        git_output(&tmp, &["init"]).expect("git init");
        git_output(&tmp, &["config", "user.email", "test@example.com"]).expect("email");
        git_output(&tmp, &["config", "user.name", "Test"]).expect("name");
        fs::write(tmp.join("README.md"), "hello\n").expect("write readme");
        git_output(&tmp, &["add", "."]).expect("add");
        git_output(&tmp, &["commit", "-m", "init"]).expect("commit");

        let rec = tx_begin(&tmp, "smoke-tx").expect("tx begin");
        assert_eq!(rec.branch, "tx/smoke-tx");
        assert!(tmp.join(&rec.worktree_path).exists());

        fs::write(tmp.join(&rec.worktree_path).join("scratch.txt"), "data").expect("write scratch");
        let list = tx_status(&tmp).expect("tx status");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].changed_files, 1);

        tx_abort(&tmp, "smoke-tx").expect("tx abort");
        assert!(tx_status(&tmp).expect("status after abort").is_empty());
        assert!(!tmp.join(&rec.worktree_path).exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
