# Style Guide

Consistent formatting keeps diffs tiny and reduces friction for both humans and low-cost coding agents.

## Formatters & Linters

- **Rust:** Enforced via [../rustfmt.toml](../rustfmt.toml) (`edition = "2024"`, `max_width = 100`, sorted imports).
- **TOML:** Enforced via [../.taplo.toml](../.taplo.toml).
- **YAML / Markdown / Shell / SQL / Dockerfiles:** Configured in `.yamllint.yml`, `.markdownlint.json`, `.shellcheckrc`, `.sqlfluff`, `.hadolint.yaml`.
- **UI (TypeScript / React):** ESLint + TypeScript strict mode (`npm run typecheck && npm run lint`).
- **Docs & Diagrams:** Structured `#` / `##` headings, valid relative links, balanced fences, and quoted Mermaid node labels (enforced by `./scripts/check-docs.sh`).

## Naming Conventions

- `snake_case` for modules, functions, and Rust source files.
- `PascalCase` for types, traits, and React components.
- `SCREAMING_SNAKE_CASE` for constants and environment variables (mirrored in `.env.example`).
- `kebab-case` for crates, microservices, Docker profiles, and Git branches.
