//! Destructive SQL safety analyzer for SeaORM migrations (`cargo factory check-migrations`).
//!
//! Uses `syn` AST inspection to scan exclusively the `up()` method body of every
//! `crates/app-migrations/src/m*.rs` file regardless of item ordering, catching multi-line SQL,
//! SeaORM query-builder drops, and missing statement-scoped `DEFAULT` clauses while permitting
//! reversible `DROP TABLE IF EXISTS` statements inside `down()`.

use anyhow::Result;
use serde::Serialize;
use std::fs;
use std::path::Path;
use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMethodCall, ImplItemFn, ItemFn, ItemImpl, Lit};

/// Severity level for a migration safety finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationSeverity {
    /// Blocks deployment unless explicitly marked with statement-scoped `MIGRATION_ALLOW_DESTRUCTIVE`.
    Error,
    /// Advisory warning (becomes blocking with `--strict`).
    Warning,
}

/// One safety finding discovered inside a migration file.
#[derive(Debug, Clone, Serialize)]
pub struct MigrationFinding {
    /// Migration filename (relative to `crates/app-migrations/src/`).
    pub file: String,
    /// 1-indexed line number inside the file.
    pub line: usize,
    /// Finding severity.
    pub severity: MigrationSeverity,
    /// Short rule identifier.
    pub rule: String,
    /// Human-readable explanation.
    pub message: String,
}

/// Aggregate lint report for all workspace migrations.
#[derive(Debug, Clone, Serialize)]
pub struct MigrationLintReport {
    /// Number of migration files scanned.
    pub files_scanned: usize,
    /// Total error count.
    pub error_count: usize,
    /// Total warning count.
    pub warning_count: usize,
    /// Ordered findings.
    pub findings: Vec<MigrationFinding>,
}

struct UpVisitor {
    sql_literals: Vec<String>,
    destructive_calls: Vec<String>,
}

impl UpVisitor {
    fn new() -> Self {
        Self {
            sql_literals: Vec::new(),
            destructive_calls: Vec::new(),
        }
    }
}

