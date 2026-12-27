//! Declarative `FeatureSpec` YAML/JSON parser and validator for the Software Factory compiler.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use yaml_rust2::{Yaml, YamlLoader};

/// Top-level declarative entity specification (`specs/schema.json`, `version: 1`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureSpec {
    /// Spec schema version (currently `1`).
    pub version: u32,
    /// Singular snake_case entity name (e.g. `expense`).
    pub entity: String,
    /// Optional plural PostgreSQL table name override.
    #[serde(default)]
    pub table: Option<String>,
    /// Human-readable description of the entity.
    #[serde(default)]
    pub description: String,
    /// Entity fields (excluding implicit `id`, `created_at`, `updated_at`, and workflow `status`).
    pub fields: Vec<FieldSpec>,
    /// Adds generated `tsvector` full-text search column and GIN index.
    #[serde(default)]
    pub searchable: bool,
    /// Adds `pgvector` `embedding vector(16)` column and HNSW cosine index.
    #[serde(default)]
    pub embeddable: bool,
    /// Optional typestate workflow compiled into a Rust enum and transition endpoint.
    #[serde(default)]
    pub workflow: Option<WorkflowSpec>,
    /// API generation options.
    #[serde(default)]
    pub api: ApiSpec,
    /// Optional background/scheduled jobs associated with this feature.
    #[serde(default)]
    pub jobs: Vec<JobDef>,
    /// UI page generation options.
    #[serde(default)]
    pub ui: UiSpec,
}

/// Supported declarative field types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// Bounded UTF-8 string (`VARCHAR(max_len)`).
    String,
    /// Unbounded UTF-8 text (`TEXT`).
    Text,
    /// 64-bit signed integer (`BIGINT`).
    I64,
    /// 64-bit floating-point number (`DOUBLE PRECISION`).
    F64,
    /// Boolean (`BOOLEAN`).
    Bool,
    /// UUID (`UUID`).
    Uuid,
    /// Calendar date (`DATE` / `chrono::NaiveDate`).
    Date,
    /// UTC timestamp (`TIMESTAMPTZ` / `chrono::DateTime<Utc>`).
    Timestamp,
    /// Arbitrary JSON (`JSONB` / `serde_json::Value`).
    Json,
    /// Constrained string enum with PostgreSQL `CHECK` constraint.
    Enum,
}

/// One column/field inside a [`FeatureSpec`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSpec {
    /// Column name (snake_case).
    pub name: String,
    /// Field data type.
    #[serde(rename = "type")]
    pub field_type: FieldType,
    /// Whether SQL NULL / Rust `Option<T>` is allowed.
    #[serde(default)]
    pub nullable: bool,
    /// Adds a `UNIQUE` constraint.
    #[serde(default)]
    pub unique: bool,
    /// Adds a B-tree index.
    #[serde(default)]
    pub indexed: bool,
    /// Optional SQL default literal string (e.g. `"false"`, `"0"`).
    #[serde(default)]
    pub default: Option<String>,
    /// Optional max length for `FieldType::String` (defaults to `255`).
    #[serde(default)]
    pub max_len: Option<u32>,
    /// Optional foreign-key reference (`table` or `table.column`) for `uuid` fields.
    #[serde(default)]
    pub references: Option<String>,
    /// Allowed values when `field_type == FieldType::Enum`.
    #[serde(default)]
    pub values: Vec<String>,
}

/// Declarative workflow state machine compiled into a Rust enum.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSpec {
    /// Initial state assigned on record creation.
    pub initial: String,
    /// Allowed unique states (`>= 2`).
    pub states: Vec<String>,
    /// Allowed directed transitions.
    pub transitions: Vec<WorkflowTransition>,
}

/// Directed edge inside a [`WorkflowSpec`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowTransition {
    /// Origin state.
    pub from: String,
    /// Destination state.
    pub to: String,
    /// Action name (snake_case).
    pub action: String,
}

/// HTTP API generation options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiSpec {
    /// Whether to emit API Gateway OpenAPI routes.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Whether `GET /{id}` uses `app_cache::get_or_load_json`.
    #[serde(default = "default_true")]
    pub cached: bool,
    /// Whether mutations publish JetStream events via `app_events::publish_event`.
    #[serde(default = "default_true")]
    pub publish_events: bool,
    /// Whether `POST` create sends a best-effort owner notification via `app-notify`.
    #[serde(default)]
    pub notify_on_create: bool,
    /// Route subset (`list`, `get`, `create`, `update`, `delete`).
    #[serde(default = "default_routes")]
    pub routes: Vec<String>,
}

