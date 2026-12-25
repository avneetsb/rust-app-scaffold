## Summary
<!-- What changed and why? Use a Conventional Commit PR title (e.g. `feat(api): add widget endpoint`). -->

## Linked Artifacts
- Bead ID: `ras-...`
- Lifecycle Stage Reached: `validate`
- RFC / ADR / SPEC: `N/A` or link

## Auto-Merge & Guardrail Policy
- [ ] Ready for squash auto-merge (apply `auto-merge` label; add `do-not-merge` / `hold` / `wip` to block)
- [ ] If modifying protected guardrail paths (`deny.toml`, `scripts/check-architecture.sh`, `scripts/policy-proxy.sh`, `.githooks/*`, `crates/arch-tests/src/lib.rs`, `.github/workflows/*`, `infra/github/*`), include `Guardrail-Change: <reason>` below or apply the `allow-guardrail-change` label:
  <!-- Guardrail-Change: <reason> -->

## Anti-Redundancy & Quality Checklist
- [ ] Queried CodeGraph before implementing to verify reuse / avoid duplication
- [ ] Shared helpers placed in `crates/*` (no cross-service imports)
- [ ] All external clients/pools use `crates/app-pools`
- [ ] Schema changes use `crates/app-migrations` and `crates/app-db` (`cargo factory check-migrations` clean)
- [ ] HTTP endpoints remain OpenAPI 3.1 compliant (`utoipa`); `make contracts` run if routes changed
- [ ] Edge cases, graceful errors, async logging, performance, and accuracy reviewed
- [ ] `./scripts/check-all.sh` and `cargo factory verify --json` pass (11/11 checks)
- [ ] Required documentation/ADR/CHANGELOG/wiki updated in the same commit
- [ ] Only free open-source dependencies introduced (`cargo deny` clean)
