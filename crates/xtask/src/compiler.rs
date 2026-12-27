//! Deterministic Full-Stack Vertical-Slice Compiler.
//!
//! Compiles a validated [`FeatureSpec`] into:
//! - Reversible SeaORM migration (`crates/app-migrations/src/m000N_create_<table>.rs`)
//! - Hexagonal entity, typestate workflow, repository, InMemory fake & tests (`crates/app-db/src/gen_<entity>.rs`)
//! - OpenAPI 3.1 CRUD (+ transition) routes (`services/api-gateway/src/gen_<entity>.rs`)
//! - Optional background/scheduled job stubs (`crates/app-jobs/src/job_<name>.rs`)
//! - Typed `shadcn/ui` management view (`ui/src/components/gen/<Pascal>View.tsx`)
//!
//! All injections into shared files use idempotent `FACTORY_ANCHOR` markers, and all custom
//! code inside `FACTORY_FILL_BEGIN/END` blocks is preserved across regenerations.

use crate::anchors::{
    CommentStyle, preserve_fill_slots, remove_anchored_block, upsert_anchored_block,
};
use crate::spec::{FeatureSpec, FieldSpec, FieldType, JobDef, WorkflowSpec, validate_snake_ident};
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Execution options for [`compile_entity_spec`].
#[derive(Debug, Clone, Default)]
pub struct GenerateOptions {
    /// Preview planned file writes without mutating the repository.
    pub dry_run: bool,
    /// Optional layer subset (`migration`, `db`, `api`, `job`, `ui`).
    pub only: Option<BTreeSet<String>>,
}

impl GenerateOptions {
    fn wants(&self, layer: &str) -> bool {
        self.only.as_ref().is_none_or(|set| set.contains(layer))
    }
}

/// Convert `snake_case` to `PascalCase`.
#[must_use]
pub fn to_pascal(snake: &str) -> String {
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

/// Pluralize a singular English snake_case noun deterministically.
#[must_use]
pub fn pluralize(singular: &str) -> String {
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

fn validate_kebab_name(raw: &str, label: &str) -> Result<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 40 {
        anyhow::bail!("{label} '{s}' must be 1..=40 characters");
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap_or('-');
    if !first.is_ascii_lowercase()
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        anyhow::bail!("{label} '{s}' must match ^[a-z][a-z0-9-]*$");
    }
    Ok(s.to_string())
}

fn write_or_preview(
    path: &Path,
    content: &str,
    dry_run: bool,
    report: &mut Vec<String>,
) -> Result<()> {
    let final_content = if path.exists() {
        let existing = fs::read_to_string(path)?;
        preserve_fill_slots(&existing, content)
    } else {
        content.to_string()
    };
    if dry_run {
        report.push(format!(
            "[DRY-RUN] write {} ({} bytes)",
            path.display(),
            final_content.len()
        ));
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, final_content)?;
    report.push(format!("[WROTE] {}", path.display()));
    Ok(())
}

struct AnchorPatch<'a> {
    anchor: &'a str,
    marker_id: &'a str,
    style: CommentStyle,
    block: &'a str,
}

fn patch_anchor(
    path: &Path,
    patch: &AnchorPatch<'_>,
    dry_run: bool,
    report: &mut Vec<String>,
) -> Result<()> {
    let existing =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let updated = upsert_anchored_block(
        &existing,
        patch.anchor,
        patch.marker_id,
        patch.style,
        patch.block,
    )?;
    if dry_run {
        report.push(format!(
            "[DRY-RUN] anchor '{}' in {}",
            patch.marker_id,
            path.display()
        ));
        return Ok(());
    }
    if updated != existing {
        fs::write(path, updated)?;
        report.push(format!(
            "[ANCHORED] '{}' in {}",
            patch.marker_id,
            path.display()
        ));
    } else {
        report.push(format!(
            "[UNCHANGED] '{}' in {}",
            patch.marker_id,
            path.display()
        ));
    }
    Ok(())
}

struct EmitCtx<'a> {
    root: &'a Path,
    spec: &'a FeatureSpec,
    entity: &'a str,
    table: String,
    pascal: String,
    dry_run: bool,
    report: Vec<String>,
}

fn table_name(spec: &FeatureSpec) -> String {
    spec.table
        .clone()
        .unwrap_or_else(|| pluralize(&spec.entity))
}

fn format_sql_default(f: &FieldSpec, raw: &str) -> String {
    let trimmed = raw.trim();
    match f.field_type {
        FieldType::Bool => {
            if trimmed.eq_ignore_ascii_case("true") {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            }
        }
        FieldType::I64 | FieldType::F64 => trimmed.to_string(),
        FieldType::String | FieldType::Text | FieldType::Enum => {
            format!("'{}'", trimmed.replace('\'', "''"))
        }
        FieldType::Uuid => {
            if trimmed.eq_ignore_ascii_case("gen_random_uuid()") {
                "gen_random_uuid()".to_string()
            } else {
                format!("'{trimmed}'::uuid")
            }
        }
        FieldType::Timestamp => {
            if trimmed.eq_ignore_ascii_case("current_timestamp") {
                "CURRENT_TIMESTAMP".to_string()
            } else {
                "NOW()".to_string()
            }
        }
        FieldType::Date => {
            if trimmed.eq_ignore_ascii_case("current_date") {
                "CURRENT_DATE".to_string()
            } else {
                format!("'{trimmed}'::date")
            }
        }
        FieldType::Json => format!("'{trimmed}'::jsonb"),
    }
}

fn sql_type(f: &FieldSpec) -> String {
    let base = match f.field_type {
        FieldType::String | FieldType::Enum => format!("VARCHAR({})", f.max_len.unwrap_or(255)),
        FieldType::Text => "TEXT".to_string(),
        FieldType::I64 => "BIGINT".to_string(),
        FieldType::F64 => "DOUBLE PRECISION".to_string(),
        FieldType::Bool => "BOOLEAN".to_string(),
        FieldType::Uuid => "UUID".to_string(),
        FieldType::Date => "DATE".to_string(),
        FieldType::Timestamp => "TIMESTAMPTZ".to_string(),
        FieldType::Json => "JSONB".to_string(),
    };
    let mut clause = base;
    if !f.nullable {
        clause.push_str(" NOT NULL");
    }
    if f.unique {
        clause.push_str(" UNIQUE");
    }
    if let Some(def) = &f.default {
        let _ = write!(clause, " DEFAULT {}", format_sql_default(f, def));
    } else if !f.nullable {
        match f.field_type {
            FieldType::String | FieldType::Text => clause.push_str(" DEFAULT ''"),
            FieldType::I64 | FieldType::F64 => clause.push_str(" DEFAULT 0"),
            FieldType::Bool => clause.push_str(" DEFAULT FALSE"),
            FieldType::Json => clause.push_str(" DEFAULT '{}'::jsonb"),
            FieldType::Enum => {
                if let Some(first) = f.values.first() {
                    let _ = write!(clause, " DEFAULT '{first}'");
                }
            }
            FieldType::Uuid | FieldType::Date | FieldType::Timestamp => {}
        }
    }
    if f.field_type == FieldType::Enum && !f.values.is_empty() {
        let vals = f
            .values
            .iter()
            .map(|v| format!("'{v}'"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = write!(clause, " CHECK ({} IN ({vals}))", f.name);
    }
    if let Some(ref_target) = &f.references {
        let (ref_table, ref_col) = match ref_target.split_once('.') {
            Some((t, c)) => (t, c),
            None => (ref_target.as_str(), "id"),
        };
        let on_delete = if f.nullable { "SET NULL" } else { "RESTRICT" };
        let _ = write!(
            clause,
            " REFERENCES {ref_table}({ref_col}) ON DELETE {on_delete}"
        );
    }
    clause
}

fn rust_field_type(f: &FieldSpec, for_sea_orm: bool) -> String {
    let base = match f.field_type {
        FieldType::String | FieldType::Text | FieldType::Enum => "String",
        FieldType::I64 => "i64",
        FieldType::F64 => "f64",
        FieldType::Bool => "bool",
        FieldType::Uuid => "Uuid",
        FieldType::Date => "chrono::NaiveDate",
        FieldType::Timestamp => "chrono::DateTime<Utc>",
        FieldType::Json => {
            if for_sea_orm {
                "Json"
            } else {
                "serde_json::Value"
            }
        }
    };
    if f.nullable {
        format!("Option<{base}>")
    } else {
        base.to_string()
    }
}

fn sample_rust_value(f: &FieldSpec, variant: usize) -> String {
    let inner = match f.field_type {
        FieldType::String => format!("\"sample-{}-{variant}\".to_string()", f.name),
        FieldType::Text => format!("\"body-{variant}\".to_string()"),
        FieldType::Enum => {
            let v = f
                .values
                .get(variant % f.values.len().max(1))
                .map_or("other", String::as_str);
            format!("\"{v}\".to_string()")
        }
        FieldType::I64 => format!("{}", (variant + 1) * 100),
        FieldType::F64 => format!("{}.5", variant + 1),
        FieldType::Bool => variant.is_multiple_of(2).to_string(),
        FieldType::Uuid => "Uuid::nil()".to_string(),
        FieldType::Date => {
            "chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap_or_default()".to_string()
        }
        FieldType::Timestamp => "Utc::now()".to_string(),
        FieldType::Json => "serde_json::json!({})".to_string(),
    };
    if f.nullable {
        format!("Some({inner})")
    } else {
        inner
    }
}

/// Compile a validated [`FeatureSpec`] across all requested layers idempotently.
pub fn compile_entity_spec(
    root: &Path,
    spec: &FeatureSpec,
    opts: &GenerateOptions,
) -> Result<Vec<String>> {
    let mut ctx = EmitCtx {
        root,
        spec,
        entity: &spec.entity,
        table: table_name(spec),
        pascal: to_pascal(&spec.entity),
        dry_run: opts.dry_run,
        report: Vec::new(),
    };

    if opts.wants("migration") {
        emit_migration(&mut ctx)?;
    }
    if opts.wants("db") {
        emit_db(&mut ctx)?;
    }
    if opts.wants("api") && spec.api.enabled {
        emit_api(&mut ctx)?;
    }
    if opts.wants("job") {
        for job in &spec.jobs {
            emit_job(ctx.root, job, ctx.dry_run, &mut ctx.report)?;
        }
    }
    if opts.wants("ui") && spec.ui.enabled {
        emit_ui(&mut ctx)?;
    }
    Ok(ctx.report)
}

fn find_or_allocate_migration(mig_dir: &Path, table: &str) -> Result<String> {
    let suffix = format!("_create_{table}.rs");
    let mut max_num: u32 = 0;
    if let Ok(entries) = fs::read_dir(mig_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('m') && name.ends_with(&suffix) {
                return Ok(name.trim_end_matches(".rs").to_string());
            }
            if let Some(rest) = name.strip_prefix('m')
                && let Some((num_str, _)) = rest.split_once('_')
                && let Ok(n) = num_str.parse::<u32>()
            {
                max_num = max_num.max(n);
            }
        }
    }
    Ok(format!("m{:04}_create_{table}", max_num + 1))
}

fn emit_migration(ctx: &mut EmitCtx<'_>) -> Result<()> {
    let root = ctx.root;
    let spec = ctx.spec;
    let table = ctx.table.as_str();
    let dry_run = ctx.dry_run;
    let report = &mut ctx.report;
    let mig_dir = root.join("crates/app-migrations/src");
    let mod_stem = find_or_allocate_migration(&mig_dir, table)?;
    let prefix = mod_stem.split('_').next().unwrap_or(&mod_stem);

    let mut cols = String::new();
    let mut indexes = String::new();
    for f in &spec.fields {
        let _ = writeln!(cols, "                    {} {},", f.name, sql_type(f));
        if f.indexed || f.references.is_some() {
            let _ = writeln!(
                indexes,
                "                CREATE INDEX IF NOT EXISTS idx_{table}_{col} ON {table} ({col});",
                col = f.name
            );
        }
    }
    if let Some(wf) = &spec.workflow {
        let vals = wf
            .states
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            cols,
            "                    status VARCHAR(64) NOT NULL DEFAULT '{}' CHECK (status IN ({vals})),",
            wf.initial
        );
        let _ = writeln!(
            indexes,
            "                CREATE INDEX IF NOT EXISTS idx_{table}_status ON {table} (status);"
        );
    }
    if spec.searchable {
        let text_cols: Vec<String> = spec
            .fields
            .iter()
            .filter(|f| matches!(f.field_type, FieldType::String | FieldType::Text))
            .map(|f| format!("coalesce({}, '')", f.name))
            .collect();
        if !text_cols.is_empty() {
            let expr = text_cols.join(" || ' ' || ");
            let _ = writeln!(
                cols,
                "                    search_tsv tsvector GENERATED ALWAYS AS (to_tsvector('english', {expr})) STORED,"
            );
            let _ = writeln!(
                indexes,
                "                CREATE INDEX IF NOT EXISTS idx_{table}_search_tsv ON {table} USING GIN (search_tsv);"
            );
        }
    }
    if spec.embeddable {
        cols.push_str("                    embedding vector(16),\n");
        let _ = writeln!(
            indexes,
            "                CREATE INDEX IF NOT EXISTS idx_{table}_embedding ON {table} USING hnsw (embedding vector_cosine_ops);"
        );
    }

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
{cols}                    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                );
                CREATE INDEX IF NOT EXISTS idx_{table}_created_at ON {table} (created_at DESC);
{indexes}                "#,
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
"##
    );

    let dest = mig_dir.join(format!("{mod_stem}.rs"));
    write_or_preview(&dest, &code, dry_run, report)?;
    let lib_rs = mig_dir.join("lib.rs");
    patch_anchor(
        &lib_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:migration_mods",
            marker_id: &format!("mig_{}", spec.entity),
            style: CommentStyle::Slash,
            block: &format!("mod {mod_stem};"),
        },
        dry_run,
        report,
    )?;
    patch_anchor(
        &lib_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:migration_list",
            marker_id: &format!("mig_list_{}", spec.entity),
            style: CommentStyle::Slash,
            block: &format!("            Box::new({mod_stem}::Migration),"),
        },
        dry_run,
        report,
    )?;
    let mig_doc = root.join("docs/MIGRATION.md");
    patch_anchor(
        &mig_doc,
        &AnchorPatch {
            anchor: "<!-- FACTORY_ANCHOR:migrations_table -->",
            marker_id: &format!("mig_doc_{}", spec.entity),
            style: CommentStyle::Html,
            block: &format!("| `{prefix}` | `{table}` (generated from spec) |"),
        },
        dry_run,
        report,
    )?;
    Ok(())
}