impl Default for ApiSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            cached: true,
            publish_events: true,
            notify_on_create: false,
            routes: default_routes(),
        }
    }
}

/// Background/scheduled job declaration attached to a [`FeatureSpec`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobDef {
    /// Snake-case job identifier.
    pub name: String,
    /// Schedule mode: `once`, `interval`, or `cron`.
    pub schedule: String,
    /// Required for `interval` schedules (`>= 1`).
    #[serde(default)]
    pub interval_secs: Option<u64>,
    /// Required for `cron` schedules.
    #[serde(default)]
    pub cron_expr: Option<String>,
    /// Human-readable description.
    #[serde(default)]
    pub description: String,
}

/// KPI summary card specification rendered above generated entity tables.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KpiSpec {
    /// Human-readable KPI card label.
    pub label: String,
    /// Optional field name (`required` for `sum` and `avg`).
    #[serde(default)]
    pub field: Option<String>,
    /// Aggregation function (`count`, `sum`, or `avg`).
    pub agg: String,
}

/// Frontend `shadcn/ui` generation options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiSpec {
    /// Whether to generate a React view and wire it into `App.tsx`.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional tab/card title override.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional Lucide icon name hint.
    #[serde(default)]
    pub icon: Option<String>,
    /// Optional list of table columns to display.
    #[serde(default)]
    pub columns: Vec<String>,
    /// Adds a pure client-side formula-safe CSV export button.
    #[serde(default)]
    pub csv_export: bool,
    /// Optional KPI summary cards computed from loaded rows.
    #[serde(default)]
    pub kpis: Vec<KpiSpec>,
}

impl Default for UiSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            title: None,
            icon: None,
            columns: Vec::new(),
            csv_export: false,
            kpis: Vec::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_routes() -> Vec<String> {
    vec![
        "list".to_string(),
        "get".to_string(),
        "create".to_string(),
        "update".to_string(),
        "delete".to_string(),
    ]
}

const SQL_RESERVED: &[&str] = &[
    "select", "table", "from", "where", "order", "group", "user", "index", "default",
];

const RUST_KEYWORDS: &[&str] = &[
    "type", "match", "mod", "ref", "fn", "impl", "trait", "struct", "enum", "let", "mut", "pub",
    "use", "crate", "self", "super", "async", "await", "move", "loop", "for", "while", "if",
    "else", "in", "as", "where", "const", "static", "return", "break", "continue", "extern",
    "unsafe", "dyn", "true", "false", "box", "yield", "try", "abstract", "become", "do", "final",
    "macro", "override", "priv", "typeof", "unsized", "virtual",
];

const BUILTIN_TABLES: &[&str] = &[
    "items",
    "documents",
    "telemetry_events",
    "background_jobs",
    "job_runs",
    "audit_logs",
    "trash_bin",
    "seaql_migrations",
];

const IMPLICIT_COLUMNS: &[&str] = &["id", "created_at", "updated_at"];

/// Validate a snake_case identifier (`^[a-z][a-z0-9_]*$`, 1..=48 chars).
pub fn validate_snake_ident(raw: &str, label: &str) -> Result<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 48 {
        anyhow::bail!("{label} '{s}' must be 1..=48 characters");
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap_or('_');
    if !first.is_ascii_lowercase()
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        anyhow::bail!("{label} '{s}' must match ^[a-z][a-z0-9_]*$");
    }
    if RUST_KEYWORDS.contains(&s) {
        anyhow::bail!("{label} '{s}' is a Rust keyword");
    }
    Ok(s.to_string())
}

