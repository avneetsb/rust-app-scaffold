//! `syn`-powered AST Context Engine v4.
//!
//! Assembles a strict token-budgeted [`ContextBundle`] containing:
//! - Minimal public (plus `pub(crate)` & `utoipa` route metadata for `services/*`) AST signatures
//!   with generics, supertraits, enum variant payloads, `pub mod`, and `pub const` preserved
//! - TypeScript component/client signature extraction for `--focus ui`
//! - Clean 1-hop direct `app-*` workspace dependency traits (parsed directly via `syn`, zero stray `}`)
//! - Up to 2 keyword-ranked micro-cards (`.agent/cards/*.md`) with 2-char domain terms & stemming
//! - Compile-tested exemplar (`docs/exemplars/*.md`), ranked pitfalls, recent decisions, and guardrails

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
    /// Optional crate, service, or `ui` focus (e.g. `app-db`, `api-gateway`, `ui`).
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
    /// Optional crate/service/ui focus.
    pub focus: Option<String>,
    /// Requested token budget.
    pub budget_tokens: usize,
    /// Estimated token count of rendered output (`chars / 4`).
    pub estimated_tokens: usize,
    /// Primary (best matching) micro-card path under `.agent/cards/`.
    pub matched_card: Option<String>,
    /// Up to 2 ranked micro-cards matching the task keywords.
    pub matched_cards: Vec<String>,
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
        out.push_str("# Task Context Pack (AST v4, Token-Budgeted)\n\n");
        let _ = writeln!(out, "- **Task:** {}", self.task);
        if let Some(f) = &self.focus {
            let _ = writeln!(out, "- **Focus:** `{f}`");
        }
        let _ = writeln!(
            out,
            "- **Budget:** ~{} tokens (est. {})",
            self.budget_tokens, self.estimated_tokens
        );
        if !self.matched_cards.is_empty() {
            let list = self
                .matched_cards
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "- **Micro-Cards:** {list}");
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

    let matched_cards = pick_cards(root, &keywords, 2);
    let matched_card = matched_cards.first().cloned();
    let matched_exemplar = if req.include_exemplars {
        pick_exemplar(root, &keywords)
    } else {
        None
    };

    let mut allowed_scope_hints = Vec::new();
    if let Some(f) = req.focus {
        if f == "ui" && root.join("ui").exists() {
            allowed_scope_hints.push("ui/src/".to_string());
        } else if root.join("crates").join(f).exists() {
            allowed_scope_hints.push(format!("crates/{f}/"));
        } else if root.join("services").join(f).exists() {
            allowed_scope_hints.push(format!("services/{f}/"));
        }
    }
    allowed_scope_hints.push(
        "Never edit @generated, deny.toml, clippy.toml, rust-toolchain.toml, scripts/policy-proxy.sh, scripts/check-architecture.sh, .githooks/*, crates/arch-tests/*, .github/workflows/*, or infra/github/*"
            .into(),
    );

    let mut bundle = ContextBundle {
        task: req.task.to_string(),
        focus: req.focus.map(ToString::to_string),
        budget_tokens: req.budget_tokens,
        estimated_tokens: 0,
        matched_card,
        matched_cards: matched_cards.clone(),
        matched_exemplar: matched_exemplar.clone(),
        allowed_scope_hints,
        sections: Vec::new(),
    };

    let mut used = bundle.to_markdown().len();

    // Prepare candidate sections with soft weights so unused space flows to high-signal sections.
    let mut card_bodies = Vec::new();
    for card_rel in &matched_cards {
        if let Ok(body) = fs::read_to_string(root.join(card_rel)) {
            card_bodies.push((format!("Micro-Card (`{card_rel}`)"), body));
        }
    }
    for (idx, (heading, body)) in card_bodies.into_iter().enumerate() {
        let cap = if idx == 0 {
            char_budget / 5
        } else {
            char_budget / 7
        };
        push_section(
            &mut bundle.sections,
            &mut used,
            char_budget,
            &heading,
            &body,
            cap,
        );
    }

    if let Some(f) = req.focus {
        let focus_sigs = if f == "ui" {
            collect_ui_signatures(root, &keywords)
        } else {
            collect_focus_signatures(root, f, &keywords)?
        };
        if let Some(sigs) = focus_sigs {
            // Allow focus AST up to half the remaining budget dynamically.
            let remaining = char_budget.saturating_sub(used);
            let cap = (char_budget / 3).max(remaining / 2);
            push_section(
                &mut bundle.sections,
                &mut used,
                char_budget,
                &format!("AST Signatures (`{f}`)"),
                &sigs,
                cap,
            );
        }
        if f != "ui" {
            let dep_sigs = collect_one_hop_dep_traits(root, f, &keywords)?;
            if !dep_sigs.is_empty() {
                let remaining = char_budget.saturating_sub(used);
                let cap = (char_budget / 4).max(remaining / 2);
                push_section(
                    &mut bundle.sections,
                    &mut used,
                    char_budget,
                    "1-Hop Workspace Trait Dependencies",
                    &dep_sigs,
                    cap,
                );
            }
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
        let recent = recent_decision_rows(&decisions, 12);
        push_section(
            &mut bundle.sections,
            &mut used,
            char_budget,
            "Decision Ledger (Recent)",
            &recent,
            char_budget / 5,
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
#[cfg(test)]
pub fn extract_ast_signatures(src: &str) -> Result<String> {
    extract_ast_signatures_with_opts(src, false)
}

/// Extract compact AST signatures, optionally including `pub(crate)` items and `#[utoipa::path]` routes.
pub fn extract_ast_signatures_with_opts(src: &str, include_crate_vis: bool) -> Result<String> {
    let Ok(file) = syn::parse_file(src) else {
        return Ok(fallback_line_signatures(src));
    };

    let mut out = String::new();
    for item in file.items {
        match item {
            Item::Mod(m) if is_visible(&m.vis, include_crate_vis) => {
                push_doc(&mut out, &m.attrs);
                let _ = writeln!(out, "{}mod {};", vis_prefix(&m.vis), m.ident);
            }
            Item::Const(c) if is_visible(&c.vis, include_crate_vis) => {
                push_doc(&mut out, &c.attrs);
                let _ = writeln!(
                    out,
                    "{}const {}: {};",
                    vis_prefix(&c.vis),
                    c.ident,
                    c.ty.to_token_stream()
                );
            }
            Item::Trait(t) if is_visible(&t.vis, include_crate_vis) => {
                push_doc(&mut out, &t.attrs);
                let generics = t.generics.to_token_stream();
                let bounds = if t.supertraits.is_empty() {
                    String::new()
                } else {
                    format!(": {}", t.supertraits.to_token_stream())
                };
                let _ = writeln!(
                    out,
                    "{}trait {}{generics}{bounds} {{",
                    vis_prefix(&t.vis),
                    t.ident
                );
                for ti in t.items {
                    if let TraitItem::Fn(m) = ti {
                        let sig = m.sig.to_token_stream();
                        let _ = writeln!(out, "    {sig};");
                    }
                }
                out.push_str("}\n");
            }
            Item::Struct(s) if is_visible(&s.vis, include_crate_vis) => {
                push_doc(&mut out, &s.attrs);
                let generics = s.generics.to_token_stream();
                let where_cl = s
                    .generics
                    .where_clause
                    .as_ref()
                    .map(|w| format!(" {}", w.to_token_stream()))
                    .unwrap_or_default();
                let vp = vis_prefix(&s.vis);
                match &s.fields {
                    Fields::Named(named) => {
                        let fields = named
                            .named
                            .iter()
                            .filter(|f| is_visible(&f.vis, include_crate_vis))
                            .map(|f| {
                                let name = f
                                    .ident
                                    .as_ref()
                                    .map_or_else(String::new, ToString::to_string);
                                format!("{name}: {}", f.ty.to_token_stream())
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ = writeln!(
                            out,
                            "{vp}struct {}{generics}{where_cl} {{ {fields} }}",
                            s.ident
                        );
                    }
                    Fields::Unnamed(unnamed) => {
                        let fields = unnamed
                            .unnamed
                            .iter()
                            .map(|f| f.ty.to_token_stream().to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ =
                            writeln!(out, "{vp}struct {}{generics}({fields}){where_cl};", s.ident);
                    }
                    Fields::Unit => {
                        let _ = writeln!(out, "{vp}struct {}{generics}{where_cl};", s.ident);
                    }
                }
            }
            Item::Enum(e) if is_visible(&e.vis, include_crate_vis) => {
                push_doc(&mut out, &e.attrs);
                let generics = e.generics.to_token_stream();
                let variants = e
                    .variants
                    .iter()
                    .map(|v| match &v.fields {
                        Fields::Unit => v.ident.to_string(),
                        Fields::Unnamed(u) => {
                            let inner = u
                                .unnamed
                                .iter()
                                .map(|f| f.ty.to_token_stream().to_string())
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("{}({inner})", v.ident)
                        }
                        Fields::Named(n) => {
                            let inner = n
                                .named
                                .iter()
                                .map(|f| {
                                    let fname = f
                                        .ident
                                        .as_ref()
                                        .map_or_else(String::new, ToString::to_string);
                                    format!("{fname}: {}", f.ty.to_token_stream())
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("{} {{ {inner} }}", v.ident)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "{}enum {}{generics} {{ {variants} }}",
                    vis_prefix(&e.vis),
                    e.ident
                );
            }
            Item::Fn(f)
                if is_visible(&f.vis, include_crate_vis)
                    || (include_crate_vis && has_utoipa_path(&f.attrs)) =>
            {
                push_doc(&mut out, &f.attrs);
                push_utoipa_route(&mut out, &f.attrs);
                let _ = writeln!(
                    out,
                    "{}{} {{ ... }}",
                    vis_prefix(&f.vis),
                    f.sig.to_token_stream()
                );
            }
            Item::Type(ty) if is_visible(&ty.vis, include_crate_vis) => {
                push_doc(&mut out, &ty.attrs);
                let generics = ty.generics.to_token_stream();
                let _ = writeln!(
                    out,
                    "{}type {}{generics} = {};",
                    vis_prefix(&ty.vis),
                    ty.ident,
                    ty.ty.to_token_stream()
                );
            }
            Item::Impl(imp) if imp.trait_.is_none() => {
                let ty_str = imp.self_ty.to_token_stream();
                let pub_fns: Vec<String> = imp
                    .items
                    .iter()
                    .filter_map(|ii| match ii {
                        ImplItem::Fn(m) if is_visible(&m.vis, include_crate_vis) => Some(format!(
                            "    {}{} {{ ... }}",
                            vis_prefix(&m.vis),
                            m.sig.to_token_stream()
                        )),
                        _ => None,
                    })
                    .collect();
                if !pub_fns.is_empty() {
                    let generics = imp.generics.to_token_stream();
                    let _ = writeln!(out, "impl{generics} {ty_str} {{");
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

fn is_visible(vis: &Visibility, include_crate_vis: bool) -> bool {
    match vis {
        Visibility::Public(_) => true,
        Visibility::Restricted(r) if include_crate_vis => r.path.is_ident("crate"),
        _ => false,
    }
}

fn vis_prefix(vis: &Visibility) -> &'static str {
    match vis {
        Visibility::Public(_) => "pub ",
        Visibility::Restricted(r) if r.path.is_ident("crate") => "pub(crate) ",
        _ => "",
    }
}

fn has_utoipa_path(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        let segs: Vec<String> = a
            .path()
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        segs == ["utoipa", "path"]
    })
}

fn push_utoipa_route(out: &mut String, attrs: &[Attribute]) {
    for attr in attrs {
        let segs: Vec<String> = attr
            .path()
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if segs == ["utoipa", "path"] {
            let tokens = attr.meta.to_token_stream().to_string();
            if let Some(pos) = tokens.find("path") {
                let snippet: String = tokens[pos..].chars().take(64).collect();
                let _ = writeln!(out, "// route: {snippet}");
            }
        }
    }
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
                || t.starts_with("pub mod ")
                || t.starts_with("pub const ")
        })
        .take(80)
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_focus_signatures(
    root: &Path,
    focus: &str,
    keywords: &HashSet<String>,
) -> Result<Option<String>> {
    let (base, is_service) = if root.join("crates").join(focus).exists() {
        (root.join("crates").join(focus).join("src"), false)
    } else if root.join("services").join(focus).exists() {
        (root.join("services").join(focus).join("src"), true)
    } else {
        return Ok(None);
    };

    let mut files = Vec::new();
    collect_rs_files(&base, &mut files);
    // Rank focus files by keyword match score, then lexicographical path (no hard .take(6) cap).
    let mut scored: Vec<(usize, PathBuf)> = files
        .into_iter()
        .map(|p| {
            let low = p.to_string_lossy().to_ascii_lowercase();
            let score = keywords.iter().filter(|k| low.contains(k.as_str())).count();
            (score, p)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut combined = String::new();
    for (_, path) in scored {
        if let Ok(src) = fs::read_to_string(&path) {
            let sigs = extract_ast_signatures_with_opts(&src, is_service)?;
            if !sigs.is_empty() {
                let rel = path.strip_prefix(root).unwrap_or(&path).display();
                let _ = writeln!(combined, "// {rel}\n{sigs}\n");
            }
        }
    }
    Ok((!combined.is_empty()).then_some(combined))
}

fn collect_ui_signatures(root: &Path, keywords: &HashSet<String>) -> Option<String> {
    let mut files = Vec::new();
    let api_ts = root.join("ui/src/lib/api.ts");
    if api_ts.is_file() {
        files.push(api_ts);
    }
    collect_ts_files(&root.join("ui/src/components"), &mut files);
    if files.is_empty() {
        return None;
    }

    let mut scored: Vec<(usize, PathBuf)> = files
        .into_iter()
        .map(|p| {
            let low = p.to_string_lossy().to_ascii_lowercase();
            let score = keywords.iter().filter(|k| low.contains(k.as_str())).count();
            (score, p)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut out = String::new();
    for (_, path) in scored {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let mut lines = Vec::new();
        for raw in src.lines() {
            let t = raw.trim();
            if t.starts_with("export function ")
                || t.starts_with("export interface ")
                || t.starts_with("export type ")
                || t.starts_with("export const ")
                || (path.ends_with("api.ts") && t.contains("=> requestJson"))
            {
                let snippet: String = t.chars().take(120).collect();
                lines.push(snippet);
            }
        }
        if !lines.is_empty() {
            let rel = path.strip_prefix(root).unwrap_or(&path).display();
            let _ = writeln!(out, "// {rel}\n{}\n", lines.join("\n"));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Extract clean `Item::Trait` definitions directly from 1-hop `app-*` dependencies (zero stray `}`).
fn collect_one_hop_dep_traits(
    root: &Path,
    focus: &str,
    keywords: &HashSet<String>,
) -> Result<String> {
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
        if let Some((lhs, _)) = trimmed.split_once('=')
            && let Some(key) = lhs.trim().split('.').next()
            && key.starts_with("app-")
        {
            let name = key.trim().to_string();
            if name != focus && !deps.contains(&name) {
                deps.push(name);
            }
        }
    }

    let mut ranked: Vec<(usize, String, String)> = Vec::new();
    for dep in deps {
        let src_dir = root.join("crates").join(&dep).join("src");
        let mut rs_files = Vec::new();
        collect_rs_files(&src_dir, &mut rs_files);
        rs_files.sort();
        let mut trait_blocks = Vec::new();
        for rs_path in rs_files {
            let Ok(src) = fs::read_to_string(&rs_path) else {
                continue;
            };
            let Ok(parsed) = syn::parse_file(&src) else {
                continue;
            };
            for item in parsed.items {
                if let Item::Trait(t) = item
                    && is_visible(&t.vis, false)
                {
                    let mut block = String::new();
                    let generics = t.generics.to_token_stream();
                    let bounds = if t.supertraits.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", t.supertraits.to_token_stream())
                    };
                    let _ = writeln!(block, "pub trait {}{generics}{bounds} {{", t.ident);
                    for ti in t.items {
                        if let TraitItem::Fn(m) = ti {
                            let _ = writeln!(block, "    {};", m.sig.to_token_stream());
                        }
                    }
                    block.push('}');
                    trait_blocks.push(block);
                }
            }
        }
        if trait_blocks.is_empty() {
            continue;
        }
        let body = trait_blocks.join("\n");
        let haystack = format!("{dep}\n{body}").to_ascii_lowercase();
        let score = keywords
            .iter()
            .filter(|k| haystack.contains(k.as_str()))
            .count();
        ranked.push((score, dep, body));
    }

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = String::new();
    for (_, dep, body) in ranked.into_iter().take(5) {
        let _ = writeln!(out, "// crates/{dep}\n{body}\n");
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

fn collect_ts_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_ts_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "tsx" || e == "ts") {
            out.push(p);
        }
    }
}

fn stem_keyword(raw: &str) -> String {
    match raw {
        "entities" => "entity".to_string(),
        "migrations" => "migration".to_string(),
        "endpoints" => "endpoint".to_string(),
        "routes" => "route".to_string(),
        "jobs" => "job".to_string(),
        "webhooks" => "webhook".to_string(),
        "specs" => "spec".to_string(),
        "cards" => "card".to_string(),
        "branches" => "branch".to_string(),
        "worktrees" => "worktree".to_string(),
        "tables" => "table".to_string(),
        "columns" => "column".to_string(),
        "indexes" => "index".to_string(),
        "components" => "component".to_string(),
        "handlers" => "handler".to_string(),
        "workflows" => "workflow".to_string(),
        other if other.len() > 4 && other.ends_with('s') && !other.ends_with("ss") => {
            other[..other.len() - 1].to_string()
        }
        other => other.to_string(),
    }
}

fn tokenize_keywords(task: &str, focus: Option<&str>) -> HashSet<String> {
    const TWO_CHAR_DOMAIN: &[&str] = &["ui", "io", "tx", "db", "ml", "ci", "pr"];
    let mut set = HashSet::new();
    for raw in task
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .chain(focus)
    {
        let k = raw.trim().to_ascii_lowercase();
        if k.len() >= 3 || TWO_CHAR_DOMAIN.contains(&k.as_str()) {
            let stemmed = stem_keyword(&k);
            set.insert(k);
            set.insert(stemmed);
        }
    }
    set
}

fn pick_cards(root: &Path, keywords: &HashSet<String>, limit: usize) -> Vec<String> {
    let rules: &[(&[&str], &str)] = &[
        (
            &[
                "llm",
                "ollama",
                "webhook",
                "hmac",
                "audit",
                "trash",
                "csv",
                "export",
                "import",
                "io",
                "studio",
                "factory-control",
            ],
            ".agent/cards/add-integration.md",
        ),
        (
            &[
                "worktree", "branch", "ruleset", "release", "ghcr", "tx", "pr",
            ],
            ".agent/cards/worktree-pr.md",
        ),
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
    let mut scored: Vec<(usize, usize, String)> = Vec::new();
    for (idx, (terms, rel)) in rules.iter().enumerate() {
        if !root.join(rel).exists() {
            continue;
        }
        let hits = terms.iter().filter(|t| keywords.contains(**t)).count();
        if hits > 0 {
            scored.push((hits, idx, (*rel).to_string()));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let picked: Vec<String> = scored
        .into_iter()
        .take(limit)
        .map(|(_, _, rel)| rel)
        .collect();
    if !picked.is_empty() {
        return picked;
    }
    let fallback = ".agent/cards/add-entity.md";
    if root.join(fallback).exists() {
        vec![fallback.to_string()]
    } else {
        Vec::new()
    }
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

/// Preserve the `DECISION_LEDGER.md` table header and keep only the newest `keep_last` rows.
#[must_use]
pub fn recent_decision_rows(raw: &str, keep_last: usize) -> String {
    let mut header = Vec::new();
    let mut rows = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("| ID") || t.starts_with("|----") || t.starts_with("| ---") {
            header.push(line);
        } else if t.starts_with('|') {
            rows.push(line);
        }
    }
    if header.is_empty() || rows.is_empty() {
        return raw.trim().to_string();
    }
    let start = rows.len().saturating_sub(keep_last);
    let mut out = header;
    out.extend_from_slice(&rows[start..]);
    out.join("\n")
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
    fn extract_ast_signatures_preserves_generics_supertraits_payloads_and_consts() {
        let src = r#"
pub mod sub;
pub const MAX_ITEMS: usize = 50;

/// Greeter port.
pub trait Greeter<T: Clone>: Send + Sync {
    fn greet(&self, target: T) -> String;
}

/// Config payload.
pub struct Greeting<T> {
    pub text: T,
    secret: String,
}

pub enum Tone { Friendly, Formal(String), Custom { level: u8 } }

fn private_helper() {}

/// Public fn doc.
pub async fn send_greeting(g: &Greeting<String>) -> usize {
    let x = g.text.len() + g.secret.len();
    x * 2
}
"#;
        let out = extract_ast_signatures(src).expect("parse ok");
        assert!(out.contains("pub mod sub;"));
        assert!(out.contains("pub const MAX_ITEMS: usize;"));
        assert!(
            out.contains("pub trait Greeter< T : Clone >: Send + Sync"),
            "unexpected trait sig output:\n{out}"
        );
        assert!(
            out.contains("pub struct Greeting< T > { text: T }"),
            "unexpected struct sig output:\n{out}"
        );
        assert!(!out.contains("secret: String"));
        assert!(out.contains("Formal(String)"));
        assert!(out.contains("Custom { level: u8 }"));
        assert!(out.contains("pub async fn send_greeting"));
        assert!(!out.contains("x * 2"));
        assert!(!out.contains("private_helper"));
    }

    #[test]
    fn tokenize_keeps_two_char_domain_terms_and_stems_plurals() {
        let kw = tokenize_keywords("update ui badge for tx migrations", None);
        assert!(kw.contains("ui"));
        assert!(kw.contains("tx"));
        assert!(kw.contains("migration"));
    }

    #[test]
    fn build_context_supports_ui_and_service_focus_and_multi_cards() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ui_bundle = build_context(
            &root,
            &ContextRequest {
                task: "Add ui component for migrations status",
                focus: Some("ui"),
                budget_tokens: 2000,
                include_exemplars: false,
            },
        )
        .expect("ui context ok");
        assert!(ui_bundle.matched_cards.len() == 2);
        assert!(
            ui_bundle
                .sections
                .iter()
                .any(|s| s.heading.contains("AST Signatures (`ui`)"))
        );

        let svc_bundle = build_context(
            &root,
            &ContextRequest {
                task: "Inspect api-gateway routes",
                focus: Some("api-gateway"),
                budget_tokens: 2500,
                include_exemplars: false,
            },
        )
        .expect("service context ok");
        assert!(
            svc_bundle
                .sections
                .iter()
                .any(|s| s.heading.contains("AST Signatures (`api-gateway`)"))
        );
        // Ensure 1-hop traits contain zero orphan leading closing braces.
        if let Some(dep_sec) = svc_bundle
            .sections
            .iter()
            .find(|s| s.heading.contains("1-Hop Workspace Trait"))
        {
            let opens = dep_sec.body.matches('{').count();
            let closes = dep_sec.body.matches('}').count();
            assert_eq!(opens, closes, "unbalanced trait braces:\n{}", dep_sec.body);
        }
    }

    #[test]
    fn rank_pitfalls_prefers_matching_keywords() {
        let raw = "| Date | Symptom | Cause | Fix |\n| --- | --- | --- | --- |\n| 2026-01 | unwrap panic | bad | use ? |\n| 2026-01 | cache ttl zero | missing bound | jittered_ttl |\n";
        let kw = tokenize_keywords("fix cache ttl bug", None);
        let ranked = rank_pitfalls(raw, &kw, 1);
        assert!(ranked.contains("cache ttl zero"));
    }

    #[test]
    fn recent_decision_rows_keeps_header_and_newest_entries() {
        let mut raw = String::from(
            "# Ledger\n| ID | Date | Decision | Rationale | Status |\n|----|------|----------|-----------|--------|\n",
        );
        for i in 1..=20 {
            let _ = writeln!(
                raw,
                "| M-{i:02} | 2026-12-25 | Dec {i} | Why {i} | Active |"
            );
        }
        let sliced = recent_decision_rows(&raw, 5);
        assert!(sliced.contains("| ID | Date |"));
        assert!(!sliced.contains("M-01"));
        assert!(sliced.contains("M-16"));
        assert!(sliced.contains("M-20"));
    }
}
