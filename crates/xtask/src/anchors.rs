//! Idempotent `FACTORY_ANCHOR` injection and `FACTORY_FILL` preservation helpers.

use anyhow::{Context, Result};
use std::collections::HashMap;

/// Comment syntax used for generated region markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentStyle {
    /// Rust / TypeScript line comments (`// ...`).
    Slash,
    /// YAML / TOML / Caddyfile hash comments (`# ...`).
    Hash,
    /// JSX block comments (`{/* ... */}`).
    Jsx,
    /// Markdown / HTML comments (`<!-- ... -->`).
    Html,
}

impl CommentStyle {
    fn begin_marker(self, marker_id: &str) -> String {
        match self {
            Self::Slash => format!("// FACTORY_GEN_BEGIN({marker_id})"),
            Self::Hash => format!("# FACTORY_GEN_BEGIN({marker_id})"),
            Self::Jsx => format!("{{/* FACTORY_GEN_BEGIN({marker_id}) */}}"),
            Self::Html => format!("<!-- FACTORY_GEN_BEGIN({marker_id}) -->"),
        }
    }

    fn end_marker(self, marker_id: &str) -> String {
        match self {
            Self::Slash => format!("// FACTORY_GEN_END({marker_id})"),
            Self::Hash => format!("# FACTORY_GEN_END({marker_id})"),
            Self::Jsx => format!("{{/* FACTORY_GEN_END({marker_id}) */}}"),
            Self::Html => format!("<!-- FACTORY_GEN_END({marker_id}) -->"),
        }
    }
}

/// Insert or idempotently update a marked generated block immediately above `anchor`.
///
/// Re-running with the same `marker_id` and `block` is byte-for-byte identical.
pub fn upsert_anchored_block(
    content: &str,
    anchor: &str,
    marker_id: &str,
    style: CommentStyle,
    block: &str,
) -> Result<String> {
    let begin = style.begin_marker(marker_id);
    let end = style.end_marker(marker_id);
    let trimmed_block = block.trim_end_matches('\n');

    // If marked region already exists, replace it in place; bail if begin marker is unclosed.
    if let Some(begin_pos) = content.find(&begin) {
        let Some(end_rel) = content[begin_pos..].find(&end) else {
            anyhow::bail!("corrupted/unclosed marker '{begin}' without matching '{end}'");
        };
        let line_start = content[..begin_pos].rfind('\n').map_or(0, |p| p + 1);
        let indent = &content[line_start..begin_pos];
        let end_after = begin_pos + end_rel + end.len();
        let replacement = format!("{indent}{begin}\n{trimmed_block}\n{indent}{end}");
        let mut out = String::with_capacity(content.len() + replacement.len());
        out.push_str(&content[..line_start]);
        out.push_str(&replacement);
        out.push_str(&content[end_after..]);
        return Ok(out);
    }

    // Otherwise locate anchor line and insert marked block directly above it.
    let anchor_pos = content
        .find(anchor)
        .with_context(|| format!("missing anchor '{anchor}' while inserting '{marker_id}'"))?;
    let line_start = content[..anchor_pos].rfind('\n').map_or(0, |p| p + 1);
    let indent = &content[line_start..anchor_pos];
    let replacement = format!("{indent}{begin}\n{trimmed_block}\n{indent}{end}\n");

    let mut out = String::with_capacity(content.len() + replacement.len());
    out.push_str(&content[..line_start]);
    out.push_str(&replacement);
    out.push_str(&content[line_start..]);
    Ok(out)
}

/// Remove a marked generated block (`FACTORY_GEN_BEGIN(id)` .. `FACTORY_GEN_END(id)`).
///
/// Returns `(updated_content, removed)`. Idempotent when the marker is already absent.
pub fn remove_anchored_block(
    content: &str,
    marker_id: &str,
    style: CommentStyle,
) -> Result<(String, bool)> {
    let begin = style.begin_marker(marker_id);
    let end = style.end_marker(marker_id);
    let Some(begin_pos) = content.find(&begin) else {
        return Ok((content.to_string(), false));
    };
    let Some(end_rel) = content[begin_pos..].find(&end) else {
        anyhow::bail!("corrupted/unclosed marker '{begin}' without matching '{end}'");
    };
    let line_start = content[..begin_pos].rfind('\n').map_or(0, |p| p + 1);
    let mut end_after = begin_pos + end_rel + end.len();
    if content.as_bytes().get(end_after) == Some(&b'\n') {
        end_after += 1;
    }
    let mut out = String::with_capacity(content.len());
    out.push_str(&content[..line_start]);
    out.push_str(&content[end_after..]);
    Ok((out, true))
}