impl<'ast> Visit<'ast> for UpVisitor {
    fn visit_lit(&mut self, node: &'ast Lit) {
        if let Lit::Str(s) = node {
            let val = s.value();
            if val.contains(' ') || val.contains('\n') {
                self.sql_literals.push(val);
            }
        }
        visit::visit_lit(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if let Expr::Path(ep) = &*node.func {
            let segs: Vec<String> = ep
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segs.len() >= 2 {
                let tail = format!("{}:{}", segs[segs.len() - 2], segs[segs.len() - 1]);
                let pair = tail.replace(':', "::");
                if matches!(
                    pair.as_str(),
                    "Table::drop" | "Index::drop" | "ForeignKey::drop"
                ) {
                    self.destructive_calls.push(format!("{pair}()"));
                }
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        let method = node.method.to_string();
        if matches!(
            method.as_str(),
            "drop_column" | "drop_foreign_key" | "drop_constraint"
        ) {
            self.destructive_calls.push(format!(".{method}("));
        }
        visit::visit_expr_method_call(self, node);
    }
}

struct MigrationFileCollector {
    up_blocks: Vec<syn::Block>,
}

impl<'ast> Visit<'ast> for MigrationFileCollector {
    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let is_migration_trait = node.trait_.as_ref().is_some_and(|(_, path, _)| {
            path.segments
                .last()
                .is_some_and(|s| s.ident == "MigrationTrait")
        });
        for item in &node.items {
            if let syn::ImplItem::Fn(ImplItemFn { sig, block, .. }) = item
                && sig.ident == "up"
                && (is_migration_trait || node.trait_.is_none())
            {
                self.up_blocks.push(block.clone());
            }
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if node.sig.ident == "up" {
            self.up_blocks.push((*node.block).clone());
        }
    }
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_sql_comments(sql: &str) -> String {
    // Strip `/* ... */` block comments first, then `-- ...` line comments.
    let mut no_block = String::with_capacity(sql.len());
    let bytes = sql.as_bytes();
    let mut i = 0;
    let mut in_block = false;
    while i < bytes.len() {
        if !in_block && i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            in_block = true;
            no_block.push(' ');
            i += 2;
        } else if in_block && i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
            in_block = false;
            no_block.push(' ');
            i += 2;
        } else if !in_block {
            if let Some(ch) = sql[i..].chars().next() {
                no_block.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        } else {
            if bytes[i] == b'\n' {
                no_block.push('\n');
            }
            i += 1;
        }
    }
    no_block
        .lines()
        .map(|l| l.split("--").next().unwrap_or(l))
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_line_number_in_up(src: &str, needle: &str) -> usize {
    let trimmed = needle.trim();
    if trimmed.is_empty() {
        return 1;
    }
    let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
    if let Some(up_offset) = src.find("async fn up(")
        && let Some(rel_pos) = src[up_offset..].find(first_line)
    {
        return src[..up_offset + rel_pos]
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
            + 1;
    }
    if let Some(pos) = src.find(first_line) {
        return src[..pos].bytes().filter(|&b| b == b'\n').count() + 1;
    }
    1
}

fn line_has_nearby_allow(lines: &[&str], line_no: usize) -> bool {
    let start = line_no.saturating_sub(2);
    let end = line_no.min(lines.len());
    lines[start..end]
        .iter()
        .any(|l| l.contains("MIGRATION_ALLOW_DESTRUCTIVE"))
}

fn inspect_sql_statement(
    file: &str,
    stmt_raw: &str,
    line_no: usize,
    lines: &[&str],
    findings: &mut Vec<MigrationFinding>,
) {
    let stmt_allow =
        stmt_raw.contains("MIGRATION_ALLOW_DESTRUCTIVE") || line_has_nearby_allow(lines, line_no);
    if stmt_allow {
        return;
    }
    let without_comments = strip_sql_comments(stmt_raw);
    let norm = collapse_ws(&without_comments);
    if norm.is_empty() {
        return;
    }
    let upper = norm.to_ascii_uppercase();

    if upper.contains("DROP TABLE") {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Error,
            rule: "drop_table_in_up".to_string(),
            message:
                "DROP TABLE in up() destroys data; add statement-scoped MIGRATION_ALLOW_DESTRUCTIVE if intentional."
                    .to_string(),
        });
    }
    if upper.contains("DROP COLUMN") {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Error,
            rule: "drop_column_in_up".to_string(),
            message: "DROP COLUMN in up() destroys data; prefer expand-and-contract migrations."
                .to_string(),
        });
    }
    if upper.starts_with("TRUNCATE ")
        || upper == "TRUNCATE"
        || upper.contains(" TRUNCATE ")
        || upper.contains("TRUNCATE TABLE")
    {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Error,
            rule: "truncate_in_up".to_string(),
            message: "TRUNCATE in up() wipes table rows.".to_string(),
        });
    }
    if upper.contains("DELETE FROM") && !upper.contains("WHERE ") {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Error,
            rule: "unbounded_delete_in_up".to_string(),
            message: "DELETE FROM without WHERE clause in up() wipes all rows.".to_string(),
        });
    }
    if upper.contains("SET NOT NULL") && !upper.contains("DEFAULT ") {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Error,
            rule: "set_not_null_without_default".to_string(),
            message:
                "ALTER COLUMN ... SET NOT NULL without a DEFAULT in the same statement may lock/fail on existing rows."
                    .to_string(),
        });
    }
    if upper.contains("CREATE INDEX")
        && !upper.contains("IF NOT EXISTS")
        && !upper.contains("CONCURRENTLY")
    {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Warning,
            rule: "non_idempotent_index".to_string(),
            message:
                "CREATE INDEX should include IF NOT EXISTS (or CONCURRENTLY) for safer reruns."
                    .to_string(),
        });
    }
    if upper.contains("ADD COLUMN") && upper.contains("NOT NULL") && !upper.contains("DEFAULT ") {
        findings.push(MigrationFinding {
            file: file.to_string(),
            line: line_no,
            severity: MigrationSeverity::Warning,
            rule: "add_not_null_without_default".to_string(),
            message: "ADD COLUMN ... NOT NULL without DEFAULT can fail on non-empty tables."
                .to_string(),
        });
    }
}

