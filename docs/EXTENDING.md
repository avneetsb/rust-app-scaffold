# Extending the Platform

Every subsystem exposes a hexagonal trait port in `crates/*` so you can swap or add implementations without touching business logic.

## Extension Points

- **New ML Model:** Implement `app_ml::Embedder` and register it in `ModelRegistry`. Enable `--features burn` for pure-Rust tensor models.
- **New Cache Backend:** Implement `app_cache::CacheStore`.
- **New Secret Backend:** Implement `app_secrets::SecretProvider`.
- **New Storage Backend (e.g. S3/RustFS):** Implement `app_storage::BlobStore`.
- **New Notification Channel:** Implement `app_notify::Notifier`.
- **New Background Job:** Run `cargo factory scaffold-job <name>`, implement `app_jobs::JobHandler`, and register it in `JobRegistry`.
- **New Database Entity:** Run `cargo factory scaffold-entity <name>`, register the migration in `app-migrations`, and expose repository methods in `app-db`.
- **New Event Consumer:** Add a subject in `app_events::subjects`, ensure a durable pull consumer via `JetStreamPublisher::ensure_pull_consumer`, route malformed payloads to `subjects::dead_letter`, and persist via `WritePool`.
- **New Microservice:** Add a crate under `services/<name>` (`publish = false`), depend only on `crates/*`, wrap routes with `observe_router` + `require_auth` + `shutdown_signal`, add a hardened Compose service on `internal`, and register it in `Caddyfile` and `prometheus.yml`.
