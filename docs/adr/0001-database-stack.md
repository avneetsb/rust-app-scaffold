# ADR-0001: Single-Machine Hybrid Database Stack

- **Status:** Accepted
- **Date:** 2026-12-23

## Context
The platform requires a single-machine, fast, exportable, 100% free OSS database supporting OLTP, vector search, time-series, OLAP, and high read/write throughput.

## Decision
Use **PostgreSQL 17 + `pgvector`** (PostgreSQL License) with:
- Standard indexed tables for **OLTP** (`items`).
- Declarative range-partitioned tables + BRIN indexes for **time-series** (`telemetry_events`).
- `pgvector` HNSW indexes for **vector similarity** (`item_embeddings`).
- Materialized rollup views + optional **`pg_duckdb`** (MIT, via `ghcr.io/pglayers/pglayers-full:17` or `pgduckdb/pgduckdb`) for columnar **OLAP**.
- `infra/db/export.sh` for fast CSV and compressed `pg_dump` exports.

## Consequences
Zero ETL lag between OLTP, time-series, vector, and analytics; pure permissive OSS licensing (avoids TimescaleDB TSL/BSL restrictions); single container to back up and export.
