# Development Workflow

Open an interactive shell inside the containerized toolchain (`tools` service):

```bash
make shell
```

Inside the container you have `cargo`, `rustfmt`, `clippy`, `cargo-deny`, `codegraph`, `bd` (Beads), `python3`, `nodejs`/`npm`, `shellcheck`, `yamllint`, and `sqlfluff`.

## Everyday Commands

| Command | Action |
|---------|--------|
| `make up` / `make up-dev` | Start lean stack (or with localhost debug ports) |
| `make up-obs` / `make up-llm` | Add observability (`--profile obs`) or local Ollama (`--profile llm`) |
| `make env-sync` | Non-destructively append new keys from `.env.example` into `.env` |
| `make contracts` | Regenerate OpenAPI 3.1 JSON snapshots and UI TypeScript types |
| `make refresh-context` | Refresh `.context/repo-snapshot.md` |
| `make check` | Run all policy, docs (incl. Mermaid), fmt, clippy, deny, and test gates |
| `cargo factory scaffold-entity <name>` | Scaffold SeaORM entity + migration stub |
| `cargo factory scaffold-job <name>` | Scaffold hexagonal `JobHandler` |
| `make visual-qa` | Capture UI screenshots via headless browser script |