fn emit_workflow_enum(pascal: &str, wf: &WorkflowSpec) -> String {
    let mut variants = String::new();
    let mut as_str_arms = String::new();
    let mut parse_arms = String::new();
    let mut trans_arms = Vec::new();

    for state in &wf.states {
        let v = to_pascal(state);
        let _ = writeln!(variants, "    /// Workflow state `{state}`.\n    {v},");
        let _ = writeln!(as_str_arms, "            Self::{v} => \"{state}\",");
        let _ = writeln!(parse_arms, "            \"{state}\" => Some(Self::{v}),");
    }
    for t in &wf.transitions {
        let from_v = to_pascal(&t.from);
        let to_v = to_pascal(&t.to);
        trans_arms.push(format!("(Self::{from_v}, Self::{to_v})"));
    }
    let trans_expr = trans_arms.join(" | ");

    let initial_v = to_pascal(&wf.initial);
    format!(
        r#"/// Typestate workflow status enum for `{pascal}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum {pascal}Status {{
{variants}}}

impl {pascal}Status {{
    /// Initial workflow state assigned on creation.
    #[must_use]
    pub const fn initial() -> Self {{
        Self::{initial_v}
    }}

    /// Stable lowercase database representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {{
        match self {{
{as_str_arms}        }}
    }}

    /// Parse a database string into a typed workflow state.
    #[must_use]
    pub fn parse_status(raw: &str) -> Option<Self> {{
        match raw.trim() {{
{parse_arms}            _ => None,
        }}
    }}

    /// Check whether transitioning from `self` to `next` is allowed.
    #[must_use]
    pub const fn can_transition(&self, next: Self) -> bool {{
        matches!((self, next), {trans_expr})
    }}

    /// Validate and execute a transition, returning [`AppError::Validation`] if illegal.
    pub fn transition(self, next: Self) -> AppResult<Self> {{
        if self.can_transition(next) {{
            Ok(next)
        }} else {{
            Err(AppError::Validation(format!(
                "invalid {pascal} transition: '{{}}' -> '{{}}'",
                self.as_str(),
                next.as_str()
            )))
        }}
    }}
}}
"#
    )
}

fn emit_db(ctx: &mut EmitCtx<'_>) -> Result<()> {
    let root = ctx.root;
    let spec = ctx.spec;
    let entity = ctx.entity;
    let table = ctx.table.as_str();
    let pascal = ctx.pascal.as_str();
    let dry_run = ctx.dry_run;
    let report = &mut ctx.report;
    let mut model_fields = String::new();
    let mut input_fields = String::new();
    let mut create_sets = String::new();
    let mut update_sets = String::new();
    let mut mem_create_fields = String::new();
    let mut mem_update_fields = String::new();
    let mut sample_a = String::new();
    let mut sample_b = String::new();

    for f in &spec.fields {
        let model_ty = rust_field_type(f, true);
        let dto_ty = rust_field_type(f, false);
        let _ = writeln!(
            model_fields,
            "        /// Field `{}`.\n        pub {}: {model_ty},",
            f.name, f.name
        );
        let _ = writeln!(
            input_fields,
            "    /// Field `{}`.\n    pub {}: {dto_ty},",
            f.name, f.name
        );
        let _ = writeln!(
            create_sets,
            "            {col}: Set(input.{col}),",
            col = f.name
        );
        let _ = writeln!(
            update_sets,
            "        active.{col} = Set(input.{col});",
            col = f.name
        );
        let _ = writeln!(
            mem_create_fields,
            "            {col}: input.{col},",
            col = f.name
        );
        let _ = writeln!(
            mem_update_fields,
            "        rec.{col} = input.{col};",
            col = f.name
        );
        let _ = writeln!(
            sample_a,
            "            {col}: {},",
            sample_rust_value(f, 0),
            col = f.name
        );
        let _ = writeln!(
            sample_b,
            "            {col}: {},",
            sample_rust_value(f, 1),
            col = f.name
        );
    }

    let (
        wf_enum,
        wf_model_field,
        wf_create_set,
        wf_mem_status,
        wf_trait,
        wf_pg_impl,
        wf_mem_impl,
        wf_test,
    ) = if let Some(wf) = &spec.workflow {
        let mut trans_asserts = String::new();
        for t in &wf.transitions {
            let fv = to_pascal(&t.from);
            let tv = to_pascal(&t.to);
            let _ = writeln!(
                trans_asserts,
                "        assert!({pascal}Status::{fv}.can_transition({pascal}Status::{tv}));"
            );
        }
        let init_v = to_pascal(&wf.initial);
        (
            emit_workflow_enum(pascal, wf),
            "        /// Current workflow status.\n        pub status: String,\n",
            format!("            status: Set({pascal}Status::initial().as_str().to_string()),\n"),
            format!("            status: {pascal}Status::initial().as_str().to_string(),\n"),
            format!(
                "    /// Transition workflow status for an existing record.\n    async fn transition_status(&self, id: Uuid, next: {pascal}Status) -> AppResult<Option<{entity}::Model>>;\n"
            ),
            format!(
                r#"    async fn transition_status(&self, id: Uuid, next: {pascal}Status) -> AppResult<Option<{entity}::Model>> {{
        let Some(existing) = self.find_by_id(id).await? else {{
            return Ok(None);
        }};
        let current = {pascal}Status::parse_status(&existing.status)
            .ok_or_else(|| AppError::Internal(format!("unknown status '{{}}'", existing.status)))?;
        let target = current.transition(next)?;
        let mut active: {entity}::ActiveModel = existing.into();
        active.status = Set(target.as_str().to_string());
        active.updated_at = Set(Utc::now());
        active
            .update(self.db.conn())
            .await
            .map(Some)
            .map_err(|e| AppError::Database(format!("transition {entity} failed: {{e}}")))
    }}
"#
            ),
            format!(
                r#"    async fn transition_status(&self, id: Uuid, next: {pascal}Status) -> AppResult<Option<{entity}::Model>> {{
        let mut guard = self.rows.write().await;
        let Some(rec) = guard.get_mut(&id) else {{
            return Ok(None);
        }};
        let current = {pascal}Status::parse_status(&rec.status)
            .ok_or_else(|| AppError::Internal(format!("unknown status '{{}}'", rec.status)))?;
        let target = current.transition(next)?;
        rec.status = target.as_str().to_string();
        rec.updated_at = Utc::now();
        Ok(Some(rec.clone()))
    }}
"#
            ),
            format!(
                r#"    #[tokio::test]
    async fn {entity}_workflow_enforces_transitions() {{
        assert!(!{pascal}Status::{init_v}.can_transition({pascal}Status::{init_v}));
{trans_asserts}    }}
"#
            ),
        )
    } else {
        (
            String::new(),
            "",
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        )
    };

    let code = format!(
        r#"//! Generated hexagonal DB entity, repository, and in-memory fake for `{entity}`.
//! Regenerated safely from spec; custom code inside `FACTORY_FILL` markers is preserved.

use app_core::{{AppError, AppResult, PageRequest, PageResponse}};
use app_pools::DbPool;
use async_trait::async_trait;
use chrono::Utc;
use sea_orm::{{ActiveModelTrait, EntityTrait, PaginatorTrait, QueryOrder, QuerySelect, Set}};
use serde::{{Deserialize, Serialize}};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

{wf_enum}/// SeaORM entity module for `{table}`.
pub mod {entity} {{
    use chrono::{{DateTime, Utc}};
    use sea_orm::entity::prelude::*;
    use serde::{{Deserialize, Serialize}};
    use uuid::Uuid;

    /// OLTP entity stored in `public.{table}`.
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
    #[sea_orm(table_name = "{table}")]
    pub struct Model {{
        /// Primary key (UUIDv7).
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
{model_fields}{wf_model_field}        /// Creation timestamp (UTC).
        pub created_at: DateTime<Utc>,
        /// Last update timestamp (UTC).
        pub updated_at: DateTime<Utc>,
    }}

    /// Entity relations.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {{}}

    impl ActiveModelBehavior for ActiveModel {{}}
}}

/// Creation payload for `{entity}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct New{pascal} {{
{input_fields}}}

/// Full replacement update payload for `{entity}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update{pascal} {{
{input_fields}}}

/// Validate domain invariants before persisting a new `{entity}`.
pub fn validate_new_{entity}(_input: &New{pascal}) -> AppResult<()> {{
    // FACTORY_FILL_BEGIN({entity}_validate)
    Ok(())
    // FACTORY_FILL_END({entity}_validate)
}}

/// Hexagonal persistence port for `{entity}`.
#[async_trait]
pub trait {pascal}Store: Send + Sync {{
    /// Insert a new `{entity}` record.
    async fn create(&self, input: New{pascal}) -> AppResult<{entity}::Model>;
    /// Find a record by primary key.
    async fn find_by_id(&self, id: Uuid) -> AppResult<Option<{entity}::Model>>;
    /// Return a bounded page ordered newest first.
    async fn list(&self, page: PageRequest) -> AppResult<PageResponse<{entity}::Model>>;
    /// Update an existing record by primary key.
    async fn update(&self, id: Uuid, input: Update{pascal}) -> AppResult<Option<{entity}::Model>>;
    /// Delete a record by primary key; returns `true` if deleted.
    async fn delete(&self, id: Uuid) -> AppResult<bool>;
{wf_trait}}}

/// SeaORM repository backed strictly by [`DbPool`].
#[derive(Clone)]
pub struct {pascal}Repository {{
    db: DbPool,
}}

impl {pascal}Repository {{
    /// Construct a repository over the enforced [`DbPool`].
    #[must_use]
    pub fn new(db: DbPool) -> Self {{
        Self {{ db }}
    }}
}}

#[async_trait]
impl {pascal}Store for {pascal}Repository {{
    async fn create(&self, input: New{pascal}) -> AppResult<{entity}::Model> {{
        validate_new_{entity}(&input)?;
        let now = Utc::now();
        let active = {entity}::ActiveModel {{
            id: Set(Uuid::now_v7()),
{create_sets}{wf_create_set}            created_at: Set(now),
            updated_at: Set(now),
        }};
        active
            .insert(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("insert {entity} failed: {{e}}")))
    }}

    async fn find_by_id(&self, id: Uuid) -> AppResult<Option<{entity}::Model>> {{
        {entity}::Entity::find_by_id(id)
            .one(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("find {entity} failed: {{e}}")))
    }}

    async fn list(&self, page: PageRequest) -> AppResult<PageResponse<{entity}::Model>> {{
        let (offset, limit) = page.validate()?;
        let total = {entity}::Entity::find()
            .count(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("count {table} failed: {{e}}")))?;
        let items = {entity}::Entity::find()
            .order_by_desc({entity}::Column::CreatedAt)
            .offset(offset)
            .limit(limit)
            .all(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("list {table} failed: {{e}}")))?;
        Ok(PageResponse {{
            items,
            page: page.page,
            per_page: page.per_page,
            total,
        }})
    }}

    async fn update(&self, id: Uuid, input: Update{pascal}) -> AppResult<Option<{entity}::Model>> {{
        let Some(existing) = self.find_by_id(id).await? else {{
            return Ok(None);
        }};
        let mut active: {entity}::ActiveModel = existing.into();
{update_sets}        active.updated_at = Set(Utc::now());
        active
            .update(self.db.conn())
            .await
            .map(Some)
            .map_err(|e| AppError::Database(format!("update {entity} failed: {{e}}")))
    }}

    async fn delete(&self, id: Uuid) -> AppResult<bool> {{
        let res = {entity}::Entity::delete_by_id(id)
            .exec(self.db.conn())
            .await
            .map_err(|e| AppError::Database(format!("delete {entity} failed: {{e}}")))?;
        Ok(res.rows_affected > 0)
    }}
{wf_pg_impl}}}

