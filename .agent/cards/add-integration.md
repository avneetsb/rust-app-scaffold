# Micro-Card: Add Platform Integration (`app-llm`, `app-webhooks`, `app-io`, `app-audit`)

1. **Outbound LLM (`crates/app-llm`):**
   - Construct via `app_llm::build_llm_client(&config, http_pool.clone())?` (strictly uses `HttpClientPool`, `RateLimiter`, and `CircuitBreaker`).
   - Always support offline/test execution via `InMemoryLlmClient` and graceful fallback when provider is `memory` or unreachable.
2. **Signed Webhooks (`crates/app-webhooks`):**
   - Verify inbound payloads with `app_webhooks::verify_webhook_signature` (constant-time HMAC-SHA256) using dedicated `WEBHOOK_SIGNING_SECRET` (never fall back to `OWNER_API_KEY`).
   - Dispatch outbound webhooks with `PooledWebhookDispatcher` over `HttpClientPool`.
3. **Portable Data Bridge (`crates/app-io`):**
   - Export rows as RFC 4180 CSV, JSON, or NDJSON; always paginate DB queries (`<= 100` rows/page, bounded cap) and emit `Content-Disposition` + `X-Exported-Rows`.
4. **Immutable Audit & Trash Bin (`crates/app-audit`):**
   - Record mutations via `AuditStore` (`SeaOrmAuditStore` / `InMemoryAuditStore`); store soft-delete snapshots in `trash_bin` for 30-day restore before scheduled purge.
5. **Verify:** Run `cargo factory verify --fast --json --repair-hints`.
