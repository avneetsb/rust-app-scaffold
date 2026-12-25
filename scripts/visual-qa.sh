#!/usr/bin/env bash
set -euo pipefail

# Zero-host-dependency authenticated Visual QA inside the official Playwright container.
# Captures desktop & mobile screenshots in both dark and light modes, failing on console errors
# or failed HTTP responses (4xx/5xx). Reads OWNER_USERNAME / OWNER_PASSWORD from .env at runtime.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/.snapshots/screenshots"
URL="${1:-http://host.docker.internal:8080/}"
mkdir -p "${OUT_DIR}"

if [[ -f "${ROOT_DIR}/.env" ]]; then
  set -a
  # shellcheck disable=SC1091
  source "${ROOT_DIR}/.env"
  set +a
fi

cat > "${OUT_DIR}/_qa.mjs" <<'JS'
import { chromium } from "playwright";

const url = process.env.QA_URL || "http://host.docker.internal:8080/";
const user = process.env.OWNER_USERNAME || "";
const pass = process.env.OWNER_PASSWORD || "";
const outDir = "/out";

const browser = await chromium.launch();
const consoleErrors = [];
const failedRequests = [];

for (const [label, viewport] of [
  ["desktop", { width: 1440, height: 900 }],
  ["mobile", { width: 390, height: 844 }],
]) {
  const ctx = await browser.newContext({ viewport });
  const page = await ctx.newPage();
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(`${label}: ${msg.text()}`);
  });
  page.on("response", (res) => {
    if (res.status() >= 400 && !res.url().includes("/api/v1/auth/me")) {
      failedRequests.push(`${label}: ${res.status()} ${res.url()}`);
    }
  });

  await page.goto(url, { waitUntil: "networkidle" });
  await page.screenshot({ path: `${outDir}/${label}-signin-dark.png` });

  if (user && pass) {
    const userInput = page.locator("#login-user");
    if (await userInput.isVisible().catch(() => false)) {
      await userInput.fill(user);
      await page.locator("#login-pass").fill(pass);
      await page.locator('button[type="submit"]').click();
      await page.waitForLoadState("networkidle");
    }
    await page.screenshot({ path: `${outDir}/${label}-overview-dark.png` });
    const toggle = page.locator('button[aria-label="Toggle theme"]');
    if (await toggle.isVisible().catch(() => false)) {
      await toggle.click();
      await page.waitForTimeout(200);
      await page.screenshot({ path: `${outDir}/${label}-overview-light.png` });
      await toggle.click();
    }
  }
  await ctx.close();
}

await browser.close();
console.log(JSON.stringify({ consoleErrors, failedRequests }, null, 2));
if (consoleErrors.length > 0 || failedRequests.length > 0) {
  process.exit(1);
}
JS

docker run --rm --ipc=host \
  -e "QA_URL=${URL}" \
  -e "OWNER_USERNAME=${OWNER_USERNAME:-}" \
  -e "OWNER_PASSWORD=${OWNER_PASSWORD:-}" \
  -v "${OUT_DIR}:/out" \
  mcr.microsoft.com/playwright:v1.50.0-noble \
  node /out/_qa.mjs

rm -f "${OUT_DIR}/_qa.mjs"
echo "[VISUAL QA OK] Screenshots saved to ${OUT_DIR}/"