/// In-memory fake implementing [`{pascal}Store`] for fast unit tests.
#[derive(Clone, Default)]
pub struct InMemory{pascal}Store {{
    rows: Arc<RwLock<BTreeMap<Uuid, {entity}::Model>>>,
}}

#[async_trait]
impl {pascal}Store for InMemory{pascal}Store {{
    async fn create(&self, input: New{pascal}) -> AppResult<{entity}::Model> {{
        validate_new_{entity}(&input)?;
        let now = Utc::now();
        let rec = {entity}::Model {{
            id: Uuid::now_v7(),
{mem_create_fields}{wf_mem_status}            created_at: now,
            updated_at: now,
        }};
        self.rows.write().await.insert(rec.id, rec.clone());
        Ok(rec)
    }}

    async fn find_by_id(&self, id: Uuid) -> AppResult<Option<{entity}::Model>> {{
        Ok(self.rows.read().await.get(&id).cloned())
    }}

    async fn list(&self, page: PageRequest) -> AppResult<PageResponse<{entity}::Model>> {{
        let (offset, limit) = page.validate()?;
        let guard = self.rows.read().await;
        let total = u64::try_from(guard.len()).unwrap_or(0);
        let skip = usize::try_from(offset).unwrap_or(0);
        let take = usize::try_from(limit).unwrap_or(20);
        let items = guard.values().rev().skip(skip).take(take).cloned().collect();
        Ok(PageResponse {{
            items,
            page: page.page,
            per_page: page.per_page,
            total,
        }})
    }}

    async fn update(&self, id: Uuid, input: Update{pascal}) -> AppResult<Option<{entity}::Model>> {{
        let mut guard = self.rows.write().await;
        let Some(rec) = guard.get_mut(&id) else {{
            return Ok(None);
        }};
{mem_update_fields}        rec.updated_at = Utc::now();
        Ok(Some(rec.clone()))
    }}

    async fn delete(&self, id: Uuid) -> AppResult<bool> {{
        Ok(self.rows.write().await.remove(&id).is_some())
    }}
{wf_mem_impl}}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[tokio::test]
    async fn {entity}_in_memory_crud_round_trip() {{
        let store = InMemory{pascal}Store::default();
        let created = store
            .create(New{pascal} {{
{sample_a}            }})
            .await
            .expect("create ok");
        let fetched = store.find_by_id(created.id).await.expect("find ok");
        assert!(fetched.is_some());
        let page = store
            .list(PageRequest {{ page: 1, per_page: 10 }})
            .await
            .expect("list ok");
        assert_eq!(page.total, 1);
        let updated = store
            .update(
                created.id,
                Update{pascal} {{
{sample_b}                }},
            )
            .await
            .expect("update ok");
        assert!(updated.is_some());
        assert_eq!(store.delete(created.id).await.ok(), Some(true));
        assert_eq!(store.delete(created.id).await.ok(), Some(false));
    }}

{wf_test}}}
"#
    );

    let dest = root.join(format!("crates/app-db/src/gen_{entity}.rs"));
    write_or_preview(&dest, &code, dry_run, report)?;
    let lib_rs = root.join("crates/app-db/src/lib.rs");
    patch_anchor(
        &lib_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:db_modules",
            marker_id: &format!("db_mod_{entity}"),
            style: CommentStyle::Slash,
            block: &format!("pub mod gen_{entity};"),
        },
        dry_run,
        report,
    )?;
    let reexport = if spec.workflow.is_some() {
        format!(
            "pub use gen_{entity}::{{InMemory{pascal}Store, New{pascal}, Update{pascal}, {pascal}Repository, {pascal}Status, {pascal}Store, {entity}}};"
        )
    } else {
        format!(
            "pub use gen_{entity}::{{InMemory{pascal}Store, New{pascal}, Update{pascal}, {pascal}Repository, {pascal}Store, {entity}}};"
        )
    };
    patch_anchor(
        &lib_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:db_reexports",
            marker_id: &format!("db_reexport_{entity}"),
            style: CommentStyle::Slash,
            block: &reexport,
        },
        dry_run,
        report,
    )?;
    Ok(())
}

fn emit_api(ctx: &mut EmitCtx<'_>) -> Result<()> {
    let root = ctx.root;
    let spec = ctx.spec;
    let entity = ctx.entity;
    let table = ctx.table.as_str();
    let pascal = ctx.pascal.as_str();
    let dry_run = ctx.dry_run;
    let report = &mut ctx.report;
    let mut dto_fields = String::new();
    let mut req_fields = String::new();
    let mut model_to_dto = String::new();
    let mut req_to_new = String::new();
    let mut req_to_upd = String::new();

    for f in &spec.fields {
        let ty = rust_field_type(f, false);
        let _ = writeln!(dto_fields, "    pub {}: {ty},", f.name);
        let _ = writeln!(req_fields, "    pub {}: {ty},", f.name);
        let _ = writeln!(model_to_dto, "            {col}: m.{col},", col = f.name);
        let _ = writeln!(req_to_new, "            {col}: req.{col},", col = f.name);
        let _ = writeln!(req_to_upd, "            {col}: req.{col},", col = f.name);
    }

    let has_wf = spec.workflow.is_some();
    let wants = |r: &str| spec.api.routes.is_empty() || spec.api.routes.iter().any(|x| x == r);
    let want_list = wants("list");
    let want_get = wants("get");
    let want_create = wants("create");
    let want_update = wants("update");
    let want_delete = wants("delete");
    let wf_dto_field = if has_wf {
        "    pub status: String,\n"
    } else {
        ""
    };
    let wf_from_model = if has_wf {
        "            status: m.status,\n"
    } else {
        ""
    };
    let use_cache = if spec.api.cached && want_get {
        "use app_cache::{get_or_load_json, jittered_ttl};\n"
    } else {
        ""
    };
    let use_events = if spec.api.publish_events && want_create {
        "use app_events::publish_event;\n"
    } else {
        ""
    };
    let use_notify = if spec.api.notify_on_create && want_create {
        "use app_notify::{Notification, NotifySeverity};\n"
    } else {
        ""
    };
    let need_dto = want_list || want_get || want_create || want_update || has_wf;
    let need_json = need_dto;
    let need_chrono = need_dto;
    let need_to_schema = need_dto;
    let need_query = want_list;
    let need_path = want_get || want_update || want_delete || has_wf;
    let need_status = want_create || want_delete;
    let need_page_req = want_list;
    let need_app_err = want_get || want_update || want_delete || has_wf;
    let need_new = want_create;
    let need_upd = want_update;

    let mut core_imports = Vec::new();
    if need_app_err {
        core_imports.push("AppError");
    }
    if need_page_req {
        core_imports.push("PageRequest");
    }
    let core_import_line = if core_imports.is_empty() {
        String::new()
    } else {
        format!("use app_core::{{{}}};\n", core_imports.join(", "))
    };

    let mut db_imports = Vec::new();
    if need_new {
        db_imports.push(format!("New{pascal}"));
    }
    if need_upd {
        db_imports.push(format!("Update{pascal}"));
    }
    db_imports.push(format!("{pascal}Repository"));
    db_imports.push(format!("{pascal}Store"));
    if has_wf {
        db_imports.push(format!("{pascal}Status"));
    }
    db_imports.push(entity.to_string());

    let mut extract_imports = Vec::new();
    if need_path {
        extract_imports.push("Path");
    }
    if need_query {
        extract_imports.push("Query");
    }
    extract_imports.push("State");
    let status_import = if need_status {
        ",\n    http::StatusCode"
    } else {
        ""
    };

    let get_body = if spec.api.cached {
        format!(
            r#"    let key = format!("{table}:{{id}}");
    let repo = {pascal}Repository::new(state.db.clone());
    let dto = get_or_load_json(&*state.cache, &key, jittered_ttl(60), || async move {{
        let found = repo
            .find_by_id(id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("{entity} '{{id}}' not found")))?;
        Ok({pascal}Dto::from(found))
    }})
    .await?;
    Ok(Json(dto))"#
        )
    } else {
        format!(
            r#"    let repo = {pascal}Repository::new(state.db.clone());
    let found = repo
        .find_by_id(id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("{entity} '{{id}}' not found")))?;
    Ok(Json({pascal}Dto::from(found)))"#
        )
    };

    let invalidate_cache = if spec.api.cached {
        format!(
            r#"    if let Err(err) = state.cache.del(&format!("{table}:{{id}}")).await {{
        tracing::warn!(error = %err, "{entity} cache invalidation failed");
    }}
"#
        )
    } else {
        String::new()
    };

    let emit_created_event = {
        let mut s = String::new();
        if spec.api.publish_events {
            s.push_str(&format!(
                r#"    if let Err(err) = publish_event(&*state.events, "events.{table}.created", Uuid::now_v7(), &dto).await {{
        tracing::warn!(error = %err, "{entity} event publish failed");
    }}
"#
            ));
        }
        if spec.api.notify_on_create {
            s.push_str(&format!(
                r#"    if let Err(err) = state.notifier.send(&Notification {{
        title: "New {entity} created".to_string(),
        message: format!("Created {entity} {{}}", dto.id),
        severity: NotifySeverity::Info,
    }}).await {{
        tracing::warn!(error = %err, "{entity} create notification failed");
    }}
"#
            ));
        }
        s
    };

    let mut router_lines = String::new();
    let mut collection_handlers = Vec::new();
    if want_list {
        collection_handlers.push(format!("list_{table}"));
    }
    if want_create {
        collection_handlers.push(format!("create_{entity}"));
    }
    if !collection_handlers.is_empty() {
        let _ = writeln!(
            router_lines,
            "        .routes(routes!({}))",
            collection_handlers.join(", ")
        );
    }
    let mut item_handlers = Vec::new();
    if want_get {
        item_handlers.push(format!("get_{entity}"));
    }
    if want_update {
        item_handlers.push(format!("update_{entity}"));
    }
    if want_delete {
        item_handlers.push(format!("delete_{entity}"));
    }
    if !item_handlers.is_empty() {
        let _ = writeln!(
            router_lines,
            "        .routes(routes!({}))",
            item_handlers.join(", ")
        );
    }
    if has_wf {
        let _ = writeln!(
            router_lines,
            "        .routes(routes!(transition_{entity}))"
        );
    }

    let mut extra_schemas = Vec::new();
    let list_query_def = if want_list {
        format!(
            r#"#[derive(Debug, Deserialize)]
pub(crate) struct {pascal}ListQuery {{
    page: Option<u64>,
    per_page: Option<u64>,
}}

#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct {pascal}PageDto {{
    pub items: Vec<{pascal}Dto>,
    pub page: u64,
    pub per_page: u64,
    pub total: u64,
}}

"#
        )
    } else {
        String::new()
    };
    if want_list {
        extra_schemas.push(format!("crate::gen_{entity}::{pascal}PageDto"));
    }
    let create_req_def = if want_create {
        extra_schemas.push(format!("crate::gen_{entity}::Create{pascal}Request"));
        format!(
            "#[derive(Debug, Deserialize, ToSchema)]\npub(crate) struct Create{pascal}Request {{\n{req_fields}}}\n\n"
        )
    } else {
        String::new()
    };
    let update_req_def = if want_update {
        extra_schemas.push(format!("crate::gen_{entity}::Update{pascal}Request"));
        format!(
            "#[derive(Debug, Deserialize, ToSchema)]\npub(crate) struct Update{pascal}Request {{\n{req_fields}}}\n\n"
        )
    } else {
        String::new()
    };

    let list_handler = if want_list {
        format!(
            r#"#[utoipa::path(
    get,
    path = "/api/v1/{table}",
    responses((status = 200, description = "Paginated {table}", body = {pascal}PageDto))
)]
async fn list_{table}(
    State(state): State<AppState>,
    Query(query): Query<{pascal}ListQuery>,
) -> Result<Json<{pascal}PageDto>, ApiError> {{
    let repo = {pascal}Repository::new(state.db.clone());
    let page = repo
        .list(PageRequest {{
            page: query.page.unwrap_or(1),
            per_page: query.per_page.unwrap_or(20),
        }})
        .await?;
    Ok(Json({pascal}PageDto {{
        items: page.items.into_iter().map(Into::into).collect(),
        page: page.page,
        per_page: page.per_page,
        total: page.total,
    }}))
}}