/// Preserve custom human/agent code inside `FACTORY_FILL_BEGIN(slot)` .. `FACTORY_FILL_END(slot)`
/// blocks when regenerating a file from a spec.
#[must_use]
pub fn preserve_fill_slots(existing: &str, generated: &str) -> String {
    let saved = extract_fill_slots(existing);
    if saved.is_empty() {
        return generated.to_string();
    }

    let mut result = generated.to_string();
    for (slot, body) in saved {
        for (begin, end) in [
            (
                format!("// FACTORY_FILL_BEGIN({slot})"),
                format!("// FACTORY_FILL_END({slot})"),
            ),
            (
                format!("{{/* FACTORY_FILL_BEGIN({slot}) */}}"),
                format!("{{/* FACTORY_FILL_END({slot}) */}}"),
            ),
            (
                format!("# FACTORY_FILL_BEGIN({slot})"),
                format!("# FACTORY_FILL_END({slot})"),
            ),
            (
                format!("<!-- FACTORY_FILL_BEGIN({slot}) -->"),
                format!("<!-- FACTORY_FILL_END({slot}) -->"),
            ),
        ] {
            if let Some(bpos) = result.find(&begin)
                && let Some(e_rel) = result[bpos..].find(&end)
            {
                let after_begin_nl = match result[bpos..].find('\n') {
                    Some(n) => bpos + n + 1,
                    None => continue,
                };
                let end_line_start = result[..bpos + e_rel].rfind('\n').map_or(0, |p| p + 1);
                if after_begin_nl <= end_line_start {
                    let mut next = String::with_capacity(result.len() + body.len());
                    next.push_str(&result[..after_begin_nl]);
                    next.push_str(&body);
                    next.push_str(&result[end_line_start..]);
                    result = next;
                }
            }
        }
    }
    result
}

