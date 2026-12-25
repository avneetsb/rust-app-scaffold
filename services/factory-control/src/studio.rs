//! Pure-Rust domain helpers for the opt-in Factory Studio control plane.
//!
//! Avoids shell and `git` subprocesses so `factory-control` stays minimal, testable, and safe
//! inside distroless/slim non-root containers.

use app_core::{AppError, AppResult};
use app_http::DependencyStatus;
use app_jobs::{JobRecord, JobStatus};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use utoipa::ToSchema;
use xtask::compiler::{GenerateOptions, compile_entity_spec};
use xtask::spec::{parse_spec_yaml, validate_spec};

/// Overall control plane status summary.
#[derive(Debug, Serialize, ToSchema)]
pub struct StudioStatusDto {
    /// Logical monorepo name.
    pub project_name: String,
    /// Control plane service name.
    pub service_name: String,
    /// Runtime environment (`development` / `staging`).
    pub environment: String,
    /// Mounted workspace path inside the container.
    pub workspace_dir: String,
    /// Whether `POST /api/v1/studio/specs/apply` is permitted to write files.
    pub allow_write: bool,
    /// Configured `app-llm` provider name.
    pub llm_provider: String,
    /// Configured `app-llm` model identifier.
    pub llm_model: String,
    /// Active notification channel (`ntfy`, `webhook`, or `log`).
    pub notify_channel: String,
    /// Dependency readiness probes.
    pub dependencies: Vec<DependencyStatus>,
    /// Plain-English single-sentence stack summary.
    pub plain_summary: String,
}

/// One pre-built personal-app blueprint discovered under `specs/examples/`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BlueprintDto {
    /// File stem identifier.
    pub slug: String,
    /// Singular entity name.
    pub entity: String,
    /// Friendly display title.
    pub title: String,
    /// Short description.
    pub description: String,
    /// Workspace-relative file path.
    pub file_path: String,
    /// Number of declared entity fields.
    pub field_count: usize,
    /// Whether a workflow state machine is defined.
    pub has_workflow: bool,
    /// Whether scheduled/background jobs are defined.
    pub has_jobs: bool,
    /// Whether full-text `tsvector` search is enabled.
    pub searchable: bool,
    /// Whether `pgvector` embeddings are enabled.
    pub embeddable: bool,
    /// Raw YAML specification text.
    pub yaml: String,
}

/// Request body to draft a `FeatureSpec` YAML from a plain-English description.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SpecDraftRequest {
    /// Plain-English description of the personal feature or entity to build.
    pub prompt: String,
}

/// Result of drafting a `FeatureSpec` YAML via `app-llm` or deterministic fallback.
#[derive(Debug, Serialize, ToSchema)]
pub struct SpecDraftResponse {
    /// Generated `FeatureSpec` YAML document.
    pub yaml: String,
    /// Whether the returned YAML passed `parse_spec_yaml` and `validate_spec`.
    pub valid: bool,
    /// Provider name used to produce the draft (`ollama`, `openai`, `anthropic`, or `deterministic`).
    pub provider: String,
    /// Model name (or `"heuristic-v1"` when using deterministic fallback).
    pub model: String,
    /// `true` when deterministic fallback produced the draft instead of a live LLM call.
    pub used_fallback: bool,
    /// Non-fatal warnings explaining fallback or spec suggestions.
    pub warnings: Vec<String>,
    /// Validation errors (empty when `valid == true`).
    pub errors: Vec<String>,
}

/// Strip markdown code fences around YAML returned by an LLM.
#[must_use]
pub fn extract_yaml_block(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix("```yaml") {
        if let Some((inner, _)) = after_open.split_once("```") {
            return inner.trim().to_string();
        }
    } else if let Some(after_open) = trimmed.strip_prefix("```yml") {
        if let Some((inner, _)) = after_open.split_once("```") {
            return inner.trim().to_string();
        }
    } else if let Some(after_open) = trimmed.strip_prefix("```")
        && let Some((inner, _)) = after_open.split_once("```")
    {
        return inner.trim().to_string();
    }
    trimmed.to_string()
}

