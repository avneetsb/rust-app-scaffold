# Micro-Card: Worktree & Strict PR Workflow (`cargo factory tx`)

`main` is strictly protected with zero bypass actors, squash-only merges, linear history, and 3 required checks: `CI Gate`, `Dependency, Secret & Posture Audit`, `PR Hygiene & Guardrail Check`.

1. **Start isolated worktree from latest `origin/main`:**
   ```bash
   cargo factory tx begin <slug> --from-origin
   ```
2. **Check edits and run compact verifier v4:**
   ```bash
   ./scripts/policy-proxy.sh --base origin/main
   cargo factory verify --fast --json --repair-hints
   ```
3. **Sync with latest `origin/main` if needed:**
   ```bash
   cargo factory tx sync <slug>
   ```
4. **Push branch and open/update PR (Conventional Commit title):**
   ```bash
   cargo factory tx pr <slug> --title "feat(scope): short summary" --auto-merge
   ```
5. **Protected guardrail paths** (`deny.toml`, `clippy.toml`, `rust-toolchain.toml`, `scripts/check-*.sh`, `scripts/policy-proxy.sh`, `.githooks/*`, `crates/arch-tests/*`, `crates/xtask/src/{verify,migrations_lint}.rs`, `.github/workflows/*`, `infra/github/*`):
   - Require `allow-guardrail-change` label or repo owner `Guardrail-Change: <reason>` in PR body.
6. **Clean up merged/closed worktrees:**
   ```bash
   cargo factory tx gc
   ```
