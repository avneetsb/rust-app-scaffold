//! Destructive SQL safety analyzer for SeaORM migrations (`cargo factory check-migrations`).
//!
//! Scans the `up()` body of every `crates/app-migrations/src/m*.rs` file while permitting
//! reversible `DROP TABLE IF EXISTS` statements inside `down()`.

use anyhow::Result;
use serde::Serialize;
use std::fs;
use std::path::Path;

/// Severity level for a migration safety finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationSeverity {
    /// Blocks deployment unless explicitly marked with `MIGRATION_ALLOW_DESTRUCTIVE`.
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

/// Analyze a single migration source string (only the `up()` section before `async fn down(`).
#[must_use]
pub fn check_migration_source(file: &str, src: &str) -> Vec<MigrationFinding> {
    if src.contains("MIGRATION_ALLOW_DESTRUCTIVE") {
        return Vec::new();
    }
    let up_section = src.split("async fn down(").next().unwrap_or(src);
    let up_upper = up_section.to_ascii_uppercase();
    let has_default_in_up = up_upper.contains("DEFAULT ");
    let mut findings = Vec::new();

    for (idx, raw_line) in up_section.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("//") || trimmed.contains("MIGRATION_ALLOW_DESTRUCTIVE") {
            continue;
        }
        let line_no = idx + 1;
        let upper = trimmed.to_ascii_uppercase();

        if upper.contains("DROP TABLE") {
            findings.push(MigrationFinding {
                file: file.to_string(),
                line: line_no,
                severity: MigrationSeverity::Error,
                rule: "drop_table_in_up".to_string(),
                message: "DROP TABLE in up() destroys data; add MIGRATION_ALLOW_DESTRUCTIVE if intentional."
                    .to_string(),
            });
        }
        if upper.contains("DROP COLUMN") {
            findings.push(MigrationFinding {
                file: file.to_string(),
                line: line_no,
                severity: MigrationSeverity::Error,
                rule: "drop_column_in_up".to_string(),
                message:
                    "DROP COLUMN in up() destroys data; prefer expand-and-contract migrations."
                        .to_string(),
            });
        }
        if upper.contains("TRUNCATE ") || upper == "TRUNCATE" || upper.contains("TRUNCATE;") {
            findings.push(MigrationFinding {
                file: file.to_string(),
                line: line_no,
                severity: MigrationSeverity::Error,
                rule: "truncate_in_up".to_string(),
                message: "TRUNCATE in up() wipes table rows.".to_string(),
            });
        }
        if let Some(pos) = upper.find("DELETE FROM") {
            let lookahead: String = upper[pos..].chars().take(120).collect();
            if !lookahead.contains("WHERE ") {
                findings.push(MigrationFinding {
                    file: file.to_string(),
                    line: line_no,
                    severity: MigrationSeverity::Error,
                    rule: "unbounded_delete_in_up".to_string(),
                    message: "DELETE FROM without WHERE clause in up() wipes all rows.".to_string(),
                });
            }
        }
        if upper.contains("SET NOT NULL") && !has_default_in_up {
            findings.push(MigrationFinding {
                file: file.to_string(),
                line: line_no,
                severity: MigrationSeverity::Error,
                rule: "set_not_null_without_default".to_string(),
                message: "ALTER COLUMN ... SET NOT NULL without a DEFAULT in up() may lock/fail on existing rows."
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
        if upper.contains("ADD COLUMN") && upper.contains("NOT NULL") && !upper.contains("DEFAULT ")
        {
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
        "#;
        let findings = check_migration_source("m0099_bad.rs", unsafe_up);
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.severity == MigrationSeverity::Error)
                .count(),
            5
        );
        assert_eq!(
            findings
                .iter()
                .filter(|f| f.severity == MigrationSeverity::Warning)
                .count(),
            2
        );
    }

    #[test]
    fn allow_override_suppresses_findings() {
        let src = "// MIGRATION_ALLOW_DESTRUCTIVE\nasync fn up() { \"DROP TABLE temp;\"; }";
        assert!(check_migration_source("m0099_override.rs", src).is_empty());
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
