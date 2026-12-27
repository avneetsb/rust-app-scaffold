# Container-first Justfile mirror of Makefile.
set shell := ["bash", "-euo", "pipefail", "-c"]

tools := "docker compose -f compose.yaml -f compose.tools.yaml --profile tools run --rm tools"

default:
    @just --list

bootstrap:
    ./scripts/bootstrap.sh

bootstrap-github *args:
    ./scripts/bootstrap-github-repo.sh {{args}}

install-hooks:
    git config core.hooksPath .githooks && chmod +x .githooks/pre-commit .githooks/pre-push && echo "[HOOKS OK] core.hooksPath set to .githooks (pre-commit + pre-push)"

init-project project api="api-gateway" worker="event-worker" ml="ml-service" migrator="migrator" ui="ui" demo="scaffold-demo":
    ./scripts/init-project.sh --project "{{project}}" --api "{{api}}" --worker "{{worker}}" --ml "{{ml}}" --migrator "{{migrator}}" --ui "{{ui}}" --demo "{{demo}}"

up:
    docker compose --profile demo up -d --build

up-obs:
    OTEL_EXPORTER_OTLP_ENDPOINT=http://tempo:4318/v1/traces docker compose --profile demo --profile obs up -d --build

up-llm:
    docker compose -f compose.yaml -f compose.llm.yaml --profile llm up -d

up-dev:
    docker compose -f compose.yaml -f compose.dev.yaml --profile demo up -d --build

up-studio:
    docker compose -f compose.yaml -f compose.studio.yaml --profile demo --profile studio up -d --build

up-ghcr:
    docker compose -f compose.yaml -f compose.ghcr.yaml --profile demo pull && docker compose -f compose.yaml -f compose.ghcr.yaml --profile demo up -d --no-build

up-prod-tailnet:
    docker compose -f compose.yaml -f compose.prod.yaml --profile tailnet up -d --build

up-prod-public:
    docker compose -f compose.yaml -f compose.prod.yaml --profile public up -d --build

cut-release version dry_run="false":
    if [[ "{{dry_run}}" == "true" ]]; then ./scripts/cut-release.sh --version "{{version}}" --dry-run; else ./scripts/cut-release.sh --version "{{version}}"; fi

down:
    docker compose down

logs:
    docker compose logs -f --tail=100

ps:
    docker compose ps

build:
    docker compose build

env-sync:
    if command -v cargo >/dev/null 2>&1; then cargo factory env-sync; else {{tools}} cargo factory env-sync; fi

verify:
    if command -v cargo >/dev/null 2>&1; then cargo factory verify; else {{tools}} cargo factory verify; fi

graph *args:
    if command -v cargo >/dev/null 2>&1; then cargo factory graph {{args}}; else {{tools}} cargo factory graph {{args}}; fi

doctor:
    if command -v cargo >/dev/null 2>&1; then cargo factory doctor; else {{tools}} cargo factory doctor; fi

snapshot label="manual":
    if command -v cargo >/dev/null 2>&1; then cargo factory snapshot --label "{{label}}"; else {{tools}} cargo factory snapshot --label "{{label}}"; fi

undo tag="" apply="false":
    if [[ "{{apply}}" == "true" ]]; then \
      if command -v cargo >/dev/null 2>&1; then cargo factory undo {{ if tag != "" { "--tag '" + tag + "'" } else { "" } }} --apply; else {{tools}} cargo factory undo {{ if tag != "" { "--tag '" + tag + "'" } else { "" } }} --apply; fi; \
    else \
      if command -v cargo >/dev/null 2>&1; then cargo factory undo {{ if tag != "" { "--tag '" + tag + "'" } else { "" } }}; else {{tools}} cargo factory undo {{ if tag != "" { "--tag '" + tag + "'" } else { "" } }}; fi; \
    fi

contracts:
    if command -v cargo >/dev/null 2>&1; then cargo factory openapi-export && cargo factory codegen-ts; else {{tools}} bash -c "cargo factory openapi-export && cargo factory codegen-ts"; fi

