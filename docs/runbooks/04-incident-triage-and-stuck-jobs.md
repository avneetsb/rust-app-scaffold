# 04 — Incident Triage & Stuck Jobs

Diagnose issues in plain English first — without diving into raw stack traces — then use targeted CLI checks if needed.

## 1. Zero-CLI Triage (Factory Studio UI)

In development (`make up-studio`, `http://127.0.0.1:8080/` → **Factory Studio** tab):
- Check the **Plain-English Doctor Checklist** for `.env` sync, OpenBao health, DB/Redis/NATS status, and pending migrations.
- Check the **Incidents** panel for failed jobs, stuck running jobs (`> 10m`), or unhealthy integrations.
- Use one-click **Retry Job** or **Recover Stale Jobs** to clear transient failures immediately.

## 2. Operational Alert Reference

Defined in `infra/observability/prometheus/alerts.yml` (activated via `make up-obs`):

| Alert | Severity | Likely Cause & First Action |
|-------|----------|-----------------------------|
| `ServiceDown` | critical | Container exited or healthcheck failing — check `docker compose ps` and `logs --tail=80 <svc>` |
| `HighHttpErrorRate` | warning | 5xx rate > 5% — check `api-gateway` logs for upstream/DB errors |
| `HighHttpLatencyP95` | warning | p95 > 500ms — check PG pool saturation, slow queries, or downstream LLM latency |
| `BackgroundJobFailures` | warning | `jobs_failed_total` increased — inspect **Jobs** tab run history or retry in Studio |
| `EventWorkerDlqSpike` | warning | Malformed or poison-pill NATS message moved to `dlq.*` — inspect payload in worker logs |
| `WritePoolDroppedEvents` | critical | `WritePool` failed DB flush — verify PostgreSQL health and free disk space |
| `AsyncPoolExhausted` | warning | Concurrency permits hit `0` — look for hung external calls or slow jobs |

## 3. Zero-SPOF Alerting Verification

Set `ALERTMANAGER_FALLBACK_WEBHOOK_URL` in `.env` (for example an `https://ntfy.sh/...` topic allowed by `infra/egress/envoy.yaml`). Even if `api-gateway` is completely offline, Alertmanager delivers critical alerts directly through `EGRESS_PROXY_URL` (`http://egress:3128`).

## 4. CLI Diagnostics

```bash
cargo factory doctor
docker compose ps
docker compose logs --tail=100 api-gateway event-worker
curl -fsS http://127.0.0.1:8080/readyz
```

See also [Observability](../OBSERVABILITY.md) and [Jobs & Scheduler](../JOBS_AND_SCHEDULER.md).