fn is_valid_uuid_str(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    let expected = [8, 4, 4, 4, 12];
    parts.len() == 5
        && parts
            .iter()
            .zip(expected.iter())
            .all(|(p, &len)| p.len() == len && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn has_unsafe_text_chars(raw: &str) -> bool {
    raw.chars()
        .any(|c| c.is_control() || matches!(c, '"' | '\\' | '`' | '<' | '>' | '{' | '}'))
}

fn validate_field_default(field: &FieldSpec) -> Result<()> {
    let Some(def) = &field.default else {
        return Ok(());
    };
    let trimmed = def.trim();
    if trimmed.is_empty() {
        anyhow::bail!("field '{}' default must not be empty", field.name);
    }
    if trimmed.chars().any(char::is_control) {
        anyhow::bail!("field '{}' default contains control characters", field.name);
    }
    match field.field_type {
        FieldType::Bool => {
            if !trimmed.eq_ignore_ascii_case("true") && !trimmed.eq_ignore_ascii_case("false") {
                anyhow::bail!(
                    "bool field '{}' default must be 'true' or 'false' (got '{trimmed}')",
                    field.name
                );
            }
        }
        FieldType::I64 => {
            trimmed.parse::<i64>().with_context(|| {
                format!(
                    "i64 field '{}' default must be a valid integer (got '{trimmed}')",
                    field.name
                )
            })?;
        }
        FieldType::F64 => {
            let f: f64 = trimmed.parse().with_context(|| {
                format!(
                    "f64 field '{}' default must be a finite number (got '{trimmed}')",
                    field.name
                )
            })?;
            if !f.is_finite() {
                anyhow::bail!("f64 field '{}' default must be finite", field.name);
            }
        }
        FieldType::String | FieldType::Text => {
            if trimmed.contains('"')
                || trimmed.contains('\\')
                || trimmed.contains('#')
                || trimmed.contains(';')
                || trimmed.contains("--")
                || trimmed.contains("/*")
            {
                anyhow::bail!(
                    "string field '{}' default contains disallowed SQL/Rust characters",
                    field.name
                );
            }
        }
        FieldType::Enum => {
            if !field.values.iter().any(|v| v == trimmed) {
                anyhow::bail!(
                    "enum field '{}' default '{trimmed}' must be one of {:?}",
                    field.name,
                    field.values
                );
            }
        }
        FieldType::Uuid => {
            if !trimmed.eq_ignore_ascii_case("gen_random_uuid()") && !is_valid_uuid_str(trimmed) {
                anyhow::bail!(
                    "uuid field '{}' default must be 'gen_random_uuid()' or a UUID literal (got '{trimmed}')",
                    field.name
                );
            }
        }
        FieldType::Timestamp => {
            if !trimmed.eq_ignore_ascii_case("now()")
                && !trimmed.eq_ignore_ascii_case("current_timestamp")
            {
                anyhow::bail!(
                    "timestamp field '{}' default must be 'NOW()' or 'CURRENT_TIMESTAMP' (got '{trimmed}')",
                    field.name
                );
            }
        }
        FieldType::Date => {
            if !trimmed.eq_ignore_ascii_case("current_date")
                && chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_err()
            {
                anyhow::bail!(
                    "date field '{}' default must be 'CURRENT_DATE' or YYYY-MM-DD (got '{trimmed}')",
                    field.name
                );
            }
        }
        FieldType::Json => {
            if trimmed.contains('#') || trimmed.contains('\'') {
                anyhow::bail!(
                    "json field '{}' default must not contain '#' or single quotes",
                    field.name
                );
            }
            let _: Value = serde_json::from_str(trimmed).with_context(|| {
                format!("json field '{}' default must be valid JSON", field.name)
            })?;
        }
    }
    Ok(())
}

/// Parse a `.yaml`, `.yml`, or `.json` spec file into a [`FeatureSpec`].
/// Parse a YAML `FeatureSpec` document from an in-memory string.
pub fn parse_spec_yaml(raw: &str) -> Result<FeatureSpec> {
    let docs = YamlLoader::load_from_str(raw).context("invalid YAML in FeatureSpec")?;
    let first = docs
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("empty YAML document in FeatureSpec"))?;
    let json_val = yaml_to_json(first)?;
    serde_json::from_value(json_val).context("FeatureSpec schema mismatch")
}

/// Parse a `FeatureSpec` from a `.yaml`, `.yml`, or `.json` file on disk.
pub fn parse_spec_file(path: &Path) -> Result<FeatureSpec> {
    let raw =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "json" => {
            let json_val: Value = serde_json::from_str(&raw)
                .with_context(|| format!("invalid JSON in {}", path.display()))?;
            serde_json::from_value(json_val)
                .with_context(|| format!("spec schema mismatch in {}", path.display()))
        }
        "yaml" | "yml" => {
            parse_spec_yaml(&raw).with_context(|| format!("failed to parse {}", path.display()))
        }
        other => anyhow::bail!("unsupported spec extension '.{other}' (expected .yaml/.yml/.json)"),
    }
}

