# Solo Day-2 Operational Runbooks

Concise, copy-paste-ready runbooks for a **single operator** running the entire containerized stack autonomously.

## Operational Routing Flowchart

```mermaid
flowchart TD
  Start["Day-2 Task or Alert"] --> Backup{"Data safety / restore?"}
  Backup -- "Yes" --> R1["01 Backup & Disaster Recovery"]
  Backup -- "No" --> Sec{"Secrets, OpenBao or TLS?"}
  Sec -- "Yes" --> R2["02 Secret Rotation & OpenBao Unseal"]
  Sec -- "No" --> Up{"Upgrade, GHCR or rollback?"}
  Up -- "Yes" --> R3["03 Zero-Downtime Upgrade & Rollback"]
  Up -- "No" --> Inc{"Alert, error or stuck job?"}
  Inc -- "Yes" --> R4["04 Incident Triage & Stuck Jobs"]
  Inc -- "No" --> Feat{"Build feature with local/cloud LLM?"}
  Feat -- "Yes" --> R5["05 Adding a Feature with Local LLMs"]
  Feat -- "No" --> R6["06 Multi-App Host & Remote Access"]
```

## Runbook Index

| Runbook | When to Use |
|---------|-------------|
| [01 — Backup & Disaster Recovery](01-backup-and-disaster-recovery.md) | Daily/pre-upgrade backups, AES-256 encryption, `rclone` off-machine sync, restore drills, full DB + blob recovery |
| [02 — Secret Rotation & OpenBao Unseal](02-secret-rotation-and-openbao-unseal.md) | Prod OpenBao Raft+TLS init/unseal, internal CA rotation, Argon2id password/API key/session revocation |
| [03 — Zero-Downtime Upgrade & Rollback](03-zero-downtime-upgrade-and-rollback.md) | Migration checks, signed multi-arch GHCR pulls, Cosign/SLSA verification, `:rollback` & Git/DB undo |
| [04 — Incident Triage & Stuck Jobs](04-incident-triage-and-stuck-jobs.md) | Factory Studio Doctor & Incidents, stuck/failed jobs, DLQ spikes, zero-SPOF fallback alerting |
| [05 — Adding a Feature with Local LLMs](05-adding-a-feature-with-local-llms.md) | Visual Field Builder, `specs/*.yaml`, Ollama `qwen3:30b-a3b`, `agent-loop.sh` v3, 20-tool MCP v2, evals |
| [06 — Multi-App Host & Remote Access](06-multi-app-host-and-remote-access.md) | Cloning isolated personal apps, port allocation, Tailscale HTTPS vs Caddy Let's Encrypt, RAM/PG budgeting |

See also [Production Operations](../PRODUCTION_OPS.md) and [Troubleshooting](../TROUBLESHOOTING.md).
