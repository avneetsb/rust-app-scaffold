# Release {{TAG}}

> Published automatically by `.github/workflows/release.yml` from commit `{{SHA}}` on `{{DATE}}`.

## Release Highlights

{{CHANGELOG_NOTES}}

## Pull Requests & Contributors

{{GENERATED_NOTES}}

## Multi-Arch Container Packages (`ghcr.io`)

All published multi-arch images (9 out-of-the-box, or 8 after removing Scaffold Demo) are built natively for **`linux/amd64`** and **`linux/arm64`**, tagged with `{{TAG}}`, `{{VERSION}}`, `{{MAJOR_MINOR}}`, and `latest` (for non-prereleases), and include **SPDX SBOM**, **SLSA build provenance attestations**, and **keyless Cosign OIDC signatures**.

| Package | Image Reference | Multi-Arch Manifest Digest |
|---------|-----------------|----------------------------|
{{GHCR_DIGEST_TABLE}}

## Verify Image Signatures & Provenance

```bash
# Verify keyless Cosign signature
cosign verify \
  --certificate-identity-regexp="https://github.com/{{REPO}}/.github/workflows/release.yml@refs/tags/.*" \
  --certificate-oidc-issuer="https://token.actions.githubusercontent.com" \
  ghcr.io/{{REPO}}/api-gateway:{{TAG}}

# Verify GitHub SLSA build provenance attestation
gh attestation verify "oci://ghcr.io/{{REPO}}/api-gateway:{{TAG}}" --repo "{{REPO}}"
```

## Quick Deploy & Rollback

```bash
# Zero-compile pull start
APP_VERSION={{TAG}} make up-ghcr

# Zero-downtime production deploy with automatic :rollback image tags
./scripts/deploy-solo.sh --prod --pull --version {{TAG}}
```

## Attached Release Artifacts & Checksums

- `openapi-contracts-{{TAG}}.tar.gz` — OpenAPI 3.1 JSON snapshots for every HTTP service
- `feature-spec-schema-{{TAG}}.json` — JSON Schema for declarative `FeatureSpec` YAML
- `SHA256SUMS.txt` — SHA-256 verification checksums for all attached artifacts
