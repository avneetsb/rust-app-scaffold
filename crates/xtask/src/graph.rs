//! Pure-Rust workspace dependency and symbol impact analyzer (`cargo factory graph`).
//!
//! Replaces external indexers for quick blast-radius checks across `crates/*` and `services/*`
//! with zero extra runtime dependencies.

use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

/// Directed dependency graph across all workspace crates and microservices.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceGraph {
    /// Forward dependencies (`package -> [internal deps]`).
    pub dependencies: BTreeMap<String, Vec<String>>,
    /// Direct reverse dependencies (`package -> [dependents]`).
    pub dependents: BTreeMap<String, Vec<String>>,
}

/// One symbol match location relative to the workspace root.
#[derive(Debug, Clone, Serialize)]
pub struct SymbolHit {
    /// Relative path inside the repository.
    pub file: String,
    /// 1-indexed line number.
    pub line: usize,
    /// Crate or service owning the file.
    pub package: String,
    /// Trimmed matching line snippet.
    pub snippet: String,
}

/// Impact analysis report for a workspace package or symbol.
#[derive(Debug, Clone, Serialize)]
pub struct SymbolImpactReport {
    /// Queried symbol or crate name.
    pub query: String,
    /// Files declaring the symbol (`fn`, `struct`, `enum`, `trait`, `type`, `const`, `mod`).
    pub definitions: Vec<SymbolHit>,
    /// Bounded list of referencing lines across the workspace.
    pub references: Vec<SymbolHit>,
    /// True when `references` hit the 80-item display cap.
    pub truncated: bool,
    /// Direct packages referencing the symbol.
    pub direct_packages: Vec<String>,
    /// Transitive downstream packages depending on `direct_packages`.
    pub transitive_dependents: Vec<String>,
}

/// Parse all `crates/*/Cargo.toml` and `services/*/Cargo.toml` files into a [`WorkspaceGraph`].
pub fn build_workspace_graph(root: &Path) -> Result<WorkspaceGraph> {
    let mut manifests = Vec::new();
    for group in ["crates", "services"] {
        let dir = root.join(group);
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path().join("Cargo.toml");
                if path.is_file() {
                    let pkg = entry.file_name().to_string_lossy().to_string();
                    manifests.push((pkg, path));
                }
            }
        }
    }
    manifests.sort_by(|a, b| a.0.cmp(&b.0));

    let known: BTreeSet<String> = manifests.iter().map(|(name, _)| name.clone()).collect();
    let mut dependencies: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rev_sets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for name in &known {
        rev_sets.insert(name.clone(), BTreeSet::new());
    }

    for (pkg, manifest_path) in &manifests {
        let raw = fs::read_to_string(manifest_path).unwrap_or_default();
        let deps = parse_internal_deps(&raw, pkg, &known);
        for d in &deps {
            if let Some(set) = rev_sets.get_mut(d) {
                set.insert(pkg.clone());
            }
        }
        dependencies.insert(pkg.clone(), deps);
    }

    let dependents = rev_sets
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect();

    Ok(WorkspaceGraph {
        dependencies,
        dependents,
    })
}

/// Compute direct and transitive reverse dependents for a single crate/service.
#[must_use]
pub fn transitive_dependents(graph: &WorkspaceGraph, roots: &[String]) -> Vec<String> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    for r in roots {
        if visited.insert(r.clone()) {
            queue.push_back(r.clone());
        }
    }
    while let Some(cur) = queue.pop_front() {
        if let Some(children) = graph.dependents.get(&cur) {
            for ch in children {
                if visited.insert(ch.clone()) {
                    queue.push_back(ch.clone());
                }
            }
        }
    }
    visited.into_iter().collect()
}

