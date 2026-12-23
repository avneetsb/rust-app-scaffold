# Antigravity Rules

Canonical policy: [../AGENTS.md](../AGENTS.md).

- Follow the full 18-stage agentic development lifecycle in `docs/lifecycle/AGENTIC_LIFECYCLE.md`.
- Use CodeGraph before implementing to eliminate redundancy.
- Use Beads (`bd`) for task tracking, activity logs, blockers, and decisions; decompose recursively into atomic (< 5 min) tasks with all mandatory fields.
- Enforce pure-OSS, containerized, zero-host-dependency execution and `crates/app-pools` connection pooling.
- Verify formatting, Clippy (`-D warnings`), tests, architecture, docs, and lifecycle checks before closing work.
