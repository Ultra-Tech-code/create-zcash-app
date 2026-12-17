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
   - Trialed `zfnd/zebra:8.0.0` (`sha256:f067b780eb416e7cfd0b0e36f9c84a690e396e6c6a9959431a2f479ef4564571`) on `lightwalletd` and `zaino` stacks and updated their default pins.
   - Added opt-in NU8 regtest profile (`zcash-dev regtest up --nu8` / `ZCASH_REGTEST_NU8_HEIGHT=5`, `NU8 = 5` in `zebra.toml`) and verified end-to-end V6 NU8 (`0x42e13092`) funding, syncing, sending, and mining via `scripts/trial_nu8_regtest.mjs`; pinned `electriccoinco/lightwalletd:v0.7.0@sha256:7b85f1503cccbe3f20715f13252b540fe7e411f359c590f84ee93e7047edbbfe` across `lightwalletd`, `full`, and scaffolded compose files (`v0.6.3` rejects v7 coinbase transactions with `unknown transaction format`).
   - Verified in-place migration of a funded `0.1.0-alpha.9` regtest DB (`150000000` zatoshis, `1` unspent note, matching Ironwood root and `ext_*` rows), followed by a `10_000_000` zatoshis send from the migrated DB.

## Remaining Limitations

- **Full stack stays on Zebra 7.3.0**: `packages/dev/docker/stacks/full` and scaffolded `full` compose files (`STACK_IMAGES.zebraFull`) remain pinned to `zfnd/zebra:7.3.0` (`sha256:c1c46dc115a080ac9c760da3d279038e5f108b58929c5c97c70c4a3a3ffc4d9e`) because Zallet expects `zebra-state` v29.
- **Live NU8 broadcast**: Live testnet/mainnet transaction broadcast was not run in CI; `scripts/nu8_testnet_send.mjs` is provided for manual testing with a funded testnet wallet.
