# Enforced 18-Stage Agentic Development Lifecycle

Every non-trivial change executed by humans or AI agents (Pi, Codex, Claude Code, Antigravity, GitHub Copilot, DeepSeek Harness, OpenHands) follows these 18 sequential stages.

## Lifecycle Flow

```mermaid
flowchart TD
  subgraph Plan["Phase A: Discovery & Alignment"]
    S1["1. intake (Root Bead)"] --> S2["2. prd / rfc"]
    S2 --> S3["3. analyse (OSS + Risks)"]
    S3 --> S4["4. spec (API / Schema)"]
    S4 --> S5["5. research (CodeGraph + Ledgers)"]
  end
  subgraph Design["Phase B: Architecture & Breakdown"]
    S6["6. formulate (DRY/KISS/SOLID)"] --> S7["7. architect (ADR + DAG)"]
    S7 --> S8["8. structure (Atomic Beads < 5m)"]
    S8 --> S9["9. prototype (Optional Spike)"]
    S9 --> S10["10. design (Ports + OpenAPI)"]
    S10 --> S11["11. refine (Clear Blockers)"]
  end
  subgraph Deliver["Phase C: Build & Verification"]
    S12["12. build (crates/* -> services/*)"] --> S13["13. test (Unit + Fakes)"]
    S13 --> S14["14. verify (fmt/clippy/arch/docs)"]
    S14 --> S15["15. benchmark (Perf Check)"]
    S15 --> S16["16. integrate (Docker + Contracts)"]
    S16 --> S17["17. validate (make check + E2E)"]
    S17 --> S18["18. close (Beads + Docs + Git)"]
  end
  S5 --> S6
  S11 --> S12
```

## Stage Reference Matrix

| # | Stage | Required Output / Gate |
|---|-------|------------------------|
| 1 | **intake** | Capture problem statement as a root Bead (`bd create`) |
| 2 | **prd / rfc** | Draft PRD or RFC (`docs/rfc/`) for user-facing or architectural scope |
| 3 | **analyse** | Inspect constraints, licenses (OSS only via `cargo deny`), risks, and edge cases |
| 4 | **spec** | Define exact API/schema/error/SLA contract in `docs/spec/` |
| 5 | **research** | Query CodeGraph (`query/explore/impact`) & `PITFALLS_LEDGER.md` to prevent redundancy |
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
| 16 | **integrate** | Verify Docker Compose wiring, migrations, `env-sync`, `contracts`, ingress/egress |
| 17 | **validate** | Run `make check` (`./scripts/check-all.sh`) & `cargo factory verify --json` |
| 18 | **close** | Close Beads, update CHANGELOG/docs/Mermaid diagrams, commit/push only when authorized |

## Recursive Atomic Task Breakdown Rules

- Decompose any parent task recursively to **unlimited depth** until every leaf bead is implementable in **under 5 minutes**.
- Complete all research **before** starting implementation on a leaf bead.
- Every bead MUST populate all required fields defined in [BEAD_TEMPLATE.md](../templates/BEAD_TEMPLATE.md).
- Always prefer extending existing reusable helpers in `crates/*` over introducing new components.
