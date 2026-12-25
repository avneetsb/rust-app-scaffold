//! `syn`-powered AST Context Engine v2.
//!
//! Assembles a strict token-budgeted [`ContextBundle`] containing:
//! - Minimal public AST signatures (traits, structs, enums, functions, type aliases) with bodies stripped
//! - 1-hop direct `app-*` workspace dependency traits for `--focus`
//! - Keyword-matched micro-card (`.agent/cards/*.md`) and compile-tested exemplar (`docs/exemplars/*.md`)
//! - Ranked rows from `docs/context/PITFALLS_LEDGER.md`
//! - Explicit allowed-scope guardrails

use anyhow::Result;
use quote::ToTokens;
use serde::Serialize;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use syn::{Attribute, Fields, ImplItem, Item, TraitItem, Visibility};

/// Input parameters for [`build_context`].
#[derive(Debug, Clone)]
pub struct ContextRequest<'a> {
    /// Plain-English task description or Bead ID.
    pub task: &'a str,
    /// Optional crate or service name (e.g. `app-db`, `api-gateway`).
    pub focus: Option<&'a str>,
    /// Approximate token budget (`4 chars ~= 1 token`).
    pub budget_tokens: usize,
    /// Include matching golden exemplar under `docs/exemplars/`.
    pub include_exemplars: bool,
}

/// One titled section inside a [`ContextBundle`].
#[derive(Debug, Clone, Serialize)]
pub struct ContextSection {
    /// Markdown heading text.
    pub heading: String,
    /// Section body (already trimmed to fit budget).
    pub body: String,
}

/// Token-budgeted task context packet suitable for small/local and low-cost agents.
#[derive(Debug, Clone, Serialize)]
pub struct ContextBundle {
    /// Task description.
    pub task: String,
    /// Optional crate/service focus.
    pub focus: Option<String>,
    /// Requested token budget.
    pub budget_tokens: usize,
    /// Estimated token count of rendered output (`chars / 4`).
    pub estimated_tokens: usize,
    /// Best matching micro-card path under `.agent/cards/`.
    pub matched_card: Option<String>,
    /// Best matching exemplar path under `docs/exemplars/`.
    pub matched_exemplar: Option<String>,
    /// Files/directories the agent should stay within.
    pub allowed_scope_hints: Vec<String>,
    /// Ordered sections clipped to budget.
    pub sections: Vec<ContextSection>,
}

impl ContextBundle {
    /// Render the bundle as compact Markdown.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# Task Context Pack (AST v2, Token-Budgeted)\n\n");
        let _ = writeln!(out, "- **Task:** {}", self.task);
        if let Some(f) = &self.focus {
            let _ = writeln!(out, "- **Focus:** `{f}`");
        }
        let _ = writeln!(
            out,
            "- **Budget:** ~{} tokens (est. {})",
            self.budget_tokens, self.estimated_tokens
        );
        if let Some(card) = &self.matched_card {
            let _ = writeln!(out, "- **Micro-Card:** `{card}`");
        }
        if let Some(ex) = &self.matched_exemplar {
            let _ = writeln!(out, "- **Exemplar:** `{ex}`");
        }
        if !self.allowed_scope_hints.is_empty() {
            let _ = writeln!(
                out,
                "- **Allowed Scope:** {}",
                self.allowed_scope_hints.join(" | ")
            );
        }
        out.push('\n');
        for sec in &self.sections {
            let _ = writeln!(out, "## {}\n{}\n", sec.heading, sec.body.trim_end());
        }
        out
    }
}