"#
        )
    } else {
        String::new()
    };

    let create_handler = if want_create {
        format!(
            r#"#[utoipa::path(
    post,
    path = "/api/v1/{table}",
    request_body = Create{pascal}Request,
    responses(
        (status = 201, description = "Created {entity}", body = {pascal}Dto),
        (status = 400, description = "Validation error", body = ErrorBody)
    )
)]
async fn create_{entity}(
    State(state): State<AppState>,
    Json(req): Json<Create{pascal}Request>,
) -> Result<(StatusCode, Json<{pascal}Dto>), ApiError> {{
    // FACTORY_FILL_BEGIN({entity}_create_hook)
    // FACTORY_FILL_END({entity}_create_hook)
    let repo = {pascal}Repository::new(state.db.clone());
    let created = repo
        .create(New{pascal} {{
{req_to_new}        }})
        .await?;
    let dto = {pascal}Dto::from(created);
{emit_created_event}    Ok((StatusCode::CREATED, Json(dto)))
}}

"#
        )
    } else {
        String::new()
    };

    let get_handler = if want_get {
        format!(
            r#"#[utoipa::path(
    get,
    path = "/api/v1/{table}/{{id}}",
    params(("id" = Uuid, Path, description = "{pascal} UUID")),
    responses(
        (status = 200, description = "{pascal} detail", body = {pascal}Dto),
        (status = 404, description = "Not found", body = ErrorBody)
    )
)]
async fn get_{entity}(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<{pascal}Dto>, ApiError> {{
{get_body}
}}

"#
        )
    } else {
        String::new()
    };

    let update_handler = if want_update {
        format!(
            r#"#[utoipa::path(
    put,
    path = "/api/v1/{table}/{{id}}",
    params(("id" = Uuid, Path, description = "{pascal} UUID")),
    request_body = Update{pascal}Request,
    responses(
        (status = 200, description = "Updated {entity}", body = {pascal}Dto),
        (status = 404, description = "Not found", body = ErrorBody)
    )
)]
async fn update_{entity}(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<Update{pascal}Request>,
) -> Result<Json<{pascal}Dto>, ApiError> {{
    let repo = {pascal}Repository::new(state.db.clone());
    let updated = repo
        .update(
            id,
            Update{pascal} {{
{req_to_upd}            }},
        )
        .await?
        .ok_or_else(|| AppError::NotFound(format!("{entity} '{{id}}' not found")))?;
{invalidate_cache}    Ok(Json({pascal}Dto::from(updated)))
}}

"#
        )
    } else {
        String::new()
    };

    let delete_handler = if want_delete {
        format!(
            r#"#[utoipa::path(
    delete,
    path = "/api/v1/{table}/{{id}}",
    params(("id" = Uuid, Path, description = "{pascal} UUID")),
    responses((status = 204, description = "Deleted"), (status = 404, description = "Not found"))
)]
async fn delete_{entity}(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {{
    let repo = {pascal}Repository::new(state.db.clone());
    if !repo.delete(id).await? {{
        return Err(ApiError::new(AppError::NotFound(format!(
            "{entity} '{{id}}' not found"
        ))));
    }}
{invalidate_cache}    Ok(StatusCode::NO_CONTENT)
}}

"#
        )
    } else {
        String::new()
    };

    let (wf_schema_def, wf_handler) = if has_wf {
        extra_schemas.push(format!("crate::gen_{entity}::Transition{pascal}Request"));
        (
            format!(
                r#"#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct Transition{pascal}Request {{
    pub status: String,
}}
"#
            ),
            format!(
                r#"#[utoipa::path(
    post,
    path = "/api/v1/{table}/{{id}}/transition",
    params(("id" = Uuid, Path, description = "{pascal} UUID")),
    request_body = Transition{pascal}Request,
    responses(
        (status = 200, description = "Transitioned {entity}", body = {pascal}Dto),
        (status = 400, description = "Invalid transition", body = ErrorBody),
        (status = 404, description = "Not found", body = ErrorBody)
    )
)]
async fn transition_{entity}(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<Transition{pascal}Request>,
) -> Result<Json<{pascal}Dto>, ApiError> {{
    let next = {pascal}Status::parse_status(&req.status)
        .ok_or_else(|| AppError::Validation(format!("unknown status '{{}}'", req.status)))?;
    let repo = {pascal}Repository::new(state.db.clone());
    let updated = repo
        .transition_status(id, next)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("{entity} '{{id}}' not found")))?;
{invalidate_cache}    Ok(Json({pascal}Dto::from(updated)))
}}
"#
            ),
        )
    } else {
        (String::new(), String::new())
    };
    let error_body_import = if want_create || want_get || want_update || has_wf {
        "{ApiError, ErrorBody}"
    } else {
        "ApiError"
    };
    let mut openapi_schemas = Vec::new();
    if need_dto {
        openapi_schemas.push(format!("crate::gen_{entity}::{pascal}Dto"));
    }
    openapi_schemas.extend(extra_schemas);
    let openapi_schema_list = openapi_schemas.join(", ");

    let extract_imports_str = extract_imports.join(", ");
    let axum_imports = if need_json {
        format!("    Json,\n    extract::{{{extract_imports_str}}}{status_import},")
    } else {
        format!("    extract::{{{extract_imports_str}}}{status_import},")
    };
    let chrono_import = if need_chrono {
        "use chrono::{DateTime, Utc};\n"
    } else {
        ""
    };
    let serde_import = if need_dto {
        "use serde::{Deserialize, Serialize};\n"
    } else {
        ""
    };
    let to_schema_import = if need_to_schema {
        "use utoipa::ToSchema;\n"
    } else {
        ""
    };
    let dto_block = if need_dto {
        format!(
            r#"#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub(crate) struct {pascal}Dto {{
    pub id: Uuid,
{dto_fields}{wf_dto_field}    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}}

{list_query_def}{wf_schema_def}impl From<{entity}::Model> for {pascal}Dto {{
    fn from(m: {entity}::Model) -> Self {{
        Self {{
            id: m.id,
{model_to_dto}{wf_from_model}            created_at: m.created_at,
            updated_at: m.updated_at,
        }}
    }}
}}

"#
        )
    } else {
        format!("{list_query_def}{wf_schema_def}")
    };

    let code = format!(
        r#"//! Generated OpenAPI 3.1 CRUD routes for `{entity}` in `api-gateway`.

use crate::AppState;
{use_cache}{core_import_line}use app_db::{{{db_imports}}};
{use_events}{use_notify}use app_http::{error_body_import};
use axum::{{
{axum_imports}
}};
{chrono_import}{serde_import}{to_schema_import}use utoipa_axum::{{router::OpenApiRouter, routes}};
use uuid::Uuid;

{create_req_def}{update_req_def}{dto_block}/// Mount generated `{table}` routes onto the gateway `OpenApiRouter`.
pub(crate) fn router() -> OpenApiRouter<AppState> {{
    OpenApiRouter::new()
{router_lines}}}

{list_handler}{create_handler}{get_handler}{update_handler}{delete_handler}{wf_handler}"#,
        db_imports = db_imports.join(", "),
    );

    let dest = root.join(format!("services/api-gateway/src/gen_{entity}.rs"));
    write_or_preview(&dest, &code, dry_run, report)?;
    let main_rs = root.join("services/api-gateway/src/main.rs");
    patch_anchor(
        &main_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:gateway_mods",
            marker_id: &format!("gw_mod_{entity}"),
            style: CommentStyle::Slash,
            block: &format!("mod gen_{entity};"),
        },
        dry_run,
        report,
    )?;
    patch_anchor(
        &main_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:gateway_openapi_schemas",
            marker_id: &format!("gw_schema_{entity}"),
            style: CommentStyle::Slash,
            block: &format!("        {openapi_schema_list},"),
        },
        dry_run,
        report,
    )?;
    patch_anchor(
        &main_rs,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:gateway_routes",
            marker_id: &format!("gw_routes_{entity}"),
            style: CommentStyle::Slash,
            block: &format!("        .merge(gen_{entity}::router())"),
        },
        dry_run,
        report,
    )?;
    Ok(())
}

fn emit_job(root: &Path, job: &JobDef, dry_run: bool, report: &mut Vec<String>) -> Result<()> {
    let name = validate_snake_ident(&job.name, "job name")?;
    let pascal = to_pascal(&name);
    let doc = if job.description.trim().is_empty() {
        format!("Generated background job handler `{pascal}Handler`.")
    } else {
        job.description.trim().to_string()
    };
    let code = format!(
        r#"//! {doc}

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

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn {name}_kind_matches_convention() {{
        assert_eq!({pascal}Handler.kind(), "app.{name}");
    }}
}}
"#
    );
    let dest = root.join(format!("crates/app-jobs/src/job_{name}.rs"));
    write_or_preview(&dest, &code, dry_run, report)?;
    patch_anchor(
        &root.join("crates/app-jobs/src/lib.rs"),
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:job_mods",
            marker_id: &format!("job_mod_{name}"),
            style: CommentStyle::Slash,
            block: &format!("pub mod job_{name};"),
        },
        dry_run,
        report,
    )?;
    let worker_rs = root.join("services/event-worker/src/main.rs");
    if worker_rs.is_file() {
        patch_anchor(
            &worker_rs,
            &AnchorPatch {
                anchor: "// FACTORY_ANCHOR:worker_job_registrations",
                marker_id: &format!("worker_reg_{name}"),
                style: CommentStyle::Slash,
                block: &format!(
                    "    job_registry.register(Arc::new(app_jobs::job_{name}::{pascal}Handler));"
                ),
            },
            dry_run,
            report,
        )?;
        let sched_expr = match job.schedule.as_str() {
            "interval" => {
                let secs = job.interval_secs.unwrap_or(3600).max(1);
                Some(format!("JobSchedule::Interval {{ seconds: {secs} }}"))
            }
            "cron" => {
                let expr = job.cron_expr.as_deref().unwrap_or("0 0 * * * *").trim();
                Some(format!(
                    "JobSchedule::Cron {{ expr: \"{expr}\".to_string() }}"
                ))
            }
            _ => None,
        };
        if let Some(schedule_code) = sched_expr {
            patch_anchor(
                &worker_rs,
                &AnchorPatch {
                    anchor: "// FACTORY_ANCHOR:worker_scheduled_jobs",
                    marker_id: &format!("worker_sched_{name}"),
                    style: CommentStyle::Slash,
                    block: &format!(
                        "        JobSpec {{\n            name: \"app-{name}\".to_string(),\n            kind: \"app.{name}\".to_string(),\n            schedule: {schedule_code},\n            payload: serde_json::json!({{}}),\n            max_attempts: 3,\n        }},"
                    ),
                },
                dry_run,
                report,
            )?;
        }
    }
    Ok(())
}

fn ts_initial_value(f: &FieldSpec) -> &'static str {
    match f.field_type {
        FieldType::Bool => "false",
        FieldType::Json => "{}",
        _ => "",
    }
}

