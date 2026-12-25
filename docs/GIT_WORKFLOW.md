# Git Workflow & Branch Governance

`main` is strictly protected by GitHub Rulesets with **zero admin bypass** (`bypass_actors: []`), linear history, squash-only merges, and immutable `refs/tags/v*` release tags. All changes — including hotfixes and autonomous agent edits — flow through short-lived branches or isolated Git worktrees and pull requests.

## Branch & PR Flow

```mermaid
flowchart LR
  Main["origin/main (protected, PR-only)"] -->|"cargo factory tx begin <slug> --from-origin"| WT[".factory-tx/<slug> (branch: tx/<slug>)"]
  WT -->|"Edit & local checks"| Verify["policy-proxy + cargo factory verify"]
  Verify -->|"Fail"| Fix["Fix or cargo factory tx abort <slug>"]
  Verify -->|"Pass"| Push["git push origin tx/<slug> (pre-push hook)"]
  Push -->|"cargo factory tx pr <slug> --title '...'"| PR["GitHub PR -> main"]
  PR -->|"CI Gate + Security + PR Hygiene"| Merge["Squash Merge (auto-delete branch)"]
  Merge --> Main
  Main -->|"cargo factory tx gc"| Clean["Prune merged worktrees"]
  Main -->|"cut-release.sh + tag vX.Y.Z"| Tag["Immutable Release Tag -> GHCR"]
```

## Worktree Transaction Workflow (`cargo factory tx`)

Use isolated worktrees so autonomous agents and parallel tasks never dirty your primary checkout:

```bash
# 1. Start an isolated worktree branched from latest origin/main
cargo factory tx begin my-feature --from-origin

# 2. Check active worktrees and dirty file counts
cargo factory tx status

# 3. Rebase onto latest origin/main if main moved forward
cargo factory tx sync my-feature

# 4. Run policy-proxy + fast verification, commit, push, and open/update PR
cargo factory tx pr my-feature --title "feat(api): add widget endpoint" --auto-merge

# 5. Clean up merged, closed, or orphaned worktrees
cargo factory tx gc
```

- Direct `cargo factory tx commit <slug>` into `main` is refused unless `--allow-local-main` is explicitly passed (intended only for scratch repos).
- Use `cargo factory tx abort <slug>` to discard a failing experiment without touching `main`.

## Local Git Hooks (`make install-hooks`)

Run `make install-hooks` once after cloning to set `core.hooksPath = .githooks`:

- **`.githooks/pre-commit`:**
  - Blocks direct commits on `main` unless `ALLOW_MAIN_COMMIT=1` is set explicitly.
  - Blocks staging `.env`, `.env.local`, `*.pem`, `*.key`, `id_rsa`, or `id_ed25519`.
  - Runs `./scripts/check-docs-freshness.sh --staged`, `./scripts/check-docs.sh`, and `./scripts/policy-proxy.sh`.
- **`.githooks/pre-push`:**
  - Rejects any push targeting `refs/heads/main`.
  - Allows immutable `refs/tags/v*` pushes and remote branch deletions.
  - Enforces allowed branch prefixes (`feat/`, `fix/`, `chore/`, `docs/`, `refactor/`, `perf/`, `test/`, `ci/`, `build/`, `tx/`, `release/`, `dependabot/`) unless `ALLOW_CUSTOM_BRANCH=1`.
  - Runs `./scripts/policy-proxy.sh` before sending commits.

## Protected Guardrail Paths

The following paths are protected locally by `scripts/policy-proxy.sh` (`POLICY_ALLOW_PROTECTED=1`) and in CI by `.github/workflows/pr-hygiene.yml`:

- `deny.toml`
- `scripts/check-architecture.sh`
- `scripts/policy-proxy.sh`
- `.githooks/*`
- `crates/arch-tests/src/lib.rs`
- `.github/workflows/*`
- `infra/github/*`

In pull requests, modifying these paths requires either:
1. Automated `dependabot[bot]` authorship,
2. The `allow-guardrail-change` PR label, or
3. The repository owner including `Guardrail-Change: <reason>` in the PR body.

## PR Auto-Merge Policy (`infra/github/automerge-policy.json`)

Auto-merge is enforced automatically by `.github/workflows/pr-automerge.yml`:

- **Eligible:** Owner-authored non-draft PRs carrying the **`auto-merge`** label, or non-major `dependabot[bot]` PRs (with any protected guardrail edits properly authorized).
- **Blocked:** Fork PRs, draft PRs, or any PR carrying `do-not-merge`, `hold`, or `wip` immediately disables auto-merge.
- **Merge Method:** Always **squash** with automatic branch deletion once `CI Gate`, `Dependency, Secret & Posture Audit`, and `PR Hygiene & Guardrail Check` all pass.

## Portable GitHub Settings (Forks & Template Repos)

All GitHub settings live declaratively under `infra/github/`:

- `repo-settings.json` — description, dynamic Wiki homepage, topics, `is_template: true`, Discussions, squash-only merge settings, security alerts, Actions permissions
- `labels.json` — full label taxonomy (incl. `auto-merge`, `do-not-merge`, `hold`, `wip`, `allow-guardrail-change`, `breaking-change`)
- `automerge-policy.json` — declarative auto-merge policy
- `main-ruleset.json` & `tag-ruleset.json` — zero-bypass strict rulesets

Apply everything to any fork or template-derived repo in one command:

```bash
# Preview merge settings, labels, topics, security & rulesets without mutating GitHub
./scripts/bootstrap-github-repo.sh --dry-run

# Apply live settings (also runnable via `make bootstrap-github`)
./scripts/bootstrap-github-repo.sh
```

`.github/workflows/repo-bootstrap.yml` keeps labels synced automatically and applies full settings when `REPO_ADMIN_TOKEN` is configured.

## GitHub Rulesets

Rulesets are stored declaratively in the repository and applied idempotently via `./scripts/apply-branch-protection.sh`:

- **`infra/github/main-ruleset.json` (`main-strict-pr-only`):** `target: branch`, `enforcement: active`, `bypass_actors: []`, blocks deletion/non-fast-forward, requires linear history, squash-only PR merges with resolved review threads, and strict status checks:
  - `CI Gate`
  - `Dependency, Secret & Posture Audit`
  - `PR Hygiene & Guardrail Check`
- **`infra/github/tag-ruleset.json` (`immutable-release-tags`):** `target: tag`, `enforcement: active`, `bypass_actors: []`, blocks deletion and updates on `refs/tags/v*`.

```bash
# Preview merge settings and ruleset changes without mutating GitHub
./scripts/apply-branch-protection.sh --dry-run

# Apply live rulesets and squash-only repository settings
./scripts/apply-branch-protection.sh
```

## Rules Summary

- **Branches:** Short-lived branches (`feat/<bead>-slug`, `fix/<bead>-slug`, `tx/<slug>`).
- **PR Titles & Commits:** Conventional Commits (`feat(api): ...`, `fix(pools): ...`, `docs: ...`).
- **Ignored Local State:** Never commit `.env`, `.unipi/`, `ui/tsconfig.tsbuildinfo`, `backups/`, `.snapshots/`, `.factory-tx/`, or `.context/`.
- **Pre-merge:** All required status checks pass, OpenAPI snapshots match (`contracts/openapi/`), PR template completed, linked Bead updated.
- **No Unapproved Commits/Pushes:** Agents never commit or push unless explicitly authorized by the user or workflow profile.
