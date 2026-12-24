# Git Workflow

Clean branch hygiene prevents drifting contracts, leaked secrets, and untracked build artifacts.

## Rules

- **Branches:** Short-lived feature branches (`feat/<bead>-slug`, `fix/<bead>-slug`, `chore/<bead>-slug`).
- **Commits:** Conventional Commits (`feat(api): ...`, `fix(pools): ...`, `docs: ...`).
- **Ignored Local State:** Never commit `.env`, `.unipi/`, `ui/tsconfig.tsbuildinfo`, `backups/`, `.snapshots/`, or `.context/`.
- **Pre-merge:** All CI checks pass (`checks`, `ui-build`, `docker-build`), OpenAPI snapshots match (`contracts/openapi/`), PR template completed, linked Bead updated.
- **No Unapproved Commits/Pushes:** Agents never commit or push unless explicitly authorized by the user or workflow profile.
