#!/usr/bin/env bash
set -euo pipefail

# Applies repository merge settings and idempotently upserts strict GitHub Rulesets
# for `main` (PR-only, zero bypass, squash-only, linear history) and `refs/tags/v*` (immutable).
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

REPO=""
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: ./scripts/apply-branch-protection.sh [--repo <owner/repo>] [--dry-run]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      [[ $# -ge 2 ]] || { echo "[RULESET ERROR] --repo requires <owner/repo>" >&2; exit 1; }
      REPO="$2"
      shift 2
      ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[RULESET ERROR] Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [[ -z "${REPO}" ]]; then
  if command -v gh >/dev/null 2>&1; then
    REPO="$(gh repo view --json nameWithOwner --jq '.nameWithOwner' 2>/dev/null || true)"
  fi
  if [[ -z "${REPO}" ]]; then
    echo "[RULESET ERROR] Could not detect repository; pass --repo <owner/repo>." >&2
    exit 1
  fi
fi

RULESETS=(
  "infra/github/main-ruleset.json"
  "infra/github/tag-ruleset.json"
)

for rs in "${RULESETS[@]}"; do
  if [[ ! -f "${rs}" ]]; then
    echo "[RULESET ERROR] Missing ruleset file: ${rs}" >&2
    exit 1
  fi
  python3 -m json.tool "${rs}" >/dev/null
done

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] Repository: ${REPO}"
  echo "[DRY-RUN] Would PATCH /repos/${REPO}: squash-only, delete_branch_on_merge=true, allow_auto_merge=true, PR_TITLE/COMMIT_MESSAGES"
  for rs in "${RULESETS[@]}"; do
    name="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "${rs}")"
    echo "[DRY-RUN] Would upsert ruleset '${name}' from ${rs}"
  done
  exit 0
fi

echo "Configuring squash-only merge settings on ${REPO}..."
gh api -X PATCH "repos/${REPO}" \
  -F allow_squash_merge=true \
  -F allow_merge_commit=false \
  -F allow_rebase_merge=false \
  -F delete_branch_on_merge=true \
  -F allow_auto_merge=true \
  -f squash_merge_commit_title=PR_TITLE \
  -f squash_merge_commit_message=COMMIT_MESSAGES \
  >/dev/null

EXISTING_JSON="$(gh api "repos/${REPO}/rulesets")"

for rs in "${RULESETS[@]}"; do
  name="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "${rs}")"
  existing_id="$(python3 - "${EXISTING_JSON}" "${name}" <<'PY'
import json, sys
items = json.loads(sys.argv[1])
target = sys.argv[2]
for item in items:
    if item.get("name") == target:
        print(item["id"])
        break
PY
)"
  if [[ -n "${existing_id}" ]]; then
    echo "Updating ruleset '${name}' (id=${existing_id})..."
    gh api -X PUT "repos/${REPO}/rulesets/${existing_id}" --input "${rs}" >/dev/null
  else
    echo "Creating ruleset '${name}'..."
    gh api -X POST "repos/${REPO}/rulesets" --input "${rs}" >/dev/null
  fi
done

echo "[RULESET OK] Repository merge settings and rulesets synced on ${REPO}."
gh api "repos/${REPO}/rulesets" --jq '.[] | {id, name, target, enforcement, bypass_actors}'