/// Analyze a single migration source string by inspecting only `up()`.
#[must_use]
pub fn check_migration_source(file: &str, src: &str) -> Vec<MigrationFinding> {
    let lines: Vec<&str> = src.lines().collect();
    let mut findings = Vec::new();

    if let Ok(parsed) = syn::parse_file(src) {
        let mut collector = MigrationFileCollector {
            up_blocks: Vec::new(),
        };
        collector.visit_file(&parsed);
        let mut up_visitor = UpVisitor::new();
        for block in &collector.up_blocks {
            up_visitor.visit_block(block);
        }

        for lit in &up_visitor.sql_literals {
            let lit_base_line = find_line_number_in_up(src, lit);
            let mut offset_lines = 0usize;
            for stmt in lit.split(';') {
                let leading_newlines = stmt
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .filter(|&c| c == '\n')
                    .count();
                let stmt_line = lit_base_line + offset_lines + leading_newlines;
                if !stmt.trim().is_empty() {
                    inspect_sql_statement(file, stmt, stmt_line, &lines, &mut findings);
                }
                offset_lines += stmt.bytes().filter(|&b| b == b'\n').count();
            }
        }

        for call in &up_visitor.destructive_calls {
            let line_no = find_line_number_in_up(src, call);
            if line_has_nearby_allow(&lines, line_no) {
                continue;
            }
            findings.push(MigrationFinding {
                file: file.to_string(),
                line: line_no,
                severity: MigrationSeverity::Error,
                rule: "seaorm_destructive_in_up".to_string(),
                message: format!(
                    "Destructive SeaORM builder call `{call}` in up(); prefer expand-and-contract or add statement-scoped MIGRATION_ALLOW_DESTRUCTIVE."
                ),
            });
        }
        return findings;
    }

    // Fallback line-based scan only when the file is temporarily unparseable mid-edit.
    let up_section = src.split("async fn down(").next().unwrap_or(src);
    for (idx, raw_line) in up_section.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        inspect_sql_statement(file, trimmed, idx + 1, &lines, &mut findings);
    }
    findings
}

