//! Forgiving, atomic search-replace patcher (`cargo factory patch`) for small/local LLMs.
//!
//! Enforces path jailing, blocks secrets and protected guardrail files, tries an exact match
//! first, then falls back to a unique whitespace-trimmed line-block match so weaker models can
//! edit files reliably without full-file rewrites or broken unified diffs.

use anyhow::{Context, Result};
use serde::Serialize;
use std::fs;
use std::path::{Component, Path, PathBuf};

const PROTECTED_EXACT: &[&str] = &[
    "deny.toml",
    "clippy.toml",
    "rust-toolchain.toml",
    "scripts/check-architecture.sh",
    "scripts/policy-proxy.sh",
    "scripts/check-docs.sh",
    "scripts/check-docs-freshness.sh",
    "scripts/check-lifecycle.sh",
    "scripts/check-all.sh",
    "crates/arch-tests/Cargo.toml",
    "crates/arch-tests/src/lib.rs",
    "crates/xtask/src/verify.rs",
    "crates/xtask/src/migrations_lint.rs",
    "crates/xtask/src/main.rs",
    "crates/xtask/src/tx.rs",
    "crates/xtask/Cargo.toml",
];

const PROTECTED_PREFIXES: &[&str] = &[".githooks/", ".github/workflows/", "infra/github/"];

/// Result emitted after applying or dry-running a search-replace patch.
#[derive(Debug, Clone, Serialize)]
pub struct PatchResult {
    /// Relative path patched.
    pub file: String,
    /// Matching strategy used (`exact` or `trimmed_lines`).
    pub strategy: String,
    /// 1-indexed line where the replacement begins.
    pub start_line: usize,
    /// Whether the file was written (`false` on `--dry-run`).
    pub applied: bool,
}

fn is_secret_path(rel: &str) -> bool {
    let name = Path::new(rel)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(rel);
    if matches!(
        name,
        ".env" | "id_rsa" | "id_ed25519" | "id_ecdsa" | "unseal-keys.json"
    ) {
        return true;
    }
    if name.starts_with(".env.") && name != ".env.example" {
        return true;
    }
    matches!(
        Path::new(name).extension().and_then(|e| e.to_str()),
        Some("pem" | "key" | "p12" | "pfx")
    )
}

fn is_protected_path(rel: &str) -> bool {
    PROTECTED_EXACT.contains(&rel) || PROTECTED_PREFIXES.iter().any(|p| rel.starts_with(p))
}

fn validate_and_resolve(root: &Path, rel: &str) -> Result<(String, PathBuf)> {
    let clean = rel.trim().replace('\\', "/");
    if clean.is_empty() {
        anyhow::bail!("file path must not be empty");
    }
    let rel_path = Path::new(&clean);
    if rel_path.is_absolute() {
        anyhow::bail!("absolute paths are forbidden: '{clean}'");
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            anyhow::bail!("path traversal forbidden: '{clean}'");
        }
    }
    if is_secret_path(&clean) {
        anyhow::bail!("refusing to patch secret file: '{clean}'");
    }
    if is_protected_path(&clean) {
        anyhow::bail!("refusing to patch protected guardrail file: '{clean}'");
    }
    let canon_root = root.canonicalize().context("canonicalize workspace root")?;
    let target = root.join(rel_path);
    if !target.is_file() {
        anyhow::bail!("target file does not exist: '{clean}'");
    }
    let canon_target = target.canonicalize().context("canonicalize target file")?;
    if !canon_target.starts_with(&canon_root) {
        anyhow::bail!("path escapes workspace root: '{clean}'");
    }
    Ok((clean, canon_target))
}

fn find_trimmed_block_match(
    src: &str,
    find: &str,
) -> std::result::Result<(usize, usize, usize), String> {
    let src_lines: Vec<&str> = src.lines().collect();
    let find_lines: Vec<&str> = find.lines().collect();
    if find_lines.is_empty() {
        return Err("find block must contain at least one line".to_string());
    }
    let trimmed_find: Vec<&str> = find_lines.iter().map(|l| l.trim()).collect();
    let mut matches = Vec::new();
    if src_lines.len() >= trimmed_find.len() {
        for start in 0..=(src_lines.len() - trimmed_find.len()) {
            let ok = trimmed_find
                .iter()
                .enumerate()
                .all(|(i, needle)| src_lines[start + i].trim() == *needle);
            if ok {
                matches.push(start);
            }
        }
    }
    if matches.is_empty() {
        let first_needle = trimmed_find
            .iter()
            .find(|l| !l.is_empty())
            .copied()
            .unwrap_or("");
        let nearby: Vec<String> = if first_needle.is_empty() {
            Vec::new()
        } else {
            src_lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.contains(first_needle))
                .take(5)
                .map(|(i, l)| format!("  L{}: {}", i + 1, l.trim()))
                .collect()
        };
        let hint = if nearby.is_empty() {
            "No lines contained the opening anchor text.".to_string()
        } else {
            format!("Closest matching lines:\n{}", nearby.join("\n"))
        };
        return Err(format!("find block did not match any lines.\n{hint}"));
    }
    if matches.len() > 1 {
        let locs: Vec<String> = matches.iter().map(|i| format!("L{}", i + 1)).collect();
        return Err(format!(
            "find block is ambiguous ({} matches at {}); include more surrounding lines.",
            matches.len(),
            locs.join(", ")
        ));
    }
    let start_line_idx = matches[0];
    let mut byte_starts = Vec::with_capacity(src_lines.len() + 1);
    let mut offset = 0usize;
    for chunk in src.split_inclusive('\n') {
        byte_starts.push(offset);
        offset += chunk.len();
    }
    if byte_starts.len() == start_line_idx + find_lines.len() {
        byte_starts.push(src.len());
    }
    let byte_start = byte_starts.get(start_line_idx).copied().unwrap_or(0);
    let end_line_idx = start_line_idx + find_lines.len();
    let byte_end = if end_line_idx < byte_starts.len() {
        let mut end = byte_starts[end_line_idx];
        if end > byte_start && src.as_bytes().get(end - 1) == Some(&b'\n') && !find.ends_with('\n')
        {
            end -= 1;
        }
        end
    } else {
        src.len()
    };
    Ok((byte_start, byte_end, start_line_idx + 1))
}

