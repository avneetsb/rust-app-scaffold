# Single-machine hybrid DB image: PostgreSQL 17 + pgvector (pure free OSS).
# For native in-DB columnar OLAP via pg_duckdb, swap base image with ghcr.io/pglayers/pglayers-full:17
# (documented in docs/adr/0001-database-stack.md).
FROM pgvector/pgvector:pg17
ARG OCI_SOURCE="https://github.com/avneetsb/rust-app-scaffold"
LABEL org.opencontainers.image.source="${OCI_SOURCE}" \
      org.opencontainers.image.description="PostgreSQL 17 + pgvector hybrid DB for Solo Autonomous Software Factory" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
RUN apt-get update && apt-get install -y --no-install-recommends zstd \
    && rm -rf /var/lib/apt/lists/*
COPY export.sh /usr/local/bin/export-db
RUN chmod +x /usr/local/bin/export-db
