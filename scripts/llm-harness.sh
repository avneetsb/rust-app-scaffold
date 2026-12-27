#!/usr/bin/env bash
set -euo pipefail

# Zero-dependency OpenAI-compatible / Ollama agent runner for scripts/agent-loop.sh.
# Reads $PROMPT_FILE and optional $FEEDBACK_FILE, calls /chat/completions, and applies
# structured <<<FILE path>>> ... <<<END_FILE>>> edits strictly inside the repo (never guardrails).

usage() {
  cat <<'EOF'
Usage:
  ./scripts/llm-harness.sh [--dry-run] [--help]

Environment variables:
  LLM_PROVIDER   Provider shortcut (ollama, openai, openai_compatible, deepseek, openrouter, gemini)
  LLM_BASE_URL   OpenAI-compatible endpoint (auto-derived from LLM_PROVIDER when unset)
  LLM_MODEL      Model identifier (default: qwen3:30b-a3b)
  LLM_API_KEY    Optional bearer token (falls back to OPENAI_API_KEY / DEEPSEEK_API_KEY / etc.)
  PROMPT_FILE    Path to AST context / task prompt markdown (required unless --dry-run)
  FEEDBACK_FILE  Optional path to verifier JSON feedback from previous attempt
EOF
}

DRY_RUN=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --help|-h) usage; exit 0 ;;
    *) echo "[LLM-HARNESS ERROR] Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

PROVIDER="${LLM_PROVIDER:-ollama}"
PROVIDER_LOWER="$(printf '%s' "${PROVIDER}" | tr '[:upper:]' '[:lower:]')"
DEFAULT_BASE_URL="http://127.0.0.1:11434/v1"
FALLBACK_KEY=""
case "${PROVIDER_LOWER}" in
  ollama|"")
    DEFAULT_BASE_URL="http://127.0.0.1:11434/v1"
    ;;
  openai|openai_compatible)
    DEFAULT_BASE_URL="https://api.openai.com/v1"
    FALLBACK_KEY="${OPENAI_API_KEY:-}"
    ;;
  deepseek)
    DEFAULT_BASE_URL="https://api.deepseek.com/v1"
    FALLBACK_KEY="${DEEPSEEK_API_KEY:-}"
    ;;
  openrouter)
    DEFAULT_BASE_URL="https://openrouter.ai/api/v1"
    FALLBACK_KEY="${OPENROUTER_API_KEY:-}"
    ;;
  gemini)
    DEFAULT_BASE_URL="https://generativelanguage.googleapis.com/v1beta/openai"
    FALLBACK_KEY="${GEMINI_API_KEY:-}"
    ;;
  *)
    echo "[LLM-HARNESS ERROR] Unsupported LLM_PROVIDER '${PROVIDER}'. Use ollama, openai, openai_compatible, deepseek, openrouter, or gemini (or set LLM_BASE_URL explicitly)." >&2
    if [[ -z "${LLM_BASE_URL:-}" ]]; then
      exit 1
    fi
    ;;
esac

BASE_URL="${LLM_BASE_URL:-${DEFAULT_BASE_URL}}"
MODEL="${LLM_MODEL:-qwen3:30b-a3b}"
if [[ -z "${LLM_API_KEY:-}" && -n "${FALLBACK_KEY}" ]]; then
  export LLM_API_KEY="${FALLBACK_KEY}"
fi
PROMPT_PATH="${PROMPT_FILE:-}"
FEEDBACK_PATH="${FEEDBACK_FILE:-}"

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[LLM-HARNESS DRY-RUN] Would call ${BASE_URL}/chat/completions with provider=${PROVIDER_LOWER} model=${MODEL}"
  exit 0
fi

[[ -n "${PROMPT_PATH}" && -f "${PROMPT_PATH}" ]] || {
  echo "[LLM-HARNESS ERROR] PROMPT_FILE is missing or does not exist." >&2
  exit 1
}

python3 - "${BASE_URL}" "${MODEL}" "${PROMPT_PATH}" "${FEEDBACK_PATH}" <<'PY'
import json
import os
import pathlib
import re
import sys
import urllib.error
import urllib.request

base_url, model, prompt_path, feedback_path = sys.argv[1:5]
root = pathlib.Path.cwd().resolve()