/// Deterministically draft a valid `version: 1` `FeatureSpec` YAML from plain English.
///
/// Serves as a zero-LLM offline fallback when `LLM_PROVIDER=memory`, unreachable, or invalid.
#[must_use]
pub fn draft_spec_deterministic(prompt: &str) -> String {
    let lower = prompt.to_ascii_lowercase();
    let stop: BTreeSet<&str> = [
        "a",
        "an",
        "the",
        "my",
        "to",
        "for",
        "with",
        "and",
        "or",
        "of",
        "in",
        "on",
        "track",
        "tracker",
        "build",
        "create",
        "make",
        "add",
        "app",
        "feature",
        "manage",
        "list",
        "store",
        "save",
        "keep",
        "that",
        "has",
        "have",
        "each",
        "nightly",
        "daily",
        "remind",
        "reminder",
        "schedule",
        "scheduled",
        "weekly",
        "search",
        "searchable",
        "semantic",
        "vector",
        "embed",
        "ai",
        "notes",
        "note",
    ]
    .into_iter()
    .collect();

    let tokens: Vec<String> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(ToString::to_string)
        .collect();

    let entity_raw = if lower.contains("subscription") {
        "subscription"
    } else if lower.contains("workout") {
        "workout"
    } else if lower.contains("recipe") {
        "recipe"
    } else if lower.contains("book") {
        "book"
    } else if lower.contains("expense") {
        "expense"
    } else if lower.contains("habit") {
        "habit"
    } else {
        tokens
            .iter()
            .find(|t| t.len() >= 3 && !stop.contains(t.as_str()))
            .map(String::as_str)
            .unwrap_or("record")
    };
    let entity = sanitize_snake(entity_raw.trim_end_matches('s'));
    let entity = if entity.is_empty() {
        "record".to_string()
    } else {
        entity
    };
    let title = format!(
        "{}s",
        entity
            .split('_')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let mut ch = p.chars();
                match ch.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), ch.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    );

    let mut fields: Vec<(&str, &str)> = vec![("title", "string")];
    if contains_any(&lower, &["amount", "cents", "cost", "price", "fee"]) {
        if lower.contains("cents") {
            fields.push(("amount_cents", "i64"));
        } else {
            fields.push(("amount", "f64"));
        }
    }
    if contains_any(&lower, &["date", "due", "renewal", "birthday", "deadline"]) {
        fields.push(("due_date", "date"));
    }
    if contains_any(&lower, &["active", "done", "completed", "enabled", "paid"]) {
        fields.push(("is_active", "bool"));
    }
    if contains_any(
        &lower,
        &["timestamp", "occurred", "logged_at", "completed_at"],
    ) {
        fields.push(("logged_at", "timestamp"));
    }
    if contains_any(
        &lower,
        &["note", "description", "body", "summary", "detail", "memo"],
    ) {
        fields.push(("notes", "text"));
    }
    if fields.len() == 1 {
        fields.push(("category", "string"));
        fields.push(("notes", "text"));
    }

    let searchable = contains_any(
        &lower,
        &["search", "find", "filter", "note", "recipe", "book"],
    );
    let embeddable = contains_any(&lower, &["semantic", "vector", "embed", "similar", "ai"]);
    let include_job = contains_any(
        &lower,
        &[
            "nightly", "daily", "remind", "reminder", "schedule", "weekly",
        ],
    );

    let mut yaml = String::new();
    yaml.push_str("---\nversion: 1\n");
    yaml.push_str(&format!("entity: {entity}\n"));
    let clean_desc = prompt.replace('\n', " ").replace('"', "'");
    let short_desc: String = clean_desc.chars().take(120).collect();
    yaml.push_str(&format!("description: \"{short_desc}\"\n"));
    yaml.push_str("fields:\n");
    for (fname, ftype) in fields {
        yaml.push_str(&format!("  - name: {fname}\n    type: {ftype}\n"));
    }
    yaml.push_str(&format!("searchable: {searchable}\n"));
    yaml.push_str(&format!("embeddable: {embeddable}\n"));
    yaml.push_str(
        "api:\n  enabled: true\n  cached: true\n  publish_events: true\n  routes: [list, get, create, update, delete]\n",
    );
    if include_job {
        yaml.push_str(&format!(
            "jobs:\n  - name: nightly_{entity}_digest\n    schedule: cron\n    cron_expr: \"0 0 8 * * *\"\n    description: Daily reminder/digest for {entity}.\n"
        ));
    }
    yaml.push_str(&format!("ui:\n  enabled: true\n  title: {title}\n"));
    yaml
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn sanitize_snake(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

/// Request body to validate and dry-run compile a `FeatureSpec` YAML document.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SpecPreviewRequest {
    /// Raw YAML `FeatureSpec` document.
    pub yaml: String,
    /// Optional layer filter (`migration`, `db`, `api`, `job`, `ui`).
    #[serde(default)]
    pub layers: Vec<String>,
}

