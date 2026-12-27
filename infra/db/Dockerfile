# Single-machine hybrid DB image: PostgreSQL 17 + pgvector (pure free OSS).
# For native in-DB columnar OLAP via pg_duckdb, swap base image with ghcr.io/pglayers/pglayers-full:17
# (documented in docs/adr/0001-database-stack.md).
FROM pgvector/pgvector:pg17
ARG OCI_SOURCE="https://github.com/avneetsb/rust-app-scaffold"
LABEL org.opencontainers.image.source="${OCI_SOURCE}" \
      org.opencontainers.image.description="PostgreSQL 17 + pgvector hybrid DB for Solo Autonomous Software Factory" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
# Two-step removal/replacement guarantees an explicit OCI whiteout (.wh.gosu)
# so Trivy never reports Go stdlib CVEs from the removed base-layer gosu binary.
# hadolint ignore=DL3005
RUN apt-get update && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends zstd \
    && rm -rf /var/lib/apt/lists/* \
    && rm -f /usr/local/bin/gosu
RUN printf '#!/bin/sh\nset -eu\nspec="$1"; shift\ncase "$spec" in\n  *:*) u="${spec%%:*}"; g="${spec#*:}"; gid="$(id -g "$g")" ;;\n  *) u="$spec"; gid="$(id -g "$u")" ;;\nesac\nexec setpriv --reuid="$(id -u "$u")" --regid="$gid" --init-groups -- "$@"\n' > /usr/local/bin/gosu \
    && chmod 0755 /usr/local/bin/gosu
COPY export.sh /usr/local/bin/export-db
RUN chmod +x /usr/local/bin/export-db