PROTECTED_EXACT = {
    "deny.toml",
    "clippy.toml",
    "rust-toolchain.toml",
    "scripts/check-architecture.sh",
    "scripts/policy-proxy.sh",
    "scripts/check-docs.sh",
    "scripts/check-docs-freshness.sh",
    "scripts/check-lifecycle.sh",
    "scripts/check-all.sh",
    "crates/arch-tests/Cargo.toml",
    "crates/arch-tests/src/lib.rs",
    "crates/xtask/src/verify.rs",
    "crates/xtask/src/migrations_lint.rs",
    "crates/xtask/src/main.rs",
    "crates/xtask/src/tx.rs",
    "crates/xtask/Cargo.toml",
}
PROTECTED_PREFIXES = (".githooks/", ".github/workflows/", "infra/github/")
SECRET_NAMES = {
    ".env",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "unseal-keys.json",
}
SECRET_SUFFIXES = (".pem", ".key", ".p12", ".pfx")

prompt = pathlib.Path(prompt_path).read_text(encoding="utf-8")
feedback = ""
if feedback_path and pathlib.Path(feedback_path).is_file():
    feedback = pathlib.Path(feedback_path).read_text(encoding="utf-8")

system_msg = (
    "You are a disciplined Rust engineer working inside a strict monorepo.\n"
    "Respond ONLY with complete replacement file blocks formatted exactly as:\n"
    "<<<FILE relative/path/to/file>>>\n<full file contents>\n<<<END_FILE>>>\n"
    "Never touch protected guardrail files, .env, or @generated files. "
    "Never use unwrap(), expect(), panic!(), or unsafe code in production Rust."
)
user_msg = prompt
if feedback:
    user_msg += f"\n\n## Previous Verification Feedback (Fix All Errors)\n```json\n{feedback[:12000]}\n```\n"

payload = json.dumps({
    "model": model,
    "temperature": 0.1,
    "messages": [
        {"role": "system", "content": system_msg},
        {"role": "user", "content": user_msg},
    ],
}).encode("utf-8")

headers = {"Content-Type": "application/json"}
api_key = os.environ.get("LLM_API_KEY", "").strip()
if api_key:
    headers["Authorization"] = f"Bearer {api_key}"

url = base_url.rstrip("/") + "/chat/completions"
req = urllib.request.Request(url, data=payload, headers=headers, method="POST")
try:
    with urllib.request.urlopen(req, timeout=180) as resp:
        data = json.loads(resp.read().decode("utf-8"))
except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as exc:
    print(f"[LLM-HARNESS ERROR] Request to {url} failed: {exc}", file=sys.stderr)
    sys.exit(1)

content = (
    data.get("choices", [{}])[0]
    .get("message", {})
    .get("content", "")
)
blocks = re.findall(r"<<<FILE\s+([^\n>]+?)>>>\n(.*?)\n<<<END_FILE>>>", content, re.DOTALL)
if not blocks:
    print("[LLM-HARNESS ERROR] Model response contained no <<<FILE ...>>> blocks.", file=sys.stderr)
    sys.exit(1)

applied = 0
for rel_raw, body in blocks:
    rel = rel_raw.strip()
    if not rel or rel.startswith("/") or ".." in pathlib.PurePosixPath(rel).parts:
        print(f"[LLM-HARNESS ERROR] Refusing unsafe path: {rel}", file=sys.stderr)
        sys.exit(1)
    name = pathlib.PurePosixPath(rel).name
    is_secret = (
        name in SECRET_NAMES
        or name.endswith(SECRET_SUFFIXES)
        or (name.startswith(".env.") and name != ".env.example")
    )
    if rel in PROTECTED_EXACT or rel.startswith(PROTECTED_PREFIXES) or is_secret:
        print(f"[LLM-HARNESS ERROR] Refusing protected/secret file: {rel}", file=sys.stderr)
        sys.exit(1)
    dest = (root / rel).resolve()
    if not str(dest).startswith(str(root) + os.sep):
        print(f"[LLM-HARNESS ERROR] Path escapes workspace: {rel}", file=sys.stderr)
        sys.exit(1)
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(body + ("" if body.endswith("\n") else "\n"), encoding="utf-8")
    print(f"[LLM-HARNESS WROTE] {rel}")
    applied += 1

print(f"[LLM-HARNESS OK] Applied {applied} file edit(s).")
PY
