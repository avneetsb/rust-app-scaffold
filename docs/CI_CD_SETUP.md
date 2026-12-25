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

- **`ci.yml`:** Runs three parallel jobs (`checks`, `lint-infra` with `shellcheck` incl. `evals/run-eval.sh`, `yamllint` incl. `compose.test.yaml`, `hadolint`, and `ui-build`), followed by the 5-service `docker-build` matrix (`api-gateway`, `event-worker`, `ml-service`, `migrator`, `scaffold-demo`). `checks` includes `check-docs-freshness.sh`, `cargo check --workspace --benches`, `cargo factory env-sync --check`, OpenAPI drift, a `remove-demo.sh --apply` smoke check, and `cargo-deny`.
- **`security.yml`:** Runs on push/PR/weekly schedule — `cargo-deny` (`all-features`), `cargo check --workspace --all-features --locked`, UI `npm audit --omit=dev --audit-level=high`, secret scan, and Compose security posture checks.
- **`wiki-sync.yml`:** Publishes `docs/wiki/*.md` (excluding `README.md`) to the remote GitHub Wiki on pushes to `main` touching `docs/wiki/**`.
- **`release.yml`:** Triggered on `v*` tags; executes full validation and release build.
- **`.github/dependabot.yml` & `.github/CODEOWNERS`:** Grouped weekly dependency updates across Cargo, npm, Docker, and GitHub Actions plus default ownership.

## Local Parity

```bash
make install-hooks                              # Enable .githooks/pre-commit (docs freshness + secret guard)
make check                                      # All Rust/arch/docs/freshness/lifecycle/deny gates
make contracts                                  # Regenerate OpenAPI JSON + TS types
docker compose -f compose.yaml -f compose.dev.yaml -f compose.tools.yaml -f compose.llm.yaml config --quiet
```
