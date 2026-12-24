# Glossary

Key platform terms referenced across documentation, code, and agent rules.

## Platform Terms

- **`app-auth`:** Zero-container single-owner authentication crate (`Argon2id` + HMAC cookie/API key) enforced on all `/api/*` routes.
- **`app-jobs`:** Hexagonal background and scheduled (interval/cron) job engine backed by PostgreSQL with stale-lock recovery.
- **`app-pools`:** Centralized connection-pooling crate owning DB, Redis/Valkey, HTTP (`no_proxy`), NATS, async semaphore, and batched `WritePool`.
- **`app-storage`:** Hexagonal blob storage crate defaulting to `LocalFsBlobStore` on the `blobs_data` Docker volume.
- **Bead (`bd`):** Durable graph-backed project task, dependency, decision, and log tracker.
- **`cargo factory` (`xtask`):** Deterministic CLI handling `context`, `env-sync`, `openapi-export`, `codegen-ts`, `scaffold-*`, `verify`, and `doctor`.
- **CodeGraph:** Local AST-based code intelligence and knowledge graph (`@colbymchenry/codegraph`).
- **DLQ (`dlq.*`):** Dead-letter JetStream subject receiving malformed or unprocessable event payloads from `event-worker`.
- **Egress Proxy:** Envoy 1.40 forward proxy controlling outbound HTTP(S) from the isolated `internal: true` network.
- **Ingress Proxy:** Caddy 2 reverse proxy terminating external HTTP/HTTPS traffic.
- **JetStream:** NATS persistence/streaming engine providing durable queues and at-least-once delivery.
- **OpenBao:** MPL-2.0 open-source Vault-compatible dedicated secret manager.
- **Valkey:** BSD-3-Clause open-source drop-in replacement implementing the Redis RESP3 protocol.
