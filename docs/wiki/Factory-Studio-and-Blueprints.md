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

- **Plain-English AI Spec Drafter (`POST /api/v1/studio/specs/draft`):** Describe a personal tool in plain English (e.g. *"Track recurring subscriptions with amount cents, renewal date, active flag, and nightly reminder"*). Uses `app-llm` when configured, strips markdown fences, validates against `specs/schema.json`, and falls back seamlessly to a deterministic pure-Rust drafter if offline or invalid.
- **Blueprint Gallery (`GET /api/v1/studio/blueprints`):** Ready-to-compile starter blueprints under `specs/examples/` (`expense`, `note`, `habit`, `inventory_item`).
- **Time Machine (`GET /api/v1/studio/timemachine`):** Inspects `factory-snap-*` Git tags, encrypted backup archives with `.sha256` checksums, and open `.factory-tx/` worktrees.
- **Plain-English Health & Self-Heal (`GET /health/incidents`, `POST /self-heal`):** Translates degraded dependencies and failed jobs into plain English and offers safe one-click recovery actions (`recover_stale_jobs`, `cancel_job`, `test_notification`, `test_llm`).
- **Production Safety:** `factory-control` explicitly refuses to boot when `APP_ENV=production`, binds strictly to `127.0.0.1:3099`, never mounts `docker.sock`, and is excluded from `compose.prod.yaml` & `Caddyfile.prod` (enforced by `crates/arch-tests`).
