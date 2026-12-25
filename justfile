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
    docker compose up -d --build

up-obs:
    OTEL_EXPORTER_OTLP_ENDPOINT=http://tempo:4318/v1/traces docker compose --profile obs up -d --build

up-llm:
    docker compose -f compose.yaml -f compose.llm.yaml --profile llm up -d

up-dev:
    docker compose -f compose.yaml -f compose.dev.yaml up -d --build

up-studio:
    docker compose -f compose.yaml -f compose.studio.yaml --profile studio up -d --build

up-ghcr:
    docker compose -f compose.yaml -f compose.ghcr.yaml pull && docker compose -f compose.yaml -f compose.ghcr.yaml up -d --no-build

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
    command -v cargo >/dev/null && cargo factory env-sync || {{tools}} cargo factory env-sync

verify:
    command -v cargo >/dev/null && cargo factory verify || {{tools}} cargo factory verify

doctor:
    command -v cargo >/dev/null && cargo factory doctor || {{tools}} cargo factory doctor

snapshot label="manual":
    command -v cargo >/dev/null && cargo factory snapshot --label "{{label}}" || {{tools}} cargo factory snapshot --label "{{label}}"

undo tag="" apply="false":
    if [[ "{{apply}}" == "true" ]]; then \
      command -v cargo >/dev/null && cargo factory undo {{ if tag != "" { "--tag " + tag } else { "" } }} --apply || {{tools}} cargo factory undo {{ if tag != "" { "--tag " + tag } else { "" } }} --apply; \
    else \
      command -v cargo >/dev/null && cargo factory undo {{ if tag != "" { "--tag " + tag } else { "" } }} || {{tools}} cargo factory undo {{ if tag != "" { "--tag " + tag } else { "" } }}; \
    fi

contracts:
    command -v cargo >/dev/null && (cargo factory openapi-export && cargo factory codegen-ts) || {{tools}} sh -c "cargo factory openapi-export && cargo factory codegen-ts"

validate-spec:
    command -v cargo >/dev/null && cargo factory validate-spec --all || {{tools}} cargo factory validate-spec --all

generate spec apply="false":
    if [[ "{{apply}}" == "true" ]]; then \
      command -v cargo >/dev/null && cargo factory generate --spec "{{spec}}" --apply || {{tools}} cargo factory generate --spec "{{spec}}" --apply; \
    else \
      command -v cargo >/dev/null && cargo factory generate --spec "{{spec}}" || {{tools}} cargo factory generate --spec "{{spec}}"; \
    fi

mcp:
    command -v cargo >/dev/null && cargo factory mcp || {{tools}} cargo factory mcp

tx-status:
    command -v cargo >/dev/null && cargo factory tx status || {{tools}} cargo factory tx status

tx-pr name title auto_merge="false":
    if [[ "{{auto_merge}}" == "true" ]]; then \
      command -v cargo >/dev/null && cargo factory tx pr "{{name}}" --title "{{title}}" --auto-merge || {{tools}} cargo factory tx pr "{{name}}" --title "{{title}}" --auto-merge; \
    else \
      command -v cargo >/dev/null && cargo factory tx pr "{{name}}" --title "{{title}}" || {{tools}} cargo factory tx pr "{{name}}" --title "{{title}}"; \
    fi

tx-sync name:
    command -v cargo >/dev/null && cargo factory tx sync "{{name}}" || {{tools}} cargo factory tx sync "{{name}}"

tx-gc:
    command -v cargo >/dev/null && cargo factory tx gc || {{tools}} cargo factory tx gc

check-migrations:
    command -v cargo >/dev/null && cargo factory check-migrations || {{tools}} cargo factory check-migrations

new-app-instance *args:
    ./scripts/new-app-instance.sh {{args}}

refresh-context:
    ./scripts/refresh-context.sh

visual-qa:
    ./scripts/visual-qa.sh

ui-check:
    docker run --rm -v "{{justfile_directory()}}/ui:/app" -w /app node:22-alpine sh -c "npm ci --no-audit --no-fund && npm run typecheck && npm run lint && npm run build"

backup:
    ./scripts/backup.sh

restore archive:
    ./scripts/restore.sh "{{archive}}"

restore-drill archive="":
    ./scripts/restore-drill.sh "{{archive}}"

deploy-solo *args:
    ./scripts/deploy-solo.sh {{args}}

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