/// Result of validating and dry-run compiling a `FeatureSpec`.
#[derive(Debug, Serialize, ToSchema)]
pub struct SpecPreviewResponse {
    /// Whether the spec parsed and passed validation.
    pub valid: bool,
    /// Resolved singular entity name when valid.
    pub entity: Option<String>,
    /// Resolved table name when valid.
    pub table: Option<String>,
    /// Non-fatal compiler warnings.
    pub warnings: Vec<String>,
    /// Planned generated file actions (`[DRY-RUN] write ...`).
    pub planned_files: Vec<String>,
    /// Validation or parse errors.
    pub errors: Vec<String>,
}

fn default_true() -> bool {
    true
}

/// Request body to apply a validated `FeatureSpec` directly to the workspace.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SpecApplyRequest {
    /// Raw YAML `FeatureSpec` document.
    pub yaml: String,
    /// Whether to save `specs/<entity>.yaml` alongside generated files.
    #[serde(default = "default_true")]
    pub save_spec_file: bool,
    /// Optional layer filter (`migration`, `db`, `api`, `job`, `ui`).
    #[serde(default)]
    pub layers: Vec<String>,
}

/// Result of applying a `FeatureSpec` to the mounted workspace.
#[derive(Debug, Serialize, ToSchema)]
pub struct SpecApplyResponse {
    /// Whether files were written.
    pub applied: bool,
    /// Compiled entity name.
    pub entity: String,
    /// Relative path where the spec YAML was saved, if requested.
    pub spec_path: Option<String>,
    /// Files written or patched.
    pub written_files: Vec<String>,
    /// Suggested next verification commands.
    pub next_steps: Vec<String>,
}

/// Reversible Git snapshot tag discovered in `.git/`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SnapshotTagDto {
    /// Git tag name (e.g. `factory-snap-...`).
    pub tag: String,
    /// Target commit SHA (shortened to 12 chars when available).
    pub commit: String,
}

/// Backup archive discovered in `backups/`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupArchiveDto {
    /// Archive filename.
    pub filename: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Whether the archive is encrypted (`.enc`).
    pub encrypted: bool,
    /// Whether a companion `.sha256` checksum exists.
    pub has_checksum: bool,
}

/// Open Git worktree transaction discovered in `.factory-tx/`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorktreeTxDto {
    /// Transaction slug.
    pub name: String,
    /// Dedicated Git branch.
    pub branch: String,
    /// Relative worktree path.
    pub worktree_path: String,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Whether the worktree directory still exists on disk.
    pub worktree_exists: bool,
}

/// Combined Time Machine snapshot, backup, and transaction listing.
#[derive(Debug, Serialize, ToSchema)]
pub struct TimeMachineDto {
    /// Git snapshot tags (`factory-snap-*`).
    pub snapshot_tags: Vec<SnapshotTagDto>,
    /// Backup archives under `backups/`.
    pub backups: Vec<BackupArchiveDto>,
    /// Active worktree transactions under `.factory-tx/`.
    pub transactions: Vec<WorktreeTxDto>,
}

/// One plain-English health or job incident entry.
#[derive(Debug, Serialize, ToSchema)]
pub struct IncidentDto {
    /// Component or job name.
    pub component: String,
    /// Severity (`warning` or `critical`).
    pub severity: String,
    /// Short human-readable title.
    pub title: String,
    /// Plain-English explanation of impact and cause.
    pub plain_explanation: String,
    /// Optional self-heal action identifier.
    pub suggested_action: Option<String>,
    /// Optional target entity UUID (e.g. job ID).
    pub target_id: Option<String>,
}

