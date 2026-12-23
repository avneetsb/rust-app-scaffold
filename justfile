# Container-first Justfile mirror of Makefile.
set shell := ["bash", "-euo", "pipefail", "-c"]

tools := "docker compose -f compose.yaml -f compose.tools.yaml --profile tools run --rm tools"

default:
    @just --list

bootstrap:
    ./scripts/bootstrap.sh

up:
    docker compose up -d --build

down:
    docker compose down

check:
    {{tools}} ./scripts/check-all.sh

fmt:
    {{tools}} cargo fmt --all -- --check

clippy:
    {{tools}} cargo clippy --workspace --all-targets -- -D warnings

test:
    {{tools}} cargo test --workspace --all-targets

deny:
    {{tools}} cargo deny check advisories bans licenses sources

codegraph-init:
    {{tools}} codegraph init .

beads-ready:
    {{tools}} bd ready

export-db:
    ./scripts/export-db.sh
