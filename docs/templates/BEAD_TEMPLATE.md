# Bead Template (Mandatory Atomic Task Schema)

- **Bead ID:** `ras-<id>`
- **Parent:** `<parent-id or none>`
- **Estimated Effort:** `< 5 min` (decompose recursively if larger)
- **Research Completed:** `yes | no` (MUST be `yes` before starting build)

## Objective
Single measurable outcome this atomic task achieves.

## Description
Exact narrow change scope (files/symbols touched and reused components found via CodeGraph).

## Context
Relevant RFC/ADR/SPEC links, constraints, and error/logging/performance notes.

## Priority
`P0 | P1 | P2 | P3 | P4`

## Dependencies
External or sibling bead IDs blocking this task.

## Predecessors
Tasks that must finish immediately prior to this task.

## Impediments
Open blockers, missing info, or risks (must be empty before build).

## Status
`open | in_progress | blocked | closed`

## Definition of Done
- [ ] CodeGraph checked for reuse (zero redundancy)
- [ ] Implemented via `crates/*` helpers and `app-pools`
- [ ] Unit/integration tests cover happy path + edge cases
- [ ] Structured async logging, graceful errors, and perf/accuracy reviewed
- [ ] `./scripts/check-all.sh` passes

## Activity Log
- `YYYY-MM-DDTHH:MMZ` — created / researched / implemented / verified

## Decisions
- Record concrete design decisions and rationale (link ADR if architectural).