/// Plain-English incident report summarizing dependencies and background jobs.
#[derive(Debug, Serialize, ToSchema)]
pub struct IncidentsResponse {
    /// True when no degraded dependencies or failed jobs are present.
    pub healthy: bool,
    /// Human-readable one-line summary.
    pub summary: String,
    /// Individual incidents ordered by severity.
    pub incidents: Vec<IncidentDto>,
    /// Count of failed background jobs.
    pub failed_jobs: usize,
    /// Count of currently running background jobs.
    pub running_jobs: usize,
}

/// Request to trigger one safe self-healing action.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SelfHealRequest {
    /// Supported actions: `recover_stale_jobs`, `cancel_job`, `test_notification`, `test_llm`.
    pub action: String,
    /// Optional target ID (required for `cancel_job`).
    #[serde(default)]
    pub target_id: Option<String>,
}

/// Result of a self-healing action.
#[derive(Debug, Serialize, ToSchema)]
pub struct SelfHealResponse {
    /// Whether the action succeeded.
    pub ok: bool,
    /// Echoed action name.
    pub action: String,
    /// Plain-English result message.
    pub message: String,
}

/// Redacted integration and vault status overview (zero secret values exposed).
#[derive(Debug, Serialize, ToSchema)]
pub struct IntegrationsDto {
    /// Configured OpenBao address.
    pub openbao_addr: String,
    /// Whether OpenBao health check passed.
    pub openbao_healthy: bool,
    /// Whether startup OpenBao secret hydration is enabled.
    pub openbao_hydrate: bool,
    /// Configured LLM provider identifier.
    pub llm_provider: String,
    /// Configured LLM endpoint URL.
    pub llm_base_url: String,
    /// Configured LLM model name.
    pub llm_model: String,
    /// Whether `LLM_API_KEY` is configured (boolean only).
    pub llm_api_key_configured: bool,
    /// Configured LLM requests-per-minute limit.
    pub llm_rate_limit_rpm: u32,
    /// Whether `NOTIFY_NTFY_URL` is configured.
    pub notify_ntfy_configured: bool,
    /// Whether `NOTIFY_WEBHOOK_URL` is configured.
    pub notify_webhook_configured: bool,
    /// Whether `NOTIFY_WEBHOOK_SECRET` is configured.
    pub notify_webhook_secret_configured: bool,
    /// Configured local blob storage directory.
    pub storage_local_dir: String,
}

fn layer_filter(layers: &[String]) -> Option<BTreeSet<String>> {
    let cleaned: BTreeSet<String> = layers
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Discover and parse all personal-app blueprints under `specs/examples/`.
#[must_use]
pub fn discover_blueprints(workspace: &Path) -> Vec<BlueprintDto> {
    let dir = workspace.join("specs/examples");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut blueprints = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "yaml" && ext != "yml" {
            continue;
        }
        let Ok(yaml) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(spec) = parse_spec_yaml(&yaml) else {
            continue;
        };
        let slug = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&spec.entity)
            .to_string();
        let rel = format!("specs/examples/{slug}.{ext}");
        let title = spec
            .ui
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&spec.entity)
            .to_string();
        blueprints.push(BlueprintDto {
            slug,
            entity: spec.entity,
            title,
            description: spec.description,
            file_path: rel,
            field_count: spec.fields.len(),
            has_workflow: spec.workflow.is_some(),
            has_jobs: !spec.jobs.is_empty(),
            searchable: spec.searchable,
            embeddable: spec.embeddable,
            yaml,
        });
    }
    blueprints.sort_by(|a, b| a.slug.cmp(&b.slug));
    blueprints
}

/// Validate a YAML `FeatureSpec` and run a dry-run compilation preview.
#[must_use]
pub fn preview_spec_yaml(workspace: &Path, req: &SpecPreviewRequest) -> SpecPreviewResponse {
    let spec = match parse_spec_yaml(&req.yaml) {
        Ok(s) => s,
        Err(err) => {
            return SpecPreviewResponse {
                valid: false,
                entity: None,
                table: None,
                warnings: Vec::new(),
                planned_files: Vec::new(),
                errors: vec![err.to_string()],
            };
        }
    };
    let warnings = match validate_spec(&spec) {
        Ok(w) => w,
        Err(err) => {
            return SpecPreviewResponse {
                valid: false,
                entity: Some(spec.entity),
                table: spec.table,
                warnings: Vec::new(),
                planned_files: Vec::new(),
                errors: vec![err.to_string()],
            };
        }
    };
    let opts = GenerateOptions {
        dry_run: true,
        only: layer_filter(&req.layers),
    };
    match compile_entity_spec(workspace, &spec, &opts) {
        Ok(planned_files) => SpecPreviewResponse {
            valid: true,
            entity: Some(spec.entity),
            table: spec.table,
            warnings,
            planned_files,
            errors: Vec::new(),
        },
        Err(err) => SpecPreviewResponse {
            valid: false,
            entity: Some(spec.entity),
            table: spec.table,
            warnings,
            planned_files: Vec::new(),
            errors: vec![err.to_string()],
        },
    }
}

