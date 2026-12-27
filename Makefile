# Container-first Makefile — zero host toolchain dependencies required.
COMPOSE := docker compose
TOOLS   := $(COMPOSE) -f compose.yaml -f compose.tools.yaml --profile tools run --rm tools
FACTORY := $(shell if command -v cargo >/dev/null 2>&1; then echo "cargo factory"; else echo "$(TOOLS) cargo factory"; fi)

.PHONY: help bootstrap bootstrap-github install-hooks init-project up up-obs up-llm up-dev up-studio up-ghcr up-prod-tailnet up-prod-public down logs ps build cut-release \
        fmt clippy test test-integration load-smoke deny check arch docs bench benchmark-models export-db backup restore restore-drill deploy-solo doctor-prod \
        env-sync verify graph doctor snapshot undo contracts refresh-context visual-qa \
        validate-spec generate mcp tx-status tx-pr tx-sync tx-gc check-migrations new-app-instance \
        codegraph-init codegraph-status beads-ready beads-prime shell ui-check remove-demo

help:
	@echo "Container-first targets (only Docker required on host):"
	@echo "  make bootstrap        Sync .env from .env.example, install hooks, and start lean stack"
	@echo "  make install-hooks    Enable .githooks/pre-commit (docs-freshness + secret guard)"
	@echo "  make init-project     Rename monorepo & microservices (PROJECT=... API=... WORKER=... ML=... MIGRATOR=... UI=... DEMO=...)"
	@echo "  make up               Start lean core containerized stack"
	@echo "  make up-obs           Start stack + Prometheus/Grafana/Tempo/Alertmanager (--profile obs)"
	@echo "  make up-llm           Start stack + optional local Ollama LLM (--profile llm)"
	@echo "  make up-dev           Start stack with localhost inspection ports overlay"
	@echo "  make up-studio        Start opt-in localhost Factory Studio control plane (--profile studio)"
	@echo "  make up-ghcr          Pull pre-built GHCR images and start stack (zero local compile)"
	@echo "  make cut-release      Prepare SemVer release (VERSION=1.0.0)"
	@echo "  make up-prod-tailnet  Start hardened prod stack with private Tailscale HTTPS (--profile tailnet)"
	@echo "  make up-prod-public   Start hardened prod stack with public Let's Encrypt TLS (--profile public)"
	@echo "  make down             Stop stack (keeps persistent volumes)"
	@echo "  make logs             Follow service logs"
	@echo "  make ps               List container status"
	@echo "  make build            Build all container images"
	@echo "  make env-sync         Non-destructively append missing .env.example keys into .env"
	@echo "  make verify           Run compact Software Factory Verifier v4 (arch/docs/lifecycle/fmt/clippy/test/deny/openapi)"
	@echo "  make graph            Run pure-Rust workspace dependency/symbol impact graph (ARGS='--crate app-core')"
	@echo "  make doctor           Run plain-English stack & .env health diagnosis"
	@echo "  make snapshot         Create reversible Git + DB safety snapshot"
	@echo "  make undo             Dry-run undo to latest snapshot (pass TAG=... APPLY=1 to apply)"
	@echo "  make contracts        Export OpenAPI 3.1 specs & regenerate TypeScript client types"
	@echo "  make validate-spec    Validate declarative FeatureSpec files under specs/"
	@echo "  make generate         Compile FeatureSpec (SPEC=specs/...yaml APPLY=1)"
	@echo "  make mcp              Run stdio MCP v2 server (20 Software Factory tools + resources + prompts)"
	@echo "  make tx-status        List active Git worktree transactions"
	@echo "  make check-migrations Analyze SeaORM migrations (up()) for destructive SQL"
	@echo "  make new-app-instance Clone isolated app instance (ARGS='--name app2 --dest ../app2')"
	@echo "  make refresh-context  Regenerate .context/repo-snapshot.md for agents"
	@echo "  make visual-qa        Capture desktop & mobile UI screenshots via Playwright container"
	@echo "  make ui-check         Run UI typecheck, lint, and build inside node:22-alpine"
	@echo "  make backup           Create DB + blob-storage backup archive under backups/"
	@echo "  make restore          Restore DB + blob-storage archive (ARCHIVE=backups/...)"
	@echo "  make restore-drill    Verify backup integrity in ephemeral tmpfs PostgreSQL"
	@echo "  make deploy-solo      Zero-downtime deploy with snapshot, health gate & auto-rollback"
	@echo "  make doctor-prod      Check production readiness (CA cert, secrets, disk, backups)"
	@echo "  make export-db        Export DB CSVs & pg_dump inside DB container"
	@echo "  make remove-demo      Dry-run removal of throwaway Scaffold Demo (APPLY=1 to apply)"
	@echo "  make fmt              Check Rust formatting inside tools container"
	@echo "  make clippy           Run Clippy with -D warnings inside tools container"
	@echo "  make deny             Run cargo-deny OSS license & advisory audit"
	@echo "  make test             Run workspace tests inside tools container"
	@echo "  make test-integration Run ephemeral real-container integration tests (compose.test.yaml)"
	@echo "  make load-smoke       Run containerized HTTP load smoke test against live stack"
	@echo "  make bench            Run Criterion benchmarks inside tools container"
	@echo "  make arch             Enforce repo structure, pooling, observability & secret rules"
	@echo "  make docs             Enforce required docs suite, links & Mermaid diagrams"
	@echo "  make check            Run all quality, license, arch, docs, lifecycle & test gates"
	@echo "  make codegraph-init   Build CodeGraph index inside tools container"
	@echo "  make codegraph-status Show CodeGraph index status inside tools container"
	@echo "  make beads-ready      List ready Beads issues inside tools container"
	@echo "  make beads-prime      Show Beads workflow context inside tools container"
	@echo "  make shell            Open interactive shell in tools container"