fn emit_ui(ctx: &mut EmitCtx<'_>) -> Result<()> {
    let root = ctx.root;
    let spec = ctx.spec;
    let entity = ctx.entity;
    let table = ctx.table.as_str();
    let pascal = ctx.pascal.as_str();
    let dry_run = ctx.dry_run;
    let report = &mut ctx.report;
    let title = spec.ui.title.clone().unwrap_or_else(|| to_pascal(table));

    let mut form_states = String::new();
    let mut form_inputs = String::new();
    let mut payload_fields = String::new();
    let mut reset_fields = String::new();
    let mut table_headers = String::new();
    let mut table_cells = String::new();

    let display_cols: Vec<String> = if spec.ui.columns.is_empty() {
        spec.fields.iter().take(4).map(|f| f.name.clone()).collect()
    } else {
        spec.ui.columns.clone()
    };

    for f in &spec.fields {
        let state_var = format!("f_{}", f.name);
        let setter = format!("set_{}", f.name);
        match f.field_type {
            FieldType::Bool => {
                let _ = writeln!(
                    form_states,
                    "  const [{state_var}, {setter}] = useState(false);"
                );
                let _ = writeln!(
                    form_inputs,
                    "            <div className=\"flex items-center gap-2\">\n              <input id=\"{entity}-{n}\" type=\"checkbox\" checked={{{state_var}}} onChange={{(e) => {setter}(e.target.checked)}} />\n              <Label htmlFor=\"{entity}-{n}\">{label}</Label>\n            </div>",
                    n = f.name,
                    label = to_pascal(&f.name),
                );
                let _ = writeln!(payload_fields, "        {n}: {state_var},", n = f.name);
                let _ = writeln!(reset_fields, "      {setter}(false);");
            }
            FieldType::I64 | FieldType::F64 => {
                let _ = writeln!(
                    form_states,
                    "  const [{state_var}, {setter}] = useState(\"0\");"
                );
                let _ = writeln!(
                    form_inputs,
                    "            <div className=\"space-y-1.5\">\n              <Label htmlFor=\"{entity}-{n}\">{label}</Label>\n              <Input id=\"{entity}-{n}\" type=\"number\" value={{{state_var}}} onChange={{(e) => {setter}(e.target.value)}} />\n            </div>",
                    n = f.name,
                    label = to_pascal(&f.name),
                );
                let parser = if f.field_type == FieldType::I64 {
                    format!("Number.parseInt({state_var}, 10) || 0")
                } else {
                    format!("Number.parseFloat({state_var}) || 0")
                };
                if f.nullable {
                    let _ = writeln!(
                        payload_fields,
                        "        {n}: {state_var} ? {parser} : null,",
                        n = f.name
                    );
                } else {
                    let _ = writeln!(payload_fields, "        {n}: {parser},", n = f.name);
                }
                let _ = writeln!(reset_fields, "      {setter}(\"0\");");
            }
            FieldType::Json => {
                let _ = writeln!(
                    form_states,
                    "  const [{state_var}, {setter}] = useState(\"{{}}\");"
                );
                let _ = writeln!(
                    form_inputs,
                    "            <div className=\"space-y-1.5\">\n              <Label htmlFor=\"{entity}-{n}\">{label} (JSON)</Label>\n              <Input id=\"{entity}-{n}\" value={{{state_var}}} onChange={{(e) => {setter}(e.target.value)}} />\n            </div>",
                    n = f.name,
                    label = to_pascal(&f.name),
                );
                let _ = writeln!(
                    payload_fields,
                    "        {n}: JSON.parse({state_var} || \"{{}}\") as Record<string, unknown>,",
                    n = f.name
                );
                let _ = writeln!(reset_fields, "      {setter}(\"{{}}\");");
            }
            _ => {
                let init = if f.field_type == FieldType::Enum {
                    f.values.first().map_or("", String::as_str)
                } else if f.field_type == FieldType::Date {
                    "2026-01-15"
                } else if f.field_type == FieldType::Timestamp {
                    "2026-01-15T12:00"
                } else {
                    ts_initial_value(f)
                };
                let _ = writeln!(
                    form_states,
                    "  const [{state_var}, {setter}] = useState(\"{init}\");"
                );
                let input_type = match f.field_type {
                    FieldType::Date => " type=\"date\"",
                    FieldType::Timestamp => " type=\"datetime-local\"",
                    _ => "",
                };
                let placeholder = if f.field_type == FieldType::Uuid {
                    " placeholder=\"00000000-0000-0000-0000-000000000000\""
                } else {
                    ""
                };
                if f.field_type == FieldType::Enum && !f.values.is_empty() {
                    let options = f
                        .values
                        .iter()
                        .map(|v| format!("<option value=\"{v}\">{}</option>", to_pascal(v)))
                        .collect::<Vec<_>>()
                        .join("");
                    let _ = writeln!(
                        form_inputs,
                        "            <div className=\"space-y-1.5\">\n              <Label htmlFor=\"{entity}-{n}\">{label}</Label>\n              <select id=\"{entity}-{n}\" className=\"flex h-9 w-full rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs\" value={{{state_var}}} onChange={{(e) => {setter}(e.target.value)}}>{options}</select>\n            </div>",
                        n = f.name,
                        label = to_pascal(&f.name),
                    );
                } else {
                    let _ = writeln!(
                        form_inputs,
                        "            <div className=\"space-y-1.5\">\n              <Label htmlFor=\"{entity}-{n}\">{label}</Label>\n              <Input id=\"{entity}-{n}\"{input_type}{placeholder} value={{{state_var}}} onChange={{(e) => {setter}(e.target.value)}} />\n            </div>",
                        n = f.name,
                        label = to_pascal(&f.name),
                    );
                }
                if f.field_type == FieldType::Timestamp {
                    if f.nullable {
                        let _ = writeln!(
                            payload_fields,
                            "        {n}: {state_var}.trim() ? new Date({state_var}).toISOString() : null,",
                            n = f.name
                        );
                    } else {
                        let _ = writeln!(
                            payload_fields,
                            "        {n}: {state_var}.trim() ? new Date({state_var}).toISOString() : new Date().toISOString(),",
                            n = f.name
                        );
                    }
                } else if f.nullable {
                    let _ = writeln!(
                        payload_fields,
                        "        {n}: {state_var}.trim() ? {state_var} : null,",
                        n = f.name
                    );
                } else {
                    let _ = writeln!(payload_fields, "        {n}: {state_var},", n = f.name);
                }
                let _ = writeln!(reset_fields, "      {setter}(\"{init}\");");
            }
        }
    }

    for col in &display_cols {
        let _ = writeln!(
            table_headers,
            "              <TableHead>{}</TableHead>",
            to_pascal(col)
        );
        if col == "status" && spec.workflow.is_some() {
            table_cells.push_str(
                "              <TableCell><Badge variant=\"secondary\">{row.status}</Badge></TableCell>\n",
            );
        } else {
            let _ = writeln!(
                table_cells,
                "              <TableCell className=\"text-sm\">{{typeof row.{col} === \"object\" && row.{col} !== null ? JSON.stringify(row.{col}) : String(row.{col} ?? \"—\")}}</TableCell>"
            );
        }
    }

    let (wf_handler, wf_action_btns, wf_api_method) = if let Some(wf) = &spec.workflow {
        let mut btns = String::new();
        for t in &wf.transitions {
            let _ = writeln!(
                btns,
                "                {{row.status === \"{from}\" && (\n                  <Button size=\"sm\" variant=\"outline\" onClick={{() => void handleTransition(row.id, \"{to}\")}}>{act}</Button>\n                )}}",
                from = t.from,
                to = t.to,
                act = to_pascal(&t.action),
            );
        }
        (
            format!(
                r#"  const handleTransition = async (id: string, status: string) => {{
    setError(null);
    try {{
      await api.transition{pascal}(id, status);
      await load();
    }} catch (err) {{
      setError(err instanceof Error ? err.message : "Transition failed");
    }}
  }};
"#
            ),
            btns,
            format!(
                "\n  transition{pascal}: (id: string, status: string) => requestJson<{pascal}Dto>(`/api/v1/{table}/${{encodeURIComponent(id)}}/transition`, {{ method: \"POST\", body: JSON.stringify({{ status }}) }}),"
            ),
        )
    } else {
        (String::new(), String::new(), String::new())
    };

    let badge_import = if spec.workflow.is_some() {
        "import { Badge } from \"@/components/ui/badge\";\n"
    } else {
        ""
    };

    let wants_route = |r: &str| {
        spec.api.enabled && (spec.api.routes.is_empty() || spec.api.routes.iter().any(|x| x == r))
    };
    let ui_list = wants_route("list");
    let ui_create = wants_route("create");
    let ui_update = wants_route("update");
    let ui_delete = wants_route("delete");
    let ui_has_wf = spec.api.enabled && spec.workflow.is_some();

    let safe_icon = spec.ui.icon.as_deref().and_then(|raw| match raw.trim() {
        "Receipt" | "StickyNote" | "FileText" | "Package" | "Folder" | "Layers" | "Database"
        | "CheckSquare" | "Calendar" | "Tag" => Some(raw.trim()),
        _ => None,
    });
    let mut icon_list = Vec::new();
    if let Some(ic) = safe_icon {
        icon_list.push(ic);
    }
    if spec.ui.csv_export {
        icon_list.push("Download");
    }
    if ui_create {
        icon_list.push("Plus");
    }
    if ui_list {
        icon_list.push("RefreshCw");
    }
    if ui_delete {
        icon_list.push("Trash2");
    }
    let lucide_icons = icon_list.join(", ");
    let lucide_import = if lucide_icons.is_empty() {
        String::new()
    } else {
        format!("import {{ {lucide_icons} }} from \"lucide-react\";\n")
    };

    let kpi_section = if spec.ui.kpis.is_empty() {
        String::new()
    } else {
        let mut cards = String::new();
        for kpi in &spec.ui.kpis {
            let label = kpi.label.replace('"', "'");
            let value_expr = match (kpi.agg.as_str(), kpi.field.as_deref()) {
                ("count", None) => "totalRows".to_string(),
                ("count", Some(col)) => {
                    format!(
                        "rows.filter((r) => r.{col} !== null && r.{col} !== undefined && r.{col} !== \"\").length"
                    )
                }
                ("sum", Some(col)) => {
                    format!("rows.reduce((acc, r) => acc + (Number(r.{col}) || 0), 0)")
                }
                ("avg", Some(col)) => {
                    format!(
                        "(rows.length === 0 ? 0 : (rows.reduce((acc, r) => acc + (Number(r.{col}) || 0), 0) / rows.length).toFixed(2))"
                    )
                }
                _ => "totalRows".to_string(),
            };
            let _ = writeln!(
                cards,
                "          <Card>\n            <CardHeader className=\"pb-2\"><CardDescription>{label}</CardDescription></CardHeader>\n            <CardContent><div className=\"text-2xl font-bold\">{{{value_expr}}}</div></CardContent>\n          </Card>"
            );
        }
        format!(
            "      <div className=\"grid gap-4 sm:grid-cols-2 lg:grid-cols-4\">\n{cards}      </div>\n"
        )
    };

    let (csv_handler, csv_button) = if spec.ui.csv_export {
        let csv_cols = display_cols
            .iter()
            .map(|c| format!("\"{c}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let csv_row_vals = display_cols
            .iter()
            .map(|c| format!("safeCsvCell(row.{c})"))
            .collect::<Vec<_>>()
            .join(", ");
        (
            format!(
                r#"  const safeCsvCell = (raw: unknown): string => {{
    const s = typeof raw === "object" && raw !== null ? JSON.stringify(raw) : String(raw ?? "");
    const safe = /^[=+\-@\t\r]/.test(s) ? `'${{s}}` : s;
    return /[",\n\r]/.test(safe) ? `"${{safe.replace(/"/g, "\"\"")}}"` : safe;
  }};

  const handleExportCsv = () => {{
    const header = [{csv_cols}].join(",");
    const body = rows.map((row) => [{csv_row_vals}].join(",")).join("\n");
    const blob = new Blob([`${{header}}\n${{body}}\n`], {{ type: "text/csv;charset=utf-8" }});
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "{table}.csv";
    a.click();
    URL.revokeObjectURL(url);
  }};

"#
            ),
            "\n              <Button size=\"sm\" variant=\"outline\" onClick={handleExportCsv}>\n                <Download className=\"h-3.5 w-3.5\" /> Export CSV\n              </Button>".to_string(),
        )
    } else {
        (String::new(), String::new())
    };
    let card_title_inner = match safe_icon {
        Some(ic) => {
            format!(
                "<span className=\"inline-flex items-center gap-2\"><{ic} className=\"h-4 w-4\" />{title} ({{totalRows}})</span>"
            )
        }
        None => format!("{title} ({{totalRows}})"),
    };

    let mut api_import_types = vec![format!("type {pascal}Dto")];
    if ui_create {
        api_import_types.push(format!("type Create{pascal}Request"));
    }
    let api_import_line = if spec.api.enabled {
        format!(
            "import {{ api, {} }} from \"@/lib/api\";\n",
            api_import_types.join(", ")
        )
    } else {
        String::new()
    };

    let create_handler_ts = if ui_create {
        format!(
            r#"  const handleCreate = async (e: React.FormEvent) => {{
    e.preventDefault();
    setError(null);
    try {{
      const payload: Create{pascal}Request = {{
{payload_fields}      }};
      await api.create{pascal}(payload);
{reset_fields}      await load();
    }} catch (err) {{
      setError(err instanceof Error ? err.message : "Failed to create {entity}");
    }}
  }};

"#
        )
    } else {
        String::new()
    };
    let delete_handler_ts = if ui_delete {
        format!(
            r#"  const handleDelete = async (id: string) => {{
    setError(null);
    try {{
      await api.delete{pascal}(id);
      await load();
    }} catch (err) {{
      setError(err instanceof Error ? err.message : "Failed to delete {entity}");
    }}
  }};