/// Validate and apply a `FeatureSpec` to the workspace when `allow_write` is enabled.
pub fn apply_spec_yaml(
    workspace: &Path,
    allow_write: bool,
    req: &SpecApplyRequest,
) -> AppResult<SpecApplyResponse> {
    if !allow_write {
        return Err(AppError::Forbidden(
            "FACTORY_ALLOW_WRITE=false; enable it in .env to apply specs from Factory Studio"
                .to_string(),
        ));
    }
    let spec = parse_spec_yaml(&req.yaml)
        .map_err(|e| AppError::Validation(format!("invalid yaml: {e}")))?;
    validate_spec(&spec).map_err(|e| AppError::Validation(format!("invalid spec: {e}")))?;

    let spec_path = if req.save_spec_file {
        let specs_dir = workspace.join("specs");
        fs::create_dir_all(&specs_dir)
            .map_err(|e| AppError::Internal(format!("create specs dir failed: {e}")))?;
        let filename = format!("{}.yaml", spec.entity);
        fs::write(specs_dir.join(&filename), &req.yaml)
            .map_err(|e| AppError::Internal(format!("write spec failed: {e}")))?;
        Some(format!("specs/{filename}"))
    } else {
        None
    };

    let opts = GenerateOptions {
        dry_run: false,
        only: layer_filter(&req.layers),
    };
    let written_files = compile_entity_spec(workspace, &spec, &opts)
        .map_err(|e| AppError::Internal(format!("compile spec failed: {e}")))?;

    Ok(SpecApplyResponse {
        applied: true,
        entity: spec.entity,
        spec_path,
        written_files,
        next_steps: vec![
            "cargo factory openapi-export && cargo factory codegen-ts".to_string(),
            "./scripts/policy-proxy.sh && cargo factory verify --json".to_string(),
        ],
    })
}

fn short_sha(raw: &str) -> String {
    raw.trim().chars().take(12).collect()
}

fn read_snapshot_tags(workspace: &Path) -> Vec<SnapshotTagDto> {
    let mut tags = std::collections::BTreeMap::<String, String>::new();
    let tags_dir = workspace.join(".git/refs/tags");
    if let Ok(entries) = fs::read_dir(tags_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("factory-snap-") {
                let commit = fs::read_to_string(entry.path())
                    .map(|s| short_sha(&s))
                    .unwrap_or_default();
                tags.insert(name, commit);
            }
        }
    }
    if let Ok(packed) = fs::read_to_string(workspace.join(".git/packed-refs")) {
        for line in packed.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('^') {
                continue;
            }
            if let Some((sha, reference)) = trimmed.split_once(' ')
                && let Some(tag) = reference.strip_prefix("refs/tags/")
                && tag.starts_with("factory-snap-")
            {
                tags.entry(tag.to_string())
                    .or_insert_with(|| short_sha(sha));
            }
        }
    }
    let mut out: Vec<SnapshotTagDto> = tags
        .into_iter()
        .map(|(tag, commit)| SnapshotTagDto { tag, commit })
        .collect();
    out.reverse();
    out
}

fn read_backups(workspace: &Path) -> Vec<BackupArchiveDto> {
    let dir = workspace.join("backups");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("backup_") || !(name.ends_with(".tar.gz") || name.ends_with(".enc")) {
            continue;
        }
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let checksum_path = dir.join(format!("{name}.sha256"));
        out.push(BackupArchiveDto {
            encrypted: name.ends_with(".enc"),
            has_checksum: checksum_path.exists(),
            filename: name,
            size_bytes,
        });
    }
    out.sort_by(|a, b| b.filename.cmp(&a.filename));
    out
}