fn yaml_to_json(node: Yaml) -> Result<Value> {
    match node {
        Yaml::Null | Yaml::BadValue => Ok(Value::Null),
        Yaml::Boolean(b) => Ok(Value::Bool(b)),
        Yaml::Integer(i) => Ok(Value::Number(Number::from(i))),
        Yaml::Real(s) => {
            let f: f64 = s
                .parse()
                .with_context(|| format!("invalid YAML float literal '{s}'"))?;
            let n = Number::from_f64(f)
                .ok_or_else(|| anyhow::anyhow!("non-finite float literal '{s}'"))?;
            Ok(Value::Number(n))
        }
        Yaml::String(s) => Ok(Value::String(s)),
        Yaml::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(yaml_to_json(item)?);
            }
            Ok(Value::Array(out))
        }
        Yaml::Hash(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                let key = match k {
                    Yaml::String(s) => s,
                    Yaml::Integer(i) => i.to_string(),
                    Yaml::Boolean(b) => b.to_string(),
                    other => anyhow::bail!("unsupported non-string YAML map key: {other:?}"),
                };
                out.insert(key, yaml_to_json(v)?);
            }
            Ok(Value::Object(out))
        }
        Yaml::Alias(_) => anyhow::bail!("YAML aliases are not supported in FeatureSpec files"),
    }
}

