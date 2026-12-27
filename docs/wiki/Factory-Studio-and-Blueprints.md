# Factory Studio & Blueprints

**Factory Studio** gives solo operators and non-technical builders a localhost-only control plane (`services/factory-control`, opt-in `--profile studio`) paired with the **Factory Studio** tab inside the UI console.

## How It Works

```mermaid
flowchart LR
  UI["UI Factory Studio Tab"] -->|"POST /studio-api/api/v1/studio/specs/draft"| FC["factory-control (127.0.0.1:3099)"]
  FC -->|"LLM_PROVIDER != memory"| LLM["app-llm (Ollama / OpenAI / Anthropic)"]
  FC -. "offline / invalid fallback" .-> Det["draft_spec_deterministic()"]
  LLM --> Val["xtask::spec::validate_spec"]
  Det --> Val
  Val --> Prev["POST /specs/preview (dry-run files)"]
  Prev -->|"FACTORY_ALLOW_WRITE=true"| Apply["POST /specs/apply (writes workspace)"]
```

## Key Capabilities

- **Plain-English Doctor & Visual Field Builder:** Zero-CLI checklist (`GET /api/v1/studio/doctor` checking `.env` key counts, DB/Redis/NATS/OpenBao health without exposing secrets) and a no-YAML Visual Field Builder supporting all 10 field types, nullable/indexed/unique/enum/workflow toggles, collapsible YAML, and confirmation dialogs displaying exact `CREATE`/`PATCH` `file_previews`.
- **Plain-English AI Spec Drafter (`POST /api/v1/studio/specs/draft`):** Describe a personal tool in plain English (e.g. *"Track recurring subscriptions with amount cents, renewal date, active flag, and nightly reminder"*). Uses `app-llm` when configured, strips markdown fences, validates against `specs/schema.json`, and falls back seamlessly to sanitized `draft_spec_deterministic()`.
- **Blueprint Gallery (`GET /api/v1/studio/blueprints`):** Ready-to-compile starter blueprints under `specs/examples/` (`expense`, `note`, `habit`, `inventory_item`).
- **Time Machine (`GET /api/v1/studio/timemachine`):** Inspects `factory-snap-*` Git tags (plus One-Click pure-Rust Snapshot creation via `create_snapshot`), encrypted backup archives with `.sha256` checksums, and open `.factory-tx/` worktrees.
- **Uncompile & Onboarding Checklist:** Dismissible 4-step Guided Solo Onboarding Checklist (`localStorage`), expandable `content_preview` `<details>` for existing files, and `POST /api/v1/studio/specs/uncompile` confirmation flow (`FACTORY_ALLOW_WRITE=true`).
- **Plain-English Health & Self-Heal (`GET /health/incidents`, `POST /self-heal`):** Translates degraded dependencies, failed jobs, and stuck running jobs (`> 10m`) into plain English with one-click recovery (`retry_job`, `recover_stale_jobs`, `cancel_job`, `test_notification`, `test_llm`).
- **Production Safety:** `factory-control` uses `hydrate_and_validate_config` + `require_auth_with_revocation`, runs `read_only: true` + `tmpfs: [/tmp]`, explicitly refuses `APP_ENV=production`, binds strictly to `127.0.0.1:3099`, never mounts `docker.sock`, and is excluded from `compose.prod.yaml` & `Caddyfile.prod` (enforced by `crates/arch-tests`).