"#
        )
    } else {
        String::new()
    };
    let create_card_jsx = if ui_create {
        format!(
            r#"      <Card>
        <CardHeader>
          <CardTitle>Create {pascal}</CardTitle>
          <CardDescription>Persists via typed OpenAPI client into PostgreSQL.</CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={{(e) => void handleCreate(e)}} className="grid gap-4 md:grid-cols-3">
{form_inputs}            <div className="flex items-end">
              <Button type="submit">
                <Plus className="h-4 w-4" /> Add {pascal}
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>
"#
        )
    } else {
        String::new()
    };
    let delete_btn_jsx = if ui_delete {
        format!(
            "                    <Button size=\"sm\" variant=\"ghost\" aria-label={{`Delete {entity} ${{row.id}}`}} onClick={{() => void handleDelete(row.id)}}>\n                      <Trash2 className=\"h-4 w-4 text-destructive\" />\n                    </Button>\n"
        )
    } else {
        String::new()
    };
    let refresh_btn_jsx = if ui_list {
        "\n              <Button size=\"sm\" variant=\"outline\" onClick={() => void load()}>\n                <RefreshCw className=\"h-3.5 w-3.5\" /> Refresh\n              </Button>"
    } else {
        ""
    };
    let search_state = if spec.searchable {
        "  const [searchQuery, setSearchQuery] = useState(\"\");\n"
    } else {
        ""
    };
    let search_input_jsx = if spec.searchable {
        "\n              <Input\n                aria-label=\"Search records\"\n                value={searchQuery}\n                onChange={(e) => setSearchQuery(e.target.value)}\n                placeholder=\"Filter loaded rows...\"\n                className=\"h-8 w-44\"\n              />"
    } else {
        ""
    };
    let visible_rows_expr = if spec.searchable {
        "  const visibleRows = searchQuery.trim()\n    ? rows.filter((row) => JSON.stringify(row).toLowerCase().includes(searchQuery.trim().toLowerCase()))\n    : rows;\n"
    } else {
        "  const visibleRows = rows;\n"
    };
    let load_body = if ui_list {
        format!(
            "      const page = await api.list{pascal}s(1, 50);\n      setRows(page.items);\n      setTotalRows(page.total);"
        )
    } else {
        "      setRows([]);\n      setTotalRows(0);".to_string()
    };
    let form_imports = if ui_create || spec.searchable {
        "import { Input } from \"@/components/ui/input\";\n"
    } else {
        ""
    };
    let label_import = if ui_create {
        "import { Label } from \"@/components/ui/label\";\n"
    } else {
        ""
    };
    let form_state_block = if ui_create { form_states.as_str() } else { "" };

    let rows_type = if spec.api.enabled {
        format!("{pascal}Dto[]")
    } else {
        "Array<{ id: string } & Record<string, unknown>>".to_string()
    };

    let tsx = format!(
        r#"import {{ useCallback, useEffect, useState }} from "react";
{lucide_import}import {{ Alert, AlertDescription, AlertTitle }} from "@/components/ui/alert";
{badge_import}import {{ Button }} from "@/components/ui/button";
import {{ Card, CardContent, CardDescription, CardHeader, CardTitle }} from "@/components/ui/card";
{form_imports}{label_import}import {{
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
}} from "@/components/ui/table";
{api_import_line}
/** Generated management view for `{title}`. Custom JSX inside FACTORY_FILL is preserved. */
export function {pascal}View() {{
  const [rows, setRows] = useState<{rows_type}>([]);
  const [totalRows, setTotalRows] = useState(0);
  const [error, setError] = useState<string | null>(null);
{search_state}{form_state_block}
  const load = useCallback(async () => {{
    setError(null);
    try {{
{load_body}
    }} catch (err) {{
      setError(err instanceof Error ? err.message : "Failed to load {title}");
    }}
  }}, []);

  useEffect(() => {{
    void load();
  }}, [load]);

{visible_rows_expr}{create_handler_ts}{delete_handler_ts}{wf_handler}{csv_handler}  return (
    <div className="space-y-6">
      {{error && (
        <Alert variant="destructive">
          <AlertTitle>{title} Error</AlertTitle>
          <AlertDescription>{{error}}</AlertDescription>
        </Alert>
      )}}
{kpi_section}{create_card_jsx}      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <CardTitle>{card_title_inner}</CardTitle>
            <div className="flex items-center gap-2">{search_input_jsx}{csv_button}{refresh_btn_jsx}
            </div>
          </div>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
{table_headers}                <TableHead className="text-right">Actions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {{visibleRows.map((row) => (
                <TableRow key={{row.id}}>
{table_cells}                  <TableCell className="space-x-2 text-right">
{wf_action_btns}{delete_btn_jsx}                  </TableCell>
                </TableRow>
              ))}}
              {{visibleRows.length === 0 && (
                <TableRow>
                  <TableCell colSpan={{{colspan}}} className="text-center text-muted-foreground">
                    No records yet.
                  </TableCell>
                </TableRow>
              )}}
            </TableBody>
          </Table>
        </CardContent>
      </Card>
      {{/* FACTORY_FILL_BEGIN({entity}_ui_extra) */}}
      {{/* FACTORY_FILL_END({entity}_ui_extra) */}}
    </div>
  );
}}
"#,
        colspan = display_cols.len() + 1,
    );

    let dest = root.join(format!("ui/src/components/gen/{pascal}View.tsx"));
    write_or_preview(&dest, &tsx, dry_run, report)?;

    if spec.api.enabled {
        let mut api_type_lines = vec![format!(
            "export type {pascal}Dto = ApiComponents[\"schemas\"][\"{pascal}Dto\"];"
        )];
        if ui_list {
            api_type_lines.push(format!(
                "export type {pascal}PageDto = ApiComponents[\"schemas\"][\"{pascal}PageDto\"];"
            ));
        }
        if ui_create {
            api_type_lines.push(format!(
                "export type Create{pascal}Request = ApiComponents[\"schemas\"][\"Create{pascal}Request\"];"
            ));
        }
        if ui_update {
            api_type_lines.push(format!(
                "export type Update{pascal}Request = ApiComponents[\"schemas\"][\"Update{pascal}Request\"];"
            ));
        }
        let api_ts = root.join("ui/src/lib/api.ts");
        patch_anchor(
            &api_ts,
            &AnchorPatch {
                anchor: "// FACTORY_ANCHOR:api_types",
                marker_id: &format!("api_types_{entity}"),
                style: CommentStyle::Slash,
                block: &api_type_lines.join("\n"),
            },
            dry_run,
            report,
        )?;
        let mut method_lines = Vec::new();
        if ui_list {
            method_lines.push(format!(
                "  list{pascal}s: (page = 1, perPage = 20) => requestJson<{pascal}PageDto>(`/api/v1/{table}?page=${{page}}&per_page=${{perPage}}`),"
            ));
        }
        if ui_create {
            method_lines.push(format!(
                "  create{pascal}: (payload: Create{pascal}Request) => requestJson<{pascal}Dto>(\"/api/v1/{table}\", {{ method: \"POST\", body: JSON.stringify(payload) }}),"
            ));
        }
        if ui_update {
            method_lines.push(format!(
                "  update{pascal}: (id: string, payload: Update{pascal}Request) => requestJson<{pascal}Dto>(`/api/v1/{table}/${{encodeURIComponent(id)}}`, {{ method: \"PUT\", body: JSON.stringify(payload) }}),"
            ));
        }
        if ui_delete {
            method_lines.push(format!(
                "  delete{pascal}: (id: string) => requestJson<void>(`/api/v1/{table}/${{encodeURIComponent(id)}}`, {{ method: \"DELETE\" }}),"
            ));
        }
        if ui_has_wf {
            method_lines.push(wf_api_method.trim_start().to_string());
        }
        if !method_lines.is_empty() {
            patch_anchor(
                &api_ts,
                &AnchorPatch {
                    anchor: "// FACTORY_ANCHOR:api_methods",
                    marker_id: &format!("api_methods_{entity}"),
                    style: CommentStyle::Slash,
                    block: &method_lines.join("\n"),
                },
                dry_run,
                report,
            )?;
        }
    }

    let app_tsx = root.join("ui/src/App.tsx");
    patch_anchor(
        &app_tsx,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:ui_imports",
            marker_id: &format!("ui_import_{entity}"),
            style: CommentStyle::Slash,
            block: &format!("import {{ {pascal}View }} from \"@/components/gen/{pascal}View\";"),
        },
        dry_run,
        report,
    )?;
    patch_anchor(
        &app_tsx,
        &AnchorPatch {
            anchor: "{/* FACTORY_ANCHOR:ui_tabs */}",
            marker_id: &format!("ui_tab_{entity}"),
            style: CommentStyle::Jsx,
            block: &format!("            <TabsTrigger value=\"{entity}\">{title}</TabsTrigger>"),
        },
        dry_run,
        report,
    )?;
    patch_anchor(
        &app_tsx,
        &AnchorPatch {
            anchor: "{/* FACTORY_ANCHOR:ui_tab_contents */}",
            marker_id: &format!("ui_content_{entity}"),
            style: CommentStyle::Jsx,
            block: &format!(
                "          <TabsContent value=\"{entity}\">\n            <{pascal}View />\n          </TabsContent>"
            ),
        },
        dry_run,
        report,
    )?;
    Ok(())
}

