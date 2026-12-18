# NU8 Support Notes

## Summary of Changes

1. **Crate Bump (`packages/core`)**:
   - Bumped `zcash_client_backend` `0.26.0`, `zcash_client_sqlite` `0.24.0`, `zcash_protocol` `0.12.1`, `zcash_primitives` `0.32.1`, `zcash_keys` `0.18.1`, `zcash_proofs` `0.32.0`, `orchard` `0.17.0`, `sapling-crypto` `0.10.0`, `shardtree` `0.8.2`, `incrementalmerkletree` `0.9.2`, `zcash_address` `0.15.1`, `zcash_transparent` `0.13.1`, and `pczt` `0.11.0`.
   - Verified in-place SQLite migration from an `0.1.0-alpha.9` wallet database (`lastScannedHeight`, `treeSize`, and Ironwood root preserved).

2. **Consensus & Transaction Handling**:
   - Added NU8 branch ID (`0x42e13092`) at mainnet height `3,685,000` and testnet height `4,726,000` in `packages/core/src/consensus.rs` and `packages/sdk/src/consensus.ts`.
   - Regtest `DEFAULT_REGTEST_PARAMS` leaves `Nu8 = None` (`0x77190ad9`) to match the regtest stacks.
   - Verified `TxVersion::suggested_for_branch(BranchId::Nu8) == TxVersion::V6`, `default_tx_expiry_delta(BranchId::Nu8) == 120`, ZIP 317 fee compliance (`10,000` zatoshis for 2 actions), and `sapling_bundle().is_none()` (ZIP 219).
   - Verified decoding and decryption of real testnet NU8 v7 (`4727361`, `4751000`, `vgid=0x8787a320`, `branch=42e13092`) and pre-NU8 v6 (`4542240`) fixtures.

3. **Live & Stack Verification**:
   - Verified read-only `assertChainIdentity()` and cold-start sync against public testnet (`https://testnet.zec.rocks:443`) and mainnet (`https://zec.rocks:443`) endpoints at NU8 heights.
   - Trialed `zfnd/zebra:8.0.0` (`sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571`) on all three stacks and `zodlinc/zallet:v0.1.0-beta.5` (`sha256:ce428eca88150be8f658c03c94614a4f6ce73fe60607ba438bbcdaecba11bb5f`) on `full`.
   - Made NU8 (`42e13092` at height `5` in `zebra.toml` / `zallet.toml` and `DEFAULT_REGTEST_PARAMS` in `packages/core/src/consensus.rs`) the regtest default on `lightwalletd` and `full` stacks with `--nu7` / `ZCASH_REGTEST_NU7_ONLY=1` opt-out, while keeping `zaino` NU7-only by default. Pinned `electriccoinco/lightwalletd:v0.7.0@sha256:7b85f1503cccbe3f20715f13252b540fe7e411f359c590f84ee93e7047edbbfe` across `lightwalletd`, `full`, and scaffolded compose files (`v0.6.3` rejects v7 coinbase transactions with `unknown transaction format`).
   - Verified in-place migration of a funded `0.1.0-alpha.9` regtest DB (`150000000` zatoshis, `1` unspent note, matching Ironwood root and `ext_*` rows), followed by a `10_000_000` zatoshis send from the migrated DB.

## Remaining Limitations

- **Zaino (`feat/nu7` @ `aaf8122a`) is NU7-only**: When NU8 is active at height 5 on regtest, `zaino` fails to deserialize NU8 blocks (`ChainHead failed to advance; retrying, error: validator unavailable: deserialize: io error: Unknown transaction format`) and stops advancing (`11 OUT_OF_RANGE` at height `110`). No NU8 branch or release exists upstream in `zingolabs/zaino`, so `zcash-dev` and `create-zcash-app` automatically configure `ZCASH_REGTEST_NU7_ONLY=1` for `zaino`.
- **Full stack on Zebra 8.0.0 + Zallet `v0.1.0-beta.5`**: Upgrading from `zallet:v0.1.0-beta.4` (which exited with `no zebra-state v29 database found under '/zebra-cache'` on Zebra 8.0.0 and rejected `42e13092:5` with `Invalid regtest_nuparam`) to `zodlinc/zallet:v0.1.0-beta.5` (`zebra-state` v30 + NU8 support) allows the `full` stack to run `zfnd/zebra:8.0.0` with NU8 active by default.
- **Live NU8 broadcast**: Live testnet/mainnet transaction broadcast was not run in CI; `scripts/nu8_testnet_send.mjs` is provided for manual testing with a funded testnet wallet.