/// Return a list of non-fatal warnings if valid, or an error listing all violations.
pub fn validate_spec(spec: &FeatureSpec) -> Result<Vec<String>> {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if spec.version != 1 {
        errors.push(format!("unsupported version {} (expected 1)", spec.version));
    }
    if let Err(e) = validate_snake_ident(&spec.entity, "entity") {
        errors.push(e.to_string());
    }
    if let Some(table) = &spec.table {
        if let Err(e) = validate_snake_ident(table, "table") {
            errors.push(e.to_string());
        } else if BUILTIN_TABLES.contains(&table.as_str()) {
            errors.push(format!(
                "table '{table}' collides with a built-in platform table"
            ));
        }
    } else if BUILTIN_TABLES.contains(&format!("{}s", spec.entity).as_str()) {
        errors.push(format!(
            "entity '{}' collides with a built-in platform table",
            spec.entity
        ));
    }
    if has_unsafe_text_chars(&spec.description) {
        errors.push("description contains disallowed control or quote/template chars".to_string());
    }
    if let Some(title) = &spec.ui.title
        && has_unsafe_text_chars(title)
    {
        errors.push("ui.title contains disallowed control or quote/template chars".to_string());
    }
    if spec.fields.is_empty() {
        errors.push("fields must contain at least one field".to_string());
    }

    let mut seen_fields = HashSet::new();
    for field in &spec.fields {
        if let Err(e) = validate_snake_ident(&field.name, "field name") {
            errors.push(e.to_string());
        }
        if IMPLICIT_COLUMNS.contains(&field.name.as_str()) {
            errors.push(format!(
                "field '{}' is reserved (auto-generated by compiler)",
                field.name
            ));
        }
        if spec.workflow.is_some() && field.name == "status" {
            errors.push("field 'status' is reserved when workflow is enabled".to_string());
        }
        if SQL_RESERVED.contains(&field.name.as_str()) {
            errors.push(format!("field '{}' is a SQL reserved word", field.name));
        }
        if !seen_fields.insert(field.name.clone()) {
            errors.push(format!("duplicate field name '{}'", field.name));
        }
        if let Some(len) = field.max_len
            && !(1..=4096).contains(&len)
        {
            errors.push(format!(
                "field '{}' max_len must be in 1..=4096 (got {len})",
                field.name
            ));
        }
        if let Err(e) = validate_field_default(field) {
            errors.push(e.to_string());
        }
        if let Some(ref_target) = &field.references {
            if field.field_type != FieldType::Uuid {
                errors.push(format!(
                    "field '{}' references requires type 'uuid'",
                    field.name
                ));
            }
            let (ref_table, ref_col) = match ref_target.split_once('.') {
                Some((t, c)) => (t, c),
                None => (ref_target.as_str(), "id"),
            };
            if let Err(e) = validate_snake_ident(ref_table, "references table") {
                errors.push(format!("field '{}' {e}", field.name));
            }
            if let Err(e) = validate_snake_ident(ref_col, "references column") {
                errors.push(format!("field '{}' {e}", field.name));
            }
        }
        if field.field_type == FieldType::Enum {
            if field.values.is_empty() {
                errors.push(format!(
                    "enum field '{}' must specify non-empty values",
                    field.name
                ));
            }
            let mut seen_vals = HashSet::new();
            for v in &field.values {
                if let Err(e) = validate_snake_ident(v, "enum value") {
                    errors.push(e.to_string());
                }
                if !seen_vals.insert(v.clone()) {
                    errors.push(format!(
                        "duplicate enum value '{v}' on field '{}'",
                        field.name
                    ));
                }
            }
        } else if !field.values.is_empty() {
            warnings.push(format!(
                "field '{}' defines values but is not type enum",
                field.name
            ));
        }
    }

    validate_workflow(spec.workflow.as_ref(), &mut errors);
    validate_routes(&spec.api, &mut errors);
    validate_jobs(&spec.jobs, &mut errors);

    if let Some(icon) = spec.ui.icon.as_deref()
        && !icon.trim().is_empty()
        && !matches!(
            icon.trim(),
            "Receipt"
                | "StickyNote"
                | "FileText"
                | "Package"
                | "Folder"
                | "Layers"
                | "Database"
                | "CheckSquare"
                | "Calendar"
                | "Tag"
        )
    {
        warnings.push(format!(
            "ui.icon '{}' is not in the supported Lucide allowlist (Receipt, StickyNote, FileText, Package, Folder, Layers, Database, CheckSquare, Calendar, Tag); it will be omitted.",
            icon.trim()
        ));
    }

    for col in &spec.ui.columns {
        let is_implicit = IMPLICIT_COLUMNS.contains(&col.as_str())
            || (col == "status" && spec.workflow.is_some());
        if !is_implicit && !seen_fields.contains(col.as_str()) {
            errors.push(format!(
                "ui.columns entry '{col}' does not match any declared field or implicit column"
            ));
        }
    }

    for kpi in &spec.ui.kpis {
        let label = kpi.label.trim();
        if label.is_empty() || label.len() > 64 || has_unsafe_text_chars(label) {
            errors.push(format!("invalid ui.kpis label '{label}'"));
        }
        match kpi.agg.as_str() {
            "count" => {
                if let Some(fname) = &kpi.field
                    && !seen_fields.contains(fname.as_str())
                {
                    errors.push(format!(
                        "ui.kpis '{label}' references unknown field '{fname}'"
                    ));
                }
            }
            "sum" | "avg" => match &kpi.field {
                Some(fname) => match spec.fields.iter().find(|f| f.name == *fname) {
                    Some(f) if matches!(f.field_type, FieldType::I64 | FieldType::F64) => {}
                    Some(_) => errors.push(format!(
                        "ui.kpis '{label}' agg '{}' requires numeric field (i64/f64), got '{fname}'",
                        kpi.agg
                    )),
                    None => errors.push(format!(
                        "ui.kpis '{label}' references unknown field '{fname}'"
                    )),
                },
                None => errors.push(format!(
                    "ui.kpis '{label}' agg '{}' requires a numeric field",
                    kpi.agg
                )),
            },
            other => errors.push(format!(
                "ui.kpis '{label}' has unsupported agg '{other}' (expected count, sum, or avg)"
            )),
        }
    }

    if spec.searchable
        && !spec
            .fields
            .iter()
            .any(|f| matches!(f.field_type, FieldType::String | FieldType::Text))
    {
        warnings.push(
            "searchable: true has no string/text fields; full-text index will be skipped"
                .to_string(),
        );
    }

    if !errors.is_empty() {
        anyhow::bail!("spec validation failed:\n  - {}", errors.join("\n  - "));
    }
    Ok(warnings)
}