/// Build a strict token-budgeted [`ContextBundle`] for `req`.
pub fn build_context(root: &Path, req: &ContextRequest<'_>) -> Result<ContextBundle> {
    let char_budget = req.budget_tokens.max(256).saturating_mul(4);
    let keywords = tokenize_keywords(req.task, req.focus);

    let matched_card = pick_card(root, &keywords);
    let matched_exemplar = if req.include_exemplars {
        pick_exemplar(root, &keywords)
    } else {
        None
    };

    let mut allowed_scope_hints = Vec::new();
    if let Some(f) = req.focus {
        if root.join("crates").join(f).exists() {
            allowed_scope_hints.push(format!("crates/{f}/"));
        } else if root.join("services").join(f).exists() {
            allowed_scope_hints.push(format!("services/{f}/"));
        }
    }
    allowed_scope_hints
        .push("Never edit @generated files, deny.toml, or scripts/check-architecture.sh".into());

    let mut bundle = ContextBundle {
        task: req.task.to_string(),
        focus: req.focus.map(ToString::to_string),
        budget_tokens: req.budget_tokens,
        estimated_tokens: 0,
        matched_card: matched_card.clone(),
        matched_exemplar: matched_exemplar.clone(),
        allowed_scope_hints,
        sections: Vec::new(),
    };

    let mut used = bundle.to_markdown().len();

    if let Some(card_rel) = &matched_card
        && let Ok(body) = fs::read_to_string(root.join(card_rel))
    {
        push_section(
            &mut bundle.sections,
            &mut used,
            char_budget,
            &format!("Micro-Card (`{card_rel}`)"),
            &body,
            char_budget / 5,
        );
    }

    if let Some(f) = req.focus {
        if let Some(focus_sigs) = collect_focus_signatures(root, f)? {
            push_section(
                &mut bundle.sections,
                &mut used,
                char_budget,
                &format!("Public AST Signatures (`{f}`)"),
                &focus_sigs,
                char_budget / 3,
            );
        }
        let dep_sigs = collect_one_hop_dep_traits(root, f)?;
        if !dep_sigs.is_empty() {
            push_section(
                &mut bundle.sections,
                &mut used,
                char_budget,
                "1-Hop Workspace Trait Dependencies",
                &dep_sigs,
                char_budget / 4,
            );
        }
    }

    let pitfalls_path = root.join("docs/context/PITFALLS_LEDGER.md");
    if let Ok(pitfalls_raw) = fs::read_to_string(&pitfalls_path) {
        let ranked = rank_pitfalls(&pitfalls_raw, &keywords, 6);
        if !ranked.is_empty() {
            push_section(
                &mut bundle.sections,
                &mut used,
                char_budget,
                "Relevant Known Pitfalls",
                &ranked,
                char_budget / 5,
            );
        }
    }

    if let Some(ex_rel) = &matched_exemplar
        && let Ok(body) = fs::read_to_string(root.join(ex_rel))
    {
        push_section(
            &mut bundle.sections,
            &mut used,
            char_budget,
            &format!("Golden Exemplar (`{ex_rel}`)"),
            &body,
            char_budget / 4,
        );
    }

    if let Ok(project_ctx) = fs::read_to_string(root.join("docs/context/PROJECT_CONTEXT.md")) {
        push_section(
            &mut bundle.sections,
            &mut used,
            char_budget,
            "Project Map",
            &project_ctx,
            char_budget / 4,
        );
    }

    if let Ok(decisions) = fs::read_to_string(root.join("docs/context/DECISION_LEDGER.md")) {
        push_section(
            &mut bundle.sections,
            &mut used,
            char_budget,
            "Decision Ledger (Recent)",
            &decisions,
            char_budget / 6,
        );
    }

    let final_md = bundle.to_markdown();
    bundle.estimated_tokens = final_md.len().div_ceil(4);
    Ok(bundle)
}

fn push_section(
    sections: &mut Vec<ContextSection>,
    used: &mut usize,
    total_budget: usize,
    heading: &str,
    body: &str,
    cap: usize,
) {
    let overhead = heading.len() + 8;
    if *used + overhead >= total_budget {
        return;
    }
    let remaining = total_budget.saturating_sub(*used + overhead).min(cap);
    if remaining < 40 {
        return;
    }
    let trimmed = if body.len() <= remaining {
        body.trim().to_string()
    } else {
        let marker = "\n...[truncated]";
        let safe = body.floor_char_boundary(remaining.saturating_sub(marker.len()));
        format!("{}{marker}", body[..safe].trim_end())
    };
    *used += overhead + trimmed.len();
    sections.push(ContextSection {
        heading: heading.to_string(),
        body: trimmed,
    });
}

