# ADR-0002: Valkey (BSD-3-Clause) as Redis-Compatible Cache

- **Status:** Accepted
- **Date:** 2026-12-23

## Context
Caching requires Redis protocol compatibility while strictly honoring the free open-source mandate (avoiding RSALv2/SSPLv1 and copyleft friction).

## Decision
Run **Valkey 8** (`valkey/valkey:8-alpine`, BSD-3-Clause) behind the DNS service name `redis:6379` using `deadpool-redis`.

## Consequences
100% permissive OSI-approved OSS license, RESP3 protocol compatibility, drop-in swap if Redis 8 (AGPLv3) is ever explicitly required.
