## Summary
<!-- What changed and why? Link the Bead ID and RFC/ADR if applicable. -->

## Linked Artifacts
- Bead ID: `ras-...`
- Lifecycle Stage Reached: `validate`
- RFC / ADR / SPEC: `N/A` or link

## Anti-Redundancy & Quality Checklist
- [ ] Queried CodeGraph before implementing to verify reuse / avoid duplication
- [ ] Shared helpers placed in `crates/*` (no cross-service imports)
- [ ] All external clients/pools use `crates/app-pools`
- [ ] Schema changes use `crates/app-migrations` and `crates/app-db`
- [ ] HTTP endpoints remain OpenAPI 3.1 compliant (`utoipa`)
- [ ] Edge cases, graceful errors, async logging, performance, and accuracy reviewed
- [ ] `./scripts/check-all.sh` passes locally/in container
- [ ] Required documentation/ADR/CHANGELOG updated
- [ ] Only free open-source dependencies introduced (`cargo deny` clean)
