# Day-2 Solo Runbooks

Concise, copy-paste-ready runbooks in `docs/runbooks/` designed so a **single operator** can back up, rotate secrets, upgrade safely, triage alerts, ship features with local/cloud LLMs, and host multiple personal apps cleanly.

## Runbook Directory

| Runbook | Purpose | Key Command |
|---------|---------|-------------|
| [01 — Backup & Disaster Recovery](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/runbooks/01-backup-and-disaster-recovery.md) | Encrypted backups, retention pruning, `rclone`, restore drills, OpenBao Raft snapshot | `make backup` / `make restore-drill` |
| [02 — Secret Rotation & OpenBao Unseal](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/runbooks/02-secret-rotation-and-openbao-unseal.md) | Prod OpenBao Raft+TLS init/unseal, CA rotation, Argon2id & `AUTH_SESSION_VERSION` | `./scripts/init-openbao-prod.sh --init` / `--unseal` |
| [03 — Zero-Downtime Upgrade & Rollback](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/runbooks/03-zero-downtime-upgrade-and-rollback.md) | Migration checks, signed multi-arch GHCR pulls, Cosign/SLSA verify, `:rollback` | `./scripts/deploy-solo.sh --prod --pull --version vX.Y.Z` |
| [04 — Incident Triage & Stuck Jobs](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/runbooks/04-incident-triage-and-stuck-jobs.md) | Zero-CLI Studio Doctor, stuck-job recovery, 5 operational alerts, zero-SPOF fallback | `cargo factory doctor` |
| [05 — Adding a Feature with Local LLMs](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/runbooks/05-adding-a-feature-with-local-llms.md) | Visual Field Builder, Ollama `qwen3:30b-a3b`, `agent-loop.sh --sandbox --tx`, 22-tool MCP v3, evals | `./scripts/agent-loop.sh --open-pr` |
| [06 — Multi-App Host & Remote Access](https://github.com/avneetsb/rust-app-scaffold/blob/main/docs/runbooks/06-multi-app-host-and-remote-access.md) | Isolated app clones, port allocation, Tailscale HTTPS vs Let's Encrypt, PG pool budget | `./scripts/new-app-instance.sh --strip-demo` |

## Day-2 Decision Flow

```mermaid
flowchart LR
  Need["Day-2 Task"] --> Backup["01 Backup / DR"]
  Need --> Secrets["02 Rotate / Unseal"]
  Need --> Upgrade["03 Upgrade / Rollback"]
  Need --> Triage["04 Triage / Jobs"]
  Need --> Build["05 Local LLM Feature"]
  Need --> Multi["06 Multi-App / TLS"]
```
