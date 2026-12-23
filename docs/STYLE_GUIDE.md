# Style Guide

- **Rust:** Enforced via [../rustfmt.toml](../rustfmt.toml) (`edition = "2024"`, `max_width = 100`, sorted imports).
- **TOML:** Enforced via [../.taplo.toml](../.taplo.toml).
- **YAML / Markdown / Shell / SQL / Dockerfiles:** Configured in `.yamllint.yml`, `.markdownlint.json`, `.shellcheckrc`, `.sqlfluff`, `.hadolint.yaml`.
- **Naming:** `snake_case` for modules/functions/files, `PascalCase` for types/traits, `SCREAMING_SNAKE_CASE` for constants, `kebab-case` for crates/services/branches.
