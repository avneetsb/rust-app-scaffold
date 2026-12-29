#!/usr/bin/env bash
set -euo pipefail

# Idempotently bootstraps ALL GitHub repository settings from infra/github/*.json so that
# forks and template-created repositories carry forward identical governance, labels,
# security posture, Actions permissions, and zero-bypass rulesets.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

REPO=""
DRY_RUN=0
LABELS_ONLY=0

usage() {
  cat <<'EOF'
Usage: ./scripts/bootstrap-github-repo.sh [--repo <owner/repo>] [--dry-run] [--labels-only]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      [[ $# -ge 2 ]] || { echo "[BOOTSTRAP ERROR] --repo requires <owner/repo>" >&2; exit 1; }
      REPO="$2"
      shift 2
      ;;
    --dry-run) DRY_RUN=1; shift ;;
    --labels-only) LABELS_ONLY=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[BOOTSTRAP ERROR] Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [[ -z "${REPO}" ]]; then
  if command -v gh >/dev/null 2>&1; then
    REPO="$(gh repo view --json nameWithOwner --jq '.nameWithOwner' 2>/dev/null || true)"
  fi
  if [[ -z "${REPO}" ]]; then
    echo "[BOOTSTRAP ERROR] Could not detect repository; pass --repo <owner/repo>." >&2
    exit 1
  fi
fi

SETTINGS_FILE="infra/github/repo-settings.json"
LABELS_FILE="infra/github/labels.json"
RULESETS=(
  "infra/github/main-ruleset.json"
  "infra/github/tag-ruleset.json"
)

for f in "${SETTINGS_FILE}" "${LABELS_FILE}" "infra/github/automerge-policy.json" "${RULESETS[@]}"; do
  if [[ ! -f "${f}" ]]; then
    echo "[BOOTSTRAP ERROR] Missing declarative config file: ${f}" >&2
    exit 1
  fi
  python3 -m json.tool "${f}" >/dev/null
done

OWNER="${REPO%%/*}"
if [[ "${OWNER}" != "avneetsb" && -f ".github/CODEOWNERS" ]]; then
  if grep -q '@avneetsb' .github/CODEOWNERS; then
    echo "[BOOTSTRAP NOTE] Fork/template detected (${REPO}): update .github/CODEOWNERS and .github/ISSUE_TEMPLATE/config.yml to reference @${OWNER} and ${REPO}."
  fi
fi

sync_labels() {
  local count
  count="$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))))' "${LABELS_FILE}")"
  if [[ "${DRY_RUN}" -eq 1 ]]; then
    echo "[DRY-RUN] Would upsert ${count} labels from ${LABELS_FILE} on ${REPO}"
    return 0
  fi
  echo "Syncing ${count} repository labels on ${REPO}..."
  python3 - "${LABELS_FILE}" <<'PY' | while IFS=$'\t' read -r name color desc; do
import json, sys
for item in json.load(open(sys.argv[1], encoding="utf-8")):
    print(f"{item['name']}\t{item['color']}\t{item['description']}")
PY
    gh label create "${name}" --repo "${REPO}" --color "${color}" --description "${desc}" --force >/dev/null
  done
}

sync_labels
if [[ "${LABELS_ONLY}" -eq 1 ]]; then
  echo "[BOOTSTRAP OK] Labels synced on ${REPO}."
  exit 0
fi

if [[ "${DRY_RUN}" -eq 1 ]]; then
  HOMEPAGE="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("homepage") or f"https://github.com/{sys.argv[2]}/wiki")' "${SETTINGS_FILE}" "${REPO}")"
  echo "[DRY-RUN] Repository: ${REPO}"
  echo "[DRY-RUN] Would PATCH /repos/${REPO} from ${SETTINGS_FILE} (homepage=${HOMEPAGE})"
  echo "[DRY-RUN] Would PUT /repos/${REPO}/topics"
  echo "[DRY-RUN] Would enable vulnerability alerts, automated security fixes, private vulnerability reporting, secret scanning, push protection, and CodeQL default setup"
  echo "[DRY-RUN] Would configure Actions default_workflow_permissions=read"
  echo "[DRY-RUN] Would apply classic branch protection on main"
  for rs in "${RULESETS[@]}"; do
    name="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "${rs}")"
    echo "[DRY-RUN] Would upsert ruleset '${name}' from ${rs}"
  done
  exit 0
fi

echo "Applying repository settings on ${REPO}..."
PATCH_PAYLOAD="$(mktemp)"
TOPICS_PAYLOAD="$(mktemp)"
trap 'rm -f "${PATCH_PAYLOAD}" "${TOPICS_PAYLOAD}"' EXIT

python3 - "${SETTINGS_FILE}" "${REPO}" "${PATCH_PAYLOAD}" "${TOPICS_PAYLOAD}" <<'PY'
import json, sys
cfg = json.load(open(sys.argv[1], encoding="utf-8"))
repo = sys.argv[2]
patch_keys = [
    "description", "is_template", "has_issues", "has_wiki", "has_discussions", "has_projects",
    "allow_squash_merge", "allow_merge_commit", "allow_rebase_merge", "allow_auto_merge",
    "delete_branch_on_merge", "allow_update_branch",
    "squash_merge_commit_title", "squash_merge_commit_message",
]
patch = {k: cfg[k] for k in patch_keys if k in cfg}
patch["homepage"] = cfg.get("homepage") or f"https://github.com/{repo}/wiki"
with open(sys.argv[3], "w", encoding="utf-8") as fh:
    json.dump(patch, fh)
with open(sys.argv[4], "w", encoding="utf-8") as fh:
    json.dump({"names": cfg.get("topics", [])}, fh)
PY

gh api -X PATCH "repos/${REPO}" --input "${PATCH_PAYLOAD}" >/dev/null
gh api -X PUT "repos/${REPO}/topics" --input "${TOPICS_PAYLOAD}" >/dev/null

echo "Configuring security features & Actions permissions on ${REPO}..."
gh api -X PUT "repos/${REPO}/vulnerability-alerts" >/dev/null 2>&1 || echo "[BOOTSTRAP WARN] vulnerability-alerts API skipped"
gh api -X PUT "repos/${REPO}/automated-security-fixes" >/dev/null 2>&1 || echo "[BOOTSTRAP WARN] automated-security-fixes API skipped"
gh api -X PUT "repos/${REPO}/private-vulnerability-reporting" >/dev/null 2>&1 || echo "[BOOTSTRAP WARN] private-vulnerability-reporting API skipped"
gh api -X PATCH "repos/${REPO}" --input - >/dev/null 2>&1 <<'JSON' || echo "[BOOTSTRAP WARN] secret_scanning API skipped (requires public repo or GHAS)"
{
  "security_and_analysis": {
    "secret_scanning": { "status": "enabled" },
    "secret_scanning_push_protection": { "status": "enabled" }
  }
}
JSON
gh api -X PATCH "repos/${REPO}/code-scanning/default-setup" -f state=configured -f query_suite=default >/dev/null 2>&1 || echo "[BOOTSTRAP WARN] code-scanning default-setup API skipped"

ACTIONS_PAYLOAD="$(python3 -c 'import json; d=json.load(open("infra/github/repo-settings.json"))["actions_workflow_permissions"]; print(json.dumps(d))')"
gh api -X PUT "repos/${REPO}/actions/permissions/workflow" --input - <<< "${ACTIONS_PAYLOAD}" >/dev/null \
  || echo "[BOOTSTRAP WARN] Actions workflow permissions API skipped (requires admin token)"

echo "Syncing classic branch protection on ${REPO} (main)..."
gh api -X PUT "repos/${REPO}/branches/main/protection" --input - >/dev/null 2>&1 <<'JSON' || echo "[BOOTSTRAP WARN] classic branch protection skipped (requires public repo or GitHub Pro)"
{
  "required_status_checks": {
    "strict": true,
    "contexts": [
      "CI Gate",
      "Dependency, Secret & Posture Audit",
      "PR Hygiene & Guardrail Check"
    ]
  },
  "enforce_admins": true,
  "required_pull_request_reviews": {
    "dismiss_stale_reviews": false,
    "require_code_owner_reviews": false,
    "required_approving_review_count": 0
  },
  "restrictions": null,
  "required_linear_history": true,
  "allow_force_pushes": false,
  "allow_deletions": false,
  "block_creations": false,
  "required_conversation_resolution": true
}
JSON

echo "Syncing GitHub Rulesets on ${REPO}..."
if EXISTING_JSON="$(gh api "repos/${REPO}/rulesets" 2>/dev/null)"; then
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
  echo "[BOOTSTRAP OK] Repository settings, labels, security posture, Actions permissions, and rulesets synced on ${REPO}."
  gh api "repos/${REPO}/rulesets" --jq '.[] | {id, name, target, enforcement, bypass_actors}'
else
  echo "[BOOTSTRAP WARN] GitHub Rulesets API unavailable for ${REPO} (private repositories on GitHub Free require GitHub Pro or public visibility). Continuing with labels, settings, and local hooks."
  echo "[BOOTSTRAP OK] Supported repository settings, labels, security posture, and Actions permissions synced on ${REPO}."
fi