fn validate_workflow(wf: Option<&WorkflowSpec>, errors: &mut Vec<String>) {
    let Some(wf) = wf else {
        return;
    };
    if wf.states.len() < 2 {
        errors.push("workflow.states must contain at least 2 states".to_string());
    }
    let mut state_set = HashSet::new();
    for s in &wf.states {
        if let Err(e) = validate_snake_ident(s, "workflow state") {
            errors.push(e.to_string());
        }
        if !state_set.insert(s.clone()) {
            errors.push(format!("duplicate workflow state '{s}'"));
        }
    }
    if !state_set.contains(&wf.initial) {
        errors.push(format!(
            "workflow.initial '{}' is not listed in workflow.states",
            wf.initial
        ));
    }
    if wf.transitions.is_empty() {
        errors.push("workflow.transitions must contain at least one transition".to_string());
    }
    let mut seen_pairs = HashSet::new();
    for t in &wf.transitions {
        if !state_set.contains(&t.from) {
            errors.push(format!("workflow transition origin '{}' unknown", t.from));
        }
        if !state_set.contains(&t.to) {
            errors.push(format!("workflow transition target '{}' unknown", t.to));
        }
        if t.from == t.to {
            errors.push(format!(
                "workflow self-transition '{}' -> '{}' disallowed",
                t.from, t.to
            ));
        }
        if let Err(e) = validate_snake_ident(&t.action, "workflow action") {
            errors.push(e.to_string());
        }
        if !seen_pairs.insert((t.from.clone(), t.to.clone())) {
            errors.push(format!(
                "duplicate workflow transition '{}' -> '{}'",
                t.from, t.to
            ));
        }
    }
}

fn validate_routes(api: &ApiSpec, errors: &mut Vec<String>) {
    const ALLOWED: &[&str] = &["list", "get", "create", "update", "delete"];
    for r in &api.routes {
        if !ALLOWED.contains(&r.as_str()) {
            errors.push(format!("unknown api route '{r}'"));
        }
    }
}

