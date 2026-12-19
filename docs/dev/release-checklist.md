# Release Checklist

Run through these checks before tagging or publishing any release:

1. **Automated release audit**:
   ```bash
   pnpm --filter @zcash-app/core build
   pnpm --filter @zcash-app/sdk build
   pnpm --filter create-zcash-app build
   pnpm --filter zcash-dev build
   pnpm --filter @zcash-app/dashboard build
   node scripts/release-audit.mjs
   ```
   This packs all 10 publishable packages into a temporary directory, scans all tarball contents (including `.next` bundles) and `docs/src/` / `README.md` for banned stale strings and mismatched `0.1.0-alpha.X` versions (respecting `docs/dev/stale-allowlist.txt`), scaffolds `lightwalletd`, `zaino`, `full`, and `testnet` watch-only projects from the packed `create-zcash-app` tarball, and verifies `NETWORK_CHOICES` / `REGTEST_STACK_CHOICES` against `STACK_VERSIONS`.

2. **Full verification**:
   ```bash
   bash scripts/verify.sh
   ```

3. **Version & changelog consistency**:
   - All 10 publishable packages + root + example `package.json` files share the exact target version.
   - `packages/core/index.js` native-binding version checks match the target version.
   - `CHANGELOG.md` has the target version heading with today's date and an empty `## [Unreleased]` above it.
   - `pnpm install --lockfile-only` updated `pnpm-lock.yaml` cleanly.

4. **Clean-room tarball check**:
   - No `tests/`, `.env*`, or `spikes/` files in any packed tarball.
   - CLI `bin` files are executable (`chmod +x`) and start with `#!/usr/bin/env node`.
