#!/usr/bin/env bash
set -euo pipefail

# SemVer release preparation helper: validates release templates & non-empty CHANGELOG notes,
# bumps Cargo.toml + ui/package.json, rolls CHANGELOG.md, and optionally tags/pushes vX.Y.Z.
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

VERSION=""
DRY_RUN=0
PUSH_TAG=0

usage() {
  cat <<'EOF'
Usage: ./scripts/cut-release.sh --version <X.Y.Z[-pre]> [--dry-run] [--push]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="${2:-}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    --push) PUSH_TAG=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "[RELEASE ERROR] Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [[ -z "${VERSION}" ]]; then
  echo "[RELEASE ERROR] --version is required." >&2
  usage
  exit 1
fi

if [[ ! "${VERSION}" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[a-zA-Z0-9.]+)?$ ]]; then
  echo "[RELEASE ERROR] Invalid SemVer version '${VERSION}' (expected X.Y.Z or X.Y.Z-rc.1)." >&2
  exit 1
fi

for tmpl in ".github/release.yml" "docs/templates/RELEASE_NOTES_TEMPLATE.md" "CHANGELOG.md"; do
  if [[ ! -s "${tmpl}" ]]; then
    echo "[RELEASE ERROR] Required release template missing or empty: ${tmpl}" >&2
    exit 1
  fi
done

TAG="v${VERSION}"
TODAY="$(date -u +%Y-%m-%d)"

if [[ "${DRY_RUN}" -eq 1 ]]; then
  echo "[DRY-RUN] Would prepare release ${TAG} (${TODAY}):"
  echo "  - Verify non-empty changelog notes in CHANGELOG.md"
  echo "  - Verify .github/release.yml and docs/templates/RELEASE_NOTES_TEMPLATE.md"
  echo "  - Bump [workspace.package].version in Cargo.toml -> ${VERSION}"
  echo "  - Bump version in ui/package.json -> ${VERSION}"
  echo "  - Roll ## [Unreleased] in CHANGELOG.md -> ## [${VERSION}] - ${TODAY}"
  echo "  - Create annotated git tag ${TAG} (push=${PUSH_TAG})"
  exit 0
fi

if [[ -n "$(git status --porcelain)" ]]; then
  echo "[RELEASE ERROR] Working tree must be clean before cutting a release." >&2
  exit 1
fi

python3 - "${VERSION}" "${TODAY}" <<'PY'
import pathlib, re, sys

ver, today = sys.argv[1], sys.argv[2]

def extract_section(text: str, heading: str) -> str:
    m = re.search(rf"^## \[{re.escape(heading)}\][^\n]*\n(.*?)(?=^## \[|\Z)", text, re.S | re.M)
    return m.group(1).strip() if m else ""

cl_path = pathlib.Path("CHANGELOG.md")
cl = cl_path.read_text(encoding="utf-8")
if f"## [{ver}]" not in cl:
    unreleased = extract_section(cl, "Unreleased")
    if not unreleased or "- " not in unreleased:
        raise SystemExit(
            f"[RELEASE ERROR] CHANGELOG.md ## [Unreleased] must contain detailed release bullets before cutting {ver}."
        )
    cl_updated = cl.replace(
        "## [Unreleased]",
        f"## [Unreleased]\n\n## [{ver}] - {today}",
        1,
    )
    if cl_updated == cl:
        raise SystemExit("[RELEASE ERROR] CHANGELOG.md missing '## [Unreleased]' section")
    cl_path.write_text(cl_updated, encoding="utf-8")
else:
    existing = extract_section(cl, ver)
    if not existing or "- " not in existing:
        raise SystemExit(
            f"[RELEASE ERROR] CHANGELOG.md ## [{ver}] exists but has no detailed release bullets."
        )

# 1. Cargo.toml [workspace.package] version
cargo_path = pathlib.Path("Cargo.toml")
cargo = cargo_path.read_text(encoding="utf-8")
updated, count = re.subn(
    r'(\[workspace\.package\][^\[]*?version\s*=\s*")[^"]+(")',
    rf'\g<1>{ver}\g<2>',
    cargo,
    count=1,
    flags=re.S,
)
if count != 1:
    raise SystemExit("[RELEASE ERROR] Failed to locate [workspace.package].version in Cargo.toml")
cargo_path.write_text(updated, encoding="utf-8")

# 2. ui/package.json version
pkg_path = pathlib.Path("ui/package.json")
pkg = pkg_path.read_text(encoding="utf-8")
pkg_updated, pcount = re.subn(r'("version"\s*:\s*")[^"]+(")', rf'\g<1>{ver}\g<2>', pkg, count=1)
if pcount != 1:
    raise SystemExit("[RELEASE ERROR] Failed to locate version in ui/package.json")
pkg_path.write_text(pkg_updated, encoding="utf-8")
PY

echo "[RELEASE OK] Bumped workspace version and verified templated CHANGELOG notes for ${TAG}."
if [[ "${PUSH_TAG}" -eq 1 ]]; then
  git tag -a "${TAG}" -m "Release ${TAG}"
  git push origin "${TAG}"
  echo "[RELEASE OK] Pushed tag ${TAG}; release workflow will publish multi-arch GHCR images and release notes."
else
  echo "Review diff, commit via PR to main, then tag after merge:"
  echo "  git tag -a ${TAG} -m \"Release ${TAG}\" && git push origin ${TAG}"
fi