/// Scan every `m*.rs` file inside `crates/app-migrations/src/`.
pub fn lint_migrations(root: &Path) -> Result<MigrationLintReport> {
    let dir = root.join("crates/app-migrations/src");
    let mut files = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('m') && name.ends_with(".rs") {
            files.push((name, entry.path()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut findings = Vec::new();
    for (name, path) in &files {
        let src = fs::read_to_string(path)?;
        findings.extend(check_migration_source(name, &src));
    }

    let error_count = findings
        .iter()
        .filter(|f| f.severity == MigrationSeverity::Error)
        .count();
    let warning_count = findings
        .iter()
        .filter(|f| f.severity == MigrationSeverity::Warning)
        .count();

    Ok(MigrationLintReport {
        files_scanned: files.len(),
        error_count,
        warning_count,
        findings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_drop_table_in_down_but_flags_destructive_up() {
        let safe = r#"
            impl MigrationTrait for Migration {
                async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
                    let _ = "CREATE TABLE IF NOT EXISTS foo (id UUID PRIMARY KEY);";
                    let _ = "CREATE INDEX IF NOT EXISTS idx_foo ON foo (id);";
                    Ok(())
                }
                async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
                    let _ = "DROP TABLE IF EXISTS foo;";
                    Ok(())
                }
            }
        "#;
        assert!(check_migration_source("m0099_safe.rs", safe).is_empty());

        let unsafe_up = r#"
            impl MigrationTrait for Migration {
                async fn up(&self) {
                    let _ = "DROP TABLE old_items;";
                    let _ = "ALTER TABLE items DROP COLUMN legacy;";
                    let _ = "TRUNCATE items;";
                    let _ = "DELETE FROM items;";
                    let _ = "ALTER TABLE items ALTER COLUMN name SET NOT NULL;";
                    let _ = "CREATE INDEX idx_items ON items (name);";
                    let _ = "ALTER TABLE items ADD COLUMN code TEXT NOT NULL;";
                }
                async fn down(&self) { Ok(()) }
            }
        "#;
        let findings = check_migration_source("m0099_bad.rs", unsafe_up);
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.severity == MigrationSeverity::Error)
                .count(),
            5,
            "findings: {findings:?}"
        );
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.severity == MigrationSeverity::Warning)
                .count(),
            2,
            "findings: {findings:?}"
        );
    }

    #[test]
    fn handles_down_before_up() {
        let src = r#"
            impl MigrationTrait for Migration {
                async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
                    let _ = "DROP TABLE IF EXISTS safe_reversal;";
                    Ok(())
                }
                async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
                    let _ = "DROP TABLE real_bug;";
                    Ok(())
                }
            }
        "#;
        let findings = check_migration_source("m0099_order.rs", src);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule, "drop_table_in_up");
    }

    #[test]
    fn catches_multiline_sql_and_seaorm_table_drop() {
        let src = r#"
            impl MigrationTrait for Migration {
                async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
                    let _ = "DROP\n  TABLE old_table;";
                    m.drop_table(Table::drop().table(Old::Table).to_owned()).await?;
                    m.alter_table(Table::alter().drop_column(Old::Legacy).to_owned()).await?;
                    Ok(())
                }
                async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> { Ok(()) }
            }
        "#;
        let findings = check_migration_source("m0099_multi.rs", src);
        assert_eq!(findings.len(), 3, "findings: {findings:?}");
        assert!(findings.iter().any(|f| f.rule == "drop_table_in_up"));
        assert!(
            findings
                .iter()
                .filter(|f| f.rule == "seaorm_destructive_in_up")
                .count()
                == 2
        );
    }

    #[test]
    fn ignores_block_comments_and_prefers_up_line_span() {
        let commented = r#"
            impl MigrationTrait for Migration {
                async fn up(&self) {
                    let _ = "/* DROP TABLE ignored_comment; */ CREATE TABLE IF NOT EXISTS items (id UUID);";
                }
                async fn down(&self) {}
            }
        "#;
        let findings = check_migration_source("m0098_block_comment.rs", commented);
        assert!(
            findings.is_empty(),
            "expected block comment to be ignored: {findings:?}"
        );

        let src = "\
async fn down() {
    let _ = \"DROP TABLE items;\";
}
async fn up() {
    let _ = \"DROP TABLE items;\";
}
";
        let span_findings = check_migration_source("m0097_line_span.rs", src);
        assert_eq!(span_findings.len(), 1);
        assert_eq!(span_findings[0].line, 5);
    }

    #[test]
    fn statement_scoped_default_and_allow_override() {
        let src = r#"
            impl MigrationTrait for Migration {
                async fn up(&self) {
                    // Statement 1 has DEFAULT, statement 2 does NOT.
                    let _ = "ALTER TABLE items ADD COLUMN flag BOOLEAN NOT NULL DEFAULT FALSE;";
                    let _ = "ALTER TABLE items ALTER COLUMN name SET NOT NULL;";
                    // MIGRATION_ALLOW_DESTRUCTIVE
                    let _ = "DROP TABLE temp_allowed;";
                    let _ = "DROP TABLE still_blocked;";
                }
                async fn down(&self) {}
            }
        "#;
        let findings = check_migration_source("m0099_scoped.rs", src);
        let rules: Vec<&str> = findings.iter().map(|f| f.rule.as_str()).collect();
        assert_eq!(
            rules,
            vec!["set_not_null_without_default", "drop_table_in_up"],
            "expected statement-scoped checks, got: {findings:?}"
        );
    }

    #[test]
    fn repo_migrations_pass_with_zero_errors() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");
        let report = lint_migrations(root).expect("lint succeeds");
        assert!(report.files_scanned >= 5);
        assert_eq!(report.error_count, 0, "findings: {:?}", report.findings);
    }
}