/// Apply an atomic search-replace patch to `rel_path` inside `root`.
pub fn apply_search_replace(
    root: &Path,
    rel_path: &str,
    find: &str,
    replace: &str,
    dry_run: bool,
) -> Result<PatchResult> {
    if find.is_empty() {
        anyhow::bail!("--find block must not be empty");
    }
    let (clean, target) = validate_and_resolve(root, rel_path)?;
    let original = fs::read_to_string(&target)
        .with_context(|| format!("failed to read '{clean}' for patching"))?;

    let exact_positions: Vec<usize> = original.match_indices(find).map(|(idx, _)| idx).collect();
    let (updated, strategy, start_line) = if exact_positions.len() == 1 {
        let pos = exact_positions[0];
        let start_line = original[..pos].bytes().filter(|&b| b == b'\n').count() + 1;
        let mut out = String::with_capacity(original.len() + replace.len());
        out.push_str(&original[..pos]);
        out.push_str(replace);
        out.push_str(&original[pos + find.len()..]);
        (out, "exact".to_string(), start_line)
    } else if exact_positions.len() > 1 {
        let lines: Vec<String> = exact_positions
            .iter()
            .map(|&p| {
                format!(
                    "L{}",
                    original[..p].bytes().filter(|&b| b == b'\n').count() + 1
                )
            })
            .collect();
        anyhow::bail!(
            "find block matched {} locations ({}); include more surrounding context.",
            exact_positions.len(),
            lines.join(", ")
        );
    } else {
        let (byte_start, byte_end, line_no) = find_trimmed_block_match(&original, find)
            .map_err(|msg| anyhow::anyhow!("patch mismatch in '{clean}': {msg}"))?;
        let mut out = String::with_capacity(original.len() + replace.len());
        out.push_str(&original[..byte_start]);
        out.push_str(replace);
        out.push_str(&original[byte_end..]);
        (out, "trimmed_lines".to_string(), line_no)
    };

    if !dry_run {
        let tmp_name = format!(
            ".{}.patch-tmp-{}",
            target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file"),
            std::process::id()
        );
        let tmp_path = target.parent().unwrap_or(root).join(tmp_name);
        fs::write(&tmp_path, updated)
            .with_context(|| format!("failed to write temp patch file for '{clean}'"))?;
        if let Err(err) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err).with_context(|| format!("failed to replace '{clean}' atomically"));
        }
    }

    Ok(PatchResult {
        file: clean,
        strategy,
        start_line,
        applied: !dry_run,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-patch-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn exact_and_trimmed_matches_apply_cleanly() {
        let dir = temp_workspace("ok");
        fs::write(dir.join("sample.rs"), "fn main() {\n    let x = 1;\n}\n").expect("write");

        let exact = apply_search_replace(&dir, "sample.rs", "let x = 1;", "let x = 2;", false)
            .expect("exact patch");
        assert_eq!(exact.strategy, "exact");
        assert_eq!(exact.start_line, 2);
        assert!(exact.applied);

        let trimmed = apply_search_replace(
            &dir,
            "sample.rs",
            "fn main() {\nlet x = 2;\n}",
            "fn main() {\n    let x = 3;\n}",
            false,
        )
        .expect("trimmed patch");
        assert_eq!(trimmed.strategy, "trimmed_lines");
        let after = fs::read_to_string(dir.join("sample.rs")).expect("read");
        assert_eq!(after, "fn main() {\n    let x = 3;\n}\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_ambiguous_secret_protected_and_traversal_patches() {
        let dir = temp_workspace("guard");
        fs::write(dir.join("dup.txt"), "alpha\nbeta\nalpha\n").expect("write");
        assert!(apply_search_replace(&dir, "dup.txt", "alpha", "gamma", false).is_err());
        assert!(apply_search_replace(&dir, "../escape.rs", "a", "b", false).is_err());
        assert!(apply_search_replace(&dir, ".env", "A=1", "A=2", false).is_err());
        assert!(apply_search_replace(&dir, "crates/xtask/src/main.rs", "a", "b", false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
