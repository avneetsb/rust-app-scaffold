# 01 — Backup & Disaster Recovery

Keep your personal data safe with verified, encrypted, portable backups of PostgreSQL (`appdb`), uploaded blobs (`blobs_data`), and OpenBao Raft state.

## Create an Encrypted Backup

Configure optional variables in `.env` (never commit `.env`):
- `BACKUP_PASSPHRASE` — enables AES-256-CBC (PBKDF2) encryption (`.tar.gz.enc`).
- `BACKUP_RETENTION_DAYS` — prunes local backups older than N days.
- `BACKUP_RCLONE_REMOTE` — off-machine target (refuses unencrypted uploads unless overridden).

```bash
make backup
# Or directly:
./scripts/backup.sh
```

`scripts/backup.sh` verifies `pg_dump` is non-empty, packs `blobs_data` + `manifest.txt` + `.env.example` (plus a best-effort **OpenBao Raft snapshot** when prod OpenBao is running & unsealed, and optional encrypted `.env` when `BACKUP_INCLUDE_ENV=1` + `BACKUP_PASSPHRASE`), writes a `.sha256` checksum manifest, optionally uploads via containerized `rclone/rclone:1.76.1`, and prunes expired local archives.

For scheduled off-site backups, enable **`--profile backup`** (`compose.backup.yaml`), which supports **both Restic (`restic/restic:0.19.0`) and rclone (`rclone/rclone:1.76.1`)**:

```bash
docker compose -f compose.yaml -f compose.backup.yaml --profile backup up -d backup-restic
# or
docker compose -f compose.yaml -f compose.backup.yaml --profile backup up -d backup-rclone
```

## Verify with an Ephemeral Restore Drill

Run this monthly (and after any major schema change) — it never touches your live database:

```bash
make restore-drill
# Or test a specific archive:
./scripts/restore-drill.sh backups/backup_20261226T000000Z.tar.gz.enc
```

## Full Restore (Disaster Recovery)

```bash
# 1. Stop writers cleanly so no partial writes race the restore
docker compose stop api-gateway event-worker

# 2. Restore PostgreSQL + blobs_data (automatically verifies .sha256 if present)
./scripts/restore.sh backups/backup_20261226T000000Z.tar.gz.enc

# 3. Restart services and verify health
docker compose start api-gateway event-worker
curl -fsS http://127.0.0.1:8080/readyz
```

## OpenBao Raft Backup & Unseal Key Safety

- Store `infra/openbao/unseal-keys.json` in your password manager immediately after `./scripts/init-openbao-prod.sh --init`.
- Snapshot Raft state anytime from a healthy prod cluster:
  ```bash
  docker compose -f compose.yaml -f compose.prod.yaml exec -T openbao \
    bao operator raft snapshot save /tmp/openbao.snap
  ```
- See [02 — Secret Rotation & OpenBao Unseal](02-secret-rotation-and-openbao-unseal.md) if OpenBao comes up sealed after a reboot.
