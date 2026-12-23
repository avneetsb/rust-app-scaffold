# Enforced 18-Stage Agentic Development Lifecycle

Every non-trivial change executed by humans or AI agents (Pi, Codex, Claude Code, Antigravity, GitHub Copilot) MUST follow these 18 sequential stages:

| # | Stage | Required Output / Gate |
|---|-------|------------------------|
| 1 | **intake** | Capture problem statement as a root Bead (`bd create`) |
| 2 | **prd / rfc** | Draft PRD or RFC (`docs/rfc/`) for user-facing or architectural scope |
| 3 | **analyse** | Inspect constraints, licenses (OSS only), risks, and edge cases |
| 4 | **spec** | Define exact API/schema/error/SLA contract in `docs/spec/` |
| 5 | **research** | Query CodeGraph (`query/explore/impact`) & upstream docs to prevent redundancy |
| 6 | **formulate** | Evaluate options and pick the simplest DRY/KISS/YAGNI/SOLID approach |
| 7 | **architect** | Record architectural decisions in `docs/adr/` and check crate layering DAG |
| 8 | **structure** | Recursively decompose into unlimited-depth atomic Beads (< 5 min leaf tasks) |
| 9 | **prototype** | Validate risky integrations in minimal isolated spikes (optional for trivial work) |
| 10 | **design** | Specify types, traits, migrations, OpenAPI schemas, and pool usage |
| 11 | **refine** | Confirm zero redundancy, complete bead fields, and cleared impediments |
| 12 | **build** | Implement strictly in `crates/*` first, then thin `services/*` wiring |
| 13 | **test** | Add focused unit/integration tests covering happy path and edge cases |
| 14 | **verify** | Run `cargo fmt`, `cargo clippy -- -D warnings`, `check-architecture.sh`, `check-docs.sh` |
| 15 | **benchmark** | Run Criterion / load benchmarks for performance-sensitive paths |
| 16 | **integrate** | Verify Docker Compose service wiring, migrations, ingress/egress, and OpenAPI |
| 17 | **validate** | Run `make check` (`./scripts/check-all.sh`), review logs/errors/accuracy |
| 18 | **close** | Close Beads, update CHANGELOG/docs, and commit/push only when authorized |

## Recursive Atomic Task Breakdown Rules
- Decompose any parent task recursively to **unlimited depth** until every leaf bead is implementable in **under 5 minutes**.
- Complete all research **before** starting implementation on a leaf bead.
- Every bead MUST populate all required fields defined in [BEAD_TEMPLATE.md](../templates/BEAD_TEMPLATE.md).
- Always prefer extending existing reusable helpers in `crates/*` over introducing new components.