/// Remove a compiled [`FeatureSpec`]'s generated files and anchored blocks across the workspace.
pub fn uncompile_entity_spec(
    root: &Path,
    spec: &FeatureSpec,
    dry_run: bool,
) -> Result<Vec<String>> {
    let entity = &spec.entity;
    let table = table_name(spec);
    let pascal = to_pascal(entity);
    let mut actions = Vec::new();

    let mut standalone_files = vec![
        root.join(format!("crates/app-db/src/gen_{entity}.rs")),
        root.join(format!("services/api-gateway/src/gen_{entity}.rs")),
        root.join(format!("ui/src/components/gen/{pascal}View.tsx")),
    ];
    let mig_dir = root.join("crates/app-migrations/src");
    let mig_suffix = format!("_create_{table}.rs");
    let mut mig_mod_stem = None;
    if let Ok(entries) = fs::read_dir(&mig_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('m') && name.ends_with(&mig_suffix) {
                mig_mod_stem = Some(name.trim_end_matches(".rs").to_string());
                standalone_files.push(entry.path());
            }
        }
    }
    for job in &spec.jobs {
        standalone_files.push(root.join(format!("crates/app-jobs/src/job_{}.rs", job.name)));
    }

    for path in standalone_files {
        if path.is_file() {
            let rel = path.strip_prefix(root).unwrap_or(&path).display();
            if dry_run {
                actions.push(format!("[DRY-RUN] remove {rel}"));
            } else {
                fs::remove_file(&path)?;
                actions.push(format!("[REMOVED] {rel}"));
            }
        }
    }

    let mut anchor_targets: Vec<(PathBuf, String, CommentStyle)> = vec![
        (
            root.join("crates/app-db/src/lib.rs"),
            format!("db_mod_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("crates/app-db/src/lib.rs"),
            format!("db_reexport_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("services/api-gateway/src/main.rs"),
            format!("gw_mod_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("services/api-gateway/src/main.rs"),
            format!("gw_route_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("services/api-gateway/src/main.rs"),
            format!("gw_schema_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("ui/src/lib/api.ts"),
            format!("api_types_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("ui/src/lib/api.ts"),
            format!("api_methods_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("ui/src/App.tsx"),
            format!("ui_import_{entity}"),
            CommentStyle::Slash,
        ),
        (
            root.join("ui/src/App.tsx"),
            format!("ui_tab_{entity}"),
            CommentStyle::Jsx,
        ),
        (
            root.join("ui/src/App.tsx"),
            format!("ui_content_{entity}"),
            CommentStyle::Jsx,
        ),
    ];
    if let Some(stem) = mig_mod_stem {
        anchor_targets.push((
            root.join("crates/app-migrations/src/lib.rs"),
            format!("mig_mod_{stem}"),
            CommentStyle::Slash,
        ));
        anchor_targets.push((
            root.join("crates/app-migrations/src/lib.rs"),
            format!("mig_reg_{stem}"),
            CommentStyle::Slash,
        ));
    }
    for job in &spec.jobs {
        anchor_targets.push((
            root.join("services/event-worker/src/main.rs"),
            format!("worker_job_{}", job.name),
            CommentStyle::Slash,
        ));
        anchor_targets.push((
            root.join("services/event-worker/src/main.rs"),
            format!("worker_sched_{}", job.name),
            CommentStyle::Slash,
        ));
    }

    for (path, marker_id, style) in anchor_targets {
        if !path.is_file() {
            continue;
        }
        let existing = fs::read_to_string(&path)?;
        let (updated, removed) = remove_anchored_block(&existing, &marker_id, style)?;
        if removed {
            let rel = path.strip_prefix(root).unwrap_or(&path).display();
            if dry_run {
                actions.push(format!("[DRY-RUN] remove anchor {marker_id} in {rel}"));
            } else {
                fs::write(&path, updated)?;
                actions.push(format!("[UNANCHORED] {marker_id} in {rel}"));
            }
        }
    }

    Ok(actions)
}

/// Scaffold a thin, observable, OpenAPI 3.1 microservice wired into Compose, Caddy, and Prometheus.
pub fn scaffold_service(
    root: &Path,
    name: &str,
    port: u16,
    route: &str,
    dry_run: bool,
) -> Result<Vec<String>> {
    let kebab = validate_kebab_name(name, "service name")?;
    let route_clean = route.trim().trim_end_matches('/');
    if !route_clean.starts_with('/') || route_clean.len() < 2 {
        anyhow::bail!("route '{route}' must start with '/' (e.g. /billing)");
    }
    let pascal = to_pascal(&kebab.replace('-', "_"));
    let mut report = Vec::new();

    let cargo_toml = format!(
        r#"[package]
name = "{kebab}"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[dependencies]
anyhow.workspace = true
app-auth.workspace = true
app-config.workspace = true
app-http.workspace = true
app-telemetry.workspace = true
axum.workspace = true
metrics-exporter-prometheus.workspace = true
serde.workspace = true
serde_json.workspace = true
tokio.workspace = true
tracing.workspace = true
utoipa.workspace = true
utoipa-axum.workspace = true

[lints]
workspace = true
"#
    );

    let main_rs = format!(
        r#"//! `{kebab}` microservice composed over shared `app-*` platform crates.

use app_auth::{{AuthProvider, EnvOwnerAuthProvider, require_auth}};
use app_http::{{HealthStatus, hydrate_and_validate_config, render_metrics}};
use axum::{{Json, Router, extract::State, middleware, response::IntoResponse, routing::get}};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::Serialize;
use std::sync::Arc;
use tokio::net::TcpListener;
use utoipa::{{OpenApi, ToSchema}};
use utoipa_axum::{{router::OpenApiRouter, routes}};

#[derive(Clone)]
struct AppState {{
    service_name: String,
    metrics: PrometheusHandle,
}}

#[derive(Debug, Serialize, ToSchema)]
struct {pascal}StatusDto {{
    service: String,
    ok: bool,
}}

#[derive(OpenApi)]
#[openapi(
    info(title = "{pascal} Service", version = "0.1.0"),
    components(schemas({pascal}StatusDto))
)]
struct ApiDoc;

fn api_router() -> OpenApiRouter<AppState> {{
    OpenApiRouter::with_openapi(ApiDoc::openapi()).routes(routes!(status))
}}

#[utoipa::path(
    get,
    path = "/api/v1/status",
    responses((status = 200, description = "Service status", body = {pascal}StatusDto))
)]
async fn status(State(state): State<AppState>) -> Json<{pascal}StatusDto> {{
    // FACTORY_FILL_BEGIN({kebab}_status)
    Json({pascal}StatusDto {{
        service: state.service_name,
        ok: true,
    }})
    // FACTORY_FILL_END({kebab}_status)
}}

#[allow(clippy::print_stdout)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {{
    if std::env::args().any(|a| a == "--dump-openapi") {{
        let (_, api) = api_router().split_for_parts();
        println!("{{}}", serde_json::to_string_pretty(&api)?);
        return Ok(());
    }}
    let config = hydrate_and_validate_config("{kebab}").await?;
    let service_name = config.service_name.clone();
    let _log_guard = app_telemetry::init(&service_name, &config)?;
    let auth: Arc<dyn AuthProvider> = Arc::new(EnvOwnerAuthProvider::from_config(&config)?);
    let state = AppState {{
        service_name: service_name.clone(),
        metrics: _log_guard.metrics.clone(),
    }};
    let (router, mut api) = api_router().split_for_parts();
    api.info.title = format!("{{}} — {{service_name}}", config.project_name);
    let openapi_json = Arc::new(api);
    let protected = router.layer(middleware::from_fn_with_state(auth, require_auth));
    let app: Router = protected
        .route("/healthz", get(healthz))
        .route("/readyz", get(healthz))
        .route("/metrics", get(metrics_handler))
        .route(
            "/openapi.json",
            get({{
                let doc = Arc::clone(&openapi_json);
                move || {{
                    let doc = Arc::clone(&doc);
                    async move {{ Json((*doc).clone()) }}
                }}
            }}),
        )
        .with_state(state);
    let app = app_http::observe_router(app, service_name.clone());
    let bind = "0.0.0.0:{port}";
    let listener = TcpListener::bind(bind).await?;
    tracing::info!(bind = %bind, "{kebab} listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(app_http::shutdown_signal(service_name))
        .await?;
    Ok(())
}}

async fn healthz(State(state): State<AppState>) -> impl IntoResponse {{
    Json(HealthStatus {{
        service: state.service_name,
        status: "ok".to_string(),
        checks: Vec::new(),
    }})
}}

async fn metrics_handler(State(state): State<AppState>) -> impl IntoResponse {{
    render_metrics(&state.metrics)
}}
"#
    );

    let svc_dir = root.join(format!("services/{kebab}"));
    write_or_preview(
        &svc_dir.join("Cargo.toml"),
        &cargo_toml,
        dry_run,
        &mut report,
    )?;
    write_or_preview(&svc_dir.join("src/main.rs"), &main_rs, dry_run, &mut report)?;

    patch_anchor(
        &root.join("Cargo.toml"),
        &AnchorPatch {
            anchor: "# FACTORY_ANCHOR:workspace_members",
            marker_id: &format!("ws_member_{kebab}"),
            style: CommentStyle::Hash,
            block: &format!("    \"services/{kebab}\","),
        },
        dry_run,
        &mut report,
    )?;

    let compose_block = format!(
        r#"  {kebab}:
    image: ${{PROJECT_NAME:-rust-app-scaffold}}/{kebab}:local
    container_name: ${{PROJECT_NAME:-rust-app-scaffold}}-{kebab}
    build:
      context: .
      dockerfile: infra/docker/Dockerfile.rust
      args:
        BIN_NAME: {kebab}
    restart: unless-stopped
    env_file:
      - path: .env
        required: false
    environment:
      PROJECT_NAME: ${{PROJECT_NAME:-rust-app-scaffold}}
      SERVICE_NAME: {kebab}
      OTEL_EXPORTER_OTLP_ENDPOINT: ${{OTEL_EXPORTER_OTLP_ENDPOINT:-}}
    stop_grace_period: 30s
    security_opt:
      - no-new-privileges:true
    cap_drop:
      - ALL
    logging: *default-logging
    healthcheck:
      test: ["CMD", "curl", "-fsS", "http://127.0.0.1:{port}/healthz"]
      interval: 10s
      timeout: 3s
      retries: 5
    networks:
      - internal"#
    );
    patch_anchor(
        &root.join("compose.yaml"),
        &AnchorPatch {
            anchor: "# FACTORY_ANCHOR:compose_services",
            marker_id: &format!("compose_svc_{kebab}"),
            style: CommentStyle::Hash,
            block: &compose_block,
        },
        dry_run,
        &mut report,
    )?;

    let caddy_block = format!(
        "\thandle {route_clean}/* {{\n\t\turi strip_prefix {route_clean}\n\t\treverse_proxy {kebab}:{port}\n\t}}"
    );
    patch_anchor(
        &root.join("infra/ingress/Caddyfile"),
        &AnchorPatch {
            anchor: "# FACTORY_ANCHOR:caddy_routes",
            marker_id: &format!("caddy_{kebab}"),
            style: CommentStyle::Hash,
            block: &caddy_block,
        },
        dry_run,
        &mut report,
    )?;

    let prom_block = format!(
        "  - job_name: {kebab}\n    metrics_path: /metrics\n    static_configs:\n      - targets: [\"{kebab}:{port}\"]\n        labels:\n          tier: microservice"
    );
    patch_anchor(
        &root.join("infra/observability/prometheus/prometheus.yml"),
        &AnchorPatch {
            anchor: "# FACTORY_ANCHOR:prometheus_scrape",
            marker_id: &format!("prom_{kebab}"),
            style: CommentStyle::Hash,
            block: &prom_block,
        },
        dry_run,
        &mut report,
    )?;

    patch_anchor(
        &root.join("docs/context/PROJECT_CONTEXT.md"),
        &AnchorPatch {
            anchor: "<!-- FACTORY_ANCHOR:context_services -->",
            marker_id: &format!("ctx_svc_{kebab}"),
            style: CommentStyle::Html,
            block: &format!(
                "- `{kebab}` (`:{port}`) — Generated microservice mounted at `{route_clean}`"
            ),
        },
        dry_run,
        &mut report,
    )?;
    Ok(report)
}

/// Scaffold a hexagonal adapter stub inside `crates/app-<port>/src/adapter_<name>.rs`.
pub fn scaffold_adapter(root: &Path, port: &str, name: &str, dry_run: bool) -> Result<Vec<String>> {
    let port_clean = validate_snake_ident(port, "port")?;
    let name_clean = validate_snake_ident(name, "adapter name")?;
    let pascal = to_pascal(&name_clean);
    let mut report = Vec::new();

    let (struct_name, code) = match port_clean.as_str() {
        "auth" => (
            format!("{pascal}AuthProvider"),
            format!(
                r#"//! Generated `AuthProvider` adapter stub (`{name_clean}`).

use crate::{{AuthPrincipal, AuthProvider}};
use app_core::{{AppError, AppResult}};

/// Custom [`AuthProvider`] adapter `{pascal}AuthProvider`.
#[derive(Debug, Default, Clone)]
pub struct {pascal}AuthProvider;

impl AuthProvider for {pascal}AuthProvider {{
    fn login(&self, _username: &str, _password: &str) -> AppResult<(String, AuthPrincipal)> {{
        // FACTORY_FILL_BEGIN(auth_{name_clean}_login)
        Err(AppError::Unauthorized("not configured".to_string()))
        // FACTORY_FILL_END(auth_{name_clean}_login)
    }}

    fn verify_session(&self, _token: &str) -> AppResult<AuthPrincipal> {{
        // FACTORY_FILL_BEGIN(auth_{name_clean}_verify)
        Err(AppError::Unauthorized("not configured".to_string()))
        // FACTORY_FILL_END(auth_{name_clean}_verify)
    }}

    fn verify_api_key(&self, _key: &str) -> AppResult<AuthPrincipal> {{
        // FACTORY_FILL_BEGIN(auth_{name_clean}_apikey)
        Err(AppError::Unauthorized("not configured".to_string()))
        // FACTORY_FILL_END(auth_{name_clean}_apikey)
    }}
}}
"#
            ),
        ),
        "storage" => (
            format!("{pascal}BlobStore"),
            format!(
                r#"//! Generated `BlobStore` adapter stub (`{name_clean}`).

use crate::BlobStore;
use app_core::AppResult;
use async_trait::async_trait;

/// Custom [`BlobStore`] adapter `{pascal}BlobStore`.
#[derive(Debug, Default, Clone)]
pub struct {pascal}BlobStore;

#[async_trait]
impl BlobStore for {pascal}BlobStore {{
    async fn put(&self, _key: &str, _data: Vec<u8>) -> AppResult<()> {{
        // FACTORY_FILL_BEGIN(storage_{name_clean}_put)
        Ok(())
        // FACTORY_FILL_END(storage_{name_clean}_put)
    }}

    async fn get(&self, _key: &str) -> AppResult<Option<Vec<u8>>> {{
        // FACTORY_FILL_BEGIN(storage_{name_clean}_get)
        Ok(None)
        // FACTORY_FILL_END(storage_{name_clean}_get)
    }}

    async fn delete(&self, _key: &str) -> AppResult<bool> {{
        // FACTORY_FILL_BEGIN(storage_{name_clean}_delete)
        Ok(false)
        // FACTORY_FILL_END(storage_{name_clean}_delete)
    }}

    async fn list(&self, _prefix: &str) -> AppResult<Vec<String>> {{
        // FACTORY_FILL_BEGIN(storage_{name_clean}_list)
        Ok(Vec::new())
        // FACTORY_FILL_END(storage_{name_clean}_list)
    }}
}}
"#
            ),
        ),
        "notify" => (
            format!("{pascal}Notifier"),
            format!(
                r#"//! Generated `Notifier` adapter stub (`{name_clean}`).

use crate::{{Notification, Notifier}};
use app_core::AppResult;
use async_trait::async_trait;

/// Custom [`Notifier`] adapter `{pascal}Notifier`.
#[derive(Debug, Default, Clone)]
pub struct {pascal}Notifier;

#[async_trait]
impl Notifier for {pascal}Notifier {{
    async fn send(&self, _notification: &Notification) -> AppResult<()> {{
        // FACTORY_FILL_BEGIN(notify_{name_clean}_send)
        Ok(())
        // FACTORY_FILL_END(notify_{name_clean}_send)
    }}
}}
"#
            ),
        ),
        "cache" => (
            format!("{pascal}Cache"),
            format!(
                r#"//! Generated `CacheStore` adapter stub (`{name_clean}`).

use crate::CacheStore;
use app_core::AppResult;
use async_trait::async_trait;

/// Custom [`CacheStore`] adapter `{pascal}Cache`.
#[derive(Debug, Default, Clone)]
pub struct {pascal}Cache;

#[async_trait]
impl CacheStore for {pascal}Cache {{
    async fn get_raw(&self, _key: &str) -> AppResult<Option<String>> {{
        // FACTORY_FILL_BEGIN(cache_{name_clean}_get)
        Ok(None)
        // FACTORY_FILL_END(cache_{name_clean}_get)
    }}

    async fn set_raw(&self, _key: &str, _value: &str, _ttl_secs: u64) -> AppResult<()> {{
        // FACTORY_FILL_BEGIN(cache_{name_clean}_set)
        Ok(())
        // FACTORY_FILL_END(cache_{name_clean}_set)
    }}

    async fn del(&self, _key: &str) -> AppResult<()> {{
        // FACTORY_FILL_BEGIN(cache_{name_clean}_delete)
        Ok(())
        // FACTORY_FILL_END(cache_{name_clean}_delete)
    }}

    async fn ping(&self) -> AppResult<()> {{
        Ok(())
    }}
}}
"#
            ),
        ),
        "events" => (
            format!("{pascal}Publisher"),
            format!(
                r#"//! Generated `EventPublisher` adapter stub (`{name_clean}`).

use crate::EventPublisher;
use app_core::AppResult;
use async_trait::async_trait;

/// Custom [`EventPublisher`] adapter `{pascal}Publisher`.
#[derive(Debug, Default, Clone)]
pub struct {pascal}Publisher;

#[async_trait]
impl EventPublisher for {pascal}Publisher {{
    async fn publish_raw(&self, _subject: &str, _payload: Vec<u8>) -> AppResult<()> {{
        // FACTORY_FILL_BEGIN(events_{name_clean}_publish)
        Ok(())
        // FACTORY_FILL_END(events_{name_clean}_publish)
    }}

    fn is_healthy(&self) -> bool {{
        true
    }}
}}
"#
            ),
        ),
        "ml" => (
            format!("{pascal}Embedder"),
            format!(
                r#"//! Generated `Embedder` adapter stub (`{name_clean}`).

use crate::Embedder;
use app_core::AppResult;

/// Custom [`Embedder`] adapter `{pascal}Embedder`.
#[derive(Debug, Clone)]
pub struct {pascal}Embedder {{
    name: String,
    dim: usize,
}}

impl {pascal}Embedder {{
    /// Construct a new `{pascal}Embedder`.
    #[must_use]
    pub fn new(name: impl Into<String>, dim: usize) -> Self {{
        Self {{
            name: name.into(),
            dim: dim.max(1),
        }}
    }}
}}

impl Embedder for {pascal}Embedder {{
    fn model_name(&self) -> &str {{
        &self.name
    }}

    fn dimension(&self) -> usize {{
        self.dim
    }}

    fn embed(&self, _input: &str) -> AppResult<Vec<f32>> {{
        // FACTORY_FILL_BEGIN(ml_{name_clean}_embed)
        Ok(vec![0.0; self.dim])
        // FACTORY_FILL_END(ml_{name_clean}_embed)
    }}
}}
"#
            ),
        ),
        other => anyhow::bail!(
            "unsupported port '{other}' (expected auth|storage|notify|cache|events|ml)"
        ),
    };

    let dest = root.join(format!(
        "crates/app-{port_clean}/src/adapter_{name_clean}.rs"
    ));
    write_or_preview(&dest, &code, dry_run, &mut report)?;
    report.push(format!(
        "[NEXT] Declare `pub mod adapter_{name_clean};` in crates/app-{port_clean}/src/lib.rs to export `{struct_name}`."
    ));
    Ok(report)
}

/// Scaffold a standalone `shadcn/ui` page wired into `ui/src/App.tsx`.
pub fn scaffold_ui_page(
    root: &Path,
    name: &str,
    title: &str,
    dry_run: bool,
) -> Result<Vec<String>> {
    let clean = validate_snake_ident(name, "page name")?;
    let pascal = to_pascal(&clean);
    let mut report = Vec::new();
    let code = format!(
        r#"import {{ Card, CardContent, CardDescription, CardHeader, CardTitle }} from "@/components/ui/card";

/** Standalone `{title}` view generated by `cargo factory scaffold-ui-page`. */
export function {pascal}View() {{
  return (
    <div className="space-y-6">
      <Card>
        <CardHeader>
          <CardTitle>{title}</CardTitle>
          <CardDescription>
            Customize this page inside the FACTORY_FILL slot using shadcn/ui components.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {{/* FACTORY_FILL_BEGIN(page_{clean}) */}}
          <p className="text-sm text-muted-foreground">{title} content goes here.</p>
          {{/* FACTORY_FILL_END(page_{clean}) */}}
        </CardContent>
      </Card>
    </div>
  );
}}
"#
    );

    let dest = root.join(format!("ui/src/components/{pascal}View.tsx"));
    write_or_preview(&dest, &code, dry_run, &mut report)?;
    let app_tsx = root.join("ui/src/App.tsx");
    patch_anchor(
        &app_tsx,
        &AnchorPatch {
            anchor: "// FACTORY_ANCHOR:ui_imports",
            marker_id: &format!("ui_page_import_{clean}"),
            style: CommentStyle::Slash,
            block: &format!("import {{ {pascal}View }} from \"@/components/{pascal}View\";"),
        },
        dry_run,
        &mut report,
    )?;
    patch_anchor(
        &app_tsx,
        &AnchorPatch {
            anchor: "{/* FACTORY_ANCHOR:ui_tabs */}",
            marker_id: &format!("ui_page_tab_{clean}"),
            style: CommentStyle::Jsx,
            block: &format!("            <TabsTrigger value=\"{clean}\">{title}</TabsTrigger>"),
        },
        dry_run,
        &mut report,
    )?;
    patch_anchor(
        &app_tsx,
        &AnchorPatch {
            anchor: "{/* FACTORY_ANCHOR:ui_tab_contents */}",
            marker_id: &format!("ui_page_content_{clean}"),
            style: CommentStyle::Jsx,
            block: &format!(
                "          <TabsContent value=\"{clean}\">\n            <{pascal}View />\n          </TabsContent>"
            ),
        },
        dry_run,
        &mut report,
    )?;
    Ok(report)
}

/// Resolve all `.yaml` / `.yml` / `.json` spec files under `specs/`.
#[must_use]
pub fn discover_spec_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let specs_dir = root.join("specs");
    collect_specs(&specs_dir, &mut found);
    found.sort();
    found
}

