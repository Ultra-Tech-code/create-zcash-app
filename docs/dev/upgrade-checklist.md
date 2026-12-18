# Upstream Upgrade Checklist

This checklist tracks how `create-zcash-app` stays current with upstream Zcash infrastructure and Rust crates (`zfnd/zebra`, `zcash/lightwalletd`, `zcash/zallet`, `zingolabs/zaino`, and `zcash/librustzcash`).

## 1. Automated Dependency Monitoring

> **Prerequisite**: The **Renovate GitHub App** must be installed on the repository by the repository owner for `.github/renovate.json` to run automatically.

- [`.github/renovate.json`](../../.github/renovate.json) monitors:
  - `cargo` dependencies (grouped for `librustzcash` crates).
  - `docker-compose` image tags + digests across `packages/dev/docker/stacks/` and `packages/cli/templates/`.
  - `packages/cli/src/stack-images.ts` via a custom regex manager (and enforced locally/in CI by `packages/dev/test/stack-images.test.mjs`).

## 2. Before Bumping Any Stack Image Pin

1. **Verify primary upstream release notes and multi-arch digest**:
   ```bash
   gh release list -R ZcashFoundation/zebra --limit 5
   gh release list -R zcash/lightwalletd --limit 5
   gh release list -R zcash/zallet --limit 5
   gh release list -R zingolabs/zaino --limit 5
   docker manifest inspect --verbose <image>:<tag>
   ```
2. **Check state DB & consensus compatibility**:
   - **Zebra ↔ Zallet (`zebra-state` version)**: `packages/dev/docker/stacks/full/` mounts `zebra-data` read-only into Zallet. Confirm the Zallet release's `zebra-state` crate version matches Zebra's on-disk state DB version (e.g., Zebra 8.0.0 uses `zebra-state` v30, which requires Zallet `v0.1.0-beta.5` or newer).
   - **Zaino (`feat/nu7` / NU8 support)**: Confirm whether `zingolabs/zaino` supports the active regtest network upgrade (currently `feat/nu7 @ aaf8122a` fails indexing past height 4 when NU8 is active, so the `zaino` stack remains NU7-only by default).
   - **Network upgrade activation heights**: Confirm `zebra.toml` (`[network.testnet_parameters.activation_heights]`) and `full/zallet.toml` (`regtest_nuparams`) stay in sync with `packages/core/src/consensus.rs`.
3. **Update pins atomically**:
   - `packages/dev/docker/stacks/{lightwalletd,zaino,full}/docker-compose.yml`
   - `packages/cli/src/stack-images.ts`
   - `packages/cli/templates/` (if applicable)
   - `packages/dev/test/stack-images.test.mjs`
4. **Prove live on regtest (fresh wipe)** before merging:
   - `zcash-dev regtest wipe --yes --stack lightwalletd` (NU8 default) and `--nu7` (opt-out)
   - `zcash-dev regtest wipe --yes --stack full` (NU8 default + Zallet `v0.1.0-beta.5` healthy check)
   - `pnpm -r test`, `cargo clippy --manifest-path packages/core/Cargo.toml --all-targets -- -D warnings`, `bash scripts/verify.sh`, and `pnpm docs:gen && pnpm docs:check`.
