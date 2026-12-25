#!/usr/bin/env bash
set -euo pipefail

# Containerized HTTP load smoke test (zero host deps, zero extra image pulls).
# Reads local .env credentials without echoing secrets and reports p50/p95/p99 latency + RPS.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
URL="${LOAD_URL:-http://host.docker.internal:8080}"
CONCURRENCY="${CONCURRENCY:-8}"
REQUESTS="${REQUESTS:-80}"
MAX_P95_MS="${MAX_P95_MS:-500}"

if [[ -f "${ROOT_DIR}/.env" ]]; then
  set -a
  # shellcheck disable=SC1091
  source "${ROOT_DIR}/.env"
  set +a
fi

docker run --rm \
  -e "LOAD_URL=${URL}" \
  -e "CONCURRENCY=${CONCURRENCY}" \
  -e "REQUESTS=${REQUESTS}" \
  -e "MAX_P95_MS=${MAX_P95_MS}" \
  -e "OWNER_USERNAME=${OWNER_USERNAME:-}" \
  -e "OWNER_PASSWORD=${OWNER_PASSWORD:-}" \
  node:22-alpine node -e '
const base = process.env.LOAD_URL;
const concurrency = Number(process.env.CONCURRENCY || 8);
const total = Number(process.env.REQUESTS || 80);
const maxP95 = Number(process.env.MAX_P95_MS || 500);

async function main() {
  const loginRes = await fetch(`${base}/api/v1/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      username: process.env.OWNER_USERNAME,
      password: process.env.OWNER_PASSWORD,
    }),
  });
  if (!loginRes.ok) {
    console.error(`Login failed: HTTP ${loginRes.status}`);
    process.exit(1);
  }
  const cookie = (loginRes.headers.getSetCookie?.() || [])[0]?.split(";")[0] ||
    (loginRes.headers.get("set-cookie") || "").split(";")[0];

  const targets = [
    { path: "/healthz", method: "GET" },
    { path: "/api/v1/items?page=1&per_page=10", method: "GET" },
    { path: "/ml/api/v1/embed", method: "POST", body: JSON.stringify({ text: "load smoke vector" }) },
  ];

  const latencies = [];
  let errors = 0;
  let nextIdx = 0;
  const startedAll = performance.now();

  async function worker() {
    while (true) {
      const i = nextIdx++;
      if (i >= total) break;
      const t = targets[i % targets.length];
      const s = performance.now();
      try {
        const res = await fetch(`${base}${t.path}`, {
          method: t.method,
          headers: { "Content-Type": "application/json", cookie },
          body: t.body,
        });
        if (!res.ok) errors++;
        await res.text();
      } catch {
        errors++;
      }
      latencies.push(performance.now() - s);
    }
  }

  await Promise.all(Array.from({ length: concurrency }, () => worker()));
  const elapsedSec = (performance.now() - startedAll) / 1000;
  latencies.sort((a, b) => a - b);
  const pct = (p) => Number((latencies[Math.min(latencies.length - 1, Math.floor(latencies.length * p))] || 0).toFixed(2));
  const summary = {
    requests: total,
    concurrency,
    errors,
    rps: Number((total / Math.max(elapsedSec, 0.001)).toFixed(1)),
    p50_ms: pct(0.5),
    p95_ms: pct(0.95),
    p99_ms: pct(0.99),
    max_p95_ms: maxP95,
  };
  console.log(JSON.stringify(summary, null, 2));
  if (errors > 0 || summary.p95_ms > maxP95) process.exit(1);
}
main().catch((err) => {
  console.error(err);
  process.exit(1);
});
'
