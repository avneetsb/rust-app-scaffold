# CI/CD Setup

GitHub Actions workflows live in `.github/workflows/` and mirror every local quality gate run via `make check`.

## CI Pipeline Topology

```mermaid
flowchart LR
  Push["Push / Pull Request"] --> Checks["Job: checks"]
  Push --> UI["Job: ui-build"]
  subgraph CheckSteps["checks (Rust + Policy)"]
    Arch["check-architecture.sh"]
    Docs["check-docs.sh (Links + Mermaid)"]
    Life["check-lifecycle.sh"]
    Fmt["cargo fmt --check"]
    Clippy["cargo clippy -D warnings"]
    Test["cargo test --workspace (incl. arch-tests)"]
    Deny["cargo deny (OSS + advisories)"]
    OAPI["openapi-export + git diff --exit-code"]
  end
  subgraph UISteps["ui-build (Node 22 + Docker)"]
    Npm["npm ci"]
    TSC["typecheck + lint + build"]
    UIDock["docker build ./ui"]
  end
  Checks --> Matrix["Job: docker-build (Matrix: migrator, api-gateway, event-worker, ml-service, scaffold-demo)"]
  UI --> Matrix
```

## Workflows

- **`ci.yml`:** Runs architecture, docs (incl. Mermaid + relative link checks), lifecycle, `rustfmt`, `clippy -D warnings`, workspace tests (incl. `env_example_covers_all_app_config_fields`), `cargo-deny` OSS license/advisory audit, OpenAPI drift check (`contracts/openapi/`), UI typecheck/lint/build/image, and builds all 5 Rust microservice Docker images.
- **`release.yml`:** Triggered on `v*` tags; executes full validation and release build.

## Local Parity

```bash
make check                                      # All Rust/arch/docs/lifecycle/deny gates
make contracts                                  # Regenerate OpenAPI JSON + TS types
docker compose -f compose.yaml -f compose.dev.yaml -f compose.tools.yaml -f compose.llm.yaml config --quiet
```