validate-spec:
    if command -v cargo >/dev/null 2>&1; then cargo factory validate-spec --all; else {{tools}} cargo factory validate-spec --all; fi

generate spec apply="false":
    if [[ "{{apply}}" == "true" ]]; then \
      if command -v cargo >/dev/null 2>&1; then cargo factory generate --spec "{{spec}}" --apply; else {{tools}} cargo factory generate --spec "{{spec}}" --apply; fi; \
    else \
      if command -v cargo >/dev/null 2>&1; then cargo factory generate --spec "{{spec}}"; else {{tools}} cargo factory generate --spec "{{spec}}"; fi; \
    fi

mcp:
    ./scripts/mcp-stdio.sh

tx-status:
    if command -v cargo >/dev/null 2>&1; then cargo factory tx status; else {{tools}} cargo factory tx status; fi

tx-pr name title auto_merge="false":
    if [[ "{{auto_merge}}" == "true" ]]; then \
      if command -v cargo >/dev/null 2>&1; then cargo factory tx pr "{{name}}" --title "{{title}}" --auto-merge; else {{tools}} cargo factory tx pr "{{name}}" --title "{{title}}" --auto-merge; fi; \
    else \
      if command -v cargo >/dev/null 2>&1; then cargo factory tx pr "{{name}}" --title "{{title}}"; else {{tools}} cargo factory tx pr "{{name}}" --title "{{title}}"; fi; \
    fi

tx-sync name:
    if command -v cargo >/dev/null 2>&1; then cargo factory tx sync "{{name}}"; else {{tools}} cargo factory tx sync "{{name}}"; fi

tx-gc:
    if command -v cargo >/dev/null 2>&1; then cargo factory tx gc; else {{tools}} cargo factory tx gc; fi

check-migrations:
    if command -v cargo >/dev/null 2>&1; then cargo factory check-migrations; else {{tools}} cargo factory check-migrations; fi

new-app-instance *args:
    ./scripts/new-app-instance.sh {{args}}

refresh-context:
    ./scripts/refresh-context.sh

visual-qa:
    ./scripts/visual-qa.sh

ui-check:
    docker run --rm -v "{{justfile_directory()}}/ui:/app" -w /app node:22-alpine sh -c "npm ci --no-audit --no-fund && npm run typecheck && npm run lint && npm test && npm run build"

backup:
    ./scripts/backup.sh

restore archive:
    ./scripts/restore.sh "{{archive}}"

restore-drill archive="":
    ./scripts/restore-drill.sh "{{archive}}"

deploy-solo *args:
    ./scripts/deploy-solo.sh {{args}}

doctor-prod:
    ./scripts/doctor-prod.sh

remove-demo apply="false":
    if [[ "{{apply}}" == "true" ]]; then ./scripts/remove-demo.sh --apply; else ./scripts/remove-demo.sh --dry-run; fi

check:
    {{tools}} ./scripts/check-all.sh

fmt:
    {{tools}} cargo fmt --all -- --check

clippy:
    {{tools}} cargo clippy --workspace --all-targets -- -D warnings

test:
    {{tools}} cargo test --workspace --all-targets

test-integration:
    ./scripts/run-integration-tests.sh

load-smoke:
    ./scripts/load-smoke.sh

bench:
    {{tools}} cargo bench --workspace

benchmark-models *args:
    ./evals/benchmark-models.sh {{args}}

arch:
    {{tools}} ./scripts/check-architecture.sh

docs:
    {{tools}} ./scripts/check-docs.sh

deny:
    {{tools}} cargo deny check advisories bans licenses sources

codegraph-init:
    {{tools}} codegraph init .

codegraph-status:
    {{tools}} codegraph status .

beads-ready:
    {{tools}} bd ready

beads-prime:
    {{tools}} bd prime

export-db:
    ./scripts/export-db.sh

shell:
    {{tools}} bash