bootstrap:
	./scripts/bootstrap.sh

bootstrap-github:
	./scripts/bootstrap-github-repo.sh $(ARGS)

install-hooks:
	git config core.hooksPath .githooks && chmod +x .githooks/pre-commit .githooks/pre-push && echo "[HOOKS OK] core.hooksPath set to .githooks (pre-commit + pre-push)"

init-project:
	./scripts/init-project.sh --project "$(PROJECT)" $(if $(API),--api "$(API)") $(if $(WORKER),--worker "$(WORKER)") $(if $(ML),--ml "$(ML)") $(if $(MIGRATOR),--migrator "$(MIGRATOR)") $(if $(UI),--ui "$(UI)") $(if $(DEMO),--demo "$(DEMO)")

ui-check:
	docker run --rm -v "$(PWD)/ui:/app" -w /app node:22-alpine sh -c "npm ci --no-audit --no-fund && npm run typecheck && npm run lint && npm test && npm run build"

up:
	$(COMPOSE) --profile demo up -d --build

up-obs:
	OTEL_EXPORTER_OTLP_ENDPOINT=http://tempo:4318/v1/traces $(COMPOSE) --profile demo --profile obs up -d --build

up-llm:
	$(COMPOSE) -f compose.yaml -f compose.llm.yaml --profile llm up -d

up-dev:
	$(COMPOSE) -f compose.yaml -f compose.dev.yaml --profile demo up -d --build

up-studio:
	$(COMPOSE) -f compose.yaml -f compose.studio.yaml --profile demo --profile studio up -d --build

up-ghcr:
	$(COMPOSE) -f compose.yaml -f compose.ghcr.yaml --profile demo pull && $(COMPOSE) -f compose.yaml -f compose.ghcr.yaml --profile demo up -d --no-build

cut-release:
	./scripts/cut-release.sh --version "$(VERSION)" $(ARGS)

up-prod-tailnet:
	$(COMPOSE) -f compose.yaml -f compose.prod.yaml --profile tailnet up -d --build

up-prod-public:
	$(COMPOSE) -f compose.yaml -f compose.prod.yaml --profile public up -d --build

down:
	$(COMPOSE) down

logs:
	$(COMPOSE) logs -f --tail=100

ps:
	$(COMPOSE) ps

build:
	$(COMPOSE) build

env-sync:
	$(FACTORY) env-sync

verify:
	$(FACTORY) verify

graph:
	$(FACTORY) graph $(ARGS)

doctor:
	$(FACTORY) doctor

snapshot:
	$(FACTORY) snapshot

undo:
	$(FACTORY) undo $(if $(TAG),--tag "$(TAG)") $(if $(filter 1 true yes,$(APPLY)),--apply)

contracts:
	$(FACTORY) openapi-export && $(FACTORY) codegen-ts

validate-spec:
	$(FACTORY) validate-spec --all

generate:
	$(FACTORY) generate --spec "$(SPEC)" $(if $(filter 1 true yes,$(APPLY)),--apply)

mcp:
	./scripts/mcp-stdio.sh

tx-status:
	$(FACTORY) tx status

tx-pr:
	$(FACTORY) tx pr "$(NAME)" --title "$(TITLE)" $(if $(filter 1 true yes,$(AUTO_MERGE)),--auto-merge)

tx-sync:
	$(FACTORY) tx sync "$(NAME)"

tx-gc:
	$(FACTORY) tx gc

check-migrations:
	$(FACTORY) check-migrations

new-app-instance:
	./scripts/new-app-instance.sh $(ARGS)

refresh-context:
	./scripts/refresh-context.sh

visual-qa:
	./scripts/visual-qa.sh

backup:
	./scripts/backup.sh

restore:
	./scripts/restore.sh "$(ARCHIVE)"

restore-drill:
	./scripts/restore-drill.sh "$(ARCHIVE)"

deploy-solo:
	./scripts/deploy-solo.sh $(ARGS)

doctor-prod:
	./scripts/doctor-prod.sh

remove-demo:
	./scripts/remove-demo.sh $(if $(filter 1 true yes,$(APPLY)),--apply,--dry-run)

fmt:
	$(TOOLS) cargo fmt --all -- --check

clippy:
	$(TOOLS) cargo clippy --workspace --all-targets -- -D warnings

deny:
	$(TOOLS) cargo deny check advisories bans licenses sources

test:
	$(TOOLS) cargo test --workspace --all-targets

test-integration:
	./scripts/run-integration-tests.sh

load-smoke:
	./scripts/load-smoke.sh

bench:
	$(TOOLS) cargo bench --workspace

benchmark-models:
	./evals/benchmark-models.sh $(ARGS)

arch:
	$(TOOLS) ./scripts/check-architecture.sh

docs:
	$(TOOLS) ./scripts/check-docs.sh

check:
	$(TOOLS) ./scripts/check-all.sh

export-db:
	./scripts/export-db.sh

codegraph-init:
	$(TOOLS) codegraph init .

codegraph-status:
	$(TOOLS) codegraph status .

beads-ready:
	$(TOOLS) bd ready

beads-prime:
	$(TOOLS) bd prime

shell:
	$(TOOLS) bash