#[derive(Deserialize)]
struct RawTxRecord {
    name: String,
    branch: String,
    worktree_path: String,
    created_at: String,
}

fn read_worktree_txs(workspace: &Path) -> Vec<WorktreeTxDto> {
    let dir = workspace.join(".factory-tx");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(rec) = serde_json::from_str::<RawTxRecord>(&raw) else {
            continue;
        };
        let worktree_exists = workspace.join(&rec.worktree_path).exists();
        out.push(WorktreeTxDto {
            name: rec.name,
            branch: rec.branch,
            worktree_path: rec.worktree_path,
            created_at: rec.created_at,
            worktree_exists,
        });
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

/// Scan `.git`, `backups/`, and `.factory-tx/` using pure Rust filesystem reads.
#[must_use]
pub fn scan_timemachine(workspace: &Path) -> TimeMachineDto {
    TimeMachineDto {
        snapshot_tags: read_snapshot_tags(workspace),
        backups: read_backups(workspace),
        transactions: read_worktree_txs(workspace),
    }
}

/// Translate dependency probes and background jobs into plain-English incidents.
#[must_use]
pub fn translate_incidents(deps: &[DependencyStatus], jobs: &[JobRecord]) -> IncidentsResponse {
    let mut incidents = Vec::new();
    for dep in deps.iter().filter(|d| !d.ok) {
        let detail = dep.detail.as_deref().unwrap_or("unreachable");
        incidents.push(IncidentDto {
            component: dep.name.clone(),
            severity: "critical".to_string(),
            title: format!("{} is unavailable", dep.name),
            plain_explanation: format!(
                "The {} dependency failed its health check ({detail}). Dependent actions may pause until it recovers.",
                dep.name
            ),
            suggested_action: None,
            target_id: None,
        });
    }

    let failed_jobs = jobs
        .iter()
        .filter(|j| j.status == JobStatus::Failed)
        .count();
    let running_jobs = jobs
        .iter()
        .filter(|j| j.status == JobStatus::Running)
        .count();

    for job in jobs.iter().filter(|j| j.status == JobStatus::Failed) {
        let reason = job.last_error.as_deref().unwrap_or("unknown error");
        incidents.push(IncidentDto {
            component: job.kind.clone(),
            severity: "warning".to_string(),
            title: format!("Background job '{}' failed", job.name),
            plain_explanation: format!(
                "Last run failed after {}/{} attempts: {reason}.",
                job.attempts, job.max_attempts
            ),
            suggested_action: Some("recover_stale_jobs".to_string()),
            target_id: Some(job.id.to_string()),
        });
    }

    let healthy = incidents.is_empty();
    let summary = if healthy {
        "All core dependencies and background jobs look healthy.".to_string()
    } else {
        format!(
            "{} item(s) need attention ({failed_jobs} failed job(s), {running_jobs} running).",
            incidents.len()
        )
    };

    IncidentsResponse {
        healthy,
        summary,
        incidents,
        failed_jobs,
        running_jobs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_jobs::JobSchedule;
    use chrono::Utc;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
            .to_path_buf()
    }

    #[test]
    fn discover_blueprints_loads_repo_examples() {
        let bps = discover_blueprints(&repo_root());
        let entities: Vec<&str> = bps.iter().map(|b| b.entity.as_str()).collect();
        assert!(entities.contains(&"expense"));
        assert!(entities.contains(&"note"));
        assert!(entities.contains(&"habit"));
        assert!(entities.contains(&"inventory_item"));
    }

    #[test]
    fn preview_spec_validates_good_and_bad_yaml() {
        let root = repo_root();
        let good_yaml = fs::read_to_string(root.join("specs/examples/expense.yaml"))
            .expect("read expense.yaml");
        let good = preview_spec_yaml(
            &root,
            &SpecPreviewRequest {
                yaml: good_yaml,
                layers: Vec::new(),
            },
        );
        assert!(good.valid);
        assert_eq!(good.entity.as_deref(), Some("expense"));
        assert!(!good.planned_files.is_empty());

        let bad = preview_spec_yaml(
            &root,
            &SpecPreviewRequest {
                yaml: "version: 99\nentity: Bad-Name\nfields: []\n".to_string(),
                layers: Vec::new(),
            },
        );
        assert!(!bad.valid);
        assert!(!bad.errors.is_empty());
    }

    #[test]
    fn apply_spec_rejects_when_write_disabled() {
        let root = repo_root();
        let yaml = fs::read_to_string(root.join("specs/examples/note.yaml")).expect("read note");
        let err = apply_spec_yaml(
            &root,
            false,
            &SpecApplyRequest {
                yaml,
                save_spec_file: false,
                layers: Vec::new(),
            },
        )
        .expect_err("write must be blocked");
        assert!(matches!(err, AppError::Forbidden(_)));
    }

    #[test]
    fn scan_timemachine_reads_tags_backups_and_tx() {
        let tmp = std::env::temp_dir().join(format!("studio-tm-test-{}", Uuid::new_v4()));
        fs::create_dir_all(tmp.join(".git/refs/tags")).expect("tags dir");
        fs::create_dir_all(tmp.join("backups")).expect("backups dir");
        fs::create_dir_all(tmp.join(".factory-tx")).expect("tx dir");
        fs::write(
            tmp.join(".git/refs/tags/factory-snap-001"),
            "abcdef1234567890\n",
        )
        .expect("tag");
        fs::write(
            tmp.join("backups/backup_20261225T000000Z.tar.gz.enc"),
            b"enc",
        )
        .expect("backup");
        fs::write(
            tmp.join("backups/backup_20261225T000000Z.tar.gz.enc.sha256"),
            b"sum",
        )
        .expect("sha");
        fs::write(
            tmp.join(".factory-tx/feat.json"),
            r#"{"name":"feat","branch":"tx/feat","worktree_path":".factory-tx/feat","created_at":"2026-12-25T00:00:00Z"}"#,
        )
        .expect("tx");

        let tm = scan_timemachine(&tmp);
        assert_eq!(tm.snapshot_tags.len(), 1);
        assert_eq!(tm.snapshot_tags[0].commit, "abcdef123456");
        assert_eq!(tm.backups.len(), 1);
        assert!(tm.backups[0].encrypted);
        assert!(tm.backups[0].has_checksum);
        assert_eq!(tm.transactions.len(), 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn translate_incidents_reports_degraded_deps_and_failed_jobs() {
        let deps = vec![DependencyStatus {
            name: "redis".to_string(),
            ok: false,
            detail: Some("connection refused".to_string()),
        }];
        let jobs = vec![JobRecord {
            id: Uuid::new_v4(),
            name: "nightly-rollup".to_string(),
            kind: "expense.rollup".to_string(),
            status: JobStatus::Failed,
            schedule: JobSchedule::Once,
            payload: serde_json::json!({}),
            progress_pct: 50,
            progress_message: "failed".to_string(),
            attempts: 3,
            max_attempts: 3,
            cancel_requested: false,
            last_error: Some("timeout".to_string()),
            next_run_at: None,
            last_run_at: Some(Utc::now()),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }];
        let report = translate_incidents(&deps, &jobs);
        assert!(!report.healthy);
        assert_eq!(report.failed_jobs, 1);
        assert_eq!(report.incidents.len(), 2);
    }

    #[test]
    fn extract_yaml_block_strips_fences() {
        let wrapped = "```yaml\nversion: 1\nentity: demo\n```\n";
        assert_eq!(extract_yaml_block(wrapped), "version: 1\nentity: demo");
        assert_eq!(extract_yaml_block("version: 1"), "version: 1");
    }

    #[test]
    fn draft_spec_deterministic_produces_valid_specs() {
        for prompt in [
            "Track recurring subscriptions with amount cents, renewal date, active flag, and nightly reminder",
            "Personal recipe book with searchable notes and semantic vector similarity",
            "Daily workout log with timestamp, price, and summary",
        ] {
            let yaml = draft_spec_deterministic(prompt);
            let parsed = parse_spec_yaml(&yaml);
            assert!(
                parsed.is_ok(),
                "draft failed to parse for '{prompt}': {:?}\n{yaml}",
                parsed.err()
            );
            if let Ok(spec) = parsed {
                let validated = validate_spec(&spec);
                assert!(
                    validated.is_ok(),
                    "draft failed validation for '{prompt}': {:?}\n{yaml}",
                    validated.err()
                );
            }
        }
    }
}