/// Scan workspace Rust and TypeScript sources for definition and reference impact of `symbol`.
pub fn symbol_impact(root: &Path, symbol: &str) -> Result<SymbolImpactReport> {
    let needle = symbol.trim();
    if needle.is_empty() {
        anyhow::bail!("symbol query must not be empty");
    }
    let graph = build_workspace_graph(root)?;
    let mut definitions = Vec::new();
    let mut references = Vec::new();
    let mut truncated = false;
    let mut direct_pkgs = BTreeSet::new();

    for group in ["crates", "services"] {
        let dir = root.join(group);
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut pkgs: Vec<_> = entries.flatten().collect();
            pkgs.sort_by_key(fs::DirEntry::file_name);
            for pkg_entry in pkgs {
                let pkg_name = pkg_entry.file_name().to_string_lossy().to_string();
                let src_dir = pkg_entry.path().join("src");
                let mut rs_files = Vec::new();
                collect_rs_files(&src_dir, &mut rs_files);
                rs_files.sort();
                for path in rs_files {
                    let Ok(content) = fs::read_to_string(&path) else {
                        continue;
                    };
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .display()
                        .to_string();
                    for (idx, line) in content.lines().enumerate() {
                        if !contains_ident(line, needle) {
                            continue;
                        }
                        let trimmed = line.trim();
                        if trimmed.starts_with("//") {
                            continue;
                        }
                        let snippet: String = trimmed.chars().take(120).collect();
                        let hit = SymbolHit {
                            file: rel.clone(),
                            line: idx + 1,
                            package: pkg_name.clone(),
                            snippet,
                        };
                        direct_pkgs.insert(pkg_name.clone());
                        if is_definition_line(trimmed, needle) {
                            definitions.push(hit);
                        } else if references.len() < 80 {
                            references.push(hit);
                        } else {
                            truncated = true;
                        }
                    }
                }
            }
        }
    }

    // Also scan ui/src TypeScript/TSX sources (excluding generated OpenAPI types).
    let ui_src = root.join("ui/src");
    let mut ts_files = Vec::new();
    collect_ts_files(&ui_src, &mut ts_files);
    ts_files.sort();
    for path in ts_files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        for (idx, line) in content.lines().enumerate() {
            if !contains_ident(line, needle) {
                continue;
            }
            let trimmed = line.trim();
            if trimmed.starts_with("//") || trimmed.starts_with("/*") {
                continue;
            }
            let snippet: String = trimmed.chars().take(120).collect();
            let hit = SymbolHit {
                file: rel.clone(),
                line: idx + 1,
                package: "ui".to_string(),
                snippet,
            };
            direct_pkgs.insert("ui".to_string());
            if is_ts_definition_line(trimmed, needle) {
                definitions.push(hit);
            } else if references.len() < 80 {
                references.push(hit);
            } else {
                truncated = true;
            }
        }
    }

    let direct_packages: Vec<String> = direct_pkgs.into_iter().collect();
    let transitive = transitive_dependents(&graph, &direct_packages);

    Ok(SymbolImpactReport {
        query: needle.to_string(),
        definitions,
        references,
        truncated,
        direct_packages,
        transitive_dependents: transitive,
    })
}

fn parse_internal_deps(manifest: &str, self_pkg: &str, known: &BTreeSet<String>) -> Vec<String> {
    let mut deps = BTreeSet::new();
    let mut in_deps = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_deps = matches!(
                line,
                "[dependencies]" | "[dev-dependencies]" | "[build-dependencies]"
            );
            continue;
        }
        if !in_deps {
            continue;
        }
        // Split on `=` first so inline tables like `app-core = { path = "../app-core" }`
        // do not split on dots inside the RHS.
        let dep_key = line
            .split_once('=')
            .map(|(lhs, _)| lhs.trim())
            .and_then(|lhs| lhs.split('.').next())
            .map(str::trim);
        if let Some(key) = dep_key
            && key != self_pkg
            && known.contains(key)
        {
            deps.insert(key.to_string());
        }
    }
    deps.into_iter().collect()
}