fn validate_jobs(jobs: &[JobDef], errors: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for job in jobs {
        if let Err(e) = validate_snake_ident(&job.name, "job name") {
            errors.push(e.to_string());
        }
        if !seen.insert(job.name.clone()) {
            errors.push(format!("duplicate job name '{}'", job.name));
        }
        if has_unsafe_text_chars(&job.description) {
            errors.push(format!(
                "job '{}' description contains disallowed control or quote/template chars",
                job.name
            ));
        }
        match job.schedule.as_str() {
            "once" => {}
            "interval" => {
                if job.interval_secs.unwrap_or(0) == 0 {
                    errors.push(format!(
                        "interval job '{}' requires interval_secs > 0",
                        job.name
                    ));
                }
            }
            "cron" => {
                let expr = job.cron_expr.as_deref().map(str::trim).unwrap_or("");
                let tokens: Vec<&str> = expr.split_whitespace().collect();
                let valid_chars = expr.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b' ' | b'*' | b'/' | b',' | b'-' | b'?' | b'#')
                });
                if !(5..=7).contains(&tokens.len()) || !valid_chars {
                    errors.push(format!(
                        "cron job '{}' has invalid cron_expr '{expr}' (expected 5..=7 cron fields)",
                        job.name
                    ));
                }
            }
            other => errors.push(format!(
                "job '{}' has invalid schedule '{other}' (expected once|interval|cron)",
                job.name
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_examples_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../specs/examples")
    }

    #[test]
    fn parses_and_validates_example_yaml_specs() {
        for name in ["expense.yaml", "note.yaml"] {
            let path = repo_examples_dir().join(name);
            let spec = parse_spec_file(&path).expect("parse example yaml");
            let warnings = validate_spec(&spec).expect("validate example yaml");
            assert!(
                warnings.is_empty(),
                "unexpected warnings for {name}: {warnings:?}"
            );
        }
    }

    #[test]
    fn parses_json_spec() {
        let tmp = std::env::temp_dir().join("factory_test_spec.json");
        let content = r#"{
            "version": 1,
            "entity": "bookmark",
            "fields": [{ "name": "url", "type": "string" }]
        }"#;
        fs::write(&tmp, content).expect("write json");
        let spec = parse_spec_file(&tmp).expect("parse json");
        let _ = fs::remove_file(&tmp);
        assert!(validate_spec(&spec).is_ok());
        assert_eq!(spec.entity, "bookmark");
    }

    #[test]
    fn rejects_duplicate_and_reserved_fields() {
        let spec = FeatureSpec {
            version: 1,
            entity: "bad_entity".into(),
            table: None,
            description: String::new(),
            fields: vec![
                FieldSpec {
                    name: "id".into(),
                    field_type: FieldType::String,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "title".into(),
                    field_type: FieldType::String,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "title".into(),
                    field_type: FieldType::Text,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "select".into(),
                    field_type: FieldType::String,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
            ],
            searchable: false,
            embeddable: false,
            workflow: None,
            api: ApiSpec::default(),
            jobs: Vec::new(),
            ui: UiSpec::default(),
        };
        let err = validate_spec(&spec).expect_err("should fail").to_string();
        assert!(err.contains("reserved"));
        assert!(err.contains("duplicate field name 'title'"));
        assert!(err.contains("SQL reserved word"));
    }

    #[test]
    fn rejects_enum_without_values_and_bad_workflow() {
        let spec = FeatureSpec {
            version: 1,
            entity: "task".into(),
            table: None,
            description: String::new(),
            fields: vec![
                FieldSpec {
                    name: "priority".into(),
                    field_type: FieldType::Enum,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "status".into(),
                    field_type: FieldType::String,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: None,
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
            ],
            searchable: false,
            embeddable: false,
            workflow: Some(WorkflowSpec {
                initial: "ghost".into(),
                states: vec!["open".into(), "closed".into()],
                transitions: vec![WorkflowTransition {
                    from: "open".into(),
                    to: "open".into(),
                    action: "noop".into(),
                }],
            }),
            api: ApiSpec::default(),
            jobs: Vec::new(),
            ui: UiSpec::default(),
        };
        let err = validate_spec(&spec).expect_err("should fail").to_string();
        assert!(err.contains("enum field 'priority'"));
        assert!(err.contains("'status' is reserved"));
        assert!(err.contains("workflow.initial 'ghost'"));
        assert!(err.contains("self-transition"));
    }

    #[test]
    fn rejects_sql_injection_keywords_builtin_tables_and_bad_ui_columns() {
        let spec = FeatureSpec {
            version: 1,
            entity: "item".into(),
            table: None,
            description: String::new(),
            fields: vec![
                FieldSpec {
                    name: "type".into(),
                    field_type: FieldType::String,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: Some("x'); DROP TABLE items; --".into()),
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
                FieldSpec {
                    name: "amount".into(),
                    field_type: FieldType::I64,
                    nullable: false,
                    unique: false,
                    indexed: false,
                    default: Some("not_a_num".into()),
                    max_len: None,
                    references: None,
                    values: Vec::new(),
                },
            ],
            searchable: false,
            embeddable: false,
            workflow: None,
            api: ApiSpec::default(),
            jobs: vec![JobDef {
                name: "bad_cron".into(),
                schedule: "cron".into(),
                interval_secs: None,
                cron_expr: Some("invalid".into()),
                description: String::new(),
            }],
            ui: UiSpec {
                enabled: true,
                title: Some("Bad \"Title\"".into()),
                icon: None,
                columns: vec!["nonexistent".into()],
                csv_export: false,
                kpis: Vec::new(),
            },
        };
        let err = validate_spec(&spec).expect_err("must fail").to_string();
        assert!(err.contains("Rust keyword"));
        assert!(err.contains("built-in platform table"));
        assert!(err.contains("disallowed SQL/Rust characters"));
        assert!(err.contains("valid integer"));
        assert!(err.contains("invalid cron_expr"));
        assert!(err.contains("ui.title"));
        assert!(err.contains("ui.columns entry 'nonexistent'"));
    }

    #[test]
    fn validates_references_and_kpis_strictly() {
        let valid_yaml = r#"
version: 1
entity: task_note
fields:
  - name: item_id
    type: uuid
    references: items
  - name: points
    type: i64
ui:
  csv_export: true
  kpis:
    - label: Total
      agg: count
    - label: Points
      field: points
      agg: sum
    - label: Avg Points
      field: points
      agg: avg
"#;
        let ok_spec = parse_spec_yaml(valid_yaml).expect("parse ok");
        assert!(validate_spec(&ok_spec).is_ok());

        let bad_yaml = r#"
version: 1
entity: task_note
fields:
  - name: ref_text
    type: string
    references: "items; DROP TABLE items"
  - name: title
    type: string
ui:
  kpis:
    - label: Bad Sum
      field: title
      agg: sum
    - label: Bad Agg
      agg: median
"#;
        let bad_spec = parse_spec_yaml(bad_yaml).expect("parse bad yaml");
        let err = validate_spec(&bad_spec).expect_err("must fail").to_string();
        assert!(err.contains("references requires type 'uuid'"));
        assert!(err.contains("references table"));
        assert!(err.contains("requires numeric field"));
        assert!(err.contains("unsupported agg 'median'"));
    }
}
