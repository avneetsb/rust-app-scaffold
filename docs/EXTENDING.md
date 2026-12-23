# Extending the Platform

- **New ML Model:** Implement `app_ml::Embedder` and register it in `ModelRegistry`. Enable `--features burn` for pure-Rust tensor models.
- **New Cache Backend:** Implement `app_cache::CacheStore`.
- **New Secret Backend:** Implement `app_secrets::SecretProvider`.
- **New Event Consumer:** Add a subject in `app_events::subjects`, ensure consumer via `JetStreamPublisher::ensure_pull_consumer`, and wire a bounded `WritePool`.
- **New Microservice:** Add a crate under `services/<name>`, depend only on `crates/*`, add a Compose service on `internal`, and add a Caddy route if externally exposed.