/// Extract compact public AST signatures from Rust source using `syn::parse_file`.
///
/// Falls back to line-based extraction if `src` is mid-edit and temporarily unparseable.
pub fn extract_ast_signatures(src: &str) -> Result<String> {
    let Ok(file) = syn::parse_file(src) else {
        return Ok(fallback_line_signatures(src));
    };

    let mut out = String::new();
    for item in file.items {
        match item {
            Item::Trait(t) if is_pub(&t.vis) => {
                push_doc(&mut out, &t.attrs);
                let _ = writeln!(out, "pub trait {} {{", t.ident);
                for ti in t.items {
                    if let TraitItem::Fn(m) = ti {
                        let sig = m.sig.to_token_stream();
                        let _ = writeln!(out, "    {sig};");
                    }
                }
                out.push_str("}\n");
            }
            Item::Struct(s) if is_pub(&s.vis) => {
                push_doc(&mut out, &s.attrs);
                match &s.fields {
                    Fields::Named(named) => {
                        let fields = named
                            .named
                            .iter()
                            .filter(|f| is_pub(&f.vis))
                            .map(|f| {
                                let name = f
                                    .ident
                                    .as_ref()
                                    .map_or_else(String::new, ToString::to_string);
                                format!("{name}: {}", f.ty.to_token_stream())
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ = writeln!(out, "pub struct {} {{ {fields} }}", s.ident);
                    }
                    Fields::Unnamed(unnamed) => {
                        let fields = unnamed
                            .unnamed
                            .iter()
                            .map(|f| f.ty.to_token_stream().to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ = writeln!(out, "pub struct {}({fields});", s.ident);
                    }
                    Fields::Unit => {
                        let _ = writeln!(out, "pub struct {};", s.ident);
                    }
                }
            }
            Item::Enum(e) if is_pub(&e.vis) => {
                push_doc(&mut out, &e.attrs);
                let variants = e
                    .variants
                    .iter()
                    .map(|v| v.ident.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(out, "pub enum {} {{ {variants} }}", e.ident);
            }
            Item::Fn(f) if is_pub(&f.vis) => {
                push_doc(&mut out, &f.attrs);
                let _ = writeln!(out, "pub {} {{ ... }}", f.sig.to_token_stream());
            }
            Item::Type(ty) if is_pub(&ty.vis) => {
                push_doc(&mut out, &ty.attrs);
                let _ = writeln!(out, "pub type {} = {};", ty.ident, ty.ty.to_token_stream());
            }
            Item::Impl(imp) if imp.trait_.is_none() => {
                let ty_str = imp.self_ty.to_token_stream();
                let pub_fns: Vec<String> = imp
                    .items
                    .iter()
                    .filter_map(|ii| match ii {
                        ImplItem::Fn(m) if is_pub(&m.vis) => {
                            Some(format!("    pub {} {{ ... }}", m.sig.to_token_stream()))
                        }
                        _ => None,
                    })
                    .collect();
                if !pub_fns.is_empty() {
                    let _ = writeln!(out, "impl {ty_str} {{");
                    for line in pub_fns {
                        let _ = writeln!(out, "{line}");
                    }
                    out.push_str("}\n");
                }
            }
            _ => {}
        }
    }
    Ok(out.trim_end().to_string())
}

fn is_pub(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

fn push_doc(out: &mut String, attrs: &[Attribute]) {
    for attr in attrs {
        if attr.path().is_ident("doc")
            && let syn::Meta::NameValue(nv) = &attr.meta
            && let syn::Expr::Lit(expr_lit) = &nv.value
            && let syn::Lit::Str(s) = &expr_lit.lit
        {
            let first = s.value().trim().to_string();
            if !first.is_empty() {
                let _ = writeln!(out, "/// {first}");
                break;
            }
        }
    }
}

fn fallback_line_signatures(src: &str) -> String {
    src.lines()
        .filter(|l| {
            let t = l.trim_start();
            t.starts_with("pub trait ")
                || t.starts_with("pub struct ")
                || t.starts_with("pub enum ")
                || t.starts_with("pub async fn ")
                || t.starts_with("pub fn ")
                || t.starts_with("pub type ")
        })
        .take(80)
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_focus_signatures(root: &Path, focus: &str) -> Result<Option<String>> {
    let base = if root.join("crates").join(focus).exists() {
        root.join("crates").join(focus).join("src")
    } else if root.join("services").join(focus).exists() {
        root.join("services").join(focus).join("src")
    } else {
        return Ok(None);
    };

    let mut files = Vec::new();
    collect_rs_files(&base, &mut files);
    files.sort();
    let mut combined = String::new();
    for path in files.into_iter().take(6) {
        if let Ok(src) = fs::read_to_string(&path) {
            let sigs = extract_ast_signatures(&src)?;
            if !sigs.is_empty() {
                let rel = path.strip_prefix(root).unwrap_or(&path).display();
                let _ = writeln!(combined, "// {rel}\n{sigs}\n");
            }
        }
    }
    Ok((!combined.is_empty()).then_some(combined))
}

fn collect_one_hop_dep_traits(root: &Path, focus: &str) -> Result<String> {
    let manifest = if root.join("crates").join(focus).join("Cargo.toml").exists() {
        root.join("crates").join(focus).join("Cargo.toml")
    } else if root
        .join("services")
        .join(focus)
        .join("Cargo.toml")
        .exists()
    {
        root.join("services").join(focus).join("Cargo.toml")
    } else {
        return Ok(String::new());
    };
    let Ok(toml_src) = fs::read_to_string(&manifest) else {
        return Ok(String::new());
    };
    let mut deps = Vec::new();
    for line in toml_src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("app-")
            && let Some((suffix, _)) = rest.split_once('.')
        {
            let name = format!("app-{suffix}");
            if name != focus && !deps.contains(&name) {
                deps.push(name);
            }
        }
    }
    let mut out = String::new();
    for dep in deps.into_iter().take(3) {
        let lib_rs = root.join("crates").join(&dep).join("src/lib.rs");
        if let Ok(src) = fs::read_to_string(&lib_rs) {
            let sigs = extract_ast_signatures(&src)?;
            let traits_only: Vec<&str> = sigs
                .lines()
                .filter(|l| {
                    l.starts_with("pub trait ")
                        || l.starts_with("    fn ")
                        || l.starts_with("    async fn ")
                        || *l == "}"
                })
                .take(30)
                .collect();
            if !traits_only.is_empty() {
                let _ = writeln!(out, "// crates/{dep}\n{}\n", traits_only.join("\n"));
            }
        }
    }
    Ok(out)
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

fn tokenize_keywords(task: &str, focus: Option<&str>) -> HashSet<String> {
    let mut set = HashSet::new();
    for raw in task
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .chain(focus)
    {
        let k = raw.trim().to_ascii_lowercase();
        if k.len() >= 3 {
            set.insert(k);
        }
    }
    set
}

fn pick_card(root: &Path, keywords: &HashSet<String>) -> Option<String> {
    let rules: &[(&[&str], &str)] = &[
        (
            &["spec", "yaml", "generate", "workflow", "expense", "note"],
            ".agent/cards/spec-to-feature.md",
        ),
        (
            &["endpoint", "route", "api", "handler", "openapi", "rest"],
            ".agent/cards/add-endpoint.md",
        ),
        (
            &["job", "cron", "schedule", "worker", "queue"],
            ".agent/cards/add-job.md",
        ),
        (
            &["ui", "view", "component", "react", "shadcn", "tab", "page"],
            ".agent/cards/add-ui-component.md",
        ),
        (
            &["migration", "table", "column", "sql", "schema", "index"],
            ".agent/cards/safe-migration.md",
        ),
        (
            &["clippy", "lint", "fix", "warning", "unwrap"],
            ".agent/cards/fix-clippy.md",
        ),
        (&["entity", "crud", "repo"], ".agent/cards/add-entity.md"),
    ];
    for (terms, rel) in rules {
        if terms.iter().any(|t| keywords.contains(*t)) && root.join(rel).exists() {
            return Some((*rel).to_string());
        }
    }
    let fallback = ".agent/cards/add-entity.md";
    root.join(fallback).exists().then(|| fallback.to_string())
}

fn pick_exemplar(root: &Path, keywords: &HashSet<String>) -> Option<String> {
    let rules: &[(&[&str], &str)] = &[
        (
            &["cache", "redis", "valkey", "endpoint", "api", "route"],
            "docs/exemplars/cached-endpoint.md",
        ),
        (
            &["job", "cron", "schedule", "worker"],
            "docs/exemplars/background-job.md",
        ),
        (
            &["rate", "breaker", "resilience", "idempotency", "retry"],
            "docs/exemplars/resilient-call.md",
        ),
    ];
    for (terms, rel) in rules {
        if terms.iter().any(|t| keywords.contains(*t)) && root.join(rel).exists() {
            return Some((*rel).to_string());
        }
    }
    let fallback = "docs/exemplars/hexagonal-port-adapter.md";
    root.join(fallback).exists().then(|| fallback.to_string())
}

fn rank_pitfalls(raw: &str, keywords: &HashSet<String>, limit: usize) -> String {
    let mut scored: Vec<(usize, &str)> = raw
        .lines()
        .filter(|l| {
            let t = l.trim();
            t.starts_with('|') && !t.starts_with("| ---") && !t.starts_with("| Date")
        })
        .map(|line| {
            let low = line.to_ascii_lowercase();
            let score = keywords.iter().filter(|k| low.contains(k.as_str())).count();
            (score, line)
        })
        .collect();
    scored.sort_by_key(|item| std::cmp::Reverse(item.0));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_ast_signatures_strips_bodies_and_keeps_public_items() {
        let src = r#"
/// Greeter port.
pub trait Greeter: Send + Sync {
    fn greet(&self, name: &str) -> String;
}

/// Config payload.
pub struct Greeting {
    pub text: String,
    secret: String,
}

pub enum Tone { Friendly, Formal }

fn private_helper() {}

/// Public fn doc.
pub async fn send_greeting(g: &Greeting) -> usize {
    let x = g.text.len() + g.secret.len();
    x * 2
}
"#;
        let out = extract_ast_signatures(src).expect("parse ok");
        assert!(out.contains("/// Greeter port."));
        assert!(out.contains("pub trait Greeter"));
        assert!(out.contains("pub struct Greeting { text: String }"));
        assert!(!out.contains("secret: String"));
        assert!(out.contains("pub enum Tone { Friendly, Formal }"));
        assert!(out.contains("pub async fn send_greeting"));
        assert!(!out.contains("x * 2"));
        assert!(!out.contains("private_helper"));
    }

    #[test]
    fn rank_pitfalls_prefers_matching_keywords() {
        let raw = "| Date | Symptom | Cause | Fix |\n| --- | --- | --- | --- |\n| 2026-01 | unwrap panic | bad | use ? |\n| 2026-01 | cache ttl zero | missing bound | jittered_ttl |\n";
        let kw = tokenize_keywords("fix cache ttl bug", None);
        let ranked = rank_pitfalls(raw, &kw, 1);
        assert!(ranked.contains("cache ttl zero"));
    }

    #[test]
    fn build_context_respects_budget_and_routes_card() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let bundle = build_context(
            &root,
            &ContextRequest {
                task: "Add cron job for nightly backup cleanup",
                focus: Some("app-jobs"),
                budget_tokens: 1500,
                include_exemplars: true,
            },
        )
        .expect("context ok");
        assert_eq!(
            bundle.matched_card.as_deref(),
            Some(".agent/cards/add-job.md")
        );
        assert_eq!(
            bundle.matched_exemplar.as_deref(),
            Some("docs/exemplars/background-job.md")
        );
        assert!(bundle.estimated_tokens <= 1550);
    }
}
