# Declarative Full-Stack Spec Compiler

The **Spec Compiler** (`crates/xtask`: `spec.rs`, `anchors.rs`, `compiler.rs`) lets solo builders and small/low-cost coding agents turn a compact YAML/JSON file into a complete, hexagonal, OpenAPI 3.1 vertical slice with **zero boilerplate drift**.

## Architecture Flow

```mermaid
flowchart LR
  YAML["specs/&lt;entity&gt;.yaml"] --> Validate["cargo factory validate-spec"]
  Schema["specs/schema.json"] --> Validate
  Validate --> Compiler["cargo factory generate --apply"]
  Compiler --> Mig["app-migrations (m000N_*.rs)"]
  Compiler --> DB["app-db (gen_&lt;entity&gt;.rs + InMemory Fake)"]
  Compiler --> API["api-gateway (gen_&lt;entity&gt;.rs + OpenAPI 3.1)"]
  Compiler --> Job["app-jobs (job_&lt;name&gt;.rs)"]
  Compiler --> UI["ui/src/components/gen/&lt;Pascal&gt;View.tsx"]
  Mig --> Anchors["Idempotent FACTORY_ANCHOR Injection"]
  DB --> Anchors
  API --> Anchors
  Job --> Anchors
  UI --> Anchors
  Anchors --> Fill["Preserve FACTORY_FILL_BEGIN/END Slots"]
  Fill --> Contracts["make contracts (OpenAPI -&gt; TS)"]
  Contracts --> Verify["cargo factory verify --fast --json"]
```

## Schema Overview (`specs/schema.json`, `version: 1`)

| Field | Required | Description |
|-------|----------|-------------|
| `version` | Yes | Must be `1` |
| `entity` | Yes | Singular snake_case name (`^[a-z][a-z0-9_]*$`) |
| `table` | No | Optional plural PostgreSQL table override |
| `fields` | Yes | Typed fields (`string`, `text`, `i64`, `f64`, `bool`, `uuid`, `date`, `timestamp`, `json`, `enum`) with optional `references` FK (`table` or `table.column`) on `uuid` fields (`ON DELETE RESTRICT`/`SET NULL` + auto B-tree index) |
| `searchable` | No | Adds generated `tsvector` column + GIN index across `string`/`text` fields |
| `embeddable` | No | Adds `pgvector` `vector(16)` column + HNSW cosine index |
| `workflow` | No | Compiles `initial`, `states`, and `transitions` into a Rust typestate enum + `POST /api/v1/<table>/{id}/transition` |
| `api` | No | Controls `enabled`, `cached` (`get_or_load_json`), `publish_events` (JetStream), `notify_on_create` (`state.notifier.send`), and `routes` |
| `jobs` | No | Generates `JobHandler` stubs in `crates/app-jobs/src/job_<name>.rs` |
| `ui` | No | Controls `enabled`, `title`, `icon` (validated against the 10 supported Lucide icons incl. `FileText` and `Package`), displayed `columns`, KPI summary cards (`kpis`: `count`/`sum`/`avg`), and formula-safe client-side `csv_export` |

## Commands

```bash
# Validate all specs under specs/
cargo factory validate-spec --all --json

# Dry-run preview (default)
cargo factory generate --spec specs/examples/expense.yaml

# Apply across all layers (re-running is idempotent and preserves FACTORY_FILL blocks)
cargo factory generate --spec specs/examples/expense.yaml --apply

# Safely reverse a compiled spec (dry-run by default; removes generated files & anchor blocks)
cargo factory uncompile --spec specs/examples/expense.yaml
cargo factory uncompile --spec specs/examples/expense.yaml --apply

# Scaffold individual building blocks
cargo factory scaffold-service --name billing --port 3005 --route /billing --apply
cargo factory scaffold-adapter --port notify --name telegram --apply
cargo factory scaffold-ui-page --name analytics --title "Analytics" --apply

# Export OpenAPI 3.1 & regenerate TypeScript types
make contracts
```

## Idempotency & Safe Custom Code

- Shared files carry permanent `FACTORY_ANCHOR:<name>` comments enforced by `arch-tests::factory_anchors_exist_in_all_target_files`.
- Every injected block is wrapped in `FACTORY_GEN_BEGIN(<id>)` .. `FACTORY_GEN_END(<id>)` so re-running replaces in place with zero duplication.
- Custom logic placed inside `FACTORY_FILL_BEGIN(<slot>)` .. `FACTORY_FILL_END(<slot>)` is extracted and preserved verbatim across regenerations.

## Example Specs

- [specs/examples/expense.yaml](../specs/examples/expense.yaml) — Personal expense tracker with `enum`, `date`, `searchable: true`, typestate approval workflow, and monthly rollup cron job.
- [specs/examples/note.yaml](../specs/examples/note.yaml) — Knowledge-base note with `searchable: true` (`tsvector`) and `embeddable: true` (`pgvector`).
- [specs/examples/project_task.yaml](../specs/examples/project_task.yaml) — Spec Compiler v2 showcase with `references: items` foreign key, workflow, cron job, KPI summary cards (`count`/`sum`/`avg`), and formula-safe `csv_export: true`.