fn collect_specs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_specs(&p, out);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if (ext == "yaml" || ext == "yml" || ext == "json") && name != "schema.json" {
                out.push(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{ApiSpec, KpiSpec, UiSpec, WorkflowSpec, WorkflowTransition};

    #[test]
    fn format_sql_default_quotes_and_normalizes_safely() {
        let str_f = FieldSpec {
            name: "label".into(),
            field_type: FieldType::String,
            nullable: false,
            unique: false,
            indexed: false,
            default: Some("it's ok".into()),
            max_len: None,
            references: None,
            values: Vec::new(),
        };
        assert_eq!(format_sql_default(&str_f, "it's ok"), "'it''s ok'");

        let bool_f = FieldSpec {
            name: "active".into(),
            field_type: FieldType::Bool,
            nullable: false,
            unique: false,
            indexed: false,
            default: Some("true".into()),
            max_len: None,
            references: None,
            values: Vec::new(),
        };
        assert_eq!(format_sql_default(&bool_f, "true"), "TRUE");
    }

    #[test]
    fn compile_respects_partial_api_routes_and_reversible_workflow_and_auth() {
        let root = std::env::temp_dir().join("factory_compiler_phase1_test");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("crates/app-migrations/src")).expect("mig dir");
        fs::create_dir_all(root.join("crates/app-db/src")).expect("db dir");
        fs::create_dir_all(root.join("crates/app-jobs/src")).expect("jobs dir");
        fs::create_dir_all(root.join("services/api-gateway/src")).expect("gw dir");
        fs::create_dir_all(root.join("services/event-worker/src")).expect("wk dir");
        fs::create_dir_all(root.join("ui/src/lib")).expect("ui lib");
        fs::create_dir_all(root.join("ui/src/components/gen")).expect("ui gen");
        fs::create_dir_all(root.join("docs")).expect("docs");

        fs::write(
            root.join("crates/app-migrations/src/lib.rs"),
            "// FACTORY_ANCHOR:migration_mods\n// FACTORY_ANCHOR:migration_list\n",
        )
        .expect("write mig lib");
        fs::write(
            root.join("docs/MIGRATION.md"),
            "<!-- FACTORY_ANCHOR:migrations_table -->\n",
        )
        .expect("write mig doc");
        fs::write(
            root.join("crates/app-db/src/lib.rs"),
            "// FACTORY_ANCHOR:db_modules\n// FACTORY_ANCHOR:db_reexports\n",
        )
        .expect("write db lib");
        fs::write(
            root.join("crates/app-jobs/src/lib.rs"),
            "// FACTORY_ANCHOR:job_mods\n",
        )
        .expect("write jobs lib");
        fs::write(
            root.join("services/api-gateway/src/main.rs"),
            "// FACTORY_ANCHOR:gateway_mods\n// FACTORY_ANCHOR:gateway_openapi_schemas\n// FACTORY_ANCHOR:gateway_routes\n",
        )
        .expect("write gw main");
        fs::write(
            root.join("services/event-worker/src/main.rs"),
            "// FACTORY_ANCHOR:worker_job_registrations\n// FACTORY_ANCHOR:worker_scheduled_jobs\n",
        )
        .expect("write wk main");
        fs::write(
            root.join("ui/src/lib/api.ts"),
            "// FACTORY_ANCHOR:api_types\n// FACTORY_ANCHOR:api_methods\n",
        )
        .expect("write api.ts");
        fs::write(
            root.join("ui/src/App.tsx"),
            "// FACTORY_ANCHOR:ui_imports\n{/* FACTORY_ANCHOR:ui_tabs */}\n{/* FACTORY_ANCHOR:ui_tab_contents */}\n",
        )
        .expect("write App.tsx");

        let s = FeatureSpec {
            version: 1,
            entity: "ticket".into(),
            table: None,
            description: "Test ticket".into(),
            fields: vec![
                FieldSpec {
                    name: "title".into(),
                    field_type: FieldType::String,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: Some("open".into()),
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "item_id".into(),
                    field_type: FieldType::Uuid,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: Some("items".into()),
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "parent_id".into(),
                    field_type: FieldType::Uuid,
                    nullable: true,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: Some("items.id".into()),
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "points".into(),
                    field_type: FieldType::I64,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: Some("1".into()),
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
            ],
            searchable: false,
            embeddable: false,
            workflow: Some(WorkflowSpec {
                initial: "open".into(),
                states: vec!["open".into(), "closed".into()],
                transitions: vec![
                    WorkflowTransition {
                        from: "open".into(),
                        to: "closed".into(),
                        action: "close".into(),
                    },
                    WorkflowTransition {
                        from: "closed".into(),
                        to: "open".into(),
                        action: "reopen".into(),
                    },
                ],
            }),
            api: ApiSpec {
                enabled: true,
                cached: false,
                publish_events: false,
                notify_on_create: false,
                routes: vec!["list".into(), "get".into()],
            },
            jobs: vec![JobDef {
                name: "ticket_digest".into(),
                schedule: "interval".into(),
                interval_secs: Some(600),
                cron_expr: None,
                description: "Digest".into(),
            }],
            ui: UiSpec {
                enabled: true,
                title: Some("Tickets".into()),
                icon: Some("Tag".into()),
                columns: vec!["title".into(), "status".into()],
                csv_export: true,
                kpis: vec![
                    KpiSpec {
                        label: "Total Tickets".into(),
                        field: None,
                        agg: "count".into(),
                    },
                    KpiSpec {
                        label: "Total Points".into(),
                        field: Some("points".into()),
                        agg: "sum".into(),
                    },
                ],
            },
        };

        compile_entity_spec(
            &root,
            &s,
            &GenerateOptions {
                dry_run: false,
                only: None,
            },
        )
        .expect("compile ok");

        let gw = fs::read_to_string(root.join("services/api-gateway/src/gen_ticket.rs"))
            .expect("read gen_ticket.rs");
        assert!(gw.contains("fn list_tickets"));
        assert!(gw.contains("fn get_ticket"));
        assert!(!gw.contains("fn delete_ticket"));

        let wk = fs::read_to_string(root.join("services/event-worker/src/main.rs"))
            .expect("read worker");
        assert!(wk.contains("TicketDigestHandler"));
        assert!(wk.contains("JobSchedule::Interval { seconds: 600 }"));

        let view = fs::read_to_string(root.join("ui/src/components/gen/TicketView.tsx"))
            .expect("read view");
        assert!(!view.contains("aria-label={`Delete ticket ${row.id}`}"));
        assert!(!view.contains("CreateTicketRequest"));
        assert!(view.contains("<Tag className=\"h-4 w-4\" />"));
        assert!(view.contains("Total Tickets"));
        assert!(view.contains("totalRows"));
        assert!(view.contains("Total Points"));
        assert!(view.contains("handleExportCsv"));
        assert!(view.contains("safeCsvCell"));

        let api_ts = fs::read_to_string(root.join("ui/src/lib/api.ts")).expect("read api.ts");
        assert!(api_ts.contains("TicketPageDto"));
        assert!(!api_ts.contains("CreateTicketRequest"));
        assert!(!api_ts.contains("deleteTicket"));

        let mig =
            fs::read_to_string(root.join("crates/app-migrations/src/m0001_create_tickets.rs"))
                .expect("read migration");
        assert!(mig.contains("REFERENCES items(id) ON DELETE RESTRICT"));
        assert!(mig.contains("REFERENCES items(id) ON DELETE SET NULL"));
        assert!(mig.contains("CREATE INDEX IF NOT EXISTS idx_tickets_item_id"));
        assert!(mig.contains("CREATE INDEX IF NOT EXISTS idx_tickets_parent_id"));

        let uncompile_dry = uncompile_entity_spec(&root, &s, true).expect("uncompile dry run");
        assert!(uncompile_dry.iter().any(|l| l.contains("TicketView.tsx")));
        let uncompile_apply = uncompile_entity_spec(&root, &s, false).expect("uncompile apply");
        assert!(!uncompile_apply.is_empty());
        assert!(!root.join("ui/src/components/gen/TicketView.tsx").exists());
        assert!(!root.join("services/api-gateway/src/gen_ticket.rs").exists());

        let _ = fs::remove_dir_all(&root);
    }
}
