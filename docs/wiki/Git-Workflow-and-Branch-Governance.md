# Git Workflow & Branch Governance

`main` is strictly protected by GitHub Rulesets with **zero admin bypass** (`bypass_actors: []`), linear history, squash-only merges, and immutable `refs/tags/v*` release tags.

## Worktree PR Lifecycle

```mermaid
flowchart LR
  Main["origin/main (protected)"] -->|"cargo factory tx begin <slug> --from-origin"| WT[".factory-tx/<slug> (tx/<slug>)"]
  WT --> Verify["policy-proxy.sh + cargo factory verify"]
  Verify -->|"Pass"| PR["cargo factory tx pr <slug> --title '...' --auto-merge"]
  PR --> Checks["CI Gate + Security + PR Hygiene"]
  Checks --> Merge["Squash Merge (auto-delete branch)"]
  Merge --> Main
  Main -->|"cargo factory tx gc"| Clean["Prune merged worktrees"]
```

## Enforcement Layers

- **GitHub Rulesets (`infra/github/*.json`, applied via `./scripts/apply-branch-protection.sh`):**
  - `main-strict-pr-only`: zero bypass, deletion & force-push blocked, linear history, squash-only PRs, required checks: **`CI Gate`**, **`Dependency, Secret & Posture Audit`**, **`PR Hygiene & Guardrail Check`**.
  - `immutable-release-tags`: zero bypass, blocks deletion and updates on `refs/tags/v*`.
- **Local Git Hooks (`make install-hooks`):**
  - `.githooks/pre-commit` blocks direct commits on `main`, blocks `.env`/private keys, and enforces `check-docs-freshness.sh --staged`, `check-docs.sh`, and `policy-proxy.sh`.
  - `.githooks/pre-push` blocks pushes to `refs/heads/main`, enforces branch prefixes, and runs `policy-proxy.sh`.
- **Auto-Merge Policy (`infra/github/automerge-policy.json`, `.github/workflows/pr-automerge.yml`):** Owner non-draft PRs labeled `auto-merge` (and non-major `dependabot[bot]` PRs) automatically enable squash auto-merge with branch deletion; fork PRs, drafts, and `do-not-merge`/`hold`/`wip` labels block it immediately.
- **Portable Repo-as-Code (`infra/github/{repo-settings,labels,automerge-policy,main-ruleset,tag-ruleset}.json`):** Run `make bootstrap-github` (`./scripts/bootstrap-github-repo.sh`) on any fork or template repo to carry forward identical settings, labels, security posture, and rulesets.
- **Protected Guardrail Files:** `deny.toml`, `scripts/check-architecture.sh`, `scripts/policy-proxy.sh`, `.githooks/*`, `crates/arch-tests/src/lib.rs`, `.github/workflows/*`, and `infra/github/*` require `dependabot[bot]`, the `allow-guardrail-change` label, or repo owner `Guardrail-Change: <reason>` in the PR body.
