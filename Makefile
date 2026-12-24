# Container-first Makefile — zero host toolchain dependencies required.
COMPOSE := docker compose
TOOLS   := $(COMPOSE) -f compose.yaml -f compose.tools.yaml --profile tools run --rm tools

.PHONY: help bootstrap init-project up up-obs up-llm up-dev down logs ps build fmt clippy test deny check arch docs bench export-db codegraph-init codegraph-status beads-ready beads-prime shell ui-check verify doctor snapshot undo

help:
	@echo "Container-first targets (only Docker required on host):"
	@echo "  make bootstrap        Create .env if missing and start the full stack"
	@echo "  make init-project     Rename monorepo & microservices (PROJECT=... API=... WORKER=... ML=... UI=...)"
	@echo "  make up               Start production-like containerized stack"
	@echo "  make up-dev           Start stack with dev overlay"
	@echo "  make down             Stop stack (keeps volumes)"
	@echo "  make logs             Follow service logs"
	@echo "  make build            Build all container images"
	@echo "  make fmt              Check Rust formatting inside tools container"
	@echo "  make clippy           Run Clippy with -D warnings inside tools container"
	@echo "  make deny             Run cargo-deny OSS license & advisory audit"
	@echo "  make test             Run workspace tests inside tools container"
	@echo "  make bench            Run Criterion benchmarks inside tools container"
	@echo "  make arch             Enforce repo structure & connection-pooling rules"
	@echo "  make docs             Enforce full required documentation suite"
	@echo "  make check            Run all quality, license, arch, docs, and test gates"
	@echo "  make export-db        Export DB tables to Parquet/CSV inside DB container"
	@echo "  make codegraph-init   Build CodeGraph index inside tools container"
	@echo "  make codegraph-status Show CodeGraph index status inside tools container"
	@echo "  make beads-ready      List ready Beads issues inside tools container"
	@echo "  make beads-prime      Show Beads workflow context inside tools container"
	@echo "  make shell            Open interactive shell in tools container"

bootstrap:
	./scripts/bootstrap.sh

init-project:
	./scripts/init-project.sh --project "$(PROJECT)" $(if $(API),--api "$(API)") $(if $(WORKER),--worker "$(WORKER)") $(if $(ML),--ml "$(ML)") $(if $(MIGRATOR),--migrator "$(MIGRATOR)") $(if $(UI),--ui "$(UI)")

ui-check:
	docker run --rm -v "$(PWD)/ui:/app" -w /app node:22-alpine sh -c "npm install --no-audit --no-fund && npm run typecheck && npm run lint && npm run build"

up:
	$(COMPOSE) up -d --build

up-obs:
	$(COMPOSE) --profile obs up -d --build

up-llm:
	$(COMPOSE) -f compose.yaml -f compose.llm.yaml --profile llm up -d

verify:
	cargo factory verify

doctor:
	cargo factory doctor

snapshot:
	cargo factory snapshot

undo:
	cargo factory undo

contracts:
	cargo factory openapi-export && cargo factory codegen-ts

backup:
	./scripts/backup.sh

restore:
	./scripts/restore.sh "$(ARCHIVE)"

up-dev:
	$(COMPOSE) -f compose.yaml -f compose.dev.yaml up -d --build

down:
	$(COMPOSE) down

logs:
	$(COMPOSE) logs -f --tail=100

ps:
	$(COMPOSE) ps

build:
	$(COMPOSE) build

fmt:
	$(TOOLS) cargo fmt --all -- --check

clippy:
	$(TOOLS) cargo clippy --workspace --all-targets -- -D warnings

deny:
	$(TOOLS) cargo deny check advisories bans licenses sources

test:
	$(TOOLS) cargo test --workspace --all-targets

bench:
	$(TOOLS) cargo bench --workspace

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
