# ADR-0003: OpenBao Dedicated Secret Manager

- **Status:** Accepted
- **Date:** 2026-12-23

## Decision
Use **OpenBao** (MPL-2.0, Linux Foundation fork of Vault prior to BSL) as the dedicated containerized secret manager accessed exclusively through `crates/app-secrets` using `HttpClientPool` and `SecretString`.

## Consequences
No BSL/paid licensing; secrets are redacted in logs and cached with bounded TTL.