fn contains_ident(line: &str, ident: &str) -> bool {
    let bytes = line.as_bytes();
    let ibytes = ident.as_bytes();
    if ibytes.is_empty() || bytes.len() < ibytes.len() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = line[start..].find(ident) {
        let abs = start + pos;
        let end = abs + ibytes.len();
        let before_ok = abs == 0 || !is_ident_char(bytes[abs - 1]);
        let after_ok = end == bytes.len() || !is_ident_char(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_definition_line(trimmed: &str, ident: &str) -> bool {
    let prefixes = [
        format!("pub struct {ident}"),
        format!("struct {ident}"),
        format!("pub(crate) struct {ident}"),
        format!("pub enum {ident}"),
        format!("enum {ident}"),
        format!("pub(crate) enum {ident}"),
        format!("pub trait {ident}"),
        format!("trait {ident}"),
        format!("pub(crate) trait {ident}"),
        format!("pub fn {ident}"),
        format!("pub async fn {ident}"),
        format!("pub const fn {ident}"),
        format!("pub(crate) fn {ident}"),
        format!("pub(crate) async fn {ident}"),
        format!("pub(crate) const fn {ident}"),
        format!("async fn {ident}"),
        format!("const fn {ident}"),
        format!("fn {ident}"),
        format!("pub type {ident}"),
        format!("type {ident}"),
        format!("pub(crate) type {ident}"),
        format!("pub const {ident}"),
        format!("const {ident}"),
        format!("pub(crate) const {ident}"),
        format!("pub mod {ident}"),
        format!("mod {ident}"),
        format!("pub(crate) mod {ident}"),
    ];
    prefixes.iter().any(|p| {
        trimmed.starts_with(p)
            && trimmed
                .as_bytes()
                .get(p.len())
                .is_none_or(|b| !is_ident_char(*b))
    })
}

fn is_ts_definition_line(trimmed: &str, ident: &str) -> bool {
    let prefixes = [
        format!("export function {ident}"),
        format!("export async function {ident}"),
        format!("export const {ident}"),
        format!("export interface {ident}"),
        format!("export type {ident}"),
        format!("function {ident}"),
        format!("interface {ident}"),
        format!("type {ident}"),
    ];
    prefixes.iter().any(|p| {
        trimmed.starts_with(p)
            && trimmed
                .as_bytes()
                .get(p.len())
                .is_none_or(|b| !is_ident_char(*b))
    })
}

fn collect_ts_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "generated") {
                continue;
            }
            collect_ts_files(&p, out);
        } else if matches!(p.extension().and_then(|e| e.to_str()), Some("ts" | "tsx")) {
            out.push(p);
        }
    }
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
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
    fn workspace_graph_tracks_app_core_dependents() {
        let root = workspace_root();
        let graph = build_workspace_graph(&root).expect("graph ok");
        let core_deps = transitive_dependents(&graph, &["app-core".to_string()]);
        assert!(core_deps.contains(&"app-db".to_string()));
        assert!(core_deps.contains(&"api-gateway".to_string()));
    }

    #[test]
    fn symbol_impact_finds_secret_string_definition_and_refs() {
        let root = workspace_root();
        let report = symbol_impact(&root, "SecretString").expect("impact ok");
        assert!(
            report
                .definitions
                .iter()
                .any(|h| h.file.contains("crates/app-core/src/"))
        );
        assert!(
            !report.references.is_empty(),
            "expected references to SecretString across workspace"
        );
    }

    #[test]
    fn parse_internal_deps_supports_inline_tables_with_dots() {
        let known: BTreeSet<String> = ["app-core", "app-db", "api-gateway"]
            .into_iter()
            .map(String::from)
            .collect();
        let manifest = r#"
[dependencies]
app-core = { path = "../app-core" }
app-db = { version = "1.1.0", features = ["postgres"] }
"#;
        let deps = parse_internal_deps(manifest, "api-gateway", &known);
        assert_eq!(deps, vec!["app-core".to_string(), "app-db".to_string()]);
    }
}
