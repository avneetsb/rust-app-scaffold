#!/usr/bin/env bash
set -euo pipefail

# Zero-host-dependency authenticated Visual QA + WCAG/A11y checks inside Playwright container.
# Captures desktop & mobile screenshots (dark/light + key tabs), checks accessibility invariants,
# writes .snapshots/screenshots/qa-report.json, and fails on console/HTTP/A11y violations.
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
import fs from "node:fs";

const url = process.env.QA_URL || "http://host.docker.internal:8080/";
const user = process.env.OWNER_USERNAME || "";
const pass = process.env.OWNER_PASSWORD || "";
const outDir = "/out";

const browser = await chromium.launch();
const consoleErrors = [];
const failedRequests = [];
const a11yViolations = [];
const screenshots = [];

async function auditA11y(page, contextLabel) {
  const issues = await page.evaluate(() => {
    const found = [];
    const htmlLang = document.documentElement.getAttribute("lang");
    if (!htmlLang || !htmlLang.trim()) found.push("missing <html lang>");

    for (const img of document.querySelectorAll("img")) {
      if (!img.hasAttribute("alt")) found.push(`img missing alt: ${img.src}`);
    }
    for (const h of document.querySelectorAll("h1,h2,h3")) {
      if (!h.textContent?.trim()) found.push(`empty heading: <${h.tagName}>`);
    }
    for (const btn of document.querySelectorAll("button")) {
      const style = window.getComputedStyle(btn);
      if (style.display === "none" || style.visibility === "hidden") continue;
      const text = (btn.textContent || "").trim();
      const label = btn.getAttribute("aria-label") || btn.getAttribute("title") || "";
      if (!text && !label) found.push("visible button missing accessible label");
    }
    for (const input of document.querySelectorAll("input, textarea")) {
      const style = window.getComputedStyle(input);
      if (style.display === "none" || style.visibility === "hidden" || input.type === "hidden") continue;
      const id = input.getAttribute("id");
      const hasForLabel = id ? Boolean(document.querySelector(`label[for="${CSS.escape(id)}"]`)) : false;
      const hasAria = Boolean(input.getAttribute("aria-label") || input.getAttribute("placeholder"));
      if (!hasForLabel && !hasAria) found.push(`input missing label: ${id || input.name || input.type}`);
    }
    return found;
  });
  for (const issue of issues) a11yViolations.push(`${contextLabel}: ${issue}`);
}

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
  const signinFile = `${label}-signin-dark.png`;
  await page.screenshot({ path: `${outDir}/${signinFile}` });
  screenshots.push(signinFile);
  await auditA11y(page, `${label}/signin`);

  if (user && pass) {
    const userInput = page.locator("#login-user");
    if (await userInput.isVisible().catch(() => false)) {
      await userInput.fill(user);
      await page.locator("#login-pass").fill(pass);
      await page.locator('button[type="submit"]').click();
      await page.waitForLoadState("networkidle");
    }
    const overviewDark = `${label}-overview-dark.png`;
    await page.screenshot({ path: `${outDir}/${overviewDark}` });
    screenshots.push(overviewDark);
    await auditA11y(page, `${label}/overview-dark`);

    if (label === "desktop") {
      for (const tabText of ["Items", "ML Flows", "Factory Studio"]) {
        const tab = page.getByRole("tab", { name: new RegExp(tabText, "i") });
        if (await tab.isVisible().catch(() => false)) {
          await tab.click();
          await page.waitForTimeout(150);
          const slug = tabText.toLowerCase().replace(/\s+/g, "-");
          const tabFile = `desktop-${slug}-dark.png`;
          await page.screenshot({ path: `${outDir}/${tabFile}` });
          screenshots.push(tabFile);
          await auditA11y(page, `desktop/${slug}`);
        }
      }
    }

    const toggle = page.locator('button[aria-label="Toggle theme"]');
    if (await toggle.isVisible().catch(() => false)) {
      const beforeDark = await page.evaluate(() => document.documentElement.classList.contains("dark"));
      await toggle.click();
      await page.waitForTimeout(200);
      const afterDark = await page.evaluate(() => document.documentElement.classList.contains("dark"));
      if (beforeDark === afterDark) {
        a11yViolations.push(`${label}: theme toggle did not switch .dark class`);
      }
      const lightFile = `${label}-overview-light.png`;
      await page.screenshot({ path: `${outDir}/${lightFile}` });
      screenshots.push(lightFile);
      await toggle.click();
    }
  }
  await ctx.close();
}

await browser.close();
const report = { screenshots, consoleErrors, failedRequests, a11yViolations };
fs.writeFileSync(`${outDir}/qa-report.json`, JSON.stringify(report, null, 2));
console.log(JSON.stringify(report, null, 2));
if (consoleErrors.length > 0 || failedRequests.length > 0 || a11yViolations.length > 0) {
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
echo "[VISUAL QA OK] Screenshots + qa-report.json saved to ${OUT_DIR}/"