fn extract_fill_slots(src: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for marker in ["FACTORY_FILL_BEGIN("] {
        let mut cursor = 0;
        while let Some(rel) = src[cursor..].find(marker) {
            let start = cursor + rel + marker.len();
            let Some(close_rel) = src[start..].find(')') else {
                break;
            };
            let slot = src[start..start + close_rel].trim().to_string();
            let Some(after_begin_nl) = src[start + close_rel..].find('\n') else {
                break;
            };
            let body_start = start + close_rel + after_begin_nl + 1;
            let end_token = format!("FACTORY_FILL_END({slot})");
            let Some(end_rel) = src[body_start..].find(&end_token) else {
                break;
            };
            let end_pos = body_start + end_rel;
            let end_line_start = src[..end_pos].rfind('\n').map_or(body_start, |p| p + 1);
            if end_line_start >= body_start {
                map.insert(slot, src[body_start..end_line_start].to_string());
            }
            cursor = end_pos + end_token.len();
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_inserts_before_anchor_and_is_idempotent() {
        let src = "fn main() {\n    // FACTORY_ANCHOR:routes\n}\n";
        let once = upsert_anchored_block(
            src,
            "// FACTORY_ANCHOR:routes",
            "expense",
            CommentStyle::Slash,
            "    register_expense();",
        )
        .expect("first upsert");
        assert!(once.contains("// FACTORY_GEN_BEGIN(expense)"));
        assert!(once.contains("    register_expense();"));
        assert!(once.contains("// FACTORY_ANCHOR:routes"));

        let twice = upsert_anchored_block(
            &once,
            "// FACTORY_ANCHOR:routes",
            "expense",
            CommentStyle::Slash,
            "    register_expense();",
        )
        .expect("second upsert");
        assert_eq!(once, twice);

        let updated = upsert_anchored_block(
            &twice,
            "// FACTORY_ANCHOR:routes",
            "expense",
            CommentStyle::Slash,
            "    register_expense_v2();",
        )
        .expect("update in place");
        assert!(updated.contains("register_expense_v2();"));
        assert!(!updated.contains("register_expense();"));
        assert_eq!(updated.matches("FACTORY_GEN_BEGIN(expense)").count(), 1);
    }

    #[test]
    fn upsert_errors_on_missing_anchor() {
        let err = upsert_anchored_block(
            "fn main() {}\n",
            "// FACTORY_ANCHOR:nope",
            "expense",
            CommentStyle::Slash,
            "foo();",
        )
        .expect_err("missing anchor must fail");
        assert!(err.to_string().contains("missing anchor"));
    }

    #[test]
    fn preserve_fill_slots_keeps_custom_slash_and_jsx_code() {
        let existing = r#"
fn validate() {
    // FACTORY_FILL_BEGIN(exp_val)
    if amount < 0 { return Err("negative"); }
    // FACTORY_FILL_END(exp_val)
}
const el = (
  <div>
    {/* FACTORY_FILL_BEGIN(exp_ui) */}
    <span>Custom Badge</span>
    {/* FACTORY_FILL_END(exp_ui) */}
  </div>
);
"#;
        let fresh = r#"
fn validate() {
    // FACTORY_FILL_BEGIN(exp_val)
    // default stub
    // FACTORY_FILL_END(exp_val)
}
const el = (
  <div>
    {/* FACTORY_FILL_BEGIN(exp_ui) */}
    {/* empty */}
    {/* FACTORY_FILL_END(exp_ui) */}
  </div>
);
"#;
        let merged = preserve_fill_slots(existing, fresh);
        assert!(merged.contains("if amount < 0"));
        assert!(!merged.contains("// default stub"));
        assert!(merged.contains("<span>Custom Badge</span>"));
        assert!(!merged.contains("{/* empty */}"));
    }

    #[test]
    fn upsert_rejects_unclosed_begin_marker() {
        let corrupted = "// FACTORY_GEN_BEGIN(foo)\nold();\n// FACTORY_ANCHOR:routes\n";
        let err = upsert_anchored_block(
            corrupted,
            "// FACTORY_ANCHOR:routes",
            "foo",
            CommentStyle::Slash,
            "new();",
        )
        .expect_err("unclosed marker must fail");
        assert!(err.to_string().contains("corrupted/unclosed"));
    }

    #[test]
    fn preserve_fill_slots_supports_hash_and_html_comments() {
        let existing = "# FACTORY_FILL_BEGIN(cfg)\nCUSTOM_KEY=1\n# FACTORY_FILL_END(cfg)\n<!-- FACTORY_FILL_BEGIN(doc) -->\nCustom note\n<!-- FACTORY_FILL_END(doc) -->\n";
        let fresh = "# FACTORY_FILL_BEGIN(cfg)\nDEFAULT_KEY=0\n# FACTORY_FILL_END(cfg)\n<!-- FACTORY_FILL_BEGIN(doc) -->\nPlaceholder\n<!-- FACTORY_FILL_END(doc) -->\n";
        let merged = preserve_fill_slots(existing, fresh);
        assert!(merged.contains("CUSTOM_KEY=1"));
        assert!(!merged.contains("DEFAULT_KEY=0"));
        assert!(merged.contains("Custom note"));
        assert!(!merged.contains("Placeholder"));
    }

    #[test]
    fn remove_anchored_block_is_clean_and_idempotent() {
        let base = "mod a;\n// FACTORY_ANCHOR:mods\n";
        let with_gen = upsert_anchored_block(
            base,
            "// FACTORY_ANCHOR:mods",
            "mod_ticket",
            CommentStyle::Slash,
            "mod ticket;",
        )
        .expect("insert");
        let (removed, did_remove) =
            remove_anchored_block(&with_gen, "mod_ticket", CommentStyle::Slash).expect("remove");
        assert!(did_remove);
        assert_eq!(removed, base);
        let (again, did_remove_again) =
            remove_anchored_block(&removed, "mod_ticket", CommentStyle::Slash).expect("idempotent");
        assert!(!did_remove_again);
        assert_eq!(again, base);
    }
}
